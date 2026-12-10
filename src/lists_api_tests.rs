//! 목록 창이 읽는 것·부르는 동작 시험 (lists_api.rs): 키맵 목록·창 도움말 줄, 흐름·보고 파일 글, 세션 폴더,
//! 추가 사용량, 고르기 자리 `porchr.ui`, 보드 가져오기(고른 항목)·사용량 다시 묻기·보고 파일 고치기 동작
use super::*;
use porchr_proto::{FlowInfo, FlowStepInfo};

const PLUGIN: &str = r#"
  porchr.mode.define("n", { label = "N" })
  porchr.keymap.set("n", "x", "input.toggle", { desc = "입력창 켜고 끄기" })
  porchr.keymap.set("n", "a", function() end, { win = "tree", desc = "트리 키 A" })
  porchr.keymap.set("n", "b", function() end, { win = "tree", desc = "숨긴 트리 키", hidden = true })
  porchr.keymap.set("n", "c", function() end, { win = "board", desc = "보드 키" })
  -- 한글 상태용 자모 키 (떠 있는 창 키는 엔진의 한글 키 바꾸기를 거치지 않아 플러그인이 따로 묶는다): 목록·도움말에는 보이지 않는다
  porchr.keymap.set("n", "ㅁ", function() end, { win = "tree", desc = "트리 키 A" })
  porchr.keymap.set("n", "<C-ㅜ>", "input.toggle", { desc = "입력창 켜고 끄기" })
  porchr.keymap.set("n", "<leader>ㅡ", "my.thing")
  porchr.action.register("my.thing", function() end, { desc = "내 동작" })
  porchr.keymap.set("n", "<leader>m", "my.thing")
  -- 엔진 동작을 부르고 돌려준 값·오류를 적는다
  function call(name, args)
    local ok, err = pcall(porchr.action, name, args)
    return tostring(ok) .. ":" .. tostring(err)
  end
"#;

fn host() -> (crate::plugin::tests::Loaded, UiState) {
    let mut l = crate::plugin::tests::plugin_src(PLUGIN).expect("읽기");
    let mut st = UiState::new("s1".into(), "/".into(), None);
    l.host.start(&mut st);
    (l, st)
}

fn eval(h: &PluginHost, st: &UiState, src: &str) -> String {
    h.push_state(st);
    h.lua.load(src).eval::<String>().unwrap()
}

