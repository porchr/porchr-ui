//! 화면 묶음 porchr-code의 세션 트리 플러그인 시험. 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)와 porchr-nvim
//! (`PORCHR_NVIM_DIR`)을 찾기(discover.rs)대로 읽은 호스트로 키·동작·그림을 본다. 트리가 Rust(tree.rs)였을 때의 단위 시험을 옮겼다.
//! 키 하나마다 고리 한 번(on_ui → 그리기)을 돈다 (main.rs와 같다)
use super::*;
use crate::sessions::tests::info;
use porchr_proto::{SessionInfo, SessionState};
use ratatui::layout::Rect;
use std::path::PathBuf;

fn nvim_dir() -> PathBuf {
    match std::env::var_os("PORCHR_NVIM_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-nvim")),
    }
}

fn code_dir() -> PathBuf {
    match std::env::var_os("PORCHR_CODE_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-code")),
    }
}

/// 조작 플러그인 porchr-nvim(`nvim`이 true면) → 화면 묶음 porchr-code → 덧붙인 시험 Lua(`extra`, 사용자 init.lua 자리)
fn host(nvim: bool, extra: Option<&str>) -> (PluginHost, Option<crate::testdir::TestDir>) {
    let cli = if nvim { vec![nvim_dir()] } else { vec![] };
    let code = code_dir();
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: !nvim, cli: &cli, screen: Some(&code), config: &missing, plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    let mut srcs = found.plugins;
    let dir = extra.map(|src| {
        let d = crate::testdir::TestDir::new("code-tree");
        let p = d.join("init.lua");
        std::fs::write(&p, src).unwrap();
        srcs.push(PluginSource::new("init.lua", p));
        d
    });
    (PluginHost::load(&srcs).expect("porchr-code를 읽어야 한다"), dir)
}

/// 이름 없는 세션 (트리 줄에 세션 id 앞 8자): 시험 도우미 `info`는 이름 "세션 <id>"를 붙인다
fn bare(id: &str, cwd: &str, created: u64, parent: Option<&str>) -> SessionInfo {
    SessionInfo { cwd: cwd.into(), title: None, parent_session_id: parent.map(String::from), ..info(id, SessionState::Idle, created, created) }
}

/// 세션 넷: [/w/a] a2 s / [/w/b] b2 b1 (최근에 만든 것이 위). 지금 세션은 s
fn sessions(st: &mut UiState) {
    let at = |id: &str, cwd: &str, created: u64| bare(id, cwd, created, None);
    st.sessions.set_all(vec![at("s", "/w/a", 1), at("b1", "/w/b", 2), at("a2", "/w/a", 3), at("b2", "/w/b", 4)]);
}

fn state() -> UiState {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let mut st = UiState::new("s".into(), "/w/a".into(), None);
    st.ask_settle = Duration::ZERO;
    sessions(&mut st);
    st
}

struct T {
    h: PluginHost,
    st: UiState,
    w: u16,
    ht: u16,
    _dir: Option<crate::testdir::TestDir>,
}

impl T {
    fn new(nvim: bool, extra: Option<&str>, st: UiState) -> T {
        let (h, dir) = host(nvim, extra);
        let mut t = T { h, st, w: 120, ht: 30, _dir: dir };
        t.h.start(&mut t.st);
        t.frame();
        t
    }

    /// 고리 한 번: on_ui → 그리기 (그린 글)
    fn frame(&mut self) -> String {
        self.h.fire_ui(&mut self.st, Rect::new(0, 0, self.w, self.ht));
        crate::view::screen(&mut self.st, self.w, self.ht)
    }

    fn key(&mut self, ev: KeyEvent) -> Vec<Effect> {
        let st = &mut self.st;
        let effects = if let Some(e) = st.overlay_key(&ev) {
            e
        } else if st.confirm_by_plugin() {
            // 화면 묶음의 확인 창이 맡아 보이면 키는 그 창으로 (App::handle_key 차례)
            self.h.confirm_key(&ev, st)
        } else {
            match st.ask_key(&ev) {
                Some(e) => e,
                None => self.h.on_key(&ev, st),
            }
        };
        self.frame();
        effects
    }

    /// 키 글: 글자 하나씩, `<CR>` `<Esc>` `<Space>` `<Up>` `<Down>` `<Left>` `<Right>` `<Del>` `<S-Tab>` `<C-x>` `<A-x>`
    fn press(&mut self, keys: &str) -> Vec<Effect> {
        let mut effects = vec![];
        let mut rest = keys;
        while let Some(c) = rest.chars().next() {
            let (ev, len) = if c == '<' && rest.contains('>') {
                let end = rest.find('>').unwrap();
                let tok = &rest[1..end];
                let ev = match tok {
                    "CR" => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                    "Esc" => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                    "Space" => KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
                    "Up" => KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
                    "Down" => KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
                    "Left" => KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
                    "Right" => KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
                    "Del" => KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE),
                    "S-Tab" => KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
                    "Tab" => KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
                    t if t.starts_with("C-") => KeyEvent::new(KeyCode::Char(t.chars().nth(2).unwrap()), KeyModifiers::CONTROL),
                    t if t.starts_with("A-") => KeyEvent::new(KeyCode::Char(t.chars().nth(2).unwrap()), KeyModifiers::ALT),
                    t => panic!("모르는 키 {t}"),
                };
                (ev, end + 1)
            } else {
                (KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), c.len_utf8())
            };
            effects.extend(self.key(ev));
            rest = &rest[len..];
        }
        effects
    }

    /// 트리 창의 줄 (없으면 빈 것)
    fn rows(&self) -> Vec<String> {
        let p = self.st.panels.borrow();
        p.win(WinName::TREE).map(|w| p.lines_of(w).iter().map(|l| l.text()).collect()).unwrap_or_default()
    }

    /// 커서 줄: 폴더 줄이면 "[폴더]", 세션 줄이면 이름
    fn cursor(&self) -> String {
        let p = self.st.panels.borrow();
        let w = p.win(WinName::TREE).expect("트리 창");
        let text = p.lines_of(w)[w.cursor].text();
        row_key(&text)
    }

    fn open(&self) -> bool {
        self.st.panels.borrow().win(WinName::TREE).is_some()
    }

    fn notice(&self) -> String {
        self.st.notice.as_ref().map(|(m, _)| m.clone()).unwrap_or_default()
    }
}

/// 줄 글 → "[폴더]" | 세션 이름. 줄: 커서 칸·고른 칸 다음에 폴더 줄은 `▾ /폴더 (n)`, 세션 줄은 들여쓰기·접기 표시, 상태 세 칸, 이름
fn row_key(text: &str) -> String {
    let body: String = text.chars().skip(2).collect();
    let b = body.trim_start_matches(['▾', '▸', ' ']);
    if b.starts_with('/') {
        return format!("[{}]", b.split(" (").next().unwrap());
    }
    let name: String = b.chars().skip(3).collect();
    name.split(" (").next().unwrap().split(" · ").next().unwrap().trim_end().to_string()
}

