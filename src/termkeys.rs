//! 터미널에서 받은 키를 고르게 하기 (로드맵 T-3 한글 Ctrl, 2026-11-08)
//!
//! - **Ctrl+한글 자모 → 같은 자리의 영문 키:** 한글 입력 상태의 Ctrl+N은 터미널이 `Ctrl+ㅜ`로 보낸다
//!   (Ghostty 1.4.0: modifyOtherKeys에서는 `CSI 27;5;12636~`, kitty에서는 자모 코드). Ctrl과 같이 친 자모는 글이
//!   아니므로 모든 키 처리 앞에서 두벌식 자판의 영문 키로 바꾼다. Ctrl 없는 자모(글)는 그대로 둔다
//!   (답 창의 맨 `ㅜ`를 Ctrl+N으로 받지 않는다: 사용자 결정 2026-11-03)

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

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
    fn the_table_covers_every_key_once() {
        let mut keys: Vec<char> = DUBEOLSIK.iter().map(|(_, q)| *q).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), DUBEOLSIK.len(), "영문 키가 겹치지 않는다");
        assert_eq!(DUBEOLSIK.iter().filter(|(_, q)| q.is_ascii_lowercase()).count(), 26, "소문자 26개");
    }
}
