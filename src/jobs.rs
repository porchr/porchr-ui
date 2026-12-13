//! 플러그인 API 3의 타이머·비동기 작업: `porchr.timer.start(ms, fn, { rep })`·`stop(t)`,
//! `porchr.system(argv, { cwd, env, stdin, timeout }, fn(res))` (nvim `vim.system` 모양. `env`의 값이 `false`면 물려주지 않는다). Lua는 그리는 길에 없다: 타이머는 고리가 그 때에
//! 깨어나 부르고(`App::deadline`), 작업은 뒤 스레드에서 돌다가 끝나면 고리에 알린다(main.rs). 읽다가 고장 난 플러그인의 타이머·작업은
//! 지우고 끈다.
//!
//! 작업은 제 프로세스 묶음에서 돈다: 터미널(`/dev/tty`)을 읽으면 멈추고(키를 가져가지 못한다), 시간 넘김·`kill()`·porchr-ui가 꺼질 때
//! 묶음째 끈다. 정상으로 끝난 작업이 남긴 프로세스는 끄지 않고, 출력 파이프가 닫힐 때까지 기다린다 (timeout이 있으면 그때까지).

use mlua::{Function, Lua, RegistryKey, Table, Value as LuaValue};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 작업 출력의 상한 (넘으면 자르고 `truncated`)
const MAX_OUT: usize = 1 << 20;

fn rt(msg: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(msg.into())
}

pub struct Timer {
    pub id: u64,
    pub due: Instant,
    pub every: Option<Duration>,
    pub func: Rc<RegistryKey>,
    owner: Option<usize>,
}

struct Job {
    id: u64,
    /// 자식이 아직 거둬지지 않았으면 그 pid (= 프로세스 묶음 번호). 뒤 스레드가 거두기 전에 이 잠금 안에서 비운다: 이 잠금을 쥐고
    /// `Some`을 본 동안은 그 번호가 다른 프로세스에 다시 쓰이지 않는다 ([`kill_alive`])
    pid: Alive,
    cb: Option<RegistryKey>,
    kill: Arc<AtomicBool>,
    owner: Option<usize>,
}

/// 끝난 작업 (뒤 스레드가 고리에 보낸다)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JobDone {
    pub id: u64,
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub truncated: bool,
}

pub struct Async {
    pub timers: Vec<Timer>,
    jobs: Vec<Job>,
    next: u64,
    tx: tokio::sync::mpsc::UnboundedSender<JobDone>,
    /// 지금 읽는 플러그인
    pub loading: Option<usize>,
}

impl Drop for Async {
    fn drop(&mut self) {
        self.kill_all();
    }
}

impl Async {
    pub fn new() -> (Self, tokio::sync::mpsc::UnboundedReceiver<JobDone>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (Self { timers: vec![], jobs: vec![], next: 0, tx, loading: None }, rx)
    }

    /// 다음 타이머 때
    pub fn deadline(&self) -> Option<Instant> {
        self.timers.iter().map(|t| t.due).min()
    }

    /// 때가 된 타이머들 (부를 함수). 되풀이는 다음 때로 옮기고 한 번은 지운다
    pub fn take_due(&mut self, now: Instant) -> Vec<(u64, Rc<RegistryKey>)> {
        let mut out = vec![];
        for t in &mut self.timers {
            if t.due <= now {
                out.push((t.id, t.func.clone()));
                if let Some(e) = t.every {
                    // 밀렸으면 지금부터 (따라잡으려고 몰아서 부르지 않는다)
                    t.due = (t.due + e).max(now + Duration::from_millis(1));
                }
            }
        }
        self.timers.retain(|t| t.every.is_some() || t.due > now);
        out
    }

    pub fn stop_timer(&mut self, id: u64) -> bool {
        let n = self.timers.len();
        self.timers.retain(|t| t.id != id);
        self.timers.len() != n
    }

    /// 끝난 작업의 콜백 (작업을 지운다)
    pub fn finish(&mut self, id: u64) -> Option<Option<RegistryKey>> {
        let i = self.jobs.iter().position(|j| j.id == id)?;
        Some(self.jobs.remove(i).cb)
    }

    /// 도는 작업을 모두 끈다 (porchr-ui가 꺼질 때: 고아로 남지 않게)
    pub fn kill_all(&mut self) {
        for j in self.jobs.drain(..) {
            j.kill.store(true, Ordering::SeqCst);
            kill_alive(&j.pid);
        }
    }

