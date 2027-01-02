//! 화면 묶음 porchr-code의 데스크톱 알림 플러그인 시험: 턴 끝 알림을 언제·어떤 글로 낼지. 내보내기
//! (`[ui] notify` 방법·tmux 감싸기)는 엔진(sessions.rs `Notifier::sequence_for`). 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)를
//! 찾기(discover.rs)대로 읽은 호스트로 본다. 턴 끝 알림이 엔진(sessions.rs `turn_end_alert`·`Sessions::update`)에 있었을 때의 단위 시험을 옮겼다
use super::*;
use crate::sessions::tests::info;
use crate::sessions::{NotifyMode, NotifyScope};
use porchr_proto::{EventBody, SessionState, TurnEnded, TurnInfo, TurnOpener};
use ratatui::layout::Rect;
use std::path::PathBuf;

fn code_dir() -> PathBuf {
    match std::env::var_os("PORCHR_CODE_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-code")),
    }
}

/// 화면 묶음 porchr-code만 (조작 플러그인 없이 내장 키맵), 보는 세션 "s"(이름 "세션 s")와 다른 세션 "o"(돌던 중)
fn setup() -> (PluginHost, UiState) {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let code = code_dir();
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: true, cli: &[], screen: Some(&code), config: &missing, plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    let mut h = PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다");
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.sessions.set_all(vec![info("s", SessionState::Running, 1, 1), info("o", SessionState::Running, 2, 2)]);
    h.start(&mut st);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    (h, st)
}

/// 낸 데스크톱 알림 (제목, 글)
fn notes(effects: Vec<Effect>) -> Vec<(String, String)> {
    effects
        .into_iter()
        .filter_map(|e| match e {
            Effect::DesktopNotify { title, body } => Some((title, body)),
            _ => None,
        })
        .collect()
}

fn turn(opener: TurnOpener, stop: Option<&str>, is_error: bool) -> Option<TurnInfo> {
    Some(TurnInfo { opener, from_session_id: (opener == TurnOpener::Session).then(|| "m".into()), stop_reason: stop.map(String::from), is_error })
}

/// 세션 `id`가 턴을 마쳤다 (코어의 sessions.changed: 턴 중 → `state`, 그 턴을 연 것·끝 까닭·백그라운드 작업 수): 고리 한 번에 낸 데스크톱 알림
fn ended(h: &mut PluginHost, st: &mut UiState, id: &str, state: SessionState, t: Option<TurnInfo>, bg: u32) -> Vec<(String, String)> {
    let mut i = st.sessions.get(id).cloned().unwrap();
    i.state = SessionState::Running;
    i.turn = t.clone().map(|t| TurnInfo { stop_reason: None, is_error: false, ..t });
    st.sessions.update(i.clone());
    i.state = state;
    i.turn = t;
    i.background_task_count = bg;
    st.sessions.update(i);
    fire(h, st)
}

fn fire(h: &mut PluginHost, st: &mut UiState) -> Vec<(String, String)> {
    notes(h.fire_ui(st, Rect::new(0, 0, 80, 24)))
}

fn user(stop: &str) -> Option<TurnInfo> {
    turn(TurnOpener::User, Some(stop), false)
}

/// 보는 세션의 턴 끝 (엔진이 알려 준 턴을 마친 세션으로): 끝남·오류로 끝남·에이전트가 턴 도중에 끝남을 가르고, 멈춘 턴·글을 보내지 못해 턴 없이
/// 쉼으로 돌아온 것·이 화면에서 프로세스를 닫아 끝난 턴은 알리지 않는다. 에이전트 글은 넣지 않는다
#[test]
fn turn_end_of_the_viewed_session() {
    let (mut h, mut st) = setup();
    let t = || "porchr · 세션 s".to_string();
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![(t(), "턴이 끝났다".into())]);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("cancelled"), 0), vec![], "멈춘 턴은 알리지 않는다");
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Exited, turn(TurnOpener::User, Some("process_exited"), true), 0), vec![(t(), "에이전트가 턴 도중에 끝났다".into())]);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, turn(TurnOpener::User, Some("max_turn_requests"), true), 0), vec![(t(), "턴이 오류로 끝났다".into())]);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, turn(TurnOpener::User, None, false), 0), vec![], "보내지 못해 턴 없이 쉼으로");
    // 이 화면에서 프로세스를 닫아 끝난 턴 (session.close_agent)
    st.sessions.note_closing("s", true);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Exited, turn(TurnOpener::User, Some("process_exited"), true), 0), vec![], "스스로 닫았다");
    // 옛 코어 (턴을 연 것이 없다): 전처럼 모든 턴 끝, 끝남이면 에이전트가 끝났다
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, None, 0), vec![(t(), "턴이 끝났다".into())]);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Exited, None, 0), vec![(t(), "에이전트가 턴 도중에 끝났다".into())]);
    // 이름이 없는 세션은 세션 id 앞 8글자
    let mut me = st.sessions.get("s").cloned().unwrap();
    me.title = None;
    st.sessions.update(me);
    fire(&mut h, &mut st);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![("porchr · s".into(), "턴이 끝났다".into())]);
}

/// 턴 끝 이벤트(turn_ended)로는 알리지 않는다: 세션을 다시 띄울 때 처음부터 다시 받는 지난 이벤트가 알림을 내지 않는다 (porchr-ui#32와 같은 자리).
/// `[ui] notify_turn_end = false`·`notify = "off"`
#[test]
fn turn_ended_events_and_settings() {
    let (mut h, mut st) = setup();
    let ev = crate::model::tests::raw(4, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    st.apply_event(&ev);
    assert_eq!(notes(h.on_event(&ev, &mut st)), vec![], "턴 끝 이벤트는 알리지 않는다 (지난 것도 새것도)");
    assert_eq!(fire(&mut h, &mut st), vec![]);
    st.notifier.turn_end = false;
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![], "notify_turn_end = false");
    st.notifier.turn_end = true;
    st.notifier.mode = NotifyMode::Off;
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![], "notify = off");
}

/// 턴을 연 것마다: 사용자 글은 notify_turn_end(기본 켬), 다른 porchr 세션의 글은 notify_message_turn_end, 흐름 넘기기는 notify_flow_turn_end
/// (둘 다 기본 끔), 에이전트가 스스로 연 턴·모르는 종류는 알리지 않는다
#[test]
fn turn_ends_by_opener() {
    let (mut h, mut st) = setup();
    let t = || vec![("porchr · 세션 s".to_string(), "턴이 끝났다".to_string())];
    let by = |o| turn(o, Some("end_turn"), false);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, by(TurnOpener::Session), 0), vec![], "다른 세션의 글: 기본 끔");
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, by(TurnOpener::Flow), 0), vec![], "흐름 넘기기: 기본 끔");
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, by(TurnOpener::Agent), 0), vec![], "에이전트 스스로");
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, by(TurnOpener::Unknown), 0), vec![], "모르는 종류");
    st.notifier.message_turn_end = true;
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, by(TurnOpener::Session), 0), t());
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, by(TurnOpener::Flow), 0), vec![]);
    st.notifier.flow_turn_end = true;
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, by(TurnOpener::Flow), 0), t());
    st.notifier.turn_end = false;
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, by(TurnOpener::User), 0), vec![], "종류마다 따로");
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, by(TurnOpener::Agent), 0), vec![], "켜는 설정이 없다");
}