/// 그 글자가 처음 나오는 화면 칸 (한글은 두 칸)
fn cell_of(line: &str, c: char) -> usize {
    unicode_width::UnicodeWidthStr::width(&line[..line.find(c).unwrap()])
}

fn keys_of(rows: &[String]) -> Vec<String> {
    rows.iter().map(|r| row_key(r)).collect()
}

/// porchr-nvim 키: 숫자 접두·화살표·폴더 이동·? 도움말 (옛 nvim_tree_counts_arrows_folders_and_help)
#[test]
fn nvim_counts_arrows_folders_and_help() {
    let mut t = T::new(true, None, state());
    t.press("<Space>e");
    assert!(t.open() && t.st.focus == WinName::TREE, "Space e로 트리를 열고 트리로");
    assert_eq!(keys_of(&t.rows()), ["[/w/a]", "a2", "s", "[/w/b]", "b2", "b1"]);
    assert_eq!(t.cursor(), "s", "커서는 지금 세션");
    t.press("gg3j");
    assert_eq!(t.cursor(), "[/w/b]", "3j는 세 줄 아래");
    t.press("2k");
    assert_eq!(t.cursor(), "a2");
    t.press("<Down>");
    assert_eq!(t.cursor(), "s", "화살표 ↓도 줄 이동");
    t.press("<Up>");
    assert_eq!(t.cursor(), "a2");
    t.press("}");
    assert_eq!(t.cursor(), "[/w/b]", "}} 다음 폴더");
    t.press("{");
    assert_eq!(t.cursor(), "[/w/a]", "{{ 앞 폴더");
    t.press("2}");
    assert_eq!(t.cursor(), "b1", "2}}: 다음 폴더 → (더 없으면) 끝 줄");
    t.press("5G");
    assert_eq!(t.cursor(), "b2", "5G는 다섯째 줄");
    t.press("1gg");
    assert_eq!(t.cursor(), "[/w/a]", "1gg는 첫째 줄");
    t.press("10j");
    assert_eq!(t.cursor(), "b1", "두 자리 수 (넘치면 끝에서 멈춘다)");
    t.press("3<Esc>j");
    assert_eq!(t.cursor(), "b1", "Esc는 숫자 접두를 버린다");
    t.press("0k");
    assert_eq!(t.cursor(), "b2", "0으로 시작하면 숫자 접두가 아니다");
    assert_eq!(t.press("3a"), vec![Effect::NewSession(Some("/w/b".into()))], "세지 않는 동작은 한 번만");
    // ? 이 창의 키: 숨긴 기본 이동은 빼고, 트리 밖의 키는 없다
    t.press("?");
    let (title, rows) = super::code_lists_tests::list_window(&t.h).expect("? 도움말 (화면 묶음 pickers의 목록 창)");
    assert_eq!(title, " 트리 키 ");
    let keys: Vec<&str> = rows.iter().map(|r| r[0].as_str()).collect();
    assert_eq!(keys, ["Ctrl+d", "Ctrl+u", "Enter", "t", "h", "l", "za", "H", "M", "a", "s", "A", "y", "r", "e", "c", "x", "Alt+j", "Alt+k", "d", "V", "Esc", "q", "?"], "{rows:?}");
    t.press("<Esc>");
    assert!(super::code_lists_tests::list_window(&t.h).is_none());
    // 트리에 있으면 트리 전용 키가 먼저 (바닥 안내)
    assert_eq!(t.h.hints(WinName::TREE).first().map(String::as_str), Some("j 아래"));
    // <leader>e는 이 플러그인이 묶는다 (porchr-nvim은 트리 키를 묶지 않는다): 키맵 목록에 그 설명
    let km = t.h.reg.borrow().keymap_list.clone();
    assert!(km.iter().any(|r| r.iter().any(|c| c == "<leader>e") && r.iter().any(|c| c == "세션 트리")), "{:?}", km.iter().filter(|r| r.iter().any(|c| c.contains("트리"))).collect::<Vec<_>>());
    // q로 닫으면 들어오기 전 창
    t.press("q");
    assert!(!t.open() && t.st.focus == WinName::INPUT, "q는 닫고 들어오기 전 창으로");
}

/// h l za ← →, Ctrl+d·Ctrl+u, H (옛 nvim_tree_fold_half_page_and_scope)
#[test]
fn nvim_fold_half_page_and_scope() {
    let mut st = state();
    st.launch_cwd = Some("/w/a".into());
    let mut t = T::new(true, None, st);
    t.press("<Space>e");
    assert_eq!(keys_of(&t.rows()), ["[/w/a]", "a2", "s"], "기본은 띄운 폴더 아래");
    assert!(t.frame().contains("┌ /w/a 아래 2/4 "), "제목에 보이는 수/모든 수");
    t.press("H");
    assert_eq!(t.rows().len(), 6, "H 모든 세션");
    assert!(t.frame().contains("┌ 모든 세션 4개 "));
    t.press("h");
    assert_eq!((t.cursor(), t.rows().len()), ("[/w/a]".into(), 4), "h: 그 폴더 줄로 올라가 접기");
    t.press("l");
    assert_eq!((t.cursor(), t.rows().len()), ("[/w/a]".into(), 6), "l: 접힌 폴더 펴기");
    t.press("l");
    assert_eq!(t.cursor(), "a2", "l: 펼친 폴더면 첫 세션으로");
    t.press("za");
    assert_eq!((t.cursor(), t.rows().len()), ("[/w/a]".into(), 4), "za: 세션 줄이면 그 폴더 접기");
    t.press("za");
    assert_eq!(t.rows().len(), 6);
    t.press("<Left>");
    assert_eq!(t.rows().len(), 4, "← 접기");
    t.press("<Right>");
    assert_eq!(t.rows().len(), 6, "→ 펴기");
    // Ctrl+d·Ctrl+u: 반 화면 (보이는 줄 넷이면 둘)
    t.ht = 6;
    t.frame();
    t.press("gg<C-d>");
    assert_eq!(t.cursor(), "s");
    t.press("<C-u>");
    assert_eq!(t.cursor(), "[/w/a]");
    t.ht = 30;
    t.press("H");
    assert_eq!(t.rows().len(), 3, "H로 다시 아래만");
}

