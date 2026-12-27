//! 플러그인 API 3의 휴지통: 화면 묶음이 휴지통 창을 그릴 때 쓰는 읽기·동작. 휴지통은 코어가 갖는다 (`session.delete`가 옮겨 둔 세션 기록).
//! 무엇이 들었나·되살리기·비우기는 코어가 하고, 어떤 글로 어떻게 보이나·되살린 뒤 어디로 가나는 플러그인이 정한다.
//!
//! - `porchr.fetch("trash")` → `{ entries = { entry, … }, total_bytes, total_size }` (코어 `trash.list`, 뒤에서: 폴더 크기를 재는 데 걸린다).
//!   지운 때가 늦은 것부터. entry = `{ entry, session_id, title, cwd, agent, parent_session_id, deleted_ts, bytes, size }`, `entry`는 아래
//!   동작에 주는 항목 이름, `size`는 읽기 좋은 크기 글
//! - 동작 `trash.restore{ entry }`: 그 세션을 목록으로 되살린다. 콜백 값 `{ session_id, promoted_from }` (`promoted_from`: 부모가 목록에 없어
//!   main으로 올렸으면 그 앞 부모). 화면을 옮기는 일은 플러그인이 한다
//! - 동작 `trash.empty{ entry }`(하나)·`trash.empty{ all = true }`(모두): 영구히 지운다. 되돌릴 수 없어 **늘 엔진의 확인 창**을 거친다
//!   (kind `trash`). 콜백은 다 지운 뒤 (값 `{ removed, bytes, failed }`), 그만두었으면 ok = false. 모두 지우기는 휴지통을 새로 읽어 묻고
//!   **확인 창에 보인 항목만** 지운다 (묻는 동안 다른 곳에서 지운 세션이 휩쓸리지 않게)
//!
//! 결과와 오류는 엔진이 알린다. 표는 UI API라 Lua식 snake_case다. JSON null은 Lua nil.

use crate::overlay::Confirm;
use crate::pasteevent::human_size;
use crate::state::{Effect, UiState};
use crate::wins::WinName;
use porchr_client::mux::MuxClient;
use porchr_proto::rpc::{code, method, TrashEmptyFailed, TrashEmptyParams, TrashEmptyResult, TrashEntry, TrashListResult, TrashRef, TrashRestoreResult};
use serde_json::{json, Value};

/// 휴지통에 할 일 (`label`: 알림에 쓰는 보이는 이름)
#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    Restore { entry: String, label: String },
    Delete { entry: String, label: String },
    /// 모두 비우기의 첫 걸음: 휴지통을 새로 읽는다 (답이 오면 확인 창). `from`: 부를 때 포커스가 있던 창
    AskAll { from: WinName },
    /// 확인 창에 보인 항목들
    DeleteAll { entries: Vec<String> },
}

/// 한 일의 답
#[derive(Debug)]
pub enum Done {
    Restored(TrashRestoreResult),
    Emptied(TrashEmptyResult),
    Listed(TrashListResult),
}

/// 코어에 보낸다 (app.rs가 뒤에서 부른다)
pub async fn run(client: &MuxClient, job: &Job) -> anyhow::Result<Done> {
    match job {
        Job::Restore { entry, .. } => client.call_as(method::TRASH_RESTORE, TrashRef { entry: entry.clone() }).await.map(Done::Restored),
        Job::Delete { entry, .. } => delete(client, std::slice::from_ref(entry)).await.map(Done::Emptied),
        Job::AskAll { .. } => list(client).await.map(Done::Listed),
        Job::DeleteAll { entries } => delete(client, entries).await.map(Done::Emptied),
    }
}

pub async fn list(client: &MuxClient) -> anyhow::Result<TrashListResult> {
    client.call_as(method::TRASH_LIST, json!({})).await
}