/// 다른 세션은 `[ui] notify_scope = "all"`일 때 (끝나자마자 다음 턴이 이어져도). "all"이어도 다른 세션이 보낸 글로 연 턴(main이 띄운 sub의
/// 턴)의 끝은 notify_message_turn_end를 켜야 알린다
#[test]
fn other_sessions_turn_ends_with_scope_all() {
    let (mut h, mut st) = setup();
    let o = || ("porchr · 세션 o".to_string(), "턴이 끝났다".to_string());
    assert_eq!(ended(&mut h, &mut st, "o", SessionState::Idle, user("end_turn"), 0), vec![], "notify_scope = this(기본)면 다른 세션은 알리지 않는다");
    st.notifier.scope = NotifyScope::All;
    let mut i = st.sessions.get("o").cloned().unwrap();
    (i.state, i.turn) = (SessionState::Running, turn(TurnOpener::User, None, false));
    st.sessions.update(i.clone());
    (i.state, i.turn) = (SessionState::Idle, user("end_turn"));
    st.sessions.update(i.clone());
    (i.state, i.turn) = (SessionState::Running, turn(TurnOpener::User, None, false));
    st.sessions.update(i);
    assert_eq!(fire(&mut h, &mut st), vec![o()], "다음 턴이 이어져도 끝난 때의 값으로");
    assert_eq!(ended(&mut h, &mut st, "o", SessionState::Idle, turn(TurnOpener::Session, Some("end_turn"), false), 0), vec![], "sub의 턴: 다른 세션이 보낸 글");
    st.notifier.message_turn_end = true;
    assert_eq!(ended(&mut h, &mut st, "o", SessionState::Idle, turn(TurnOpener::Session, Some("end_turn"), false), 0), vec![o()]);
    assert_eq!(ended(&mut h, &mut st, "o", SessionState::Exited, turn(TurnOpener::User, Some("process_exited"), true), 0), vec![("porchr · 세션 o".into(), "에이전트가 턴 도중에 끝났다".into())]);
    assert_eq!(fire(&mut h, &mut st), vec![], "한 번만");
}

/// 백그라운드 작업이 남으면 미룬다: 그 세션이 턴 밖이고 작업이 없어졌을 때 한 번 (사이에 에이전트가 스스로 연 턴이 돌아도), 그사이 알릴 턴이
/// 또 끝나면 그것으로 바뀐다. 오류로 끝난 턴은 미루지 않는다, 끝남·지우는 중이 되거나 목록에서 빠진 세션은 알리지 않고 버린다
#[test]
fn turn_end_waits_for_background_tasks() {
    let (mut h, mut st) = setup();
    let done = || vec![("porchr · 세션 s".to_string(), "턴과 백그라운드 작업이 끝났다".to_string())];
    let set = |st: &mut UiState, state, bg| {
        let mut i = st.sessions.get("s").cloned().unwrap();
        (i.state, i.background_task_count) = (state, bg);
        st.sessions.update(i);
    };
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 2), vec![], "작업이 남았다");
    set(&mut st, SessionState::Idle, 1);
    assert_eq!(fire(&mut h, &mut st), vec![], "아직 하나");
    // 작업 끝 알림을 받은 에이전트가 스스로 턴을 연다: 그 턴이 끝나고 작업이 없으면 알린다
    set(&mut st, SessionState::Running, 0);
    assert_eq!(fire(&mut h, &mut st), vec![], "턴 중");
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, turn(TurnOpener::Agent, Some("end_turn"), false), 0), done());
    assert_eq!(fire(&mut h, &mut st), vec![], "한 번만");
    // 작업이 남은 채 끝났다가 사용자가 연 다음 턴이 작업 없이 끝나면 그 턴 끝을 알린다 (한 번)
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 1), vec![]);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![("porchr · 세션 s".into(), "턴이 끝났다".into())]);
    set(&mut st, SessionState::Idle, 0);
    assert_eq!(fire(&mut h, &mut st), vec![], "바뀐 것으로 한 번");
    // 오류로 끝난 턴은 바로
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, turn(TurnOpener::User, Some("max_turn_requests"), true), 1), vec![("porchr · 세션 s".into(), "턴이 오류로 끝났다".into())]);
    // 멈춘 턴은 미룬 것을 바꾸지 않는다 (작업이 끝나면 알린다)
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 1), vec![]);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("cancelled"), 1), vec![]);
    set(&mut st, SessionState::Idle, 0);
    assert_eq!(fire(&mut h, &mut st), done());
    // 미룬 채 끝남이 되면 (프로세스를 닫았다·에이전트가 죽었다·코어가 다시 떴다: 작업은 다 끝난 것이 아니라 같이 끝났다) 알리지 않고 버린다
    let deferred = |h: &PluginHost| -> i64 { h.lua.load("local n = 0 for _ in pairs(require('porchr_code.notify').deferred) do n = n + 1 end return n").eval().unwrap() };
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 1), vec![]);
    set(&mut st, SessionState::Exited, 0);
    assert_eq!(fire(&mut h, &mut st), vec![], "끝남은 작업이 다 끝난 것이 아니다");
    assert_eq!(deferred(&h), 0, "버렸다");
    set(&mut st, SessionState::Idle, 0);
    assert_eq!(fire(&mut h, &mut st), vec![], "다시 쉬어도 알리지 않는다");
    // 지우는 중이 되어도 버린다
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 1), vec![]);
    st.sessions.set_deleting("s", true);
    set(&mut st, SessionState::Idle, 0);
    assert_eq!(fire(&mut h, &mut st), vec![], "지우는 중");
    assert_eq!(deferred(&h), 0);
    st.sessions.set_deleting("s", false);
    // 목록에서 빠진 세션 (지웠다)
    let mut list: Vec<porchr_proto::SessionInfo> = st.sessions.list.iter().cloned().collect();
    list[0].state = SessionState::Running;
    st.sessions.set_all(list);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 1), vec![]);
    let rest: Vec<_> = st.sessions.list.iter().filter(|i| i.session_id != "s").cloned().collect();
    st.sessions.set_all(rest);
    assert_eq!(fire(&mut h, &mut st), vec![]);
    assert_eq!(deferred(&h), 0, "버렸다");
}

