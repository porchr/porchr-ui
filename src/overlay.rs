//! 떠 있는 창의 내용 (그리기는 view.rs):
//! - 목록 창: 키맵 목록(`keymap.list`), 지난 알림(`notify.history`), 테마 고르기(`theme.pick`, 커서를 옮기면 미리 본다),
//!   앞 세션 보드에서 가져오기(`board.copy_prev`, Tab으로 여럿 고른다, ADR-0033). 고르기 창과 같은 모양이고 글로 거른다
//! - which-key 창: 여러 키 묶음의 앞 키(leader 등)를 누르고 `timeoutlen`이 지나면 다음에 누를 수 있는 키를 보여 준다 (plugin.rs가 채운다)
//! - 확인 창: 되돌리기 어려운 일(세션 지우기) 앞에서 묻는다. `y`·Enter 예, `n`·Esc·`q` 아니오. 그리기는 화면 플러그인(이름이 confirm인
//!   Lua 창, confirm_api.rs)이 맡고, 맡아 보이는 창이 없으면 엔진의 최소판 (view.rs)

use crate::sessions::{Picker, PickerOutcome};
use crate::state::Effect;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// 확인 창
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Confirm {
    /// 띄울 때 엔진이 붙이는 번호 (`porchr.confirm.get().id`, 로드맵 UP-6a2): 맡기·답이 지금 확인 창 것인지 가린다. 0이면 아직 띄우지 않았다
    pub id: u64,
    /// 어떤 확인 창인가: "delete" | "board_item" | "board_section" | "flow_handoff" | "adopt_open" | "prompt_open"
    pub kind: &'static str,
    pub title: String,
    pub lines: Vec<String>,
    /// 예를 고르면 할 일
    pub yes: Vec<Effect>,
    /// 둘째 갈래 (`m`·`ㅡ`): sub가 딸린 main을 지울 때 "main만" (로드맵 P4-1). 있으면 안내 줄도 셋
    pub alt: Option<Vec<Effect>>,
    /// 둘째 갈래의 키 (없으면 `m`·`M`·`ㅡ`). 충돌 창의 fork는 `f`·`F`·`ㄹ` (로드맵 U-d2)
    pub alt_keys: Option<&'static [char]>,
    /// 아래 안내 줄 (없으면 지우기 확인의 `y·Enter 지우기 · n·Esc 그만두기`)
    pub hint: Option<String>,
    /// 이 창을 연 플러그인 동작의 콜백 (`porchr.action("session.delete", {ids}, fn)`): 답한 뒤 부른다
    /// (ok = 예·둘째 갈래를 골랐다, 값 = "all" | "main_only", 로드맵 UP-3 트리가 고르기를 끝낸다)
    pub cb: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConfirmOutcome {
    Yes,
    /// 둘째 갈래 (`alt`가 있을 때만)
    Alt,
    No,
    /// 다른 키: 창은 그대로 (모든 키를 먼저 받는다)
    Wait,
}

/// 둘째 갈래 키: 지우기의 main만 (기본), 충돌 창의 fork (한글 상태 자모도)
pub const ALT_MAIN_ONLY: &[char] = &['m', 'M', 'ㅡ'];
pub const ALT_FORK: &[char] = &['f', 'F', 'ㄹ'];

impl Confirm {
    /// 한글 상태의 ㅛ·ㅜ·ㅡ도 y·n·m으로 받는다
    pub fn key(&self, key: &KeyEvent) -> ConfirmOutcome {
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return ConfirmOutcome::Wait;
        }
        match key.code {
            KeyCode::Enter | KeyCode::Char('y' | 'Y' | 'ㅛ') => ConfirmOutcome::Yes,
            KeyCode::Char(c) if self.alt.is_some() && self.alt_keys.unwrap_or(ALT_MAIN_ONLY).contains(&c) => ConfirmOutcome::Alt,
            KeyCode::Esc | KeyCode::Char('n' | 'N' | 'ㅜ' | 'q' | 'ㅂ') => ConfirmOutcome::No,
            _ => ConfirmOutcome::Wait,
        }
    }
}