/// 탭마다 트리 (porchr#46): 열림·보기 범위·커서는 탭마다 따로, t는 커서 줄 세션을 새 탭에 (그 탭의 트리는 닫혀 있다), 닫은 탭의 트리는
/// 버린다. buffer 줄 오른쪽에 탭 번호
#[test]
fn tree_per_tab_and_t_opens_a_new_tab() {
    let mut st = state();
    st.launch_cwd = Some("/w/a".into());
    let mut t = T::new(true, None, st);
    t.press("<Space>e");
    t.press("H");
    assert_eq!(t.rows().len(), 6, "첫 탭: 모든 세션");
    t.press("G");
    assert_eq!(t.cursor(), "b1");
    // 지금 세션 줄(s)에서 t: 새 탭에 (같은 세션이라 붙지 않는다)
    t.press("gg");
    while t.cursor() != "s" {
        t.press("j");
    }
    assert!(t.press("t").is_empty());
    assert_eq!((t.st.tabs.count(), t.st.tab_index()), (2, 2));
    assert!(!t.open(), "새 탭의 트리는 닫혀 있다");
    // 탭 아래 부품(머리줄·바닥 줄 …)과 buffer 줄은 모든 탭에 (tab_local이 아닌 Lua 창)
    for name in ["header", "footer", "bufferline"] {
        assert!(t.st.panels.borrow().win(WinName::intern(name)).is_some(), "새 탭에도 {name}");
    }
    let top = t.frame();
    let first = top.lines().next().unwrap_or_default();
    assert!(first.trim_end().ends_with(" 1  2"), "buffer 줄 오른쪽에 탭 번호: {first:?}");
    let second = top.lines().nth(1).unwrap_or_default();
    assert!(second.starts_with("▔▔▔▔▔▔▔▔▔▔"), "buffer 줄 아래 구분선은 칸 맨 위 줄: {second:?}");
    for name in ["BufferLineSel", "BufferLineTabSel"] {
        let (link, bold): (String, Option<bool>) = t.h.lua.load(format!("local h = porchr.hl.get('{name}') return h.link, h.bold")).eval().unwrap();
        assert_eq!(link, "WinBorder", "{name}: 포커스가 있는 입력창 테두리 색");
        assert_ne!(bold, Some(true), "{name}: 굵게 없이 색으로만 가른다");
    }
    let link: String = t.h.lua.load("return porchr.hl.get('BufferLineSep').link").eval().unwrap();
    assert_eq!(link, "WinBorderNC", "구분선은 회색 (window 사이 줄과 같은 색)");
    // buffer 줄이 보이면 대화 칸 위 여백 없이 구분선 바로 아래부터 window
    let body = t.st.wins.rect(WinName::TRANSCRIPT).expect("대화 창");
    assert_eq!(body.y, 2, "buffer 줄 두 줄 바로 아래: {body:?}");
    // 구분선은 칸 맨 위 줄 ▔뿐 (buffer 사이 │ 아래도 ▔: │의 아래 끝과 칸 위 끝에서 만난다)
    let sep: String = t.h.lua.load(r#"local s = "" for _, c in ipairs(require("porchr_code.bufferline").sep(10)) do s = s .. c[1] end return s"#).eval().unwrap();
    assert_eq!(sep, "▔".repeat(10));
    // 이름은 17글자까지, 넘으면 17글자 + … (한글도 한 글자)
    let name = |n: &str| -> String { t.h.lua.load(format!(r#"return require("porchr_code.bufferline").name({n:?})"#)).eval().unwrap() };
    assert_eq!(name("abcdefghijklmnopq"), "abcdefghijklmnopq", "17글자는 그대로");
    assert_eq!(name("abcdefghijklmnopqr"), "abcdefghijklmnopq…");
    assert_eq!(name("가나다라마바사아자차카타파하가나다라"), "가나다라마바사아자차카타파하가나다…", "한글도 한 글자로 센다");
    // 새 탭의 트리는 새 상태 (옵션의 보기 범위: 띄운 폴더 아래)
    t.press("<Space>e");
    assert_eq!(keys_of(&t.rows()), ["[/w/a]", "a2", "s"], "둘째 탭: 띄운 폴더 아래");
    // 첫 탭으로: 그 탭의 트리 (모든 세션, 커서 그대로)
    t.press("gT");
    assert_eq!(t.st.tab_index(), 1);
    assert!(t.open());
    assert_eq!(t.rows().len(), 6, "첫 탭의 보기 범위 그대로");
    assert_eq!(t.cursor(), "s");
    // 다른 탭 닫기: 둘째 탭의 트리는 버린다 (첫 탭 것은 남는다)
    t.press("<Esc>");
    t.st.set_focus(WinName::TRANSCRIPT);
    t.press("<Space><Tab>o");
    assert_eq!(t.st.tabs.count(), 1);
    assert!(t.open() && t.rows().len() == 6);
    let first = t.frame().lines().next().unwrap_or_default().to_string();
    assert!(!first.trim_end().ends_with(" 1  2"), "탭이 하나면 탭 번호가 없다: {first:?}");
    // buffer 줄이 없으면 대화 칸 위 여백 그대로 (기본 1줄)
    assert!(t.st.panels.borrow().win(WinName::intern("bufferline")).is_none(), "buffer 하나, 탭 하나");
    assert_eq!(t.st.wins.rect(WinName::TRANSCRIPT).map(|r| r.y), Some(1), "위 여백 한 줄");
}

/// 트리에 있던 탭으로 돌아오면 트리에 포커스, 트리에서 나가면 그 탭에서 트리에 들어오기 전 창으로 (다른 탭에서 있던 창이 아니라)
#[test]
fn tree_back_stays_per_tab() {
    let mut st = state();
    st.launch_cwd = Some("/w/a".into());
    let mut t = T::new(true, None, st);
    assert_eq!(t.st.focus, WinName::INPUT);
    t.press("<Space>e");
    assert_eq!(t.st.focus, WinName::TREE);
    // 지금 세션 줄에서 t: 새 탭, 거기서 대화 창으로
    while t.cursor() != "s" {
        t.press("j");
    }
    t.press("t");
    t.st.set_focus(WinName::TRANSCRIPT);
    t.frame();
    t.press("gT");
    assert_eq!((t.st.tab_index(), t.st.focus), (1, WinName::TREE), "그 탭에 있던 트리로");
    t.press("q");
    assert_eq!(t.st.focus, WinName::INPUT, "트리를 닫으면 그 탭에서 들어오기 전 창 (둘째 탭의 대화 창이 아니다)");
}

/// y r e c s A <A-j> (옛 y 복사·이름 바꾸기·넓게·자리 옮기기·fork·sub·폴더 고르기 시험)
#[test]
fn nvim_yank_rename_wide_fork_sub_move_and_folder_pick() {
    let mut t = T::new(true, None, state());
    t.st.clipboard = true;
    t.press("<Space>e");
    t.press("y");
    assert_eq!(t.notice(), "세션 id를 복사했다: s", "y: 커서 세션의 id (레지스터에도)");
    t.press("gg");
    t.press("y");
    assert_eq!(t.notice(), "폴더 경로를 복사했다: /w/a");
    t.press("r");
    assert!(super::code_lists_tests::renaming(&t.h).is_none() && t.notice().contains("폴더 줄은 바꿀 이름이 없다"), "폴더 줄의 r");
    assert!(t.press("c").is_empty() && t.notice().contains("세션 줄"), "폴더 줄의 c는 알리기만");
    assert!(t.press("x").is_empty() && t.notice().contains("에이전트 프로세스 닫기는 세션 줄에서"), "폴더 줄의 x는 알리기만");
    assert!(t.press("s").is_empty() && t.notice().contains("main 줄"), "폴더 줄의 s");
    t.press("j");
    t.press("r");
    assert_eq!(super::code_lists_tests::renaming(&t.h).as_deref(), Some("a2"), "r: 커서 세션 이름 바꾸기 창 (화면 묶음 pickers)");
    t.press("<Esc>");
    assert_eq!(t.press("c"), vec![Effect::ForkSession { session_id: "a2".into(), then_prompt: None }], "c: 커서 세션 fork");
    assert_eq!(t.press("x"), vec![Effect::CloseAgent("a2".into())], "x: 커서 세션의 에이전트 프로세스 닫기 (쉰다: 바로)");
    t.st.sessions.list[2].background_task_count = 1;
    assert!(t.press("x").is_empty());
    assert_eq!(t.st.confirm.as_ref().map(|c| (c.kind, c.yes.clone())), Some(("close_agent", vec![Effect::CloseAgent("a2".into())])), "백그라운드 작업이 남았으면 묻는다");
    t.press("n");
    assert!(t.st.confirm.is_none());
    t.st.sessions.list[2].background_task_count = 0;
    assert_eq!(t.press("s"), vec![Effect::NewSubSession { parent: "a2".into(), cwd: "/w/a".into() }], "s: 커서 main 아래 sub");
    assert_eq!(t.press("<A-j>"), vec![Effect::ReorderSession { session_id: "a2".into(), with: "s".into() }], "<A-j> 같은 폴더의 아래 세션과");
    assert!(t.press("<A-k>").is_empty(), "폴더 안 맨 위");
    // e: 넓게 (가장 긴 줄만큼, 화면 폭의 60%까지)
    let before = t.frame();
    let width = |s: &str| cell_of(s.lines().next().unwrap(), '┐');
    t.st.sessions.list[2].title = Some("아주아주 긴 세션 이름이 여기에 들어간다 끝".into());
    t.frame();
    t.press("e");
    let wide = t.frame();
    assert!(width(&wide) > width(&before), "넓게:\n{wide}");
    assert!(wide.contains("아주아주 긴 세션 이름이 여기에 들어간다 끝"), "{wide}");
    t.press("e");
    assert_eq!(width(&t.frame()), width(&before), "다시 누르면 옵션 폭");
    // A: 폴더 골라 새 세션, 고른 뒤에도 트리에 남는다
    t.press("A");
    let open: bool = t.h.lua.load(r#"return require("porchr_code.pickers.folder").current() ~= nil"#).eval().unwrap();
    assert!(open, "트리 A: 폴더 고르기 창 (화면 묶음 pickers)");
    assert_eq!(t.press("/<CR>"), vec![Effect::NewSession(Some("/".into()))]);
    assert_eq!(t.st.focus, WinName::TREE, "트리에 남는다");
    // 트리 밖의 c는 바꾸기 연산자 그대로
    t.press("q");
    t.press("iab cd<Esc>0cwxy<Esc>");
    assert_eq!(t.st.input.text(), "xy cd");
}

/// 내장 키맵만으로 (조작 플러그인 없이, 옛 builtin_tree_keys_and_focus_returns): Ctrl+T, ↑ Enter, Shift+Tab 차례, Del 확인 창, Esc
#[test]
fn builtin_keys_without_a_keymap_plugin() {
    let mut st = state();
    st.sessions.set_all(vec![bare("s", "/w", 1, None), bare("t", "/w", 2, None)]);
    let mut t = T::new(false, None, st);
    t.press("<C-t>");
    assert!(t.open() && t.st.focus == WinName::TREE, "Ctrl+T 세션 트리 (열면 트리로)");
    // 줄: [/w], t, s
    t.press("<Up>");
    assert_eq!(t.press("<CR>"), vec![Effect::SwitchSession("t".into())], "Enter 그 세션으로");
    assert_eq!(t.st.focus, WinName::INPUT, "트리에 오기 전 창으로");
    assert!(t.open(), "트리는 열린 채");
    t.press("<S-Tab>");
    assert_eq!(t.st.focus, WinName::TREE, "Tab 차례에 트리 (입력창 → 대화 → 트리)");
    assert!(t.press("<Del>").is_empty());
    assert!(t.st.confirm.is_some(), "Del은 확인 창");
    t.key(KeyEvent::new(KeyCode::Char('ㅜ'), KeyModifiers::NONE));
    assert!(t.st.confirm.is_none(), "한글 상태의 ㅜ도 아니오");
    t.press("<Del>");
    assert_eq!(t.key(KeyEvent::new(KeyCode::Char('ㅛ'), KeyModifiers::NONE)).first(), Some(&Effect::DeleteSessions(vec!["t".into()])), "ㅛ도 예");
    t.press("<Esc>");
    assert_eq!(t.st.focus, WinName::INPUT, "트리의 Esc는 입력창");
    assert_eq!(t.st.handle(Action::WindowLeft), None, "트리가 열려 있으면 왼쪽은 트리");
    t.frame();
    assert_eq!(t.st.focus, WinName::TREE);
    t.press("<C-t>");
    assert!(!t.open() && t.st.focus == WinName::INPUT, "트리에서 Ctrl+T는 닫고 들어오기 전 창으로");
}

/// 트리에서 Ctrl+l로 답 창에 들어가도 답 창에서 나갈 때 돌아갈 창은 그 앞의 것 (트리는 나가는 길이었다)
#[test]
fn entering_the_ask_from_the_tree_keeps_where_esc_returns() {
    let mut st = UiState::new("s".into(), "/w".into(), None);
    st.ask_settle = Duration::ZERO;
    for ev in crate::model::tests::fixture("permission") {
        let stop = ev.kind == "permission_request";
        st.apply_event(&ev);
        if stop {
            break;
        }
    }
    st.sessions.set_all(vec![bare("s", "/w", 1, None)]);
    let mut t = T::new(true, None, st);
    t.w = 140;
    t.st.set_focus(WinName::INPUT);
    t.st.set_focus(WinName::PERMISSION);
    t.st.prev_focus = WinName::INPUT;
    t.press("<Space>e");
    assert_eq!(t.st.focus, WinName::TREE);
    t.press("<C-l>");
    assert_eq!(t.st.focus, WinName::PERMISSION, "트리 오른쪽은 답 창");
    assert_eq!(t.st.prev_focus, WinName::INPUT, "Esc는 트리가 아니라 그 앞의 입력창으로");
}

/// porchr.opt.tree_open·tree_width·tree_scope (옛 tree_options… · tree_scope_option… 시험): 사용자 init.lua 자리에서
#[test]
fn options_open_width_and_scope() {
    let mut st = state();
    st.launch_cwd = Some("/w/a".into());
    let mut t = T::new(true, Some("porchr.opt.tree_open = true porchr.opt.tree_width = 40 porchr.opt.tree_scope = 'all'"), st);
    assert!(t.open() && t.st.focus == WinName::INPUT, "tree_open은 열기만 하고 트리로 가지 않는다");
    let scr = t.frame();
    assert_eq!(cell_of(scr.lines().next().unwrap(), '┐'), 39, "tree_width 40\n{scr}");
    assert_eq!(t.rows().len(), 6, "tree_scope = all이면 처음부터 모든 세션");
    // 세션을 바꿔도(start를 다시) 다시 열지 않고, 고른 범위 그대로. 열린 트리에서 Space e는 닫기라 Ctrl+h로 들어간다
    t.press("<C-h>");
    assert_eq!(t.st.focus, WinName::TREE);
    t.press("H");
    assert_eq!(t.rows().len(), 3);
    t.press("q");
    t.h.start(&mut t.st);
    t.frame();
    assert!(!t.open(), "tree_open은 처음 한 번만");
    t.press("<Space>e");
    assert_eq!(t.rows().len(), 3, "고른 범위 그대로");
    // 모르는 값은 알리고 기본 (글이 아닌 값도)
    for (v, shown) in [("'everything'", "everything"), ("true", "true")] {
        let mut st = state();
        st.launch_cwd = Some("/w/a".into());
        let t = T::new(true, Some(&format!("porchr.opt.tree_scope = {v}")), st);
        assert_eq!(t.notice(), format!("porchr.opt.tree_scope는 under나 all이다: {shown}"));
    }
}

/// main·sub 그리기, 여러 개 고르기·확인 창 (옛 tree_draws_main_sub… · session_tree_docked_floating_select_and_confirm)
#[test]
fn draws_main_sub_and_selects_and_confirms() {
    let mut st = UiState::new("s1".into(), "/w/a".into(), None);
    st.ask_settle = Duration::ZERO;
    let at = bare;
    st.sessions.set_all(vec![at("m1", "/w/a", 1, None), at("s1", "/w/a", 2, Some("m1")), at("s2", "/w/a/deep", 3, Some("m1")), at("m2", "/w/a", 4, None), at("o1", "/w/b", 5, None)]);
    let mut t = T::new(true, None, st);
    t.press("<Space>e");
    let scr = t.frame();
    for want in ["│  ▾ /w/a (4)", "│    ·  m2", "│  ▾ ·  m1", "│      ·  s2 · deep", "│❯     ·  s1", "│  ▾ /w/b (1)"] {
        assert!(scr.contains(want), "{want}\n{scr}");
    }
    // h: sub 줄이면 그 main으로 올라가 접는다 (sub 수)
    t.press("h");
    assert!(t.frame().contains("│❯ ▸ ·  m1 (2)"));
    // M: 지금 main만
    t.press("lj");
    t.press("M");
    assert!(t.frame().contains("┌ 지금 main만 3/5 "));
    t.press("M");
    // V 범위 + d → 확인 창, 예면 고르기를 끝낸다
    t.press("ggjV");
    t.press("j");
    let scr = t.frame();
    assert!(scr.contains("┌ 고르기 2개 "), "{scr}");
    assert!(scr.lines().nth(29).unwrap().starts_with("└ Enter 고르기/풀기 · d 지우기"), "고르기 중에는 쓸 키를 아래 테두리에 (좁으면 잘린다)\n{scr}");
    assert!(t.press("d").is_empty());
    let c = t.st.confirm.as_ref().expect("확인 창");
    assert!(c.title.contains('2'), "{}", c.title);
    // 아니오면 고른 것은 그대로
    t.press("n");
    assert!(t.frame().contains("┌ 고르기 2개 "));
    t.press("d");
    let effects = t.press("y");
    assert!(effects.iter().any(|e| matches!(e, Effect::DeleteSessions(ids) if ids == &vec!["m2".to_string(), "m1".to_string()])), "{effects:?}");
    let cb = effects.iter().find_map(|e| match e { Effect::PluginCallback { id, ok: true, value } => Some((*id, value.clone())), _ => None }).expect("확인 창 콜백");
    assert_eq!(cb.1, Some(serde_json::json!("all")));
    t.h.callback(cb.0, true, cb.1, &mut t.st);
    assert!(t.frame().contains("┌ 세션 5개 "), "예로 지우면 고르기를 끝낸다");
}

/// 좁은 화면: 떠 있는 트리, 나가면 닫힌다 (옛 좁은 화면 시험)
#[test]
fn narrow_screen_floats_and_closes_on_leave() {
    let mut t = T::new(true, None, state());
    t.w = 80;
    t.frame();
    t.press("<Space>e");
    let scr = t.frame();
    assert!(scr.lines().next().unwrap().starts_with("┌ 세션 4개 "), "왼쪽에 떠 있는 트리\n{scr}");
    t.press("<C-l>");
    assert!(!t.open(), "떠 있는 트리는 나가면 닫힌다");
    t.press("<Space>e");
    t.press("<CR>");
    assert!(!t.open() && t.st.focus == WinName::INPUT, "Enter로 세션을 열어도 (지금 세션) 나가며 닫힌다");
}

/// 쉬지만 백그라운드 작업(백그라운드 명령·하위 에이전트)이 남은 세션 (porchr#56): 쉼과 같은 색(StateIdle)의 다른 아이콘 ↻, nerd는 톱니바퀴.
/// 턴 중이면 도는 아이콘, 끝남이면 끝남 아이콘 그대로
#[test]
fn idle_sessions_with_background_tasks_show_their_own_icon() {
    let mut st = state();
    // [/w/a] a2 s / [/w/b] b2 b1
    st.sessions.list[1].background_task_count = 2;
    st.sessions.list[3].background_task_count = 1;
    st.sessions.list[3].state = SessionState::Running;
    let mut t = T::new(true, None, st);
    t.press("<Space>e");
    let scr = t.frame();
    let idle = crate::icons::get_named("SessionIdle").unwrap();
    let (y, line) = scr.lines().enumerate().find(|(_, l)| l.contains("b1")).expect("b1 줄");
    assert!(line.contains("↻  b1"), "쉬지만 작업이 남았다\n{scr}");
    assert!(scr.lines().any(|l| l.contains(&format!("{idle}  a2"))), "작업이 없으면 쉼 아이콘\n{scr}");
    assert!(!scr.lines().any(|l| l.contains("b2") && l.contains('↻')), "턴 중이면 도는 아이콘\n{scr}");
    let x = cell_of(line, '↻') as u16;
    t.h.fire_ui(&mut t.st, Rect::new(0, 0, t.w, t.ht));
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(t.w, t.ht)).unwrap();
    term.draw(|f| crate::view::draw(f, &mut t.st)).unwrap();
    assert_eq!(Some(term.backend().buffer()[(x, y as u16)].fg), crate::theme::hl_name("StateIdle").fg, "쉼과 같은 색");
    crate::icons::use_test_nerd(true);
    t.press("q");
    t.press("<Space>e");
    let scr = t.frame();
    crate::icons::use_test_nerd(false);
    assert!(scr.contains("\u{f085}  b1"), "nerd: 톱니바퀴 (theme 플러그인의 nerd 세트)\n{scr}");
}

/// 지우는 중인 세션 (porchr#25): 상태 칸에 지우기 아이콘 ✗(TreeDeleting, 기본은 Error 색)이 답 대기 수보다 먼저, 이름은 흐리게(Dim).
/// nerd 아이콘이면 휴지통 글리프. 고른 줄은 고른 색 그대로
#[test]
fn deleting_sessions_show_a_red_delete_icon_and_a_dim_name() {
    let mut st = state();
    // [/w/a] a2 s / [/w/b] b2 b1: b1은 답을 기다리는 채로 지운다
    st.sessions.list[1].deleting = true;
    st.sessions.list[1].pending_permissions.push(crate::sessions::tests::perm("r"));
    let mut t = T::new(true, None, st);
    t.press("<Space>e");
    let scr = t.frame();
    let (y, line) = scr.lines().enumerate().find(|(_, l)| l.contains("b1")).expect("b1 줄");
    assert!(line.contains("✗  b1") && !line.contains("?1"), "지우기 아이콘이 답 대기 수보다 먼저\n{scr}");
    assert!(!scr.lines().any(|l| l.contains("b2") && l.contains('✗')), "다른 줄은 그대로\n{scr}");
    let x = cell_of(line, '✗') as u16;
    let cell = |t: &mut T, x: u16, y: u16| {
        t.h.fire_ui(&mut t.st, Rect::new(0, 0, t.w, t.ht));
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(t.w, t.ht)).unwrap();
        term.draw(|f| crate::view::draw(f, &mut t.st)).unwrap();
        term.backend().buffer()[(x, y)].clone()
    };
    let deleting = crate::theme::hl_name("TreeDeleting").fg;
    assert!(deleting.is_some() && deleting == crate::theme::hl_name("Error").fg, "TreeDeleting은 오류 색 ({deleting:?})");
    assert_eq!(Some(cell(&mut t, x, y as u16).fg), deleting, "✗는 TreeDeleting");
    assert_eq!(Some(cell(&mut t, x + 3, y as u16).fg), crate::theme::hl_name("Dim").fg, "이름은 흐리게");
    crate::icons::use_test_nerd(true);
    t.press("q");
    t.press("<Space>e");
    let scr = t.frame();
    crate::icons::use_test_nerd(false);
    assert!(scr.contains("\u{f1f8}  b1"), "nerd: 휴지통 글리프 (theme 플러그인의 nerd 세트)\n{scr}");
    // 그 줄에서 Enter: 바꾸기는 엔진에 맡기고(엔진이 알리기만 한다) 트리에 머문다
    t.press("G");
    assert_eq!(t.cursor(), "b1");
    let effects = t.press("<CR>");
    assert!(effects.contains(&Effect::SwitchSession("b1".into())), "{effects:?}");
    assert_eq!(t.st.focus, WinName::TREE, "지우는 중인 줄에서는 트리에 머문다");
    t.press("k");
    let effects = t.press("<CR>");
    assert!(effects.contains(&Effect::SwitchSession("b2".into())) && t.st.focus != WinName::TREE, "다른 줄은 그대로 대화 쪽으로: {effects:?}");
}

/// 커서 줄 바탕은 트리에 있을 때만, 줄 끝까지 (TreeCursorLine). 커서 ❯도 트리에 있을 때만 (TreeCursor)
#[test]
fn cursor_line_is_painted_only_when_focused() {
    let mut t = T::new(true, None, state());
    t.press("<Space>e");
    let theme = crate::theme::Catalog::for_tests().get("catppuccin-mocha").unwrap().theme.clone();
    crate::theme::set_current(theme);
    let cell = |t: &mut T, x: u16, y: u16| {
        t.h.fire_ui(&mut t.st, Rect::new(0, 0, t.w, t.ht));
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(t.w, t.ht)).unwrap();
        term.draw(|f| crate::view::draw(f, &mut t.st)).unwrap();
        term.backend().buffer()[(x, y)].clone()
    };
    // 줄: [/w/a] a2 s → 커서는 넷째 화면 줄(테두리 다음 셋째 줄)
    let line_bg = crate::theme::hl_name("TreeCursorLine").bg;
    assert!(line_bg.is_some());
    assert_eq!(Some(cell(&mut t, 30, 3).bg), line_bg, "줄 끝까지 칠한다");
    assert_eq!(Some(cell(&mut t, 1, 3).fg), crate::theme::hl_name("TreeCursor").fg, "❯는 TreeCursor");
    assert_eq!(cell(&mut t, 1, 3).symbol(), "❯");
    t.press("<C-l>");
    assert_ne!(Some(cell(&mut t, 30, 3).bg), line_bg, "트리 밖이면 칠하지 않는다");
    assert_eq!(cell(&mut t, 1, 3).symbol(), " ", "트리 밖이면 ❯도 없다");
    t.press("<C-h>");
    assert_eq!(cell(&mut t, 1, 3).symbol(), "❯", "돌아오면 다시");
    crate::theme::set_current(crate::theme::test_terminal());
}

/// 지금 세션 줄 바탕 (porchr-code#2): 트리 포커스와 상관없이 줄 끝까지 TreeCurrentLine, 커서가 그 줄 위면 커서 줄 바탕이 이긴다.
/// 내장 테마 셋 모두 커서 줄과 다른 색 (terminal은 커서 줄 바탕이 없고 256색 하나)
#[test]
fn current_session_line_is_painted_regardless_of_focus() {
    let mut t = T::new(true, None, state());
    t.press("<Space>e");
    let cat = crate::theme::Catalog::for_tests();
    for name in ["terminal", "catppuccin-mocha", "catppuccin-latte"] {
        crate::theme::set_current(cat.get(name).unwrap().theme.clone());
        let (cur, cursor) = (crate::theme::hl_name("TreeCurrentLine").bg, crate::theme::hl_name("TreeCursorLine").bg);
        assert!(cur.is_some() && cur != cursor, "{name}: 지금 세션 줄 바탕은 커서 줄과 다른 색 ({cur:?}, {cursor:?})");
    }
    crate::theme::set_current(cat.get("catppuccin-mocha").unwrap().theme.clone());
    let bg = |t: &mut T, x: u16, y: u16| {
        t.h.fire_ui(&mut t.st, Rect::new(0, 0, t.w, t.ht));
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(t.w, t.ht)).unwrap();
        term.draw(|f| crate::view::draw(f, &mut t.st)).unwrap();
        term.backend().buffer()[(x, y)].bg
    };
    let (cur, cursor) = (crate::theme::hl_name("TreeCurrentLine").bg.unwrap(), crate::theme::hl_name("TreeCursorLine").bg.unwrap());
    // 줄: [/w/a] a2 s [/w/b] b2 b1 → 지금 세션 s는 셋째 화면 줄, 트리를 열면 커서도 거기
    assert_eq!(bg(&mut t, 30, 3), cursor, "커서가 지금 세션 줄 위면 커서 줄 바탕이 이긴다");
    t.press("k");
    assert_eq!(bg(&mut t, 30, 3), cur, "트리 포커스: 지금 세션 줄은 줄 끝까지");
    assert_eq!(bg(&mut t, 30, 2), cursor, "커서 줄");
    assert_ne!(bg(&mut t, 30, 5), cur, "다른 줄은 칠하지 않는다");
    t.press("<C-l>");
    assert_eq!(bg(&mut t, 30, 3), cur, "트리 밖이어도 지금 세션 줄은 칠한다");
    assert_ne!(bg(&mut t, 30, 2), cursor, "커서 줄은 트리에 있을 때만");
    crate::theme::set_current(crate::theme::test_terminal());
}

/// 그림: nerd 폴더 아이콘, 출처 아이콘(⑂ ⤷), 우편함 수, 흐름 단계, 도는 세션은 엔진과 같은 도는 아이콘
#[test]
fn icons_mail_step_and_spinner() {
    let mut st = state();
    st.sessions.list[1].forked_from = Some("s".into());
    st.sessions.list[1].title = Some("다른 일".into());
    st.sessions.list[2].adopted_from = Some(porchr_proto::AdoptedFrom { agent_session_id: "dddd".into(), fork: false, title: None });
    st.sessions.list[2].title = Some("바깥 이름".into());
    st.sessions.list[3].queued_messages = 2;
    st.sessions.list[3].flow_id = Some("f".into());
    st.sessions.list[3].flow_step = Some(2);
    st.sessions.list[3].flow_step_name = Some("분석".into());
    st.sessions.list[0].state = SessionState::Running;
    let mut t = T::new(true, None, st);
    t.press("<Space>e");
    let scr = t.frame();
    assert!(scr.contains("⑂ 다른 일") && scr.contains("⤷ 바깥 이름"), "{scr}");
    assert!(scr.contains("b2 ② 분석") && scr.contains("✉2"), "{scr}");
    assert!(scr.contains("❯ ⠋  s") || scr.contains("❯   ⠋  s"), "도는 세션: 시험은 도는 글의 첫 칸에 멈춰 둔다\n{scr}");
    let anim = {
        let p = t.st.panels.borrow();
        let w = p.win(WinName::TREE).unwrap();
        p.lines_of(w).iter().flat_map(|l| l.chunks.iter()).find_map(|c| c.anim.clone()).expect("도는 세션의 anim")
    };
    assert_eq!((anim.ms, anim.frames.len(), anim.frames[4].as_str()), (80, 10, "⠼  "), "엔진의 도는 아이콘과 같은 칸·시간");
    crate::icons::use_test_nerd(true);
    t.press("q");
    t.press("<Space>e");
    let scr = t.frame();
    crate::icons::use_test_nerd(false);
    assert!(scr.contains("▾ \u{e5fe} /w/a (2)"), "nerd 폴더 아이콘 (theme 플러그인의 nerd 세트)\n{scr}");
}

/// 트리 플러그인이 놓은 이름표 기본값은 엔진에 있던 때와 테마마다 같다 (`fixtures/theme-snapshot.tsv`)
#[test]
fn component_highlights_match_the_old_snapshot() {
    let _t = T::new(false, None, state());
    let cat = crate::theme::Catalog::for_tests();
    let snap = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/theme-snapshot.tsv")).unwrap();
    let mut n = 0;
    for line in snap.lines() {
        let mut f = line.splitn(3, '\t');
        let (theme, name, want) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
        if crate::theme::Hl::from_name(name).is_some() || !name.starts_with("Tree") {
            continue;
        }
        crate::theme::set_current(cat.get(theme).unwrap().theme.clone());
        assert_eq!(format!("{:?}", crate::theme::hl_name(name)), want, "{theme} {name}");
        n += 1;
    }
    crate::theme::set_current(crate::theme::test_terminal());
    assert_eq!(n, 6, "TreeCursor·TreePicked × 테마 셋");
}

/// 세션이 지워지면 커서는 그 자리에 올라오는 줄로 (옛 cursor_follows_the_session_and_stays_near_when_it_goes)
#[test]
fn cursor_follows_and_stays_near_when_a_session_goes() {
    let mut t = T::new(true, None, state());
    t.press("<Space>e");
    t.press("k");
    assert_eq!(t.cursor(), "a2");
    t.st.sessions.update(bare("a9", "/w/a", 9, None));
    t.frame();
    assert_eq!(t.cursor(), "a2", "새 세션이 위에 생겨도 커서는 그 세션");
    t.st.remove_session("a2");
    t.frame();
    assert_eq!(t.cursor(), "s", "지운 줄 자리에 올라오는 줄");
    t.press("G");
    t.st.remove_session("b1");
    t.frame();
    assert_eq!(t.cursor(), "b2", "끝 줄이면 윗줄");
}

/// 트리 플러그인을 끄면(`[ui] disable`) 내장 Ctrl+T는 알리기만 (트리 창이 없다)
#[test]
fn without_the_tree_plugin_ctrl_t_only_tells() {
    let dir = crate::testdir::TestDir::new("code-tree-off");
    let cfg = dir.join("config.toml");
    std::fs::write(&cfg, "lang = \"ko\"\n[ui]\ndisable = [\"porchr-code.tree\"]\n").unwrap();
    let code = code_dir();
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: true, cli: &[], screen: Some(&code), config: &cfg, plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    assert!(found.plugins.iter().all(|p| !p.label.contains(".tree")), "{:?}", found.plugins);
    let h = PluginHost::load(&found.plugins).unwrap();
    let mut t = T { h, st: state(), w: 120, ht: 30, _dir: None };
    t.h.start(&mut t.st);
    t.frame();
    t.press("<C-t>");
    assert!(!t.open());
    assert!(t.notice().contains("기본 화면 플러그인"), "{:?}", t.notice());
}

/// 지난 이벤트를 다시 받는 동안에도 세션 목록은 트리에 닿는다 (지운 세션을 그린 채 멈춰 `d`가 지운 세션을 겨누지 않게)
#[test]
fn replay_still_updates_the_tree() {
    let mut t = T::new(true, None, state());
    t.press("<Space>e");
    assert_eq!(t.cursor(), "s");
    t.st.replay_seq = t.st.transcript.last_seq + 50;
    t.st.remove_session("s");
    t.frame();
    assert_eq!(keys_of(&t.rows()), ["[/w/a]", "a2", "[/w/b]", "b2", "b1"], "다시 받는 동안에도 지운 세션은 빠진다");
    assert_eq!(t.cursor(), "[/w/b]", "지운 줄 자리에 올라오는 줄");
    t.press("d");
    assert!(t.st.confirm.is_none(), "폴더 줄은 지우지 않는다 (지운 세션을 겨누지 않는다)");
    // 이벤트를 놓쳐도 동작이 시작할 때 세션 목록을 다시 읽는다
    let mut t = T::new(true, None, state());
    t.press("<Space>e");
    t.st.remove_session("s");
    t.press("j");
    assert!(!t.rows().iter().any(|r| row_key(r) == "s"), "{:?}", t.rows());
}

/// 사용자 배치가 좁은 화면에서도 트리를 붙이면, 트리는 엔진이 푼 자리로 떠 있나를 안다 (나가도 닫지 않는다)
#[test]
fn floating_follows_the_actual_layout() {
    let user = "local base = require('porchr_code.layout').layout\nporchr.layout.set(function(s) local l = base(s) l[1].float_if = false return l end)";
    let mut t = T::new(true, Some(user), state());
    t.w = 90;
    t.frame();
    t.press("<Space>e");
    assert!(t.frame().lines().nth(1).unwrap().starts_with("│  ▾ /w/a"), "붙은 트리");
    t.press("<C-l>");
    assert!(t.open(), "붙은 트리는 나가도 닫지 않는다");
}

/// layout 플러그인을 끄면 트리 칸이 없다: 보이지 않는 창으로 두지 않고 알리고 닫는다
#[test]
fn without_a_layout_the_tree_tells_and_closes() {
    let dir = crate::testdir::TestDir::new("code-tree-nolayout");
    let cfg = dir.join("config.toml");
    std::fs::write(&cfg, "lang = \"ko\"\n[ui]\ndisable = [\"porchr-code.layout\"]\n").unwrap();
    let code = code_dir();
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: false, cli: &[nvim_dir()], screen: Some(&code), config: &cfg, plugins_dirs: &[] });
    let h = PluginHost::load(&found.plugins).unwrap();
    let mut t = T { h, st: state(), w: 120, ht: 30, _dir: None };
    t.h.start(&mut t.st);
    t.frame();
    t.press("<Space>e");
    assert!(!t.open(), "닫는다");
    assert!(t.notice().contains("세션 트리를 놓을 자리가 없다"), "{:?}", t.notice());
    assert_eq!(t.st.focus, WinName::INPUT);
}