/// main(보는 세션 "s")이 띄운 sub `id` (지금은 쉰다)
fn spawn_sub(st: &mut UiState, id: &str, created: u64) {
    st.sessions.update(porchr_proto::SessionInfo { parent_session_id: Some("s".into()), spawned_by: Some("s".into()), ..info(id, SessionState::Idle, created, created) });
}

/// 세션 `id`의 지금 값을 바꾼다: 상태, 턴(연 것·보낸 세션·끝 까닭), 우편함 글 수 (코어의 sessions.changed 하나)
fn set_at(st: &mut UiState, id: &str, state: SessionState, t: Option<(TurnOpener, Option<&str>, Option<&str>)>, queued: u32) {
    let mut i = st.sessions.get(id).cloned().unwrap();
    i.state = state;
    i.turn = t.map(|(opener, from, stop)| TurnInfo { opener, from_session_id: from.map(String::from), stop_reason: stop.map(String::from), is_error: false });
    i.queued_messages = queued;
    st.sessions.update(i);
}

/// sub `id`가 main "s"의 글로 연 턴을 마쳤다: 끝 보고가 먼저 s 우편함에 들고 sub가 쉰다 (코어의 차례)
fn sub_done(st: &mut UiState, id: &str) {
    let mut m = st.sessions.get("s").cloned().unwrap();
    m.queued_messages += 1;
    st.sessions.update(m);
    set_at(st, id, SessionState::Idle, Some((TurnOpener::Session, Some("s"), Some("end_turn"))), 0);
}

/// main "s"가 sub `from`의 끝 보고로 연 턴을 마쳤다 (그 글을 꺼내 우편함은 비었다): 고리 한 번에 낸 데스크톱 알림
fn report_turn(h: &mut PluginHost, st: &mut UiState, from: &str, stop: &str, is_error: bool) -> Vec<(String, String)> {
    set_at(st, "s", SessionState::Running, Some((TurnOpener::Session, Some(from), None)), 0);
    let mut i = st.sessions.get("s").cloned().unwrap();
    i.state = SessionState::Idle;
    i.turn = Some(TurnInfo { opener: TurnOpener::Session, from_session_id: Some(from.into()), stop_reason: Some(stop.into()), is_error });
    st.sessions.update(i);
    fire(h, st)
}

/// main이 sub에 맡긴 일 (porchr-code#6): main이 띄운 sub가 main이 보낸 글로 턴이 도는 동안 사용자 턴의 끝을 미루고, sub의 끝 보고로 이어 간
/// main 턴도 이어서 미뤘다가, main이 쉬고 우편함이 비고 일하는 sub가 없을 때 `턴과 sub 세션의 일이 끝났다`를 한 번. sub의 답 대기는 따로 알리고
/// 미룬 것은 그대로, 사용자가 만든 sub·사용자가 sub에 보낸 글로 연 턴·sub 우편함에 남은 글·main 우편함의 다른 글은 미루지 않는다
#[test]
fn turn_end_waits_for_the_subs_it_spawned() {
    use TurnOpener::{Session, User};
    let (mut h, mut st) = setup();
    let done = || vec![("porchr · 세션 s".to_string(), "턴과 sub 세션의 일이 끝났다".to_string())];
    let ended_now = || vec![("porchr · 세션 s".to_string(), "턴이 끝났다".to_string())];
    spawn_sub(&mut st, "k", 3);
    spawn_sub(&mut st, "j", 4);
    fire(&mut h, &mut st);
    // s의 턴이 k·j를 띄우고 끝났다: 둘 다 첫 글로 도는 중
    set_at(&mut st, "k", SessionState::Running, Some((Session, Some("s"), None)), 0);
    set_at(&mut st, "j", SessionState::Running, Some((Session, Some("s"), None)), 0);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![], "sub가 일한다");
    set_at(&mut st, "j", SessionState::AwaitingPermission, Some((Session, Some("s"), None)), 0);
    assert_eq!(fire(&mut h, &mut st), vec![], "sub의 답 대기는 따로 (보는 세션 것이 아니다), 미룬 것은 그대로");
    // k가 끝났다: 끝 보고가 s 우편함에 먼저 들고, s가 그 글로 턴을 연다
    sub_done(&mut st, "k");
    assert_eq!(fire(&mut h, &mut st), vec![], "끝 보고가 우편함에");
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), vec![], "j가 아직 일한다");
    // j도 끝나 그 보고로 s가 이어 간 턴이 끝났다: 한 번
    sub_done(&mut st, "j");
    assert_eq!(fire(&mut h, &mut st), vec![]);
    assert_eq!(report_turn(&mut h, &mut st, "j", "end_turn", false), done());
    assert_eq!(fire(&mut h, &mut st), vec![], "한 번만");
    // sub가 끝 보고를 먼저 냈다 (s의 턴이 끝나기 전에 k가 끝나 보고가 우편함에): 이어 갈 턴이 있어 미룬다
    set_at(&mut st, "s", SessionState::Running, Some((User, None, None)), 0);
    set_at(&mut st, "k", SessionState::Running, Some((Session, Some("s"), None)), 0);
    fire(&mut h, &mut st);
    sub_done(&mut st, "k");
    assert_eq!(fire(&mut h, &mut st), vec![], "s는 아직 턴 중");
    set_at(&mut st, "s", SessionState::Idle, Some((User, None, Some("end_turn"))), 1);
    assert_eq!(fire(&mut h, &mut st), vec![], "끝 보고로 이어 갈 턴");
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), done());
    // 미루는 사이 사용자가 새 글을 보냈다: 그 턴의 끝이 미룬 것을 대신한다 (sub가 아직 일하면 미루고, 아니면 바로)
    set_at(&mut st, "k", SessionState::Running, Some((Session, Some("s"), None)), 0);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![]);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![], "아직 k가 일한다: 하나로");
    set_at(&mut st, "k", SessionState::Idle, Some((Session, Some("s"), Some("end_turn"))), 0);
    assert_eq!(fire(&mut h, &mut st), done(), "끝 보고를 받지 않는 설정이면 k가 쉴 때");
    // 우편함의 글이 sub의 끝 보고가 아니다 (사용자가 턴 중에 쌓은 글): 일을 마친 지 오래인 sub가 있어도 미루지 않는다
    set_at(&mut st, "s", SessionState::Running, Some((User, None, None)), 1);
    set_at(&mut st, "s", SessionState::Idle, Some((User, None, Some("end_turn"))), 1);
    assert_eq!(fire(&mut h, &mut st), ended_now());
    set_at(&mut st, "s", SessionState::Idle, Some((User, None, Some("end_turn"))), 0);
    // sub 우편함에 남은 글 (띄우지 못했다): 일하는 중으로 보지 않는다 (끝없이 미루지 않게)
    set_at(&mut st, "j", SessionState::Idle, Some((Session, Some("s"), Some("end_turn"))), 1);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), ended_now());
    // 사용자가 sub에 직접 보낸 글로 연 턴, 사용자가 만든 sub(띄운 세션이 없다)는 s의 일이 아니다
    set_at(&mut st, "k", SessionState::Running, Some((User, None, None)), 0);
    st.sessions.update(porchr_proto::SessionInfo { parent_session_id: Some("s".into()), turn: Some(TurnInfo { opener: Session, from_session_id: Some("s".into()), stop_reason: None, is_error: false }), ..info("u", SessionState::Running, 5, 5) });
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), ended_now());
}

