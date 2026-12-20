use super::*;
use crate::canvas::tests::canvas_file;
use crate::testdir::TestDir;
use crate::view::screen;
use std::path::PathBuf;

/// 세션 s1(지금)·s2·s3이 목록에 있고 캔버스 하나가 있는 화면. 포커스는 입력창, 쓰던 글이 있다
fn setup(dir: &TestDir) -> (UiState, PathBuf) {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let p = canvas_file(dir, "f-1/계획.md", "# 계획\n\n캔버스 본문\n");
    let mut st = UiState::new("s1".into(), dir.display().to_string(), None);
    let info = |id: &str| {
        let mut i = crate::sessions::tests::info(id, porchr_proto::SessionState::Idle, 1, 1);
        i.cwd = dir.display().to_string();
        i.title = Some(format!("이름 {id}"));
        i
    };
    st.sessions.set_all(vec![info("s1"), info("s2"), info("s3")]);
    st.set_focus(WinName::INPUT);
    st.input.insert_str("쓰던 글");
    (st, std::fs::canonicalize(p).unwrap())
}

fn ask(st: &mut UiState, from: &str, open: Option<UiOpen>) -> UiAnswer {
    let kind = if open.is_some() { UiRequestKind::Open } else { UiRequestKind::View };
    let a = st.ui_requested(&UiRequested { request_id: "u".into(), session_id: from.into(), kind, open, expires_ts: None });
    // 그린다: lead·지금 세션을 맞추는 일이 그리기 앞에 돈다
    screen(st, 120, 30);
    a
}
fn canvas(p: &Path, place: UiPlace) -> Option<UiOpen> {
    Some(UiOpen { canvas: Some(p.display().to_string()), session_id: None, place, window: None })
}
fn session(id: &str, place: UiPlace) -> Option<UiOpen> {
    Some(UiOpen { canvas: None, session_id: Some(id.into()), place, window: None })
}
fn at_window(o: Option<UiOpen>, n: u32) -> Option<UiOpen> {
    o.map(|o| UiOpen { place: UiPlace::Window, window: Some(n), ..o })
}
fn buf(st: &UiState, id: u32) -> Option<Buf> {
    st.tab.win(id).map(|w| w.buf.clone())
}
fn s(id: &str) -> Buf {
    Buf::Session(id.into())
}
/// 사용자의 자리: 포커스, 지금 탭, 지금 window, 입력창이 보내는 세션, 쓰던 글
fn place_of(st: &UiState) -> (WinName, usize, u32, String, String) {
    (st.focus, st.tab_index(), st.cur_win(), st.session_id.clone(), st.input.text().to_string())
}
fn opened(a: &UiAnswer) -> (UiAnswerStatus, Option<u32>, Option<u32>) {
    (a.status, a.window, a.tab)
}
use UiAnswerStatus::{AlreadyShown, Done};

#[test]
fn only_a_ui_showing_the_session_follows() {
    let dir = TestDir::new("agentui");
    let (mut st, p) = setup(&dir);
    assert_eq!(ask(&mut st, "s2", None).status, UiAnswerStatus::NotShown);
    assert_eq!(ask(&mut st, "s2", canvas(&p, UiPlace::Right)).status, UiAnswerStatus::NotShown);
    assert_eq!(st.tab.order(), vec![1]);
    let later = UiRequested { request_id: "u".into(), session_id: "s1".into(), kind: UiRequestKind::Unknown, open: None, expires_ts: None };
    assert_eq!(st.ui_requested(&later).status, UiAnswerStatus::Unsupported, "더 새 코어의 청");
    let bad = UiRequested { kind: UiRequestKind::Open, ..later };
    assert_eq!(st.ui_requested(&bad).reason, Some(UiRefusal::BadOpen));
    // 코어가 기다리는 때가 지난 청은 따르지 않는다 (에이전트는 이미 답이 없었다고 들었다)
    let late = UiRequested { open: canvas(&p, UiPlace::Right), expires_ts: Some(now_ms() - 1), ..bad.clone() };
    assert_eq!(st.ui_requested(&late).reason, Some(UiRefusal::Expired));
    assert_eq!(st.tab.order(), vec![1]);
    let in_time = UiRequested { kind: UiRequestKind::View, expires_ts: Some(now_ms() + 60_000), ..bad };
    assert_eq!(st.ui_requested(&in_time).status, Done);
    // 다른 window가 보이는 세션도 이 화면에 보인다 (sub를 옆에 띄워 두었다)
    ask(&mut st, "s1", session("s2", UiPlace::Right));
    assert_eq!(ask(&mut st, "s2", None).status, Done);
}

