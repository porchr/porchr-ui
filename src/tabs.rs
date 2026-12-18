//! 탭 동작 (porchr#46): 새 탭·옮기기·닫기. 탭마다 window 나눔·buffer 목록·지금 세션이 따로다 (splits.rs `TabRing`).
//!
//! - 다른 세션을 보이는 탭으로 가면 그 세션에 붙는다 (`Effect::AttachSession`: 탭은 이미 바뀌었고 app.rs가 붙은 뒤 포커스를 둔다).
//!   지금 세션이 없는 탭이면 welcome 상태로
//! - `tab_local` Lua 창(세션 트리)은 연 탭에 속한다: 탭을 떠나면 치워 두고 돌아오면 되살린다 (panel.rs `switch_tab`).
//!   다른 Lua 창(머리줄·답 창·buffer 줄·떠 있는 창)은 모든 탭에 그대로 (탭 아래 부품은 그 탭의 지금 세션을 따른다)
//! - 포커스는 탭마다 기억한다 (돌아오면 그 창이 아직 있으면 거기로)
//! - 새 탭은 맨 끝에, 탭을 닫으면 오른쪽 탭으로 (마지막 탭이면 왼쪽: vim과 같다). 마지막 탭을 닫으면 welcome

use crate::keymap::{Action, WinName};
use crate::splits::{canvas_name, Buf};
use crate::state::{Effect, UiState};
use std::path::PathBuf;

/// 새 탭에 보일 것
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewTab {
    /// welcome (세션이 없는 탭)
    Welcome,
    Session(String),
    Canvas(PathBuf),
}

impl UiState {
    /// 지금 탭 번호 (1부터)
    pub fn tab_index(&self) -> usize {
        self.tabs.at + 1
    }

    /// 탭 동작 (`tab.*`). 숫자 접두: `tab.next`는 그 번호의 탭 (vim `{count}gt`), `tab.prev`는 그만큼 앞 (`{count}gT`)
    pub(crate) fn tab_action(&mut self, a: Action, count: Option<usize>) -> Option<Effect> {
        let n = self.tabs.count();
        let at = self.tabs.at;
        match a {
            Action::TabNew => self.tab_new(NewTab::Welcome),
            Action::TabNext => match count {
                Some(c) => self.tab_select(c),
                None => self.tab_go((at + 1) % n),
            },
            Action::TabPrev => {
                let k = count.unwrap_or(1) % n;
                self.tab_go((at + n - k) % n)
            }
            Action::TabFirst => self.tab_go(0),
            Action::TabLast => self.tab_go(n - 1),
            Action::TabClose => self.tab_close(),
            Action::TabOnly => {
                if n < 2 {
                    self.notify(t!("tabs.no_other"));
                    return None;
                }
                self.tab_only();
                None
            }
            _ => None,
        }
    }

    /// `index`째(1부터) 탭으로 (`tab.select`, `{count}gt`, buffer 줄의 탭 번호)
    pub(crate) fn tab_select(&mut self, index: usize) -> Option<Effect> {
        match index.checked_sub(1).filter(|j| *j < self.tabs.count()) {
            Some(j) => self.tab_go(j),
            None => {
                self.notify(t!("tabs.no_tab", index = index));
                None
            }
        }
    }

    /// 코어와 끊겨 있으면 다른 세션에 붙을 수 없다: 그 탭으로 가지 않고 알린다 (탭만 바뀌고 대화는 앞 세션인 채로 남지 않게)
    fn can_enter(&mut self, session: &str) -> bool {
        if self.connected || session.is_empty() || session == self.session_id {
            return true;
        }
        self.warn(t!("tabs.disconnected"));
        false
    }

    /// 그 탭 목록에서 갈 수 없는 세션(지우는 중이거나 세션 목록에 없다)을 뺀다: 그 탭의 지금 세션이었으면 그 탭은 다른 세션이나 welcome
    fn prune_tab(&mut self, j: usize) {
        let sessions = &self.sessions;
        let Some(t) = self.tabs.get_mut(j) else { return };
        // 세션 목록을 아직 받지 않았으면 (켠 직후) 보지 않는다
        let dead = |id: &str| match sessions.get(id) {
            Some(i) => i.deleting,
            None => !sessions.list.is_empty(),
        };
        let gone: Vec<String> = t.list.iter().filter_map(|b| b.session()).chain(std::iter::once(t.session.as_str())).filter(|id| !id.is_empty() && dead(id)).map(String::from).collect();
        for id in gone {
            t.drop_session(&id);
        }
    }