/// 세션 `id`의 백그라운드 작업 수를 바꾼다
fn set_tasks(st: &mut UiState, id: &str, n: u32) {
    let mut i = st.sessions.get(id).cloned().unwrap();
    i.background_task_count = n;
    st.sessions.update(i);
}

/// sub `id`가 main "s"가 맡긴 일의 턴 하나를 마쳤다: `opener`가 연 턴, 남긴 작업 수. 끝 보고는 먼저 s의 우편함에
fn sub_turn(h: &mut PluginHost, st: &mut UiState, id: &str, opener: TurnOpener, left: u32) -> Vec<(String, String)> {
    set_at(st, id, SessionState::Running, Some((opener, Some("s"), None)), 0);
    let mut out = fire(h, st);
    set_tasks(st, id, left);
    let mut m = st.sessions.get("s").cloned().unwrap();
    m.queued_messages += 1;
    st.sessions.update(m);
    set_at(st, id, SessionState::Idle, Some((opener, Some("s"), Some("end_turn"))), 0);
    out.extend(fire(h, st));
    out
}

/// sub가 맡은 일의 백그라운드 작업을 남기고 쉰다 (porchr-code#16): 저마다 맞는 말로 두 번. 그때는 작업이 남았다고, 작업이 끝나 sub가 스스로 이어 한
/// 일의 보고로 연 main 턴이 끝나면 일이 끝났다고. "끝났다"는 남은 작업이 없을 때만, 끝나지 않는 작업이 다른 알림을 막지 않는다
#[test]
fn background_tasks_left_in_a_sub_are_told_twice() {
    use TurnOpener::{Agent, Session};
    let (mut h, mut st) = setup();
    let say = |what: &str| vec![("porchr · 세션 s".to_string(), what.to_string())];
    let (left, done, plain) = (say("턴이 끝났다. sub 세션에 백그라운드 작업이 남았다"), say("턴과 sub 세션의 일이 끝났다"), say("턴이 끝났다"));
    let user_turn = |h: &mut PluginHost, st: &mut UiState| ended(h, st, "s", SessionState::Idle, user("end_turn"), 0);
    spawn_sub(&mut st, "k", 3);
    spawn_sub(&mut st, "j", 4);
    fire(&mut h, &mut st);
    // s가 k에 맡기고 턴을 끝냈다. k는 시험을 걸어 둔 채 턴을 끝냈고, s는 그 중간 보고로 연 턴을 끝냈다
    set_at(&mut st, "k", SessionState::Running, Some((Session, Some("s"), None)), 0);
    assert_eq!(user_turn(&mut h, &mut st), vec![], "k의 턴이 돈다");
    assert_eq!(sub_turn(&mut h, &mut st, "k", Session, 1), vec![], "중간 보고가 우편함에");
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), left);
    assert_eq!(user_turn(&mut h, &mut st), plain, "이미 말한 작업이면 보통처럼");
    // 작업이 끝나고 k가 스스로 턴을 열어 일을 마쳤다
    set_tasks(&mut st, "k", 0);
    assert_eq!(fire(&mut h, &mut st), vec![]);
    assert_eq!(sub_turn(&mut h, &mut st, "k", Agent, 0), vec![], "진짜 보고가 우편함에");
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), done);
    assert_eq!(user_turn(&mut h, &mut st), plain);

    // k에 끝나지 않는 작업(개발 서버)이 남았다. 그 뒤 j에 맡긴 일이 끝나도 "끝났다"고 하지 않고, j의 진짜 결과도 알린다
    assert_eq!(sub_turn(&mut h, &mut st, "k", Session, 1), vec![]);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), vec![], "다른 세션의 글로 연 턴은 알리지 않는다");
    assert_eq!(user_turn(&mut h, &mut st), left, "k가 새로 남긴 작업");
    set_at(&mut st, "j", SessionState::Running, Some((Session, Some("s"), None)), 0);
    assert_eq!(user_turn(&mut h, &mut st), vec![], "j가 일한다");
    assert_eq!(sub_turn(&mut h, &mut st, "j", Session, 1), vec![]);
    assert_eq!(report_turn(&mut h, &mut st, "j", "end_turn", false), left);
    assert_eq!(sub_turn(&mut h, &mut st, "j", Agent, 0), vec![]);
    assert_eq!(report_turn(&mut h, &mut st, "j", "end_turn", false), left, "j의 결과가 왔고 k의 작업은 남았다");
    assert_eq!(user_turn(&mut h, &mut st), plain);

    // s가 턴 안에서 결과를 받았다 (session_wait가 우편함에서 뺀다): 알림은 그 턴의 것 하나
    set_at(&mut st, "s", SessionState::Running, Some((TurnOpener::User, None, None)), 0);
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    set_at(&mut st, "s", SessionState::Running, Some((TurnOpener::User, None, None)), 0);
    assert_eq!(user_turn(&mut h, &mut st), plain);

    // 작업 수는 0이 됐지만 그 결과로 여는 턴은 아직이다: 끝났다고 하지 않는다. 한참 지나도 열지 않으면 남은 일이 없다
    set_at(&mut st, "k", SessionState::Running, Some((Session, Some("s"), None)), 0);
    assert_eq!(user_turn(&mut h, &mut st), vec![]);
    sub_turn(&mut h, &mut st, "k", Session, 1);
    set_tasks(&mut st, "k", 0);
    assert_eq!(fire(&mut h, &mut st), vec![]);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), left);
    h.lua.load(r#"require("porchr_code.notify.model").ending = -1"#).exec().unwrap();
    set_at(&mut st, "j", SessionState::Running, Some((Session, Some("s"), None)), 0);
    assert_eq!(user_turn(&mut h, &mut st), vec![]);
    sub_turn(&mut h, &mut st, "j", Session, 0);
    assert_eq!(report_turn(&mut h, &mut st, "j", "end_turn", false), done);
}

