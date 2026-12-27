//! 화면 묶음 porchr-code의 휴지통 창 시험 (`trash.view`): 목록 줄, 되살려 열기·되살리기만, 영구히 지우기와 비우기의 확인 창, 다시 읽기.
//! 엔진의 읽기·동작은 trash_api.rs. 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)를 찾기대로 읽는다
use super::code_lists_tests::{list_window, T};
use super::*;
use crate::sessions::tests::info;
use crate::trash_api::{Done, Job};
use porchr_proto::rpc::{TrashEmptyResult, TrashEntry, TrashListResult, TrashRestoreResult};
use porchr_proto::SessionState::Idle;

fn entry(id: &str, title: Option<&str>, cwd: &str, parent: Option<&str>) -> TrashEntry {
    TrashEntry {
        entry: id.into(),
        session_id: id.into(),
        title: title.map(String::from),
        cwd: Some(cwd.into()),
        agent: Some("claude".into()),
        parent_session_id: parent.map(String::from),
        deleted_ts: None,
        bytes: 2 * 1024 * 1024,
    }
}

fn trash() -> TrashListResult {
    let entries = vec![entry("aaaa1111", Some("첫 세션"), "/w/one", None), entry("bbbb2222", None, "/w/two", Some("aaaa1111"))];
    TrashListResult { total_bytes: 4 * 1024 * 1024, entries }
}

fn open() -> T {
    let mut st = UiState::new("s".into(), "/w".into(), None);
    // 시험의 키는 사용자 키로 치지 않아 확인 창이 잠깐 예를 받지 않는다 (confirm_claim_tests.rs): 그 시간을 없앤다
    st.ask_settle = std::time::Duration::ZERO;
    st.sessions.set_all(vec![info("s", Idle, 1, 1)]);
    let mut t = T::new(true, None, st);
    let e = t.press("<Space>ft");
    assert_eq!(list_window(&t.h).map(|(p, r)| (p, r.len())), Some((" 휴지통 ".into(), 0)), "읽는 동안에도 창은 뜬다");
    assert!(t.frame().contains("휴지통을 읽는 중…"));
    answer_list(&mut t, &e, trash());
    t
}

/// 목록을 묻는 일이 하나 있어야 한다: 코어의 답을 준다 (app.rs `Background::TrashList`처럼)
fn answer_list(t: &mut T, effects: &[Effect], r: TrashListResult) {
    let ids: Vec<u64> = effects.iter().filter_map(|e| if let Effect::Fetch { name, id, .. } = e { (name == "trash").then_some(*id) } else { None }).collect();
    assert_eq!(ids.len(), 1, "{effects:?}");
    let v = crate::trash_api::list_json(&r);
    t.st.trash = Some(r);
    let more = t.h.callback(ids[0], true, Some(v), &mut t.st);
    assert!(more.is_empty(), "{more:?}");
    t.frame();
}

/// 코어가 그 일을 했다 (app.rs `Background::TrashDone`처럼): 콜백이 쌓은 일
fn done(t: &mut T, job: &Job, cb: Option<u64>, result: Result<Done, String>) -> Vec<Effect> {
    let (ok, v) = t.st.trash_done(job, cb, result).expect("콜백 값");
    let more = t.h.callback(cb.expect("콜백"), ok, Some(v), &mut t.st);
    t.frame();
    more
}

fn one_job(effects: Vec<Effect>) -> (Job, Option<u64>) {
    match effects.as_slice() {
        [Effect::Trash { job, cb }] => (job.clone(), *cb),
        e => panic!("휴지통에 할 일 하나: {e:?}"),
    }
}

#[test]
fn rows_and_title() {
    let mut t = open();
    let (title, rows) = list_window(&t.h).unwrap();
    assert_eq!(title, " 휴지통 (2개, 4.0 MB) ");
    assert_eq!(rows[0], ["모름", "2.0 MB", "/w/one", "첫 세션"]);
    assert_eq!(rows[1], ["모름", "2.0 MB", "/w/two", "bbbb2222 (sub)"], "이름이 없으면 세션 id, sub였으면 표시");
    assert_eq!(rows[2], ["", "4.0 MB", "", "휴지통 비우기 (모두 영구히 지우기)"]);
    t.press("two");
    assert_eq!(list_window(&t.h).unwrap().1.len(), 1, "글자로 거른다");
}

