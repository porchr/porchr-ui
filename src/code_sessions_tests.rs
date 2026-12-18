//! 화면 묶음 porchr-code의 세션 고르기·이름 바꾸기·세션 찾기 창 시험: pickers 플러그인의 sessions.lua·search.lua.
//! 옮기기 전 엔진 창(sessions.rs `Picker`·session_edit.rs·search_all.rs·view.rs `draw_picker`·`draw_rename`·`draw_search_all`)의 시험 기대를
//! 옮겼다. 엔진이 읽어 주는 것·부르는 동작은 search_api_tests.rs. 옆 저장소 porchr-code·porchr-nvim을 찾기대로 읽는다 (code_lists_tests.rs의 틀)
use super::code_lists_tests::T;
use super::*;
use crate::sessions::tests::{info, perm};
use porchr_proto::rpc::{SearchHit, SearchKind, SearchResult, SearchSpan};
use porchr_proto::SessionState::{AwaitingPermission, Idle, Running};
use unicode_width::UnicodeWidthStr;

/// 지금 세션(이름 있음) · 답을 기다리는 세션 · 턴이 도는 세션
fn sessions() -> UiState {
    let mut st = UiState::new("s1".into(), "/w".into(), None);
    let mut me = info("s1", Idle, 1, 5);
    me.title = Some("지금 세션 이름".into());
    let mut other = info("bbbbbbbb-2", AwaitingPermission, 2, 9);
    other.title = Some("다른 일".into());
    other.pending_permissions.push(perm("r"));
    st.sessions.set_all(vec![me, other, info("cccccccc-3", Running, 3, 7)]);
    st
}

fn key(c: KeyCode, m: KeyModifiers) -> KeyEvent {
    KeyEvent::new(c, m)
}

/// 화면 묶음 pickers의 이름 바꾸기 창이 바꾸는 세션 id
fn renaming(t: &T) -> Option<String> {
    super::code_lists_tests::renaming(&t.h)
}

/// 세션 고르기: 답을 기다리는 세션 → 턴이 도는 세션 → 최근 활동 순, 제목에 모든 세션 수, 지금 세션은 (지금), Enter는 그 세션으로, 줄은 화면 폭 안
#[test]
fn session_picker_orders_marks_and_switches() {
    let mut t = T::new(false, None, sessions());
    t.run("session.pick");
    let scr = t.frame();
    assert!(scr.contains("┌ 세션 고르기 (3개) "), "{scr}");
    for line in scr.lines() {
        assert!(UnicodeWidthStr::width(line) <= 100, "넘친 줄: {line}");
    }
    let row = |needle: &str| scr.lines().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle} 줄이 없다: {scr}"));
    assert!(scr.lines().nth(row("다른 일")).unwrap().contains("❯ ?1"), "답 대기가 맨 위, 처음 커서: {scr}");
    assert!(row("다른 일") < row("세션 cccccccc-3") && row("세션 cccccccc-3") < row("지금 세션 이름"), "답 대기 → 턴 중 → 최근: {scr}");
    assert!(scr.contains("지금 세션 이름 (지금)") && scr.contains("bbbbbbbb") && !scr.contains("bbbbbbbb · /w"), "지금 세션 표시, id 8자 (폴더는 머리 줄에): {scr}");
    assert!(scr.lines().nth(row("다른 일") - 1).unwrap().contains("│ /w"), "폴더 머리 줄이 묶음 맨 위: {scr}");
    assert!(scr.contains("↑↓ 고르기 · Enter 바꾸기 · Ctrl+T 새 탭에 · 글자로 거르기 · Esc 닫기"), "{scr}");
    assert_eq!(t.st.shown_cursor(), CursorShape::Bar, "거르는 줄에 막대 커서");
    let e = t.press("<CR>");
    assert_eq!(e, vec![Effect::SwitchSession("bbbbbbbb-2".into())]);
    assert!(!t.frame().contains("세션 고르기 ("), "고르면 닫힌다");
    // 지금 세션을 고르면 바꾸지 않는다
    t.run("session.pick");
    t.press("<Down><Down>");
    assert!(t.press("<CR>").is_empty(), "지금 세션이면 효과 없이 닫는다");
}

