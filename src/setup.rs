//! 처음 실행 창 (ADR-0024): 새 세션을 어떤 권한 모드로 띄울지 고른다. 엔진이 열고 답을 지키며, 그리기·키는 화면 플러그인
//! (porchr-code pickers, setup_api.rs). 이 파일은 창의 상태와 엔진 최소판(플러그인이 맡지 않을 때, view.rs)의 키다.
//!
//! - 켤 때 코어 `setup.get`이 "창이 필요하다"(설정 파일 값도 답도 없다)고 하면 뜬다. 동작 `setup.permission`(porchr-nvim
//!   `Space ap`)으로 다시 연다. 답은 코어가 state 폴더에 둔다 (`setup.set`). `porchr setup`과 같은 답이다
//! - 셋은 manual → auto → bypass (더 묻는 쪽부터), **처음에는 고른 줄이 없다** (추천 표시 없음, ADR-0024 P2).
//!   ↑↓·Ctrl+N/P나 1~3으로 고른 뒤 Enter. 고르지 않은 Enter는 아무것도 하지 않는다
//! - Esc는 닫기만 한다: 아무것도 기억하지 않는다. 답도 설정 파일 값도 없으면 다음에 켤 때 다시 묻고 그동안은 넘기지 않는다 (claude 자기
//!   설정). 있으면(동작으로 다시 연 창) 그대로다. 창의 안내 글은 [`EscDoes`]대로
//! - 다른 곳(다른 porchr-ui, `porchr setup`)에서 답하면 `setup.changed`가 온다. 켤 때 저절로 뜬 창이면 닫는다
//! - 창이 열려 있으면 모든 키를 먼저 받는다 (세션 찾기 창과 같다)
//! - 낮은 화면이면 덜 중요한 줄부터 빼고, 셋과 bypass 경고가 다 들어가지 않으면 까닭만 보이고 Esc만 받는다
//! - **조작 고르기 쪽** (로드맵 UP-7, ADR-0039): 처음 실행(권한 모드 답도 설정 파일 값도 없다)이고 `--plugin`도 `[ui] plugins`도 없으면
//!   같은 창이 먼저 깔린 조작 플러그인을 묻는다 (이름 차례, 처음엔 고른 줄 없음). 고르면 코어가 state 폴더에 남기고
//!   (`setup.keymap.set`) 플러그인을 다시 읽은 뒤 권한 모드 쪽을 연다. Esc는 기억하지 않고 이번에는 건너뛰어 권한 모드 쪽으로 (지금 읽은
//!   조작 그대로. 권한 모드에 답하면 처음 실행이 아니니 다음에 켤 때 조작은 묻지 않는다). 동작 `setup.keymap`으로 다시 연다
//!   (그때는 권한 모드 쪽으로 잇지 않고 Esc는 그대로 닫는다). 키·가드는 권한 모드 쪽과 같다

use crate::discover::{KeymapChoice, KeymapFrom};
use porchr_proto::AgentSetup;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Default)]
pub struct SetupWin {
    pub open: bool,
    /// 띄울 때 엔진이 붙이는 번호 (`porchr.setup.get().id`, setup_api.rs): 맡기·답이 지금 창 것인지 가린다
    pub id: u64,
    /// 고친 차례 (열기·바뀐 답·닫기마다 는다: `on_ui("setup")`)
    pub rev: u64,
    /// 켤 때 저절로 띄웠나 (다른 곳에서 답하면 닫는다)
    pub auto: bool,
    /// 보이는 에이전트 (0.1.0은 claude 하나)
    pub info: Option<AgentSetup>,
    /// 엔진 최소판의 고른 줄. 처음에는 없다
    pub cursor: Option<usize>,
    /// 엔진 최소판이 작아서 셋과 경고가 다 보이지 않는다 (그리기가 정한다). 그동안은 Esc만 받는다
    pub too_small: bool,
    /// 조작 고르기 쪽이면 그 쪽 (로드맵 UP-7, 그동안 `info`는 없다)
    pub keymap: Option<KeymapPage>,
    /// 닫은 쪽이 권한 모드 쪽으로 이어야 하는 조작 고르기 쪽이었다 (UiState가 한 번 꺼내 권한 모드 쪽을 연다)
    pub chain_pending: bool,
}

/// 처음 실행 창의 조작 고르기 쪽 (로드맵 UP-7)
#[derive(Debug, Clone, PartialEq)]
pub struct KeymapPage {
    /// 깔린 조작 플러그인 (이름 차례)
    pub choices: Vec<KeymapChoice>,
    /// 코어에 남은 답 (없으면 아직 고르지 않았다)
    pub answer: Option<String>,
    /// 지금 읽은 조작 플러그인의 이름
    pub loaded: Option<String>,
    /// 적은 것이 이기면 어디에 적었나 (`Cli`·`Config`): 창에 알린다 (고른 답은 그것을 지운 뒤에 쓰인다)
    pub forced: Option<KeymapFrom>,
    /// 답하거나 닫으면 권한 모드 쪽을 연다 (켤 때의 처음 실행)
    pub then_permission: bool,
}

