//! 화면 묶음 porchr-code의 대화 창 꾸미기 플러그인 시험: 턴 끝 줄 `✻ Worked for 30s · done 3:10 AM`.
//! 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)를 찾기(discover.rs)대로 읽은 호스트로 그림을 본다. 턴 끝 줄 글이 Rust(progress.rs)였을
//! 때의 단위 시험을 옮겼다 (글 규칙은 그 플러그인의 model.lua)
use super::*;
use crate::model::Item;
use crate::view::tests::{push, state_with};
use porchr_proto::{EventBody, TurnEnded};
use ratatui::layout::Rect;
use std::path::{Path, PathBuf};
use unicode_width::UnicodeWidthStr;

fn code_dir() -> PathBuf {
    match std::env::var_os("PORCHR_CODE_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-code")),
    }
}

/// 화면 묶음 porchr-code만 (조작 플러그인 없이 내장 키맵). `config`가 있으면 그 설정 파일로 찾는다 (`[ui] disable`)
fn host(config: Option<&Path>) -> PluginHost {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let code = code_dir();
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: true, cli: &[], screen: Some(&code), config: config.unwrap_or(&missing), plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다")
}

fn drawn(h: &mut PluginHost, st: &mut UiState, w: u16, ht: u16) -> String {
    h.fire_ui(st, Rect::new(0, 0, w, ht));
    crate::view::screen(st, w, ht)
}