/// 두 번 알리기와 같이 볼 것 (porchr-code#16): main 자신의 작업, 오류, 죽은 sub, 사용자가 이어받은 sub, 다른 세션이 sub에 보낸 글, 한 턴에 받은
/// 여러 보고, 흐름 단계, `notify_message_turn_end`
#[test]
fn background_tasks_left_in_a_sub_with_other_things_going_on() {
    use TurnOpener::{Agent, Flow, Session, User};
    let (mut h, mut st) = setup();
    let say = |what: &str| vec![("porchr · 세션 s".to_string(), what.to_string())];
    let (left, done, plain) = (say("턴이 끝났다. sub 세션에 백그라운드 작업이 남았다"), say("턴과 sub 세션의 일이 끝났다"), say("턴이 끝났다"));
    let user_turn = |h: &mut PluginHost, st: &mut UiState| ended(h, st, "s", SessionState::Idle, user("end_turn"), 0);
    // k가 작업을 남겼고 s는 그 보고를 턴 안에서 받았다
    let leave = |h: &mut PluginHost, st: &mut UiState| {
        sub_turn(h, st, "k", Session, 1);
        set_at(st, "s", SessionState::Running, Some((User, None, None)), 0);
        ended(h, st, "s", SessionState::Idle, user("end_turn"), 0)
    };
    spawn_sub(&mut st, "k", 3);
    spawn_sub(&mut st, "j", 4);
    fire(&mut h, &mut st);
    // s 자신의 작업이 남아 미루는 사이 k가 일을 이었다: 그 보고까지 기다렸다가 하나로
    sub_turn(&mut h, &mut st, "k", Session, 1);
    set_at(&mut st, "s", SessionState::Running, Some((User, None, None)), 0);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 1), vec![], "s의 작업이 남았다");
    set_tasks(&mut st, "k", 0);
    set_at(&mut st, "k", SessionState::Running, Some((Agent, Some("s"), None)), 0);
    fire(&mut h, &mut st);
    set_tasks(&mut st, "s", 0);
    assert_eq!(fire(&mut h, &mut st), vec![], "k가 일을 잇는다");
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), done);
    // 진짜 결과로 연 턴이 오류로 끝났다
    assert_eq!(leave(&mut h, &mut st), left);
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(report_turn(&mut h, &mut st, "k", "max_turn_requests", true), say("턴이 오류로 끝났다"));
    // k가 작업과 함께 죽었다: 코어가 그렇다고 보고한다. 일이 끝났다고 하지 않는다
    assert_eq!(leave(&mut h, &mut st), left);
    set_tasks(&mut st, "k", 0);
    set_at(&mut st, "k", SessionState::Exited, Some((Session, Some("s"), Some("end_turn"))), 0);
    assert_eq!(fire(&mut h, &mut st), vec![]);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), plain);
    // 사용자가 k를 이어받았다: 남은 작업도 그 결과도 s의 일이 아니다
    assert_eq!(leave(&mut h, &mut st), left);
    set_at(&mut st, "k", SessionState::Running, Some((User, None, None)), 0);
    fire(&mut h, &mut st);
    set_at(&mut st, "k", SessionState::Idle, Some((User, None, Some("end_turn"))), 0);
    assert_eq!(user_turn(&mut h, &mut st), plain);
    set_at(&mut st, "j", SessionState::Running, Some((Session, Some("s"), None)), 0);
    assert_eq!(user_turn(&mut h, &mut st), vec![]);
    sub_turn(&mut h, &mut st, "j", Session, 0);
    assert_eq!(report_turn(&mut h, &mut st, "j", "end_turn", false), done, "k의 작업은 세지 않는다");
    // 다른 세션 o의 글이 k에 끼었다: 남은 작업은 여전히 s의 일이고 결과도 알린다
    assert_eq!(leave(&mut h, &mut st), left);
    set_at(&mut st, "k", SessionState::Running, Some((Session, Some("o"), None)), 0);
    fire(&mut h, &mut st);
    set_at(&mut st, "k", SessionState::Idle, Some((Session, Some("o"), Some("end_turn"))), 0);
    fire(&mut h, &mut st);
    set_at(&mut st, "j", SessionState::Running, Some((Session, Some("s"), None)), 0);
    assert_eq!(user_turn(&mut h, &mut st), vec![]);
    sub_turn(&mut h, &mut st, "j", Session, 0);
    assert_eq!(report_turn(&mut h, &mut st, "j", "end_turn", false), left, "k의 작업이 남았다");
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), done);
    // 한 턴에 여러 보고: 보낸 세션은 첫 글의 것(j)뿐이지만 k의 진짜 결과도 들었다
    assert_eq!(leave(&mut h, &mut st), left);
    sub_turn(&mut h, &mut st, "j", Session, 0);
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(report_turn(&mut h, &mut st, "j", "end_turn", false), done);
    // k의 보고가 잇달아 온다 (작업 둘이 차례로 끝났다): 마지막 보고까지 받은 뒤 한 번
    sub_turn(&mut h, &mut st, "k", Session, 2);
    set_at(&mut st, "s", SessionState::Running, Some((User, None, None)), 0);
    assert_eq!(user_turn(&mut h, &mut st), left);
    sub_turn(&mut h, &mut st, "k", Agent, 1);
    set_at(&mut st, "s", SessionState::Running, Some((Session, Some("k"), None)), 0);
    fire(&mut h, &mut st);
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    set_at(&mut st, "s", SessionState::Idle, Some((Session, Some("k"), Some("end_turn"))), 1);
    assert_eq!(fire(&mut h, &mut st), vec![], "둘째 보고가 우편함에 있다");
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), done);
    // 다른 세션 o의 글로 연 턴은 그 안에서 k의 결과를 받았어도 알리지 않는다. 그 턴이 끼어도 둘째 알림은 처음 시킨 턴의 것이다
    assert_eq!(leave(&mut h, &mut st), left);
    let other = |h: &mut PluginHost, st: &mut UiState| ended(h, st, "s", SessionState::Idle, Some(TurnInfo { opener: Session, from_session_id: Some("o".into()), stop_reason: Some("end_turn".into()), is_error: false }), 0);
    assert_eq!(other(&mut h, &mut st), vec![]);
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), done);
    assert_eq!(leave(&mut h, &mut st), left);
    set_at(&mut st, "s", SessionState::Running, Some((Session, Some("o"), None)), 0);
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(other(&mut h, &mut st), vec![]);
    // k가 스스로 이어 하던 턴이 오류(사용량 한도)로 끝났다: 일이 끝났다고 하지 않는다. 이어 간 뒤의 결과는 알린다
    assert_eq!(leave(&mut h, &mut st), left);
    set_tasks(&mut st, "k", 0);
    let mut i = st.sessions.get("k").cloned().unwrap();
    (i.state, i.turn) = (SessionState::Running, Some(TurnInfo { opener: Agent, from_session_id: Some("s".into()), stop_reason: None, is_error: false }));
    st.sessions.update(i.clone());
    (i.state, i.turn) = (SessionState::Idle, Some(TurnInfo { opener: Agent, from_session_id: Some("s".into()), stop_reason: Some("end_turn".into()), is_error: true }));
    st.sessions.update(i);
    h.lua.load(r#"require("porchr_code.notify.model").ending = -1"#).exec().unwrap();
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), plain);
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), done);
    // 첫 알림을 받고 다른 세션을 보고 있다 (notify_scope = "this"): 둘째는 온다. 그 밖의 s의 턴 끝은 오지 않는다
    assert_eq!(leave(&mut h, &mut st), left);
    st.session_id = "o".into();
    assert_eq!(user_turn(&mut h, &mut st), vec![]);
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), done);
    st.session_id = "s".into();
    // 흐름 넘기기로 연 단계의 일은 그 설정(기본 끔)을 따른다
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, turn(Flow, Some("end_turn"), false), 0), vec![]);
    sub_turn(&mut h, &mut st, "k", Session, 1);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), vec![]);
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), vec![]);
    st.notifier.flow_turn_end = true;
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), done);
    // notify_message_turn_end를 켰다: 턴마다 알리고 남은 작업은 말하지 않는다
    st.notifier.message_turn_end = true;
    sub_turn(&mut h, &mut st, "k", Session, 1);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), plain);
    assert_eq!(user_turn(&mut h, &mut st), plain);
    sub_turn(&mut h, &mut st, "k", Agent, 0);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), plain);
}

