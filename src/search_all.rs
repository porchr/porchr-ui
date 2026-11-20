//! 세션 찾기에서 고른 곳으로 가기 (단계 6-2, ADR-0026 5번): 세션을 넘어 코어 색인(`search.query`)에서 찾은 결과로 간다. 세션 안 찾기(`/`)는
//! search.rs다. 찾기 창(입력 줄·결과 줄·치고 멈추면 묻기·Ctrl+T 범위·세션 id 줄)은 화면 묶음의 플러그인이 그린다 (로드맵 UP-6c,
//! search_api.rs: `porchr.fetch("search")`·`search.go{hit}`). 엔진에 남은 것: 고른 결과로 가기(다른 세션이면 바꾼 뒤 그 seq가 오면),
//! 커서 낱말로 찾기 창을 열기(`search.sessions_word` → 화면 플러그인의 `search.sessions{text}`), 블록 안에서 그 말이 나오는 곳 고르기

use porchr_proto::rpc::{SearchHit, SearchKind};

impl crate::state::UiState {
    /// 찾기 창에서 고른 곳으로: 이 세션이면 바로, 다른 세션이면 그리로 바꾸고 그 seq가 오면 간다
    pub(crate) fn search_all_go(&mut self, hit: SearchHit) -> Vec<crate::state::Effect> {
        let other = hit.session_id != self.session_id;
        let id = hit.session_id.clone();
        self.pending_hit = Some(hit);
        if other {
            return vec![crate::state::Effect::SwitchSession(id)];
        }
        self.try_pending_hit();
        vec![]
    }

    /// `search.sessions_word`: 커서 낱말(visual이면 고른 글)로 세션 찾기 창을 연다 (화면 플러그인의 `search.sessions{text}`를 부른다, 로드맵 UP-6c).
    /// 대화 창(글자 커서)과 입력창에서. 고른 글에 빈칸이 있으면 `"…"`로 묶어 한 말로 찾는다. 낱말이 없으면 지난 말 그대로 연다
    pub(crate) fn search_all_word(&mut self) {
        use crate::keymap::WinName;
        // 고른 글 (블록이면 줄마다 블록 글, 로드맵 T-2c)
        let (text, cursor, picked) = match self.focus {
            WinName::TRANSCRIPT if self.body_cursor() && !self.body.is_empty() => (self.body.text(), self.body.cursor(), self.body.visual_text()),
            WinName::INPUT => (self.input.text(), self.input.cursor(), self.input.visual_text()),
            _ => ("", 0, None),
        };
        let picked = picked.or_else(|| crate::search::word_under(text, cursor).map(|(a, b, _)| text[a..b].to_string()));
        let word = picked.map(|w| w.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|w| !w.is_empty());
        // 빈칸이 든 고른 글은 한 말로 (`porchr search "오른쪽 창"`과 같다)
        let word = word.map(|w| if w.contains(' ') && !w.contains('"') { format!("\"{w}\"") } else { w });
        let args = match word {
            Some(w) => serde_json::json!({ "text": w }),
            None => serde_json::json!({}),
        };
        self.component_calls.push(("search.sessions".into(), args, false));
    }

    /// 세션을 바꾸고 구독했을 때: 그 seq가 이 세션에 없으면 그만둔다 (`last_seq`는 구독한 때의 마지막 seq)
    pub fn check_pending_hit(&mut self, last_seq: u64) {
        self.pending_wait = last_seq;
        if self.pending_hit.as_ref().and_then(|h| h.seq).is_some_and(|s| s > last_seq) {
            self.pending_hit = None;
            self.notify(t!("search_all.not_in_session"));
        }
    }

    /// 고른 곳의 이벤트가 왔으면 간다 (이벤트를 받은 뒤, 그리기 전에 부른다)
    pub fn try_pending_hit(&mut self) {
        let Some(hit) = self.pending_hit.clone() else { return };
        if hit.session_id != self.session_id {
            self.pending_hit = None;
            return;
        }
        // 구독한 때까지의 이벤트를 다 받고, 한 번은 그린 뒤에 (본문 버퍼의 폭을 알아야 글자 커서를 둔다)
        if self.transcript.last_seq < self.pending_wait || self.body_view().width == 0 {
            return;
        }
        match self.goto_hit(&hit) {
            crate::jump::HitOutcome::NotYet => return,
            crate::jump::HitOutcome::Done => {}
            crate::jump::HitOutcome::Board(id) => self.board_show_item(&id),
            crate::jump::HitOutcome::Missing(m) => self.notify(m),
        }
        self.pending_hit = None;
    }
}

/// seq만 있는 갈 곳 (`porchr ui <id> --seq <n>`): 그 메시지 블록 처음으로 간다 (찾는 글은 바꾸지 않는다)
pub fn seq_hit(session_id: &str, seq: u64) -> SearchHit {
    SearchHit {
        session_id: session_id.into(),
        seq: Some(seq),
        kind: SearchKind::Unknown,
        ts: 0,
        cwd: String::new(),
        title: None,
        parent_tool_call_id: None,
        board_item_id: None,
        snippet: String::new(),
        matches: vec![],
    }
}