/// 목록 창의 한 줄. 마지막 칸은 폭이 모자라면 다음 줄로 감싼다
#[derive(Debug, Clone, PartialEq)]
pub struct ListRow {
    pub cells: Vec<String>,
    /// 그리지 않는 값 (고른 줄이 가리키는 것: 보드 항목 id 등)
    pub key: Option<String>,
    /// 커서 줄이면 목록 아래에 보이는 글 (Markdown, 흐름 보기의 보고 미리 보기)
    pub detail: Option<String>,
}

impl ListRow {
    pub fn new(cells: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self { cells: cells.into_iter().map(Into::into).collect(), key: None, detail: None }
    }

    pub fn keyed(key: impl Into<String>, cells: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self { key: Some(key.into()), ..Self::new(cells) }
    }
}

/// 앞 세션 보드에서 가져오기 창의 고른 표시 (첫 칸)
pub const MARK_ON: &str = "✓";
pub const MARK_OFF: &str = "·";

/// 목록 창이 무엇을 보여 주나
#[derive(Debug, Clone, PartialEq)]
pub enum ListKind {
    /// 보기만 한다 (Enter도 닫기만)
    Plain,
    /// 테마 고르기: 커서 줄의 테마를 바로 입혀 본다. Enter는 그대로 두고, Esc는 `before`로 되돌린다.
    /// 줄의 둘째 칸이 테마 이름이다
    Theme { before: String },
    /// `/clear` 앞 세션의 보드에서 가져오기 (ADR-0033): 줄의 key가 그 보드의 항목 id. Tab으로 고르고(첫 칸 표시) Enter로 가져온다.
    /// 고른 것이 없으면 커서 줄
    BoardCopy { from: String },
    /// 흐름 보기 (로드맵 P4-3b): 줄의 key가 그 단계 세션. Enter로 그 세션, Ctrl+G로 그 단계의 보고 파일을 `$EDITOR`로.
    /// 커서 줄의 보고를 목록 아래에 미리 본다 (`detail`)
    Flow { flow_id: String },
    /// 세션 정보 (로드맵 U-a, session_edit.rs): Enter로 커서 줄의 값(key) 복사, `y` 세션 id 복사, `r` 이름 바꾸기
    SessionInfo { session_id: String },
    /// 구독 사용량 (로드맵 U-c, usage.rs): 보기만 한다. 떠 있는 동안 `usage.changed`가 오면 다시 그린다
    Usage,
}

#[derive(Debug)]
pub struct ListView {
    pub title: String,
    pub rows: Vec<ListRow>,
    pub kind: ListKind,
    /// 아래 안내 줄 (뒤에 `k/n`이 붙는다)
    pub hint: String,
    /// 거르기 글과 커서 (고르기 창과 같은 키)
    pub picker: Picker,
    /// 맨 위에 보이는 줄 (view가 커서가 보이게 고친다)
    pub top: usize,
    /// 줄이 없을 때 보이는 말
    pub empty: String,
    /// 거르기 줄이 없는 창에서 `g`를 눌렀다 (다음 `g`면 맨 위)
    pending_g: bool,
}

impl ListView {
    pub fn new(title: impl Into<String>, rows: Vec<ListRow>, empty: impl Into<String>) -> Self {
        Self { title: title.into(), rows, kind: ListKind::Plain, hint: t!("overlay.list_hint").into(), picker: Picker::default(), top: 0, empty: empty.into(), pending_g: false }
    }

    /// 거르기 줄이 있나. 세션 정보·구독 사용량 창은 몇 줄뿐이라 거를 일이 없어 거르기 줄 없이 `j` `k`로 움직인다 (porchr-ui#7)
    pub fn filterable(&self) -> bool {
        !matches!(self.kind, ListKind::SessionInfo { .. } | ListKind::Usage)
    }

    /// 걸러진 줄: 칸 중 하나에 거르는 글이 들어 있다 (대소문자 무시)
    pub fn visible(&self) -> Vec<&ListRow> {
        let f = self.picker.filter.text().trim().to_lowercase();
        self.rows.iter().filter(|r| f.is_empty() || r.cells.join(" ").to_lowercase().contains(&f)).collect()
    }

