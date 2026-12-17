//! 화면 묶음 porchr-code의 보낸 글 찾기 창(pickers history.lua, `search.history`)과 normal 조작의 보낸 글 키(keymap: 첫 줄 ↑·마지막 줄 ↓·
//! Ctrl+R) 시험 (porchr#26). 엔진 동작은 prompt_history.rs. 옆 저장소 porchr-code를 찾기대로 읽는다 (code_lists_tests.rs의 틀)
use super::code_lists_tests::T;
use super::*;
use crate::sessions::tests::info;
use porchr_proto::rpc::{PromptHistoryItem, PromptHistoryResult};
use porchr_proto::SessionState::Idle;

fn sessions() -> UiState {
    let mut st = UiState::new("s1".into(), "/w".into(), None);
    let mut me = info("s1", Idle, 1, 5);
    me.title = Some("지금 세션".into());
    let mut other = info("bbbbbbbb-2", Idle, 2, 9);
    other.title = Some("옆 세션".into());
    st.sessions.set_all(vec![me, other]);
    st
}

fn item(session: &str, seq: u64, text: &str) -> PromptHistoryItem {
    PromptHistoryItem { session_id: session.into(), seq, ts: 1_793_000_000_000, text: text.into(), cwd: "/w".into(), title: None, images: vec![] }
}

/// 쌓인 일 중 보낸 글 목록의 fetch: (콜백 번호, 범위, 말)
fn asked(e: &[Effect]) -> Option<(u64, String, Option<String>)> {
    e.iter().rev().find_map(|x| match x {
        Effect::Fetch { name, args, id } if name == "prompt_history" => {
            let p = crate::prompt_history::params(args, "s1").unwrap();
            Some((*id, serde_json::to_value(p.scope).unwrap().as_str().unwrap().to_string(), p.query))
        }
        _ => None,
    })
}

fn answer(t: &mut T, id: u64, items: Vec<PromptHistoryItem>, more: bool) {
    let v = crate::prompt_history::result_json(&PromptHistoryResult { items, more, indexing: false });
    let more = t.h.callback(id, true, Some(v), &mut t.st);
    assert!(more.is_empty(), "{more:?}");
    t.frame();
}

/// 치고 멈춘 뒤 (멈춤을 1ms로 줄여 타이머를 부른다)
fn pause(t: &mut T) -> Vec<Effect> {
    std::thread::sleep(std::time::Duration::from_millis(5));
    let mut e = t.h.fire_timers(&mut t.st);
    t.frame();
    e.append(&mut t.effects);
    e
}