/// sub에 맡긴 일과 같이 볼 것: 백그라운드 작업도 남았으면 알림 하나, 이어 간 main 턴이 오류로 끝나면 바로 알린다, main이 끝남·지우는 중이 되면
/// 버린다, `notify_message_turn_end`를 켰으면 지금처럼(사용자 턴 끝을 바로, sub의 턴·이어 간 턴의 끝도)
#[test]
fn sub_wait_with_tasks_errors_and_message_turn_ends() {
    use TurnOpener::Session;
    let (mut h, mut st) = setup();
    let t = |what: &str| vec![("porchr · 세션 s".to_string(), what.to_string())];
    spawn_sub(&mut st, "k", 3);
    let working = |st: &mut UiState| set_at(st, "k", SessionState::Running, Some((Session, Some("s"), None)), 0);
    // 백그라운드 작업도 남았다: 둘 다 끝났을 때 하나
    working(&mut st);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 1), vec![]);
    set_at(&mut st, "k", SessionState::Idle, Some((Session, Some("s"), Some("end_turn"))), 0);
    assert_eq!(fire(&mut h, &mut st), vec![], "작업이 남았다");
    let mut i = st.sessions.get("s").cloned().unwrap();
    i.background_task_count = 0;
    st.sessions.update(i);
    assert_eq!(fire(&mut h, &mut st), t("턴과 sub 세션의 일이 끝났다"));
    // 다른 세션 o가 보낸 글로 연 s의 턴 (sub의 끝 보고가 아니다): 오류로 끝나도 알리지 않고 미룬 것은 그대로
    working(&mut st);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![]);
    set_at(&mut st, "s", SessionState::Running, Some((Session, Some("o"), None)), 0);
    let mut i = st.sessions.get("s").cloned().unwrap();
    (i.state, i.turn) = (SessionState::Idle, Some(TurnInfo { opener: Session, from_session_id: Some("o".into()), stop_reason: Some("max_turn_requests".into()), is_error: true }));
    st.sessions.update(i);
    assert_eq!(fire(&mut h, &mut st), vec![], "sub의 보고로 연 턴이 아니다");
    sub_done(&mut st, "k");
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), t("턴과 sub 세션의 일이 끝났다"));
    // 끝 보고로 이어 간 턴이 오류로 끝났다: 바로, 미룬 것은 버린다
    working(&mut st);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![]);
    sub_done(&mut st, "k");
    assert_eq!(report_turn(&mut h, &mut st, "k", "max_turn_requests", true), t("턴이 오류로 끝났다"));
    set_at(&mut st, "k", SessionState::Idle, Some((Session, Some("s"), Some("end_turn"))), 0);
    assert_eq!(fire(&mut h, &mut st), vec![], "버렸다");
    // 미루는 사이 main이 끝남이 됐다 (프로세스를 닫았다): 버린다
    working(&mut st);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), vec![]);
    set_at(&mut st, "s", SessionState::Exited, Some((TurnOpener::User, None, Some("end_turn"))), 0);
    set_at(&mut st, "k", SessionState::Idle, Some((Session, Some("s"), Some("end_turn"))), 0);
    assert_eq!(fire(&mut h, &mut st), vec![]);
    set_at(&mut st, "s", SessionState::Idle, Some((TurnOpener::User, None, Some("end_turn"))), 0);
    assert_eq!(fire(&mut h, &mut st), vec![], "다시 쉬어도 알리지 않는다");
    // notify_message_turn_end를 켰다: 지금처럼 사용자 턴 끝을 바로, 이어 간 턴의 끝도
    st.notifier.message_turn_end = true;
    working(&mut st);
    assert_eq!(ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0), t("턴이 끝났다"));
    set_at(&mut st, "k", SessionState::Idle, Some((Session, Some("s"), Some("end_turn"))), 0);
    assert_eq!(report_turn(&mut h, &mut st, "k", "end_turn", false), t("턴이 끝났다"));
}

/// 세션을 바꿔도 알림 설정은 설정 파일 값 그대로 (`porchr.state().notify`: 기본값으로 돌아가면 notify_turn_end = false가 풀린다)
#[test]
fn settings_survive_a_session_switch() {
    let (mut h, mut st) = setup();
    st.notifier.turn_end = false;
    st.notifier.wait = false;
    st.notifier.message_turn_end = true;
    st.notifier.scope = NotifyScope::All;
    let o = st.sessions.get("o").cloned().unwrap();
    let mut st = st.for_session(&o);
    h.start(&mut st);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    let n = &st.notifier;
    assert_eq!((n.turn_end, n.wait, n.message_turn_end, n.scope), (false, false, true, NotifyScope::All));
    assert_eq!(ended(&mut h, &mut st, "o", SessionState::Idle, user("end_turn"), 0), vec![], "notify_turn_end = false는 세션을 바꿔도");
}