/// Esc가 하는 일 (창의 안내 글, `porchr.setup.get().esc`). 닫기는 늘 아무것도 기억하지 않는다: 그 뒤가 어떻게 되는지만 다르다
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EscDoes {
    /// 권한 모드 답도 설정 파일 값도 없다(`needs_choice`): 다음에 켤 때 다시 묻는다 (그동안은 넘기지 않는다)
    Later,
    /// 켤 때의 조작 고르기 쪽: 이번에는 건너뛰고 권한 모드 쪽으로 (지금 읽은 조작 그대로). 권한 모드에 답하면 다음에 켤 때 조작은 묻지 않는다:
    /// 조작 쪽은 처음 실행에만 묻기 때문이다 (다시 고르기는 동작 `setup.keymap`·`porchr setup --keymap`)
    Skip,
    /// 답이나 설정 파일 값이 있는 권한 모드 쪽, 동작으로 연 조작 쪽: 지금 답·조작 그대로 닫는다
    Keep,
}

impl EscDoes {
    /// `porchr.setup.get().esc`의 값
    pub fn name(self) -> &'static str {
        match self {
            EscDoes::Later => "later",
            EscDoes::Skip => "skip",
            EscDoes::Keep => "keep",
        }
    }
}

/// 엔진 최소판의 키 하나 (setup_api.rs의 가드가 갈래를 본다)
#[derive(Debug, PartialEq)]
pub enum KeyOut {
    /// 아무것도 하지 않았다 (고르지 않은 Enter)
    Nothing,
    /// ↑↓·Ctrl+N/P로 골랐다
    Moved,
    /// 숫자로 골랐다
    Picked,
    /// 받지 않은 키 (치던 글자 등, 창이 작을 때의 Esc 밖 키)
    Ignored,
    /// 닫는다 (Esc: 아무것도 기억하지 않는다)
    Close,
    /// 이 답을 남기려 한다 (창은 아직 열려 있다: 가드가 받으면 닫는다): (에이전트, manual|auto|bypass)
    Answer(String, String),
}

impl SetupWin {
    /// 조작 고르기 쪽을 연다 (로드맵 UP-7). 고른 줄은 늘 비운다
    pub fn show_keymap(&mut self, page: KeymapPage, auto: bool, id: u64) {
        self.info = None;
        self.keymap = Some(page);
        self.open = true;
        self.auto = auto;
        self.cursor = None;
        self.id = id;
        self.chain_pending = false;
        self.rev += 1;
    }

    /// 창을 연다. 고른 줄은 늘 비운다 (다시 열어도 지금 답을 미리 고르지 않는다)
    pub fn show(&mut self, info: AgentSetup, auto: bool, id: u64) {
        self.keymap = None;
        self.chain_pending = false;
        self.info = Some(info);
        self.open = true;
        self.auto = auto;
        self.cursor = None;
        self.id = id;
        self.rev += 1;
    }

    pub fn close(&mut self) {
        self.chain_pending = self.open && self.keymap.as_ref().is_some_and(|k| k.then_permission);
        self.keymap = None;
        self.open = false;
        self.auto = false;
        self.cursor = None;
        self.rev += 1;
    }

    /// `setup.changed`: 보이는 에이전트 것이면 새로 하고, 켤 때 저절로 뜬 창이면 (이제 답이 있으니) 닫는다.
    /// 다른 에이전트의 답으로는 아무것도 하지 않는다
    pub fn update(&mut self, info: AgentSetup) {
        // 조작 고르기 쪽이 떠 있으면 그대로 (권한 모드 쪽은 그 뒤에 코어에서 다시 읽는다)
        if self.keymap.is_some() {
            return;
        }
        if self.info.as_ref().is_some_and(|i| i.agent != info.agent) {
            return;
        }
        let answered = !info.needs_choice;
        self.info = Some(info);
        self.rev += 1;
        if self.open && self.auto && answered {
            self.close();
        }
    }

    /// 조작 고르기 쪽의 지금 답이 바뀌었다 (`setup.changed`: 다른 곳에서 답했다). 보이는 "(지금)"만 고친다
    pub fn update_keymap(&mut self, answer: Option<String>) {
        if let Some(k) = self.keymap.as_mut().filter(|k| k.answer != answer) {
            k.answer = answer;
            self.rev += 1;
        }
    }

