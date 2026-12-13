//! 플러그인 API 3의 소리 (`porchr.sound`). porchr-ui 프로세스가 운영체제 명령으로 뒤에서 낸다: macOS `afplay`, Linux `paplay`
//! (PulseAudio·PipeWire), 없으면 `aplay` (ALSA, WAV만, 소리 크기 없음). 명령은 켤 때 PATH에서 찾는다. tmux와 상관없다 (ssh로 먼 곳에서
//! 띄우면 그 기계에서 난다).
//!
//! - `porchr.sound.load(path)` → 소리 번호, 못 읽으면 nil과 까닭 글. 파일이 있는지·크기만 본다 (형식은 명령이 안다).
//!   상대 경로는 읽는 중인 플러그인의 시작 파일(`entry`)이 있는 폴더에서 (그림과 같다: 소리는 뒤에 내니 읽을 때 load해 둔다)
//! - `porchr.sound.play(sound, opts?)` → 낸 번호, 못 내면 nil과 까닭 글. `sound`는 load 번호나 경로, opts `{ volume = 0~1 }` (기본 1)
//! - `porchr.sound.stop(id)` → 나고 있었나
//! - `porchr.sound.support()` → `{ player = "afplay"·"paplay"·"aplay" | nil }`
//!
//! 명령은 제 프로세스 묶음으로 띄운다 (터미널 키를 가져가지 않는다). porchr-ui가 꺼질 때·다시 읽을 때(`porchr.reload()`) 나는 소리를 끈다.
//! 한 번에 `MAX_PLAYING`개까지. 읽다가 오류가 난 플러그인이 읽은 소리는 지운다

use mlua::{Lua, Table, Value as LuaValue};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// 소리 파일 크기의 상한
const MAX_FILE: u64 = 64 << 20;
/// 한 번에 나는 소리의 상한
pub const MAX_PLAYING: usize = 8;

/// 소리를 내는 명령
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub name: &'static str,
    pub program: PathBuf,
}