    /// 키 하나. Esc는 `Close`, Enter는 `Select`(걸러진 줄의 위치), 나머지는 `Handled`
    pub fn key(&mut self, key: &KeyEvent) -> PickerOutcome {
        let n = self.visible().len();
        if !self.filterable() {
            return self.browse_key(key, n);
        }
        let before = self.picker.filter.text().to_string();
        let out = self.picker.key(key, n);
        if self.picker.filter.text() != before {
            self.top = 0;
        }
        out
    }

    /// 거르기 줄이 없는 창의 키 (porchr-ui#7): `j` `k` `gg` `G`로 움직이고 `q`로 닫는다. 다른 글자는 아무것도 하지 않는다 (두벌식 자모는
    /// 같은 자리 영문 키로). 그 밖의 키(`Ctrl+N`·`Ctrl+P`·화살표·`Ctrl+D`·`Ctrl+U`·Home·End·Enter·Esc)는 고르기 창과 같다
    fn browse_key(&mut self, key: &KeyEvent, n: usize) -> PickerOutcome {
        let g = std::mem::take(&mut self.pending_g);
        let shift_only = key.modifiers.difference(KeyModifiers::SHIFT).is_empty();
        if let (KeyCode::Char(c), true) = (key.code, shift_only) {
            let c = match crate::termkeys::qwerty_of(c) {
                Some(q) if key.modifiers.contains(KeyModifiers::SHIFT) => q.to_ascii_uppercase(),
                Some(q) => q,
                None => c,
            };
            let last = n.saturating_sub(1);
            match c {
                'j' => self.picker.cursor = (self.picker.cursor + 1).min(last),
                'k' => self.picker.cursor = self.picker.cursor.min(last).saturating_sub(1),
                'G' => self.picker.cursor = last,
                'g' if g => self.picker.cursor = 0,
                'g' => self.pending_g = true,
                'q' => return PickerOutcome::Close,
                _ => {}
            }
            return PickerOutcome::Handled;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            // 거를 글이 없다: 지우기 키가 커서를 맨 위로 돌리지 않게
            KeyCode::Backspace => PickerOutcome::Handled,
            KeyCode::Char('w' | 'c') if ctrl => PickerOutcome::Handled,
            _ => self.picker.key(key, n),
        }
    }

    /// 커서가 있는 줄 (걸러진 줄이 없으면 None)
    pub fn cursor_row(&self) -> Option<&ListRow> {
        let v = self.visible();
        let i = self.picker.cursor.min(v.len().checked_sub(1)?);
        v.get(i).copied()
    }
}

/// which-key 창의 한 줄
#[derive(Debug, Clone, PartialEq)]
pub struct WhichEntry {
    /// 다음에 누를 키 ("q", "Ctrl+d")
    pub key: String,
    /// 설명, 묶음이면 묶음 이름
    pub label: String,
    /// 더 눌러야 하는 묶음인가 (`+나가기`처럼 보인다)
    pub group: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WhichKey {
    /// 지금까지 누른 키 ("Space", "Space a")
    pub prefix: String,
    pub entries: Vec<WhichEntry>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};

    /// 둘째 갈래 키는 고를 수 있다 (충돌 창의 f fork, 로드맵 U-d2). 기본은 m (지우기의 main만)
    #[test]
    fn confirm_alt_keys() {
        let k = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        let mut c = Confirm { alt: Some(vec![]), ..Default::default() };
        assert_eq!((c.key(&k('m')), c.key(&k('ㅡ')), c.key(&k('f'))), (ConfirmOutcome::Alt, ConfirmOutcome::Alt, ConfirmOutcome::Wait));
        c.alt_keys = Some(ALT_FORK);
        assert_eq!((c.key(&k('f')), c.key(&k('ㄹ')), c.key(&k('m'))), (ConfirmOutcome::Alt, ConfirmOutcome::Alt, ConfirmOutcome::Wait));
        assert_eq!(c.key(&k('y')), ConfirmOutcome::Yes);
        c.alt = None;
        assert_eq!(c.key(&k('f')), ConfirmOutcome::Wait, "둘째 갈래가 없으면 그 키도 없다");
    }

