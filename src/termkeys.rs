//! 터미널에서 키를 받는 방식 (로드맵 T-3 한글 Ctrl, 2026-11-08)
//!
//! - **키보드 확장:** kitty 프로토콜을 쓸 수 있으면 그것(`DISAMBIGUATE_ESCAPE_CODES`), 못 쓰면(tmux 안, kitty가
//!   없는 터미널) xterm modifyOtherKeys 1을 요청한다. tmux 3.5a는 `extended-keys on`일 때 이 요청을 받아, 수식이
//!   붙은 키 중 Ctrl+글자(n [ h …)·Alt+키·Tab·Esc가 아닌 것(한글 상태의 Ctrl+ㅜ, Shift+Enter, Ctrl+Enter, Ctrl+Tab,
//!   Ctrl+숫자·기호, Shift+Tab·Space·BS)을 `CSI 27;수식;코드~`로 보낸다. 그래서 tmux 밖(kitty)과 같은 키가 된다.
//!   Shift+Space·Shift+BS만은 전처럼 Space·BS로 맞춘다 (`normalize`). tmux 기본값(`extended-keys off`)은 요청을
//!   듣지 않아 전과 같다. `CSI 27;…~`는 porchr-ui가 고친 crossterm이 읽는다 (`vendor/crossterm/PORCHR.md`)
//! - **Ctrl+한글 자모 → 같은 자리의 영문 키:** 한글 입력 상태의 Ctrl+N은 터미널이 `Ctrl+ㅜ`로 보낸다
//!   (Ghostty 1.4.0: modifyOtherKeys에서는 `CSI 27;5;12636~`, kitty에서는 자모 코드). Ctrl과 같이 친 자모는 글이
//!   아니므로 모든 키 처리 앞에서 두벌식 자판의 영문 키로 바꾼다. Ctrl 없는 자모(글)는 그대로 둔다
//!   (답 창의 맨 `ㅜ`를 Ctrl+N으로 받지 않는다: 사용자 결정 2026-11-03)

use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::Command;
use std::fmt;

/// 두벌식 자판의 한글 자모 → 같은 자리의 영문 키. Shift 자리(ㅃ ㅉ ㄸ ㄲ ㅆ ㅒ ㅖ)는 대문자
pub const DUBEOLSIK: &[(char, char)] = &[
    ('ㅂ', 'q'), ('ㅈ', 'w'), ('ㄷ', 'e'), ('ㄱ', 'r'), ('ㅅ', 't'), ('ㅛ', 'y'), ('ㅕ', 'u'), ('ㅑ', 'i'), ('ㅐ', 'o'), ('ㅔ', 'p'),
    ('ㅁ', 'a'), ('ㄴ', 's'), ('ㅇ', 'd'), ('ㄹ', 'f'), ('ㅎ', 'g'), ('ㅗ', 'h'), ('ㅓ', 'j'), ('ㅏ', 'k'), ('ㅣ', 'l'),
    ('ㅋ', 'z'), ('ㅌ', 'x'), ('ㅊ', 'c'), ('ㅍ', 'v'), ('ㅠ', 'b'), ('ㅜ', 'n'), ('ㅡ', 'm'),
    ('ㅃ', 'Q'), ('ㅉ', 'W'), ('ㄸ', 'E'), ('ㄲ', 'R'), ('ㅆ', 'T'), ('ㅒ', 'O'), ('ㅖ', 'P'),
];

/// 자모 하나 → 같은 자리의 영문 키 (자모가 아니면 None)
pub fn qwerty_of(c: char) -> Option<char> {
    DUBEOLSIK.iter().find(|(h, _)| *h == c).map(|(_, q)| *q)
}