/// Enter: 되살리고 그 세션으로 (답이 온 뒤에 창이 닫힌다). 답을 기다리는 동안 다시 눌러도 한 번만
#[test]
fn enter_restores_and_opens() {
    let mut t = open();
    let (job, cb) = one_job(t.press("<CR>"));
    assert_eq!(job, Job::Restore { entry: "aaaa1111".into(), label: "첫 세션".into() });
    assert!(t.press("<CR>").is_empty(), "기다리는 동안에는 또 하지 않는다");
    assert!(list_window(&t.h).is_some(), "답이 올 때까지 창은 그대로");
    let more = done(&mut t, &job, cb, Ok(Done::Restored(TrashRestoreResult { session_id: "aaaa1111".into(), promoted_from: None })));
    assert_eq!(more, vec![Effect::SwitchSession("aaaa1111".into())]);
    assert!(list_window(&t.h).is_none());
    assert!(t.notices().iter().any(|n| n == "되살렸다: 첫 세션"));
}

/// Ctrl+R: 되살리기만. 창은 그대로이고 목록을 다시 읽는다. 코어가 거절해도 창은 남는다
#[test]
fn ctrl_r_restores_and_stays() {
    let mut t = open();
    let (job, cb) = one_job(t.press("<Down><C-r>"));
    assert_eq!(job, Job::Restore { entry: "bbbb2222".into(), label: "bbbb2222".into() });
    let more = done(&mut t, &job, cb, Ok(Done::Restored(TrashRestoreResult { session_id: "bbbb2222".into(), promoted_from: Some("aaaa1111".into()) })));
    answer_list(&mut t, &more, TrashListResult { entries: vec![trash().entries.remove(0)], total_bytes: 2 * 1024 * 1024 });
    assert_eq!(list_window(&t.h).map(|(p, r)| (p, r.len())), Some((" 휴지통 (1개, 2.0 MB) ".into(), 2)));
    let (job, cb) = one_job(t.press("<Up><C-r>"));
    let more = done(&mut t, &job, cb, Err("휴지통: 없는 항목".into()));
    answer_list(&mut t, &more, TrashListResult::default());
    assert!(t.frame().contains("휴지통이 비어 있다"));
    assert!(t.press("<CR><C-r><C-e>").is_empty(), "빈 창에서는 할 것이 없다");
}

/// Ctrl+E: 하나를 영구히 지우기 전에 확인 창 (이 창 위에). n이면 그대로, y면 지우고 목록을 다시 읽는다
#[test]
fn ctrl_e_asks_then_deletes_one() {
    let mut t = open();
    assert!(t.press("<C-e>").is_empty(), "묻기만 한다");
    let scr = t.frame();
    assert!(scr.contains(" 영구히 지우기 ") && scr.contains("· 첫 세션 (2.0 MB)") && scr.contains("되돌릴 수 없다"), "{scr}");
    assert!(t.st.confirm_by_plugin(), "휴지통 창 위에 확인 창이 다 보인다");
    let no = t.press("n");
    assert!(t.st.confirm.is_none());
    assert!(matches!(no.as_slice(), [Effect::PluginCallback { ok: false, .. }]), "{no:?}");
    let Effect::PluginCallback { id, ok, value } = no[0].clone() else { unreachable!() };
    let more = t.h.callback(id, ok, value, &mut t.st);
    answer_list(&mut t, &more, trash());

    t.press("<C-e>");
    let (job, cb) = one_job(t.press("y"));
    assert_eq!(job, Job::Delete { entry: "aaaa1111".into(), label: "첫 세션".into() });
    let more = done(&mut t, &job, cb, Ok(Done::Emptied(TrashEmptyResult { removed: vec!["aaaa1111".into()], bytes: 2 * 1024 * 1024, failed: vec![] })));
    answer_list(&mut t, &more, TrashListResult { entries: vec![trash().entries.remove(1)], total_bytes: 2 * 1024 * 1024 });
    assert_eq!(list_window(&t.h).unwrap().1[0][3], "bbbb2222 (sub)");
}

