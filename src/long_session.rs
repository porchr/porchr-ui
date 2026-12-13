//! 긴 세션 그리기 (porchr-ui#29): 이벤트 수천 개 세션을 그리는 비용.
//!
//! - [`long_session`]: 공통 이벤트 녹화(fixtures/events)를 이어 붙여 긴 세션을 만든다 (블록 종류가 고루: Markdown·생각·도구·계획·권한 요청·질문·멈춤)
//! - 재기: `cargo test --release long_session_draw_cost -- --ignored --nocapture` (가만히 다시 그리기, 글 조각 하나 뒤 그리기의 한 번 시간)

use crate::model::tests::fixture;
use crate::state::UiState;
use porchr_proto::RawEvent;

/// 녹화 여럿을 `rounds`번 이어 붙인 세션 `id`의 이벤트 (seq는 1부터 빠짐없이)
pub fn long_session(id: &str, rounds: usize) -> Vec<RawEvent> {
    let names = ["multiturn", "markdown", "subagent", "plan", "permission", "question", "interrupt"];
    let sets: Vec<Vec<RawEvent>> = names.iter().map(|n| fixture(n)).collect();
    let mut out = vec![];
    for _ in 0..rounds {
        for set in &sets {
            for ev in set {
                let mut e = ev.clone();
                e.seq = out.len() as u64 + 1;
                e.session_id = id.into();
                out.push(e);
            }
        }
    }
    out
}

/// 긴 세션을 받은 상태 (대화 창 포커스)
pub fn long_state(rounds: usize) -> UiState {
    let mut s = UiState::new("long".into(), "/w".into(), None);
    s.ask_settle = std::time::Duration::ZERO;
    for ev in long_session("long", rounds) {
        s.apply_event(&ev);
    }
    s
}

/// events.jsonl 글로 받은 상태 (세션 id는 "long"으로)
pub fn state_of(jsonl: &str) -> UiState {
    let mut s = UiState::new("long".into(), "/w".into(), None);
    s.ask_settle = std::time::Duration::ZERO;
    for l in jsonl.lines() {
        let mut ev: RawEvent = serde_json::from_str(l).unwrap();
        ev.session_id = "long".into();
        s.apply_event(&ev);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// 한 번 그리는 시간 (ms)
    fn per_draw(s: &mut UiState, t: &mut ratatui::Terminal<ratatui::backend::TestBackend>, n: u32, mut between: impl FnMut(&mut UiState, u32)) -> f64 {
        let start = Instant::now();
        for i in 0..n {
            between(s, i);
            t.draw(|f| crate::view::draw(f, s)).unwrap();
        }
        start.elapsed().as_secs_f64() * 1000.0 / n as f64
    }

    #[test]
    #[ignore = "잰다: cargo test --release long_session_draw_cost -- --ignored --nocapture"]
    fn long_session_draw_cost() {
        // PORCHR_LONG_EVENTS: 재 볼 세션의 events.jsonl (실제 세션 사본, 쉼표로 여럿). 없으면 녹화를 이어 붙인 세션
        let files: Vec<String> = std::env::var("PORCHR_LONG_EVENTS").map(|v| v.split(',').map(String::from).collect()).unwrap_or_default();
        let states: Vec<UiState> = if files.is_empty() {
            [4, 12].into_iter().map(long_state).collect()
        } else {
            files.iter().map(|f| state_of(&std::fs::read_to_string(f).unwrap())).collect()
        };
        for mut s in states {
            let events = s.transcript.last_seq;
            let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(190, 50)).unwrap();
            t.draw(|f| crate::view::draw(f, &mut s)).unwrap();
            let idle = per_draw(&mut s, &mut t, 30, |_, _| {});
            // 흘러 들어오는 글 조각 (마지막 블록이 길어진다)
            let stream = per_draw(&mut s, &mut t, 30, |s, i| {
                let seq = s.transcript.last_seq + 1;
                let ev = crate::model::tests::raw(seq, porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text(&format!("조각 {i} "), Some("stream".into()))));
                s.apply_event(&RawEvent { session_id: "long".into(), ..ev });
            });
            println!("이벤트 {events}개, 블록 {}개: 가만히 {idle:.2}ms, 글 조각 {stream:.2}ms", s.transcript.items.len());
        }
    }
}