/// 새로 생긴 답 대기 (엔진의 `Notifier::wants`·`sequence`에서 옮겼다): 보는 세션 것은 데스크톱 알림, notify_scope = "all"이면
/// 다른 세션 것도. 다른 세션 것은 화면 알림으로도 (다음 답 대기 세션으로 가는 키와). 붙을 때 이미 기다리던 것은 알리지 않는다,
/// notify_turn_end = false여도 답 대기는 알린다, notify = "off"면 데스크톱 알림이 없다 (화면 알림은 있다)
#[test]
fn new_waits_are_notified() {
    use crate::sessions::tests::perm;
    let (mut h, mut st) = setup();
    let fire = |h: &mut PluginHost, st: &mut UiState| notes(h.fire_ui(st, Rect::new(0, 0, 80, 24)));
    let mut me = info("s", SessionState::AwaitingPermission, 1, 2);
    me.pending_permissions.push(perm("p1"));
    st.sessions.update(me.clone());
    assert_eq!(fire(&mut h, &mut st), vec![("porchr · 세션 s".into(), "권한 요청: Bash ls".into())]);
    assert_eq!(fire(&mut h, &mut st), vec![], "한 번만");
    st.notifier.turn_end = false;
    me.pending_elicitations.push(porchr_proto::PendingElicitation { request_id: "q1".into(), tool_call_id: None, message: "색은?".into() });
    st.sessions.update(me.clone());
    assert_eq!(fire(&mut h, &mut st), vec![("porchr · 세션 s".into(), "질문: 색은?".into())], "notify_turn_end는 답 대기와 상관없다");
    // 다른 세션: 화면 알림은 늘, 데스크톱 알림은 notify_scope = "all"일 때
    let mut o = info("o", SessionState::AwaitingPermission, 2, 3);
    o.pending_permissions.push(perm("p2"));
    st.sessions.update(o.clone());
    assert_eq!(fire(&mut h, &mut st), vec![], "notify_scope = this");
    assert!(st.notice.as_ref().is_some_and(|(m, _)| m == "다른 세션이 답을 기다린다: 세션 o · 권한 요청: Bash ls (Ctrl+G 가기)"), "{:?}", st.notice);
    st.notifier.scope = NotifyScope::All;
    o.pending_permissions.push(perm("p3"));
    st.sessions.update(o.clone());
    assert_eq!(fire(&mut h, &mut st), vec![("porchr · 세션 o".into(), "권한 요청: Bash ls".into())]);
    st.notifier.mode = NotifyMode::Off;
    o.pending_permissions.push(perm("p4"));
    st.sessions.update(o.clone());
    assert_eq!(fire(&mut h, &mut st), vec![], "notify = off");
    assert!(st.notice.as_ref().is_some_and(|(m, _)| m.starts_with("다른 세션이 답을 기다린다")));
    // [ui] notify_wait = false: 데스크톱 알림이 없다 (다른 세션의 답 대기 화면 알림은 그대로)
    st.notifier.mode = NotifyMode::Osc9;
    st.notifier.wait = false;
    st.notice = None;
    o.pending_permissions.push(perm("p5"));
    st.sessions.update(o);
    me.pending_permissions.push(perm("p6"));
    st.sessions.update(me);
    assert_eq!(fire(&mut h, &mut st), vec![], "notify_wait = false");
    assert!(st.notice.as_ref().is_some_and(|(m, _)| m.starts_with("다른 세션이 답을 기다린다")));
}

/// 답 대기 알림의 터미널 바이트 (엔진의 `Notifier::sequence`가 쓰던 것과 같다): 방법·tmux 감싸기·제어 문자와 구분자 빼기는 엔진
#[test]
fn wait_notification_bytes() {
    use crate::sessions::tests::perm;
    let (mut h, mut st) = setup();
    let mut me = info("s", SessionState::AwaitingPermission, 1, 2);
    me.title = Some("작업;하나".into());
    let mut p = perm("p1");
    p.tool_call.title = Some("Bash\nls".into());
    me.pending_permissions.push(p);
    st.sessions.update(me);
    let (title, body) = notes(h.fire_ui(&mut st, Rect::new(0, 0, 80, 24))).into_iter().next().expect("알림");
    let mut n = crate::sessions::Notifier::default();
    assert_eq!(n.sequence_for(&title, &body).as_deref(), Some("\x07"));
    n.mode = NotifyMode::Osc9;
    assert_eq!(n.sequence_for(&title, &body).as_deref(), Some("\x1b]9;porchr · 작업,하나: 권한 요청: Bashls\x07"));
    n.mode = NotifyMode::Osc777;
    n.in_tmux = true;
    assert_eq!(n.sequence_for(&title, &body).as_deref(), Some("\x1bPtmux;\x1b\x1b]777;notify;porchr · 작업,하나;권한 요청: Bashls\x07\x1b\\"));
}

fn screen_at(h: &mut PluginHost, st: &mut UiState, w: u16, ht: u16) -> String {
    h.fire_ui(st, Rect::new(0, 0, w, ht));
    crate::view::screen(st, w, ht)
}

/// 알림 창: 새 알림을 맡아 대화 창 오른쪽 위에, 주의·오류는 테두리 제목, 새것이 위에 셋까지. 넷째도 맡는다 (엔진이 맨 아래 줄에 보이지 않는다)
#[test]
fn notice_windows_take_and_show_notices() {
    let (mut h, mut st) = setup();
    st.warn("시험 주의");
    let scr = screen_at(&mut h, &mut st, 80, 24);
    let rows: Vec<&str> = scr.lines().collect();
    assert!(rows[2].ends_with("┌ 주의 ─────┐ ") && rows[3].ends_with("│ 시험 주의 │ "), "대화 창 오른쪽 위 (위 여백 1 + 한 줄)\n{scr}");
    assert!(st.unclaimed_notices(9).is_empty(), "notify 플러그인이 맡았다");
    for m in ["하나", "둘"] {
        st.notify(m);
    }
    st.error("셋째는 오류");
    let scr = screen_at(&mut h, &mut st, 80, 24);
    let (a, b, c) = (scr.find("셋째는 오류").unwrap(), scr.find("│ 둘 ").unwrap(), scr.find("│ 하나 ").unwrap());
    assert!(a < b && b < c, "새것이 위\n{scr}");
    assert!(scr.contains("┌ 오류 ") && !scr.contains("시험 주의"), "셋까지 (넷째는 밀려난다)\n{scr}");
    assert!(st.unclaimed_notices(9).is_empty(), "밀려난 것도 맡은 채");
    st.log("기록은 뜨지 않는다");
    assert!(!screen_at(&mut h, &mut st, 80, 24).contains("기록은 뜨지 않는다"));
    // 낮은 화면(대화 창 글 칸 위부터 화면 아래까지가 6줄보다 낮다)에는 띄우지 않는다 (엔진이 그리던 알림 창과 같다)
    assert!(!screen_at(&mut h, &mut st, 80, 5).contains("셋째는 오류"));
    assert!(screen_at(&mut h, &mut st, 80, 24).contains("셋째는 오류"), "다시 커지면 다시 보인다");
    // 띄울 칸이 없을 때 온 알림은 맡지 않는다: porchr-ui가 맨 아래 줄 끝에 보인다 (아무 데도 안 보인 채 사라지지 않게)
    screen_at(&mut h, &mut st, 80, 5);
    st.notify("낮은 화면의 알림");
    let scr = screen_at(&mut h, &mut st, 80, 5);
    assert!(st.unclaimed_notices(9).iter().any(|n| n.msg == "낮은 화면의 알림") && scr.lines().last().unwrap().contains("낮은 화면의 알림"), "{scr}");
}