/// 모든 키 처리 앞에서: Ctrl+자모 → 영문 키, Shift+Space·Shift+BS → Space·BS.
/// Shift+Space·Shift+BS는 modifyOtherKeys에서만 Shift가 붙어 온다 (옛 모양에는 없다, 검토 R2). Space가 leader라서
/// Shift를 쥔 채 쳐도 leader가 되게 전과 같이 둔다
pub fn normalize(k: &KeyEvent) -> KeyEvent {
    let k = fold_hangul_ctrl(k);
    match k.code {
        KeyCode::Char(' ') | KeyCode::Backspace if k.modifiers == KeyModifiers::SHIFT => {
            let mut out = k;
            out.modifiers = KeyModifiers::NONE;
            out
        }
        _ => k,
    }
}

/// Ctrl과 같이 온 한글 자모를 같은 자리의 영문 키로. Shift 자리 자모는 소문자 + Shift
/// (터미널이 Ctrl+Shift+q를 보내는 모양과 같다). 그 밖의 키는 그대로
pub fn fold_hangul_ctrl(k: &KeyEvent) -> KeyEvent {
    let KeyCode::Char(c) = k.code else { return *k };
    if !k.modifiers.contains(KeyModifiers::CONTROL) {
        return *k;
    }
    let Some(q) = qwerty_of(c) else { return *k };
    let mut out = *k;
    out.code = KeyCode::Char(q.to_ascii_lowercase());
    if q.is_ascii_uppercase() {
        out.modifiers |= KeyModifiers::SHIFT;
    }
    out
}

/// 키보드 확장을 어떻게 켰나
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyMode {
    /// kitty 키보드 프로토콜 (`CSI > 1 u`)
    Kitty,
    /// xterm modifyOtherKeys 1 (`CSI > 4 ; 1 m`). 듣지 않는 터미널은 그냥 넘긴다
    ModifyOtherKeys,
}

impl KeyMode {
    pub fn pick(kitty: bool) -> Self {
        if kitty {
            Self::Kitty
        } else {
            Self::ModifyOtherKeys
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Kitty => "kitty",
            Self::ModifyOtherKeys => "modifyOtherKeys1",
        }
    }

    /// 켜기 (시작할 때, `$EDITOR`에서 돌아올 때)
    pub fn enable(self) -> Enable {
        Enable(self)
    }

    /// 끄기 (끝날 때, `$EDITOR`를 띄우기 전)
    pub fn disable(self) -> Disable {
        Disable(self)
    }
}

pub struct Enable(KeyMode);
pub struct Disable(KeyMode);

/// modifyOtherKeys 1 켜기
pub const MODIFY_OTHER_KEYS_ON: &str = "\x1b[>4;1m";
/// modifyOtherKeys를 처음 값으로 (xterm: 값을 빼면 처음 값, tmux: 끈다)
pub const MODIFY_OTHER_KEYS_OFF: &str = "\x1b[>4m";

impl Command for Enable {
    fn write_ansi(&self, f: &mut impl fmt::Write) -> fmt::Result {
        match self.0 {
            KeyMode::Kitty => PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES).write_ansi(f),
            KeyMode::ModifyOtherKeys => f.write_str(MODIFY_OTHER_KEYS_ON),
        }
    }
}

