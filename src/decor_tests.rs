//! 대화 창 꾸미기 고리 시험 (로드맵 UP-5b, decor.rs): `porchr.transcript.decorate`의 네 종류, 같은 ctx는 다시 부르지 않기,
//! nil·오류·빼기·고장 난 플러그인 되돌리기. 시험 플러그인 fixtures/plugins/decorate (화면 시험 "대화 창 꾸미기 고리"와 같은 것)
use super::*;
use crate::view::tests::{push, state_with};
use porchr_proto::{EventBody, TurnEnded};
use std::path::PathBuf;

const TEST_SCREEN: ratatui::layout::Rect = ratatui::layout::Rect { x: 0, y: 0, width: 100, height: 40 };

fn decorate_fixture() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/decorate/init.lua"))
}

fn loaded(srcs: &[PluginSource]) -> (PluginHost, UiState) {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let (mut h, fails) = PluginHost::load_each(srcs).unwrap();
    assert!(fails.is_empty(), "{:?}", fails.iter().map(|f| &f.error).collect::<Vec<_>>());
    let mut st = state_with("subagent", false);
    h.start(&mut st);
    (h, st)
}

fn screen(h: &mut PluginHost, st: &mut UiState) -> String {
    h.fire_ui(st, TEST_SCREEN);
    crate::view::screen(st, 100, 40)
}

fn calls(h: &PluginHost) -> std::collections::BTreeMap<String, i64> {
    let t: Table = h.lua.globals().get("DECORATE_CALLS").unwrap();
    t.pairs::<String, i64>().map(|p| p.unwrap()).collect()
}