/// 블록 안에서 그 말이 나오는 곳들(`occ`, 바이트 `[s, e)`) 가운데 결과의 앞뒤 글과 가장 잘 맞는 곳. 같으면 앞의 것.
/// 앞뒤 글은 코어가 찾은 바로 그 자리에서 잘라 준 것이다 (서브에이전트에게 시킨 말이 부모의 지시 글에도 있을 때 등).
/// 빈칸 갈래는 하나로, 대소문자는 접어서 견준다. 코어가 잘라 붙인 앞뒤의 `…`는 뺀다
pub fn best_occurrence(text: &str, occ: &[(usize, usize)], hit: &SearchHit) -> Option<usize> {
    if occ.is_empty() {
        return None;
    }
    let Some(m) = hit.matches.iter().min_by_key(|m| m.start) else { return Some(0) };
    // 빈칸 갈래는 빈칸 하나로, 대소문자는 접는다
    fn norm(it: impl Iterator<Item = char>) -> Vec<char> {
        let mut out: Vec<char> = vec![];
        for c in it {
            let c = if c.is_whitespace() { ' ' } else { crate::search::fold(c) };
            if !(c == ' ' && out.last() == Some(&' ')) {
                out.push(c);
            }
        }
        out
    }
    let chars: Vec<char> = hit.snippet.chars().collect();
    let (s, e) = (m.start.min(chars.len()), m.end.min(chars.len()));
    let before = norm(chars[..s].iter().copied().skip_while(|c| *c == '…'));
    let mut after_src = &chars[e..];
    if after_src.last() == Some(&'…') {
        after_src = &after_src[..after_src.len() - 1];
    }
    let after = norm(after_src.iter().copied());
    // 견줄 만큼만 본다 (빈칸 갈래가 줄어드니 넉넉히)
    let (bn, an) = (before.len() * 3 + 16, after.len() * 3 + 16);
    let score = |&(s, e): &(usize, usize)| {
        let mut b: Vec<char> = text[..s].chars().rev().take(bn).collect();
        b.reverse();
        let b = norm(b.into_iter());
        let a = norm(text[e..].chars().take(an));
        let suffix = before.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
        let prefix = after.iter().zip(a.iter()).take_while(|(x, y)| x == y).count();
        suffix + prefix
    };
    let mut best = (0, score(&occ[0]));
    for (k, o) in occ.iter().enumerate().skip(1) {
        let sc = score(o);
        if sc > best.1 {
            best = (k, sc);
        }
    }
    Some(best.0)
}

/// 결과에서 `/` 찾는 글로 둘 말: 앞뒤 글에서 처음 칠한 곳의 글 (검색어를 다시 풀지 않는다)
pub fn hit_word(h: &SearchHit) -> Option<String> {
    let m = h.matches.iter().min_by_key(|m| m.start)?;
    let w: String = h.snippet.chars().skip(m.start).take(m.end.saturating_sub(m.start)).collect();
    (!w.trim().is_empty()).then_some(w)
}


/// 유닉스 밀리초 → 이 컴퓨터 시간대의 `MM-DD HH:MM` (`porchr search`와 같은 모양)
pub fn local_time(ms: u64) -> String {
    let secs = (ms / 1000) as libc::time_t;
    // SAFETY: localtime_r은 넘긴 tm에만 쓴다
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        return "??-?? ??:??".into();
    }
    format!("{:02}-{:02} {:02}:{:02}", tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use porchr_proto::rpc::SearchSpan;

    #[test]
    fn best_occurrence_follows_the_snippet_context() {
        let hit = |snippet: &str, start, end| SearchHit { snippet: snippet.into(), matches: vec![SearchSpan { start, end }], ..seq_hit("s", 1) };
        let text = "지시: for f in *.txt; do printf '%s' \\\"$f\\\"\n✓ Bash for f in *.txt; do printf '%s' \"$f\"; done\n$ for f in *.txt; do printf '%s' \"$f\"; done";
        let occ: Vec<(usize, usize)> = text.match_indices("printf").map(|(s, w)| (s, s + w.len())).collect();
        assert_eq!(occ.len(), 3);
        // 코어의 앞뒤 글: "…" + 찾은 말 앞 20글자부터
        let snippet = "… for f in *.txt; do printf '%s' \"$f\"; done";
        let start = snippet.chars().position(|c| c == 'p').unwrap();
        assert_eq!(best_occurrence(text, &occ, &hit(snippet, start, start + 6)), Some(1), "뒤 글까지 맞는 곳 (지시 글의 \\\" 가 아니라)");
        assert_eq!(best_occurrence(text, &occ, &hit("printf", 0, 6)), Some(0), "앞뒤 글이 없으면 앞의 것");
        assert_eq!(best_occurrence(text, &[], &hit("printf", 0, 6)), None);
        // 빈칸 갈래·줄바꿈은 하나로, 대소문자는 접어서
        let text = "가 Word 나\n다  word\n  라";
        let occ = vec![(text.find("Word").unwrap(), text.find("Word").unwrap() + 4), (text.find("word").unwrap(), text.find("word").unwrap() + 4)];
        assert_eq!(best_occurrence(text, &occ, &hit("…나 다 WORD 라", 5, 9)), Some(1));
    }
}
