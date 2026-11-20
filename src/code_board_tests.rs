//! 화면 묶음 porchr-code의 맥락 보드 플러그인 시험 (로드맵 UP-4, ADR-0039). 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)와 porchr-nvim
//! (`PORCHR_NVIM_DIR`)을 찾기(discover.rs)대로 읽은 호스트로 키·동작·그림을 본다. 보드가 Rust(board.rs·board_state.rs·view.rs)였을 때의
//! 단위 시험을 옮겼다. 키 하나마다 고리 한 번(on_ui → 그리기)을 돈다 (main.rs와 같다)
use super::*;
use crate::board::tests::item;
use porchr_proto::{Board, BoardKind, BoardSection, SectionSource};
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

/// 조작 플러그인 porchr-nvim(`nvim`이 true면) → 화면 묶음 porchr-code
fn host(nvim: bool) -> PluginHost {
    let cli = if nvim { vec![nvim_dir()] } else { vec![] };
    let code = code_dir();
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: !nvim, cli: &cli, screen: Some(&code), config: &missing, plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다")
}

fn state() -> UiState {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let mut st = UiState::new("s".into(), "/w".into(), None);
    st.ask_settle = Duration::ZERO;
    for ev in crate::model::tests::fixture("multiturn") {
        st.apply_event(&ev);
    }
    st
}

/// 둘째 턴의 사용자 블록
fn second_user(st: &UiState) -> usize {
    st.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, crate::model::Item::User { .. })).nth(1).map(|(i, _)| i).unwrap()
}

/// 결정(둘째 턴), 자세히 있는 할 일, 끝난 할 일(첫 턴), 손으로 더한 메모
fn sample(st: &UiState) -> Board {
    let mut todo = item("b2", BoardKind::Todo, "MCP 서버 붙이기", false, None);
    todo.detail = Some("stdio로 코어 소켓에".into());
    Board {
        items: vec![
            item("b1", BoardKind::Decision, "권한 모드는 settings.json을 따른다", false, Some(st.transcript.seqs[second_user(st)])),
            todo,
            item("b3", BoardKind::Todo, "문서 읽기", true, Some(st.transcript.seqs[0])),
            item("b4", BoardKind::Note, "손으로 더한 메모", false, None),
        ],
        ..Default::default()
    }
}

/// 사용자 칸: 설정 칸 요구사항(설명), 세션 칸 위험 (항목 하나)
fn with_user_sections() -> Board {
    let req = BoardKind::Custom("요구사항".into());
    let risk = BoardKind::Custom("위험".into());
    let mut sections: Vec<BoardSection> = BoardKind::ALL.into_iter().map(|k| BoardSection::builtin(k, porchr_proto::Lang::Ko)).collect();
    sections.push(BoardSection { kind: req, title: "요구사항".into(), desc: Some("요구한 것".into()), source: SectionSource::Config });
    sections.push(BoardSection { kind: risk.clone(), title: "위험".into(), desc: None, source: SectionSource::Session });
    Board { items: vec![item("b1", risk, "소켓 길이", false, None)], sections }
}

/// 보드 가져오기가 읽는 세션 (`porchr.fetch("board", { session })`, 로드맵 UP-6b2: 고르는 창은 그 답으로)
fn fetched(effects: Vec<Effect>) -> Option<String> {
    effects.into_iter().find_map(|e| match e {
        Effect::Fetch { name, args, .. } if name == "board" => args["session"].as_str().map(String::from),
        _ => None,
    })
}

struct T {
    h: PluginHost,
    st: UiState,
    w: u16,
    ht: u16,
    /// 고리(`fire_ui`)가 낸 일 (부품 동작 board.show 등): 다음 키의 일에 붙인다
    effects: Vec<Effect>,
}

impl T {
    fn new(nvim: bool, st: UiState) -> T {
        let mut t = T { h: host(nvim), st, w: 140, ht: 24, effects: vec![] };
        t.h.start(&mut t.st);
        t.frame();
        t
    }

    /// 고리 한 번: on_ui → 그리기 (그린 글)
    fn frame(&mut self) -> String {
        let more = self.h.fire_ui(&mut self.st, Rect::new(0, 0, self.w, self.ht));
        self.effects.extend(more);
        crate::view::screen(&mut self.st, self.w, self.ht)
    }

    fn key(&mut self, ev: KeyEvent) -> Vec<Effect> {
        let st = &mut self.st;
        let mut effects = if let Some(e) = st.overlay_key(&ev) {
            e
        } else if st.confirm_by_plugin() {
            // 화면 묶음의 확인 창이 맡아 보이면 키는 그 창으로 (App::handle_key 차례, 로드맵 UP-6a2)
            self.h.confirm_key(&ev, st)
        } else {
            match st.ask_key(&ev) {
                Some(e) => e,
                None => self.h.on_key(&ev, st),
            }
        };
        self.frame();
        effects.append(&mut self.effects);
        effects
    }