/// 폴더로 묶기 (porchr-code#1): 폴더마다 머리 줄 한 번·묶음 사이 빈 줄, sub는 main의 폴더 묶음에, 묶음끼리는 각 묶음 첫 줄의 차례(답 대기가 있는
/// 폴더가 위로), 커서는 머리 줄·빈 줄을 건너뛴다, 거르는 중에도 묶음 그대로(맞는 줄이 없는 묶음은 빠진다, 묶음 폴더 글로도)
#[test]
fn session_picker_groups_by_folder() {
    let mut st = UiState::new("a1".into(), "/w".into(), None);
    let mut a1 = info("a1", Idle, 1, 5);
    a1.cwd = "/w/alpha".into();
    let mut a2 = info("a2", Idle, 2, 3);
    a2.cwd = "/w/alpha".into();
    let mut sub = info("as", Idle, 3, 6);
    sub.cwd = "/w/alpha/deep".into();
    sub.parent_session_id = Some("a1".into());
    let mut b1 = info("b1", AwaitingPermission, 4, 1);
    b1.cwd = "/w/beta".into();
    b1.pending_permissions.push(perm("r"));
    let mut b2 = info("b2", Idle, 5, 4);
    b2.cwd = "/w/beta".into();
    st.sessions.set_all(vec![a1, a2, sub, b1, b2]);
    let mut t = T::new(false, None, st);
    t.run("session.pick");
    let scr = t.frame();
    let rows: Vec<&str> = scr.lines().skip_while(|l| !l.contains("세션 고르기 (5개)")).skip(2).take(9).collect();
    let has = |k: usize, needle: &str| rows.get(k).is_some_and(|l| l.contains(needle));
    assert!(has(0, "│ /w/beta"), "답 대기가 있는 폴더가 위:\n{scr}");
    assert!(has(1, "❯ ?1") && has(1, "세션 b1") && has(2, "세션 b2"), "묶음 안은 답 대기 → 최근:\n{scr}");
    assert!(rows[3].trim_matches(|c| c == ' ' || c == '│').is_empty(), "묶음 사이 빈 줄:\n{scr}");
    assert!(has(4, "│ /w/alpha") && !scr.contains("/w/alpha/deep"), "sub는 main의 폴더 묶음 (따로 묶지 않는다):\n{scr}");
    assert!(has(5, "세션 as") && has(6, "세션 a1") && has(7, "세션 a2"), "묶음 안 차례:\n{scr}");
    assert_eq!(scr.matches("/w/beta").count(), 1, "폴더는 머리 줄에 한 번:\n{scr}");
    t.press("<Down><Down>");
    let scr = t.frame();
    assert!(scr.lines().any(|l| l.contains("❯ ") && l.contains("세션 as")), "↓ 둘: 빈 줄·머리 줄을 건너뛴다:\n{scr}");
    t.press("<Up>");
    assert!(t.frame().lines().any(|l| l.contains("❯ ") && l.contains("세션 b2")), "↑: 앞 묶음 끝 세션");
    t.press("세션 a");
    let scr = t.frame();
    assert!(!scr.contains("/w/beta") && scr.contains("│ /w/alpha"), "거르기: 맞는 줄이 없는 묶음은 빠지고 묶음 그대로:\n{scr}");
    t.press("<C-c>beta");
    let scr = t.frame();
    // 지금 세션 이름은 머리줄에도 있다: 고르기 창 안의 줄로 본다
    let picker: String = scr.lines().skip_while(|l| !l.contains("세션 고르기 (")).take_while(|l| !l.contains("↑↓ 고르기")).collect::<Vec<_>>().join("\n");
    assert!(picker.contains("│ /w/beta") && picker.contains("세션 b1") && !picker.contains("세션 a1"), "폴더 글로도:\n{scr}");
    t.press("<C-c>alpha");
    assert!(t.frame().contains("세션 as"), "sub는 묶음 폴더 글로도 걸린다");
    let e = t.press("<Down><Down><CR>");
    assert_eq!(e, vec![Effect::SwitchSession("a2".into())], "커서 번호는 세션 줄만 센다: as → a1 → a2");
}

/// 넘치면 맨 위 줄에 그 묶음의 머리 줄 (머리 줄이 위로 밀려나도 보이는 세션의 폴더가 보이게), 반 화면은 보이는 세션 줄 수의 절반
#[test]
fn session_picker_keeps_the_group_header_when_scrolled() {
    let mut st = UiState::new("x".into(), "/w".into(), None);
    let mut list: Vec<porchr_proto::SessionInfo> = (0..30)
        .map(|k| {
            let mut i = info(&format!("a{k:02}"), Idle, k, 100 - k);
            i.cwd = "/w/alpha".into();
            i
        })
        .collect();
    let mut b = info("b00", Idle, 50, 1);
    b.cwd = "/w/beta".into();
    list.push(b);
    st.sessions.set_all(list);
    let mut t = T::new(false, None, st);
    t.ht = 20;
    t.run("session.pick");
    let picker = |t: &mut T| -> Vec<String> {
        t.frame().lines().skip_while(|l| !l.contains("세션 고르기 (")).skip(2).take_while(|l| !l.contains("↑↓ 고르기")).map(String::from).collect()
    };
    let rows = picker(&mut t);
    assert!(rows[0].contains("│ /w/alpha"), "처음엔 그 묶음 머리 줄: {rows:?}");
    t.press(&"<Down>".repeat(30));
    let rows = picker(&mut t);
    assert!(rows.iter().any(|r| r.contains("❯ ") && r.contains("세션 b00")), "맨 아래 세션: {rows:?}");
    t.press("<Up>");
    let rows = picker(&mut t);
    assert!(rows[0].contains("│ /w/alpha") && !rows.iter().any(|r| r.contains("/w/beta")), "넘쳐도 맨 위 줄은 보이는 세션의 묶음 머리 줄: {rows:?}");
    assert!(rows.iter().filter(|r| r.contains("/w/alpha")).count() == 1, "머리 줄은 한 번: {rows:?}");
    assert!(rows.iter().any(|r| r.contains("❯ ") && r.contains("세션 a29")), "커서 줄은 보인다: {rows:?}");
    // 반 화면: 보이는 세션 줄 수의 절반 (머리 줄은 세지 않는다)
    let shown = rows.iter().filter(|r| r.contains("세션 a")).count();
    t.press("<C-u>");
    let rows = picker(&mut t);
    let want = format!("세션 a{:02}", 29 - (shown / 2).max(1));
    assert!(rows.iter().any(|r| r.contains("❯ ") && r.contains(&want)), "Ctrl+U는 {want}: {rows:?}");
}