    /// 세션 정보·구독 사용량 창 (porchr-ui#7): 거르기 없이 j k gg G, q로 닫기, 글자는 거르지 않는다, 자모는 같은 자리 키
    #[test]
    fn info_and_usage_lists_browse_without_filter() {
        let rows = || (0..5).map(|i| ListRow::new([format!("이름{i}"), format!("값{i}")])).collect::<Vec<_>>();
        let k = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        let shift = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::SHIFT);
        for kind in [ListKind::SessionInfo { session_id: "s".into() }, ListKind::Usage] {
            let mut l = ListView::new("창", rows(), "");
            l.kind = kind;
            assert!(!l.filterable());
            assert_eq!(l.key(&k('j')), PickerOutcome::Handled);
            assert_eq!(l.key(&k('j')), PickerOutcome::Handled);
            assert_eq!(l.cursor_row().unwrap().cells[0], "이름2", "j j");
            l.key(&k('k'));
            assert_eq!(l.picker.cursor, 1, "k");
            l.key(&shift('G'));
            assert_eq!(l.picker.cursor, 4, "G 맨 아래");
            l.key(&k('j'));
            assert_eq!(l.picker.cursor, 4, "맨 아래에서 j는 그대로");
            l.key(&k('g'));
            assert_eq!(l.picker.cursor, 4, "g 하나는 기다린다");
            l.key(&k('g'));
            assert_eq!(l.picker.cursor, 0, "gg 맨 위");
            l.key(&k('ㅓ'));
            assert_eq!(l.picker.cursor, 1, "ㅓ는 j 자리");
            l.key(&shift('ㅎ'));
            assert_eq!(l.picker.cursor, 4, "Shift+ㅎ는 G");
            for c in "x이름".chars() {
                assert_eq!(l.key(&k(c)), PickerOutcome::Handled);
            }
            assert_eq!(l.picker.filter.text(), "", "글자는 거르지 않는다");
            assert_eq!(l.visible().len(), 5);
            l.key(&KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
            assert_eq!(l.picker.cursor, 4, "지우기 키가 커서를 돌리지 않는다");
            l.key(&KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
            assert_eq!(l.picker.cursor, 3, "Ctrl+P도 그대로");
            assert_eq!(l.key(&KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), PickerOutcome::Select(3));
            assert_eq!(l.key(&k('q')), PickerOutcome::Close, "q로 닫는다");
            assert_eq!(l.key(&k('ㅂ')), PickerOutcome::Close, "ㅂ도 q");
            assert_eq!(l.key(&KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), PickerOutcome::Close);
        }
        let mut l = ListView::new("키맵", rows(), "");
        assert!(l.filterable(), "다른 목록 창은 거르기 그대로");
        l.key(&k('j'));
        assert_eq!(l.picker.filter.text(), "j");
    }

    #[test]
    fn list_filters_and_closes() {
        let mut l = ListView::new("키맵", vec![ListRow::new(["NORMAL", "Space qq", "나가기"]), ListRow::new(["NORMAL", "j", "아래 블록"])], "없음");
        let k = |c| KeyEvent::new(c, KeyModifiers::NONE);
        assert_eq!(l.visible().len(), 2);
        for c in "나가".chars() {
                assert_eq!(l.key(&k(KeyCode::Char(c))), PickerOutcome::Handled);
        }
        assert_eq!(l.visible().len(), 1);
        assert_eq!(l.visible()[0].cells[1], "Space qq");
        assert_eq!(l.cursor_row().unwrap().cells[1], "Space qq");
        assert_eq!(l.key(&k(KeyCode::Esc)), PickerOutcome::Close, "Esc로 닫는다");
        assert_eq!(l.key(&k(KeyCode::Enter)), PickerOutcome::Select(0), "Enter도 닫는다");
        for c in "없는 글".chars() {
            l.key(&k(KeyCode::Char(c)));
        }
        assert!(l.cursor_row().is_none());
    }
}
