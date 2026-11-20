//! 플러그인 API 3의 세션 찾기·세션 이름 읽기·동작 (로드맵 UP-6c, ADR-0039): 화면 묶음이 세션 고르기·세션 찾기·이름 바꾸기 창을 그릴 때
//! 쓰는 것. 무엇을 찾았나·어디로 가나는 엔진(코어 색인과 대화 창)이 알고, 어떤 글로 어떻게 보이나는 플러그인이 정한다.
//!
//! - `porchr.fetch("search", { query, cwd? })` → `{ hits = { hit, … }, more, indexing }`: 코어 색인(`search.query`)에서 모든 종류를 찾는다
//!   (결과 수는 코어 기본 200, `cwd`를 주면 그 폴더와 그 아래에서 일한 세션만). 묻지 못했으면 ok = false와 까닭 글 (창에 그대로 보일 글)
//! - hit = `{ session_id, seq, kind, ts, cwd, title, parent_tool_call_id, board_item_id, snippet, matches = { {start, end}, … } }`.
//!   `kind`는 `user`·`agent`·`thought`·`tool`·`ask`·`board`·`output`·`message`·`unknown`, `ts`는 유닉스 밀리초, `matches`는 `snippet` 안의
//!   찾은 말 자리 (글자 단위, 0부터, `end`는 빼고)
//! - 동작 `search.go{hit}`: 그 결과로 간다 (fetch가 준 hit 그대로). 이 세션이면 바로, 다른 세션이면 그 세션으로 바꾼 뒤 그 seq가 오면.
//!   원래 메시지가 없는 보드 항목은 그 세션의 보드 창에서 그 항목 (`board.show{id}`)
//! - 동작 `session.title.set{id, title?}`: 그 세션 이름을 바꾼다 (`title`이 없으면 자동 이름으로 되돌린다). 사용자가 정한 이름은 자동 이름보다
//!   늘 이긴다 (코어 `session.rename`)
//! - 엔진 동작 `search.sessions_word`는 커서 낱말(visual이면 고른 글)을 세션 찾기 말로 만들어 화면 플러그인의 `search.sessions{text}`를 부른다
//!
//! 표는 UI API라 Lua식 snake_case다. JSON null은 Lua nil.

use porchr_proto::rpc::{SearchHit, SearchKind, SearchParams, SearchResult, SearchSpan};
use serde_json::{json, Value};

/// 결과의 종류 이름 (`porchr search --kind`와 같은 이름)
fn kind_name(k: SearchKind) -> String {
    serde_json::to_value(k).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| "unknown".into())
}

/// 결과 하나의 표
pub fn hit_json(h: &SearchHit) -> Value {
    json!({
        "session_id": h.session_id,
        "seq": h.seq,
        "kind": kind_name(h.kind),
        "ts": h.ts,
        "cwd": h.cwd,
        "title": h.title,
        "parent_tool_call_id": h.parent_tool_call_id,
        "board_item_id": h.board_item_id,
        "snippet": h.snippet,
        "matches": h.matches.iter().map(|m| json!({ "start": m.start, "end": m.end })).collect::<Vec<_>>(),
    })
}

/// `porchr.fetch("search")`의 답
pub fn result_json(r: &SearchResult) -> Value {
    json!({ "hits": r.hits.iter().map(hit_json).collect::<Vec<_>>(), "more": r.more, "indexing": r.indexing })
}

/// `porchr.fetch("search", { query, cwd? })`의 인자 → 코어에 물을 것 (모든 종류, 결과 수는 코어 기본)
pub fn params(args: &Value) -> Result<SearchParams, String> {
    let query = match args.get("query") {
        Some(Value::String(q)) => q.clone(),
        _ => return Err(t!("plugin.action_arg_missing", name = "search", arg = "query").into_owned()),
    };
    let cwd = match args.get("cwd") {
        None | Some(Value::Null) => None,
        Some(Value::String(c)) => Some(c.clone()),
        Some(_) => return Err(t!("plugin.action_arg_missing", name = "search", arg = "cwd").into_owned()),
    };
    Ok(SearchParams { query, cwd, ..Default::default() })
}