/// `porchr.win.focus`는 포커스를 받는 내장 창 이름만, 그 창이 지금 없으면 대화 창
#[test]
fn win_focus_takes_only_focusable_builtin_windows() {
    let mut t = T::new(false, None, state());
    assert!(t.h.lua.load("return pcall(porchr.win.focus, 'header')").eval::<bool>().is_ok_and(|ok| !ok), "머리줄은 포커스를 받지 않는다");
    t.h.lua.load("porchr.action.register('x.go', function() porchr.win.focus('permission') end)").exec().unwrap();
    t.h.run_named("x.go", &mut t.st, None);
    assert_eq!(t.st.focus, WinName::TRANSCRIPT, "답 창이 없으면 대화 창");
}

/// 사용자 init.lua의 작은 패널 (사용자 안내에 쓰는 예 그대로): porchr-code 배치를 받아 가운데 칸 맨 위에 세션 수 상자
#[test]
fn a_small_user_panel_on_top_of_the_code_layout() {
    let user = r#"
local base = require("porchr_code.layout").layout
local b = porchr.buf.create()
local function draw() porchr.buf.set_lines(b, { "세션 " .. #(porchr.sessions() or {}) .. "개" }) end
draw()
porchr.win.open(b, { name = "mine", border = "rounded", title = " 내 패널 ", focusable = false })
porchr.on_ui("sessions", draw)
porchr.layout.set(function(s) local l = base(s) table.insert(l[2], 1, { win = "mine", size = 3 }) return l end)
"#;
    let mut t = T::new(true, Some(user), state());
    let scr = t.frame();
    let lines: Vec<&str> = scr.lines().collect();
    assert!(lines[0].starts_with("╭ 내 패널 "), "{scr}");
    assert!(lines[1].starts_with("│세션 4개"), "{scr}");
    t.press("<Space>e");
    let scr = t.frame();
    assert!(scr.lines().next().unwrap().contains("┐╭ 내 패널 "), "트리를 열면 그 오른쪽\n{scr}");
}

/// 되살린 탭 (ui-snapshot): porchr-ui가 부르는 tree.show는 트리를 열기만 한다 (포커스는 그대로), 이미 열렸으면 아무것도
#[test]
fn tree_show_opens_without_focus() {
    let mut st = UiState::new("s1".into(), "/w".into(), None);
    st.sessions.set_all(vec![crate::sessions::tests::info("s1", porchr_proto::SessionState::Idle, 1, 1)]);
    let mut t = T::new(true, None, st);
    assert!(!t.frame().contains("세션 1개"), "처음에는 닫혀 있다");
    t.st.component_calls.push(("tree.show".into(), serde_json::Value::Null, true));
    let scr = t.frame();
    assert!(scr.contains("세션 1개"), "{scr}");
    assert_eq!(t.st.focus, WinName::INPUT, "포커스는 그대로");
    t.st.component_calls.push(("tree.show".into(), serde_json::Value::Null, true));
    assert!(t.frame().contains("세션 1개"), "열렸으면 그대로");
}