/// 맨 위 줄이 앞 묶음의 끝 세션이면 그대로 (머리 줄만 홀로 남기지 않는다), 낮은 화면(높이 4·5)에서도 커서 줄이 보인다
#[test]
fn session_picker_boundary_and_low_screens() {
    let mut st = UiState::new("x".into(), "/w".into(), None);
    let mut list: Vec<porchr_proto::SessionInfo> = vec![];
    for k in 0..3 {
        let mut i = info(&format!("a{k:02}"), Idle, k, 100 - k);
        i.cwd = "/w/alpha".into();
        list.push(i);
    }
    for k in 0..10 {
        let mut i = info(&format!("b{k:02}"), Idle, 10 + k, 50 - k);
        i.cwd = "/w/beta".into();
        list.push(i);
    }
    st.sessions.set_all(list);
    let mut t = T::new(false, None, st);
    t.ht = 12;
    t.run("session.pick");
    let picker = |t: &mut T| -> Vec<String> {
        t.frame().lines().skip_while(|l| !l.contains("세션 고르기 (")).skip(2).take_while(|l| !l.contains("↑↓ 고르기") && !l.contains("└")).map(String::from).collect()
    };
    t.press("<Down><Down><Down>");
    let rows = picker(&mut t);
    assert!(rows.iter().any(|r| r.contains("❯ ") && r.contains("세션 b00")), "{rows:?}");
    assert!(!rows.iter().any(|r| r.contains("│ /w/alpha")), "앞 묶음의 머리 줄만 홀로 남기지 않는다: {rows:?}");
    assert!(rows[0].contains("세션 a02"), "맨 위 줄은 앞 묶음의 끝 세션 그대로: {rows:?}");
    t.press("<Esc>");
    for ht in [4u16, 5, 6] {
        t.ht = ht;
        t.frame();
        t.run("session.pick");
        for downs in [0usize, 1, 5, 12] {
            t.press("<C-c>");
            t.press(&"<Down>".repeat(downs));
            let scr = t.frame();
            let want = if downs < 3 { format!("세션 a{downs:02}") } else { format!("세션 b{:02}", downs - 3) };
            assert!(scr.lines().any(|l| l.contains("❯ ") && l.contains(&want)), "높이 {ht}, ↓ {downs}: 커서 줄 {want}이 보인다\n{scr}");
        }
        t.press("<Esc>");
    }
}

/// 거르기: 이름·폴더·id에 든 글 (대소문자 무시), 거르면 커서는 맨 위, 글자(nvim 모양에서 j k도)는 거르는 글, Ctrl+C 모두 지우기, Esc 닫기
#[test]
fn session_picker_filters_with_every_letter() {
    let mut t = T::new(true, None, sessions());
    t.run("session.pick");
    t.press("<Down>jk");
    let scr = t.frame();
    assert!(scr.contains("거르기 › jk") && scr.contains("맞는 세션이 없다"), "고르기 창이 열려 있으면 j/k도 거르기 글자다: {scr}");
    assert!(t.st.input.is_empty(), "입력창에는 가지 않는다");
    t.press("<C-c>CCCC");
    let scr = t.frame();
    assert!(scr.contains("❯ ") && scr.contains("세션 cccccccc-3") && !scr.contains("다른 일"), "id로 (대소문자 무시): {scr}");
    t.press("<C-c>다른");
    let scr = t.frame();
    // 지금 세션 이름은 머리줄에도 있다: 고르기 창의 줄 (지금)으로 본다
    assert!(scr.contains("다른 일") && !scr.contains("지금 세션 이름 (지금)"), "한글 이름으로: {scr}");
    t.press("<Esc>");
    assert!(!t.frame().contains("세션 고르기 ("), "Esc로 닫는다");
}

/// 이름 앞 출처 아이콘 (porchr#10): 이어받기 ⤷, fork(세션 fork·fork로 이어받기) ⑂, 앞 세션 쪽(forked_to)은 없다. nerd 아이콘이면 nf 글리프
#[test]
fn session_picker_shows_origin_icons() {
    let mut st = sessions();
    st.sessions.list[0].forked_to = vec!["bbbbbbbb-2".into()];
    st.sessions.list[1].forked_from = Some("s1".into());
    st.sessions.list[2].title = Some("바깥 이름".into());
    st.sessions.list[2].adopted_from = Some(porchr_proto::AdoptedFrom { agent_session_id: "dddd".into(), fork: false, title: None });
    let mut t = T::new(false, None, st);
    t.w = 120;
    t.run("session.pick");
    let scr = t.frame();
    assert!(scr.contains("⑂ 다른 일") && scr.contains("⤷ 바깥 이름") && !scr.contains("⑂ 지금"), "세션 고르기 창\n{scr}");
    t.press("<Esc>");
    t.st.sessions.list[2].adopted_from.as_mut().unwrap().fork = true;
    crate::icons::use_test_nerd(true);
    t.run("session.pick");
    let scr = t.frame();
    crate::icons::use_test_nerd(false);
    assert!(scr.contains("\u{f402} 다른 일") && scr.contains("\u{f402} 바깥 이름"), "nerd: fork로 이어받기도 fork 아이콘\n{scr}");
}

