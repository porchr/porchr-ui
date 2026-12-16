//! tmux 패인 표시 `@pane-is-vim`: nvim식 조작(`porchr.opt.tmux_pane_is_vim`, porchr-nvim이 켠다)으로 tmux 안에서 돌면 이 패인에
//! 사용자 옵션 `@pane-is-vim`을 1로 두고, 끝나거나 화면을 바깥 프로그램(`$EDITOR`, 로그인)에 넘기는 동안은 0으로 둔다.
//! smart-splits.nvim의 tmux 백엔드가 nvim 패인에 두는 것과 같은 이름·값이라, 사용자 tmux 설정이 `if -F "#{@pane-is-vim}"`으로
//! Ctrl+h/j/k/l을 이 패인에 넘길지 고른다. 모드 없는 normal 조작은 그 키를 창 이동에 쓰지 않으니 표시하지 않는다 (tmux가 패인을 옮긴다).
//!
//! - 켤 때 이미 1이면 바깥 프로그램(같은 패인의 nvim 등)이 표시한 것이라 건드리지 않는다 (끝날 때도. smart-splits와 같다)
//! - 표시는 `tmux set-option -p -t $TMUX_PANE @pane-is-vim 1|0`, 읽기는 `show-options -pqv`. tmux 밖이거나 `TMUX_PANE`이 없으면 아무것도
//!   하지 않는다. `TMUX_PANE`을 물려받았어도 그 패인의 tty가 porchr-ui의 tty가 아니면(tmux 안에서 `open -na Ghostty`로 띄운 창 등) 두지 않는다
//!   (띄운 쪽 셸 패인의 Ctrl+h/j/k/l을 막지 않게). 가장자리 window에서 tmux 패인으로 넘기기(app.rs)도 같은 판정을 거친다
//!   (띄운 쪽 tmux 세션의 활성 패인을 보이지 않게 옮기지 않게): 켤 때 본 판정을 쓰고, 없으면 넘길 때 보고 맞은 것만 기억한다 ([`nav_pane`])
//! - tmux 부르기는 한도를 둔다 (끝낼 때 tmux가 답하지 않아도 porchr-ui가 남지 않게)

/// tmux에 묻고 쓰기 (시험은 가짜)
pub trait Tmux {
    /// 패인의 `@pane-is-vim` 값 (없으면 빈 글)
    fn show(&self, pane: &str) -> Option<String>;
    fn set(&self, pane: &str, on: bool);
    /// 패인의 tty (`#{pane_tty}`)
    fn pane_tty(&self, pane: &str) -> Option<String>;
    /// porchr-ui의 tty (표준 입력)
    fn my_tty(&self) -> Option<String>;
}

pub struct RealTmux;

/// tmux 부르기의 한도 (켤 때·끝낼 때 tmux가 답하지 않으면 그만둔다)
const LIMIT: std::time::Duration = std::time::Duration::from_millis(300);

