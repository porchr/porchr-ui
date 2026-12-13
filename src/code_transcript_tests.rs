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
    st.transcript.items = crate::tracked::TrackedVec::from(vec![
        Item::User { text: "질문".into(), message_id: None, images: vec![] },
        Item::TurnEnd { stop_reason: "end_turn".into(), is_error: false, errors: vec![], collapsed: true, took_ms: Some(3_000), at_ms: Some(1_763_400_000_000) },
    ]);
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

/// 배경은 설정 파일 [ui.background]가 정한다 (엔진의 화면·창 배경): theme 플러그인은 배경을 놓지 않는다. 옛 옵션 background는 없다
#[test]
fn theme_plugin_places_no_background() {
    let dir = crate::testdir::TestDir::new("code-background");
    let pic = dir.join("bg.png");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/image/pic.png"), &pic).unwrap();
    let mut h = host(None);
    h.lua.load(format!("porchr.opt.background = {{ transcript = {:?}, input = {:?} }}", pic.to_str().unwrap(), pic.to_str().unwrap())).exec().unwrap();
    let mut st = UiState::new("s".into(), "/".into(), None);
    h.start(&mut st);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    let im = st.images.borrow();
    assert_eq!(im.placements().count(), 0);
    assert!(im.backgrounds.is_empty());
}

/// 질문에 붙인 그림 상자 (images.lua): 높이는 옵션 칸 수(기본 4), 폭은 그림 비율대로 (칸 크기를 모르면 1:2), 대화 창 폭의 1/3까지.
/// 질문 블록이 상자 아래 끝까지 차지한다 (clear, 옵션 `clear = false`면 끈다). 그 질문의 첫 그림 하나만 (porchr#35: 바로 앞 seq가 그림 조각인
/// 그림 조각은 같은 질문의 둘째 뒤 그림).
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
    feed(&mut h, &mut st, "s", 6, img("Image #1"));
    assert_eq!(count(&h), 1);
    // 나눈 window에서 다른 세션으로: 앞 세션을 다른 window가 보이는 동안은 그 상자를 둔다 (window마다 세션, porchr#52)
    let w2 = st.tab.split(1, crate::layout::Dir::Row, crate::splits::Buf::Session("s".into())).unwrap();
    st.tab.show(w2, crate::splits::Buf::Session("t".into()));
    st.session_id = "t".into();
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 12));
    assert_eq!(count(&h), 1, "다른 window가 앞 세션을 보이면 그 상자는 그대로");
    // 어느 window에도 보이지 않으면 치운다
    st.tab.close(1).unwrap();
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 12));
    assert_eq!(count(&h), 0, "보이지 않게 된 세션의 상자는 치운다");
    for seq in [7, 9, 11] {
        feed(&mut h, &mut st, "t", seq, img("Image #1"));
    }
    assert_eq!(count(&h), 2, "한도(시험은 2)를 넘으면 오래된 것부터 치운다");
    let anchors: Vec<_> = st.images.borrow().placements().map(|p| p.anchor).collect();
    assert_eq!(anchors, vec![crate::image_api::Anchor::Seq(9), crate::image_api::Anchor::Seq(11)]);
    // 같은 질문의 둘째·셋째 그림 (seq가 앞 그림 조각에 이어진다): 상자를 놓지 않는다
    feed(&mut h, &mut st, "t", 12, img("Image #2"));
    feed(&mut h, &mut st, "t", 13, img("Image #3"));
    let anchors: Vec<_> = st.images.borrow().placements().map(|p| p.anchor).collect();
    assert_eq!(anchors, vec![crate::image_api::Anchor::Seq(9), crate::image_api::Anchor::Seq(11)], "질문의 첫 그림만");
    // 다른 세션의 그림 조각이 끼어도 세션마다 센다
    feed(&mut h, &mut st, "u", 14, img("Image #1"));
    feed(&mut h, &mut st, "t", 15, img("Image #1"));
    assert_eq!(st.images.borrow().placements().last().map(|p| p.anchor), Some(crate::image_api::Anchor::Seq(15)), "앞 seq가 그 세션의 그림 조각이 아니면 첫 그림");
}