/// 맨 아래 줄의 Enter: 휴지통을 새로 읽고 확인 창으로 모두 비우기. 되살리기·하나 지우기 키는 그 줄에서 아무것도 하지 않는다
#[test]
fn the_last_row_empties_everything() {
    let mut t = open();
    assert!(t.press("<Up><Down><Down><C-r><C-e>").is_empty());
    assert!(t.st.confirm.is_none());
    let (job, cb) = one_job(t.press("<CR>"));
    assert_eq!(job, Job::AskAll { from: WinName::intern("ui_select") });
    assert_eq!(t.st.trash_done(&job, cb, Ok(Done::Listed(trash()))), None);
    let scr = t.frame();
    assert!(scr.contains(" 휴지통 비우기 ") && scr.contains("· 휴지통의 세션 2개 모두 (4.0 MB)"), "{scr}");
    let (job, _) = one_job(t.press("<CR>"));
    assert_eq!(job, Job::DeleteAll { entries: vec!["aaaa1111".into(), "bbbb2222".into()] });
}

/// 맨 끝 세션을 지우면 커서는 그 앞 세션으로 간다 (비우기 줄이 아니라: 같은 키를 또 눌러 모두 지우지 않게)
#[test]
fn deleting_the_last_session_does_not_land_on_the_empty_row() {
    let mut t = open();
    t.press("<Down><C-e>");
    let (job, cb) = one_job(t.press("<CR>"));
    assert_eq!(job, Job::Delete { entry: "bbbb2222".into(), label: "bbbb2222".into() });
    let more = done(&mut t, &job, cb, Ok(Done::Emptied(TrashEmptyResult { removed: vec!["bbbb2222".into()], bytes: 1, failed: vec![] })));
    answer_list(&mut t, &more, TrashListResult { entries: vec![trash().entries.remove(0)], total_bytes: 2 * 1024 * 1024 });
    t.press("<C-e>");
    assert_eq!(t.st.confirm.as_ref().map(|c| c.lines[0].as_str()), Some("· 첫 세션 (2.0 MB)"));
}

/// 코어와 끊긴 동안 건 일은 하지 않았다고 답이 온다 (app.rs): 다시 붙은 뒤 창이 그대로 듣는다
#[test]
fn a_refused_action_frees_the_window() {
    let mut t = open();
    let (_, cb) = one_job(t.press("<C-r>"));
    let more = t.h.callback(cb.unwrap(), false, Some(serde_json::json!("끊겼다")), &mut t.st);
    // 다시 읽기도 실패한다: 있던 줄을 지우지 않는다
    let id = more.iter().find_map(|e| if let Effect::Fetch { id, .. } = e { Some(*id) } else { None }).expect("다시 읽기");
    t.h.callback(id, false, Some(serde_json::json!("끊겼다")), &mut t.st);
    t.frame();
    assert_eq!(list_window(&t.h).unwrap().1.len(), 3);
    assert!(matches!(one_job(t.press("<C-r>")).0, Job::Restore { .. }));
}

/// 창을 닫은 뒤에 온 답은 화면을 옮기지 않는다 (되살리기는 끝났다). 다시 연 창에 앞 창의 목록이 들어가지도 않는다
#[test]
fn late_answers_do_not_move_the_screen() {
    let mut t = open();
    let (job, cb) = one_job(t.press("<CR>"));
    t.press("<Esc>");
    assert!(list_window(&t.h).is_none());
    let more = done(&mut t, &job, cb, Ok(Done::Restored(TrashRestoreResult { session_id: "aaaa1111".into(), promoted_from: None })));
    assert!(more.is_empty(), "{more:?}");
    let first = t.press("<Space>ft");
    t.press("<Esc>");
    let second = t.press("<Space>ft");
    answer_list(&mut t, &first, trash());
    assert_eq!(list_window(&t.h).unwrap().1.len(), 0, "앞 창의 답은 버린다");
    answer_list(&mut t, &second, trash());
    assert_eq!(list_window(&t.h).unwrap().1.len(), 3);
}

/// normal 조작은 Ctrl+X z (한글 상태의 ㅋ도)
#[test]
fn normal_controls_open_it_with_ctrl_x_z() {
    for key in ["<C-x>z", "<C-x>ㅋ"] {
        let mut st = UiState::new("s".into(), "/w".into(), None);
        st.sessions.set_all(vec![info("s", Idle, 1, 1)]);
        let mut t = super::code_keymap_tests::normal(st);
        let e = t.press(key);
        answer_list(&mut t, &e, trash());
        assert_eq!(list_window(&t.h).map(|(p, _)| p).as_deref(), Some(" 휴지통 (2개, 4.0 MB) "), "{key}");
    }
}