/// 지우는 중인 세션 (porchr#25): 상태 칸에 트리와 같은 지우기 아이콘 ✗가 도는 것보다 먼저, 이름은 흐리게. 쉬지만 백그라운드 작업이 남은
/// 세션(porchr#56)은 트리와 같은 ↻
#[test]
fn session_picker_marks_deleting_sessions() {
    let mut st = sessions();
    st.sessions.list[2].deleting = true;
    let mut t = T::new(false, None, st);
    t.run("session.pick");
    let scr = t.frame();
    assert!(scr.contains("✗  세션 cccccccc-3"), "지우는 중인 세션 줄\n{scr}");
    assert!(!scr.contains("✗  다른 일"), "다른 줄은 그대로\n{scr}");
    assert!(!scr.contains('↻'), "{scr}");
    let c: (String, String) = t.h.lua.load(r#"local c = require("porchr_code.pickers.common").state_chunk({ state = "idle", background_task_count = 3 }) return c[1], c[2]"#).eval().unwrap();
    assert_eq!(c, ("↻  ".into(), "StateIdle".into()));
}

/// 보는 세션이 바뀌면 그만둔다 (옮기기 전 엔진 창도 세션을 바꾸면 닫혔다)
#[test]
fn session_picker_closes_when_the_session_changes() {
    let mut t = T::new(false, None, sessions());
    t.run("session.pick");
    assert!(t.frame().contains("세션 고르기 ("));
    t.st.session_id = "bbbbbbbb-2".into();
    assert!(!t.frame().contains("세션 고르기 ("), "다른 세션을 보면 닫힌다");
}

/// 이름 바꾸기: 지금 이름으로 열고(제목에 세션 id 8자, 아래 안내), 고친 이름을 Enter로 (session.title.set), 그대로면·자동 이름을 비우면 아무것도
/// 하지 않는다, 사용자가 정한 이름을 비우면 자동 이름으로, 붙여 넣은 줄바꿈은 빈칸, Esc 그만두기, 글자는 입력창에 가지 않는다
#[test]
fn rename_window_submits_only_a_change() {
    let mut st = sessions();
    st.sessions.list[0].title = Some("첫 질문".into());
    st.sessions.list[0].title_source = Some(porchr_proto::TitleSource::Prompt);
    let mut t = T::new(false, None, st);
    t.run("session.rename");
    let scr = t.frame();
    assert_eq!(renaming(&t).as_deref(), Some("s1"), "인자가 없으면 지금 세션");
    assert!(scr.contains("┌ 세션 이름 바꾸기 s1 ") && scr.contains("│ 첫 질문"), "지금 이름으로 연다: {scr}");
    assert!(scr.contains("Enter 바꾸기 · 비우고 Enter면 자동 이름으로 · Esc 그만두기"), "{scr}");
    assert_eq!(t.st.shown_cursor(), CursorShape::Bar, "쓰는 동안 막대 커서");
    assert!(t.press("<CR>").is_empty(), "그대로면 아무것도 안 한다");
    assert!(renaming(&t).is_none(), "Enter로 닫는다");
    t.run("session.rename");
    t.key(key(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert!(t.press("<CR>").is_empty(), "자동 이름을 비우면 이미 자동 이름");
    t.run("session.rename");
    t.key(key(KeyCode::Char('u'), KeyModifiers::CONTROL));
    t.press("새 이름");
    assert!(t.st.input.is_empty(), "글자는 입력창에 가지 않는다");
    t.h.prompt_paste(&mut t.st, "\n붙임").expect("글 받는 줄에 붙인다");
    assert_eq!(t.press("<CR>"), vec![Effect::RenameSession { session_id: "s1".into(), title: Some("새 이름 붙임".into()) }], "줄바꿈은 빈칸");
    // 사용자가 정한 이름을 비우면 자동 이름으로
    t.st.sessions.list[0].title_source = Some(porchr_proto::TitleSource::User);
    t.run("session.rename");
    t.key(key(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert_eq!(t.press("<CR>"), vec![Effect::RenameSession { session_id: "s1".into(), title: None }]);
    t.run("session.rename");
    assert!(t.press("<Esc>").is_empty() && renaming(&t).is_none(), "Esc는 그만두기");
}

/// 이름 바꾸기 창의 세션: 트리·세션 정보 창이 주는 id, 목록에 없는 세션이면 알리기만, 보는 세션이 바뀌면 그만둔다
#[test]
fn rename_window_for_a_given_session() {
    let mut t = T::new(false, None, sessions());
    t.h.lua.load(r#"porchr.action("session.rename", { id = "cccccccc-3" })"#).exec().unwrap();
    t.frame();
    assert_eq!(renaming(&t).as_deref(), Some("cccccccc-3"));
    assert!(t.frame().contains("세션 이름 바꾸기 cccccccc"));
    assert_eq!(t.press("<C-c>"), vec![], "Ctrl+C도 그만두기");
    t.h.lua.load(r#"porchr.action("session.rename", { id = "없는-세션" })"#).exec().unwrap();
    let _ = t.h.drain(&mut t.st);
    assert!(renaming(&t).is_none() && t.notices().iter().any(|m| m == "세션이 없다"), "{:?}", t.notices());
    t.run("session.rename");
    t.st.session_id = "bbbbbbbb-2".into();
    t.frame();
    assert!(renaming(&t).is_none(), "다른 세션을 보면 닫힌다");
}

/// 이름 창이 넘칠 때: 커서는 보인 글자 바로 뒤, 넓은 글자를 반만 그리거나 커서 글자를 …로 가리지 않는다
#[test]
fn rename_window_cursor_with_wide_text() {
    let mut st = sessions();
    st.sessions.list[0].title = Some("가나다라마바사아자차카타파하거너더러머버".into());
    let mut t = T::new(false, None, st);
    (t.w, t.ht) = (40, 12);
    t.run("session.rename");
    let cell = |t: &mut T, dx: i32| -> String {
        let (_, cur) = t.draw();
        let p = cur.unwrap();
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(t.w, t.ht)).unwrap();
        term.draw(|f| crate::view::draw(f, &mut t.st)).unwrap();
        let b = term.backend().buffer().clone();
        b.cell(((p.x as i32 + dx) as u16, p.y)).map(|c| c.symbol().to_string()).unwrap_or_default()
    };
    let (l1, l2) = (cell(&mut t, -1), cell(&mut t, -2));
    assert!(l2 == "버" || l1 == "버", "끝이면 커서 바로 왼쪽이 마지막 글자: {l2:?} {l1:?}");
    for _ in 0..3 {
        t.key(key(KeyCode::Left, KeyModifiers::NONE));
    }
    assert_eq!(cell(&mut t, 0), "러", "커서 글자가 보인다 (…로 가리지 않는다)");
}

// ── 세션 찾기 ──

fn hit(session: &str, seq: Option<u64>, kind: SearchKind, snippet: &str, start: usize, end: usize) -> SearchHit {
    SearchHit {
        session_id: session.into(),
        seq,
        kind,
        ts: 1_793_000_000_000,
        cwd: "/w".into(),
        title: Some("코어가 아는 이름".into()),
        parent_tool_call_id: None,
        snippet: snippet.into(),
        matches: vec![SearchSpan { start, end }],
    }
}

/// 쌓인 일 중 세션 찾기의 fetch: (콜백 번호, 말, 폴더)
fn asked(e: &[Effect]) -> Option<(u64, String, Option<String>)> {
    e.iter().rev().find_map(|x| match x {
        Effect::Fetch { name, args, id } if name == "search" => {
            let p = crate::search_api::params(args).unwrap();
            Some((*id, p.query, p.cwd))
        }
        _ => None,
    })
}

/// 치고 멈춘 뒤 (멈춤을 1ms로 줄여 타이머를 부른다)
fn pause(t: &mut T) -> Vec<Effect> {
    std::thread::sleep(std::time::Duration::from_millis(5));
    let mut e = t.h.fire_timers(&mut t.st);
    t.frame();
    e.append(&mut t.effects);
    e
}

fn answer(t: &mut T, id: u64, r: Result<SearchResult, &str>) {
    let (ok, v) = match r {
        Ok(r) => (true, crate::search_api::result_json(&r)),
        Err(e) => (false, serde_json::json!(e)),
    };
    let more = t.h.callback(id, ok, Some(v), &mut t.st);
    assert!(more.is_empty(), "{more:?}");
}

fn search_t(nvim: bool) -> T {
    let t = T::new(nvim, None, sessions());
    t.h.lua.load(r#"require("porchr_code.pickers.search").DEBOUNCE = 1"#).exec().unwrap();
    t
}

/// 위에 입력 줄·아래 결과 줄, 치고 멈추면 묻는다(빈 말은 묻지 않는다), 결과 줄(시각·세션 이름·종류·앞뒤 글, ↳, 목록에 없는 세션은 id 8글자,
/// 넘치면 앞뒤 글을 잘라 찾은 말이 보이게), 더 있다·색인 중, 안내 줄, 찾은 말 칠하기, Ctrl+T 범위, 찾은 것 없음, 오류, 좁은 화면, 긴 말
#[test]
fn session_search_window_rows_scope_and_states() {
    let mut t = search_t(false);
    t.run("search.sessions");
    let scr = t.frame();
    assert!(scr.contains("┌ 세션 찾기 · 모든 세션 "), "제목에 범위: {scr}");
    assert!(scr.contains("│ 찾기 › "), "위에 입력 줄: {scr}");
    assert!(scr.contains("찾을 말을 친다"), "아직 묻지 않았으면 안내: {scr}");
    t.press("화면");
    assert!(asked(&t.effects).is_none(), "치는 동안은 묻지 않는다");
    assert!(t.frame().contains("찾는 중…"));
    let e = pause(&mut t);
    let (id, q, cwd) = asked(&e).expect("멈추면 묻는다");
    assert_eq!((q.as_str(), cwd), ("화면", None), "처음은 모든 세션");
    let mut sub = hit("bbbbbbbb-2", Some(9), SearchKind::Tool, "Bash for f in 화면", 14, 16);
    sub.parent_tool_call_id = Some("toolu_1".into());
    let mut other = hit("zzzzzzzz-9", Some(7), SearchKind::Output, "화면 칸을 늘린다", 0, 2);
    other.title = None;
    let long = format!("…{}화면{}…", "가".repeat(30), "나".repeat(60));
    let hits = vec![hit("s1", Some(3), SearchKind::User, "화면를 오른쪽 창에", 0, 2), sub, other, hit("cccccccc-3", Some(5), SearchKind::Ask, &long, 31, 33)];
    answer(&mut t, id, Ok(SearchResult { hits, more: true, indexing: true }));
    let scr = t.frame();
    for line in scr.lines() {
        assert!(UnicodeWidthStr::width(line) <= 100, "넘친 줄: {line}");
    }
    let when = crate::search_all::local_time(1_793_000_000_000);
    let row = |needle: &str| scr.lines().find(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle} 줄이 없다: {scr}")).to_string();
    let first = row("화면를 오른쪽 창에");
    assert!(first.contains(&format!("❯ {when}  지금 세션 이름")) && first.contains("질문"), "커서·시각·세션 이름(세션 목록의 이름)·종류: {first}");
    let sub = row("Bash for f in");
    assert!(sub.contains("다른 일") && sub.contains("↳도구"), "서브에이전트 안쪽은 ↳: {sub}");
    let other = row("화면 칸을 늘린다");
    assert!(other.contains("zzzzzzzz") && other.contains("출력"), "목록에 없는 세션은 id 앞 8글자: {other}");
    let ask = row("질문 창");
    let text = ask.trim_end().trim_end_matches('│').trim_end();
    assert!(ask.contains("가가") && ask.contains("화면") && text.ends_with('…'), "넘치면 앞뒤 글을 자르고, 찾은 말은 보이게 앞도 자른다: {ask}");
    assert!(scr.contains("더 있다") && scr.contains("색인을 따라잡는 중"), "{scr}");
    assert!(scr.contains("Enter 가기 · Ctrl+T 이 폴더 아래만 · Esc 닫기 · 1/4"), "안내 줄: {scr}");
    // 찾은 말을 칠한다 (글자 단위)
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    term.draw(|f| crate::view::draw(f, &mut t.st)).unwrap();
    let b = term.backend().buffer().clone();
    let search_bg = crate::theme::hl(crate::theme::Hl::Search).bg;
    let painted = |needle: &str| -> String {
        let y = scr.lines().position(|l| l.contains(needle)).unwrap() as u16;
        (0..100).filter_map(|x| b.cell((x, y))).filter(|c| Some(c.bg) == search_bg && !c.symbol().trim().is_empty()).map(|c| c.symbol().to_string()).collect()
    };
    assert_eq!(painted("화면를 오른쪽"), "화면", "첫 줄");
    assert_eq!(painted("Bash for f in"), "화면", "서브에이전트 줄");
    assert_eq!(painted("질문 창"), "화면", "잘린 줄도 그 자리");
    // 이 폴더 아래만 (바로 묻는다), 찾은 것 없음
    let e = t.key(key(KeyCode::Char('t'), KeyModifiers::CONTROL));
    let (id, _, cwd) = asked(&e).expect("Ctrl+T는 바로 묻는다");
    assert_eq!(cwd.as_deref(), Some("/w"), "지금 세션의 폴더 아래");
    answer(&mut t, id, Ok(SearchResult { hits: vec![], more: false, indexing: false }));
    let scr = t.frame();
    assert!(scr.contains("┌ 세션 찾기 · /w 아래 ") && scr.contains("찾은 것 없음") && scr.contains("Ctrl+T 모든 세션") && scr.contains("0/0"), "{scr}");
    assert!(!scr.contains("더 있다") && !scr.contains("색인을"), "{scr}");
    // 오류는 창 안 한 줄
    t.press("!");
    let (id, ..) = asked(&pause(&mut t)).unwrap();
    answer(&mut t, id, Err("찾지 못했다: 코어가 없다"));
    assert!(t.frame().contains("찾지 못했다: 코어가 없다"), "{}", t.frame());
    // 좁은 화면
    (t.w, t.ht) = (40, 16);
    for line in t.frame().lines() {
        assert!(UnicodeWidthStr::width(line) <= 40, "넘친 줄: {line}");
    }
    // 창보다 긴 말: 입력 줄은 끝(커서 쪽)이 보이고 앞은 …, 터미널 커서는 창 안
    (t.w, t.ht) = (60, 16);
    t.h.prompt_paste(&mut t.st, &format!("{}끝말", "가".repeat(80))).unwrap();
    let (scr, cur) = t.draw();
    let input = scr.lines().find(|l| l.contains("찾기 › ")).unwrap();
    assert!(input.contains("찾기 › …") && input.contains("끝말"), "말의 끝이 보인다: {input}");
    assert!(cur.unwrap().x < 60 - 2, "커서가 창 안 (테두리 앞): {cur:?}");
    t.press("<Esc>");
    assert!(!t.frame().contains("세션 찾기"), "닫으면 안 보인다");
}

/// 늦게 온 옛 답은 버린다, 다시 치면 다시 잰다, 빈 말은 묻지 않고 비운다, 닫기 전 멈추지 않은 말은 묻지 않는다
#[test]
fn session_search_drops_late_answers_and_empty_queries() {
    let mut t = search_t(false);
    t.run("search.sessions");
    t.press("코");
    let (old, ..) = asked(&pause(&mut t)).unwrap();
    t.press("끼");
    let (new, q, _) = asked(&pause(&mut t)).unwrap();
    assert_eq!(q, "코끼");
    answer(&mut t, old, Ok(SearchResult { hits: vec![hit("s1", Some(1), SearchKind::User, "옛 답", 0, 1)], more: false, indexing: false }));
    assert!(!t.frame().contains("옛 답"), "옛 답은 버린다");
    answer(&mut t, new, Ok(SearchResult { hits: vec![hit("s1", Some(1), SearchKind::User, "코끼리 답", 0, 2)], more: false, indexing: false }));
    assert!(t.frame().contains("코끼리 답"));
    t.key(key(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(asked(&pause(&mut t)).is_none(), "빈 말은 묻지 않는다");
    assert!(t.frame().contains("찾을 말을 친다") && !t.frame().contains("코끼리 답"), "비운다");
    t.press("하");
    t.press("<Esc>");
    assert!(asked(&pause(&mut t)).is_none(), "멈추기 전에 닫으면 묻지 않는다");
}

/// 닫아도 말·결과·커서는 남고 다시 열면 그대로 (다시 묻지 않는다). 오류였거나 색인 중이었으면 다시 묻는다. 보는 세션이 바뀌면 닫히고 말은 남는다
#[test]
fn session_search_keeps_its_state_and_asks_again_when_stale() {
    let mut t = search_t(false);
    t.run("search.sessions");
    t.press("말");
    let (id, ..) = asked(&pause(&mut t)).unwrap();
    let two = vec![hit("s1", Some(1), SearchKind::User, "말 하나", 0, 1), hit("s1", Some(2), SearchKind::User, "말 둘", 0, 1)];
    answer(&mut t, id, Ok(SearchResult { hits: two.clone(), more: false, indexing: false }));
    t.press("<Down><Esc>");
    let e = t.run("search.sessions");
    assert!(asked(&e).is_none(), "지난 것 그대로면 묻지 않는다");
    assert!(t.frame().contains("찾기 › 말") && t.frame().contains("Esc 닫기 · 2/2"), "말·결과·커서 그대로: {}", t.frame());
    t.press("<Esc>");
    // 색인 중이었으면 다시 연 때 다시 묻는다
    let e = t.run("search.sessions");
    let _ = e;
    t.press("<BS>말");
    let (id, ..) = asked(&pause(&mut t)).unwrap();
    answer(&mut t, id, Ok(SearchResult { hits: two, more: false, indexing: true }));
    t.press("<Esc>");
    let e = t.run("search.sessions");
    assert!(asked(&e).is_some(), "색인 중이라 덜 찾은 결과는 다시 묻는다");
    // 보는 세션이 바뀌면 닫히고 말은 남는다
    t.st.session_id = "bbbbbbbb-2".into();
    assert!(!t.frame().contains("세션 찾기"), "다른 세션을 보면 닫힌다");
    t.run("search.sessions");
    assert!(t.frame().contains("찾기 › 말"), "말은 남는다");
}

/// 세션 id로: 앞 4글자 이상이면 그 세션 줄이 맨 위에 (치는 대로 바로, 코어에 묻기 전), 시각은 마지막 활동, 앞자리를 칠한다, Enter로 그 세션으로.
/// 결과 줄 Enter는 search.go (다른 세션이면 바꾸고 그 seq가 오면 간다)
#[test]
fn session_search_id_rows_and_enter() {
    let mut t = search_t(false);
    t.run("search.sessions");
    t.press("bbb");
    assert!(!t.frame().contains("bbbbbbbb-2"), "세 글자는 세션 줄이 없다");
    t.press("b");
    let scr = t.frame();
    let row = scr.lines().find(|l| l.contains("bbbbbbbb-2")).unwrap_or_else(|| panic!("치는 대로 바로 세션 줄: {scr}")).to_string();
    let when = crate::search_all::local_time(9);
    assert!(row.contains(&format!("❯ {when}  다른 일")) && row.contains("세션") && row.contains("/w"), "맨 위·커서, 시각(마지막 활동)·이름·종류·폴더: {row}");
    assert!(!scr.contains("찾는 중"), "세션 줄이 있으면 빈 창 안내를 띄우지 않는다: {scr}");
    let (id, ..) = asked(&pause(&mut t)).unwrap();
    let mut other = hit("cccccccc-3", Some(3), SearchKind::User, "bbbb를 적은 글", 0, 4);
    other.title = None;
    answer(&mut t, id, Ok(SearchResult { hits: vec![other], more: false, indexing: false }));
    let scr = t.frame();
    let first = scr.lines().position(|l| l.contains("bbbbbbbb-2")).unwrap();
    let below = scr.lines().position(|l| l.contains("bbbb를 적은 글")).expect("기록 결과도 아래에");
    assert!(first < below && scr.contains("1/2"), "세션 줄이 기록 결과보다 위, 수는 세션 줄까지: {scr}");
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    term.draw(|f| crate::view::draw(f, &mut t.st)).unwrap();
    let b = term.backend().buffer().clone();
    let search_bg = crate::theme::hl(crate::theme::Hl::Search).bg;
    let painted: String = (0..100).filter_map(|x| b.cell((x, first as u16))).filter(|c| Some(c.bg) == search_bg).map(|c| c.symbol().to_string()).collect();
    assert_eq!(painted, "bbbb", "찾은 앞자리를 칠한다");
    assert_eq!(t.press("<CR>"), vec![Effect::SwitchSession("bbbbbbbb-2".into())], "Enter: 그 세션으로");
    assert!(!t.frame().contains("세션 찾기"));
    // 기록 결과: search.go (다른 세션이면 바꾸고, 고른 곳을 기다린다)
    t.run("search.sessions");
    t.press("<Down>");
    assert_eq!(t.press("<CR>"), vec![Effect::SwitchSession("cccccccc-3".into())]);
    assert_eq!(t.st.pending_hit.as_ref().map(|h| (h.session_id.as_str(), h.seq)), Some(("cccccccc-3", Some(3))), "그 seq가 오면 간다");
}

/// search.sessions{ text }(엔진 search.sessions_word가 커서 낱말로 부른다): 그 말로 바로 묻는다. 내장 키맵의 Ctrl+F도 창을 열고, 글자·Ctrl+T는
/// 창으로 (트리가 아니라 범위), Esc로 닫으면 원래 창
#[test]
fn session_search_from_a_word_and_the_builtin_keys() {
    let mut t = search_t(false);
    t.h.lua.load(r#"porchr.action("search.sessions", { text = "뭐였지" })"#).exec().unwrap();
    let e = t.h.drain(&mut t.st);
    t.frame();
    let mut e = e;
    e.append(&mut t.effects);
    assert_eq!(asked(&e).map(|x| x.1).as_deref(), Some("뭐였지"), "바로 묻는다");
    assert!(t.frame().contains("찾기 › 뭐였지"));
    t.press("<Esc>");
    // 엔진 search.sessions_word → 화면 플러그인의 search.sessions{text}
    t.st.input.set_text("porchr 검색 화면");
    t.st.input.set_cursor("porchr ".len());
    t.st.handle(crate::keymap::Action::SearchSessionsWord);
    let e = t.h.fire_ui(&mut t.st, ratatui::layout::Rect::new(0, 0, 100, 30));
    assert_eq!(asked(&e).map(|x| x.1).as_deref(), Some("검색"), "커서 낱말로: {e:?}");
    t.press("<Esc>");
    // 내장 키맵 (조작 플러그인 없음): Ctrl+F
    t.key(key(KeyCode::Char('f'), KeyModifiers::CONTROL));
    assert!(t.frame().contains("┌ 세션 찾기"), "내장 Ctrl+F로 세션 찾기 창");
    t.st.input.clear();
    t.press("<C-c>코끼리");
    assert!(t.frame().contains("찾기 › 코끼리") && t.st.input.is_empty(), "글자는 찾기 창으로");
    t.key(key(KeyCode::Char('t'), KeyModifiers::CONTROL));
    assert!(t.frame().contains("/w 아래"), "Ctrl+T는 트리가 아니라 범위");
    t.press("<Esc>");
    assert_eq!(t.st.focus, crate::keymap::WinName::INPUT, "창을 닫으면 원래 창");
}

/// 거르는 줄: BS는 글자 모음 하나(결합 문자·NFD 한글도), Shift+←→는 글 안 커서를 옮기지 않는다(거르는 글은 늘 끝에), Shift+Home·End는 목록
/// 맨 위·아래, 대소문자 무시·빈칸은 유니코드
#[test]
fn filter_line_edits_at_its_end_by_grapheme() {
    let mut st = sessions();
    st.sessions.list[2].title = Some("Éclair 세션".into());
    let mut t = T::new(false, None, st);
    t.run("session.pick");
    t.h.prompt_paste(&mut t.st, "e\u{301}").unwrap();
    t.press("<BS>");
    assert!(t.frame().contains("거르기 › ") && !t.frame().contains("거르기 › e"), "결합 문자째 지운다: {}", t.frame());
    t.h.prompt_paste(&mut t.st, "ÉCL").unwrap();
    let scr = t.frame();
    assert!(scr.contains("Éclair 세션") && !scr.contains("다른 일"), "유니코드 대소문자 무시: {scr}");
    t.key(key(KeyCode::Char('c'), KeyModifiers::CONTROL));
    t.press("ab");
    t.key(key(KeyCode::Left, KeyModifiers::SHIFT));
    t.press("x");
    assert!(t.frame().contains("거르기 › abx"), "Shift+←는 커서를 옮기지 않는다: {}", t.frame());
    t.key(key(KeyCode::Char('c'), KeyModifiers::CONTROL));
    t.key(key(KeyCode::End, KeyModifiers::SHIFT));
    assert!(t.frame().lines().any(|l| l.contains("❯") && l.contains("지금 세션 이름")), "Shift+End는 맨 아래 줄: {}", t.frame());
    t.press("<Esc>");
    // 세션 찾기: 빈칸(전각)만 친 말은 빈 말, id 앞자리 뒤 전각 빈칸은 뗀다
    let t2 = &mut search_t(false);
    t2.run("search.sessions");
    t2.h.prompt_paste(&mut t2.st, "\u{3000}").unwrap();
    assert!(asked(&pause(t2)).is_none(), "빈칸만이면 묻지 않는다");
    t2.h.prompt_paste(&mut t2.st, "bbbb\u{3000}").unwrap();
    assert!(t2.frame().contains("bbbbbbbb-2"), "앞뒤 빈칸은 떼고 세션 id 줄: {}", t2.frame());
}

/// 꾸밈 키가 여럿 붙은 Home도 목록 맨 위 (거르는 줄 커서를 맨 앞으로 옮기지 않는다). 조작 플러그인이 묶은 키도 그 동작을 등록한
/// 플러그인이 없으면 안내하지 않는다
#[test]
fn modified_home_moves_the_list_and_hints_need_a_registered_action() {
    let mut t = T::new(false, None, sessions());
    t.run("session.pick");
    t.press("세");
    t.key(key(KeyCode::Home, KeyModifiers::CONTROL | KeyModifiers::SHIFT));
    t.press("션");
    assert!(t.frame().contains("거르기 › 세션"), "글은 끝에: {}", t.frame());
    t.press("<Esc>");
    let t = T::new(true, None, sessions());
    assert_eq!(t.st.hint_named("session.pick", "가기"), " (<leader>Space 가기)", "porchr-nvim이 묶은 키");
    assert_eq!(t.st.hint_named("keymap.list", "모든 키"), " (<leader>sk 모든 키)", "화면 묶음이 있으면 엔진 안내 글은 플러그인이 묶은 키로");
    let mut st = sessions();
    st.session_id = "s1".into();
    let code = crate::plugin::tests::code_dir();
    let cli = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-nvim"))];
    let missing = code.join("없는-설정.toml");
    let mut found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: false, cli: &cli, screen: Some(&code), config: &missing, plugins_dirs: &[] });
    found.plugins.retain(|p| !p.label.contains("pickers"));
    let mut h = PluginHost::load(&found.plugins).unwrap();
    h.start(&mut st);
    assert_eq!(st.hint_named("session.pick", "가기"), "", "pickers가 없으면 porchr-nvim이 묶은 키도 안내하지 않는다");
}

/// 최근 세션 (시작 화면 r): 폴더로 묶지 않고 최근 활동 순 (답 대기·턴 중을 앞에 두지 않는다), 맨 위가 직전 세션, 줄마다 폴더, Enter·거르기는
/// 세션 고르기와 같다
#[test]
fn recent_sessions_picker_orders_by_activity() {
    let mut st = sessions();
    let mut me = st.sessions.get("s1").cloned().unwrap();
    me.updated_ts = Some(20);
    st.sessions.update(me);
    let mut t = T::new(false, None, st);
    t.run("session.recent");
    let scr = t.frame();
    assert!(scr.contains("┌ 최근 세션 (3개) "), "{scr}");
    let row = |needle: &str| scr.lines().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle} 줄이 없다: {scr}"));
    assert!(row("지금 세션 이름") < row("다른 일") && row("다른 일") < row("세션 cccccccc-3"), "최근 활동 순: {scr}");
    assert!(scr.lines().nth(row("지금 세션 이름")).unwrap().contains("❯"), "맨 위가 직전 세션, 처음 커서: {scr}");
    assert!(scr.lines().nth(row("다른 일")).unwrap().contains("/w"), "줄마다 폴더: {scr}");
    for line in scr.lines() {
        assert!(UnicodeWidthStr::width(line) <= 100, "넘친 줄: {line}");
    }
    t.press("<Down>");
    assert_eq!(t.press("<CR>"), vec![Effect::SwitchSession("bbbbbbbb-2".into())]);
    assert!(!t.frame().contains("최근 세션 ("), "고르면 닫힌다");
    t.run("session.recent");
    t.press("cccc");
    let scr = t.frame();
    assert!(scr.contains("세션 cccccccc-3") && !scr.contains("다른 일"), "글자로 거른다: {scr}");
    t.press("<Esc>");
    assert!(!t.frame().contains("최근 세션 ("), "Esc로 닫는다");
}