/// 네 종류가 그 글로 그려지고, 같은 ctx는 다시 부르지 않는다 (그릴 때마다 부르지 않는다). 블록이 바뀌면 그 블록만 다시
#[test]
fn hooks_draw_their_text_and_are_called_once_per_ctx() {
    let (mut h, mut st) = loaded(&[PluginSource::new("decorate", decorate_fixture())]);
    push(&mut st, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    let out = screen(&mut h, &mut st);
    assert!(out.contains("== END end_turn errors=0 =="), "turn_end: {out}");
    assert!(!out.contains("턴 끝 ("), "turn_end 고리가 있으면 엔진 기본 줄 대신: {out}");
    assert!(out.contains("[completed] "), "block_marker 도구: {out}");
    assert!(out.contains("=> sub tools="), "tool_summary 서브에이전트: {out}");
    let first = st.decor.calls.get();
    let by_kind = calls(&h);
    assert!(first > 0);
    for _ in 0..3 {
        screen(&mut h, &mut st);
    }
    assert_eq!(st.decor.calls.get(), first, "같은 ctx는 다시 부르지 않는다");
    assert_eq!(calls(&h), by_kind);
    // 화면 폭이 바뀌어도 ctx는 같다 (감기·자르기는 엔진)
    h.fire_ui(&mut st, TEST_SCREEN);
    let narrow = crate::view::screen(&mut st, 50, 40);
    assert!(narrow.contains("== END end_turn"), "{narrow}");
    assert_eq!(st.decor.calls.get(), first, "폭이 바뀌어도 다시 부르지 않는다");
    // 새 턴 끝 블록 하나 = 새 ctx 하나 (취소, 오류 수 1)
    let mut t = TurnEnded::new("cancelled", false);
    t.errors = Some(vec!["멈춤".into()]);
    push(&mut st, EventBody::TurnEnded(t));
    let out = screen(&mut h, &mut st);
    assert!(out.contains("== END cancelled errors=1 =="), "{out}");
    assert_eq!(calls(&h).get("turn_end:cancelled"), Some(&1));
    assert_eq!(calls(&h).get("turn_end:end_turn"), by_kind.get("turn_end:end_turn"), "앞 턴 끝 줄들은 다시 부르지 않는다");
}

/// 받은 ctx: 블록의 사실과 엔진 기본 모양(default·hl·icon). JSON null은 nil
#[test]
fn ctx_carries_facts_and_the_engine_default() {
    let (mut h, mut st) = loaded(&[PluginSource::new("decorate", decorate_fixture())]);
    h.lua
        .load(
            r#"
            SEEN = {}
            porchr.transcript.decorate("turn_end", function(ctx) SEEN.turn_end = ctx end)
            porchr.transcript.decorate("block_marker", function(ctx) if ctx.block == "tool" and not SEEN.tool then SEEN.tool = ctx end end)
            porchr.transcript.decorate("tool_summary", function(ctx) if ctx.subagent then SEEN.summary = ctx end end)
            "#,
        )
        .exec()
        .unwrap();
    push(&mut st, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    let out = screen(&mut h, &mut st);
    assert!(out.contains("턴 끝 (end_turn)"), "nil이면 엔진 기본 (최소 턴 끝 줄): {out}");
    let seen: Table = h.lua.globals().get("SEEN").unwrap();
    let te: Table = seen.get("turn_end").unwrap();
    assert_eq!(te.get::<String>("stop_reason").unwrap(), "end_turn");
    assert!(te.get::<LuaValue>("is_error").unwrap() == LuaValue::Boolean(false));
    assert_eq!(te.get::<i64>("errors").unwrap(), 0);
    assert_eq!(te.get::<String>("hl").unwrap(), "TurnEnd");
    assert_eq!(te.get::<String>("day").unwrap().len(), 10, "YYYY-MM-DD");
    let def: Table = te.get("default").unwrap();
    let chunk: Table = def.get(1).unwrap();
    assert!(chunk.get::<String>(1).unwrap().starts_with("턴 끝 (end_turn)"));
    assert_eq!(chunk.get::<String>(2).unwrap(), "TurnEnd");
    let tool: Table = seen.get("tool").unwrap();
    assert_eq!(tool.get::<String>("status").unwrap(), "completed");
    assert_eq!(tool.get::<String>("icon").unwrap(), "ToolDone");
    assert_eq!(tool.get::<String>("tool_kind").unwrap(), "ToolKindThink", "서브에이전트 Agent 도구는 think 종류");
    assert!(!tool.get::<bool>("nested").unwrap());
    let sum: Table = seen.get("summary").unwrap();
    assert!(sum.get::<LuaValue>("diff").unwrap().is_nil(), "없는 칸은 nil (JSON null이 아니라)");
    let sub: Table = sum.get("subagent").unwrap();
    assert!(sub.get::<i64>("tools").unwrap() >= 1);
}

/// 오류면 알리고 그 고리를 뺀다 (앞에 놓은 고리가 다시 이긴다), nil이면 엔진 기본, decorate(kind, nil)은 그 종류를 모두 뺀다
#[test]
fn errors_drop_the_hook_and_nil_removes_the_kind() {
    let (mut h, mut st) = loaded(&[PluginSource::new("decorate", decorate_fixture())]);
    push(&mut st, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    h.lua.load(r#"porchr.transcript.decorate("turn_end", function(ctx) error("일부러 낸 오류") end)"#).exec().unwrap();
    let out = screen(&mut h, &mut st);
    // 턴 끝 줄 둘(녹화의 것과 넣은 것) 모두: 오류가 난 그 블록도 앞 고리로 (오류 결과를 담아 두지 않는다)
    assert_eq!(out.matches("== END end_turn").count(), 2, "오류 난 고리를 빼면 앞에 놓은 시험 플러그인 고리가 다시 이긴다: {out}");
    assert!(!out.contains("턴 끝 ("), "{out}");
    let errs: Vec<&str> = st.history.iter().map(|n| n.msg.as_str()).filter(|m| m.contains("transcript.decorate turn_end")).collect();
    assert_eq!(errs.len(), 1, "한 번 알린다: {:?}", st.history.iter().map(|n| &n.msg).collect::<Vec<_>>());
    assert!(errs[0].contains("일부러 낸 오류"), "{}", errs[0]);
    screen(&mut h, &mut st);
    assert_eq!(st.history.iter().filter(|n| n.msg.contains("transcript.decorate turn_end")).count(), 1, "다시 그려도 또 알리지 않는다");
    // 모르는 종류는 바로 오류
    let e = h.lua.load(r#"porchr.transcript.decorate("frame", function() end)"#).exec().unwrap_err();
    assert!(e.to_string().contains("모르는 꾸미기 종류: frame"), "{e}");
    // 그 종류를 모두 뺀다
    h.lua.load(r#"porchr.transcript.decorate("turn_end", nil)"#).exec().unwrap();
    let out = screen(&mut h, &mut st);
    assert!(out.contains("턴 끝 (end_turn)") && !out.contains("== END"), "{out}");
}

/// 읽다가 고장 난 플러그인이 놓은 꾸미기 고리는 되돌린다 (앞 플러그인의 고리는 그대로)
#[test]
fn a_broken_plugins_decorations_are_rolled_back() {
    let dir = crate::testdir::TestDir::new("decor-broken");
    let broken = dir.join("init.lua");
    std::fs::write(&broken, "porchr.transcript.decorate('turn_end', function() return 'BROKEN' end)\nporchr.transcript.decorate('block_marker', function() return 'X ' end)\nerror('일부러')\n").unwrap();
    let (mut h, fails) = PluginHost::load_each(&[PluginSource::new("decorate", decorate_fixture()), PluginSource::new("broken", broken)]).unwrap();
    assert_eq!(fails.len(), 1);
    let mut st = state_with("subagent", false);
    h.start(&mut st);
    push(&mut st, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    let out = screen(&mut h, &mut st);
    assert!(out.contains("== END end_turn") && !out.contains("BROKEN"), "{out}");
    assert!(out.contains("[completed] ") && !out.contains("X "), "{out}");
}

/// 고리가 없으면 엔진 기본 모양 그대로 (플러그인이 없을 때와 같은 화면)
#[test]
fn without_hooks_the_transcript_is_the_engine_default() {
    let mut plain = state_with("subagent", false);
    push(&mut plain, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    let before = crate::view::screen(&mut plain, 100, 40);
    let (mut h, mut st) = loaded(&[PluginSource::new("decorate", decorate_fixture())]);
    for k in ["block_marker", "fold_summary", "tool_summary", "turn_end"] {
        h.lua.load(format!("porchr.transcript.decorate('{k}', nil)")).exec().unwrap();
    }
    push(&mut st, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    assert_eq!(screen(&mut h, &mut st), before);
    assert_eq!(st.decor.calls.get(), 0, "고리가 없으면 Lua를 부르지 않는다");
}