#[test]
fn opening_beside_never_moves_the_user() {
    let dir = TestDir::new("agentui");
    let (mut st, p) = setup(&dir);
    let before = place_of(&st);
    // 캔버스를 오른쪽에
    assert_eq!(opened(&ask(&mut st, "s1", canvas(&p, UiPlace::Right))), (Done, Some(2), Some(1)));
    assert_eq!((buf(&st, 2), place_of(&st)), (Some(Buf::Canvas(p.clone())), before.clone()));
    assert!(st.live_notices(9).is_empty(), "보이는 곳에 열면 알리지 않는다: {:?}", st.live_notices(9));
    assert!(screen(&mut st, 120, 30).contains("캔버스 본문"));
    // 세션을 왼쪽에: lead 앞에 끼어도 입력창은 s1 그대로
    assert_eq!(opened(&ask(&mut st, "s1", session("s2", UiPlace::Left))), (Done, Some(3), Some(1)));
    assert_eq!((st.tab.order(), buf(&st, 3), place_of(&st)), (vec![3, 1, 2], Some(s("s2")), before.clone()));
    // 이미 보이면 그 window를 답하고 나누지 않는다. 크게 보기에 가려졌으면 그렇다고 (크게 보기는 그대로)
    st.tab.zoom = Some(1);
    let a = ask(&mut st, "s1", canvas(&p, UiPlace::Below));
    assert_eq!((opened(&a), a.hidden, st.tab.zoom, st.tab.order().len()), ((AlreadyShown, Some(2), Some(1)), true, Some(1), 3));
    st.tab.zoom = None;
    assert_eq!(opened(&ask(&mut st, "s1", session("s2", UiPlace::Tab))), (AlreadyShown, Some(3), Some(1)), "새 탭에 여는 청도 지금 탭에 보이면");
    assert_eq!((st.tabs.count(), place_of(&st)), (1, before));
}

/// 나누는 것은 청한 세션의 window: 지금 window가 그 세션이면 그것, 아니면 그 세션을 보이는 첫 window
#[test]
fn the_window_of_the_asking_session_is_split() {
    let dir = TestDir::new("agentui");
    let (mut st, p) = setup(&dir);
    ask(&mut st, "s1", session("s2", UiPlace::Right));
    ask(&mut st, "s2", canvas(&p, UiPlace::Below));
    let Split::Node(crate::layout::Dir::Row, kids) = &st.tab.root else { panic!("{:?}", st.tab.root) };
    assert_eq!(kids[0].0, Split::Leaf(1));
    assert!(matches!(&kids[1].0, Split::Node(crate::layout::Dir::Col, k) if k[0].0 == Split::Leaf(2) && k[1].0 == Split::Leaf(3)), "s2의 window 아래: {:?}", st.tab.root);
    // lead를 정하는 포커스가 없어졌던 탭: 나무 차례로 정해진 lead 앞에 끼어도 그대로 (pin_lead)
    let (mut st, p) = setup(&dir);
    let _ = st.show_buf(1, Buf::Canvas(p));
    st.tab.split_at(1, crate::layout::Dir::Row, s("s1"), false);
    screen(&mut st, 120, 30);
    let before = place_of(&st);
    assert_eq!(st.tab.lead(), Some(2));
    ask(&mut st, "s1", session("s3", UiPlace::Left));
    assert_eq!((st.tab.lead(), place_of(&st)), (Some(2), before));
}

#[test]
fn a_new_tab_is_made_at_the_end_without_going_there() {
    let dir = TestDir::new("agentui");
    let (mut st, p) = setup(&dir);
    let before = place_of(&st);
    assert_eq!(opened(&ask(&mut st, "s1", session("s2", UiPlace::Tab))), (Done, Some(2), Some(2)));
    assert_eq!(st.live_notices(1)[0], "에이전트가 2번 탭에 열었다: 이름 s2");
    assert_eq!(opened(&ask(&mut st, "s1", canvas(&p, UiPlace::Tab))), (Done, Some(3), Some(3)));
    assert_eq!(st.live_notices(1)[0], "에이전트가 3번 탭에 열었다: f-1/계획");
    assert_eq!((st.tabs.count(), place_of(&st)), (3, before.clone()));
    assert_eq!(opened(&ask(&mut st, "s1", session("s2", UiPlace::Tab))), (AlreadyShown, Some(2), Some(2)), "다른 탭에 있으면 또 만들지 않는다");
    assert_eq!(opened(&ask(&mut st, "s1", session("s2", UiPlace::Right))), (Done, Some(4), Some(1)), "옆에 여는 청은 지금 탭만 본다");
    assert_eq!((st.tabs.count(), place_of(&st)), (3, before));
}