    /// `j`째(0부터) 탭으로
    fn tab_go(&mut self, j: usize) -> Option<Effect> {
        if j == self.tabs.at {
            return None;
        }
        self.prune_tab(j);
        let session = self.tabs.get(j)?.session.clone();
        if !self.can_enter(&session) {
            return None;
        }
        let from = self.leave_tab();
        self.tabs.go(&mut self.tab, j);
        self.enter_tab(from, None)
    }

    /// 새 탭 (맨 끝)
    pub(crate) fn tab_new(&mut self, what: NewTab) -> Option<Effect> {
        let (t, focus) = match &what {
            NewTab::Welcome => (self.tab.sibling(""), WinName::INPUT),
            NewTab::Session(id) => (self.tab.sibling(id), WinName::INPUT),
            NewTab::Canvas(path) => {
                let mut t = self.tab.sibling("");
                let w = t.cur;
                t.show(w, Buf::Canvas(path.clone()));
                (t, canvas_name(w))
            }
        };
        if !self.can_enter(&t.session) {
            return None;
        }
        let from = self.leave_tab();
        self.tabs.open(&mut self.tab, t);
        self.enter_tab(from, Some(focus))
    }

    /// 지금 탭을 닫고 오른쪽 탭으로 (마지막 탭이면 왼쪽). 탭이 하나면 welcome으로 (마지막 window를 닫을 때와 같다)
    pub(crate) fn tab_close(&mut self) -> Option<Effect> {
        if self.tabs.count() < 2 {
            let in_win = self.tab.id_of(self.focus).is_some();
            return self.tab_reset(in_win);
        }
        let j = if self.tabs.at + 1 < self.tabs.count() { self.tabs.at + 1 } else { self.tabs.at - 1 };
        self.prune_tab(j);
        let session = self.tabs.get(j)?.session.clone();
        if !self.can_enter(&session) {
            return None;
        }
        let from = self.leave_tab();
        let closed = self.tabs.close(&mut self.tab)?;
        let e = self.enter_tab(from, None);
        self.forget_tab(&closed);
        e
    }

    /// 다른 탭 모두 닫기 (세션은 지우지 않는다)
    fn tab_only(&mut self) {
        for t in self.tabs.only() {
            self.forget_tab(&t);
        }
    }

    /// 닫은 탭의 붙은 Lua 창·canvas 본문 버퍼를 버린다
    fn forget_tab(&mut self, t: &crate::splits::Tab) {
        self.panels.borrow_mut().drop_tab(t.id);
        for id in t.canvas_wins() {
            self.canvas.forget_win(id);
        }
    }

    /// 탭을 떠나기 전: 포커스를 적고 canvas window의 본문 버퍼를 제자리에 둔다. 떠나는 탭 번호
    fn leave_tab(&mut self) -> u32 {
        self.use_body(WinName::TRANSCRIPT);
        self.tab.focus = Some(self.focus);
        self.tab.id
    }