    /// 키 글: 글자 하나씩, `<CR>` `<M-CR>` `<Esc>` `<Space>` `<Tab>` `<S-Tab>` `<Up>` `<Down>` `<Del>` `<C-x>`
    fn press(&mut self, keys: &str) -> Vec<Effect> {
        let mut effects = vec![];
        let mut rest = keys;
        while let Some(c) = rest.chars().next() {
            let (ev, len) = if c == '<' && rest.contains('>') {
                let end = rest.find('>').unwrap();
                let tok = &rest[1..end];
                let ev = match tok {
                    "CR" => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                    "M-CR" => KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT),
                    "Esc" => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                    "Space" => KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
                    "Tab" => KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
                    "S-Tab" => KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
                    "Up" => KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
                    "Down" => KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
                    "Del" => KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE),
                    t if t.starts_with("C-") => KeyEvent::new(KeyCode::Char(t.chars().nth(2).unwrap()), KeyModifiers::CONTROL),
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

    /// 보드 창의 줄 글 (없으면 빈 것)
    fn rows(&self) -> Vec<String> {
        let p = self.st.panels.borrow();
        p.win(WinName::BOARD).map(|w| p.lines_of(w).iter().map(|l| l.text()).collect()).unwrap_or_default()
    }

    /// 커서 줄(❯)의 글: 칸 제목이면 "[결정]", 항목이면 그 글
    fn cursor(&self) -> String {
        let rows = self.rows();
        let line = rows.iter().find(|l| l.starts_with('❯')).unwrap_or_else(|| panic!("커서 줄이 없다: {rows:?}"));
        row_key(line)
    }

    fn open(&self) -> bool {
        self.st.panels.borrow().win(WinName::BOARD).is_some()
    }

    fn notice(&self) -> String {
        self.st.notice.as_ref().map(|(m, _)| m.clone()).unwrap_or_default()
    }

    /// 더하기·고치기 창의 글 (닫혀 있으면 None)
    fn edit_text(&self) -> Option<String> {
        let p = self.st.panels.borrow();
        p.win(WinName::intern("board_edit")).and_then(|w| w.prompt.as_ref().map(|pr| pr.input.text().to_string()))
    }

    /// 더하기·고치기 창의 제목 (알림 창이 화면의 제목 줄을 가릴 수 있어서 창 설정에서 읽는다)
    fn edit_title(&self) -> String {
        let p = self.st.panels.borrow();
        p.win(WinName::intern("board_edit")).map(|w| w.cfg.title.iter().map(|c| c.text.clone()).collect()).unwrap_or_default()
    }

    fn set_board(&mut self, b: Board) {
        self.st.set_board(b);
        self.frame();
    }
}

/// 줄 글 → "[칸]" | 항목 글. 줄: 커서 칸 다음에 칸 제목은 `▾ 결정 1`, 항목은 ` ◆ 글   #2`
fn row_key(text: &str) -> String {
    let body: String = text.chars().skip(1).collect();
    if let Some(t) = body.strip_prefix("▾ ").or_else(|| body.strip_prefix("▸ ")) {
        let title: Vec<&str> = t.split(' ').collect();
        return format!("[{}]", title[..title.len() - 1].join(" "));
    }
    let b: String = body.chars().skip(3).collect();
    b.split("  ").next().unwrap().trim_end().to_string()
}

/// 화면 줄의 `from` 칸부터 (한글은 두 칸)
fn right(l: &str, from: usize) -> String {
    let mut w = 0;
    l.chars()
        .skip_while(|c| {
            let skip = w < from;
            w += unicode_width::UnicodeWidthStr::width(c.to_string().as_str());
            skip
        })
        .collect()
}

/// 보드 창: 오른쪽 위아래 끝까지, 칸 제목·항목·턴·감기·자세히·끝난 것, 커서는 맨 위 칸 제목 (옛 context_board_docked_floating_rows_and_edit_box)
#[test]
fn docked_rows_turns_and_floating() {
    let mut st = state();
    st.set_board(sample(&st));
    let mut t = T::new(true, st);
    t.press("<Space>mm");
    assert_eq!(t.st.focus, WinName::BOARD, "열면 보드로");
    let scr = t.frame();
    let lines: Vec<&str> = scr.lines().collect();
    let r = |i: usize| right(lines[i], 140 - 36);
    assert!(r(0).starts_with("┌ 맥락 보드 4 "), "보드는 오른쪽, 화면 맨 위부터\n{scr}");
    assert!(r(23).starts_with("└"), "화면 맨 아래까지\n{scr}");
    assert!(r(1).starts_with("│❯▾ 결정 1"), "커서는 맨 위 칸 제목\n{scr}");
    assert!(r(2).starts_with("│  ◆ 권한 모드는 settings.json을") && r(2).contains("#2"), "결정 머리표, 오른쪽에 턴\n{scr}");
    assert!(r(3).starts_with("│    따른다"), "긴 글은 감싼다\n{scr}");
    assert!(r(4).starts_with("│ ▾ 정할 것 0"), "빈 칸도 보인다\n{scr}");
    assert!(r(5).starts_with("│ ▾ 할 일 1/2"), "할 일은 끝난 수/모두\n{scr}");
    assert!(r(6).starts_with("│  ○ MCP 서버 붙이기") && r(7).starts_with("│    stdio로 코어 소켓에"), "자세히는 아래에\n{scr}");
    assert!(r(8).starts_with("│  ✓ 문서 읽기") && r(8).contains("#1"), "끝난 것은 칸 맨 아래\n{scr}");
    assert!(r(10).starts_with("│  · 손으로 더한 메모") && !r(10).contains('#'), "손으로 더한 것은 턴이 없다\n{scr}");
    for line in scr.lines() {
        assert!(unicode_width::UnicodeWidthStr::width(line) <= 140, "넘친 줄: {line}");
    }
    // p: 대화 창을 그 블록으로 (막대), 보드에 남는다
    t.press("jp");
    assert!(t.frame().contains("▌ ❯ 암호가 뭐였지?"), "미리 보기 블록에 막대");
    assert_eq!(t.st.focus, WinName::BOARD);
    // a: 더하기 창 (가운데 위쪽, 커서 칸). 첫 줄이 글, Alt+Enter로 자세히
    t.press("a새 결정<M-CR>자세히 줄");
    let scr = t.frame();
    assert!(scr.contains("┌ 보드 + 결정 ") && scr.contains("│ 새 결정") && scr.contains("│ 자세히 줄"), "{scr}");
    assert!(scr.contains("Enter 저장 · Tab 칸"), "{scr}");
    let lines: Vec<&str> = scr.lines().collect();
    let top = lines.iter().position(|l| l.contains("┌ 보드 + 결정 ")).unwrap();
    assert_eq!(top, (24 - 4) / 3, "가운데 위쪽 (남는 칸의 1/3)");
    assert_eq!(t.st.shown_cursor(), CursorShape::Bar, "글 받는 줄에서는 막대 커서");
    t.press("<Esc>");
    assert!(t.edit_text().is_none() && t.st.focus == WinName::BOARD, "Esc는 그만, 보드로 돌아온다");
    // 보드 + 60칸이 안 들어가면 오른쪽에 떠 있는 창. 보드에 있을 때만 보이고 나가면 닫힌다
    t.w = 90;
    let scr = t.frame();
    assert!(scr.lines().next().unwrap().contains("┌ 맥락 보드 4"), "{scr}");
    t.press("<C-h>");
    assert!(!t.open(), "떠 있는 보드는 나가면 닫힌다");
    assert!(!t.frame().contains("맥락 보드"));
    // 보드를 읽지 못했으면 까닭을 보인다
    t.w = 140;
    t.st.board = None;
    t.st.board_err = Some("맥락 보드를 읽지 못했다".into());
    t.press("<Space>mm");
    let scr = t.frame();
    assert!(scr.contains("맥락 보드를 읽지 못했다") && scr.contains("┌ 맥락 보드 "), "{scr}");
    t.press("j");
    assert!(t.notice().contains("맥락 보드를 읽지 못했다"), "보드 안 동작은 까닭을 알린다: {}", t.notice());
}

/// 커서는 항목을 따라가고 j k G gg { } 숫자 접두로 옮긴다, 끝에서 멈춘다 (옛 cursor_follows_the_item_and_moves)
#[test]
fn cursor_follows_the_item_and_moves() {
    let mut st = state();
    st.set_board(Board {
        items: vec![
            item("b1", BoardKind::Decision, "권한은 settings.json", false, Some(10)),
            item("b2", BoardKind::Todo, "문서 읽기", true, Some(12)),
            item("b3", BoardKind::Todo, "MCP 붙이기", false, Some(20)),
            item("b4", BoardKind::Question, "보드를 프로젝트마다?", false, None),
            item("b5", BoardKind::Note, "메모 하나", false, None),
        ],
        ..Default::default()
    });
    let mut t = T::new(true, st);
    t.press("<Space>mm");
    assert_eq!(t.cursor(), "[결정]", "처음은 맨 위");
    t.press("3j");
    assert_eq!(t.cursor(), "보드를 프로젝트마다?");
    // Claude가 결정을 더해도 커서는 그 항목에 남는다
    let mut b = t.st.board.clone().unwrap();
    b.items.insert(1, item("b6", BoardKind::Decision, "새 결정", false, Some(30)));
    t.set_board(b.clone());
    assert_eq!(t.cursor(), "보드를 프로젝트마다?");
    // 지워지면 그 자리에 올라온 줄로 (그리고 그 줄을 따라간다)
    b.items.retain(|i| i.id != "b4");
    t.set_board(b);
    assert_eq!(t.cursor(), "[할 일]");
    t.press("}");
    assert_eq!(t.cursor(), "[메모]", "}} 다음 칸");
    t.press("}");
    assert_eq!(t.cursor(), "메모 하나", "다음 칸이 없으면 끝 줄");
    t.press("{");
    assert_eq!(t.cursor(), "[메모]", "{{ 항목이면 그 칸 제목");
    t.press("{");
    assert_eq!(t.cursor(), "[할 일]", "{{ 제목이면 앞 칸");
    t.press("2G");
    assert_eq!(t.cursor(), "권한은 settings.json", "2G 둘째 줄");
    t.press("G");
    assert_eq!(t.cursor(), "메모 하나");
    t.press("9j");
    assert_eq!(t.cursor(), "메모 하나", "끝에서 멈춘다");
    t.press("gg");
    assert_eq!(t.cursor(), "[결정]");
    // 끝난 할 일은 칸 맨 아래
    let keys: Vec<String> = t.rows().iter().map(|r| row_key(r)).collect();
    assert_eq!(keys, ["[결정]", "권한은 settings.json", "새 결정", "[정할 것]", "[할 일]", "MCP 붙이기", "문서 읽기", "[메모]", "메모 하나"], "파일 차례");
    // 보드 밖에서는 보드 동작을 먹지 않는다
    t.st.set_focus(WinName::INPUT);
    t.h.run_named("board.down", &mut t.st, None);
    t.frame();
    assert_eq!(t.cursor(), "[결정]");
}

/// Ctrl+d·Ctrl+u: 반 화면 (보이는 곳과 커서를 같이, 화면 줄로 센다) (옛 half_page_moves_by_screen_lines)
#[test]
fn half_page_moves_by_screen_lines() {
    let mut st = state();
    st.set_board(Board { items: (1..=20).map(|n| item(&format!("b{n}"), BoardKind::Note, &format!("메모 {n}"), false, None)).collect(), ..Default::default() });
    let mut t = T::new(true, st);
    t.ht = 12; // 보드 글 칸 10줄
    t.press("<Space>mm");
    t.press("<C-d>");
    assert_eq!(t.cursor(), "메모 2", "반 화면(5줄) 아래: 빈 칸 제목 셋, 메모 제목, 메모 1 다음");
    let top = t.st.panels.borrow().win(WinName::BOARD).unwrap().view.top;
    assert_eq!(top, 5, "보이는 곳도 반 화면");
    t.press("<C-u>");
    assert_eq!(t.cursor(), "[결정]");
    t.press("G<C-d>");
    assert_eq!(t.cursor(), "메모 20", "끝에서 멈춘다");
}

/// Enter: 항목이면 원래 메시지로, 칸 제목이면 접기·펴기, za, 손으로 더한 항목은 알리기만, 더한 항목은 접힌 칸을 편다
#[test]
fn enter_jumps_or_folds() {
    let mut st = state();
    st.set_board(sample(&st));
    let second = second_user(&st);
    let mut t = T::new(true, st);
    t.press("<Space>mm");
    t.press("j<CR>");
    assert_eq!((t.st.focus, t.st.selected), (WinName::TRANSCRIPT, second), "Enter는 원래 메시지 블록으로");
    t.press("<C-l>");
    assert_eq!(t.st.focus, WinName::BOARD, "Ctrl+l 보드로");
    t.press("G<CR>");
    assert!(t.notice().contains("원래 메시지가 없다"), "손으로 더한 항목: {}", t.notice());
    // 제목 줄 Enter·za는 접기·펴기, 접힌 칸 안의 커서는 그 칸 제목으로
    t.press("za");
    assert_eq!(t.cursor(), "[메모]");
    assert!(t.rows().iter().any(|r| r.contains("▸ 메모 1")), "{:?}", t.rows());
    t.press("<CR>");
    assert!(t.rows().iter().any(|r| r.contains("▾ 메모 1")), "제목 줄 Enter는 펴기");
    // 더한 항목에 커서 (코어의 답 → 콜백, 보드는 뒤따라 온다). 접힌 칸이면 편다
    t.press("za");
    let effects = t.press("a새 메모<CR>");
    let cb = match effects.as_slice() {
        [Effect::BoardAdd { kind: BoardKind::Note, text, cb: Some(id), seq: None, .. }] if text == "새 메모" => *id,
        other => panic!("{other:?}"),
    };
    let more = t.h.callback(cb, true, Some(serde_json::json!({"id": "b9", "kind": "note", "text": "새 메모"})), &mut t.st);
    assert!(more.is_empty());
    let mut b = t.st.board.clone().unwrap();
    b.items.push(item("b9", BoardKind::Note, "새 메모", false, None));
    t.set_board(b);
    assert_eq!(t.cursor(), "새 메모", "더한 항목에 커서 (접힌 칸을 편다)");
}

/// 더하기·고치기 창: Tab 칸 바꾸기(사용자 칸까지), 바뀐 것만 보낸다, 빈 글은 알리기만, 칸 더하기·고치기,
/// 기본·설정 칸 제목은 알리기만, x 끝 표시, d 확인 창, K 정보 (옛 edit_box_*·user_section_keys·board_keys_make_effects_*)
#[test]
fn edit_box_and_user_sections() {
    let mut st = state();
    st.set_board(with_user_sections());
    let mut t = T::new(true, st);
    t.press("<Space>mm");
    // 기본 칸 제목: r·d는 알리기만
    t.press("r");
    assert!(t.edit_text().is_none() && t.notice().contains("기본 칸"), "{}", t.notice());
    assert!(t.press("d").is_empty() && t.st.confirm.is_none() && t.notice().contains("기본 칸"));
    // 설정 칸 제목: 설정 파일에서 고친다. K는 출처와 설명
    t.press("4j");
    assert_eq!(t.cursor(), "[요구사항]");
    t.press("r");
    assert!(t.edit_text().is_none() && t.notice().contains("설정 파일"));
    t.press("K");
    assert_eq!(t.notice(), "요구사항: 설정 파일의 칸 (모든 세션) · 요구한 것");
    // a는 커서 칸(사용자 칸)에, Tab은 사용자 칸까지 돈다. 빈 글은 알리기만
    t.press("a");
    assert_eq!(t.edit_title(), " 보드 + 요구사항 ");
    t.press("<Tab>");
    assert_eq!(t.edit_title(), " 보드 + 위험 ", "Tab 다음 칸");
    t.press("<S-Tab><S-Tab>");
    assert_eq!(t.edit_title(), " 보드 + 메모 ", "Shift+Tab 앞 칸");
    assert!(t.press("<CR>").is_empty() && t.notice().contains("글이 비었다") && t.edit_text().is_some(), "빈 글이면 창은 그대로");
    let e = t.press("  첫 줄<M-CR>  자세히 1 <M-CR><M-CR> 자세히 2<CR>");
    assert!(
        matches!(e.as_slice(), [Effect::BoardAdd { kind: BoardKind::Note, text, detail: Some(d), seq: None, .. }] if text == "첫 줄" && d == "자세히 1\n자세히 2"),
        "{e:?}"
    );
    assert!(t.edit_text().is_none(), "내면 창을 닫는다");
    // 세션 칸 제목: r은 이름·설명 창, d는 엔진의 확인 창(항목은 메모로)
    t.press("}");
    assert_eq!(t.cursor(), "[위험]");
    t.press("r");
    assert_eq!(t.edit_text().as_deref(), Some("위험"));
    assert_eq!(t.edit_title(), " 칸 위험 고치기 ");
    assert!(t.press("<CR>").is_empty(), "그대로면 보내지 않는다");
    t.press("r<C-u>리스크<M-CR>깨질 수 있는 것<CR>");
    assert!(t.st.confirm.is_none());
    t.press("d");
    let c = t.st.confirm.take().expect("칸 지우기 확인 창");
    assert!(c.lines.iter().any(|l| l == "항목 1개는 메모로 옮긴다"), "{:?}", c.lines);
    // 사용자 칸의 항목: x 끝 표시, r 고치기는 바뀐 것만, K 정보
    t.press("j");
    assert_eq!(t.cursor(), "소켓 길이");
    let e = t.press("x");
    assert!(matches!(e.as_slice(), [Effect::BoardUpdate { id, done: Some(true), kind: None, text: None, detail: None, .. }] if id == "b1"), "{e:?}");
    let e = t.press("r<Tab>!<CR>");
    assert!(
        matches!(e.as_slice(), [Effect::BoardUpdate { id, kind: Some(BoardKind::Decision), text: Some(x), detail: None, done: None, .. }] if id == "b1" && x == "소켓 길이!"),
        "Tab(위험 → 결정)과 고친 글만: {e:?}"
    );
    t.press("K");
    assert_eq!(t.notice(), "b1 · 위험 · 손으로 더한 항목");
    assert!(t.press("d").is_empty() && t.st.confirm.as_ref().is_some_and(|c| c.yes == vec![Effect::BoardRemove("b1".into())]), "d 확인 창");
    t.st.confirm = None;
    // A: 칸 더하기 창 (첫 줄 이름, 다음 줄 설명은 한 줄로)
    let e = t.press("A일정<M-CR>언제까지<M-CR>둘째 줄<CR>");
    assert!(matches!(e.as_slice(), [Effect::BoardSectionAdd { name, desc: Some(d), .. }] if name == "일정" && d == "언제까지 둘째 줄"), "{e:?}");
    // 메모·결정 항목은 끝 표시가 없다
    t.press("gg");
    t.press("x");
    assert!(t.notice().contains("칸 제목이다"));
}

/// 여러 줄 글 받는 줄의 키: ↑↓ 글 줄 사이, Ctrl+J 줄바꿈, 붙여 넣기, 한글
#[test]
fn edit_box_multiline_keys() {
    let mut st = state();
    st.set_board(sample(&st));
    let mut t = T::new(true, st);
    t.press("<Space>mm4j");
    assert_eq!(t.cursor(), "MCP 서버 붙이기");
    t.press("r");
    assert_eq!(t.edit_text().as_deref(), Some("MCP 서버 붙이기\nstdio로 코어 소켓에"), "고치기 창은 지금 글로 시작한다");
    t.press("<Up>!");
    assert_eq!(t.edit_text().as_deref(), Some("MCP 서버 붙이기!\nstdio로 코어 소켓에"), "↑로 첫 줄 끝");
    t.press("<Down><C-e><C-j>둘째");
    assert_eq!(t.edit_text().as_deref(), Some("MCP 서버 붙이기!\nstdio로 코어 소켓에\n둘째"));
    t.h.prompt_paste(&mut t.st, " 붙임");
    let e = t.press("<CR>");
    assert!(
        matches!(e.as_slice(), [Effect::BoardUpdate { id, text: Some(x), detail: Some(d), kind: None, .. }] if id == "b2" && x == "MCP 서버 붙이기!" && d == "stdio로 코어 소켓에\n둘째 붙임"),
        "{e:?}"
    );
}

/// Space ma: 대화 창의 지금 블록(visual이면 고른 글)을 더하는 창, 칸은 메모부터, 원래 메시지는 그 블록. 대화 창 밖이면 알리기만
#[test]
fn add_block_prefills_from_the_current_block() {
    let st = state();
    let mut t = T::new(true, st);
    t.press("<Space>ma");
    assert!(t.edit_text().is_none() && t.notice().contains("대화 창에서"), "{}", t.notice());
    t.st.set_focus(WinName::TRANSCRIPT);
    let n = t.st.transcript.items.len();
    let seq = t.st.transcript.last_seq + 1;
    t.st.apply_event(&crate::model::tests::raw(seq, porchr_proto::EventBody::UserMessageChunk(porchr_proto::ContentChunk::text("첫 줄 질문\n둘째 줄", None))));
    t.st.selected = n;
    t.press("<Space>ma");
    assert_eq!(t.edit_text().as_deref(), Some("첫 줄 질문"));
    assert_eq!(t.edit_title(), " 보드 + 메모 ", "칸은 메모부터");
    let e = t.press("<CR>");
    assert!(matches!(e.as_slice(), [Effect::BoardAdd { kind: BoardKind::Note, seq: Some(s), .. }] if *s == seq), "원래 메시지는 그 블록의 첫 이벤트: {e:?}");
    // visual에서도: 고른 글, 그리고 NORMAL로
    t.press("V<Space>ma");
    assert!(t.edit_text().is_some());
    assert_eq!(t.st.mode_label.as_deref(), Some("NORMAL"), "visual에서 더하면 NORMAL로");
    t.press("<Esc>");
    assert_eq!(t.st.focus, WinName::TRANSCRIPT, "Esc로 그만, 대화 창으로 돌아온다");
}

/// 열기·닫기·창 이동: 열면 보드로, Ctrl+l 오른쪽은 tmux, Ctrl+h는 오기 전 창으로, 보드에서 Space mm은 닫고 오기 전 창으로,
/// 다른 창에서 Space mm은 닫기, 보드 밖의 q는 닫지 않는다 (옛 toggle_moves_focus_and_window_keys_go_around)
#[test]
fn toggle_moves_focus_and_window_keys_go_around() {
    let mut t = T::new(true, state());
    t.st.set_board(Board::default());
    assert_eq!(t.st.focus, WinName::INPUT);
    t.press("<Space>mm");
    assert!(t.open() && t.st.focus == WinName::BOARD, "열면 보드로");
    assert_eq!(t.press("<C-l>"), vec![Effect::TmuxPane('R')], "보드 오른쪽은 tmux 패인");
    assert_eq!(t.press("<C-k>"), vec![Effect::TmuxPane('U')]);
    t.press("<C-h>");
    assert_eq!(t.st.focus, WinName::INPUT, "Ctrl+h는 보드에 오기 전 창으로");
    t.press("<C-l>");
    assert_eq!(t.st.focus, WinName::BOARD, "Ctrl+l로 보드에");
    t.press("<Space>mm");
    assert!(!t.open() && t.st.focus == WinName::INPUT, "보드에서 닫으면 오기 전 창으로");
    t.press("<Space>mm<C-h>q");
    assert!(t.open(), "보드 밖의 q는 보드를 닫지 않는다");
    t.press("<Space>mm");
    assert!(!t.open(), "다른 창에서 Space mm은 닫기");
    // ? 이 창의 키
    t.press("<Space>mm?");
    let (title, rows) = super::code_lists_tests::list_window(&t.h).expect("? 도움말 (화면 묶음 pickers의 목록 창)");
    assert!(title.contains("맥락 보드 키") && rows.iter().any(|r| r[1].contains("원래 메시지로")), "{title} {rows:?}");
    t.press("<Esc>");
    // 빈 보드는 안내 줄 (더하기 키)
    let rows = t.rows().iter().map(|r| r.trim().to_string()).collect::<Vec<_>>().join(" ");
    assert!(rows.contains("비어 있다. Claude가") && rows.contains("a 더하기"), "{rows}");
}

/// 낮은 화면에서도 입력창 오른쪽은 보드, 보드 왼쪽은 들어오기 전 창 (옛 view.rs 창 이동 시험의 보드 줄)
#[test]
fn low_screens_window_moves_with_the_board() {
    for (w, h) in [(100u16, 8u16), (220, 8), (220, 50)] {
        let mut t = T::new(true, state());
        t.st.set_board(Board::default());
        t.w = w;
        t.ht = h;
        t.press("<Space>mm<C-h>");
        assert_eq!(t.st.focus, WinName::INPUT, "{w}x{h}");
        t.press("<C-l>");
        assert_eq!(t.st.focus, WinName::BOARD, "{w}x{h}");
        t.press("<C-h>");
        assert_eq!(t.st.focus, WinName::INPUT, "보드에서 왼쪽은 들어오기 전 창 ({w}x{h})");
    }
}

/// 대화 창 위 여백이 있어도 보드는 위 끝까지 (porchr-ui#1)
#[test]
fn padding_top_keeps_the_board_at_the_top() {
    let mut t = T::new(true, state());
    t.st.set_board(Board::default());
    t.st.transcript_pad_top = 1;
    t.press("<Space>mm");
    let scr = t.frame();
    assert!(right(scr.lines().next().unwrap(), 140 - 36).starts_with("┌ 맥락 보드"), "보드도 위 끝까지\n{scr}");
}

/// 앞 세션 보드에서 가져오기 P: /clear 앞 → fork 앞 → 흐름의 앞 단계, 없으면 알리기만 (엔진 목록 창 board.copy{from})
#[test]
fn copy_prev_picks_the_session_before() {
    use porchr_proto::SessionState::Idle;
    let mut t = T::new(true, state());
    t.st.set_board(Board::default());
    t.press("<Space>mm");
    assert!(t.press("P").is_empty() && t.notice().contains("가져올 앞 세션이 없다"), "{}", t.notice());
    // 흐름의 앞 단계
    let mut me = crate::sessions::tests::info("s", Idle, 2, 2);
    me.flow_id = Some("f".into());
    me.flow_step = Some(2);
    let mut prev = crate::sessions::tests::info("step-1", Idle, 1, 1);
    prev.flow_id = Some("f".into());
    prev.flow_step = Some(1);
    t.st.sessions.set_all(vec![me.clone(), prev]);
    assert_eq!(fetched(t.press("P")), Some("step-1".into()), "앞 단계 세션 보드를 읽는다");
    me.forked_from = Some("fork-0001".into());
    t.st.sessions.update(me.clone());
    assert_eq!(fetched(t.press("P")), Some("fork-0001".into()), "fork한 앞 세션이 먼저");
    me.cleared_from = Some("old-0001".into());
    t.st.sessions.update(me);
    assert_eq!(fetched(t.press("P")), Some("old-0001".into()), "/clear로 연 세션이면 /clear 앞 세션이 먼저");
    // 가져온 항목의 원래 메시지는 앞 세션: p는 알리기만, Enter는 그 세션의 그 메시지로
    let mut copied = item("b5", BoardKind::Decision, "trigram으로", false, Some(12));
    copied.seq_session = Some("old-0001".into());
    t.st.sessions.set_all(vec![crate::sessions::tests::info("s", Idle, 1, 1), crate::sessions::tests::info("old-0001", Idle, 0, 0)]);
    t.set_board(Board { items: vec![copied], ..Default::default() });
    t.press("gg");
    t.press("j");
    assert!(t.press("p").is_empty() && t.notice().contains("원래 메시지는 세션 세션 old-0001에 있다 (Enter 가기)"), "{}", t.notice());
    t.press("K");
    assert!(t.notice().contains("원래 메시지 세션 세션 old-0001의 seq 12"), "{}", t.notice());
    assert_eq!(t.press("<CR>"), vec![Effect::SwitchSession("old-0001".into())], "그 세션의 그 메시지로");
}

/// 세션 찾기에서 고른 원래 메시지 없는 보드 항목: 엔진이 board.show를 부르면 보드를 열고 그 항목에 커서, 보드로.
/// 가져온 첫 항목도 같은 길 (조용히)
#[test]
fn board_show_opens_the_board_on_the_item() {
    let mut t = T::new(true, state());
    t.st.set_board(Board { items: vec![item("b1", BoardKind::Decision, "결정", false, None), item("b2", BoardKind::Todo, "코끼리 먹이 사기", false, None)], ..Default::default() });
    t.st.board_show_item("b2");
    let scr = t.frame();
    assert!(t.open() && t.st.focus == WinName::BOARD, "보드 창으로");
    assert_eq!(t.cursor(), "코끼리 먹이 사기");
    assert!(scr.contains("❯ ○ 코끼리 먹이 사기"), "{scr}");
    // 보드 플러그인이 없으면 (화면 묶음 없이) 알리기만
    let mut h = PluginHost::load(&[]).unwrap();
    let mut st = state();
    st.set_board(Board { items: vec![item("b1", BoardKind::Decision, "결정", false, None)], ..Default::default() });
    h.start(&mut st);
    st.board_show_item("b1");
    h.fire_ui(&mut st, Rect::new(0, 0, 100, 30));
    assert!(st.notice.as_ref().is_some_and(|(n, _)| n.contains("board.show")), "{:?}", st.notice);
}

/// 내장 키맵(조작 플러그인 없이 화면 묶음만, --no-keymap): Ctrl+P 열기, ↓ Enter 원래 메시지로, 바닥 안내 줄
#[test]
fn builtin_keys_without_a_keymap_plugin() {
    let mut st = state();
    st.set_board(sample(&st));
    let second = second_user(&st);
    let mut t = T::new(false, st);
    // 보드 플러그인은 제 창(더하기 창) 안 키만 묶는다: 키를 묶은 플러그인이 아니다 (바닥 안내 줄·키 이름은 내장 키맵 그대로)
    assert!(!t.h.has_keys(), "창 전용 키맵만 있으면 키를 묶은 플러그인이 아니다");
    t.press("<C-p>");
    assert!(t.open() && t.st.focus == WinName::BOARD);
    assert!(t.frame().contains("Enter 원래 메시지로"), "보드의 바닥 안내 줄");
    t.press("<Down><CR>");
    assert_eq!((t.st.focus, t.st.selected), (WinName::TRANSCRIPT, second), "내장 키맵 ↓ Enter로 원래 메시지");
}

/// 휠로 넘기면 커서는 보이는 곳 안으로 따라온다 (on_ui "scroll")
#[test]
fn wheel_keeps_the_cursor_in_view() {
    let mut st = state();
    st.set_board(Board { items: (1..=30).map(|n| item(&format!("b{n}"), BoardKind::Note, &format!("메모 {n}"), false, None)).collect(), ..Default::default() });
    let mut t = T::new(true, st);
    t.ht = 12;
    t.press("<Space>mm");
    for _ in 0..4 {
        t.h.mouse_scroll(WinName::BOARD, true);
        t.frame();
    }
    let v = t.st.panels.borrow().win(WinName::BOARD).unwrap().view;
    assert_eq!(v.top, 12, "세 줄씩 네 번");
    assert_eq!(t.cursor(), "메모 9", "커서는 보이는 곳의 첫 줄로 (화면 줄 13)");
}

/// 보드 플러그인이 놓은 이름표 기본값은 엔진에 있던 때와 테마마다 같다 (`fixtures/theme-snapshot.tsv`)
#[test]
fn component_highlights_match_the_old_snapshot() {
    let _t = T::new(false, state());
    let cat = crate::theme::Catalog::for_tests();
    let snap = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/theme-snapshot.tsv")).unwrap();
    let mut n = 0;
    for line in snap.lines() {
        let mut f = line.splitn(3, '\t');
        let (theme, name, want) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
        if crate::theme::Hl::from_name(name).is_some() || !name.starts_with("Board") {
            continue;
        }
        crate::theme::set_current(cat.get(theme).unwrap().theme.clone());
        assert_eq!(format!("{:?}", crate::theme::hl_name(name)), want, "{theme} {name}");
        n += 1;
    }
    crate::theme::set_current(crate::theme::test_terminal());
    assert_eq!(n, 30, "보드 이름표 열 × 테마 셋");
}

/// 보드 머리표 아이콘은 theme 플러그인의 nerd 세트 (보드 플러그인은 plain 기본값만 갖는다)
#[test]
fn nerd_icons_come_from_the_theme_set() {
    let mut st = state();
    st.set_board(sample(&st));
    let mut t = T::new(true, st);
    t.press("<Space>mm");
    crate::icons::use_test_nerd(true);
    t.st.set_board(sample(&t.st));
    t.st.board.as_mut().unwrap().items.push(item("b5", BoardKind::Note, "다시 그리기", false, None));
    let scr = t.frame();
    crate::icons::use_test_nerd(false);
    assert!(scr.contains("\u{f02e} 권한 모드는"), "nerd 결정 아이콘\n{scr}");
}


impl T {
    /// 세션을 바꾼다 (app.rs `attach`와 같은 길: before_switch → for_session → start → 고리)
    fn switch(&mut self, id: &str, board: Option<Board>) {
        let info = crate::sessions::tests::info(id, porchr_proto::SessionState::Idle, 9, 9);
        self.h.before_switch(&mut self.st);
        let mut st = self.st.for_session(&info);
        if let Some(b) = board {
            st.set_board(b);
        }
        self.st = st;
        let more = self.h.start(&mut self.st);
        self.effects.extend(more);
        self.frame();
    }
}

/// 세션을 바꾸면 더하기·고치기 창은 닫힌다 (그 창의 항목 id·seq는 앞 세션 것: 새 세션의 같은 id 항목에 내지 않게)
#[test]
fn edit_box_closes_when_the_session_changes() {
    let mut st = state();
    st.set_board(sample(&st));
    let mut t = T::new(true, st);
    t.press("<Space>mmj");
    t.press("r");
    assert!(t.edit_text().is_some());
    let other = Board { items: vec![item("b1", BoardKind::Decision, "다른 세션의 b1", false, None)], ..Default::default() };
    t.switch("other-0001", Some(other));
    assert!(t.edit_text().is_none(), "세션을 바꾸면 닫힌다");
    let e = t.press(" 바꿈<CR>");
    assert!(!e.iter().any(|e| matches!(e, Effect::BoardUpdate { .. })), "새 세션 보드에 내지 않는다: {e:?}");
}

/// 보드가 대화 이벤트보다 먼저 와도 늦게 온 이벤트로 `#n`이 생기고, 그 뒤 커서만 옮겨도 줄이 어긋나지 않는다
#[test]
fn turn_numbers_follow_late_events() {
    let full = state();
    let seq = full.transcript.seqs[second_user(&full)];
    let mut st = UiState::new("s".into(), "/w".into(), None);
    st.ask_settle = Duration::ZERO;
    // 14글자(28칸): #2가 없으면 한 줄, 붙으면 두 줄로 감긴다
    st.set_board(Board { items: vec![item("b1", BoardKind::Decision, "가나다라마바사아자차카타파하", false, Some(seq))], ..Default::default() });
    let mut t = T::new(true, st);
    t.press("<Space>mm");
    assert!(!t.rows().iter().any(|r| r.contains("#2")), "아직 받지 않은 이벤트: 턴이 없다");
    for ev in crate::model::tests::fixture("multiturn") {
        t.st.apply_event(&ev);
    }
    // 이벤트 뒤 고리 없이 바로 j (커서만 옮기는 길이 감김이 바뀐 줄을 만난다)
    t.press("j");
    assert!(t.rows().iter().any(|r| r.contains("#2")), "늦게 온 이벤트로 #2가 생긴다: {:?}", t.rows());
    let keys: Vec<String> = t.rows().iter().map(|r| r.trim_start_matches(['❯', ' ']).to_string()).collect();
    assert!(keys.iter().any(|k| k.starts_with("▾ 정할 것 0")), "칸 제목이 사라지지 않는다: {keys:?}");
    assert_eq!(t.cursor(), "가나다라마바사아자차카타파", "커서는 그 항목 (첫 화면 줄, #2가 붙어 \"하\"는 다음 줄로 감겼다)");
}

/// 더하기 창 밖을 누르면(포커스가 다른 창으로) 그만둔다 (Esc와 같다)
#[test]
fn edit_box_closes_when_focus_leaves_it() {
    let mut st = state();
    st.set_board(sample(&st));
    let mut t = T::new(true, st);
    t.press("<Space>mma");
    assert!(t.edit_text().is_some());
    t.st.set_focus(WinName::TRANSCRIPT); // 마우스로 대화 창을 누른 것과 같은 길
    t.frame();
    assert!(t.edit_text().is_none(), "밖을 누르면 그만둔다");
    assert!(t.open(), "붙은 보드는 그대로");
}

/// 가져온 첫 항목(board.show{focus = false})은 커서만 옮긴다: 닫힌 보드를 열거나 포커스를 가져가지 않는다
#[test]
fn copied_first_item_moves_only_the_cursor() {
    let mut st = state();
    st.set_board(sample(&st));
    let mut t = T::new(true, st);
    t.st.component_calls.push(("board.show".into(), serde_json::json!({ "id": "b4", "focus": false }), true));
    t.frame();
    assert!(!t.open() && t.st.focus == WinName::INPUT, "닫힌 보드는 그대로, 포커스도 그대로");
    t.press("<Space>mm");
    assert_eq!(t.cursor(), "손으로 더한 메모", "열면 그 항목에 커서");
}

/// 전각 빈칸만 친 글은 빈 글이다, 확인 창을 띄우지 않은 지우기 동작의 콜백은 ok = false
#[test]
fn wide_spaces_and_remove_callbacks() {
    let mut st = state();
    st.set_board(sample(&st));
    let mut t = T::new(true, st);
    t.press("<Space>mma\u{3000}\u{3000}<CR>");
    assert!(t.edit_text().is_some() && t.notice().contains("글이 비었다"), "{}", t.notice());
    t.press("<Esc>");
    t.h.lua.load(r#"porchr.action("board.item.remove", { id = "없는" }, function(ok) GONE = ok end)"#).exec().unwrap();
    let effects = t.h.drain(&mut t.st);
    let (id, ok) = effects.iter().find_map(|e| match e { Effect::PluginCallback { id, ok, .. } => Some((*id, *ok)), _ => None }).expect("콜백");
    assert!(!ok && t.st.confirm.is_none(), "확인 창이 없으면 한 일이 없다");
    t.h.callback(id, ok, None, &mut t.st);
    assert_eq!(t.h.lua.globals().get::<bool>("GONE").unwrap(), false);
}