impl Player {
    /// 이 운영체제의 명령을 PATH에서 찾는다
    pub fn detect() -> Option<Player> {
        let names: &[&'static str] = if cfg!(target_os = "macos") { &["afplay"] } else { &["paplay", "aplay"] };
        let path = std::env::var_os("PATH")?;
        for name in names {
            for dir in std::env::split_paths(&path) {
                let p = dir.join(name);
                if is_exec(&p) {
                    return Some(Player { name, program: p });
                }
            }
        }
        None
    }

    /// 명령 인자 (소리 크기 0~1)
    pub fn args(&self, file: &Path, volume: f64) -> Vec<String> {
        let f = file.to_string_lossy().into_owned();
        match self.name {
            "afplay" => vec!["-v".into(), format!("{volume}"), f],
            "paplay" => vec![format!("--volume={}", (volume * 65536.0).round() as u32), f],
            _ => vec!["-q".into(), f],
        }
    }
}

fn is_exec(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// 소리 저장소 (Lua 호스트마다 하나)
#[derive(Debug)]
pub struct Sounds {
    player: Option<Player>,
    files: BTreeMap<u64, (PathBuf, Option<usize>)>,
    next_file: u64,
    /// 나는 소리: 번호 → 명령의 프로세스 묶음 번호 (끝나면 기다리는 스레드가 지운다)
    playing: Arc<Mutex<BTreeMap<u64, u32>>>,
    next_play: u64,
    /// 읽는 중인 플러그인 (번호, 폴더)
    pub loading: Option<(usize, PathBuf)>,
    /// 명령 없이 적기만 한 소리 (파일, 소리 크기): 단위 시험의 기본 명령(`program`이 빈 것)이 진짜 소리를 내지 않게
    pub log: Vec<(PathBuf, f64)>,
}

#[cfg(not(test))]
impl Default for Sounds {
    fn default() -> Self {
        Sounds::with_player(Player::detect())
    }
}

/// 단위 시험에서는 소리를 내지 않는다: 낸 것을 `log`에 적기만 한다 (화면 시험은 진짜 바이너리라 PATH의 가짜 명령으로 본다)
#[cfg(test)]
impl Default for Sounds {
    fn default() -> Self {
        Sounds::with_player(Some(Player { name: "afplay", program: PathBuf::new() }))
    }
}

impl Drop for Sounds {
    fn drop(&mut self) {
        self.stop_all();
    }
}

impl Sounds {
    pub fn with_player(player: Option<Player>) -> Sounds {
        Sounds { player, files: BTreeMap::new(), next_file: 0, playing: Default::default(), next_play: 0, loading: None, log: vec![] }
    }

    pub fn drop_owner(&mut self, i: usize) {
        self.files.retain(|_, (_, o)| *o != Some(i));
    }

    /// 나는 소리를 모두 끈다
    pub fn stop_all(&mut self) {
        let ids: Vec<u64> = self.playing.lock().map(|m| m.keys().copied().collect()).unwrap_or_default();
        for id in ids {
            self.stop(id);
        }
    }

    pub fn stop(&mut self, id: u64) -> bool {
        // 잠금을 쥔 채 끈다: 기다리는 스레드는 이 잠금 안에서 번호를 지운 뒤에야 거두니, 여기서 본 번호는 아직 거둬지지 않았다
        // (거둔 번호는 다른 프로세스가 다시 쓸 수 있다)
        let Ok(mut m) = self.playing.lock() else { return false };
        let Some(pid) = m.remove(&id) else { return false };
        // SAFETY: 신호를 보낼 뿐이다. 이미 끝난(거두기 전) 묶음이면 ESRCH로 끝난다
        unsafe {
            libc::killpg(pid as libc::pid_t, libc::SIGKILL);
        }
        true
    }

    pub fn playing(&self) -> usize {
        self.playing.lock().map(|m| m.len()).unwrap_or(0)
    }

    /// 파일을 뒤에서 낸다 → 낸 번호
    pub fn play(&mut self, file: &Path, volume: f64) -> Result<u64, String> {
        use std::process::{Command, Stdio};
        let player = self.player.clone().ok_or_else(|| t!("sound.no_player").into_owned())?;
        if self.playing() >= MAX_PLAYING {
            return Err(t!("sound.busy", max = MAX_PLAYING).into_owned());
        }
        if player.program.as_os_str().is_empty() {
            self.next_play += 1;
            self.log.push((file.to_path_buf(), volume));
            return Ok(self.next_play);
        }
        let mut cmd = Command::new(&player.program);
        cmd.args(player.args(file, volume)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // 제 프로세스 묶음으로: 끌 때 손자까지, 터미널 앞 묶음이 아니라 /dev/tty로 키를 가져가지 못한다
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        let mut child = cmd.spawn().map_err(|e| t!("sound.spawn_failed", program = player.name, error = e).into_owned())?;
        self.next_play += 1;
        let id = self.next_play;
        let pid = child.id();
        if let Ok(mut m) = self.playing.lock() {
            m.insert(id, pid);
        }
        let playing = self.playing.clone();
        std::thread::spawn(move || {
            // 끝난 것을 거두지 않고 본 뒤 번호를 지우고 거둔다 (`stop`이 거둔 번호에 보내지 않게)
            let _ = crate::jobs::exited(pid, true);
            if let Ok(mut m) = playing.lock() {
                m.remove(&id);
            }
            let _ = child.wait();
        });
        Ok(id)
    }
}

/// 경로 풀기: 절대 경로, `~/`, 상대 경로는 읽는 중인 플러그인 폴더에서. 파일이 있어야 한다 (크기 상한도)
fn resolve(path: &str, dir: Option<&Path>) -> Result<PathBuf, String> {
    let p = if let Some(rest) = path.strip_prefix("~/") {
        PathBuf::from(std::env::var_os("HOME").ok_or_else(|| t!("sound.no_home").into_owned())?).join(rest)
    } else if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        dir.ok_or_else(|| t!("sound.relative_path", path = path).into_owned())?.join(path)
    };
    let meta = std::fs::metadata(&p).map_err(|e| t!("sound.read_failed", path = p.display(), error = e).into_owned())?;
    if !meta.is_file() {
        return Err(t!("sound.not_file", path = p.display()).into_owned());
    }
    if meta.len() > MAX_FILE {
        return Err(t!("sound.too_large", path = p.display()).into_owned());
    }
    Ok(std::fs::canonicalize(&p).unwrap_or(p))
}

fn rt(msg: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(msg.into())
}

/// play의 opts → 소리 크기
fn volume_of(opts: Option<Table>) -> mlua::Result<f64> {
    let Some(t) = opts else { return Ok(1.0) };
    let mut volume = 1.0;
    for pair in t.pairs::<LuaValue, LuaValue>() {
        let (k, v) = pair?;
        let key = match &k {
            LuaValue::String(s) => s.to_string_lossy(),
            other => return Err(rt(t!("sound.bad_key", key = other.type_name()))),
        };
        match (key.as_str(), v) {
            ("volume", LuaValue::Nil) => {}
            ("volume", LuaValue::Integer(n)) if (0..=1).contains(&n) => volume = n as f64,
            ("volume", LuaValue::Number(n)) if (0.0..=1.0).contains(&n) => volume = n,
            ("volume", other) => return Err(rt(t!("sound.bad_volume", value = format!("{other:?}")))),
            (other, _) => return Err(rt(t!("sound.bad_key", key = other))),
        }
    }
    Ok(volume)
}

pub fn install(lua: &Lua, porchr: &Table, sounds: &Rc<RefCell<Sounds>>) -> mlua::Result<()> {
    let t = lua.create_table()?;
    let so = sounds.clone();
    t.set(
        "load",
        lua.create_function(move |_, path: String| {
            let mut g = so.borrow_mut();
            let dir = g.loading.as_ref().map(|(_, d)| d.clone());
            match resolve(&path, dir.as_deref()) {
                Ok(p) => {
                    g.next_file += 1;
                    let id = g.next_file;
                    let owner = g.loading.as_ref().map(|(i, _)| *i);
                    g.files.insert(id, (p, owner));
                    Ok((Some(id), None))
                }
                Err(e) => Ok((None, Some(e))),
            }
        })?,
    )?;
    let so = sounds.clone();
    t.set(
        "play",
        lua.create_function(move |_, (sound, opts): (LuaValue, Option<Table>)| {
            let volume = volume_of(opts)?;
            let mut g = so.borrow_mut();
            let file = match &sound {
                LuaValue::Integer(n) if *n > 0 => g.files.get(&(*n as u64)).map(|(p, _)| p.clone()).ok_or_else(|| t!("sound.no_sound", id = n).into_owned()),
                // 셈을 거친 번호(1.0)도
                LuaValue::Number(n) if *n > 0.0 && n.fract() == 0.0 => g.files.get(&(*n as u64)).map(|(p, _)| p.clone()).ok_or_else(|| t!("sound.no_sound", id = n).into_owned()),
                LuaValue::String(s) => {
                    let dir = g.loading.as_ref().map(|(_, d)| d.clone());
                    resolve(&s.to_string_lossy(), dir.as_deref())
                }
                other => Err(t!("sound.no_sound", id = other.type_name()).into_owned()),
            };
            match file.and_then(|f| g.play(&f, volume)) {
                Ok(id) => Ok((Some(id), None)),
                Err(e) => Ok((None, Some(e))),
            }
        })?,
    )?;
    let so = sounds.clone();
    t.set("stop", lua.create_function(move |_, id: u64| Ok(so.borrow_mut().stop(id)))?)?;
    let so = sounds.clone();
    t.set(
        "support",
        lua.create_function(move |lua, ()| {
            let r = lua.create_table()?;
            r.set("player", so.borrow().player.as_ref().map(|p| p.name))?;
            Ok(r)
        })?,
    )?;
    porchr.set("sound", t)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 명령 인자: afplay는 -v 0~1, paplay는 --volume 0~65536, aplay는 소리 크기 없이
    #[test]
    fn player_args() {
        let f = Path::new("/s/a.wav");
        let p = |name| Player { name, program: PathBuf::from(name) };
        assert_eq!(p("afplay").args(f, 0.5), vec!["-v", "0.5", "/s/a.wav"]);
        assert_eq!(p("afplay").args(f, 1.0), vec!["-v", "1", "/s/a.wav"]);
        assert_eq!(p("paplay").args(f, 0.5), vec!["--volume=32768", "/s/a.wav"]);
        assert_eq!(p("aplay").args(f, 0.2), vec!["-q", "/s/a.wav"]);
    }

    /// 가짜 명령으로: load(상대 경로는 읽는 중에만)·play(번호·경로)·opts 오류·stop·명령이 없을 때
    #[test]
    fn lua_api_with_fake_player() {
        let root = crate::testdir::TestDir::new("sound-lua");
        let log = root.join("log");
        let fake = root.join("fake-afplay");
        std::fs::write(&fake, format!("#!/bin/sh\necho \"$@\" >> '{}'\nsleep 5\n", log.display())).unwrap();
        std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(root.join("beep.wav"), b"RIFF").unwrap();
        let lua = Lua::new();
        let porchr = lua.create_table().unwrap();
        let sounds = Rc::new(RefCell::new(Sounds::with_player(Some(Player { name: "afplay", program: fake.clone() }))));
        install(&lua, &porchr, &sounds).unwrap();
        lua.globals().set("porchr", porchr).unwrap();
        sounds.borrow_mut().loading = Some((0, root.to_path_buf()));
        lua.load(
            r#"
            S = assert(porchr.sound.load("beep.wav"))
            BAD, WHY = porchr.sound.load("없음.wav")
            P1 = porchr.sound.play(S * 1.0, { volume = 0.25 })
            PLAYER = porchr.sound.support().player
            OK1 = pcall(porchr.sound.play, S, { volume = 2 })
            OK2 = pcall(porchr.sound.play, S, { loud = true })
            NOPE, NOPE_WHY = porchr.sound.play(99)
            "#,
        )
        .exec()
        .unwrap();
        sounds.borrow_mut().loading = None;
        let g = lua.globals();
        assert!(g.get::<LuaValue>("BAD").unwrap().is_nil());
        assert!(g.get::<String>("WHY").unwrap().contains("없음.wav"));
        assert_eq!(g.get::<String>("PLAYER").unwrap(), "afplay");
        assert!(!g.get::<bool>("OK1").unwrap() && !g.get::<bool>("OK2").unwrap(), "opts 오류는 Lua 오류");
        assert!(g.get::<LuaValue>("NOPE").unwrap().is_nil() && g.get::<String>("NOPE_WHY").unwrap().contains("99"));
        // 읽은 뒤에는 상대 경로를 못 쓴다, 절대 경로는 된다
        let abs = root.join("beep.wav").to_string_lossy().into_owned();
        lua.load(format!("R1, R1_WHY = porchr.sound.play('beep.wav'); P2 = porchr.sound.play('{abs}')")).exec().unwrap();
        assert!(g.get::<LuaValue>("R1").unwrap().is_nil());
        let p1: u64 = g.get("P1").unwrap();
        let p2: u64 = g.get("P2").unwrap();
        assert_ne!(p1, p2);
        for _ in 0..50 {
            if std::fs::read_to_string(&log).map(|s| s.lines().count()).unwrap_or(0) >= 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let got = std::fs::read_to_string(&log).unwrap();
        assert!(got.lines().any(|l| l.starts_with("-v 0.25 ") && l.ends_with("/beep.wav")), "{got}");
        assert!(got.lines().any(|l| l.starts_with("-v 1 ")), "{got}");
        assert_eq!(sounds.borrow().playing(), 2);
        lua.load(format!("ST = porchr.sound.stop({p1}); ST2 = porchr.sound.stop({p1})")).exec().unwrap();
        assert!(g.get::<bool>("ST").unwrap() && !g.get::<bool>("ST2").unwrap());
        sounds.borrow_mut().stop_all();
        assert_eq!(sounds.borrow().playing(), 0);
    }

    /// 명령이 없으면 nil과 까닭, support().player는 nil
    #[test]
    fn no_player() {
        let root = crate::testdir::TestDir::new("sound-none");
        std::fs::write(root.join("a.wav"), b"RIFF").unwrap();
        let lua = Lua::new();
        let porchr = lua.create_table().unwrap();
        let sounds = Rc::new(RefCell::new(Sounds::with_player(None)));
        install(&lua, &porchr, &sounds).unwrap();
        lua.globals().set("porchr", porchr).unwrap();
        let abs = root.join("a.wav").to_string_lossy().into_owned();
        lua.load(format!("N, WHY = porchr.sound.play('{abs}'); P = porchr.sound.support().player")).exec().unwrap();
        let g = lua.globals();
        assert!(g.get::<LuaValue>("N").unwrap().is_nil());
        assert!(g.get::<String>("WHY").unwrap().contains("afplay"));
        assert!(g.get::<LuaValue>("P").unwrap().is_nil());
    }

    /// 한 번에 MAX_PLAYING개까지
    #[test]
    fn at_most_some_at_once() {
        let root = crate::testdir::TestDir::new("sound-max");
        let fake = root.join("fake");
        std::fs::write(&fake, "#!/bin/sh\nsleep 5\n").unwrap();
        std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let f = root.join("a.wav");
        std::fs::write(&f, b"RIFF").unwrap();
        let mut s = Sounds::with_player(Some(Player { name: "aplay", program: fake }));
        for _ in 0..MAX_PLAYING {
            s.play(&f, 1.0).unwrap();
        }
        assert!(s.play(&f, 1.0).unwrap_err().contains(&MAX_PLAYING.to_string()));
        drop(s);
    }
}
