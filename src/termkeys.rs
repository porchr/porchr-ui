//! 터미널에서 키를 받는 방식 (한글 Ctrl)
//!
//! - **키보드 확장:** kitty 프로토콜을 쓸 수 있으면 그것(`DISAMBIGUATE_ESCAPE_CODES`)을 켠다. 못 쓰면(tmux 안, kitty가
//!   없는 터미널) 아무것도 요청하지 않고 터미널·tmux가 보내는 옛 방식 키를 그대로 받는다. 옛 방식에는 한글 상태의
//!   Ctrl+ㅜ, Shift+Enter, Ctrl+Enter, Ctrl+Tab, Ctrl+숫자가 없거나 다른 키와 같아서, 무엇이 오는지는 터미널과 tmux
//!   설정에 달렸다 (docs/guide.ko.md "tmux에서": Ghostty 1.4.0 + 기본값 tmux면 한글 상태 Ctrl+ㅜ도 Ctrl+N으로 온다).
//!   전에는 tmux 안에서 xterm modifyOtherKeys 1을 요청했다. 그러면 tmux(`extended-keys on`)가 `CSI 27;수식;코드~`로
//!   보내는데 crossterm이 그 모양을 읽지 못해 고친 crossterm을 따로 두어야 했다. 고친 판 없이 crossterm 그대로 쓰려고 뺐다
//! - **Ctrl+한글 자모 → 같은 자리의 영문 키:** 한글 입력 상태의 Ctrl+N을 kitty 프로토콜에서는 터미널이 `Ctrl+ㅜ`(자모 코드)로
//!   보낸다. Ctrl과 같이 친 자모는 글이 아니므로 모든 키 처리 앞에서 두벌식 자판의 영문 키로 바꾼다. Ctrl 없는 자모(글)는
//!   그대로 둔다 (답 창의 맨 `ㅜ`를 Ctrl+N으로 받지 않는다)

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
/// Shift+Space·Shift+BS는 옛 방식 키에는 Shift가 없다. 터미널이 Shift를 붙여 보내도 Space가 leader라서
/// Shift를 쥔 채 쳐도 leader가 되게 옛 방식과 같이 둔다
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
    /// 요청하지 않는다: 터미널·tmux가 보내는 옛 방식 키 그대로
    Legacy,
}

impl KeyMode {
    pub fn pick(kitty: bool) -> Self {
        if kitty {
            Self::Kitty
        } else {
            Self::Legacy
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Kitty => "kitty",
            Self::Legacy => "legacy",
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

impl Command for Enable {
    fn write_ansi(&self, f: &mut impl fmt::Write) -> fmt::Result {
        match self.0 {
            KeyMode::Kitty => PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES).write_ansi(f),
            KeyMode::Legacy => Ok(()),
        }
    }
}

impl Command for Disable {
    fn write_ansi(&self, f: &mut impl fmt::Write) -> fmt::Result {
        match self.0 {
            KeyMode::Kitty => PopKeyboardEnhancementFlags.write_ansi(f),
            KeyMode::Legacy => Ok(()),
        }
    }
}

/// 켤 때 터미널에 묻는 동안 사용자가 친 바이트(graphics.rs `Detected::typed`)를 키로: 글자, Enter(CR·LF), Tab, Backspace(DEL),
/// Ctrl+글자(BS는 crossterm처럼 Ctrl+H). 확장 키를 켜기 전이라 옛 방식 바이트다. ESC로 시작하는 줄(화살표 등)은 뺀다 (화면이 뜨기 전에 친 이동은 뜻이 없다)
pub fn typed_keys(b: &[u8]) -> Vec<KeyEvent> {
    let mut out = vec![];
    let s = String::from_utf8_lossy(b);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        let key = match c {
            '\x1b' => {
                // CSI·SS3는 끝 글자까지, 그 밖에는 뒤 한 글자 (Alt+글자)
                match it.next() {
                    Some('[') => {
                        while let Some(n) = it.next() {
                            if ('\x40'..='\x7e').contains(&n) {
                                break;
                            }
                        }
                    }
                    Some('O') => {
                        it.next();
                    }
                    _ => {}
                }
                continue;
            }
            // LF도 Enter: 묻기 전(raw 모드를 켜기 전)에 친 Enter는 터미널 줄 처리(ICRNL)가 LF로 바꿨다. 그 뒤에 친 Ctrl+J와는 가르지 못한다
            '\r' | '\n' => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            '\t' => KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
            '\x7f' => KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
            '\x01'..='\x1a' => KeyEvent::new(KeyCode::Char((b'a' + c as u8 - 1) as char), KeyModifiers::CONTROL),
            c if c.is_control() || c == char::REPLACEMENT_CHARACTER => continue,
            c => KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
        };
        out.push(key);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_bytes_become_keys() {
        let keys = typed_keys("hi 한\r\x7f\t\x01\x1b[A\x1bOPz\x1bx\x08".as_bytes());
        let want = vec![
            k('h', KeyModifiers::NONE),
            k('i', KeyModifiers::NONE),
            k(' ', KeyModifiers::NONE),
            k('한', KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
            k('a', KeyModifiers::CONTROL),
            k('z', KeyModifiers::NONE),
            k('h', KeyModifiers::CONTROL),
        ];
        assert_eq!(keys, want, "화살표(CSI)·F1(SS3)·Alt+x는 빼고 글자·Enter·BS·Tab·Ctrl+글자는 키로");
    }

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
        // 터미널이 Shift+Space·Shift+BS에 Shift를 붙여 보내도 옛 방식 키(' '·DEL)로 맞춘다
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
        assert_eq!(KeyMode::pick(false), KeyMode::Legacy);
        assert_eq!(ansi(&|s| KeyMode::Legacy.enable().write_ansi(s)), "", "kitty가 없으면 아무것도 요청하지 않는다 (modifyOtherKeys도)");
        assert_eq!(ansi(&|s| KeyMode::Legacy.disable().write_ansi(s)), "");
        assert_eq!(ansi(&|s| KeyMode::Kitty.enable().write_ansi(s)), "\x1b[>1u");
        assert_eq!(ansi(&|s| KeyMode::Kitty.disable().write_ansi(s)), "\x1b[<1u");
    }
}
