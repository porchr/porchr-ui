//! 알림의 맡기·보내기 시험 (로드맵 UP-6a2, notify_api.rs, ADR-0039): 새 알림은 `on_ui("notify")`로 보내고, 알림 창 플러그인이 맡은 알림은
//! 엔진이 보이지 않는다. 맡지 않은 알림(플러그인이 없다·오류)은 엔진이 보인다. 알림을 받는 함수의 오류 알림은 그 함수에 다시 보내지 않는다
use super::*;
use crate::view::tests::state_with;
use ratatui::layout::Rect;

/// 시험 알림 창 플러그인: 받은 알림을 `got`에 적고 (`mode`에 따라) 맡는다
const PLUGIN: &str = r#"
  mode = mode or "claim"
  got = {}
  calls = 0
  porchr.on_ui("notify", function(ev)
    calls = calls + 1
    for _, n in ipairs(ev.new) do
      got[#got + 1] = string.format("%d:%s:%s:%d:%s", n.id, n.level, n.msg, n.ttl_ms, n.age_ms < 1000 and "새" or "옛")
      if (mode == "claim" or mode == "echo") and n.level ~= "debug" then porchr.notify.claim(n.id) end
      if mode == "echo" and n.msg == "첫 알림" then porchr.notify("받는 함수가 낸 알림", "info") end
    end
    if mode == "claim_then_error" then
      for _, n in ipairs(ev.new) do porchr.notify.claim(n.id) end
      error("맡은 뒤 일부러")
    end
    if mode == "error" then error("일부러 알림 오류") end
  end)
  function hist()
    local out = {}
    for _, n in ipairs(porchr.notify.history()) do out[#out + 1] = n.id .. ":" .. n.level .. ":" .. n.msg end
    return table.concat(out, " | ")
  end
"#;

fn host(mode: &str) -> (crate::plugin::tests::Loaded, UiState) {
    let mut l = crate::plugin::tests::plugin_src(&format!("mode = \"{mode}\"\n{PLUGIN}")).expect("읽기");
    let mut st = state_with("multiturn", false);
    l.host.start(&mut st);
    (l, st)
}

fn frame(h: &mut PluginHost, st: &mut UiState) -> String {
    h.fire_ui(st, Rect::new(0, 0, 100, 30));
    crate::view::screen(st, 100, 30)
}

fn got(h: &PluginHost) -> Vec<String> {
    h.lua.load("return got").eval::<Vec<String>>().unwrap()
}

/// 새 알림은 on_ui("notify")의 `new`로 (번호·수준·글·떠 있는 시간·나이, 기록도), 지난 알림은 `porchr.notify.history()`. 맡은 알림은 엔진이 보이지 않는다
#[test]
fn new_notices_go_to_on_ui_and_claimed_ones_are_not_drawn() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    frame(h, &mut st);
    st.warn("시험 주의");
    st.log("시험 기록");
    let scr = frame(h, &mut st);
    let g = got(h);
    let tail: Vec<&str> = g.iter().rev().take(2).rev().map(String::as_str).collect();
    let (w, d) = (st.history.len() as u64 - 1, st.history.len() as u64);
    assert_eq!(tail, [format!("{w}:warn:시험 주의:5000:새"), format!("{d}:debug:시험 기록:0:새")], "{g:?}");
    assert!(!scr.contains("시험 주의"), "맡은 알림은 엔진이 보이지 않는다\n{scr}");
    let hist: String = h.lua.load("return hist()").eval().unwrap();
    assert!(hist.ends_with(&format!("{w}:warn:시험 주의 | {d}:debug:시험 기록")), "{hist}");
    // 다시 그려도 같은 알림을 또 보내지 않는다
    let calls: u32 = h.lua.load("return calls").eval().unwrap();
    frame(h, &mut st);
    assert_eq!(h.lua.load("return calls").eval::<u32>().unwrap(), calls);
    // porchr.notify는 전처럼 부른다
    h.lua.load(r#"porchr.notify("Lua 알림", "error")"#).exec().unwrap();
    h.drain(&mut st);
    frame(h, &mut st);
    assert!(got(h).last().is_some_and(|x| x.ends_with(":error:Lua 알림:8000:새")), "{:?}", got(h));
    assert!(h.lua.load(r#"porchr.notify("x", "loud")"#).exec().is_err(), "모르는 수준은 오류");
}

/// 맡는 플러그인이 없거나 맡지 않으면 엔진이 보인다
#[test]
fn unclaimed_notices_are_drawn_by_the_engine() {
    let (mut l, mut st) = host("none");
    let h = &mut l.host;
    frame(h, &mut st);
    st.warn("맡지 않은 주의");
    let scr = frame(h, &mut st);
    assert!(got(h).iter().any(|x| x.contains("맡지 않은 주의")), "받기는 한다");
    assert!(scr.contains("맡지 않은 주의"), "맡지 않았으면 엔진이 보인다\n{scr}");
}

/// 받는 함수가 낸 알림도 같은 고리 안에서 다시 보낸다 (그리기 전에 맡아: 엔진 쪽에 한 번 비치지 않게)
#[test]
fn notices_raised_by_handlers_are_delivered_before_drawing() {
    let (mut l, mut st) = host("echo");
    let h = &mut l.host;
    frame(h, &mut st);
    st.notify("첫 알림");
    let scr = frame(h, &mut st);
    assert!(got(h).iter().any(|x| x.contains(":info:받는 함수가 낸 알림:")), "{:?}", got(h));
    assert!(!scr.contains("받는 함수가 낸 알림") && !scr.contains("첫 알림"), "둘 다 맡았다\n{scr}");
}

/// 받는 함수가 오류면: 한 번 알리고 그 함수를 뺀다 (오류 알림을 다시 보내지 않는다: 돌지 않는다, 새 알림마다 오류 알림이 그 알림을 가리지
/// 않는다). 그 뒤 알림은 엔진이 보인다. 맡은 뒤 오류면 그 맡기는 버린다
#[test]
fn a_failing_handler_does_not_loop_and_its_claims_are_dropped() {
    let (mut l, mut st) = host("error");
    let h = &mut l.host;
    st.warn("오류를 부를 알림");
    frame(h, &mut st);
    let calls: u32 = h.lua.load("return calls").eval().unwrap();
    assert_eq!(calls, 1);
    for _ in 0..5 {
        frame(h, &mut st);
    }
    assert_eq!(h.lua.load("return calls").eval::<u32>().unwrap(), calls, "오류 알림은 다시 보내지 않는다");
    let scr = frame(h, &mut st);
    assert!(scr.contains("오류: 플러그인 오류 (on_ui notify, 이 함수는 더 부르지 않는다)"), "그 오류 알림은 엔진이 보인다 (상태 줄 끝)\n{scr}");
    assert_eq!(st.history.iter().filter(|n| n.msg.contains("일부러 알림 오류")).count(), 1, "한 번만");
    st.warn("다음 알림");
    let scr = frame(h, &mut st);
    assert_eq!(h.lua.load("return calls").eval::<u32>().unwrap(), calls, "뺀 함수는 더 부르지 않는다");
    assert!(scr.contains("주의: 다음 알림"), "그 뒤 알림은 엔진이 보인다\n{scr}");
    // 맡은 뒤 오류
    let (mut l, mut st) = host("claim_then_error");
    let h = &mut l.host;
    frame(h, &mut st);
    st.warn("맡고 오류");
    frame(h, &mut st);
    assert!(st.unclaimed_notices(9).iter().any(|n| n.msg == "맡고 오류"), "오류로 끝난 함수의 맡기는 버린다 (엔진이 보인다)");
}

/// 세션을 바꿔도 지난 알림·번호·보낸 것·맡은 것은 그대로 (옛 알림을 다시 보내지 않는다)
#[test]
fn switching_sessions_keeps_delivery() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    st.warn("바꾸기 전");
    let scr = frame(h, &mut st);
    assert!(!scr.contains("바꾸기 전"));
    let n = got(h).len();
    let info = crate::sessions::tests::info("other-0001", porchr_proto::SessionState::Idle, 1, 1);
    let mut next = st.for_session(&info);
    h.start(&mut next);
    let scr = frame(h, &mut next);
    assert!(!scr.contains("바꾸기 전"), "맡은 것은 그대로\n{scr}");
    assert!(got(h)[n..].iter().all(|x| !x.contains("바꾸기 전")), "다시 보내지 않는다: {:?}", got(h));
    next.warn("바꾼 뒤");
    frame(h, &mut next);
    let last_id = next.history.last().unwrap().id;
    assert!(got(h).last().is_some_and(|x| x.starts_with(&format!("{last_id}:warn:바꾼 뒤"))), "번호는 이어 센다: {:?}", got(h));
}