    /// 읽다가 고장 난 플러그인의 타이머를 지우고 작업을 끈다
    pub fn drop_owner(&mut self, i: usize) {
        self.timers.retain(|t| t.owner != Some(i));
        for j in self.jobs.iter().filter(|j| j.owner == Some(i)) {
            j.kill.store(true, Ordering::SeqCst);
        }
        self.jobs.retain(|j| j.owner != Some(i));
    }
}

/// 거둬지지 않은 자식의 pid (거두기 전에 비운다)
pub(crate) type Alive = Arc<std::sync::Mutex<Option<u32>>>;

/// 아직 거둬지지 않은 자식이면 그 프로세스 묶음을 끈다. 잠금을 쥔 채 보낸다: 기다리는 쪽은 이 잠금 안에서 pid를 비운 뒤에야 거두니, 이미
/// 거둔(다른 프로세스가 다시 쓸 수 있는) 번호에 보내지 않는다
pub(crate) fn kill_alive(alive: &std::sync::Mutex<Option<u32>>) -> bool {
    let Ok(g) = alive.lock() else { return false };
    match *g {
        Some(pid) => {
            kill_group(pid);
            true
        }
        None => false,
    }
}

/// 자식 `pid`가 끝났나 (거두지 않고 본다: `waitid(WNOWAIT)`, 끝난 자식은 거둘 때까지 그 번호를 쥔다). `block`이면 끝날 때까지 기다린다
pub(crate) fn exited(pid: u32, block: bool) -> std::io::Result<bool> {
    loop {
        // SAFETY: siginfo를 0으로 채워 넘기고, 끝난 자식의 상태만 읽는다 (WNOWAIT: 거두지 않는다)
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let flags = libc::WEXITED | libc::WNOWAIT | if block { 0 } else { libc::WNOHANG };
        let r = unsafe { libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, flags) };
        if r == 0 {
            // WNOHANG이고 아직이면 si_pid가 0. 끝난 것만 끝으로 본다: macOS는 WEXITED만 줘도 멈춘 자식(/dev/tty를 읽으려다 SIGTTIN 등)을 알릴 수
            // 있다 (멈춘 자식은 끌 수 있어야 한다)
            let done = unsafe { info.si_pid() } != 0 && matches!(info.si_code, libc::CLD_EXITED | libc::CLD_KILLED | libc::CLD_DUMPED);
            if done || !block {
                return Ok(done);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            continue;
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// 작업의 프로세스 묶음(띄울 때 `process_group(0)`: 묶음 번호 = 자식 pid)을 끈다. 그 자식이 아직 거둬지지 않았을 때만 부른다
fn kill_group(pid: u32) {
    // SAFETY: 신호를 보낼 뿐이다. 이미 없는 묶음이면 ESRCH로 끝난다
    unsafe {
        libc::killpg(pid as libc::pid_t, libc::SIGKILL);
    }
}

/// 출력 하나를 끝까지 읽되 상한까지만 남긴다 (넘으면 true)
fn read_capped(mut r: impl Read) -> (Vec<u8>, bool) {
    let mut out = vec![];
    let mut buf = [0u8; 8192];
    let mut cut = false;
    loop {
        match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let room = MAX_OUT.saturating_sub(out.len());
                out.extend_from_slice(&buf[..n.min(room)]);
                cut |= n > room;
            }
        }
    }
    (out, cut)
}

/// 띄울 작업
struct Spec {
    argv: Vec<String>,
    cwd: Option<String>,
    /// None이면 물려주지 않는다
    env: Vec<(String, Option<String>)>,
    stdin: Option<String>,
    timeout: Option<Duration>,
}

/// 작업 하나를 띄운다 (띄우지 못하면 Err). 뒤 스레드가 기다리다 끝나면(시간 넘김·kill이면 끄고) `tx`로 알린다.
/// 자식은 출력 파이프가 닫힐 때까지 거두지 않는다: 그동안 묶음 번호가 다른 프로세스에 다시 쓰이지 않아 남은 손자를 묶음째 끌 수 있다
fn spawn(id: u64, spec: Spec, kill: Arc<AtomicBool>, tx: tokio::sync::mpsc::UnboundedSender<JobDone>) -> Result<(u32, Alive), String> {
    use std::process::{Command, Stdio};
    let Spec { argv, cwd, env, stdin, timeout } = spec;
    let (prog, args) = argv.split_first().ok_or_else(|| t!("jobs.empty_argv").into_owned())?;
    let mut cmd = Command::new(prog);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    // 제 프로세스 묶음으로: 시간 넘김·kill이면 손자까지 끈다, 터미널 앞 묶음이 아니라 /dev/tty로 키를 가져가지 못한다
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    for (k, v) in env {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    let mut child = cmd.spawn().map_err(|e| t!("jobs.spawn_failed", program = prog, error = e).into_owned())?;
    let pid = child.id();
    let alive: Alive = Arc::new(std::sync::Mutex::new(Some(pid)));
    let guard = alive.clone();
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let input = child.stdin.take();
    std::thread::spawn(move || {
        // 출력을 먼저 읽기 시작하고 stdin은 따로 쓴다 (stdin을 다 쓰기 전에 자식의 출력 파이프가 차면 둘 다 멈췄다)
        let (otx, orx) = std::sync::mpsc::channel();
        let (etx, erx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = otx.send(out.map(read_capped).unwrap_or_default());
        });
        std::thread::spawn(move || {
            let _ = etx.send(err.map(read_capped).unwrap_or_default());
        });
        if let (Some(mut i), Some(s)) = (input, stdin) {
            std::thread::spawn(move || {
                let _ = i.write_all(s.as_bytes());
            });
        }
        let start = Instant::now();
        let mut timed_out = false;
        // 끝났는지만 본다 (거두지 않는다)
        loop {
            match exited(pid, false) {
                Ok(true) | Err(_) => break,
                Ok(false) => {}
            }
            let over = timeout.is_some_and(|t| start.elapsed() >= t);
            if over || kill.load(Ordering::SeqCst) {
                timed_out |= over;
                kill_group(pid);
                let _ = child.kill();
                let _ = exited(pid, true);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // 출력 파이프가 닫힐 때까지 기다린다 (자식이 남긴 프로세스가 쥐고 있으면 그것이 끝날 때까지, vim.system과 같다). timeout이 있으면
        // 남은 시간까지만 기다리고 넘으면 묶음째 끈다 (정상으로 끝난 작업이 남긴 프로세스는 끄지 않는다)
        let mut wait = |rx: &std::sync::mpsc::Receiver<(Vec<u8>, bool)>| match timeout.map(|t| (start + t).saturating_duration_since(Instant::now())) {
            Some(left) => rx.recv_timeout(left).unwrap_or_else(|_| {
                timed_out = true;
                kill_group(pid);
                rx.recv().unwrap_or_default()
            }),
            None => rx.recv().unwrap_or_default(),
        };
        let (so, cut_o) = wait(&orx);
        let (se, cut_e) = wait(&erx);
        // 이제 거둔다: 먼저 pid를 비운다 (`kill_alive`가 거둔 번호에 보내지 않게)
        if let Ok(mut g) = guard.lock() {
            *g = None;
        }
        let status = child.wait().ok();
        use std::os::unix::process::ExitStatusExt;
        let _ = tx.send(JobDone {
            id,
            code: status.and_then(|s| s.code()),
            signal: status.and_then(|s| s.signal()),
            stdout: String::from_utf8_lossy(&so).into_owned(),
            stderr: String::from_utf8_lossy(&se).into_owned(),
            timed_out,
            truncated: cut_o || cut_e,
        });
    });
    Ok((pid, alive))
}

/// 끝난 작업 → 콜백에 넘길 표 `{ code, signal, stdout, stderr, timed_out, truncated }`
pub fn result_table(lua: &Lua, d: &JobDone) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("code", d.code)?;
    t.set("signal", d.signal)?;
    t.set("stdout", d.stdout.as_str())?;
    t.set("stderr", d.stderr.as_str())?;
    t.set("timed_out", d.timed_out)?;
    t.set("truncated", d.truncated)?;
    Ok(t)
}

pub fn install(lua: &Lua, porchr: &Table, jobs: &Rc<RefCell<Async>>) -> mlua::Result<()> {
    let timer = lua.create_table()?;
    {
        let jobs = jobs.clone();
        timer.set(
            "start",
            lua.create_function(move |lua, (ms, f, opts): (u64, Function, Option<Table>)| {
                let rep = opts.map(|o| o.get::<Option<bool>>("rep")).transpose()?.flatten().unwrap_or(false);
                let ms = ms.max(1);
                let mut a = jobs.borrow_mut();
                a.next += 1;
                let id = a.next;
                let owner = a.loading;
                let func = Rc::new(lua.create_registry_value(f)?);
                a.timers.push(Timer { id, due: Instant::now() + Duration::from_millis(ms), every: rep.then(|| Duration::from_millis(ms)), func, owner });
                Ok(id)
            })?,
        )?;
    }
    {
        let jobs = jobs.clone();
        timer.set("stop", lua.create_function(move |_, id: u64| Ok(jobs.borrow_mut().stop_timer(id)))?)?;
    }
    porchr.set("timer", timer)?;

    let jobs = jobs.clone();
    porchr.set(
        "system",
        lua.create_function(move |lua, (argv, opts, cb): (Table, Option<Table>, Option<Function>)| {
            let argv: Vec<String> = argv.sequence_values::<String>().collect::<mlua::Result<_>>()?;
            let get_s = |k: &str| -> mlua::Result<Option<String>> { opts.as_ref().map(|o| o.get::<Option<String>>(k)).transpose().map(Option::flatten) };
            let cwd = get_s("cwd")?;
            let stdin = get_s("stdin")?;
            let timeout = opts.as_ref().map(|o| o.get::<Option<u64>>("timeout")).transpose()?.flatten().map(Duration::from_millis);
            // 값이 false면 그 변수를 물려주지 않는다 (git의 GIT_DIR처럼 띄운 환경의 변수가 작업을 바꿀 때)
            let env: Vec<(String, Option<String>)> = match opts.as_ref().map(|o| o.get::<Option<Table>>("env")).transpose()?.flatten() {
                Some(t) => t
                    .pairs::<String, LuaValue>()
                    .map(|kv| {
                        let (k, v) = kv?;
                        match v {
                            LuaValue::Boolean(false) => Ok((k, None)),
                            v => Ok((k, Some(lua.unpack::<String>(v)?))),
                        }
                    })
                    .collect::<mlua::Result<_>>()?,
                None => vec![],
            };
            let kill = Arc::new(AtomicBool::new(false));
            let (id, tx, owner) = {
                let mut a = jobs.borrow_mut();
                a.next += 1;
                (a.next, a.tx.clone(), a.loading)
            };
            let (pid, alive) = spawn(id, Spec { argv, cwd, env, stdin, timeout }, kill.clone(), tx).map_err(rt)?;
            let cb = cb.map(|f| lua.create_registry_value(f)).transpose()?;
            jobs.borrow_mut().jobs.push(Job { id, pid: alive, cb, kill: kill.clone(), owner });
            // 작업 표: { id, pid, kill = function(self) } (`job:kill()`)
            let t = lua.create_table()?;
            t.set("id", id)?;
            t.set("pid", pid)?;
            t.set("kill", lua.create_function(move |_, _: LuaValue| {
                kill.store(true, Ordering::SeqCst);
                Ok(())
            })?)?;
            Ok(t)
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 끝난 자식을 거두지 않고 본다 (그래서 거둘 때까지 그 번호를 쥔다): 본 뒤에도 상태를 거둘 수 있다
    #[test]
    fn exited_looks_without_reaping() {
        let mut long = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        assert!(!exited(long.id(), false).unwrap(), "아직 돈다");
        let _ = long.kill();
        let _ = long.wait();
        let mut child = std::process::Command::new("sh").args(["-c", "exit 3"]).spawn().unwrap();
        assert!(exited(child.id(), true).unwrap());
        assert!(exited(child.id(), false).unwrap(), "거두지 않았으니 또 보인다");
        assert_eq!(child.try_wait().unwrap().and_then(|s| s.code()), Some(3), "상태는 그대로 거둔다");
        // 멈춘 자식은 끝난 것이 아니다 (끌 수 있다)
        let mut stopped = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        // SAFETY: 이 시험이 띄운 자식에게 신호를 보낼 뿐이다
        unsafe { libc::kill(stopped.id() as libc::pid_t, libc::SIGSTOP) };
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!exited(stopped.id(), false).unwrap(), "멈춤은 끝이 아니다");
        let _ = stopped.kill();
        assert!(exited(stopped.id(), true).unwrap());
        let _ = stopped.wait();
    }

    /// 거두기 전에 pid를 비운다: 끝난 작업에는 (끝을 알리기 전에도) 끄기를 보내지 않는다. 도는 작업은 묶음째 끈다
    #[test]
    fn kill_alive_only_before_the_child_is_reaped() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let spec = |argv: &[&str]| Spec { argv: argv.iter().map(|a| a.to_string()).collect(), cwd: None, env: vec![], stdin: None, timeout: None };
        let (_, done) = spawn(1, spec(&["true"]), Arc::new(AtomicBool::new(false)), tx.clone()).unwrap();
        assert_eq!(rx.blocking_recv().unwrap().code, Some(0));
        assert_eq!(*done.lock().unwrap(), None, "거두기 전에 비웠다");
        assert!(!kill_alive(&done));
        let (_, running) = spawn(2, spec(&["sh", "-c", "sleep 5 & wait"]), Arc::new(AtomicBool::new(false)), tx).unwrap();
        assert!(kill_alive(&running));
        let d = rx.blocking_recv().unwrap();
        assert_eq!((d.id, d.signal), (2, Some(libc::SIGKILL)));
    }
}