#[test]
fn another_window_changes_what_it_shows_but_not_the_users() {
    let dir = TestDir::new("agentui");
    let (mut st, p) = setup(&dir);
    let two = std::fs::canonicalize(canvas_file(&dir, "둘.md", "# 둘\n\n둘째 본문\n")).unwrap();
    ask(&mut st, "s1", canvas(&p, UiPlace::Right));
    let before = place_of(&st);
    assert_eq!(opened(&ask(&mut st, "s1", at_window(canvas(&two, UiPlace::Window), 2))), (Done, Some(2), Some(1)));
    assert_eq!((buf(&st, 2), place_of(&st)), (Some(Buf::Canvas(two.clone())), before.clone()));
    assert!(screen(&mut st, 120, 30).contains("둘째 본문"));
    // canvas → session: 그 window의 본문 버퍼를 버린다, 지금 세션은 그대로
    ask(&mut st, "s1", at_window(session("s2", UiPlace::Window), 2));
    assert_eq!((buf(&st, 2), place_of(&st)), (Some(s("s2")), before.clone()));
    assert!(st.canvas.bodies.is_empty() && st.canvas.built.is_empty());
    assert_eq!(st.tab.other(2), Some(Buf::Canvas(two.clone())), "바로 전 buffer로 돌아갈 수 있다");
    for (n, why) in [(1, UiRefusal::CurrentWindow), (9, UiRefusal::NoSuchWindow)] {
        assert_eq!(ask(&mut st, "s1", at_window(canvas(&p, UiPlace::Window), n)).reason, Some(why), "{n}");
    }
    assert_eq!(ask(&mut st, "s1", Some(UiOpen { canvas: None, session_id: Some("s3".into()), place: UiPlace::Window, window: None })).reason, Some(UiRefusal::BadOpen));
    // 사용자가 canvas window에 있으면: 그 window도, 입력창이 보내는 세션의 window도 바꾸지 않는다
    let _ = st.show_buf(2, Buf::Canvas(two));
    st.set_focus(canvas_name(2));
    screen(&mut st, 120, 30);
    let before = place_of(&st);
    for n in [1, 2] {
        assert_eq!(ask(&mut st, "s1", at_window(canvas(&p, UiPlace::Window), n)).reason, Some(UiRefusal::CurrentWindow), "{n}");
    }
    assert_eq!((buf(&st, 1), place_of(&st)), (Some(s("s1")), before));
}

/// 지금 탭에 대화를 보이는 window가 없으면(캔버스만) 다른 세션을 옆에 열 수 없다: 그 window가 대화 자리가 되어 입력창이 그리로 간다
#[test]
fn a_session_is_not_opened_where_the_input_would_follow_it() {
    let dir = TestDir::new("agentui");
    let (mut st, p) = setup(&dir);
    let _ = st.show_buf(1, Buf::Canvas(p.clone()));
    screen(&mut st, 120, 30);
    let before = place_of(&st);
    assert_eq!(st.session_id, "s1", "입력창은 그 세션 그대로");
    assert_eq!(ask(&mut st, "s1", session("s2", UiPlace::Right)).reason, Some(UiRefusal::InputWouldMove));
    assert_eq!((st.tab.order(), place_of(&st)), (vec![1], before.clone()));
    assert_eq!(ask(&mut st, "s1", session("s2", UiPlace::Tab)).status, Done);
    assert_eq!(ask(&mut st, "s1", session("s1", UiPlace::Right)).status, Done, "청한 세션 자신은 된다");
    assert_eq!(place_of(&st), before);
}

#[test]
fn things_that_cannot_be_opened_are_refused() {
    let dir = TestDir::new("agentui");
    let (mut st, p) = setup(&dir);
    let notes = dir.join("notes.md");
    std::fs::write(&notes, "x").unwrap();
    assert_eq!(ask(&mut st, "s1", canvas(&notes, UiPlace::Right)).reason, Some(UiRefusal::NotACanvas), "캔버스 폴더 밖");
    assert_eq!(ask(&mut st, "s1", session("없음", UiPlace::Tab)).reason, Some(UiRefusal::NoSuchSession));
    assert_eq!(ask(&mut st, "s1", canvas(&p, UiPlace::Unknown)).reason, Some(UiRefusal::BadOpen));
    let both = UiOpen { session_id: Some("s2".into()), ..canvas(&p, UiPlace::Right).unwrap() };
    assert_eq!(ask(&mut st, "s1", Some(both)).reason, Some(UiRefusal::BadOpen));
    assert_eq!((st.tab.order(), st.tabs.count()), (vec![1], 1));
}

#[test]
fn the_screen_lists_tabs_windows_and_layout() {
    let dir = TestDir::new("agentui");
    let (mut st, p) = setup(&dir);
    ask(&mut st, "s1", session("s2", UiPlace::Right));
    ask(&mut st, "s2", canvas(&p, UiPlace::Below));
    ask(&mut st, "s1", session("s3", UiPlace::Tab));
    st.tab.zoom = Some(1);
    let v = serde_json::to_value(ask(&mut st, "s1", None).screen.unwrap()).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"tabs": [
            {"tab": 1, "current": true, "windows": [
                {"window": 1, "current": true, "input": true, "shows": "session", "sessionId": "s1", "name": "이름 s1"},
                {"window": 2, "hidden": true, "shows": "session", "sessionId": "s2", "name": "이름 s2"},
                {"window": 3, "hidden": true, "shows": "canvas", "name": "f-1/계획", "path": p.display().to_string()}],
             "layout": {"split": "row", "parts": [{"window": 1}, {"split": "column", "parts": [{"window": 2}, {"window": 3}]}]}},
            {"tab": 2, "windows": [{"window": 4, "current": true, "input": true, "shows": "session", "sessionId": "s3", "name": "이름 s3"}], "layout": {"window": 4}}
        ]})
    );
}