/// 질문 그림 셋 (모두 16×8, 세션 폴더 images/ 대신 시험 폴더): 글 조각 seq 1, 그림 조각 2·3·4
fn three_images(dir: &crate::testdir::TestDir) -> UiState {
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.apply_event(&gallery_event(1, EventBody::UserMessageChunk(porchr_proto::ContentChunk::text("세 그림", None))));
    for n in 1..=3u64 {
        let pic = dir.join(&format!("{n}.png"));
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/image/pic.png"), &pic).unwrap();
        let link = porchr_proto::ContentChunk {
            content: porchr_proto::ContentBlock::ResourceLink(porchr_proto::ResourceLink { uri: format!("file://{}", pic.display()), name: format!("Image #{n}"), mime_type: Some("image/png".into()) }),
            message_id: None,
            meta: None,
        };
        st.apply_event(&gallery_event(n + 1, EventBody::UserMessageChunk(link)));
    }
    st
}

fn gallery_event(seq: u64, body: EventBody) -> porchr_proto::RawEvent {
    let v = serde_json::to_value(porchr_proto::Event { seq, session_id: "s".into(), ts: seq, body }).unwrap();
    serde_json::from_value(v).unwrap()
}

/// 갤러리 창 (gallery.lua의 current()): (몇째, 몇 개, 제목). 닫혀 있으면 None
fn gallery(t: &super::code_lists_tests::T) -> Option<(u32, u32, String)> {
    t.h.lua
        .load(r#"local c = require("porchr_code.transcript.gallery").current(); if not c then return nil end; return { c.index, c.count, c.title }"#)
        .eval::<Option<Table>>()
        .unwrap()
        .map(|c| (c.get(1).unwrap(), c.get(2).unwrap(), c.get(3).unwrap()))
}

/// 그리는 곳이라 친다 (시험의 그리는 길은 none: 전역이라 바꾸지 않고 플러그인이 보는 함수만)
fn pretend_drawing(t: &super::code_lists_tests::T) {
    t.h.lua.load(r#"porchr.image.support = function() return { mode = "tmux", under_text = false } end"#).exec().unwrap();
}

/// 화면 글이 처음 보이는 칸 (넓은 글자는 두 칸)
fn text_cell(screen: &str, text: &str) -> (u16, u16) {
    for (y, line) in screen.lines().enumerate() {
        if let Some(i) = line.find(text) {
            return (crate::wrap::str_width(&line[..i]) as u16, y as u16);
        }
    }
    panic!("{text} 없음\n{screen}");
}

/// 왼쪽 단추로 누르고 뗀다 (끌지 않은 한 번 누르기)
fn left_click(t: &mut super::code_lists_tests::T, (x, y): (u16, u16), now: std::time::Instant) {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind as K};
    for kind in [K::Down(MouseButton::Left), K::Up(MouseButton::Left)] {
        let ev = MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::NONE };
        let e = crate::mouse::handle(&mut t.st, Some(&mut t.h), &ev, now);
        t.effects.extend(e);
        t.frame();
    }
}