/// 항목을 하나씩 영구히 지운다. 지금 휴지통에 그 이름 그대로 있는 것만: 코어는 꼭 맞는 이름이 없으면 앞부분이 맞는 다른 항목을 고른다
/// (`<세션 id>`가 그사이 없어졌고 같은 세션을 또 지운 `<세션 id>-<밀리초>`가 남았을 때). 없어진 것은 할 일이 없는 것이다
async fn delete(client: &MuxClient, entries: &[String]) -> anyhow::Result<TrashEmptyResult> {
    let now = list(client).await?;
    let mut out = TrashEmptyResult::default();
    for entry in entries.iter().filter(|e| now.entries.iter().any(|n| n.entry == **e)) {
        match client.call_as::<_, TrashEmptyResult>(method::TRASH_EMPTY, TrashEmptyParams { entry: Some(entry.clone()), all: false }).await {
            Ok(r) => {
                out.removed.extend(r.removed);
                out.bytes += r.bytes;
                out.failed.extend(r.failed);
            }
            // 하나가 안 돼도 나머지는 지운다
            Err(e) => out.failed.push(TrashEmptyFailed { entry: entry.clone(), message: format!("{e:#}") }),
        }
    }
    Ok(out)
}

fn size(bytes: u64) -> String {
    human_size(usize::try_from(bytes).unwrap_or(usize::MAX))
}

/// 보이는 이름 (이름이 없으면 세션 id 8자)
fn label(e: &TrashEntry) -> String {
    e.title.clone().unwrap_or_else(|| crate::sessions::short(&e.session_id))
}

/// `porchr.fetch("trash")`의 답
pub fn list_json(r: &TrashListResult) -> Value {
    let entry = |e: &TrashEntry| {
        json!({
            "entry": e.entry,
            "session_id": e.session_id,
            "title": e.title,
            "cwd": e.cwd,
            "agent": e.agent,
            "parent_session_id": e.parent_session_id,
            "deleted_ts": e.deleted_ts,
            "bytes": e.bytes,
            "size": size(e.bytes),
        })
    };
    json!({ "entries": r.entries.iter().map(entry).collect::<Vec<_>>(), "total_bytes": r.total_bytes, "total_size": size(r.total_bytes) })
}

/// 코어가 거절한 까닭 글 (휴지통을 모르는 옛 코어는 그렇다고, 그 밖은 코어 글 그대로)
pub fn failed_text(rpc: Option<i64>, message: &str) -> String {
    match rpc {
        Some(code::METHOD_NOT_FOUND) => t!("trash.unsupported").into_owned(),
        _ => t!("trash.failed", error = message).into_owned(),
    }
}

impl UiState {
    /// 엔진 동작 `trash.restore`·`trash.empty` (인자의 모양은 `missing_arg`가 봤다)
    pub(crate) fn trash_action(&mut self, name: &str, args: &Value, cb: Option<u64>) -> Result<Vec<Effect>, String> {
        let entry = args.get("entry").and_then(|v| v.as_str()).map(String::from);
        let all = args.get("all").and_then(|v| v.as_bool()).unwrap_or(false);
        let found = entry.as_deref().and_then(|k| self.trash.as_ref()?.entries.iter().find(|e| e.entry == k)).cloned();
        let named = |entry: &str| found.as_ref().map(label).unwrap_or_else(|| crate::sessions::short(entry));
        match (name, entry, all) {
            ("trash.restore", Some(entry), _) => {
                let label = named(&entry);
                Ok(vec![Effect::Trash { job: Job::Restore { entry, label }, cb }])
            }
            ("trash.empty", Some(entry), false) => {
                let label = named(&entry);
                let line = match &found {
                    Some(e) => format!("· {label} ({})", size(e.bytes)),
                    None => format!("· {label}"),
                };
                self.trash_confirm(t!("trash.delete_title").into_owned(), line, Job::Delete { entry, label }, cb);
                Ok(vec![])
            }
            ("trash.empty", None, true) => Ok(vec![Effect::Trash { job: Job::AskAll { from: self.focus }, cb }]),
            // 하나인지 모두인지 모호하면 (둘 다·둘 다 없음) 아무것도 지우지 않는다
            _ => Err(t!("plugin.action_arg_missing", name = name, arg = "entry").into_owned()),
        }
    }