fn history_t(st: UiState) -> T {
    let t = T::new(false, None, st);
    t.h.lua.load(r#"require("porchr_code.pickers.history").DEBOUNCE = 1"#).exec().unwrap();
    t
}

/// 열면 모든 세션으로 바로 묻고, 줄은 시각·세션 이름·글(여러 줄은 ↵), 제목에 범위와 수, Ctrl+T 범위 차례, 치고 멈추면 그 말로, 늦은 답은 버리고,
/// Enter는 입력창에 넣기만 (보내지 않는다, 실행 취소 한 번으로 쓰던 글)
#[test]
fn history_window_scopes_filters_and_puts_the_text_in_the_input() {
    let mut t = history_t(sessions());
    t.press("쓰던");
    let e = t.run("search.history");
    let (id, scope, q) = asked(&e).expect("열면 바로 묻는다");
    assert_eq!((scope.as_str(), q), ("all", None), "처음은 모든 세션, 빈 말");
    assert!(t.frame().contains("보낸 글 찾기 · 모든 세션 (…)"), "{}", t.frame());
    answer(&mut t, id, vec![item("s1", 7, "둘째 글"), item("s1", 3, "첫 줄\n둘째 줄"), item("bbbbbbbb-2", 5, "옆 세션 글")], true);
    let scr = t.frame();
    assert!(scr.contains("┌ 보낸 글 찾기 · 모든 세션 (3+) "), "제목에 범위와 수 (더 있으면 +): {scr}");
    let when = crate::search_all::local_time(1_793_000_000_000);
    assert!(scr.contains(&format!("❯ {when}  지금 세션  둘째 글")), "커서 줄: 시각·세션 이름·글\n{scr}");
    assert!(scr.contains("첫 줄 ↵ 둘째 줄"), "여러 줄 글은 한 줄로\n{scr}");
    assert!(scr.contains("옆 세션    옆 세션 글"), "다른 세션 줄\n{scr}");
    assert!(scr.contains("더 있다") && scr.contains("Ctrl+T 범위 (다음: 이 폴더)") && scr.contains("1/3"), "{scr}");
    let e = t.press("<C-t>");
    let (old, scope, _) = asked(&e).expect("Ctrl+T는 다시 묻는다");
    assert_eq!(scope, "folder");
    assert!(t.frame().contains("보낸 글 찾기 · 이 폴더"));
    let (id, scope, _) = asked(&t.press("<C-t>")).unwrap();
    assert_eq!(scope, "session", "모든 세션 → 이 폴더 → 이 세션");
    answer(&mut t, old, vec![item("bbbbbbbb-2", 5, "늦은 답")], false);
    assert!(!t.frame().contains("늦은 답"), "옛 범위의 늦은 답은 버린다");
    answer(&mut t, id, vec![item("s1", 7, "둘째 글")], false);
    assert!(t.frame().contains("보낸 글 찾기 · 이 세션 (1)"));
    assert_eq!(asked(&t.press("<C-t>")).unwrap().1, "all", "다시 모든 세션");
    t.press("둘째");
    assert!(asked(&t.effects).is_none(), "치는 동안은 묻지 않는다");
    let (id, scope, q) = asked(&pause(&mut t)).expect("멈추면 그 말로 묻는다");
    assert_eq!((scope.as_str(), q.as_deref()), ("all", Some("둘째")));
    answer(&mut t, id, vec![item("s1", 7, "둘째 글"), item("s1", 3, "첫 줄\n둘째 줄")], false);
    let e = t.press("<Down><CR>");
    assert!(!e.iter().any(|x| matches!(x, Effect::Prompt(_))), "보내지 않는다: {e:?}");
    assert!(!t.frame().contains("보낸 글 찾기"), "고르면 닫힌다");
    assert_eq!(t.st.input.text(), "첫 줄\n둘째 줄", "고른 글 그대로 (줄바꿈도) 입력창에");
    assert!(t.st.input.undo() && t.st.input.text() == "쓰던", "실행 취소 한 번으로 쓰던 글");
}

/// 받은 글이 없으면·맞는 글이 없으면·묻지 못했으면 그 글, Esc는 입력창을 그대로 두고 닫는다
#[test]
fn history_window_empty_states_and_escape() {
    let mut t = history_t(sessions());
    let (id, _, _) = asked(&t.run("search.history")).unwrap();
    answer(&mut t, id, vec![], false);
    assert!(t.frame().contains("보낸 글이 없다"), "{}", t.frame());
    t.press("x");
    let (id, _, _) = asked(&pause(&mut t)).unwrap();
    answer(&mut t, id, vec![], false);
    assert!(t.frame().contains("맞는 글이 없다"));
    t.press("<BS>");
    let (id, _, _) = asked(&pause(&mut t)).unwrap();
    let more = t.h.callback(id, false, Some(serde_json::json!("이 코어는 보낸 글 목록을 주지 않는다")), &mut t.st);
    assert!(more.is_empty());
    assert!(t.frame().contains("이 코어는 보낸 글 목록을 주지 않는다"), "묻지 못한 까닭 그대로");
    t.press("<Esc>");
    assert!(!t.frame().contains("보낸 글 찾기") && t.st.input.text().is_empty(), "Esc는 그냥 닫는다");
}

/// normal 조작: 첫 줄의 ↑는 앞 보낸 글(여러 줄의 아래 줄에서는 윗줄로), 불러오는 중 마지막 줄의 ↓는 뒤 보낸 글, 가장 새 글을 지나면 쓰던 글,
/// 쓰던 글의 ↓는 보낸 글이 아니다, Ctrl+R은 보낸 글 찾기 창
#[test]
fn normal_keymap_arrows_walk_sent_messages_from_the_edge_lines() {
    let mut t = super::code_keymap_tests::normal(sessions());
    t.press("위<C-j>아래");
    assert_eq!(t.st.input.text(), "위\n아래");
    assert!(!t.press("<Up>").iter().any(|e| matches!(e, Effect::LoadPromptHistory { .. })), "둘째 줄의 ↑는 줄 이동");
    assert_eq!(t.st.input_line(), (0, 2));
    let e = t.press("<Up>");
    assert!(e.contains(&Effect::LoadPromptHistory { session_id: "s1".into() }), "첫 줄의 ↑는 앞 보낸 글: {e:?}");
    t.st.history_loaded("s1", vec!["둘째".into(), "첫째".into()]);
    assert_eq!(t.st.input.text(), "둘째");
    t.press("<Up>");
    assert_eq!(t.st.input.text(), "첫째");
    t.press("<Down>");
    assert_eq!(t.st.input.text(), "둘째", "마지막 줄의 ↓는 뒤 보낸 글");
    t.press("<Down>");
    assert_eq!(t.st.input.text(), "위\n아래", "가장 새 글을 지나면 쓰던 글");
    assert_eq!(t.st.input_line(), (0, 2), "커서 자리도 (윗줄)");
    t.press("<Down>");
    assert_eq!((t.st.input.text(), t.st.input_line()), ("위\n아래", (1, 2)), "불러오는 중이 아니면 ↓는 줄 이동");
    t.press("<Down>");
    assert_eq!(t.st.input.text(), "위\n아래", "쓰던 글의 마지막 줄 ↓는 아무것도 하지 않는다");
    let e = t.press("<C-r>");
    assert!(asked(&e).is_some_and(|(_, scope, _)| scope == "all"), "Ctrl+R은 보낸 글 찾기 창: {e:?}");
    assert!(t.frame().contains("보낸 글 찾기"));
}

/// porchr-nvim에서 바꿔 쓰기(`R`)·블록 넣기(`Ctrl+v` `I`) 도중 불러와도 지금 모드대로: 불러온 글은 바꿔 쓰기 그대로 덮어 쓰고, 되살린 쓰던 글은
/// 둔 때의 블록 넣기를 다른 줄에 하지 않는다
#[test]
fn recalls_follow_replace_mode_and_drop_a_pending_block_insert() {
    let mut t = T::new(true, None, sessions());
    t.st.input.set_text("abc");
    t.press("0RX");
    assert_eq!(t.st.input.text(), "Xbc");
    assert!(t.press("<C-p>").contains(&Effect::LoadPromptHistory { session_id: "s1".into() }));
    t.st.history_loaded("s1", vec!["hello".into()]);
    t.st.input.set_cursor(0);
    t.press("Z");
    assert_eq!(t.st.input.text(), "Zello", "바꿔 쓰기 모드면 불러온 글도 덮어 쓴다");
    t.press("<Esc>");
    let mut t = T::new(true, None, sessions());
    t.st.input.set_text("aaa\nbbb\nccc");
    t.press("gg0<C-v>jjIX");
    t.press("<C-p>");
    t.st.history_loaded("s1", vec!["hello".into()]);
    t.press("<Esc><C-n>");
    assert_eq!(t.st.input.text(), "Xaaa\nbbb\nccc", "쓰던 글로 (블록 넣기는 끝났다)");
    t.press("ggAY<Esc>");
    assert_eq!(t.st.input.text(), "XaaaY\nbbb\nccc", "둔 때의 블록 넣기가 다른 줄에 들지 않는다");
}

/// 대화 창에서 열었거나 입력창을 꺼 두었어도 고른 글은 보이는 입력창으로 (포커스도 입력창)
#[test]
fn history_window_puts_the_text_in_a_shown_and_focused_input() {
    let mut t = history_t(sessions());
    t.st.input_shown = false;
    t.st.set_focus(crate::wins::WinName::TRANSCRIPT);
    let (id, _, _) = asked(&t.run("search.history")).unwrap();
    answer(&mut t, id, vec![item("s1", 7, "둘째 글")], false);
    t.press("<CR>");
    assert_eq!(t.st.input.text(), "둘째 글");
    assert!(t.st.input_shown, "입력창을 켠다");
    assert_eq!(t.st.focus, crate::wins::WinName::INPUT, "포커스는 입력창");
}

/// 그림을 붙여 보낸 글을 찾기 창에서 고르면 그 그림도 같은 번호로 붙는다 (pickers가 `input.set`에 item의 `images`를 넘긴다, porchr#33)
#[test]
fn history_window_brings_the_images_of_the_picked_message() {
    let d = crate::testdir::TestDir::new("history-window-images");
    let png = d.join("1.png");
    std::fs::write(&png, crate::attach::tests::png(3, 3)).unwrap();
    let mut t = history_t(sessions());
    let (id, _, _) = asked(&t.run("search.history")).unwrap();
    let with = PromptHistoryItem {
        images: vec![porchr_proto::ResourceLink { name: "Image #1".into(), uri: format!("file://{}", png.display()), mime_type: Some("image/png".into()) }],
        ..item("s1", 7, "무슨 색? [Image #1]")
    };
    answer(&mut t, id, vec![with], false);
    t.press("<CR>");
    assert_eq!(t.st.input.text(), "무슨 색? [Image #1]");
    assert_eq!(t.st.input.images_for(t.st.input.text()).iter().map(|i| i.n).collect::<Vec<_>>(), [1], "고른 글의 그림");
}

/// 찾기 창에서 그림 든 글을 고르면 그 글과 그 그림으로 통째로 (보낸 번호 그대로): 실행 취소 한 번이면 쓰던 글과 그 그림, 다시 하기면 고른 글과
/// 그 그림 (a). 고른 글의 그림 파일이 없으면 알리고, 그 자리 글이 쓰던 글의 같은 번호 그림을 데려가지 않는다 (b). 앞서 고른 글의 그림·자리 글을
/// 지운 그림이 있어도 번호는 그대로 (c, d)
#[test]
fn history_window_keeps_the_draft_images_apart() {
    let d = crate::testdir::TestDir::new("history-window-draft-images");
    let (a, b) = (d.join("a.png"), d.join("b.png"));
    std::fs::write(&a, crate::attach::tests::png(2, 2)).unwrap();
    std::fs::write(&b, crate::attach::tests::png(5, 3)).unwrap();
    let link = |n: u32, path: &std::path::Path| porchr_proto::ResourceLink { name: format!("Image #{n}"), uri: format!("file://{}", path.display()), mime_type: Some("image/png".into()) };
    let sent = |st: &UiState| st.input.images_for(st.input.text()).iter().map(|i| i.data.len()).collect::<Vec<_>>();
    let (la, lb) = (std::fs::read(&a).unwrap().len(), std::fs::read(&b).unwrap().len());
    // (a) 쓰던 글 #1 = A, 고른 글 #1 = B
    let mut t = history_t(sessions());
    t.st.input.add_image(crate::attach::InputImage::new(1, std::fs::read(&a).unwrap()).unwrap());
    t.st.input.insert_str("draft [Image #1]");
    let (id, _, _) = asked(&t.run("search.history")).unwrap();
    answer(&mut t, id, vec![PromptHistoryItem { images: vec![link(1, &b)], ..item("s1", 7, "picked [Image #1]") }], false);
    t.press("<CR>");
    assert_eq!(t.st.input.text(), "picked [Image #1]", "보낸 번호 그대로");
    assert_eq!(sent(&t.st), [lb], "고른 글을 보내면 고른 글의 그림 B");
    assert!(t.st.input.undo());
    assert_eq!(t.st.input.text(), "draft [Image #1]");
    assert_eq!(sent(&t.st), [la], "실행 취소 한 번이면 쓰던 글과 그 그림 A");
    assert!(t.st.input.redo());
    assert_eq!((t.st.input.text(), sent(&t.st)), ("picked [Image #1]", vec![lb]), "다시 하기면 고른 글과 B");
    // (b) 쓰던 글 #2 = A, 고른 글 #2의 파일이 없다
    let mut t = history_t(sessions());
    t.st.input.add_image(crate::attach::InputImage::new(2, std::fs::read(&a).unwrap()).unwrap());
    t.st.input.insert_str("x [Image #2]");
    let (id, _, _) = asked(&t.run("search.history")).unwrap();
    answer(&mut t, id, vec![PromptHistoryItem { images: vec![link(2, &d.join("지운.png"))], ..item("s1", 8, "y [Image #2]") }], false);
    t.press("<CR>");
    assert!(t.st.history.iter().any(|n| n.msg.contains("다시 붙이지 못했다")), "알린다");
    assert_eq!(t.st.input.text(), "y [Image #2]");
    assert!(sent(&t.st).is_empty(), "고른 글의 자리 글이 쓰던 글의 그림 A를 데려가지 않는다: {:?}", sent(&t.st));
    // (c) 빈 입력창에서 B의 글을 고른 뒤 C의 글을 고르면 C의 글은 보낸 번호 그대로
    let c = d.join("c.png");
    std::fs::write(&c, crate::attach::tests::png(7, 1)).unwrap();
    let lc = std::fs::read(&c).unwrap().len();
    let mut t = history_t(sessions());
    for (seq, text, img) in [(9, "first [Image #1]", &b), (10, "second [Image #1]", &c)] {
        let (id, _, _) = asked(&t.run("search.history")).unwrap();
        answer(&mut t, id, vec![PromptHistoryItem { images: vec![link(1, img)], ..item("s1", seq, text) }], false);
        t.press("<CR>");
    }
    assert_eq!((t.st.input.text(), sent(&t.st)), ("second [Image #1]", vec![lc]), "앞서 고른 글의 그림이 번호를 밀지 않는다");
    // (d) 그림 A를 붙였다 글만 지운 빈 입력창에서 고르면 번호 그대로
    let mut t = history_t(sessions());
    t.st.input.add_image(crate::attach::InputImage::new(1, std::fs::read(&a).unwrap()).unwrap());
    t.st.input.insert_str("[Image #1]");
    t.st.input.replace_all(String::new(), None, false);
    let (id, _, _) = asked(&t.run("search.history")).unwrap();
    answer(&mut t, id, vec![PromptHistoryItem { images: vec![link(1, &c)], ..item("s1", 11, "again [Image #1]") }], false);
    t.press("<CR>");
    assert_eq!((t.st.input.text(), sent(&t.st)), ("again [Image #1]", vec![lc]), "자리 글을 지운 그림이 번호를 밀지 않는다");
}

/// INSERT를 연 명령의 숫자(`3i`)·마무리할 바꾸기(`cw`)는 불러온 글의 INSERT에 붙지 않는다
#[test]
fn recalls_drop_the_count_and_the_pending_change_of_the_insert() {
    let mut t = T::new(true, None, sessions());
    t.press("3iab<C-p>");
    t.st.history_loaded("s1", vec!["hello".into()]);
    t.press("Z<Esc>");
    assert_eq!(t.st.input.text(), "helloZ", "3i의 숫자는 붙지 않는다");
    let mut t = T::new(true, None, sessions());
    t.st.input.set_text("foo bar");
    t.press("0cwX<C-p>");
    t.st.history_loaded("s1", vec!["one two".into()]);
    t.press("<Esc>0.");
    assert_eq!(t.st.input.text(), "one two", "cw는 마무리되지 않았으니 .는 되풀이할 것이 없다");
}

fn image_files(name: &str) -> (crate::testdir::TestDir, [(std::path::PathBuf, usize); 2]) {
    let d = crate::testdir::TestDir::new(name);
    let files = [("a.png", 2, 2), ("b.png", 5, 3)].map(|(f, w, h)| {
        let p = d.join(f);
        std::fs::write(&p, crate::attach::tests::png(w, h)).unwrap();
        let n = std::fs::read(&p).unwrap().len();
        (p, n)
    });
    (d, files)
}

fn image_link(n: u32, path: &std::path::Path) -> porchr_proto::ResourceLink {
    porchr_proto::ResourceLink { name: format!("Image #{n}"), uri: format!("file://{}", path.display()), mime_type: Some("image/png".into()) }
}

/// 보내면 갈 그림 (바이트 수)
fn sent_images(st: &UiState) -> Vec<usize> {
    st.input.images_for(st.input.text()).iter().map(|i| i.data.len()).collect()
}

/// porchr-nvim: 그림 든 보낸 글을 INSERT에서 불러와 고친 뒤 `u`면 불러온 글과 그 그림, `Ctrl+r`이면 고친 글과 그 그림 (NORMAL에서 불러와
/// `A`로 고쳐도 같다)
#[test]
fn undo_after_editing_a_recalled_message_keeps_its_images() {
    let (_d, [_, (b, lb)]) = image_files("history-recall-undo-images");
    for (recall, edit) in [("i<C-p>", " please<Esc>"), ("<C-p>", "A please<Esc>")] {
        let mut t = T::new(true, None, sessions());
        assert!(t.press(recall).contains(&Effect::LoadPromptHistory { session_id: "s1".into() }));
        t.st.history_loaded("s1", vec![crate::prompt_history::Sent { text: "what color? [Image #1]".into(), images: vec![image_link(1, &b)] }]);
        t.press(edit);
        assert_eq!((t.st.input.text(), sent_images(&t.st)), ("what color? [Image #1] please", vec![lb]), "{recall}");
        t.press("u");
        assert_eq!((t.st.input.text(), sent_images(&t.st)), ("what color? [Image #1]", vec![lb]), "{recall}: u는 불러온 글과 그 그림");
        t.press("<C-r>");
        assert_eq!((t.st.input.text(), sent_images(&t.st)), ("what color? [Image #1] please", vec![lb]), "{recall}: Ctrl+r");
    }
}

/// `input.set`: 고른 글이 지금 글과 같아도 그림이 다르면 바꾸기 하나 (`u`는 그 앞 그림, `Ctrl+r`은 고른 그림). `images`가 없으면 붙인 그림을
/// 두고 글만, 목록을 주면(빈 목록도) 그림을 통째로. 찾기 창은 그림 없이 보낸 글이면 빈 목록을 넘긴다 (쓰던 글의 그림을 데려가지 않는다)
#[test]
fn input_set_with_the_same_text_and_without_images() {
    let (_d, [(a, la), (b, lb)]) = image_files("input-set-same-text");
    let draft = |t: &mut T, text: &str| {
        t.st.input.add_image(crate::attach::InputImage::new(1, std::fs::read(&a).unwrap()).unwrap());
        t.st.input.insert_str(text);
        assert_eq!(sent_images(&t.st), [la]);
    };
    let set = |t: &mut T, args: &str| {
        t.h.lua.load(format!("porchr.action(\"input.set\", {args})")).exec().unwrap();
        let more = t.h.drain(&mut t.st);
        assert!(more.is_empty(), "{more:?}");
        t.frame();
    };
    let mut t = history_t(sessions());
    draft(&mut t, "x [Image #1]");
    set(&mut t, &format!("{{ text = \"x [Image #1]\", images = {{ {{ name = \"Image #1\", uri = \"file://{}\" }} }} }}", b.display()));
    assert_eq!((t.st.input.text(), sent_images(&t.st)), ("x [Image #1]", vec![lb]), "같은 글, 고른 그림");
    assert!(t.st.input.undo());
    assert_eq!((t.st.input.text(), sent_images(&t.st)), ("x [Image #1]", vec![la]), "u는 그 앞 그림");
    assert!(t.st.input.redo());
    assert_eq!((t.st.input.text(), sent_images(&t.st)), ("x [Image #1]", vec![lb]), "Ctrl+r은 고른 그림");
    // images 없이: 글만 바꾸고 붙인 그림은 그대로
    let mut t = history_t(sessions());
    draft(&mut t, "a [Image #1]");
    set(&mut t, "{ text = \"b [Image #1]\" }");
    assert_eq!((t.st.input.text(), sent_images(&t.st)), ("b [Image #1]", vec![la]), "images가 없으면 그림은 그대로");
    set(&mut t, "{ text = \"c [Image #1]\", images = {} }");
    assert_eq!((t.st.input.text(), sent_images(&t.st)), ("c [Image #1]", vec![]), "빈 목록이면 그림을 뗀다");
    assert!(t.st.input.undo());
    assert_eq!((t.st.input.text(), sent_images(&t.st)), ("b [Image #1]", vec![la]), "u는 그 앞 글과 그림");
    // 찾기 창에서 그림 없이 보낸 글을 고르면 쓰던 글의 그림을 데려가지 않는다
    let mut t = history_t(sessions());
    draft(&mut t, "draft [Image #1]");
    let (id, _, _) = asked(&t.run("search.history")).unwrap();
    answer(&mut t, id, vec![item("s1", 12, "plain [Image #1]")], false);
    t.press("<CR>");
    assert_eq!((t.st.input.text(), sent_images(&t.st)), ("plain [Image #1]", vec![]), "그림 없이 보낸 글");
}