/// tmux를 부르고 한도까지만 기다린다: 끝났으면 성공한 때의 출력, 아니면 끄고 None
pub(crate) fn tmux_bounded(args: &[&str]) -> Option<String> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("tmux").args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let until = std::time::Instant::now() + LIMIT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < until => std::thread::sleep(std::time::Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let out = child.wait_with_output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

impl Tmux for RealTmux {
    fn show(&self, pane: &str) -> Option<String> {
        tmux_bounded(&["show-options", "-pqv", "-t", pane, "@pane-is-vim"])
    }

    fn set(&self, pane: &str, on: bool) {
        set_now(pane, on);
    }

    fn pane_tty(&self, pane: &str) -> Option<String> {
        tmux_bounded(&["display", "-p", "-t", pane, "#{pane_tty}"]).filter(|t| !t.is_empty())
    }

    fn my_tty(&self) -> Option<String> {
        // SAFETY: ttyname는 표준 입력이 tty면 정적 버퍼의 C 글을, 아니면 NULL을 돌려준다. 바로 베낀다
        let p = unsafe { libc::ttyname(libc::STDIN_FILENO) };
        (!p.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned())
    }
}

/// 표시를 바로 쓴다 (신호·패닉으로 끝날 때도 부른다: 한도까지만 기다린다)
pub fn set_now(pane: &str, on: bool) {
    let _ = tmux_bounded(&["set-option", "-p", "-t", pane, "@pane-is-vim", if on { "1" } else { "0" }]);
}

/// 지금 1로 둔 패인 (신호·패닉으로 끝날 때 [`release_now`]가 끈다: 그 길은 [`PaneMark`]에 닿지 못한다)
static ON: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn note(pane: Option<&str>) {
    if let Ok(mut g) = ON.lock() {
        *g = pane.map(String::from);
    }
}

/// 신호(SIGHUP·SIGTERM)·패닉으로 끝날 때: 1로 둔 표시가 있으면 0으로 (남으면 다음 porchr-ui가 바깥 것으로 보고 두어, 그 패인에서 normal 조작·셸의
/// Ctrl+h/j/k/l을 tmux가 패인 이동으로 쓰지 못한다)
pub fn release_now() {
    let pane = ON.lock().ok().and_then(|mut g| g.take());
    if let Some(p) = pane {
        set_now(&p, false);
    }
}

/// porchr-ui가 도는 tmux 패인: `tmux_pane`(`TMUX_PANE`)의 tty가 porchr-ui의 tty일 때만. 물려받은 `TMUX_PANE`(tmux 안 셸에서 띄운
/// 다른 터미널 창)이거나 모르면 None
pub fn own_pane(tmux_pane: Option<String>, t: &dyn Tmux) -> Option<String> {
    let pane = tmux_pane.filter(|p| !p.is_empty())?;
    match (t.pane_tty(&pane), t.my_tty()) {
        (Some(a), Some(b)) if a == b => Some(pane),
        _ => None,
    }
}

/// 가장자리 window에서 tmux 패인으로 넘길 패인 ([`own_pane`]): 켤 때 표시를 두며 본 판정이 있으면 그것, 앞서 맞은 판정(`known`)이 있으면
/// 그것, 아니면 지금 본다. 맞으면 기억하고, 못 보면(tmux가 한도 안에 답하지 않았다) 기억하지 않아 다음 넘기기에 다시 본다
pub fn nav_pane(mark: &PaneMark, known: &mut Option<String>, env: Option<String>, t: &dyn Tmux) -> Option<String> {
    if let Some(p) = mark.here.clone().or_else(|| known.clone()) {
        return Some(p);
    }
    let p = own_pane(env, t);
    known.clone_from(&p);
    p
}

/// 이 porchr-ui가 둔 표시
#[derive(Debug, Default)]
pub struct PaneMark {
    /// 표시를 둔 패인 (두지 않았으면 None)
    pane: Option<String>,
    /// 지금 1로 두었나
    on: bool,
    /// 켤 때 본 porchr-ui의 패인 (그 패인의 tty가 porchr-ui의 tty였다. 바깥이 이미 1로 둬서 표시를 두지 않았어도): 가장자리 넘기기가 쓴다
    here: Option<String>,
}

impl PaneMark {
    /// 켤 때: `want`(nvim식 조작)이고 tmux 안이면 1로 둔다. 그 패인의 tty가 porchr-ui의 tty가 아니면(물려받은 `TMUX_PANE`) 두지 않는다.
    /// 이미 1이면 바깥 것이라 두지 않는다
    pub fn claim(want: bool, tmux_pane: Option<String>, t: &dyn Tmux) -> Self {
        let Some(pane) = own_pane(tmux_pane.filter(|_| want), t) else { return Self::default() };
        let here = Some(pane.clone());
        if t.show(&pane).as_deref() == Some("1") {
            return Self { here, ..Self::default() };
        }
        t.set(&pane, true);
        note(Some(&pane));
        Self { pane: Some(pane), on: true, here }
    }

    /// 이 환경의 tmux 패인 (`TMUX`와 `TMUX_PANE`이 있을 때)
    pub fn env_pane() -> Option<String> {
        std::env::var_os("TMUX")?;
        std::env::var("TMUX_PANE").ok()
    }

    /// 끝날 때·화면을 넘길 때: 0으로
    pub fn release(&mut self, t: &dyn Tmux) {
        if let (Some(p), true) = (&self.pane, self.on) {
            t.set(p, false);
            self.on = false;
            note(None);
        }
    }

    /// 화면을 돌려받았다: 다시 1로
    pub fn reclaim(&mut self, t: &dyn Tmux) {
        if let (Some(p), false) = (&self.pane, self.on) {
            t.set(p, true);
            self.on = true;
            note(Some(p));
        }
    }

    /// 둔 패인 (둔 것이 있으면)
    pub fn owned(&self) -> Option<String> {
        self.pane.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake {
        value: RefCell<String>,
        log: RefCell<Vec<String>>,
        /// (패인의 tty, porchr-ui의 tty)
        ttys: RefCell<(Option<String>, Option<String>)>,
        /// 패인의 tty를 물은 수
        asked: std::cell::Cell<usize>,
    }

    impl Default for Fake {
        fn default() -> Self {
            let tty = Some("/dev/ttys003".to_string());
            Fake { value: RefCell::default(), log: RefCell::default(), ttys: RefCell::new((tty.clone(), tty)), asked: Default::default() }
        }
    }

    impl Tmux for Fake {
        fn show(&self, _: &str) -> Option<String> {
            Some(self.value.borrow().clone())
        }
        fn set(&self, pane: &str, on: bool) {
            *self.value.borrow_mut() = if on { "1" } else { "0" }.into();
            self.log.borrow_mut().push(format!("{pane}={}", on as u8));
        }
        fn pane_tty(&self, _: &str) -> Option<String> {
            self.asked.set(self.asked.get() + 1);
            self.ttys.borrow().0.clone()
        }
        fn my_tty(&self) -> Option<String> {
            self.ttys.borrow().1.clone()
        }
    }

    /// nvim식 조작이면 1, 화면을 넘기는 동안 0, 돌려받으면 1, 끝나면 0. normal 조작·tmux 밖은 건드리지 않는다.
    /// 이미 1(바깥 nvim 등)이면 끝날 때도 그대로
    #[test]
    fn marks_the_pane_only_for_the_nvim_keymap() {
        let t = Fake::default();
        let noted = || ON.lock().unwrap().clone();
        let mut m = PaneMark::claim(true, Some("%3".into()), &t);
        assert_eq!(*t.value.borrow(), "1");
        assert_eq!(noted().as_deref(), Some("%3"), "신호·패닉으로 끝날 때 끌 패인");
        m.release(&t);
        assert_eq!(noted(), None);
        m.reclaim(&t);
        assert_eq!(noted().as_deref(), Some("%3"));
        m.release(&t);
        m.release(&t);
        assert_eq!(*t.log.borrow(), ["%3=1", "%3=0", "%3=1", "%3=0"]);
        assert_eq!(noted(), None);
        let t = Fake::default();
        PaneMark::claim(false, Some("%3".into()), &t).release(&t);
        PaneMark::claim(true, None, &t).release(&t);
        assert!(t.log.borrow().is_empty(), "normal 조작·tmux 밖");
        let t = Fake { value: RefCell::new("1".into()), ..Default::default() };
        let mut m = PaneMark::claim(true, Some("%3".into()), &t);
        m.release(&t);
        assert!(t.log.borrow().is_empty() && m.owned().is_none(), "바깥이 둔 표시는 건드리지 않는다");
        // 물려받은 TMUX_PANE: 그 패인의 tty가 내 tty가 아니면(tmux 안에서 띄운 다른 터미널 창) 두지 않는다. 모르면 두지 않는다
        for ttys in [(Some("/dev/ttys003".into()), Some("/dev/ttys009".into())), (None, Some("/dev/ttys009".into())), (Some("/dev/ttys003".into()), None)] {
            let t = Fake { ttys: RefCell::new(ttys), ..Default::default() };
            let m = PaneMark::claim(true, Some("%3".into()), &t);
            assert!(t.log.borrow().is_empty() && m.owned().is_none(), "다른 tty");
            // 가장자리 넘기기도 (조작과 상관없이)
            assert_eq!(own_pane(Some("%3".into()), &t), None, "다른 tty는 넘기지 않는다");
        }
        let t = Fake::default();
        assert_eq!(own_pane(Some("%3".into()), &t).as_deref(), Some("%3"), "같은 tty면 그 패인");
        assert_eq!(own_pane(None, &t), None, "tmux 밖");
        assert_eq!(own_pane(Some(String::new()), &t), None);
    }

    /// 가장자리 넘기기의 패인: 못 본 판정(tmux가 답하지 않았다)은 기억하지 않고 다음에 다시, 맞은 판정은 기억한다. 켤 때 표시를 두며 본
    /// 판정이 있으면(바깥이 이미 1로 둔 패인이라 표시를 두지 않았어도) tmux를 다시 부르지 않는다
    #[test]
    fn edge_navigation_pane_is_checked_until_known() {
        let tty = Some("/dev/ttys003".to_string());
        let t = Fake { ttys: RefCell::new((None, tty.clone())), ..Default::default() };
        let mut known = Default::default();
        let none = PaneMark::default();
        assert_eq!(nav_pane(&none, &mut known, Some("%3".into()), &t), None, "모르면 넘기지 않는다");
        *t.ttys.borrow_mut() = (tty.clone(), tty.clone());
        assert_eq!(nav_pane(&none, &mut known, Some("%3".into()), &t).as_deref(), Some("%3"), "못 본 판정은 다음에 다시 본다");
        let asked = t.asked.get();
        assert_eq!(nav_pane(&none, &mut known, Some("%3".into()), &t).as_deref(), Some("%3"));
        assert_eq!(t.asked.get(), asked, "맞은 판정은 기억한다");
        for value in ["", "1"] {
            let t = Fake { value: RefCell::new(value.into()), ..Default::default() };
            let mark = PaneMark::claim(true, Some("%5".into()), &t);
            let asked = t.asked.get();
            assert_eq!(nav_pane(&mark, &mut Default::default(), Some("%5".into()), &t).as_deref(), Some("%5"), "켤 때 본 판정 ({value:?})");
            assert_eq!(t.asked.get(), asked, "켤 때 본 판정이 있으면 다시 묻지 않는다 ({value:?})");
        }
    }
}