/// 알림 창의 테두리 색·제목은 수준마다 (terminal 테마: 오류 Error 빨강, 주의 Warn 노랑: 엔진이 그리던 알림 창과 같다), 대화 창 위 여백만큼 같이 내려온다
#[test]
fn notice_window_colors_and_padding() {
    use ratatui::style::Color;
    let (mut h, mut st) = setup();
    st.error("보내지 못했다");
    st.warn("설정 값이 틀렸다");
    let scr = screen_at(&mut h, &mut st, 80, 24);
    let lines: Vec<&str> = scr.lines().collect();
    let warn = lines.iter().position(|l| l.contains("설정 값이 틀렸다")).expect(&scr);
    let err = lines.iter().position(|l| l.contains("보내지 못했다")).expect(&scr);
    assert!(warn < err && lines[warn - 1].contains("┌ 주의 ") && lines[err - 1].contains("┌ 오류 "), "{scr}");
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    t.draw(|f| crate::view::draw(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let corner = |y: usize| {
        let x = (0..80u16).rev().find(|&x| buf.cell((x, y as u16)).unwrap().symbol() == "┌").unwrap();
        let c = buf.cell((x, y as u16)).unwrap();
        let title = buf.cell((x + 2, y as u16)).unwrap();
        (c.fg, title.modifier.contains(ratatui::style::Modifier::BOLD))
    };
    assert_eq!(corner(err - 1), (Color::Red, true), "오류 테두리는 Error 색, 제목은 굵게");
    assert_eq!(corner(warn - 1), (Color::Yellow, true), "주의 테두리는 Warn 색");
    // 배치 플러그인(porchr-code layout)이 대화 창 위 여백을 놓는다
    h.lua.load("porchr.opt.transcript_padding_top = 2; porchr.layout.refresh()").exec().unwrap();
    let scr = screen_at(&mut h, &mut st, 80, 24);
    assert_eq!(scr.lines().position(|l| l.contains("설정 값이 틀렸다")), Some(warn + 1), "여백이 한 줄 늘면 한 줄 내려온다\n{scr}");
}

/// 옵션 sounds: 데스크톱 알림과 같은 때 소리를 낸다 (턴 끝 → turn_end, 오류·에이전트가 턴 도중에 끝남 → error, 답 대기 → wait,
/// volume 그대로). `[ui] notify = "off"`여도 낸다, 멈춘 턴·턴 끝 이벤트·에이전트가 연 턴·notify_turn_end = false의 턴 끝은 없다, 미룬 턴
/// 끝은 작업이 다 끝났을 때. 시험 빌드의 소리는 적기만 한다
#[test]
fn sounds_play_at_the_notification_moments() {
    use crate::sessions::tests::perm;
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let dir = crate::testdir::TestDir::new("code-sounds");
    let f = |n: &str| {
        let p = dir.join(n);
        std::fs::write(&p, b"RIFF").unwrap();
        std::fs::canonicalize(&p).unwrap()
    };
    let (end, err, wait) = (f("end.wav"), f("err.wav"), f("wait.wav"));
    let code = code_dir();
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: true, cli: &[], screen: Some(&code), config: &missing, plugins_dirs: &[] });
    let mut h = PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다");
    // 사용자 init.lua처럼 읽은 뒤에 옵션을 놓는다 (처음 화면 크기를 받을 때 읽는다)
    h.lua.load(format!("porchr.opt.sounds = {{ turn_end = {:?}, error = {:?}, wait = {:?}, volume = 0.4 }}", end.to_str().unwrap(), err.to_str().unwrap(), wait.to_str().unwrap())).exec().unwrap();
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.sessions.set_all(vec![info("s", SessionState::Running, 1, 1), info("o", SessionState::Running, 2, 2)]);
    h.start(&mut st);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 0);
    ended(&mut h, &mut st, "s", SessionState::Idle, user("cancelled"), 0);
    ended(&mut h, &mut st, "s", SessionState::Idle, turn(TurnOpener::User, Some("max_turn_requests"), true), 0);
    st.notifier.mode = NotifyMode::Off;
    ended(&mut h, &mut st, "s", SessionState::Exited, turn(TurnOpener::User, Some("process_exited"), true), 0);
    // 지난 턴 끝 이벤트(다시 받는 것)·에이전트가 연 턴·미룬 턴(작업이 남았다)·notify_turn_end = false는 소리도 없다
    let ev = crate::model::tests::raw(5, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    h.on_event(&ev, &mut st);
    ended(&mut h, &mut st, "s", SessionState::Idle, turn(TurnOpener::Agent, Some("end_turn"), false), 0);
    ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 1);
    st.notifier.turn_end = false;
    ended(&mut h, &mut st, "s", SessionState::Idle, user("end_turn"), 1);
    let mut me = info("s", SessionState::AwaitingPermission, 1, 7);
    me.pending_permissions.push(perm("p1"));
    me.pending_permissions.push(perm("p2"));
    st.sessions.update(me);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    let v = 0.4;
    assert_eq!(h.sounds_played(), vec![(end.clone(), v), (err.clone(), v), (err, v), (wait, v)], "답 대기 둘이 한 번에 오면 소리는 하나");
    // 미룬 턴 끝은 작업이 다 끝났을 때 턴 끝 소리 (미룰 때의 설정으로)
    let mut me = info("s", SessionState::Idle, 1, 8);
    me.background_task_count = 0;
    st.sessions.update(me);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    assert_eq!(h.sounds_played().last(), Some(&(end, v)));
}

/// 옵션 sounds의 경로가 틀리면 알린다 (상대 경로는 읽은 뒤라 쓸 수 없다)
#[test]
fn bad_sound_paths_are_noticed() {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let code = code_dir();
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: true, cli: &[], screen: Some(&code), config: &missing, plugins_dirs: &[] });
    let mut h = PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다");
    h.lua.load(r#"porchr.opt.sounds = { turn_end = "end.wav" }"#).exec().unwrap();
    let mut st = UiState::new("s".into(), "/".into(), None);
    h.start(&mut st);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("end.wav")), "{:?}", st.notice);
    assert!(h.sounds_played().is_empty());
}