    /// 탭에 들어온 뒤 (지금 탭은 이미 새 탭): 붙은 Lua 창을 맞추고, 포커스를 되찾고(`want`가 없으면 그 탭이 기억한 것), 다른 세션이면
    /// 붙는다
    fn enter_tab(&mut self, from: u32, want: Option<WinName>) -> Option<Effect> {
        self.panels.borrow_mut().switch_tab(from, self.tab.id);
        // ui-snapshot에서 되살린 탭: 남길 때 열려 있던 세션 트리 (porchr#79)
        self.take_reopen_tree();
        let remembered = self.tab.focus.take();
        let focus = want.or(remembered).unwrap_or(WinName::INPUT);
        if self.tab.session != self.session_id {
            self.entering_tab = Some(self.tab.session.clone()).filter(|s| !s.is_empty());
            return Some(Effect::AttachSession { id: self.tab.session.clone(), focus: Some(focus) });
        }
        // 같은 세션: 붙지 않고 포커스만 (그 창이 없으면 그 탭의 지금 window)
        let f = self.usable(focus);
        self.set_focus(f);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::splits::Split;
    use porchr_proto::SessionState::Idle;

    fn info(id: &str) -> porchr_proto::SessionInfo {
        crate::sessions::tests::info(id, Idle, 1, 1)
    }

    fn fresh() -> UiState {
        let mut s = UiState::new("s1".into(), "/".into(), None);
        s.ask_settle = std::time::Duration::ZERO;
        s
    }

    /// app.rs가 하는 일 흉내: 붙을 세션이 있으면 그 세션 상태로 (빈 id는 welcome), 포커스를 준 창으로
    fn attach(s: UiState, e: Option<Effect>) -> UiState {
        let mut s = s;
        if let Some(Effect::AttachSession { id, focus }) = e {
            let mut st = if id.is_empty() {
                s.for_welcome()
            } else {
                s.for_session(&info(&id))
            };
            if let Some(f) = focus {
                let f = st.usable(f);
                st.set_focus(f);
            }
            s = st;
        }
        s
    }

    fn act(s: UiState, a: Action) -> UiState {
        let mut s = s;
        let e = s.handle(a);
        attach(s, e)
    }

    #[test]
    fn new_tab_is_welcome_and_tabs_keep_their_session() {
        let mut s = fresh();
        s.set_focus(WinName::TRANSCRIPT);
        // 새 탭: welcome (세션을 떠난다), 맨 끝
        let e = s.handle(Action::TabNew);
        assert!(matches!(&e, Some(Effect::AttachSession { id, focus: Some(WinName::INPUT) }) if id.is_empty()), "{e:?}");
        let mut s = attach(s, e);
        assert!(s.welcome() && s.tab.welcome());
        assert_eq!((s.tabs.count(), s.tab_index()), (2, 2));
        assert_eq!(s.focus, WinName::INPUT, "새 탭은 입력창 (첫 글)");
        // 둘째 탭에 세션 s2 (welcome window가 그 세션으로)
        s.tab.show_session("s2");
        let mut s = s.for_session(&info("s2"));
        assert_eq!(s.tab.session, "s2");
        // 다음 탭은 돌아서 첫 탭: 그 탭의 세션 s1에 붙고 포커스는 그 탭에 있던 대화 창
        let e = s.handle(Action::TabNext);
        assert!(matches!(&e, Some(Effect::AttachSession { id, focus: Some(WinName::TRANSCRIPT) }) if id == "s1"), "{e:?}");
        let s = attach(s, e);
        assert_eq!((s.session_id.as_str(), s.tab_index(), s.focus), ("s1", 1, WinName::TRANSCRIPT));
        // 숫자 접두: 그 번호의 탭 (gt), 없는 번호는 알리기만
        let mut s = s;
        assert!(s.tab_action(Action::TabNext, Some(5)).is_none());
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("5")), "{:?}", s.notice);
        let s = {
            let e = s.tab_action(Action::TabNext, Some(2));
            attach(s, e)
        };
        assert_eq!((s.session_id.as_str(), s.tab_index()), ("s2", 2));
        // 앞 탭 (gT), 마지막·처음 탭
        let s = act(s, Action::TabPrev);
        assert_eq!(s.tab_index(), 1);
        let s = act(s, Action::TabLast);
        assert_eq!((s.tab_index(), s.session_id.as_str()), (2, "s2"));
        let s = act(s, Action::TabFirst);
        assert_eq!((s.tab_index(), s.session_id.as_str()), (1, "s1"));
        let tabs = crate::bufwin::tabs_json(&s);
        assert_eq!(tabs.as_array().map(Vec::len), Some(2));
        assert_eq!((tabs[0]["current"].as_bool(), tabs[1]["current"].as_bool()), (Some(true), Some(false)));
        assert_eq!((tabs[0]["session_id"].as_str(), tabs[1]["session_id"].as_str()), (Some("s1"), Some("s2")));
        assert_ne!(tabs[0]["id"], tabs[1]["id"]);
    }

    #[test]
    fn closing_goes_right_then_left_and_the_last_tab_is_welcome() {
        let mut s = fresh();
        // 탭 셋: s1 | welcome | s3 (새 탭은 첫 탭에서 열어도 맨 끝). 가운데에서 닫으면 오른쪽(s3)으로
        let e = s.tab_new(NewTab::Welcome);
        let s = attach(s, e);
        let mut s = act(s, Action::TabFirst);
        let e = s.tab_new(NewTab::Session("s3".into()));
        let s = attach(s, e);
        assert_eq!((s.tabs.count(), s.tab_index()), (3, 3), "맨 끝");
        let s = act(s, Action::TabPrev);
        assert!(s.welcome() && s.tab_index() == 2);
        let s = act(s, Action::TabClose);
        assert_eq!((s.tabs.count(), s.tab_index(), s.session_id.as_str()), (2, 2, "s3"));
        // 마지막 탭을 닫으면 왼쪽으로
        let s = act(s, Action::TabClose);
        assert_eq!((s.tabs.count(), s.tab_index(), s.session_id.as_str()), (1, 1, "s1"));
        // 탭이 하나면 welcome (buffer 목록도 비운다)
        let s = act(s, Action::TabClose);
        assert!(s.welcome() && s.tab.list.is_empty() && s.tabs.count() == 1);
    }

    #[test]
    fn the_last_window_closes_the_tab_when_there_are_others() {
        let dir = crate::testdir::TestDir::new("tabs");
        let p = crate::canvas::tests::canvas_file(&dir, "a.md", "# 가\n");
        let mut s = fresh();
        s.cwd = dir.display().to_string();
        s.set_focus(WinName::TRANSCRIPT);
        // canvas를 새 탭에 (gf 새 탭·고르기 창 Ctrl+T): 그 탭은 세션이 없고 canvas window에 포커스
        let e = s.open_canvas(p.clone(), crate::bufwin::Where::Tab);
        let s = attach(s, e);
        assert_eq!((s.tabs.count(), s.tab_index()), (2, 2));
        assert!(s.welcome(), "canvas만 있는 탭은 세션이 없다");
        let c = s.tab.cur;
        assert_eq!(s.focus, canvas_name(c));
        assert!(c > 1, "window 번호는 탭들이 같이 센다");
        assert_eq!(s.tab.root, Split::Leaf(c));
        // 그 탭의 마지막 window를 닫으면 탭을 닫고 (마지막 탭이라) 왼쪽 탭으로: 그 탭의 세션에 붙고 그 탭에 있던 포커스
        let s = act(s, Action::WindowClose);
        assert_eq!((s.tabs.count(), s.session_id.as_str(), s.focus), (1, "s1", WinName::TRANSCRIPT));
        assert!(s.canvas.bodies.get(&c).is_none(), "닫은 탭의 canvas 본문 버퍼는 버린다");
    }

    #[test]
    fn canvas_bodies_of_other_tabs_stay() {
        let dir = crate::testdir::TestDir::new("tabs");
        let p = crate::canvas::tests::canvas_file(&dir, "a.md", &(1..=40).map(|i| format!("줄 {i}\n\n")).collect::<String>());
        let mut s = fresh();
        // welcome 탭에서도 열게: 그 폴더의 세션을 안다
        let mut me = crate::sessions::tests::info("s1", porchr_proto::SessionState::Idle, 1, 1);
        me.cwd = dir.display().to_string();
        s.sessions.set_all(vec![me]);
        s.set_focus(WinName::TRANSCRIPT);
        s.open_canvas(p.clone(), crate::bufwin::Where::Right);
        let c = canvas_name(2);
        assert_eq!(s.focus, c);
        crate::view::screen(&mut s, 80, 20);
        s.vi_normal = true;
        s.handle(Action::Motion(crate::edit::Motion::LastLine));
        let row = s.body.row_of(s.body.cursor());
        assert!(row > 0);
        // 다른 탭에 갔다 와도 그 canvas window의 커서 그대로 (window 번호가 겹치지 않는다)
        let e = s.tab_new(NewTab::Welcome);
        let mut s = attach(s, e);
        s.open_canvas(p.clone(), crate::bufwin::Where::Here);
        assert_ne!(s.focus, c, "새 탭의 canvas window는 다른 이름");
        let s = act(s, Action::TabPrev);
        assert_eq!(s.focus, c, "그 탭에 있던 포커스");
        assert_eq!(s.body.row_of(s.body.cursor()), row);
    }

    #[test]
    fn deleted_sessions_leave_other_tabs() {
        let mut s = fresh();
        let e = s.tab_new(NewTab::Session("s2".into()));
        let mut s = attach(s, e);
        assert_eq!(s.session_id, "s2");
        // 첫 탭의 세션 s1을 다른 곳에서 지웠다: 첫 탭은 세션이 없어진다 (그 탭으로 가면 welcome)
        s.remove_session("s1");
        let first = s.tabs.get(0).unwrap();
        assert!(first.welcome() && first.list.is_empty());
        let s = act(s, Action::TabFirst);
        assert!(s.welcome(), "세션이 없어진 탭은 welcome");
    }

    /// 지우는 중이거나 세션 목록에 없는 세션의 탭으로 가면 그 탭에서 그 세션을 빼고 간다 (붙지 못해 앞 탭의 세션이 들어가지 않게)
    #[test]
    fn entering_a_tab_drops_sessions_that_cannot_be_shown() {
        let mut s = fresh();
        let gone = porchr_proto::SessionInfo { deleting: true, ..info("s2") };
        s.sessions.set_all(vec![info("s1"), gone, info("s3")]);
        let e = s.tab_new(NewTab::Session("s2".into()));
        let mut s = attach(s, e);
        s.tab.show_session("s3");
        let mut s = s.for_session(&info("s3"));
        s.tab.show_session("s2");
        let s = attach(s, Some(Effect::AttachSession { id: "s2".into(), focus: None }));
        let s = act(s, Action::TabFirst);
        assert_eq!(s.session_id, "s1");
        // 둘째 탭: s2(지우는 중)는 빼고 그 탭에서 앞서 본 s3으로
        let mut s = s;
        let e = s.handle(Action::TabNext);
        assert!(matches!(&e, Some(Effect::AttachSession { id, .. }) if id == "s3"), "{e:?}");
        assert_eq!(s.entering_tab.as_deref(), Some("s3"), "붙지 못하면 app.rs가 이 탭에서 그 세션을 뺀다");
        assert!(!s.tab.list.contains(&Buf::Session("s2".into())));
        // 세션 목록에 없는 세션만 남은 탭은 welcome
        let mut s = attach(s, e);
        s.sessions.set_all(vec![info("s1")]);
        let s = act(s, Action::TabFirst);
        let mut s = s;
        let e = s.handle(Action::TabNext);
        assert!(matches!(&e, Some(Effect::AttachSession { id, .. }) if id.is_empty()), "{e:?}");
        assert!(s.entering_tab.is_none(), "welcome으로 가는 것은 실패하지 않는다");
    }

    #[test]
    fn attached_lua_windows_belong_to_their_tab() {
        let mut s = fresh();
        let side = WinName::intern("side");
        let bar = WinName::intern("bar");
        {
            let mut p = s.panels.borrow_mut();
            let b = p.buf_create();
            p.win_open("side", b, crate::panel::WinCfg { tab_local: true, ..Default::default() }, None).unwrap();
            // 그냥 붙은 창 (머리줄·buffer 줄처럼): 모든 탭에
            p.win_open("bar", b, Default::default(), None).unwrap();
        }
        let first = s.tab.id;
        let e = s.tab_new(NewTab::Welcome);
        let s = attach(s, e);
        assert_eq!(s.panels.borrow().stashed_names(first), vec![side]);
        assert!(s.panels.borrow().win(side).is_none(), "다른 탭의 붙은 창은 찾지 못한다");
        assert!(s.panels.borrow().win(bar).is_some(), "tab_local이 아닌 창은 모든 탭에 그대로");
        // 새 탭에서 같은 이름의 창을 연다 (탭마다 따로)
        {
            let mut p = s.panels.borrow_mut();
            let b = p.buf_create();
            p.win_open("side", b, crate::panel::WinCfg { tab_local: true, ..Default::default() }, None).unwrap();
        }
        let s = act(s, Action::TabPrev);
        assert!(s.panels.borrow().win(side).is_some(), "그 탭으로 돌아오면 되살아난다");
        assert_eq!(s.panels.borrow().stashed_names(s.tabs.get(1).unwrap().id), vec![side]);
        // 다른 탭 모두 닫기: 그 탭의 창은 버린다
        let mut s = s;
        let other = s.tabs.get(1).unwrap().id;
        s.handle(Action::TabOnly);
        assert_eq!(s.tabs.count(), 1);
        assert!(s.panels.borrow().stashed_names(other).is_empty());
        assert!(s.panels.borrow().win(side).is_some(), "지금 탭의 창은 남는다");
        s.handle(Action::TabOnly);
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("다른 탭")), "{:?}", s.notice);
    }
}