    /// Esc가 하는 일 ([`EscDoes`]): 조작 고르기 쪽은 권한 모드로 잇나, 권한 모드 쪽은 아직 정할 것이 있나 (`needs_choice`)
    pub fn esc_does(&self) -> EscDoes {
        match (&self.keymap, &self.info) {
            (Some(k), _) if k.then_permission => EscDoes::Skip,
            (Some(_), _) => EscDoes::Keep,
            (None, Some(i)) if i.needs_choice => EscDoes::Later,
            _ => EscDoes::Keep,
        }
    }

    fn rows(&self) -> usize {
        match &self.keymap {
            Some(k) => k.choices.len(),
            None => self.info.as_ref().map(|i| i.choices.len()).unwrap_or(0),
        }
    }

    pub fn key(&mut self, key: &KeyEvent) -> KeyOut {
        let n = self.rows();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // 다 보이지 않으면 Esc만: 잘려서 보이지 않는 줄(bypass와 그 경고)을 고르지 않게 (ADR-0024 P4)
        if self.too_small && key.code != KeyCode::Esc {
            return KeyOut::Ignored;
        }
        match key.code {
            KeyCode::Esc => {
                self.close();
                KeyOut::Close
            }
            KeyCode::Up => self.step(-1),
            KeyCode::Down => self.step(1),
            KeyCode::Char('p') if ctrl => self.step(-1),
            KeyCode::Char('n') if ctrl => self.step(1),
            KeyCode::Char(c @ '1'..='9') if !ctrl => {
                let i = c as usize - '1' as usize;
                if i < n {
                    self.cursor = Some(i);
                    return KeyOut::Picked;
                }
                KeyOut::Ignored
            }
            // 꾸밈 키가 붙은 Enter는 답이 아니다 (화면 플러그인 창이 묶은 것도 꾸밈 없는 Enter만)
            KeyCode::Enter if !key.modifiers.is_empty() => KeyOut::Ignored,
            // 조작 고르기 쪽의 답: 에이전트 이름은 비운다 (UiState::setup_answered가 쪽을 본다)
            KeyCode::Enter if self.keymap.is_some() => match (self.cursor, self.keymap.as_ref()) {
                (Some(i), Some(k)) => match k.choices.get(i) {
                    Some(c) => KeyOut::Answer(String::new(), c.name.clone()),
                    None => KeyOut::Nothing,
                },
                _ => KeyOut::Nothing,
            },
            KeyCode::Enter => match (self.cursor, self.info.as_ref()) {
                (Some(i), Some(info)) => match info.choices.get(i) {
                    Some(c) => KeyOut::Answer(info.agent.clone(), c.choice.clone()),
                    None => KeyOut::Nothing,
                },
                _ => KeyOut::Nothing,
            },
            _ => KeyOut::Ignored,
        }
    }