    fn trash_confirm(&mut self, title: String, line: String, job: Job, cb: Option<u64>) {
        self.open_confirm(Confirm {
            kind: "trash",
            title,
            lines: vec![line, String::new(), t!("trash.delete_note").into_owned()],
            yes: vec![Effect::Trash { job, cb }],
            hint: Some(t!("trash.delete_hint").into_owned()),
            cb,
            cb_in_effects: true,
            ..Default::default()
        });
    }

    /// 모두 비우기: 새로 읽은 휴지통을 확인 창에 보인다. 띄웠으면 true (콜백은 답한 뒤에). 비었거나, 읽는 동안 사용자가 그 창을 떠났거나
    /// (닫고 글을 쓰는 중에 확인 창을 만나지 않게) 다른 확인 창이 떴으면 하지 않는다
    fn trash_ask_all(&mut self, from: WinName, l: TrashListResult, cb: Option<u64>) -> bool {
        if l.entries.is_empty() {
            self.notify(t!("trash.already_empty"));
            return false;
        }
        if self.confirm.is_some() || self.focus != from {
            return false;
        }
        let line = t!("trash.empty_line", n = l.entries.len(), size = size(l.total_bytes));
        let entries = l.entries.into_iter().map(|e| e.entry).collect();
        self.trash_confirm(t!("trash.empty_title").into_owned(), format!("· {line}"), Job::DeleteAll { entries }, cb);
        true
    }