impl Command for Disable {
    fn write_ansi(&self, f: &mut impl fmt::Write) -> fmt::Result {
        match self.0 {
            KeyMode::Kitty => PopKeyboardEnhancementFlags.write_ansi(f),
            KeyMode::ModifyOtherKeys => f.write_str(MODIFY_OTHER_KEYS_OFF),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(c: char, m: KeyModifiers) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), m)
    }
    const C: KeyModifiers = KeyModifiers::CONTROL;
    const S: KeyModifiers = KeyModifiers::SHIFT;
    const A: KeyModifiers = KeyModifiers::ALT;

    #[test]
    fn ctrl_jamo_folds_to_the_same_key() {
        assert_eq!(fold_hangul_ctrl(&k('ㅜ', C)), k('n', C), "Ctrl+ㅜ = Ctrl+n");
        assert_eq!(fold_hangul_ctrl(&k('ㅔ', C)), k('p', C), "Ctrl+ㅔ = Ctrl+p");
        assert_eq!(fold_hangul_ctrl(&k('ㅌ', C)), k('x', C), "Ctrl+ㅌ = Ctrl+x (멈추기)");
        assert_eq!(fold_hangul_ctrl(&k('ㅜ', C | S)), k('n', C | S), "Ctrl+Shift+ㅜ: ㅜ는 Shift 자리가 없다");
        assert_eq!(fold_hangul_ctrl(&k('ㅃ', C | S)), k('q', C | S), "Ctrl+Shift+ㅂ = ㅃ로 온다");
        assert_eq!(fold_hangul_ctrl(&k('ㅃ', C)), k('q', C | S), "Shift가 빠져 와도 ㅃ는 Shift 자리");
        assert_eq!(fold_hangul_ctrl(&k('ㅜ', C | A)), k('n', C | A), "Ctrl+Alt도 Ctrl");
    }

    #[test]
    fn other_keys_are_unchanged() {
        for key in [
            k('ㅜ', KeyModifiers::NONE), // 글: 답 창의 맨 ㅜ는 Ctrl+N이 아니다
            k('ㅜ', S),
            k('ㅜ', A),
            k('n', C),
            k('가', C), // 완성된 글자는 자판 자리가 하나가 아니다
            k('ㆍ', C), // 두벌식에 없는 자모
            k('ㅘ', C),
            KeyEvent::new(KeyCode::Enter, C),
        ] {
            assert_eq!(fold_hangul_ctrl(&key), key, "{key:?}");
        }
    }

    #[test]
    fn shift_space_and_shift_bs_are_plain() {
        // modifyOtherKeys 1에서 tmux는 Shift+Space·Shift+BS를 CSI 27;2;32~·27;2;127~로 보낸다 (전에는 ' '·DEL). 옛 키로 맞춘다 (검토 R2)
        assert_eq!(normalize(&k(' ', S)), k(' ', KeyModifiers::NONE), "Shift+Space = Space (leader)");
        let bs = |m| KeyEvent::new(KeyCode::Backspace, m);
        assert_eq!(normalize(&bs(S)), bs(KeyModifiers::NONE), "Shift+BS = BS");
        // 다른 수식이 같이 있으면 그대로, Shift+Enter는 그대로 (줄바꿈)
        for key in [k(' ', C | S), k(' ', A | S), bs(C | S), KeyEvent::new(KeyCode::Enter, S), KeyEvent::new(KeyCode::BackTab, S)] {
            assert_eq!(normalize(&key), key, "{key:?}");
        }
        assert_eq!(normalize(&k('ㅜ', C)), k('n', C), "자모 바꾸기도 한다");
    }

    #[test]
    fn the_table_covers_every_key_once() {
        let mut keys: Vec<char> = DUBEOLSIK.iter().map(|(_, q)| *q).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), DUBEOLSIK.len(), "영문 키가 겹치지 않는다");
        assert_eq!(DUBEOLSIK.iter().filter(|(_, q)| q.is_ascii_lowercase()).count(), 26, "소문자 26개");
    }

    #[test]
    fn mode_sequences() {
        let ansi = |c: &dyn Fn(&mut String) -> fmt::Result| {
            let mut s = String::new();
            c(&mut s).unwrap();
            s
        };
        assert_eq!(KeyMode::pick(true), KeyMode::Kitty);
        assert_eq!(KeyMode::pick(false), KeyMode::ModifyOtherKeys);
        assert_eq!(ansi(&|s| KeyMode::ModifyOtherKeys.enable().write_ansi(s)), "\x1b[>4;1m");
        assert_eq!(ansi(&|s| KeyMode::ModifyOtherKeys.disable().write_ansi(s)), "\x1b[>4m");
        assert_eq!(ansi(&|s| KeyMode::Kitty.enable().write_ansi(s)), "\x1b[>1u");
        assert_eq!(ansi(&|s| KeyMode::Kitty.disable().write_ansi(s)), "\x1b[<1u");
    }
}
