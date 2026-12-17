//! 대화 창 꾸미기 고리 시험 (decor.rs): `porchr.transcript.decorate`의 네 종류, 같은 ctx는 다시 부르지 않기,
//! nil·오류·빼기·고장 난 플러그인 되돌리기. 시험 플러그인 fixtures/plugins/decorate (화면 시험 "대화 창 꾸미기 고리"와 같은 것)
use super::*;
use crate::model::Item;
use crate::view::tests::{push, state_with};
use porchr_proto::{EventBody, TurnEnded};
use ratatui::layout::Rect;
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

/// 모든 작업 과정(Work)을 접는다
fn fold_every_work(st: &mut UiState) {
    let spans = st.transcript.work_spans();
    assert!(!spans.is_empty());
    for r in spans {
        let k = st.transcript.block_key(r.start);
        st.transcript.work.set_folded(k, true);
    }
}

fn calls(h: &PluginHost) -> std::collections::BTreeMap<String, i64> {
    let t: Table = h.lua.globals().get("DECORATE_CALLS").unwrap();
    t.pairs::<String, i64>().map(|p| p.unwrap()).collect()
}

/// 고리 조각의 도는 글(`anim`)은 그릴 때의 칸으로 돈다: 대화 창 줄을 담아 두어도 그 블록은 다시 만든다
#[test]
fn hook_anim_keeps_turning_with_cached_rows() {
    let dir = crate::testdir::TestDir::new("decor-anim");
    let p = dir.join("anim.lua");
    std::fs::write(&p, r#"porchr.transcript.decorate("turn_end", function(ctx) return { { "SPIN-", anim = { frames = { "SPIN-A", "SPIN-B" }, ms = 60 } } } end)"#).unwrap();
    let (mut h, mut st) = loaded(&[PluginSource::new("anim", p)]);
    push(&mut st, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    crate::icons::set_frozen(None);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..12 {
        let out = screen(&mut h, &mut st);
        for f in ["SPIN-A", "SPIN-B"] {
            if out.contains(f) {
                seen.insert(f);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(35));
    }
    crate::icons::set_frozen(Some(4));
    assert_eq!(seen.len(), 2, "두 칸이 다 보인다: {seen:?}");
}

/// 접힌 작업 과정 줄(`fold_summary`, block = "work")의 도는 글도 돈다 (porchr-ui#40: 그 줄은 도는 글을 그렸는지 보지 않아 줄을
/// 담아 둔 채 멈췄다)
#[test]
fn work_fold_row_anim_keeps_turning() {
    let dir = crate::testdir::TestDir::new("decor-anim-hidden");
    let p = dir.join("anim.lua");
    std::fs::write(
        &p,
        r#"porchr.transcript.decorate("fold_summary", function(ctx)
  if ctx.block == "work" then return { { "HID-", anim = { frames = { "HID-A", "HID-B" }, ms = 60 } } } end
end)"#,
    )
    .unwrap();
    let (mut h, mut st) = loaded(&[PluginSource::new("anim", p)]);
    fold_every_work(&mut st);
    crate::icons::set_frozen(None);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..12 {
        let out = screen(&mut h, &mut st);
        for f in ["HID-A", "HID-B"] {
            if out.contains(f) {
                seen.insert(f);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(35));
    }
    crate::icons::set_frozen(Some(4));
    assert_eq!(seen.len(), 2, "두 칸이 다 보인다: {seen:?}");
}

/// 도는 글을 그린 블록이 창 밖이면 그리기마다 줄을 다시 모으지 않는다 (본문 버퍼도 그대로). 창에 보이면 돈다 (porchr-ui#40)
#[test]
fn offscreen_anim_does_not_rebuild_rows_every_draw() {
    let dir = crate::testdir::TestDir::new("decor-anim-off");
    let p = dir.join("anim.lua");
    std::fs::write(&p, r#"porchr.transcript.decorate("turn_end", function(ctx) return { { "SPIN-", anim = { frames = { "SPIN-A", "SPIN-B" }, ms = 60 } } } end)"#).unwrap();
    let (mut h, mut st) = loaded(&[PluginSource::new("anim", p)]);
    push(&mut st, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    for i in 0..40 {
        push(&mut st, EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text(&format!("뒤에 온 글 {i}\n\n둘째 줄"), Some(format!("later-{i}")))));
    }
    crate::icons::set_frozen(None);
    let out = screen(&mut h, &mut st);
    assert!(!out.contains("SPIN-"), "턴 끝 줄은 창 위로 나갔다: {out}");
    let built = st.body.built();
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(35));
        screen(&mut h, &mut st);
    }
    assert_eq!(st.body.built(), built, "창 밖의 도는 글로 본문 버퍼를 다시 만들지 않는다");
    // 위로 올려 보이게 하면 돈다
    st.body_follow = false;
    st.wins.view_mut(WinName::TRANSCRIPT).top = 0;
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..12 {
        let out = screen(&mut h, &mut st);
        for f in ["SPIN-A", "SPIN-B"] {
            if out.contains(f) {
                seen.insert(f);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(35));
    }
    crate::icons::set_frozen(Some(4));
    assert_eq!(seen.len(), 2, "보이면 두 칸이 다 보인다: {seen:?}");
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

/// 턴 끝 블록만 n개 (끝난 때가 모두 달라 ctx도 n개)
fn many_turn_ends(n: u64) -> UiState {
    let mut st = UiState::new("s".into(), "/w".into(), None);
    st.transcript.items = crate::tracked::TrackedVec::from((0..n)
        .map(|i| crate::model::Item::TurnEnd { stop_reason: "end_turn".into(), is_error: false, errors: vec![], collapsed: true, took_ms: Some(i), at_ms: Some(1_763_400_000_000 + i) })
        .collect::<Vec<_>>());
    st.transcript.seqs = (1..=n).collect();
    st.transcript.last_seq = n;
    st
}

/// 블록이 아무리 많아도 한 프레임에 쓰는 결과는 남아 다음 프레임에 다시 부르지 않는다 (옛 상한 8192보다 많아도).
/// 오래(64 프레임) 쓰지 않은 결과는 버린다 (스트리밍 중인 블록처럼 ctx가 자꾸 바뀌어도 쌓이지 않게)
#[test]
fn a_frame_keeps_what_it_uses_and_stale_results_are_dropped() {
    let (mut h, _) = loaded(&[PluginSource::new("decorate", decorate_fixture())]);
    let mut st = many_turn_ends(9000);
    h.start(&mut st);
    crate::view::screen(&mut st, 60, 20);
    let first = st.decor.calls.get();
    assert!(first >= 9000, "{first}");
    crate::view::screen(&mut st, 60, 20);
    crate::view::screen(&mut st, 60, 20);
    assert_eq!(st.decor.calls.get(), first, "다음 프레임은 담아 둔 것");
    // 블록 하나만 남기면, 64 프레임 뒤에는 그것만 남는다
    st.transcript.items.truncate(1);
    st.transcript.seqs.truncate(1);
    st.transcript.last_seq = 1;
    for _ in 0..130 {
        crate::view::screen(&mut st, 60, 20);
    }
    assert!(st.decor.cached() <= 4, "오래 쓰지 않은 결과는 버린다: {}", st.decor.cached());
}

/// 읽다가 고장 난 플러그인이 `decorate(kind, nil)`로 뺀 앞 플러그인의 고리는 되살린다
#[test]
fn a_broken_plugins_removal_is_undone() {
    let dir = crate::testdir::TestDir::new("decor-broken-nil");
    let broken = dir.join("init.lua");
    std::fs::write(&broken, "porchr.transcript.decorate('turn_end', nil)\nerror('일부러')\n").unwrap();
    let (mut h, fails) = PluginHost::load_each(&[PluginSource::new("decorate", decorate_fixture()), PluginSource::new("broken", broken)]).unwrap();
    assert_eq!(fails.len(), 1);
    let mut st = state_with("subagent", false);
    h.start(&mut st);
    let out = screen(&mut h, &mut st);
    assert!(out.contains("== END end_turn"), "앞 플러그인의 turn_end가 되살아난다: {out}");
}

/// 같은 플러그인(읽은 뒤면 읽은 뒤에 놓은 것끼리)이 같은 종류를 다시 놓으면 바꾼다 (쌓이지 않는다), 다시 놓으면 다시 부른다
#[test]
fn setting_the_same_kind_again_replaces_it() {
    let (mut h, mut st) = loaded(&[PluginSource::new("decorate", decorate_fixture())]);
    for i in 0..50 {
        h.lua.load(format!("porchr.transcript.decorate('turn_end', function() return 'AGAIN {i}' end)")).exec().unwrap();
    }
    assert!(format!("{:?}", st.decor).contains("(\"turn_end\", 2)"), "시험 플러그인 것 + 읽은 뒤 놓은 것 하나: {:?}", st.decor);
    let out = screen(&mut h, &mut st);
    assert!(out.contains("AGAIN 49"), "{out}");
    let calls = st.decor.calls.get();
    h.lua.load("porchr.transcript.decorate('turn_end', function() return 'AGAIN 50' end)").exec().unwrap();
    let out = screen(&mut h, &mut st);
    assert!(out.contains("AGAIN 50") && st.decor.calls.get() > calls, "다시 놓으면 담아 둔 것을 비우고 다시 부른다: {out}");
}

/// 꾸미기 함수 안에서: `decorate`는 오류, 쌓은 동작·알림은 하지 않고 한 번 알린다
#[test]
fn a_decoration_function_only_returns_text() {
    let (mut h, mut st) = loaded(&[PluginSource::new("decorate", decorate_fixture())]);
    h.lua
        .load(
            r#"
            NESTED = nil
            porchr.transcript.decorate("turn_end", function(ctx)
              local ok, e = pcall(porchr.transcript.decorate, "turn_end", nil)
              NESTED = tostring(e)
              porchr.notify("꾸미기 안에서 낸 알림")
              return "END " .. ctx.stop_reason
            end)
            "#,
        )
        .exec()
        .unwrap();
    let out = screen(&mut h, &mut st);
    assert!(out.contains("END end_turn"), "{out}");
    let nested: String = h.lua.globals().get("NESTED").unwrap();
    assert!(nested.contains("꾸미기 함수 안에서는 porchr.transcript.decorate를 부를 수 없다"), "{nested}");
    screen(&mut h, &mut st);
    let msgs: Vec<&str> = st.history.iter().map(|n| n.msg.as_str()).collect();
    assert!(!msgs.iter().any(|m| m.contains("꾸미기 안에서 낸 알림")), "쌓은 알림은 버린다: {msgs:?}");
    assert_eq!(msgs.iter().filter(|m| m.contains("안에서 부른 동작·알림은 하지 않는다")).count(), 1, "한 번 알린다: {msgs:?}");
    assert!(format!("{:?}", st.decor).contains("(\"turn_end\", 2)"), "고리는 그대로: {:?}", st.decor);
}

/// 서브에이전트 블록을 전부 펴도 안쪽 블록의 ctx는 nested = true (접힘·30줄 단계와 같다)
#[test]
fn inner_blocks_of_a_fully_opened_subagent_are_nested() {
    let (mut h, mut st) = loaded(&[PluginSource::new("decorate", decorate_fixture())]);
    h.lua
        .load(
            r#"
            NESTED_TOOLS = {}
            porchr.transcript.decorate("block_marker", function(ctx)
              if ctx.block == "tool" then NESTED_TOOLS[#NESTED_TOOLS + 1] = (ctx.tool_name or "?") .. "=" .. tostring(ctx.nested) end
            end)
            "#,
        )
        .exec()
        .unwrap();
    let agent = st.transcript.items.iter().position(|i| matches!(i, Item::Tool(t) if t.name.as_deref() == Some("Agent"))).unwrap();
    st.transcript.items[agent].open_full();
    screen(&mut h, &mut st);
    let seen: Vec<String> = h.lua.globals().get::<Table>("NESTED_TOOLS").unwrap().sequence_values::<String>().map(|v| v.unwrap()).collect();
    assert!(seen.contains(&"Agent=false".to_string()), "{seen:?}");
    let inner: Vec<&String> = seen.iter().filter(|s| !s.starts_with("Agent=") && !s.starts_with("Read=")).collect();
    assert!(!inner.is_empty() && inner.iter().all(|s| s.ends_with("=true")), "안쪽 도구는 nested: {seen:?}");
}

fn returning_default(fixture: &str, w: u16) -> (String, String, String, String) {
    let mut plain = state_with(fixture, false);
    let before = crate::view::screen(&mut plain, w, 60);
    let (mut h, _) = loaded(&[]);
    let mut st = state_with(fixture, false);
    h.start(&mut st);
    h.lua
        .load(
            r#"
            for _, k in ipairs({ "block_marker", "fold_summary", "tool_summary", "turn_end" }) do
              porchr.transcript.decorate(k, function(ctx) return ctx.default end)
            end
            "#,
        )
        .exec()
        .unwrap();
    h.fire_ui(&mut st, Rect::new(0, 0, w, 60));
    let after = crate::view::screen(&mut st, w, 60);
    assert!(st.decor.calls.get() > 0);
    (before, after, plain.body.text().to_string(), st.body.text().to_string())
}

/// `ctx.default`를 그대로 돌려주면 엔진 기본과 같다 (화면 글·꾸밈·본문 버퍼: 장식 폭, 탭, 한 줄로 자르는 결과 첫 줄까지)
#[test]
fn returning_the_default_draws_the_engine_default() {
    for fixture in ["subagent", "permission", "plan", "question", "interrupt", "markdown", "multiturn"] {
        for w in [100, 50] {
            let (before, after, body_before, body_after) = returning_default(fixture, w);
            assert_eq!(after, before, "{fixture} {w}");
            assert_eq!(body_after, body_before, "{fixture} {w}: 본문 버퍼 (장식 폭)");
        }
    }
}

/// 고리가 준 요약 줄: 첫 조각은 머리(장식), `cut`이 없으면 넘치는 줄을 감는다 (글을 잃지 않는다), `cut = true`면 한 줄로
#[test]
fn summary_lines_wrap_unless_cut() {
    let (mut h, mut st) = loaded(&[]);
    h.lua
        .load(
            r#"
            porchr.transcript.decorate("tool_summary", function(ctx)
              if ctx.first then
                return { { { "  ⇒ ", "ToolOutput" }, { ctx.first, "ToolOutput" } }, { { "  ✂ ", "Dim" }, { ctx.first, "Dim" }, cut = true } }
              end
            end)
            "#,
        )
        .exec()
        .unwrap();
    h.fire_ui(&mut st, Rect::new(0, 0, 100, 60));
    let out = crate::view::screen(&mut st, 100, 60);
    assert!(out.contains("    ⇒ Async agent launched successfully.") && out.contains("paste any part of it"), "감는다: {out}");
    assert!(out.contains("    ✂ Async agent") && out.contains("never quote or pa…"), "cut은 한 줄로: {out}");
    assert!(!st.body.text().contains('⇒') && !st.body.text().contains('✂'), "머리 조각은 장식: {}", st.body.text());
}

/// 잘못 돌려준 값은 오류 (알리고 엔진 기본), 고리가 준 넓은 머리표는 줄 폭의 반까지
#[test]
fn bad_values_and_wide_markers() {
    let (mut h, mut st) = loaded(&[]);
    h.lua
        .load(
            r#"
            porchr.transcript.decorate("turn_end", function() return 42 end)
            porchr.transcript.decorate("tool_summary", function() return "한 줄 글" end)
            porchr.transcript.decorate("block_marker", function(ctx) if ctx.block == "user" then return string.rep("x", 96) end end)
            "#,
        )
        .exec()
        .unwrap();
    let out = screen(&mut h, &mut st);
    let msgs: Vec<&str> = st.history.iter().map(|n| n.msg.as_str()).collect();
    assert!(msgs.iter().any(|m| m.contains("transcript.decorate turn_end")), "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("tool_summary는 줄 목록을 돌려준다")), "{msgs:?}");
    assert!(out.contains("턴 끝 (end_turn)"), "{out}");
    let user = out.lines().find(|l| l.contains("xxxx")).unwrap();
    let xs = user.chars().filter(|c| *c == 'x').count();
    assert!(xs <= 50, "머리표는 줄 폭의 반까지: {xs}\n{out}");
    assert!(user.contains('…'), "{user}");
}

/// 고리가 없어도 탭이 든 접힌 에이전트 출력 줄은 엔진 기본 길 (탭은 네 칸으로 편다, 날 탭이 화면에 들어가지 않는다)
#[test]
fn a_folded_output_with_a_tab_takes_the_engine_path_without_hooks() {
    use crate::model::OutputItem;
    use porchr_proto::AgentOutputKind as K;
    let text = format!("goroutine 1 [running]:\tmain.main()\t{}", "x".repeat(120));
    let item = Item::Output(OutputItem { kind: K::Stderr, source: "stderr".into(), text: Some(text), raw: serde_json::json!({}), meta: None, collapsed: true });
    let mut st = UiState::new("s".into(), "/w".into(), None);
    st.transcript.items = crate::tracked::TrackedVec::from(vec![item]);
    st.transcript.seqs = vec![1];
    st.transcript.last_seq = 1;
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 12)).unwrap();
    t.draw(|f| crate::view::draw(f, &mut st)).unwrap();
    let buf = t.backend().buffer().clone();
    assert!((0..12u16).all(|y| (0..60u16).all(|x| buf.cell((x, y)).unwrap().symbol() != "\t")), "날 탭이 칸에 없다");
    assert!(!st.body.text().contains('\t'), "{:?}", st.body.text());
    assert!(st.body.text().contains("running]:    main.main()"), "탭은 네 칸: {:?}", st.body.text());
}

/// 고장 난 플러그인이 놓았다가 nil로 뺀 자기 고리는 되살리지 않는다 (앞 플러그인 것만)
#[test]
fn a_broken_plugins_own_hook_is_not_revived() {
    let dir = crate::testdir::TestDir::new("decor-broken-own");
    let broken = dir.join("init.lua");
    std::fs::write(&broken, "porchr.transcript.decorate('turn_end', function() return 'BROKEN' end)\nporchr.transcript.decorate('turn_end', nil)\nerror('일부러')\n").unwrap();
    let (mut h, fails) = PluginHost::load_each(&[PluginSource::new("decorate", decorate_fixture()), PluginSource::new("broken", broken)]).unwrap();
    assert_eq!(fails.len(), 1);
    let mut st = state_with("subagent", false);
    h.start(&mut st);
    let out = screen(&mut h, &mut st);
    assert!(out.contains("== END end_turn") && !out.contains("BROKEN"), "{out}");
    assert!(format!("{:?}", st.decor).contains("(\"turn_end\", 1)"), "{:?}", st.decor);
}

/// 꾸미기 함수 안에서 부른 동작의 콜백도 남지 않는다
#[test]
fn dropped_actions_leave_no_callbacks() {
    let (mut h, mut st) = loaded(&[PluginSource::new("decorate", decorate_fixture())]);
    h.lua.load(r#"porchr.transcript.decorate("turn_end", function(ctx) porchr.action("session.new", { cwd = "/w" }, function() end) return "E" end)"#).exec().unwrap();
    screen(&mut h, &mut st);
    assert!(h.reg.borrow().callbacks.is_empty(), "버린 동작의 콜백");
    assert!(h.cmds.borrow().is_empty());
}

/// 접힌 작업 과정 줄의 고리 ctx (porchr#62): 블록 수와 종류별 수, 돌지 않는 Work는 running이 false. 고리가 준 글이 엔진 기본 글 대신
#[test]
fn work_fold_summary_gets_the_counts() {
    let (mut h, mut st) = loaded(&[PluginSource::new("decorate", decorate_fixture())]);
    fold_every_work(&mut st);
    let out = screen(&mut h, &mut st);
    let spans = st.transcript.work_spans();
    let r = spans[0].clone();
    let n = |f: fn(&Item) -> bool| st.transcript.items[r.clone()].iter().filter(|i| f(i)).count();
    let (tools, thoughts, messages) = (n(|i| matches!(i, Item::Tool(_))), n(|i| matches!(i, Item::Thought { .. })), n(|i| matches!(i, Item::Agent { .. })));
    let others = r.len() - tools - thoughts - messages;
    let want = format!("~~ work {} · tools {tools} · thoughts {thoughts} · messages {messages} · others {others} ~~", r.len());
    assert!(out.contains(&want), "{want}\n{out}");
    assert!(!out.contains("작업 과정 ·"), "고리가 준 글이 엔진 기본 글 대신\n{out}");
}
