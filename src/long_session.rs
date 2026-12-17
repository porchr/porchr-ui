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
    state_of_events(long_session("long", rounds))
}

/// [`long_session`]에서 판마다 도구 호출 id를 다르게 (같은 id는 앞 블록을 바꿔 둘째 판부터 도구 블록이 생기지 않는다): 도구·작업 과정이
/// 판마다 새로 생기는 세션
pub fn long_session_fresh_tools(id: &str, rounds: usize) -> Vec<RawEvent> {
    let per = long_session(id, 1).len();
    long_session(id, rounds)
        .into_iter()
        .enumerate()
        .map(|(i, mut e)| {
            let r = i / per;
            if r > 0 {
                let p = serde_json::to_string(&e.payload).unwrap().replace("\"toolu_", &format!("\"toolu_r{r}_"));
                e.payload = serde_json::from_str(&p).unwrap();
            }
            e
        })
        .collect()
}

/// 이벤트를 받은 상태
pub fn state_of_events(events: Vec<RawEvent>) -> UiState {
    let mut s = UiState::new("long".into(), "/w".into(), None);
    s.ask_settle = std::time::Duration::ZERO;
    for ev in events {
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

    use crate::model::{Item, ToolItem};
    use crate::view::screen;
    use porchr_proto::{SessionState, ToolCallStatus};

    /// 줄을 만드는 데 쓰는 것이 그대로면 대화 창 줄과 본문 버퍼를 다시 만들지 않는다. 하나라도 바뀌면 다시 (낡은 줄이 남지 않게)
    #[test]
    fn rows_are_reused_until_something_they_show_changes() {
        let mut s = long_state(1);
        s.sessions.set_all(vec![crate::sessions::tests::info("peer-0001", SessionState::Running, 1, 1)]);
        let mut t = ToolItem::new("w1".into(), "기다리기".into());
        t.name = Some("mcp__porchr__session_wait".into());
        t.status = ToolCallStatus::Completed;
        t.raw_input = Some(serde_json::json!({ "session_ids": ["peer-0001"] }));
        t.output = Some("다 끝났다".into());
        s.transcript.items.push(Item::Tool(t));
        let first = screen(&mut s, 100, 30);
        let built = s.body.built();
        assert!(first.contains("도는 중"), "{first}");
        // 바뀐 것이 없다: 키·스크롤·tick 프레임
        assert_eq!(screen(&mut s, 100, 30), first);
        assert_eq!(s.body.built(), built, "바뀐 것이 없으면 본문 버퍼를 다시 만들지 않는다");
        let step = |s: &mut UiState, what: &str, change: &dyn Fn(&mut UiState), w: u16| -> String {
            let before = s.body.built();
            change(s);
            let scr = screen(s, w, 30);
            assert_ne!(s.body.built(), before, "{what}: 다시 만든다");
            scr
        };
        // 세션 목록이 바뀌었다 (조율 도구 블록의 세션 줄)
        let scr = step(&mut s, "세션 목록", &|s| s.sessions.set_all(vec![crate::sessions::tests::info("peer-0001", SessionState::Idle, 1, 2)]), 100);
        assert!(scr.contains("쉼") && !scr.contains("도는 중"), "{scr}");
        // 블록을 폈다 (블록을 고칠 수 있게 꺼냄)
        let scr = step(&mut s, "블록 펴기", &|s| {
            if let Some(Item::Tool(t)) = s.transcript.items.last_mut() {
                t.collapsed = false;
            }
        }, 100);
        assert!(scr.contains("다 끝났다"), "{scr}");
        // 새 이벤트
        let scr = step(&mut s, "새 이벤트", &|s| {
            let seq = s.transcript.last_seq + 1;
            let ev = crate::model::tests::raw(seq, porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text("새로 온 글", Some("new".into()))));
            s.apply_event(&RawEvent { session_id: "long".into(), ..ev });
        }, 100);
        assert!(scr.contains("새로 온 글"), "{scr}");
        // 폭
        step(&mut s, "폭", &|_| {}, 90);
        // 작업 과정 숨김
        let scr = step(&mut s, "작업 과정 숨김", &|s| s.hide_work = true, 90);
        assert!(!scr.contains("다 끝났다"), "{scr}");
        // 테마·이름표 (색이 바뀐다)
        let red = crate::theme::HlDef { link: None, style: ratatui::style::Style::new().fg(ratatui::style::Color::Red) };
        step(&mut s, "테마", &|_| crate::theme::plugin_set("Info", red.clone(), false).unwrap(), 90);
        crate::theme::reset_plugin_hls();
    }

    /// 대화 창 폭이 바뀌어도 커서는 같은 글에, 창 안에서 같은 줄에 남는다 (porchr-ui#30: 전에는 보이는 곳을 화면 줄 번호로 지켜, 다시 감은 뒤 다른
    /// 글을 보였다)
    #[test]
    fn width_change_keeps_the_cursor_text_and_its_row_in_the_window() {
        use crate::keymap::WinName;
        let mut s = long_state(2);
        s.vi_normal = true;
        s.set_focus(WinName::TRANSCRIPT);
        screen(&mut s, 100, 30);
        let r = s.body.last_row() - 80;
        s.body.goto_row(r, true);
        s.body_follow = false;
        s.wins.view_mut(WinName::TRANSCRIPT).top = r - 10;
        screen(&mut s, 100, 30);
        let at = |s: &UiState| {
            let top = s.wins.view(WinName::TRANSCRIPT).top;
            let p = s.body.cursor();
            (s.body.anchor_of(p), s.body.row_of(p) as isize - top as isize)
        };
        let (anchor, row) = at(&s);
        assert_eq!(row, 10, "커서는 창 안 11째 줄");
        for w in [70, 130, 100] {
            screen(&mut s, w, 30);
            let (a, r) = at(&s);
            assert_eq!(a, anchor, "폭 {w}: 커서는 같은 글");
            assert_eq!(r, row, "폭 {w}: 창 안에서 같은 줄");
        }
    }

    /// 폭과 높이가 같이 바뀌어도(터미널 크기) 커서가 창 안이었나는 그때 창 높이로 본다 (porchr-ui#40: 새 높이로 보아, 창 밑에 있던 커서가 큰
    /// 창 안으로 친 줄에 들어 맨 위 글이 바뀌었다)
    #[test]
    fn terminal_resize_judges_the_cursor_by_the_old_height() {
        use crate::keymap::WinName;
        let mut s = long_state(2);
        s.vi_normal = true;
        s.set_focus(WinName::TRANSCRIPT);
        screen(&mut s, 100, 30);
        let h = s.wins.view(WinName::TRANSCRIPT).height;
        let r = s.body.last_row() - 80;
        s.body.goto_row(r, true);
        s.body_follow = false;
        // 커서는 창 밑 5줄 (입력창에 포커스를 두고 바퀴로 올려 본 곳)
        s.set_focus(WinName::INPUT);
        s.wins.view_mut(WinName::TRANSCRIPT).top = r - h - 5;
        screen(&mut s, 100, 30);
        let top_text = |s: &UiState| s.body.anchor_of(s.body.rows[s.wins.view(WinName::TRANSCRIPT).top].start);
        assert!(s.body.row_of(s.body.cursor()) >= s.wins.view(WinName::TRANSCRIPT).top + h, "커서는 창 밖");
        let before = top_text(&s);
        screen(&mut s, 36, 60);
        assert!(s.wins.view(WinName::TRANSCRIPT).height > h + 5, "새 창은 커서 줄까지 든다");
        assert_eq!(top_text(&s), before, "커서가 창 밖이었다: 맨 위 글을 지킨다");
    }

    /// 세션을 바꿨다 돌아오면 떠날 때의 자리 (porchr-ui#31): 위로 올라가 있었으면 그 글에(그사이 글이 더 와도), 맨 아래를 따라가고 있었으면
    /// 맨 아래. window마다·세션마다
    #[test]
    fn coming_back_to_a_session_returns_to_where_it_was_left() {
        use crate::keymap::WinName;
        let info = |id: &str| crate::sessions::tests::info(id, SessionState::Idle, 1, 1);
        let mut s = long_state(2);
        s.sessions.set_all(vec![info("long"), info("other")]);
        s.vi_normal = true;
        s.set_focus(WinName::TRANSCRIPT);
        screen(&mut s, 100, 30);
        let r = s.body.last_row() - 80;
        s.body.goto_row(r, true);
        s.body_follow = false;
        s.wins.view_mut(WinName::TRANSCRIPT).top = r - 10;
        screen(&mut s, 100, 30);
        let at = |s: &UiState| {
            let top = s.wins.view(WinName::TRANSCRIPT).top;
            (s.body.anchor_of(s.body.cursor()), s.body.anchor_of(s.body.rows[top].start))
        };
        let left = at(&s);
        // 다른 세션으로 갔다가 (새 상태) 돌아온다: 처음부터 다시 받는다 (그사이 글이 하나 더 왔다)
        let mut o = s.for_session(&info("other"));
        screen(&mut o, 100, 30);
        let mut back = o.for_session(&info("long"));
        let mut evs = long_session("long", 2);
        let more = crate::model::tests::raw(evs.len() as u64 + 1, porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text("그사이 온 글", Some("more".into()))));
        evs.push(RawEvent { session_id: "long".into(), ..more });
        back.replay_seq = evs.len() as u64;
        back.vi_normal = true;
        back.set_focus(WinName::TRANSCRIPT);
        let (head, tail) = evs.split_at(evs.len() / 2);
        for ev in head {
            back.apply_event(ev);
        }
        screen(&mut back, 100, 30);
        for ev in tail {
            back.apply_event(ev);
        }
        screen(&mut back, 100, 30);
        assert_eq!(at(&back), left, "떠날 때의 커서와 맨 위 글");
        assert!(!back.body_follow);
        // 맨 아래를 따라가다 떠났으면 돌아와도 맨 아래
        back.body.goto_row(back.body.last_row(), true);
        back.body_follow = true;
        screen(&mut back, 100, 30);
        let mut o = back.for_session(&info("other"));
        let mut again = o.for_session(&info("long"));
        again.replay_seq = evs.len() as u64;
        for ev in &evs {
            again.apply_event(ev);
        }
        let scr = screen(&mut again, 100, 30);
        assert!(again.body_follow && scr.contains("그사이 온 글"), "{scr}");
    }

    /// 한 번 그리는 시간 (ms)
    fn per_draw(s: &mut UiState, t: &mut ratatui::Terminal<ratatui::backend::TestBackend>, n: u32, mut between: impl FnMut(&mut UiState, u32)) -> f64 {
        let start = Instant::now();
        for i in 0..n {
            between(s, i);
            t.draw(|f| crate::view::draw(f, s)).unwrap();
        }
        start.elapsed().as_secs_f64() * 1000.0 / n as f64
    }

    /// 세션 받기: 이벤트를 받기만 하는 시간 (그리지 않는다). 숨김을 켜고도
    fn receive_cost() {
        for rounds in [12, 50, 200] {
            let events = long_session_fresh_tools("long", rounds);
            for hide in [false, true] {
                let start = Instant::now();
                let mut s = UiState::new("long".into(), "/w".into(), None);
                s.ask_settle = std::time::Duration::ZERO;
                s.hide_work = hide;
                for ev in &events {
                    s.apply_event(ev);
                }
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                println!("세션 받기: 이벤트 {}개, 블록 {}개, 숨김 {hide}: {ms:.1}ms", events.len(), s.transcript.items.len());
            }
        }
    }

    #[test]
    #[ignore = "잰다: cargo test --release long_session_draw_cost -- --ignored --nocapture"]
    fn long_session_draw_cost() {
        receive_cost();
        // PORCHR_LONG_EVENTS: 재 볼 세션의 events.jsonl (실제 세션 사본, 쉼표로 여럿). 없으면 녹화를 이어 붙인 세션
        let files: Vec<String> = std::env::var("PORCHR_LONG_EVENTS").map(|v| v.split(',').map(String::from).collect()).unwrap_or_default();
        let states: Vec<UiState> = if files.is_empty() {
            [4, 12].into_iter().map(long_state).chain([12].map(|r| state_of_events(long_session_fresh_tools("long", r)))).collect()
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
                let ev = crate::model::tests::raw(seq, porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text(format!("조각 {i} "), Some("stream".into()))));
                s.apply_event(&RawEvent { session_id: "long".into(), ..ev });
            });
            println!("이벤트 {events}개, 블록 {}개: 가만히 {idle:.2}ms, 글 조각 {stream:.2}ms", s.transcript.items.len());
            // 작업 과정(porchr#62)을 모두 접은 것과 숨긴 것
            let spans = s.transcript.work_spans();
            for r in &spans {
                let k = s.transcript.block_key(r.start);
                s.transcript.work.set_folded(k, true);
            }
            t.draw(|f| crate::view::draw(f, &mut s)).unwrap();
            let folded = per_draw(&mut s, &mut t, 30, |_, _| {});
            s.hide_work = true;
            t.draw(|f| crate::view::draw(f, &mut s)).unwrap();
            let hidden = per_draw(&mut s, &mut t, 30, |_, _| {});
            let hidden_stream = per_draw(&mut s, &mut t, 30, |s, i| {
                let seq = s.transcript.last_seq + 1;
                let ev = crate::model::tests::raw(seq, porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text(format!("조각 {i} "), Some("stream2".into()))));
                s.apply_event(&RawEvent { session_id: "long".into(), ..ev });
            });
            println!("  작업 과정 {}개: 모두 접고 가만히 {folded:.2}ms, 숨기고 가만히 {hidden:.2}ms, 숨기고 글 조각 {hidden_stream:.2}ms", spans.len());
        }
    }
}