fn arrow(t: &mut super::code_lists_tests::T, code: KeyCode) {
    t.key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// 질문 그림 갤러리 (gallery.lua, porchr#35), porchr-nvim: 그림 줄을 끌지 않고 한 번 누르면 그 그림부터 떠 있는 창에 크게 (제목
/// `[Image #2] 16×8 png · 2/3`, 창 글 칸에 contain으로 놓기, 포커스). ←/→·h/l로 넘기고 끝에서는 그대로, 넘기면 앞 그림은 놓는다.
/// Esc·q로 닫으면 대화 창으로 (그림도 놓는다). 그림 줄에서 Enter면 그 그림부터, 질문 글 줄은 열지 않는다. 창 밖을 누르면 닫힌다
#[test]
fn gallery_opens_from_image_lines_nvim() {
    let dir = crate::testdir::TestDir::new("code-gallery");
    let mut t = super::code_lists_tests::T::new(true, None, three_images(&dir));
    pretend_drawing(&t);
    let scr = t.frame();
    assert!(scr.contains("[Image #3] 16×8 png"), "{scr}");
    let now = std::time::Instant::now();
    left_click(&mut t, text_cell(&scr, "[Image #2]"), now);
    assert_eq!(gallery(&t), Some((2, 3, "[Image #2] 16×8 png · 2/3".into())), "그림 줄을 누르면 그 그림부터");
    assert_eq!(t.st.focus.name(), "image_gallery", "갤러리가 포커스를 받는다");
    let placed = |t: &super::code_lists_tests::T| -> Vec<(String, crate::graphics::Fit)> {
        t.st.images.borrow().placements().map(|p| (p.win.name().to_string(), p.fit)).collect()
    };
    assert_eq!(placed(&t), vec![("image_gallery".to_string(), crate::graphics::Fit::Contain)], "창 글 칸에 그 그림 하나 (대화 창 상자는 이 시험에서 놓지 않는다)");
    let scr = t.frame();
    assert!(scr.contains("[Image #2] 16×8 png · 2/3"), "제목: {scr}");
    assert!(scr.contains("←/→ h/l 넘기기 · Esc 닫기"), "바닥 안내 (nvim 조작): {scr}");
    t.press("l");
    assert_eq!(gallery(&t).map(|g| g.0), Some(3), "l은 다음");
    t.press("l");
    assert_eq!(gallery(&t).map(|g| g.0), Some(3), "마지막에서는 그대로");
    assert_eq!(placed(&t).len(), 1, "넘기면 앞 그림은 놓는다");
    arrow(&mut t, KeyCode::Left);
    t.press("h");
    assert_eq!(gallery(&t).map(|g| g.0), Some(1), "← h는 앞");
    t.press("h");
    assert_eq!(gallery(&t).map(|g| g.0), Some(1), "첫 그림에서는 그대로");
    arrow(&mut t, KeyCode::Right);
    assert_eq!(gallery(&t).map(|g| g.0), Some(2), "→는 다음");
    t.press("<Esc>");
    assert_eq!(gallery(&t), None, "Esc로 닫는다");
    assert!(placed(&t).is_empty(), "닫으면 그림을 놓는다");
    assert_eq!(t.st.focus, WinName::TRANSCRIPT, "닫으면 대화 창으로");
    // 누른 그림 줄에 글자 커서가 있다: j로 다음 그림 줄, Enter면 그 그림부터
    t.press("j<CR>");
    assert_eq!(gallery(&t).map(|g| (g.0, g.1)), Some((3, 3)), "그림 줄에서 Enter면 그 그림부터");
    t.press("q");
    assert_eq!(gallery(&t), None, "q로 닫는다");
    t.press("kkk<CR>");
    assert_eq!(gallery(&t), None, "질문 글 줄의 Enter는 열지 않는다");
    let scr = t.frame();
    left_click(&mut t, text_cell(&scr, "세 그림"), now + std::time::Duration::from_secs(1));
    assert_eq!(gallery(&t), None, "질문 글 줄을 눌러도 열지 않는다");
    // 창 밖을 누르면 (포커스가 나가면) 닫힌다
    let scr = t.frame();
    left_click(&mut t, text_cell(&scr, "[Image #1]"), now + std::time::Duration::from_secs(2));
    assert_eq!(gallery(&t).map(|g| g.0), Some(1));
    let bottom = t.ht - 1;
    left_click(&mut t, (1, bottom), now + std::time::Duration::from_secs(3));
    assert_eq!(gallery(&t), None, "창 밖을 누르면 닫힌다");
}

/// 갤러리를 여는 누르기: 그림 줄의 글자 위 (글 뒤 빈칸은 열지 않는다, 질문 그림 상자는 `gallery_opens_from_prompt_image_box`). 그림 줄을 두 번·세 번 누르면
/// 첫 누르기가 연 갤러리가 그대로다 (이어진 누르기가 갤러리 밖에 떨어져도 닫지 않고 낱말도 고르지 않는다)
#[test]
fn gallery_click_on_image_text_and_double_click() {
    let dir = crate::testdir::TestDir::new("code-gallery-click");
    let mut t = super::code_lists_tests::T::new(true, None, three_images(&dir));
    pretend_drawing(&t);
    let scr = t.frame();
    let (x, y) = text_cell(&scr, "[Image #2]");
    let now = std::time::Instant::now();
    let end = x + crate::wrap::str_width("[Image #2] 16×8 png") as u16;
    left_click(&mut t, (end + 2, y), now);
    assert_eq!(gallery(&t), None, "그림 줄 글 뒤 빈칸은 열지 않는다");
    left_click(&mut t, (x.saturating_sub(1), y), now + std::time::Duration::from_secs(1));
    assert_eq!(gallery(&t), None, "그림 줄 앞 빈칸도");
    left_click(&mut t, (end - 1, y), now + std::time::Duration::from_secs(2));
    assert_eq!(gallery(&t).map(|g| g.0), Some(2), "글 끝 글자는 연다");
    t.press("<Esc>");
    // 두 번 누르기: 둘째 누르기가 갤러리 밖에 떨어지게 갤러리를 작게
    let at = text_cell(&t.frame(), "[Image #1]");
    let t0 = now + std::time::Duration::from_secs(3);
    left_click(&mut t, at, t0);
    assert_eq!(gallery(&t).map(|g| g.0), Some(1));
    t.h.lua.load(r#"porchr.win.set_config("image_gallery", { float = { relative = "screen", row = 0, col = 90, width = 8, height = 4 } })"#).exec().unwrap();
    t.frame();
    left_click(&mut t, at, t0 + std::time::Duration::from_millis(100));
    left_click(&mut t, at, t0 + std::time::Duration::from_millis(200));
    assert_eq!(gallery(&t).map(|g| g.0), Some(1), "두 번·세 번 누르기의 이어진 누르기는 버린다");
    assert_eq!(t.st.focus.name(), "image_gallery");
    assert!(t.st.body.visual().is_none(), "낱말을 고르지 않는다");
    // 다른 칸 누르기는 평소대로 (창 밖이면 닫힌다)
    let text = text_cell(&t.frame(), "세 그림");
    left_click(&mut t, text, t0 + std::time::Duration::from_millis(300));
    assert_eq!(gallery(&t), None, "다른 칸 누르기는 평소대로");
}

/// 대화 창의 질문 그림 상자(images.lua가 질문에 붙인 상자)를 눌러도 갤러리를 연다: 그 질문의 첫 그림부터. 엔진이 누른 칸의 대화 창 상자를
/// 찾아 그 놓기가 붙은 질문(seq)의 그림을 보인다. 상자 왼쪽 빈칸·상자 안 그림이 없는 곳·끌어 고르기는 열지 않는다
#[test]
fn gallery_opens_from_prompt_image_box() {
    let dir = crate::testdir::TestDir::new("code-gallery-box");
    let mut t = super::code_lists_tests::T::new(true, None, UiState::new("s".into(), "/".into(), None));
    pretend_drawing(&t);
    // 플러그인은 칸을 10x30으로 알고 상자를 넓게 잡는다 (엔진은 칸 크기를 몰라 10x20으로 맞춘다): 상자 왼쪽·오른쪽에 그림이 없는 곳이 남는다
    t.h.lua.load(r#"porchr.image.support = function() return { mode = "tmux", under_text = false, cell = { width = 10, height = 30 } } end"#).exec().unwrap();
    t.h.lua.load(r#"require("porchr_code.transcript.images").drawable = function() return true end"#).exec().unwrap();
    three_images(&dir); // 그림 파일 1·2·3.png
    // 같은 이벤트를 엔진과 플러그인에 (플러그인이 첫 그림 조각에 상자를 놓는다)
    t.st.apply_event(&gallery_event(1, EventBody::UserMessageChunk(porchr_proto::ContentChunk::text("세 그림", None))));
    for n in 1..=3u64 {
        let link = porchr_proto::ContentChunk {
            content: porchr_proto::ContentBlock::ResourceLink(porchr_proto::ResourceLink { uri: format!("file://{}", dir.join(&format!("{n}.png")).display()), name: format!("Image #{n}"), mime_type: Some("image/png".into()) }),
            message_id: None,
            meta: None,
        };
        let ev = gallery_event(n + 1, EventBody::UserMessageChunk(link));
        t.st.apply_event(&ev);
        t.h.on_event(&ev, &mut t.st);
    }
    t.frame();
    let scr = t.frame();
    assert!(scr.contains("[Image #3] 16×8 png"), "{scr}");
    let b = t.st.flow_boxes.first().cloned().expect("질문 그림 상자");
    let r = t.st.text_rects.iter().find(|(n, _)| *n == WinName::TRANSCRIPT).map(|(_, r)| *r).unwrap();
    let top = t.st.wins.view(WinName::TRANSCRIPT).top;
    let (bx, by) = (r.x + r.width - b.cols as u16, r.y + (b.top - top) as u16);
    // 상자 안에 그림을 맞춘 칸 (view.rs stamp_images와 같다)
    let f = crate::graphics::fit(crate::graphics::Fit::Contain, b.cols as u16, b.rows as u16, crate::graphics::cell(), 16, 8);
    let (px, py) = (bx + f.dx, by + f.dy);
    let now = std::time::Instant::now();
    left_click(&mut t, (bx - 1, by), now);
    assert_eq!(gallery(&t), None, "상자 왼쪽 빈칸은 열지 않는다");
    assert!(f.dx > 0, "상자 왼쪽에 그림이 없는 곳: {f:?} 상자 {b:?}");
    left_click(&mut t, (bx, py), now + std::time::Duration::from_millis(600));
    assert_eq!(gallery(&t), None, "상자 안이라도 그림이 없는 곳은 열지 않는다");
    left_click(&mut t, (px + f.cols / 2, py + f.rows - 1), now + std::time::Duration::from_secs(1));
    assert_eq!(gallery(&t), Some((1, 3, "[Image #1] 16×8 png · 1/3".into())), "상자를 누르면 첫 그림부터");
    assert_eq!(t.st.focus.name(), "image_gallery");
    t.press("<Esc>");
    assert_eq!(gallery(&t), None);
    // 상자에서 시작해 끌면 고르기 (열지 않는다)
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind as K};
    let t2 = now + std::time::Duration::from_secs(2);
    for (kind, x, y) in [(K::Down(MouseButton::Left), bx, by), (K::Drag(MouseButton::Left), r.x + 1, by), (K::Up(MouseButton::Left), r.x + 1, by)] {
        let ev = MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::NONE };
        let e = crate::mouse::handle(&mut t.st, Some(&mut t.h), &ev, t2);
        t.effects.extend(e);
        t.frame();
    }
    assert_eq!(gallery(&t), None, "끌면 열지 않는다");
}

/// 갤러리, 모드 없는 조작(porchr-code keymap): 대화 창에서 고른 질문 블록의 Enter가 첫 그림부터, ←/→로 넘기고 h/l은 넘기지 않는다,
/// Ctrl+O로도 닫는다 (고르기 창과 같다). 그림을 그리지 않는 곳이면 창 대신 그 질문의 그림 파일 경로를 알린다
#[test]
fn gallery_normal_style_and_without_drawing() {
    let dir = crate::testdir::TestDir::new("code-gallery-normal");
    let mut t = super::code_keymap_tests::normal(three_images(&dir));
    pretend_drawing(&t);
    t.press("<C-o>");
    assert_eq!(t.st.focus, WinName::TRANSCRIPT);
    t.press("g<CR>");
    assert_eq!(gallery(&t).map(|g| (g.0, g.1)), Some((1, 3)), "고른 질문 블록의 Enter는 첫 그림부터");
    let scr = t.frame();
    assert!(scr.contains("←/→ 넘기기 · Esc 닫기"), "바닥 안내 (모드 없는 조작): {scr}");
    t.press("l");
    assert_eq!(gallery(&t).map(|g| g.0), Some(1), "모드 없는 조작에서 l은 넘기지 않는다");
    arrow(&mut t, KeyCode::Right);
    assert_eq!(gallery(&t).map(|g| g.0), Some(2));
    t.press("<C-o>");
    assert_eq!(gallery(&t), None, "Ctrl+O로도 닫는다");
    // 그림을 그리지 않는 곳 (시험의 그리는 길 그대로 none)
    let mut t = super::code_keymap_tests::normal(three_images(&dir));
    t.press("<C-o>");
    t.press("g<CR>");
    assert_eq!(gallery(&t), None, "그리지 않는 곳이면 창을 열지 않는다");
    let note = t.notices().into_iter().find(|n| n.contains("그림 파일")).expect("그림 파일 경로를 알린다");
    let folder = format!("{}/", dir.join("1.png").parent().unwrap().display());
    assert_eq!(note, format!("여기서는 그림을 그리지 않는다. 그림 파일:\n{folder}\n[Image #1] 1.png · [Image #2] 2.png · [Image #3] 3.png"), "같은 폴더면 폴더 한 번과 파일 이름 (알림 창은 몇 줄만 보인다)");
    // 폴더가 다르면 그림마다 전체 경로, 없는 파일은 그 표시
    let other = t
        .h
        .lua
        .load(r#"return require("porchr_code.transcript.gallery").paths_text({ { name = "Image #1", path = "/a/1.png" }, { name = "Image #2", path = "/b/2.png", missing = true } })"#)
        .eval::<String>()
        .unwrap();
    assert_eq!(other, "여기서는 그림을 그리지 않는다. 그림 파일:\n[Image #1] /a/1.png\n[Image #2] /b/2.png · 파일 없음");
}
