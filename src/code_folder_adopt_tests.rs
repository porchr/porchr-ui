//! 화면 묶음 porchr-code의 폴더 골라 새 세션·에이전트 세션 이어받기·처음 실행 창 시험: pickers 플러그인의
//! folder.lua·adopt.lua·setup.lua. 옮기기 전 엔진 창(folder_pick.rs·adopt.rs·setup.rs·view.rs `draw_folder_pick`·`draw_adopt`·`draw_setup`)의
//! 시험 기대를 옮겼다. 엔진이 읽어 주는 것·부르는 동작은 fs_api.rs·adopt_api.rs·setup_api.rs(·setup_claim_tests.rs). 옆 저장소 porchr-code·
//! porchr-nvim을 찾기대로 읽는다 (code_lists_tests.rs의 틀)
use super::code_lists_tests::T;
use super::*;
use crate::sessions::tests::info;
use porchr_proto::SessionState::Idle;
use serde_json::json;
use std::path::Path;

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// 시험 폴더: <tmp>/home/{dev/{porchr, porchr-docs, porchr-ui/src, .hidden, notes.txt}, other}, gone은 없다 (실제 경로로 푼 것)
fn tree() -> crate::testdir::TestDir {
    let root = crate::testdir::TestDir::new("code-folder-pick");
    for d in ["home/dev/porchr", "home/dev/porchr-docs", "home/dev/porchr-ui/src", "home/dev/.hidden", "home/other"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    std::fs::write(root.join("home/dev/notes.txt"), "").unwrap();
    root
}

/// 세션 넷 (지금 세션은 ~/dev/porchr): ~/dev/porchr 둘(고친 때 5·7), ~/other(9), 없는 ~/gone(20)
fn folder_state(root: &Path) -> UiState {
    let home = root.join("home");
    let mut st = UiState::new("a".into(), s(&home.join("dev/porchr")), None);
    let at = |id: &str, cwd: &Path, updated: u64| porchr_proto::SessionInfo { cwd: s(cwd), ..info(id, Idle, 1, updated) };
    st.sessions.set_all(vec![at("a", &home.join("dev/porchr"), 5), at("b", &home.join("other"), 9), at("c", &home.join("dev/porchr"), 7), at("d", &home.join("gone"), 20)]);
    st
}

fn folder_t(root: &Path) -> T {
    let mut t = T::new(false, None, folder_state(root));
    set_home(&mut t, "folder", &s(&root.join("home")));
    t.run("session.new_folder");
    t
}

fn set_home(t: &mut T, module: &str, home: &str) {
    t.h.lua.load(format!(r#"require("porchr_code.pickers.{module}").home = {home:?}"#)).exec().unwrap();
}

/// 폴더 고르기 창의 줄 (~로 줄인 경로), 세션 수, 친 글
fn paths(t: &T) -> Vec<String> {
    t.h.lua
        .load(r#"
            local f = require("porchr_code.pickers.folder")
            local c = f.current()
            if not c then return nil end
            local out = {}
            for _, r in ipairs(c.rows) do out[#out + 1] = f.tilde(r.path) end
            return out
        "#)
        .eval::<Option<Vec<String>>>()
        .unwrap()
        .expect("폴더 고르기 창이 떠 있어야 한다")
}

fn counts(t: &T) -> Vec<i64> {
    t.h.lua.load(r#"local out = {} for _, r in ipairs(require("porchr_code.pickers.folder").current().rows) do out[#out + 1] = r.sessions end return out"#).eval().unwrap()
}

fn typed(t: &T) -> String {
    t.h.lua.load(r#"return require("porchr_code.pickers.folder").current().text"#).eval().unwrap()
}

fn clear(t: &mut T) {
    t.press("<C-c>");
}

/// 처음: 세션을 연 폴더가 최근 순 (없는 폴더는 뺀다), 폴더마다 세션 수, 치면 거른다 (대소문자 무시), 맞는 줄이 없으면 Enter는 알리기만, Esc 닫기
#[test]
fn recent_folders_first_by_last_activity_and_filtered_by_typing() {
    let root = tree();
    let mut t = folder_t(&root);
    assert_eq!(paths(&t), vec!["~/other", "~/dev/porchr"], "최근에 움직인 폴더가 위, 없는 폴더(gone)는 뺀다");
    assert_eq!(counts(&t)[1], 2, "폴더마다 세션 수");
    let scr = t.frame();
    assert!(scr.contains("┌ 새 세션 · 폴더 고르기 ") && scr.contains("폴더 › "), "{scr}");
    assert!(scr.contains("❯ ~/other") && scr.contains("세션 1개") && scr.contains("세션 2개 · 지금 세션 폴더"), "{scr}");
    assert!(scr.contains("Enter 이 폴더에 새 세션 · Tab 채우기 · / ~ . 경로 · Esc 닫기 · 1/2"), "{scr}");
    t.press("DEV");
    assert_eq!(paths(&t), vec!["~/dev/porchr"], "치면 거른다 (대소문자 무시)");
    t.press("없는");
    assert!(paths(&t).is_empty());
    assert!(t.frame().contains("맞는 폴더가 없다 (경로는 / ~ . 로 시작해 친다)"));
    assert!(t.press("<CR>").is_empty());
    assert!(t.notices().iter().any(|m| m.contains("맞는 폴더가 없다")), "{:?}", t.notices());
    t.press("<Esc>");
    assert!(!t.frame().contains("폴더 고르기"), "Esc로 닫는다");
}

/// 경로: 그 폴더가 맨 위, 아래 폴더는 이름순(파일·숨은 폴더는 빼고), 친 이름으로 시작하는 폴더, 같은 이름은 맨 위, 상대 경로는 지금 세션의 폴더에서
#[test]
fn a_path_lists_that_folder_and_the_folders_under_it() {
    let root = tree();
    let mut t = folder_t(&root);
    t.press("~/dev/");
    assert_eq!(paths(&t), vec!["~/dev", "~/dev/porchr", "~/dev/porchr-docs", "~/dev/porchr-ui"]);
    t.press("porchr-");
    assert_eq!(paths(&t), vec!["~/dev/porchr-docs", "~/dev/porchr-ui"], "친 이름으로 시작하는 폴더");
    clear(&mut t);
    t.press("~/dev/porchr");
    assert_eq!(paths(&t), vec!["~/dev/porchr", "~/dev/porchr-docs", "~/dev/porchr-ui"], "그 이름의 폴더가 있으면 맨 위");
    assert_eq!(counts(&t)[0], 2);
    clear(&mut t);
    t.press("~/dev/.h");
    assert_eq!(paths(&t), vec!["~/dev/.hidden"], "숨은 폴더는 이름을 .으로 쳤을 때만");
    clear(&mut t);
    t.press("../porchr-u");
    assert_eq!(paths(&t), vec!["~/dev/porchr-ui"]);
    clear(&mut t);
    t.press(".");
    assert_eq!(paths(&t), vec!["~/dev/porchr"], "., ..은 그 폴더");
    clear(&mut t);
    t.press(&s(&root.join("home/dev/porchr-ui")));
    assert_eq!(paths(&t), vec!["~/dev/porchr-ui"], "절대 경로");
    clear(&mut t);
    t.press("~nobody/x");
    assert!(paths(&t).is_empty(), "~사용자 꼴은 풀지 않는다");
    assert!(t.frame().contains("맞는 폴더가 없다 (porchr는 폴더를 만들지 않는다)"));
}

/// 끝 조각이 . ..이면 그 폴더 자신
#[test]
fn dot_and_dot_dot_at_the_end_are_that_folder() {
    let root = tree();
    let mut t = folder_t(&root);
    for (text, top) in [("../..", "~"), ("./..", "~/dev"), ("~/dev/..", "~"), ("~/dev/.", "~/dev"), ("../porchr-ui/..", "~/dev")] {
        clear(&mut t);
        t.press(text);
        assert_eq!(paths(&t).first().map(String::as_str), Some(top), "{text}: {:?}", paths(&t));
    }
    clear(&mut t);
    t.press("~/dev/.");
    assert_eq!(paths(&t), vec!["~/dev", "~/dev/porchr", "~/dev/porchr-docs", "~/dev/porchr-ui"], "그 폴더와 아래 폴더 (숨은 것은 빼고)");
    clear(&mut t);
    t.press("../..");
    assert_eq!(t.press("<CR>"), vec![Effect::NewSession(Some(s(&root.join("home"))))]);
}

/// NFC로 친 앞부분이 NFD 이름에 맞는다, 친 경로를 OS가 폴더로 열면 맨 위에 (대소문자를 가리지 않는 볼륨)
#[test]
fn names_match_in_nfc_and_a_typed_folder_the_os_opens_is_on_top() {
    use unicode_normalization::UnicodeNormalization;
    let root = tree();
    let nfd: String = "한글폴더".nfd().collect();
    std::fs::create_dir_all(root.join("home").join(&nfd)).unwrap();
    std::fs::create_dir_all(root.join("home/Dev2")).unwrap();
    let mut t = folder_t(&root);
    t.press("~/한글");
    assert_eq!(paths(&t).len(), 1, "{:?}", paths(&t));
    t.press("<Tab>");
    assert!(typed(&t).ends_with('/') && !paths(&t).is_empty(), "Tab도 채운다: {}", typed(&t));
    assert!(matches!(t.press("<CR>").as_slice(), [Effect::NewSession(Some(p))] if Path::new(p).is_dir()));
    if root.join("home/dev2").is_dir() {
        let mut t = folder_t(&root);
        t.press("~/dev2");
        assert_eq!(paths(&t).len(), 1, "{:?}", paths(&t));
        assert!(matches!(t.press("<CR>").as_slice(), [Effect::NewSession(Some(p))] if Path::new(p).is_dir()));
    }
}

/// 줄은 200개까지, 겹치는 앞부분은 자르기 전 목록으로 본다, 커서 줄로 들어갈 때도 친 상대 경로 모양, 빈 HOME이면 ~를 풀지 않는다
#[test]
fn many_folders_are_matched_before_the_row_limit_and_shapes_are_kept() {
    let root = tree();
    for i in 0..=200 {
        std::fs::create_dir_all(root.join(format!("home/many/aa{i:03}"))).unwrap();
    }
    std::fs::create_dir_all(root.join("home/many/ab")).unwrap();
    let mut t = folder_t(&root);
    t.press("~/many/a");
    assert_eq!(paths(&t).len(), 200, "줄은 200개까지");
    t.press("<Tab>");
    assert_eq!(typed(&t), "~/many/aa000/", "ab가 있어 a에서 더 채울 것이 없다 → 커서 줄로");
    let mut t = folder_t(&root);
    t.press("../porchr<Down><Tab>");
    assert_eq!(typed(&t), "../porchr-docs/");
    let mut t = T::new(false, None, folder_state(&root));
    set_home(&mut t, "folder", "");
    t.run("session.new_folder");
    t.press("~/dev");
    assert!(paths(&t).is_empty(), "{:?}", paths(&t));
}

/// Tab: 하나뿐이면 그 폴더 + /, 겹치는 앞부분까지, 더 채울 것이 없으면 커서 줄의 폴더 + /, 처음 목록에서도, 상대 경로 모양, 없으면 그대로
#[test]
fn tab_completes_like_a_shell_then_descends_into_the_cursor_row() {
    let root = tree();
    let mut t = folder_t(&root);
    t.press("~/dev/porchr-u<Tab>");
    assert_eq!(typed(&t), "~/dev/porchr-ui/", "하나뿐이면 그 폴더 + /");
    assert_eq!(paths(&t), vec!["~/dev/porchr-ui", "~/dev/porchr-ui/src"], "채우면 줄도 바뀐다");
    clear(&mut t);
    t.press("~/dev/p<Tab>");
    assert_eq!(typed(&t), "~/dev/porchr", "겹치는 앞부분까지");
    t.press("<Down><Tab>");
    assert_eq!(typed(&t), "~/dev/porchr-docs/", "더 채울 것이 없으면 커서 줄의 폴더 + /");
    clear(&mut t);
    t.press("<Down><Tab>");
    assert_eq!(typed(&t), "~/dev/porchr/", "처음 목록에서 Tab: 커서 줄의 폴더로 들어간다");
    clear(&mut t);
    t.press("../porchr-d<Tab>");
    assert_eq!(typed(&t), "../porchr-docs/");
    clear(&mut t);
    t.press("~/없는<Tab>");
    assert_eq!(typed(&t), "~/없는");
}

/// Enter: 커서 줄의 폴더에 새 세션(실제 경로로 푼다, 창이 닫힌다), 없는 폴더는 만들지 않고 알린다(창은 남는다), 고른 뒤 지워진 폴더도
#[test]
fn enter_makes_a_session_in_the_cursor_folder_and_never_creates_a_folder() {
    let root = tree();
    let mut t = folder_t(&root);
    assert_eq!(t.press("<CR>"), vec![Effect::NewSession(Some(s(&root.join("home/other"))))], "처음 줄 (최근 폴더)");
    assert!(!t.frame().contains("폴더 고르기"), "창이 닫힌다");
    let mut t = folder_t(&root);
    t.press("../porchr-ui/./");
    assert_eq!(t.press("<CR>"), vec![Effect::NewSession(Some(s(&root.join("home/dev/porchr-ui"))))], "실제 경로로 푼다");
    let mut t = folder_t(&root);
    t.press("~/dev/새폴더");
    assert!(t.press("<CR>").is_empty());
    assert!(t.notices().iter().any(|m| m.contains("폴더가 없다") && m.contains("만들지 않는다") && m.contains("~/dev/새폴더")), "{:?}", t.notices());
    assert!(!root.join("home/dev/새폴더").exists(), "폴더를 만들지 않는다");
    assert_eq!(typed(&t), "~/dev/새폴더", "창은 남는다 (고쳐 친다)");
    let mut t = folder_t(&root);
    t.press("~/dev/porchr-d");
    std::fs::remove_dir_all(root.join("home/dev/porchr-docs")).unwrap();
    assert!(t.press("<CR>").is_empty());
    assert!(t.notices().iter().any(|m| m.contains("폴더가 없다")));
}

/// 붙여 넣은 글: 끝 줄바꿈은 빼고, 가운데 줄바꿈은 빈칸, 줄도 다시 만든다
#[test]
fn pasting_is_one_line_and_refreshes_rows() {
    let root = tree();
    let mut t = folder_t(&root);
    t.h.prompt_paste(&mut t.st, "~/dev/porchr-ui\n");
    t.frame();
    assert_eq!(typed(&t), "~/dev/porchr-ui", "끝 줄바꿈은 뺀다 (터미널에서 복사한 경로)");
    assert_eq!(paths(&t), vec!["~/dev/porchr-ui"]);
    t.h.prompt_paste(&mut t.st, "\nx");
    assert_eq!(typed(&t), "~/dev/porchr-ui x", "가운데 줄바꿈은 빈칸 (입력 줄은 한 줄)");
}

/// nvim 모양: `<leader>fN`·`<leader>fa`로 열고, 창이 키를 먼저 받는다 (j는 글자), Esc로 닫으면 NORMAL 그대로. 경로를 쳐서 Enter면 그 폴더에
#[test]
fn nvim_keys_open_the_windows_and_letters_are_typed_there() {
    let root = tree();
    let mut t = T::new(true, None, folder_state(&root));
    set_home(&mut t, "folder", &s(&root.join("home")));
    t.press("<Space>fN");
    t.press("j");
    assert_eq!(typed(&t), "j", "창이 모든 키를 먼저 받는다");
    t.press("<Esc>");
    assert!(!t.frame().contains("폴더 고르기") && t.st.mode_label.as_deref() == Some("NORMAL"), "Esc로 닫는다");
    t.press("<Space>fN");
    assert_eq!(t.press("/<CR>"), vec![Effect::NewSession(Some("/".into()))]);
    let e = t.press("<Space>fa");
    assert!(e.iter().any(|e| matches!(e, Effect::Fetch { name, .. } if name == "agent_sessions")), "{e:?}");
    t.press("j");
    let text: String = t.h.lua.load(r#"return require("porchr_code.pickers.adopt").current().text"#).eval().unwrap();
    assert_eq!(text, "j");
    t.press("<Esc>");
    assert!(!t.frame().contains("에이전트 세션 이어받기") && t.st.mode_label.as_deref() == Some("NORMAL"));
}

/// 좁은 화면에서도 줄은 화면 폭 안, 80칸에서도 안내 줄 끝의 수가 보이고, 낮은 화면에서도 안내 줄이 테두리 안에
#[test]
fn folder_picker_fits_narrow_and_low_screens() {
    let root = tree();
    let mut t = folder_t(&root);
    t.w = 40;
    t.ht = 12;
    for line in t.frame().lines() {
        assert!(unicode_width::UnicodeWidthStr::width(line) <= 40, "넘친 줄: {line}");
    }
    t.w = 80;
    t.ht = 24;
    assert!(t.frame().contains("1/2"), "{}", t.frame());
    t.ht = 7;
    let low = t.frame();
    assert!(low.contains("1/2") && low.contains("폴더 › "), "{low}");
}

/// 보는 세션이 바뀌면 그만둔다 (앞 세션의 폴더로 새 세션을 만들지 않게)
#[test]
fn folder_picker_closes_when_the_session_changes() {
    let root = tree();
    let mut t = folder_t(&root);
    assert!(t.frame().contains("폴더 고르기"));
    t.st.session_id = "b".into();
    assert!(!t.frame().contains("폴더 고르기"), "다른 세션을 보면 닫힌다");
}

// ── 이어받기 ──

fn entry(id: &str, cwd: &str, title: Option<&str>) -> serde_json::Value {
    json!({ "agent_session_id": id, "cwd": cwd, "title": title, "first_prompt": format!("{id}의 첫 글"), "modified_ts": 0 })
}

/// 지금 세션 s(/w/here) + porchr 세션 p-own
fn adopt_state() -> UiState {
    let mut st = UiState::new("s".into(), "/w/here".into(), None);
    st.sessions.set_all(vec![porchr_proto::SessionInfo { cwd: "/w/here".into(), ..info("s", Idle, 1, 1) }, info("p-own", Idle, 1, 1)]);
    st
}

/// 이어받기 창을 열고 엔진이 물은 목록에 답한다 (fetch("agent_sessions")의 콜백)
fn adopt_t(list: serde_json::Value) -> T {
    let mut t = T::new(false, None, adopt_state());
    set_home(&mut t, "adopt", "/home/u");
    let e = t.run("session.adopt");
    let id = e.iter().find_map(|e| match e {
        Effect::Fetch { name, id, .. } if name == "agent_sessions" => Some(*id),
        _ => None,
    });
    let id = id.unwrap_or_else(|| panic!("목록을 묻는다: {e:?}"));
    assert!(t.frame().contains("Claude Code 기록을 읽는 중…"), "답이 오기 전");
    let more = t.h.callback(id, true, Some(list), &mut t.st);
    t.effects.extend(more);
    t.frame();
    t
}

fn adopt_rows(t: &T) -> Vec<String> {
    t.h.lua.load(r#"local out = {} for _, e in ipairs(require("porchr_code.pickers.adopt").current().rows) do out[#out + 1] = e.agent_session_id end return out"#).eval().unwrap()
}

fn adopt_effect(e: &[Effect]) -> Option<(String, String, Option<String>, bool, u64)> {
    e.iter().find_map(|e| match e {
        Effect::Adopt { key, label, cwd, fork, cb: Some(cb), .. } => Some((key.clone(), label.clone(), cwd.clone(), *fork, *cb)),
        _ => None,
    })
}

/// 지금 폴더와 그 아래가 먼저 (그 차례 그대로), 그 뒤 다른 폴더. /w/here-not은 /w/here 아래가 아니다
#[test]
fn this_folder_and_below_come_first_then_others_in_their_order() {
    let t = adopt_t(json!({ "sessions": [entry("o1", "/w/other", Some("다른 곳")), entry("h1", "/w/here/sub", None), entry("x", "/w/here-not", None), entry("h2", "/w/here", Some("여기"))] }));
    assert_eq!(adopt_rows(&t), ["h1", "h2", "o1", "x"]);
}

/// Enter: 줄을 이어받는다 (이름이 없으면 첫 글), 가진 세션이 목록에 없으면 지우는 중, 맞는 줄이 없으면 친 글로, 이어받는 중에는 Enter를 받지 않는다
#[test]
fn enter_adopts_the_row_goes_to_the_owner_or_adopts_what_was_typed() {
    let mut owned = entry("a2", "/w/here", Some("가진 것"));
    owned["porchr_session_id"] = json!("p-gone");
    let mut t = adopt_t(json!({ "sessions": [entry("a1", "/w/here", Some("바깥")), owned] }));
    let (key, label, cwd, fork, cb) = adopt_effect(&t.press("<CR>")).expect("이어받기");
    assert_eq!((key.as_str(), label.as_str(), cwd, fork), ("a1", "바깥", None, false));
    assert!(t.frame().contains("이어받는 중: 바깥"), "{}", t.frame());
    assert!(adopt_effect(&t.press("<CR>")).is_none(), "이어받는 중에는 Enter를 받지 않는다");
    // 실패하면(엔진이 알렸다) 창은 남고 다시 고를 수 있다
    t.h.callback(cb, false, Some(json!("바깥을 이어받지 못했다: …")), &mut t.st);
    assert!(!t.frame().contains("이어받는 중"));
    t.press("<Down>");
    assert!(t.press("<CR>").is_empty());
    assert!(t.notices().iter().any(|m| m.contains("p-gone")), "가진 세션이 목록에 없으면 지우는 중: {:?}", t.notices());
    t.press("없는-id");
    assert!(adopt_rows(&t).is_empty());
    let (key, label, ..) = adopt_effect(&t.press("<CR>")).expect("친 글로");
    assert_eq!((key.as_str(), label.as_str()), ("없는-id", "없는-id"), "맞는 줄이 없으면 친 글로");
    t.press("<Esc>");
    assert!(!t.frame().contains("에이전트 세션 이어받기"), "Esc로 닫는다");
}

/// 가진 porchr 세션이 지우는 중이면 (목록에 남은 지우는 중 표시, porchr-code#5): 자세히 줄은 "Enter면 그 세션으로" 대신 지우는 중 글, 줄 끝도
/// 지우는 중 표시, Enter는 그리 가지 않고 알리기만 (창은 남는다). 지우는 중 표시가 없으면 전처럼 그 세션으로
#[test]
fn owner_being_deleted_is_not_offered_as_a_place_to_go() {
    let mut owned = entry("a2", "/w/here", Some("가진 것"));
    owned["porchr_session_id"] = json!("p-own");
    let mut t = adopt_t(json!({ "sessions": [owned] }));
    t.st.sessions.set_deleting("p-own", true);
    let scr = t.frame();
    assert!(scr.contains("지우는 중인 porchr 세션 세션 p-own이 아직 이 대화를 쓴다"), "{scr}");
    assert!(!scr.contains("Enter면 그 세션으로"), "{scr}");
    assert!(scr.contains("porchr 세션 p-own (지우는"), "줄 끝 표시 (지우는 중, 좁으면 잘린다): {scr}");
    assert!(t.press("<CR>").is_empty(), "그리 가지 않는다");
    assert!(t.notices().iter().any(|m| m.contains("지우는 중인 porchr 세션 세션 p-own")), "{:?}", t.notices());
    assert!(t.frame().contains("에이전트 세션 이어받기"), "창은 남는다");
    t.st.sessions.set_deleting("p-own", false);
    let scr = t.frame();
    assert!(scr.contains("Enter면 그 세션으로"), "{scr}");
    assert_eq!(t.press("<CR>"), vec![Effect::SwitchSession("p-own".into())]);
}

/// 거르기: id·폴더·첫 글. 이름이 없으면 첫 글이 이름
#[test]
fn filter_matches_id_folder_and_first_prompt() {
    let mut t = adopt_t(json!({ "sessions": [entry("aaaa-1111", "/w/here", Some("하나")), entry("bbbb-2222", "/w/other", None)] }));
    t.press("2222");
    assert_eq!(adopt_rows(&t), ["bbbb-2222"]);
    assert!(t.frame().contains("❯ bbbb-2222의 첫 글"), "이름이 없으면 첫 글: {}", t.frame());
}

/// 창: 제목, 열린 것은 pid, 가진 porchr 세션 이름, 폴더·때 칸은 줄마다 같은 자리, 건너뛴 기록 수, 가진 세션 줄 Enter는 그 세션으로, 기록을 못 읽었으면 지금 폴더를 같이
#[test]
fn window_keys_effects_and_drawing() {
    let mut owned = entry("a2", "/w/other", Some("가진 것"));
    owned["porchr_session_id"] = json!("p-own");
    let mut open = entry("a3", "/w/here", Some("열린 것"));
    open["open"] = json!({ "pid": 4242, "kind": "interactive", "entrypoint": "cli", "cwd": "/w/here", "text": "pid 4242 · interactive · cli · /w/here" });
    let mut t = adopt_t(json!({ "sessions": [entry("a1", "/w/here", Some("바깥")), owned, open], "skipped": 2 }));
    let scr = t.frame();
    assert!(scr.contains("에이전트 세션 이어받기 · Claude Code"), "{scr}");
    assert!(scr.contains("열린 것") && scr.contains("열림 pid 4242"), "{scr}");
    assert!(scr.contains("porchr 세션 p-own"), "가진 porchr 세션 이름: {scr}");
    let tail_col = |scr: &str, name: &str| -> Option<usize> {
        use unicode_width::UnicodeWidthStr;
        let l = scr.lines().find(|l| l.contains(name))?;
        let b = l.find(" · 01-01")?;
        let start = l[..b].trim_end_matches(|c: char| c != ' ').len();
        Some(l[..start].width())
    };
    assert_eq!(tail_col(&scr, "바깥"), tail_col(&scr, "열린 것"), "폴더·때 칸은 줄마다 같은 자리: {scr}");
    assert!(scr.contains("건너뛴 기록 2"), "{scr}");
    assert!(scr.contains("id a1") && scr.contains("Enter면 새 porchr 세션으로 이어받는다"), "커서 줄 자세히: {scr}");
    t.press("<Down><Down>");
    assert_eq!(t.press("<CR>"), vec![Effect::SwitchSession("p-own".into())], "가진 porchr 세션으로 (다른 폴더라 맨 아래)");
    assert!(!t.frame().contains("에이전트 세션 이어받기"));
    // 기록을 읽지 못했다: 목록은 비고 친 id는 지금 폴더(실제 경로)로
    let mut t = T::new(false, None, adopt_state());
    set_home(&mut t, "adopt", "/home/u");
    let e = t.run("session.adopt");
    let id = e.iter().find_map(|e| match e { Effect::Fetch { id, .. } => Some(*id), _ => None }).unwrap();
    t.h.callback(id, true, Some(json!({ "sessions": [], "unreadable": "폴더 없음" })), &mut t.st);
    assert!(t.frame().contains("기록을 읽지 못했다 (폴더 없음)"), "{}", t.frame());
    t.w = 60;
    assert!(t.frame().contains("이어받는다"), "좁아서 접힌 글도 끝까지 보인다: {}", t.frame());
    let (key, _, cwd, ..) = adopt_effect(&t.press("abcd-1<CR>")).expect("친 id");
    assert_eq!((key.as_str(), cwd.as_deref()), ("abcd-1", Some("/w/here")), "기록을 못 읽었으면 지금 폴더");
    // 목록을 받지 못했다 (엔진 글 그대로): 친 글로는 이어받는다
    let mut t = T::new(false, None, adopt_state());
    let e = t.run("session.adopt");
    let id = e.iter().find_map(|e| match e { Effect::Fetch { id, .. } => Some(*id), _ => None }).unwrap();
    t.h.callback(id, false, Some(json!("목록을 받지 못했다: 끊김 · 세션 id나 이름을 치고 Enter")), &mut t.st);
    assert!(t.frame().contains("목록을 받지 못했다: 끊김"), "{}", t.frame());
    assert!(t.press("<CR>").is_empty() && t.notices().iter().any(|m| m.contains("에이전트 세션 id나 이름을 치고 Enter")), "빈 글 Enter는 알리기만");
}

/// 이어받기의 답: 창이 그 이어받기를 기다리고 있을 때만 화면을 옮기고 충돌 창을 띄운다. 늦은 답(창을 닫았다)은 알리기만
#[test]
fn adopt_answers_move_the_screen_only_for_the_one_being_waited_for() {
    let list = json!({ "sessions": [entry("a1", "/w/here", Some("바깥"))] });
    let answer = |status: &str, id: Option<&str>| json!({ "status": status, "session_id": id, "agent_session_id": "aaaa1111-x" });
    // 기다리던 답: 창을 닫고 그 세션으로
    let mut t = adopt_t(list.clone());
    let (.., cb) = adopt_effect(&t.press("<CR>")).unwrap();
    let e = t.h.callback(cb, true, Some(answer("adopted", Some("new-0001"))), &mut t.st);
    assert_eq!(e, vec![Effect::SwitchSession("new-0001".into())]);
    assert!(!t.frame().contains("에이전트 세션 이어받기") && t.notices().iter().any(|m| m.contains("이어받았다: 바깥 → 세션 new-0001")), "{:?}", t.notices());
    // 닫은 뒤 온 답: 화면은 그대로, 알리기만
    let mut t = adopt_t(list.clone());
    let (.., cb) = adopt_effect(&t.press("<CR>")).unwrap();
    t.press("<Esc>");
    assert!(t.h.callback(cb, true, Some(answer("forked", Some("new-0002"))), &mut t.st).is_empty());
    assert!(t.notices().iter().any(|m| m.contains("fork해서 이어받았다")), "{:?}", t.notices());
    // 가진 세션이 지금 세션: 움직이지 않고 알린다. 다른 세션이 가졌다: 그리로
    let mut t = adopt_t(list.clone());
    let (.., cb) = adopt_effect(&t.press("<CR>")).unwrap();
    assert!(t.h.callback(cb, true, Some(answer("taken", Some("s"))), &mut t.st).is_empty());
    assert!(t.notices().iter().any(|m| m.contains("지금 세션이 이미")));
    let mut t = adopt_t(list.clone());
    let (.., cb) = adopt_effect(&t.press("<CR>")).unwrap();
    assert_eq!(t.h.callback(cb, true, Some(answer("taken", Some("p-own"))), &mut t.st), vec![Effect::SwitchSession("p-own".into())]);
    // 열려 있다: 기다리던 것이면 엔진의 충돌 창 (y 다시는 같은 콜백으로 돌아온다)
    let mut t = adopt_t(list.clone());
    let (.., cb) = adopt_effect(&t.press("<CR>")).unwrap();
    let mut open = answer("open_elsewhere", None);
    open["open"] = json!({ "pid": 7, "kind": "interactive", "entrypoint": "cli", "cwd": "/w", "text": "pid 7 · interactive · cli · /w" });
    t.h.callback(cb, true, Some(open.clone()), &mut t.st);
    let c = t.st.confirm.as_ref().expect("충돌 창");
    assert!(c.lines[0].contains("바깥 (aaaa1111)") && c.lines[0].contains("pid 7 · interactive · cli · /w"), "{:?}", c.lines);
    assert!(!t.frame().contains("이어받는 중"), "충돌 창이 떠 있는 동안은 안내 줄");
    let yes = t.st.confirm_answer(crate::overlay::ConfirmOutcome::Yes);
    let (key, _, _, fork, cb2) = adopt_effect(&yes).expect("다시 이어받기");
    assert_eq!((key.as_str(), fork), ("a1", false));
    assert!(t.frame().contains("이어받는 중: 바깥"), "y 뒤에는 이어받는 중");
    assert_eq!(t.h.callback(cb2, true, Some(answer("adopted", Some("new-0003"))), &mut t.st), vec![Effect::SwitchSession("new-0003".into())]);
    // 그만이면 기다리지 않는다
    let mut t = adopt_t(list.clone());
    let (.., cb) = adopt_effect(&t.press("<CR>")).unwrap();
    t.h.callback(cb, true, Some(open.clone()), &mut t.st);
    let no = t.st.confirm_answer(crate::overlay::ConfirmOutcome::No);
    let id = no.iter().find_map(|e| match e { Effect::PluginCallback { id, ok: false, .. } => Some(*id), _ => None }).expect("그만은 콜백 ok = false");
    t.h.callback(id, false, None, &mut t.st);
    assert!(t.frame().contains("Enter 이어받기 · 치면 거른다"), "{}", t.frame());
    // 닫은 뒤 열려 있다는 답: 알리기만 (충돌 창 없이)
    let mut t = adopt_t(list);
    let (.., cb) = adopt_effect(&t.press("<CR>")).unwrap();
    t.press("<Esc>");
    t.h.callback(cb, true, Some(open), &mut t.st);
    assert!(t.st.confirm.is_none() && t.notices().iter().any(|m| m.contains("porchr 밖에서 열려 있다 (pid 7")), "{:?}", t.notices());
}

/// 세션 목록이 바뀌어도 넘겨 둔 목록·커서 항목은 그대로 (턴이 도는 동안 자주 온다). 옛 코어면 친 글로도 이어받지 않고 그 까닭만
#[test]
fn adopt_list_keeps_its_place_on_session_updates_and_old_cores_only_explain() {
    let many: Vec<serde_json::Value> = (0..40).map(|i| entry(&format!("id{i:02}"), "/w/here", Some(&format!("대화 {i:02}")))).collect();
    let mut t = adopt_t(json!({ "sessions": many }));
    t.press(&"<Down>".repeat(30));
    t.press(&"<Up>".repeat(10));
    let at = |t: &T| -> (i64, i64, String) {
        t.h.lua.load(r#"local a = require("porchr_code.pickers.adopt"); local c = a.current(); return a.win.top, c.cursor, c.rows[c.cursor + 1].agent_session_id"#).eval().unwrap()
    };
    let before = at(&t);
    t.st.sessions.list[1].state = porchr_proto::SessionState::Running;
    t.frame();
    assert_eq!(at(&t), before, "세션 목록이 바뀌어도 그대로");
    t.press("대화");
    t.press(&"<Down>".repeat(5));
    let before = at(&t);
    t.st.sessions.list[1].state = Idle;
    t.frame();
    assert_eq!(at(&t).2, before.2, "거르는 중에도 커서는 같은 항목");
    // 옛 코어
    let mut t = adopt_t(json!({ "sessions": [], "unsupported": "도는 코어가 에이전트 세션 이어받기를 모른다 (옛 코어)" }));
    assert!(t.frame().contains("옛 코어"), "{}", t.frame());
    t.press("abcd");
    assert!(!t.frame().contains("\"abcd\""), "친 글을 이어받는다고 하지 않는다: {}", t.frame());
    assert!(adopt_effect(&t.press("<CR>")).is_none(), "친 글로도 이어받지 않는다");
    assert!(t.notices().iter().any(|m| m.contains("옛 코어")), "{:?}", t.notices());
}

/// 보는 세션이 바뀌면 그만둔다 (그 뒤 온 답은 늦은 답: 알리기만)
#[test]
fn adopt_window_closes_when_the_session_changes() {
    let mut t = adopt_t(json!({ "sessions": [entry("a1", "/w/here", Some("바깥"))] }));
    let (.., cb) = adopt_effect(&t.press("<CR>")).unwrap();
    t.st.session_id = "p-own".into();
    assert!(!t.frame().contains("에이전트 세션 이어받기"), "다른 세션을 보면 닫힌다");
    assert!(t.h.callback(cb, true, Some(json!({ "status": "adopted", "session_id": "n1", "agent_session_id": "x" })), &mut t.st).is_empty(), "늦은 답은 화면을 옮기지 않는다");
}

// ── 처음 실행 ──

fn setup_info() -> porchr_proto::AgentSetup {
    use porchr_proto::{AgentWarning, PermissionChoice};
    let c = |name: &str, desc: &str| PermissionChoice { choice: name.into(), mode: name.into(), description: desc.into(), agent_warning: None };
    porchr_proto::AgentSetup {
        agent: "claude".into(),
        choices: vec![
            c("manual", "묻는다"),
            c("auto", "따져 본다"),
            PermissionChoice {
                agent_warning: Some(AgentWarning {
                    source: "Claude Code 2.1.319 bypass 경고 창".into(),
                    title: "WARNING: Claude Code running in Bypass Permissions mode".into(),
                    lines: vec!["This mode should only be used in a sandboxed container/VM.".into()],
                    url: Some("https://code.claude.com/docs/en/security".into()),
                }),
                ..c("bypass", "묻지 않는다")
            },
        ],
        answer: None,
        config_value: None,
        effective: None,
        needs_choice: true,
        errors: vec![],
    }
}

/// 처음 실행 창 (화면 묶음 pickers): 셋의 차례, 처음엔 고른 줄 없음, bypass 아래 경고 원문, 나중에 바꾸기의 키(내장 키맵이면 CLI만), 지금 답,
/// 설정 파일이 이기면 맨 위, 낮으면 덜 중요한 줄부터 빼고 다 들어가지 않으면 까닭과 Esc만. 엔진 최소판은 없다 (맡아 보인다)
#[test]
fn setup_window_lists_three_without_a_choice_and_shows_the_agent_warning() {
    let mut st = UiState::new("s".into(), "/w".into(), None);
    st.ask_settle = std::time::Duration::ZERO;
    let mut t = T::new(false, None, st);
    t.ht = 34;
    t.st.setup_show(setup_info(), true, false);
    let scr = t.frame();
    assert!(t.st.setup_by_plugin(), "pickers가 맡아 다 보인다\n{scr}");
    assert!(scr.contains("┌ 처음 실행 · 권한 모드 ") && scr.contains("claude를 어떤 권한 모드로 띄울까"), "{scr}");
    let at = |scr: &str, t: &str| scr.lines().position(|l| l.contains(t)).unwrap_or_else(|| panic!("{t} 없음\n{scr}"));
    assert!(at(&scr, "1. manual  묻는다") < at(&scr, "2. auto  따져 본다") && at(&scr, "2. auto") < at(&scr, "3. bypass  묻지 않는다"), "{scr}");
    assert!(at(&scr, "3. bypass") < at(&scr, "WARNING: Claude Code") && at(&scr, "WARNING") < at(&scr, "sandboxed container/VM"), "{scr}");
    assert!(scr.contains("Claude Code 2.1.319 bypass 경고 창에서 그대로 옮겼다"), "{scr}");
    let choices: Vec<&str> = scr.lines().filter(|l| l.contains(". manual") || l.contains(". auto") || l.contains(". bypass")).collect();
    assert!(choices.len() == 3 && !choices.iter().any(|l| l.contains('❯')), "처음에는 고른 줄이 없다\n{scr}");
    assert!(scr.contains("나중에 바꾸기: porchr setup"), "키가 없으면 CLI만 (내장 키맵)\n{scr}");
    assert!(scr.contains("↑↓·1~3 고르기 · Enter 정하기 · Esc 다음에 다시"), "답이 없으면 Esc는 다음에 켤 때 다시 묻는다\n{scr}");
    assert_eq!(crate::setup_api::get(&t.st.setup)["esc"], "later");
    t.press("2");
    assert!(t.frame().contains("❯ 2. auto"));
    assert!(scr.contains("--permission-mode로 넘긴다"), "{scr}");
    // 그 인자가 없는 CLI. 이름 뒤의 를·을: codex는 코덱스
    let mut codex = setup_info();
    codex.agent = "codex".into();
    t.st.setup_show(codex, true, false);
    let scr = t.frame();
    assert!(scr.contains("codex를 어떤 권한 모드로 띄울까") && scr.contains("porchr가 codex의 세션을 열 때마다 이 모드로 건다") && !scr.contains("--permission-mode"), "{scr}");
    let mut info = setup_info();
    info.answer = Some("auto".into());
    info.config_value = Some("plan".into());
    info.needs_choice = false;
    t.st.setup_show(info, false, true);
    let scr = t.frame();
    assert!(scr.contains("2. auto (지금)") && !scr.contains("❯ 2."), "지금 답, 다시 열면 고른 줄 없음\n{scr}");
    assert!(scr.contains("설정 파일 값(plan)이 이긴다"), "{scr}");
    assert!(scr.contains("Esc 바꾸지 않고 닫기") && !scr.contains("다음에 다시"), "답이 있으면 Esc는 그대로 닫기만 (다시 묻지 않는다)\n{scr}");
    t.ht = 12;
    t.w = 60;
    let scr = t.frame();
    assert!(scr.contains("Esc 바꾸지 않고 닫기"), "낮은 화면에서도 바닥 안내는 남는다\n{scr}");
    t.ht = 8;
    t.w = 100;
    let scr = t.frame();
    assert!(scr.contains("창이 작아서") && scr.contains("Esc 바꾸지 않고 닫기"), "까닭과 Esc 안내\n{scr}");
    assert!(t.press("3<CR>").is_empty() && t.st.setup.open, "잘린 bypass를 고르지 못한다");
    t.press("<Esc>");
    assert!(!t.st.setup.open, "Esc는 된다");
    // nvim 모양이면 나중에 바꾸기에 그 키
    let mut st = UiState::new("s".into(), "/w".into(), None);
    st.ask_settle = std::time::Duration::ZERO;
    let mut t = T::new(true, None, st);
    t.ht = 34;
    t.st.setup_show(setup_info(), true, false);
    let scr = t.frame();
    assert!(scr.contains("나중에 바꾸기: <leader>ap · porchr setup"), "{scr}");
    assert_eq!(t.press("1<CR>"), vec![Effect::SetupSet("claude".into(), "manual".into())], "nvim 모양에서도 숫자는 고르기 (숫자 접두가 아니다)");
}

/// 에이전트 골라 새 세션 (`session.new_agent`): 기본 에이전트가 맨 위, 커서는 그다음 줄, 줄에 판과 상태. Enter는 그 에이전트로 새 세션,
/// 찾지 못한 CLI면 열지 않고 알린다. 조작 플러그인의 키로도 뜬다. 옛 코어면 목록이 없다고
#[test]
fn a_new_session_with_a_picked_agent() {
    let status = |agent: &str, name: &str, found, login| porchr_proto::rpc::AgentStatus {
        agent: agent.into(),
        command: agent.into(),
        found: Some(found),
        version: Some("1.0.116".into()),
        login,
        login_checked: true,
        display_name: Some(name.into()),
        permission_modes: vec![],
    };
    let state = |found| {
        let mut st = UiState::new("a".into(), "/w".into(), None);
        st.sessions.set_all(vec![info("a", Idle, 1, 1)]);
        st.agents.set_all(vec![status("claude", "Claude Code", true, Some(true)), status("grok", "Grok", found, Some(false))], None, "claude");
        st
    };
    let mut t = T::new(true, None, state(true));
    t.press("<Space>fA");
    let scr = t.frame();
    assert!(scr.contains("새 세션 · 에이전트 고르기"), "{scr}");
    assert!(scr.contains("Claude Code") && scr.contains("1.0.116 · 기본") && scr.contains("1.0.116 · 로그인 안 됨"), "{scr}");
    assert!(scr.lines().any(|l| l.contains("❯ ") && l.contains("Grok")), "커서는 기본이 아닌 첫 줄: {scr}");
    assert_eq!(t.press("<CR>"), vec![Effect::NewAgentSession { agent: "grok".into(), cwd: None }]);
    // 찾지 못한 에이전트는 맨 아래로: 처음 커서는 찾은 것에
    let mut st = state(true);
    st.agents.set_all(
        vec![status("antigravity", "Antigravity", false, None), status("claude", "Claude Code", true, Some(true)), status("grok", "Grok", true, Some(true))],
        None,
        "claude",
    );
    let mut t = T::new(false, None, st);
    t.run("session.new_agent");
    let scr = t.frame();
    let at = |name: &str| scr.lines().position(|l| l.contains(name)).unwrap();
    assert!(at("Claude Code") < at("❯ Grok") && at("Grok") < at("Antigravity"), "{scr}");
    let mut t = T::new(false, None, state(false));
    t.run("session.new_agent");
    assert!(t.press("<CR>").is_empty());
    assert!(t.st.history.last().unwrap().msg.contains("Grok(grok)를 찾지 못했다"), "{:?}", t.st.history.last());
    let mut t = T::new(false, None, UiState::new("a".into(), "/w".into(), None));
    t.run("session.new_agent");
    assert!(t.frame().contains("에이전트 목록을 받지 못했다"));
}