/// model.lua의 함수 하나를 부른다
fn model(h: &PluginHost) -> Table {
    h.lua.load(r#"return require("porchr_code.transcript.model")"#).eval().unwrap()
}

fn turn_end(h: &PluginHost, ctx: serde_json::Value) -> String {
    let f: Function = model(h).get("turn_end").unwrap();
    let v = h.lua.to_value_with(&ctx, SerializeOptions::new().serialize_none_to_null(false).serialize_unit_to_null(false)).unwrap();
    f.call(v).unwrap()
}

/// 걸린 시간 (Claude Code formatDuration)
#[test]
fn durations_like_claude_code() {
    let h = host(None);
    let f: Function = model(&h).get("duration").unwrap();
    let d = |ms: u64| f.call::<String>(ms).unwrap();
    assert_eq!(d(0), "0s");
    assert_eq!(d(30_400), "30s");
    assert_eq!(d(59_600), "1m 0s", "반올림한 60초는 1분");
    assert_eq!(d(65_000), "1m 5s");
    assert_eq!(d(3_723_000), "1h 2m 3s");
    assert_eq!(d(93_780_000), "1d 2h 3m");
}

/// 턴 끝 줄 글 (Claude Code 모양, 영어 하나): 까닭마다·걸린 시간·끝난 때(오늘이 아니면 날짜)·오류 수
#[test]
fn turn_end_lines() {
    let h = host(None);
    let now = 1_763_400_000_000u64;
    let day = crate::decor::day(now);
    let clock = |ms: u64| {
        let f: Function = model(&h).get("clock").unwrap();
        f.call::<String>((ms, day.clone())).unwrap()
    };
    let at = clock(now);
    assert!(at.ends_with(" AM") || at.ends_with(" PM"), "{at}");
    assert_eq!(at.split(' ').count(), 2, "오늘은 시각만: {at}");
    let line = |r: &str, err: bool, errors: usize, took: Option<u64>, at: Option<u64>| turn_end(&h, serde_json::json!({ "stop_reason": r, "is_error": err, "errors": errors, "took_ms": took, "at_ms": at, "day": day }));
    assert_eq!(line("end_turn", false, 0, Some(30_000), Some(now)), format!("✻ Worked for 30s · done {at}"));
    assert_eq!(line("cancelled", false, 1, Some(12_000), Some(now)), format!("✻ Interrupted after 12s · {at} · errors 1"));
    assert_eq!(line("process_exited", true, 0, Some(1_000), None), "✻ The agent process exited after 1s");
    assert_eq!(line("core_restarted", true, 0, None, None), "✻ The porchr core restarted");
    assert_eq!(line("core_restarted", true, 0, Some(10_800_000), Some(now)), format!("✻ The porchr core restarted · {at}"), "꺼져 있던 시간은 걸린 시간이 아니다");
    assert_eq!(line("max_tokens", true, 2, None, Some(now)), format!("✻ Ended with an error (max_tokens) · {at} · errors 2"));
    assert_eq!(line("refusal", false, 0, Some(2_000), None), "✻ Ended (refusal) after 2s");
    assert_eq!(line("end_turn", false, 0, None, Some(now)), format!("✻ Worked · done {at}"), "시작을 모르면 걸린 시간 없이");
    // 다른 날은 날짜를 붙인다
    let old = clock(now - 3 * 86_400_000);
    assert!(["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().any(|m| old.starts_with(m)) && (old.ends_with(" AM") || old.ends_with(" PM")), "{old}");
    assert_eq!(old.split(' ').count(), 4, "{old}");
}

/// 화면: porchr-code가 있으면 Claude Code 모양 턴 끝 줄 (흐린 회색 246, 멈춤은 오류 수, 좁으면 감는다)
#[test]
fn the_plugin_draws_the_turn_end_line() {
    let mut h = host(None);
    let mut st = state_with("multiturn", false);
    h.start(&mut st);
    let scr = drawn(&mut h, &mut st, 100, 24);
    assert!(scr.contains("✻ Worked"), "{scr}");
    assert!(!scr.contains("턴 끝 ("), "엔진의 최소 줄 대신: {scr}");
    let mut st = state_with("interrupt", false);
    h.start(&mut st);
    let scr = drawn(&mut h, &mut st, 40, 20);
    assert!(scr.contains("✻ Interrupted after") && scr.contains("errors 1"), "턴 오류 글이 있으면 수를 붙인다 (영어 하나, 좁으면 감는다)\n{scr}");
    for line in scr.lines() {
        assert!(UnicodeWidthStr::width(line) <= 40, "넘친 줄: {line}");
    }
    // terminal 테마(porchr-code theme 플러그인의 기본)의 흐린 회색
    let mut st = UiState::new("s".into(), "/w".into(), None);
    h.start(&mut st);
    st.transcript.items = vec![
        Item::User { text: "질문".into(), message_id: None, images: vec![] },
        Item::TurnEnd { stop_reason: "end_turn".into(), is_error: false, errors: vec![], collapsed: true, took_ms: Some(3_000), at_ms: Some(1_763_400_000_000) },
    ];
    st.transcript.seqs = vec![1, 2];
    st.transcript.last_seq = 2;
    h.fire_ui(&mut st, Rect::new(0, 0, 60, 16));
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 16)).unwrap();
    t.draw(|f| crate::view::draw(f, &mut st)).unwrap();
    let buf = t.backend().buffer().clone();
    let y = (0..16u16).find(|&y| (0..60u16).any(|x| buf.cell((x, y)).unwrap().symbol() == "✻")).expect("턴 끝 줄");
    let x = (0..60u16).find(|&x| buf.cell((x, y)).unwrap().symbol() == "W").unwrap();
    assert_eq!(buf.cell((x, y)).unwrap().fg, ratatui::style::Color::Indexed(246), "턴 끝 줄은 흐린 회색");
    let row: String = (0..60u16).map(|x| buf.cell((x, y)).unwrap().symbol().to_string()).collect();
    assert!(row.contains("✻ Worked for 3s · done "), "{row}");
}

/// transcript 플러그인을 끄면([ui] disable) 엔진의 최소 턴 끝 줄 (설정 lang)
#[test]
fn without_the_plugin_the_engine_draws_a_minimal_line() {
    let dir = crate::testdir::TestDir::new("code-transcript");
    let config = dir.join("config.toml");
    std::fs::write(&config, "[ui]\ndisable = [\"porchr-code.transcript\"]\n").unwrap();
    let mut h = host(Some(&config));
    let mut st = state_with("multiturn", false);
    h.start(&mut st);
    push(&mut st, EventBody::TurnEnded(TurnEnded::new("max_tokens", true)));
    let scr = drawn(&mut h, &mut st, 100, 30);
    assert!(scr.contains("턴 끝 (end_turn) · ") && scr.contains("턴 끝 (max_tokens)"), "{scr}");
    assert!(!scr.contains("✻ Worked") && !scr.contains("✻ Ended"), "{scr}");
}

/// theme 플러그인의 옵션 background: 대화 창·입력창 글 아래에 창을 채우게(cover) 놓는다. 테마 바탕(Normal)을 칠하지 않으면 바탕색이 있는 칸
/// 밑(z = -1073741825: 고르기·찾기 바탕이 그림 위에), 칠하면 글 바로 밑(z = -1). 테마를 바꾸면 포커스가 옮을 때 다시 본다.
/// 글 아래 그림을 그리지 않는 곳(시험은 그리는 길 none)에서도 놓아 두고 한 번 알린다. 없는 파일은 알린다
#[test]
fn background_option_places_images_under_the_text() {
    let dir = crate::testdir::TestDir::new("code-background");
    let pic = dir.join("bg.png");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/image/pic.png"), &pic).unwrap();
    let mut h = host(None);
    h.lua.load(format!("porchr.opt.background = {{ transcript = {:?}, input = {:?} }}", pic.to_str().unwrap(), dir.join("없음.png").to_str().unwrap())).exec().unwrap();
    let mut st = UiState::new("s".into(), "/".into(), None);
    h.start(&mut st);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    let placed = |st: &UiState| -> Vec<(crate::wins::WinName, i32, crate::graphics::Fit, Option<crate::boxflow::Side>)> {
        st.images.borrow().placements().map(|p| (p.win, p.z, p.fit, p.float)).collect()
    };
    // 시험의 테마는 terminal (Normal에 바탕이 없다)
    assert_eq!(placed(&st), vec![(crate::wins::WinName::TRANSCRIPT, -1073741825, crate::graphics::Fit::Cover, None)]);
    let notes: Vec<String> = st.history.iter().map(|n| n.msg.clone()).collect();
    assert!(notes.iter().any(|m| m.contains("없음.png")), "{notes:?}");
    assert!(notes.iter().any(|m| m.contains("배경 그림")), "{notes:?}");
    h.fire_ui(&mut st, Rect::new(0, 0, 90, 24));
    assert_eq!(st.images.borrow().placements().count(), 1, "화면 크기가 바뀌어도 한 번만");
    // 바탕을 칠하는 테마로 바꾸고 포커스가 옮으면 글 바로 밑으로
    assert!(st.set_theme("catppuccin-mocha"));
    st.set_focus(crate::wins::WinName::TRANSCRIPT);
    h.fire_ui(&mut st, Rect::new(0, 0, 90, 24));
    let z = placed(&st)[0].1;
    crate::theme::set_current(crate::theme::test_terminal());
    assert_eq!(z, -1, "칠하는 테마면 글 바로 밑");
}

/// 질문에 붙인 그림 상자 (images.lua): 높이는 옵션 칸 수(기본 4), 폭은 그림 비율대로 (칸 크기를 모르면 1:2), 대화 창 폭의 1/3까지.
/// 질문 블록이 상자 아래 끝까지 차지한다 (clear, 옵션 `clear = false`면 끈다).
/// file:// 주소를 푼다. 그림을 그리지 않는 곳(시험은 none)에서는 놓지 않는다 (놓기는 화면 시험이 tmux 안에서 본다)
#[test]
fn prompt_image_boxes() {
    let mut h = host(None);
    let m: Table = h.lua.load(r#"return require("porchr_code.transcript.images")"#).eval().unwrap();
    let size: Function = m.get("size").unwrap();
    let cell = h.lua.create_table().unwrap();
    cell.set("width", 8).unwrap();
    cell.set("height", 16).unwrap();
    assert_eq!(size.call::<(u32, u32)>((16, 16, mlua::Value::Nil, 8, 100)).unwrap(), (16, 8), "칸 크기를 모르면 칸 높이 = 폭 두 배");
    assert_eq!(size.call::<(u32, u32)>((8, 4, cell.clone(), 8, 100)).unwrap(), (32, 8));
    assert_eq!(size.call::<(u32, u32)>((1000, 10, cell, 8, 90)).unwrap(), (30, 8), "넓은 그림은 대화 창 폭의 1/3까지");
    let path: Function = m.get("path_of").unwrap();
    assert_eq!(path.call::<String>("file:///s/images/a%20b.png").unwrap(), "/s/images/a b.png");
    assert_eq!(path.call::<String>("file://localhost/x.png").unwrap(), "/x.png");
    assert_eq!(path.call::<Option<String>>("https://x/y.png").unwrap(), None);
    let dir = crate::testdir::TestDir::new("code-prompt-images");
    let pic = dir.join("1.png");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/image/pic.png"), &pic).unwrap();
    let mut st = UiState::new("s".into(), "/".into(), None);
    h.start(&mut st);
    let link = porchr_proto::ContentChunk {
        content: porchr_proto::ContentBlock::ResourceLink(porchr_proto::ResourceLink { uri: format!("file://{}", pic.display()), name: "Image #1".into(), mime_type: Some("image/png".into()) }),
        message_id: None,
        meta: None,
    };
    for (seq, body) in [(1, EventBody::UserMessageChunk(porchr_proto::ContentChunk::text("[Image #1] 무엇?", None))), (2, EventBody::UserMessageChunk(link))] {
        let v = serde_json::to_value(porchr_proto::Event { seq, session_id: "s".into(), ts: seq, body }).unwrap();
        let ev: porchr_proto::RawEvent = serde_json::from_value(v).unwrap();
        st.apply_event(&ev);
        h.on_event(&ev, &mut st);
    }
    assert_eq!(st.images.borrow().placements().count(), 0, "그리는 길이 none이면 상자를 놓지 않는다 (엔진의 그림 한 줄만)");
    let scr = drawn(&mut h, &mut st, 80, 12);
    assert!(scr.contains("[Image #1] 16×8 png"), "{scr}");
    // 그리는 곳이라 치고 (시험의 그리는 길은 none: 전역이라 바꾸지 않는다) 놓기·되감기·세션 바꾸기·한도
    h.lua.load(r#"local m = require("porchr_code.transcript.images"); m.drawable = function() return true end; m.max = 2"#).exec().unwrap();
    let count = |h: &PluginHost| h.lua.load(r#"return require("porchr_code.transcript.images").count()"#).eval::<u32>().unwrap();
    let feed = |h: &mut PluginHost, st: &mut UiState, sid: &str, seq: u64, body: EventBody| {
        let v = serde_json::to_value(porchr_proto::Event { seq, session_id: sid.into(), ts: seq, body }).unwrap();
        let ev: porchr_proto::RawEvent = serde_json::from_value(v).unwrap();
        h.on_event(&ev, st);
    };
    let img = |name: &str| {
        EventBody::UserMessageChunk(porchr_proto::ContentChunk {
            content: porchr_proto::ContentBlock::ResourceLink(porchr_proto::ResourceLink { uri: format!("file://{}", pic.display()), name: name.into(), mime_type: Some("image/png".into()) }),
            message_id: None,
            meta: None,
        })
    };
    feed(&mut h, &mut st, "s", 2, img("Image #1"));
    feed(&mut h, &mut st, "s", 2, img("Image #1"));
    assert_eq!(count(&h), 1, "같은 이벤트를 다시 받아도 한 번");
    let placed: Vec<_> = st.images.borrow().placements().map(|p| (p.float, p.anchor, p.session.clone(), p.height.map(|l| l.of(100)), p.clear)).collect();
    assert_eq!(placed, vec![(Some(crate::boxflow::Side::Right), crate::image_api::Anchor::Seq(2), Some("s".to_string()), Some(4), true)]);
    // 옵션: 높이와 clear = false
    h.lua.load(r#"porchr.opt.prompt_images = { height = 6, clear = false }"#).exec().unwrap();
    feed(&mut h, &mut st, "s", 4, img("Image #2"));
    let last = st.images.borrow().placements().last().map(|p| (p.height.map(|l| l.of(100)), p.clear));
    assert_eq!(last, Some((Some(6), false)));
    h.lua.load(r#"porchr.opt.prompt_images = nil"#).exec().unwrap();
    feed(&mut h, &mut st, "s", 3, EventBody::TurnRewound(porchr_proto::TurnRewound { prompt_seq: 1, text: "[Image #1] 무엇?".into() }));
    assert_eq!((count(&h), st.images.borrow().placements().count()), (0, 0), "되감은 턴의 상자는 치운다");
    feed(&mut h, &mut st, "s", 5, img("Image #1"));
    st.session_id = "t".into();
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 12));
    assert_eq!(count(&h), 0, "세션을 바꾸면 앞 세션 상자는 치운다");
    for seq in [7, 8, 9] {
        feed(&mut h, &mut st, "t", seq, img("Image #1"));
    }
    assert_eq!(count(&h), 2, "한도(시험은 2)를 넘으면 오래된 것부터 치운다");
    let anchors: Vec<_> = st.images.borrow().placements().map(|p| p.anchor).collect();
    assert_eq!(anchors, vec![crate::image_api::Anchor::Seq(8), crate::image_api::Anchor::Seq(9)]);
}