    /// 코어의 답을 알리고 콜백에 줄 것을 낸다 (`Err`는 거절한 까닭 글). None이면 콜백은 확인 창의 답이 부른다
    pub(crate) fn trash_done(&mut self, job: &Job, cb: Option<u64>, result: Result<Done, String>) -> Option<(bool, Value)> {
        Some(match result {
            Ok(Done::Listed(l)) => {
                let from = if let Job::AskAll { from } = job { *from } else { self.focus };
                if self.trash_ask_all(from, l, cb) {
                    return None;
                }
                (false, Value::Null)
            }
            Err(m) => {
                self.error(m.clone());
                (false, json!(m))
            }
            Ok(Done::Restored(r)) => {
                self.trash = None;
                let name = match job {
                    Job::Restore { label, .. } => label.clone(),
                    _ => crate::sessions::short(&r.session_id),
                };
                match &r.promoted_from {
                    Some(_) => self.notify(t!("trash.restored_as_main", name = name)),
                    None => self.notify(t!("trash.restored", name = name)),
                }
                (true, json!({ "session_id": r.session_id, "promoted_from": r.promoted_from }))
            }
            Ok(Done::Emptied(r)) => {
                self.trash = None;
                if r.removed.is_empty() && r.failed.is_empty() {
                    // 묻는 동안 다른 곳에서 되살리거나 지웠다: 지운 것이 없으니 지웠다고 하지 않는다
                    let m = t!("trash.gone").into_owned();
                    self.warn(m.clone());
                    return Some((false, json!(m)));
                }
                if !r.removed.is_empty() {
                    match job {
                        Job::Delete { label, .. } => self.notify(t!("trash.deleted", name = label, size = size(r.bytes))),
                        _ => self.notify(t!("trash.emptied", n = r.removed.len(), size = size(r.bytes))),
                    }
                }
                if let Some(first) = r.failed.first() {
                    self.error(t!("trash.left", n = r.failed.len(), entry = crate::sessions::short(&first.entry), error = first.message));
                }
                let failed: Vec<Value> = r.failed.iter().map(|f| json!({ "entry": f.entry, "message": f.message })).collect();
                (failed.is_empty(), json!({ "removed": r.removed, "bytes": r.bytes, "failed": failed }))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::ConfirmOutcome;
    use porchr_proto::rpc::TrashEmptyFailed;

    fn entry(id: &str, title: Option<&str>, bytes: u64) -> TrashEntry {
        TrashEntry { entry: id.into(), session_id: id.into(), title: title.map(String::from), cwd: Some("/w".into()), agent: Some("claude".into()), parent_session_id: None, deleted_ts: Some(5), bytes }
    }

    fn st() -> UiState {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut s = UiState::new("s".into(), "/".into(), None);
        s.trash = Some(TrashListResult { entries: vec![entry("aaaa1111-1", Some("첫 세션"), 3 * 1024 * 1024), entry("bbbb2222-2", None, 10)], total_bytes: 3 * 1024 * 1024 + 10 });
        s
    }

    fn notice(s: &UiState) -> &str {
        s.notice.as_ref().map(|(m, _)| m.as_str()).unwrap_or("")
    }

    #[test]
    fn the_list_has_readable_sizes() {
        let v = list_json(st().trash.as_ref().unwrap());
        assert_eq!((v["entries"][0]["title"].as_str(), v["entries"][0]["size"].as_str()), (Some("첫 세션"), Some("3.0 MB")));
        assert_eq!((v["entries"][1]["title"].is_null(), v["entries"][1]["size"].as_str()), (true, Some("1 KB")));
        assert_eq!((v["total_size"].as_str(), v["total_bytes"].as_u64()), (Some("3.0 MB"), Some(3 * 1024 * 1024 + 10)));
    }

    /// 되살리기는 묻지 않는다
    #[test]
    fn restore_does_not_ask() {
        let mut s = st();
        let job = Job::Restore { entry: "aaaa1111-1".into(), label: "첫 세션".into() };
        assert_eq!(s.trash_action("trash.restore", &json!({ "entry": "aaaa1111-1" }), Some(7)), Ok(vec![Effect::Trash { job: job.clone(), cb: Some(7) }]));
        assert!(s.confirm.is_none());
        let (ok, v) = s.trash_done(&job, None, Ok(Done::Restored(TrashRestoreResult { session_id: "aaaa1111".into(), promoted_from: None }))).unwrap();
        assert_eq!((ok, v["session_id"].as_str(), notice(&s)), (true, Some("aaaa1111"), "되살렸다: 첫 세션"));
        let (_, v) = s.trash_done(&job, None, Ok(Done::Restored(TrashRestoreResult { session_id: "aaaa1111".into(), promoted_from: Some("p".into()) }))).unwrap();
        assert_eq!((v["promoted_from"].as_str(), notice(&s)), (Some("p"), "되살렸다: 첫 세션 (부모 세션이 목록에 없어 main으로)"));
    }

    /// 영구히 지우기는 하나든 모두든 늘 묻고, 아니오면 콜백만
    #[test]
    fn deleting_always_asks() {
        let mut s = st();
        assert_eq!(s.trash_action("trash.empty", &json!({ "entry": "aaaa1111-1" }), Some(7)), Ok(vec![]));
        let c = s.confirm.as_ref().expect("확인 창");
        assert_eq!((c.kind, c.title.as_str(), c.lines[0].as_str()), ("trash", " 영구히 지우기 ", "· 첫 세션 (3.0 MB)"));
        assert_eq!(s.confirm_answer(ConfirmOutcome::No), vec![Effect::PluginCallback { id: 7, ok: false, value: None }]);
        s.trash_action("trash.empty", &json!({ "entry": "aaaa1111-1" }), Some(8)).unwrap();
        let one = Job::Delete { entry: "aaaa1111-1".into(), label: "첫 세션".into() };
        assert_eq!(s.confirm_answer(ConfirmOutcome::Yes), vec![Effect::Trash { job: one.clone(), cb: Some(8) }], "콜백은 다 지운 뒤에");

        // 모두: 새로 읽은 목록으로 묻고, 보인 항목만 지운다
        assert_eq!(s.trash_action("trash.empty", &json!({ "all": true }), Some(9)), Ok(vec![Effect::Trash { job: Job::AskAll { from: WinName::INPUT }, cb: Some(9) }]));
        let ask = Job::AskAll { from: WinName::INPUT };
        assert!(s.confirm.is_none());
        let fresh = TrashListResult { entries: vec![entry("bbbb2222-2", None, 10), entry("cccc3333", None, 10)], total_bytes: 20 };
        assert_eq!(s.trash_done(&ask, Some(9), Ok(Done::Listed(fresh))), None, "콜백은 답한 뒤에");
        assert_eq!(s.confirm.as_ref().map(|c| (c.title.as_str(), c.lines[0].as_str())), Some((" 휴지통 비우기 ", "· 휴지통의 세션 2개 모두 (1 KB)")));
        let all = Job::DeleteAll { entries: vec!["bbbb2222-2".into(), "cccc3333".into()] };
        assert_eq!(s.confirm_answer(ConfirmOutcome::Yes), vec![Effect::Trash { job: all.clone(), cb: Some(9) }]);

        let (ok, _) = s.trash_done(&one, None, Ok(Done::Emptied(TrashEmptyResult { removed: vec!["aaaa1111-1".into()], bytes: 3 * 1024 * 1024, failed: vec![] }))).unwrap();
        assert_eq!((ok, notice(&s)), (true, "영구히 지웠다: 첫 세션 (3.0 MB)"));
        assert!(s.trash.is_none(), "바뀐 휴지통은 다시 읽는다");
        let failed = vec![TrashEmptyFailed { entry: "bbbb2222-2".into(), message: "권한 없음".into() }];
        let (ok, v) = s.trash_done(&all, None, Ok(Done::Emptied(TrashEmptyResult { removed: vec!["x".into()], bytes: 10, failed }))).unwrap();
        assert_eq!((ok, v["failed"][0]["message"].as_str()), (false, Some("권한 없음")));
        assert!(notice(&s).contains("1개를 지우지 못했다") && notice(&s).contains("권한 없음"), "{}", notice(&s));
        let (ok, _) = s.trash_done(&one, None, Ok(Done::Emptied(TrashEmptyResult::default()))).unwrap();
        assert_eq!((ok, notice(&s)), (false, "그 세션은 이제 휴지통에 없다 (지운 것이 없다)"));
    }

    /// 하나인지 모두인지 모호하면 지우지 않는다. 빈 휴지통은 묻지 않는다. 그사이 뜬 다른 확인 창을 덮지 않는다. 읽은 적이 없는 항목도 묻는다
    #[test]
    fn unclear_or_empty_deletes_nothing() {
        let mut s = st();
        for bad in [json!({}), json!({ "all": false }), json!({ "entry": "aaaa1111-1", "all": true })] {
            assert!(s.trash_action("trash.empty", &bad, None).is_err(), "{bad}");
            assert!(s.confirm.is_none(), "{bad}");
        }
        let ask = Job::AskAll { from: WinName::INPUT };
        assert_eq!(s.trash_done(&ask, Some(3), Ok(Done::Listed(TrashListResult::default()))), Some((false, Value::Null)));
        assert_eq!((s.confirm.is_none(), notice(&s)), (true, "휴지통이 비어 있다"));
        s.confirm_delete(vec!["s".into()]);
        let other = s.confirm.clone();
        assert!(other.is_some());
        let one = TrashListResult { entries: vec![entry("aaaa1111-1", None, 1)], total_bytes: 1 };
        assert_eq!(s.trash_done(&ask, Some(3), Ok(Done::Listed(one.clone()))), Some((false, Value::Null)));
        assert_eq!(s.confirm, other);
        s.confirm = None;
        s.focus = WinName::TRANSCRIPT;
        assert_eq!(s.trash_done(&ask, Some(3), Ok(Done::Listed(one))), Some((false, Value::Null)));
        assert!(s.confirm.is_none(), "읽는 동안 그 창을 떠났다");
        s.trash = None;
        s.trash_action("trash.empty", &json!({ "entry": "cccc3333-3" }), None).unwrap();
        assert_eq!(s.confirm.take().map(|c| c.lines[0].clone()).as_deref(), Some("· cccc3333"));
    }

    #[test]
    fn refusals_are_told() {
        let mut s = st();
        let m = failed_text(Some(code::METHOD_NOT_FOUND), "모르는 메서드");
        assert!(m.contains("옛 코어"), "{m}");
        let m = failed_text(Some(code::TRASH_NOT_FOUND), "없는 항목");
        let (ok, v) = s.trash_done(&Job::AskAll { from: WinName::INPUT }, None, Err(m)).unwrap();
        assert_eq!((ok, v.as_str(), notice(&s)), (false, Some("휴지통: 없는 항목"), "휴지통: 없는 항목"));
    }
}