/// 키맵 목록: 엔진이 모은 줄(어디서·키·설명)과 leader, 창 도움말: 지금 모드에서 그 창에만 묶인 키 (숨긴 것 빼고)
#[test]
fn keymap_list_and_window_keys() {
    let (h, st) = host();
    let all = eval(&h, &st, r#"
        local k = porchr.keymap.list()
        local out = {}
        for _, it in ipairs(k.items) do
          if it.desc == "입력창 켜고 끄기" or it.desc == "내 동작" or it.desc == "숨긴 트리 키" then out[#out + 1] = it.place .. "|" .. it.keys .. "|" .. it.desc end
        end
        return tostring(k.leader) .. " / " .. table.concat(out, " / ")
    "#);
    assert_eq!(all, "Space / N|x|입력창 켜고 끄기 / N|<leader>m|내 동작 / N · 트리|b|숨긴 트리 키", "숨긴 키는 뒤로 (키맵 목록에는 보인다)");
    let win = eval(&h, &st, r#"
        local w = porchr.keymap.list({ win = "tree" })
        local out = {}
        for _, it in ipairs(w.items) do out[#out + 1] = it.keys .. " " .. it.desc end
        return w.label .. ": " .. table.concat(out, ", ")
    "#);
    assert_eq!(win, "트리: a 트리 키 A", "그 창에만 묶인 키, 숨긴 것 빼고");
    assert_eq!(eval(&h, &st, r#"local w = porchr.keymap.list({ win = "없는 창" }); return w.label .. ":" .. #w.items"#), "없는 창:0", "모르는 창은 그 이름, 키 없음");
    // 한글 자모가 든 키는 목록·창 도움말·바닥 안내에 없다 (키는 그대로 먹는다)
    let jamo = eval(&h, &st, r#"
        local out = {}
        for _, it in ipairs(porchr.keymap.list().items) do
          if it.keys:find("ㅁ") or it.keys:find("ㅜ") or it.keys:find("ㅡ") then out[#out + 1] = it.keys end
        end
        for _, it in ipairs(porchr.keymap.list({ win = "tree" }).items) do
          if it.keys:find("ㅁ") then out[#out + 1] = it.keys end
        end
        return table.concat(out, ",")
    "#);
    assert_eq!(jamo, "", "자모 키 줄은 빠진다");
    assert!(h.hints(WinName::TREE).iter().all(|l| !l.contains('ㅁ') && !l.contains('ㅜ') && !l.contains('ㅡ')), "바닥 안내에도 없다: {:?}", h.hints(WinName::TREE));
}

/// 흐름: 단계·넘기기 상태·보고 파일 자리, 보고 파일 글 (없으면 nil, 읽지 못하면 nil과 까닭). 흐름이 바뀌면 on_ui("flows")
#[test]
fn flows_and_report_text() {
    let dir = crate::testdir::TestDir::new("lists-flow");
    let p = dir.join("01-요청.md");
    std::fs::write(&p, "# 보고\n한 줄").unwrap();
    let (mut h, mut st) = host();
    h.lua.load(r#"FLOWS = 0; porchr.on_ui("flows", function() FLOWS = FLOWS + 1 end)"#).exec().unwrap();
    let step = |index: u32, report: Option<String>| FlowStepInfo {
        index,
        name: format!("단계{index}"),
        session_id: format!("s{index}"),
        earlier_session_ids: vec![],
        started_ts: 0,
        report_path: report,
        handoff: None,
    };
    st.sessions.flows = vec![FlowInfo { ended_ts: None,
        flow_id: "f1".into(),
        cwd: "/w".into(),
        created_ts: 1,
        path: "/flows/f1".into(),
        steps: vec![step(1, Some(p.display().to_string())), step(2, Some("/없는/곳/02.md".into())), step(3, None)],
    }];
    h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, 80, 24));
    let v = eval(&h, &st, r#"
        local f = porchr.flows()[1]
        local a = porchr.flow.report("f1", 1)
        local b, why = porchr.flow.report("f1", 2)
        local c, why3 = porchr.flow.report("f1", 3)
        return f.flow_id .. " " .. #f.steps .. " " .. f.steps[1].name .. " | " .. a .. " | " .. tostring(b) .. " " .. tostring(why ~= nil)
          .. " | " .. tostring(c) .. " " .. tostring(why3) .. " | " .. tostring(porchr.flow.report("없는 흐름", 1)) .. " | " .. FLOWS
    "#);
    assert_eq!(v, "f1 3 단계1 | # 보고\n한 줄 | nil true | nil nil | nil | 1");
    h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, 80, 24));
    assert_eq!(eval(&h, &st, "return tostring(FLOWS)"), "1", "바뀌지 않으면 다시 부르지 않는다");
    st.sessions.flows[0].steps.pop();
    h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, 80, 24));
    assert_eq!(eval(&h, &st, "return tostring(FLOWS)"), "2", "단계가 바뀌면 on_ui(\"flows\")");
}

/// 세션 폴더·옛 코어, 추가 사용량·에이전트 이름, 고르기 자리 porchr.ui (빈 표: 화면 묶음 pickers가 채운다)
#[test]
fn state_usage_and_ui_table() {
    let (h, mut st) = host();
    st.sessions_dir = Some("/st/sessions".into());
    st.usage.unsupported = true;
    st.usage.update(porchr_proto::rpc::AgentUsage {
        agent: "claude".into(),
        rate_limit: porchr_proto::RateLimit { overage_status: Some("allowed".into()), using_overage: Some(true), ..Default::default() },
        ts: 1000,
        session_id: "s1".into(),
        source: Default::default(),
    });
    let v = eval(&h, &st, r#"
        local s, u = porchr.state(), porchr.usage().claude
        return s.sessions_dir .. " " .. tostring(s.usage_unsupported) .. " | " .. u.agent .. " " .. u.overage_status .. " " .. tostring(u.using_overage)
          .. " " .. tostring(u.overage_disabled_reason) .. " | " .. type(porchr.ui) .. " " .. tostring(porchr.ui.select)
    "#);
    assert_eq!(v, "/st/sessions true | claude allowed true nil | table nil");
}

/// 엔진 동작: 보드 가져오기는 고른 항목(ids)을 바로, 사용량 다시 묻기, 흐름 단계의 보고 파일 고치기 (없으면 알리기, 단계 번호는 수)
#[test]
fn list_actions() {
    let (mut h, mut st) = host();
    st.sessions.flows = vec![FlowInfo { ended_ts: None,
        flow_id: "f1".into(),
        cwd: "/w".into(),
        created_ts: 1,
        path: "/flows/f1".into(),
        steps: vec![FlowStepInfo { index: 1, name: "a".into(), session_id: "s1".into(), earlier_session_ids: vec![], started_ts: 0, report_path: Some("/flows/f1/01-a.md".into()), handoff: None }],
    }];
    h.push_state(&st);
    let run = |h: &mut PluginHost, st: &mut UiState, src: &str| -> (String, Vec<Effect>) {
        let r = eval(h, st, src);
        (r, h.drain(st))
    };
    let (r, e) = run(&mut h, &mut st, r#"return call("board.copy", { from = "old", ids = { "b1", "b3" } })"#);
    assert_eq!(r, "true:nil");
    assert_eq!(e, vec![Effect::BoardCopy { from: "old".into(), ids: vec!["b1".into(), "b3".into()] }]);
    let (_, e) = run(&mut h, &mut st, r#"return call("usage.refresh")"#);
    assert_eq!(e, vec![Effect::LoadUsage]);
    let (_, e) = run(&mut h, &mut st, r#"return call("flow.edit_report", { flow_id = "f1", index = 1 })"#);
    assert_eq!(e, vec![Effect::EditFile { path: "/flows/f1/01-a.md".into(), then: None }]);
    let (_, e) = run(&mut h, &mut st, r#"return call("flow.edit_report", { flow_id = "f1", index = 2 })"#);
    assert!(e.is_empty(), "보고 파일이 없으면 알리기만");
    assert!(st.history.iter().any(|n| n.msg.contains("보고")), "{:?}", st.history.iter().map(|n| &n.msg).collect::<Vec<_>>());
    let (r, _) = run(&mut h, &mut st, r#"return call("flow.edit_report", { flow_id = "f1", index = "1" })"#);
    assert!(r.starts_with("false:"), "단계 번호는 수: {r}");
    let (r, _) = run(&mut h, &mut st, r#"return call("flow.edit_report", { flow_id = "f1" })"#);
    assert!(r.starts_with("false:"), "단계 번호가 없으면 오류: {r}");
    // 흐름 끝내기·다시 열기
    let (r, e) = run(&mut h, &mut st, r#"return call("flow.end", { flow_id = "f1" })"#);
    assert_eq!((r.as_str(), e), ("true:nil", vec![Effect::FlowEnd { flow_id: "f1".into(), reopen: false }]));
    let (_, e) = run(&mut h, &mut st, r#"return call("flow.end", { flow_id = "f1", reopen = true })"#);
    assert_eq!(e, vec![Effect::FlowEnd { flow_id: "f1".into(), reopen: true }]);
    let (r, _) = run(&mut h, &mut st, r#"return call("flow.end", { flow_id = "f1", reopen = "yes" })"#);
    assert!(r.starts_with("false:"), "reopen은 참·거짓: {r}");
    let (r, _) = run(&mut h, &mut st, r#"return call("flow.end", {})"#);
    assert!(r.starts_with("false:"), "흐름 id가 없으면 오류: {r}");
}

/// 떠 있는 modal Lua 창(목록 창·글 받는 창)에 포커스가 있으면 그 창을 연 창이 포커스 모양 그대로 (테두리·고른 블록 표). 터미널 커서·키는
/// 진짜 포커스. modal이 아니거나 붙은 창이면 그렇지 않다
#[test]
fn the_window_under_a_modal_float_keeps_its_focused_look() {
    let mut l = crate::plugin::tests::plugin_src(r#"
        local b = porchr.buf.create()
        porchr.buf.set_lines(b, { "목록" })
        function open_modal()
          porchr.win.open(b, { name = "pick", float = { relative = "screen", row = 2, col = 2, width = 20, height = 3 }, border = "single", modal = true, enter = true })
        end
        function open_plain()
          porchr.win.open(b, { name = "plain", float = { relative = "screen", row = 2, col = 2, width = 20, height = 3 }, enter = true })
        end
    "#)
    .unwrap();
    let mut st = UiState::new("s".into(), "/".into(), None);
    l.host.start(&mut st);
    st.set_focus(WinName::INPUT);
    l.host.lua.load("open_modal()").exec().unwrap();
    let _ = l.host.drain(&mut st);
    assert_eq!(st.focus.name(), "pick");
    assert!(st.looks_focused(WinName::INPUT), "목록 창을 연 입력창은 포커스 모양");
    assert!(!st.looks_focused(WinName::TRANSCRIPT));
    l.host.lua.load(r#"porchr.win.close("pick")"#).exec().unwrap();
    let _ = l.host.drain(&mut st);
    assert_eq!(st.focus, WinName::INPUT, "닫으면 앞 창으로");
    st.set_focus(WinName::TRANSCRIPT);
    l.host.lua.load("open_plain()").exec().unwrap();
    let _ = l.host.drain(&mut st);
    assert_eq!(st.focus.name(), "plain");
    assert!(!st.looks_focused(WinName::TRANSCRIPT), "modal이 아닌 떠 있는 창은 포커스를 가져간다 (nvim처럼)");
}