    /// 고른 줄이 없으면 ↓는 첫 줄, ↑는 마지막 줄부터. 끝에서는 멈춘다
    fn step(&mut self, d: isize) -> KeyOut {
        let n = self.rows();
        if n == 0 {
            return KeyOut::Ignored;
        }
        self.cursor = Some(match self.cursor {
            None if d > 0 => 0,
            None => n - 1,
            Some(i) => (i as isize + d).clamp(0, n as isize - 1) as usize,
        });
        KeyOut::Moved
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use porchr_proto::PermissionChoice;

    pub fn info(answer: Option<&str>) -> AgentSetup {
        AgentSetup {
            agent: "claude".into(),
            choices: ["manual", "auto", "bypass"]
                .into_iter()
                .map(|c| PermissionChoice { choice: c.into(), mode: c.into(), description: format!("{c} 설명"), agent_warning: None })
                .collect(),
            answer: answer.map(Into::into),
            config_value: None,
            effective: None,
            needs_choice: answer.is_none(),
            errors: vec![],
        }
    }

    fn k(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn nothing_is_chosen_at_first_and_enter_needs_a_choice() {
        let mut w = SetupWin::default();
        w.show(info(None), true, 1);
        assert_eq!(w.cursor, None, "추천 표시 없음");
        assert_eq!(w.key(&k(KeyCode::Enter)), KeyOut::Nothing);
        assert!(w.open, "고르지 않은 Enter는 아무것도 하지 않는다");
        assert_eq!(w.key(&k(KeyCode::Char('3'))), KeyOut::Picked);
        assert_eq!(w.cursor, Some(2));
        assert_eq!(w.key(&k(KeyCode::Char('9'))), KeyOut::Ignored);
        assert_eq!(w.cursor, Some(2), "없는 번호는 무시");
        assert_eq!(w.key(&k(KeyCode::Char('x'))), KeyOut::Ignored, "글자는 받지 않는다");
        assert_eq!(w.key(&k(KeyCode::Up)), KeyOut::Moved);
        assert_eq!(w.key(&k(KeyCode::Enter)), KeyOut::Answer("claude".into(), "auto".into()));
        assert!(w.open, "답은 가드가 받은 뒤에 닫는다 (UiState::setup_answered)");
    }

    #[test]
    fn arrows_and_ctrl_np_start_from_the_ends_and_stop_there() {
        let mut w = SetupWin::default();
        w.show(info(None), true, 1);
        w.key(&k(KeyCode::Down));
        assert_eq!(w.cursor, Some(0), "↓는 첫 줄부터");
        w.key(&KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
        assert_eq!(w.cursor, Some(0), "끝에서 멈춘다");
        w.show(info(Some("manual")), false, 2);
        assert_eq!(w.cursor, None, "다시 열어도 지금 답을 미리 고르지 않는다");
        w.key(&k(KeyCode::Up));
        assert_eq!(w.cursor, Some(2), "↑는 마지막 줄부터");
        w.key(&KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL));
        assert_eq!(w.cursor, Some(2));
    }

    #[test]
    fn esc_forgets_and_an_answer_elsewhere_closes_only_the_automatic_window() {
        let mut w = SetupWin::default();
        w.show(info(None), true, 1);
        w.key(&k(KeyCode::Char('1')));
        w.key(&k(KeyCode::Esc));
        assert!(!w.open && w.cursor.is_none(), "Esc는 닫기만");
        w.show(info(None), true, 1);
        w.update(info(Some("auto")));
        assert!(!w.open, "켤 때 뜬 창은 다른 곳에서 답하면 닫는다");
        w.show(info(Some("auto")), false, 2);
        w.key(&k(KeyCode::Char('1')));
        w.update(info(Some("bypass")));
        assert!(w.open, "손으로 연 창은 그대로");
        assert_eq!(w.info.as_ref().unwrap().answer.as_deref(), Some("bypass"), "보이는 답은 새로");
        assert_eq!(w.cursor, Some(0));
    }

    /// Esc가 하는 일 (안내 글, `porchr.setup.get().esc`): 닫기는 늘 아무것도 기억하지 않고, 그 뒤가 다르다
    #[test]
    fn esc_says_what_happens_next() {
        let page = |then_permission| KeymapPage { choices: vec![], answer: None, loaded: Some("porchr-nvim".into()), forced: None, then_permission };
        let mut w = SetupWin::default();
        w.show(info(None), true, 1);
        assert_eq!(w.esc_does(), EscDoes::Later, "권한 모드 답이 없으면 다음에 켤 때 다시 묻는다");
        w.show(info(None), false, 2);
        assert_eq!(w.esc_does(), EscDoes::Later, "동작으로 열어도 답이 없으면 다음에 다시");
        w.show(info(Some("auto")), false, 3);
        assert_eq!(w.esc_does(), EscDoes::Keep, "답이 있으면 바꾸지 않고 닫기만");
        w.show(info(None), false, 4);
        w.update(info(Some("auto")));
        assert_eq!(w.esc_does(), EscDoes::Keep, "떠 있는 동안 다른 곳에서 답하면 그 뒤로는 그대로 닫기");
        w.show_keymap(page(true), true, 5);
        assert_eq!(w.esc_does(), EscDoes::Skip, "켤 때의 조작 쪽은 이번만 건너뛰고 권한 모드로 (거기 답하면 다음에 켤 때 조작은 묻지 않는다)");
        w.show_keymap(page(false), false, 6);
        assert_eq!(w.esc_does(), EscDoes::Keep, "동작으로 연 조작 쪽은 지금 조작 그대로");
        assert_eq!([EscDoes::Later, EscDoes::Skip, EscDoes::Keep].map(EscDoes::name), ["later", "skip", "keep"]);
    }

    #[test]
    fn a_window_too_small_to_show_every_row_takes_only_esc() {
        let mut w = SetupWin::default();
        w.show(info(None), true, 1);
        w.too_small = true;
        for c in [KeyCode::Char('3'), KeyCode::Down, KeyCode::Up] {
            w.key(&k(c));
        }
        assert_eq!(w.cursor, None, "다 보이지 않으면 고르지 못한다 (검토 R4: 잘린 bypass를 고르지 않게)");
        w.cursor = Some(2);
        assert_eq!(w.key(&k(KeyCode::Enter)), KeyOut::Ignored, "고른 줄이 있어도 정하지 못한다");
        assert!(w.open);
        w.key(&k(KeyCode::Esc));
        assert!(!w.open, "Esc는 된다");
    }

    #[test]
    fn an_answer_for_another_agent_does_not_close_the_window() {
        let mut w = SetupWin::default();
        w.show(info(None), true, 1);
        let mut other = info(Some("auto"));
        other.agent = "codex".into();
        w.update(other);
        assert!(w.open, "다른 에이전트의 답으로는 닫지 않는다 (검토 R5)");
        assert_eq!(w.info.as_ref().unwrap().agent, "claude", "보이는 에이전트도 그대로");
    }
}