/// `search.go{hit}`의 hit 표 → 결과 (fetch가 준 모양. `session_id`만 꼭 있어야 한다, 모르는 종류는 unknown)
pub fn hit_from_json(v: &Value) -> Result<SearchHit, String> {
    let bad = |k: &str| t!("plugin.action_arg_missing", name = "search.go", arg = format!("hit.{k}")).into_owned();
    let s = |k: &str| -> Result<Option<String>, String> {
        match v.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(x)) => Ok(Some(x.clone())),
            Some(_) => Err(bad(k)),
        }
    };
    let n = |k: &str| -> Result<Option<u64>, String> {
        match v.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(x) => x.as_u64().map(Some).ok_or_else(|| bad(k)),
        }
    };
    let session_id = s("session_id")?.ok_or_else(|| bad("session_id"))?;
    let kind = match s("kind")? {
        Some(k) => serde_json::from_value(Value::String(k)).unwrap_or(SearchKind::Unknown),
        None => SearchKind::Unknown,
    };
    let matches = match v.get("matches") {
        None | Some(Value::Null) => vec![],
        // 빈 Lua 표는 JSON 객체로 온다
        Some(Value::Object(o)) if o.is_empty() => vec![],
        Some(Value::Array(a)) => a
            .iter()
            .map(|m| match (m.get("start").and_then(Value::as_u64), m.get("end").and_then(Value::as_u64)) {
                (Some(start), Some(end)) => Ok(SearchSpan { start: start as usize, end: end as usize }),
                _ => Err(bad("matches")),
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(bad("matches")),
    };
    Ok(SearchHit {
        session_id,
        seq: n("seq")?,
        kind,
        ts: n("ts")?.unwrap_or(0),
        cwd: s("cwd")?.unwrap_or_default(),
        title: s("title")?,
        parent_tool_call_id: s("parent_tool_call_id")?,
        board_item_id: s("board_item_id")?,
        snippet: s("snippet")?.unwrap_or_default(),
        matches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit() -> SearchHit {
        SearchHit {
            session_id: "s1".into(),
            seq: Some(7),
            kind: SearchKind::Board,
            ts: 1_700_000_000_000,
            cwd: "/w".into(),
            title: Some("이름".into()),
            parent_tool_call_id: Some("t1".into()),
            board_item_id: Some("b2".into()),
            snippet: "코끼리 먹이".into(),
            matches: vec![SearchSpan { start: 0, end: 3 }],
        }
    }

    #[test]
    fn a_hit_round_trips_through_its_lua_table() {
        let h = hit();
        let v = hit_json(&h);
        assert_eq!(v["kind"], "board");
        assert_eq!(v["matches"][0]["end"], 3);
        assert_eq!(hit_from_json(&v).unwrap(), h, "fetch가 준 표 그대로 search.go에 주면 같은 결과");
        let r = result_json(&SearchResult { hits: vec![h], more: true, indexing: false });
        assert_eq!((r["more"].as_bool(), r["hits"].as_array().map(Vec::len)), (Some(true), Some(1)));
    }

    #[test]
    fn a_hit_table_needs_only_the_session_and_rejects_bad_shapes() {
        let h = hit_from_json(&json!({ "session_id": "s1", "kind": "새종류", "matches": {} })).unwrap();
        assert_eq!((h.kind, h.seq, h.matches.len()), (SearchKind::Unknown, None, 0), "모르는 종류는 unknown, 빈 표는 빈 자리");
        assert!(hit_from_json(&json!({ "seq": 1 })).is_err(), "세션이 없으면 오류");
        assert!(hit_from_json(&json!({ "session_id": "s1", "seq": "칠" })).is_err(), "seq는 수");
        assert!(hit_from_json(&json!({ "session_id": "s1", "matches": [{ "start": 1 }] })).is_err(), "자리는 start·end");
    }

    #[test]
    fn search_params_need_a_query() {
        let p = params(&json!({ "query": "코끼리", "cwd": "/w" })).unwrap();
        assert_eq!((p.query.as_str(), p.cwd.as_deref()), ("코끼리", Some("/w")));
        assert!(params(&json!({})).is_err());
        assert!(params(&json!({ "query": "a", "cwd": 3 })).is_err());
    }
}
