//! 지우는 중인 세션 묶음 (porchr#25). 확인 창 하나에서 고른 세션을 지우는 일 하나가 묶음 하나다.
//!
//! 코어는 `session.delete`를 받으면 지우는 중으로 표시하고 바로 답한다. 다 지운 세션은 `sessions.removed`, 못 지운 세션은
//! `sessions.delete_failed`로 온다. 묶음은 보낸 지우기의 답이 다 오고 받은 세션이 다 끝났을 때 알림 하나를 낸다 (몇 개를 지웠나·
//! 휴지통 자리·못 지운 것). 옛 코어는 다 지운 뒤에 답한다: 그때는 `sessions.removed`가 답보다 먼저 와서, 답을 받을 때 목록에 이미 없는
//! 세션은 지운 것으로 센다.

use std::collections::HashSet;

/// 끝난 묶음의 알림 거리
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// 지운 세션 수
    pub done: usize,
    /// 휴지통 폴더 (옮긴 곳의 부모)
    pub trash: Option<String>,
    /// 못 지운 것 ("<이름>: <까닭>")
    pub errors: Vec<String>,
}

#[derive(Debug, Default)]
struct Batch {
    id: u64,
    /// 답을 기다리는 지우기 수
    asking: usize,
    /// 코어가 받았고 아직 끝나지 않은 세션
    pending: HashSet<String>,
    done: usize,
    trash: Option<String>,
    errors: Vec<String>,
}

impl Batch {
    fn finished(&self) -> bool {
        self.asking == 0 && self.pending.is_empty()
    }

    fn outcome(&self) -> Outcome {
        Outcome { done: self.done, trash: self.trash.clone(), errors: self.errors.clone() }
    }

    fn set_trash(&mut self, path: &str) {
        if let Some(p) = std::path::Path::new(path).parent() {
            self.trash = Some(p.display().to_string());
        }
    }
}

/// 받은 지우기 하나의 답 (`session.delete`)
pub enum Answer {
    /// 코어가 받았다: 지우는 중인 세션(지울 main과 같이 지울 sub), 옮길 곳
    Accepted { sessions: Vec<(String, String)> },
    /// 코어가 받지 않았다: 보이는 이름과 까닭
    Refused { label: String, message: String },
}

#[derive(Debug, Default)]
pub struct DeleteBatches {
    next: u64,
    batches: Vec<Batch>,
}

impl DeleteBatches {
    /// 묶음을 연다: 보낼 지우기 수. 돌려주는 값은 묶음 번호
    pub fn start(&mut self, asking: usize) -> u64 {
        self.next += 1;
        self.batches.push(Batch { id: self.next, asking, ..Batch::default() });
        self.next
    }

    /// 지우기 답이 다 왔다. `listed`: 그 세션이 지금 목록에 있나 (옛 코어는 답 전에 지웠다)
    pub fn answered(&mut self, id: u64, answers: Vec<Answer>, listed: impl Fn(&str) -> bool) -> Option<Outcome> {
        let at = self.batches.iter().position(|b| b.id == id)?;
        let b = &mut self.batches[at];
        b.asking = b.asking.saturating_sub(answers.len().max(1));
        for a in answers {
            match a {
                Answer::Accepted { sessions } => {
                    for (sid, trash) in sessions {
                        if listed(&sid) {
                            b.pending.insert(sid);
                        } else {
                            b.done += 1;
                            b.set_trash(&trash);
                        }
                    }
                }
                Answer::Refused { label, message } => b.errors.push(format!("{label}: {message}")),
            }
        }
        self.finish(at)
    }

    /// 세션이 지워졌다 (`sessions.removed`)
    pub fn removed(&mut self, session_id: &str, trash: Option<&str>) -> Option<Outcome> {
        let at = self.batches.iter().position(|b| b.pending.contains(session_id))?;
        let b = &mut self.batches[at];
        b.pending.remove(session_id);
        b.done += 1;
        if let Some(t) = trash {
            b.set_trash(t);
        }
        self.finish(at)
    }

    /// 지우지 못했다 (`sessions.delete_failed`). 묶음에 없는 세션이면 `Err(())`: 부르는 쪽이 따로 알린다
    pub fn failed(&mut self, session_id: &str, label: &str, message: &str) -> Result<Option<Outcome>, ()> {
        let Some(at) = self.batches.iter().position(|b| b.pending.contains(session_id)) else { return Err(()) };
        let b = &mut self.batches[at];
        b.pending.remove(session_id);
        b.errors.push(format!("{label}: {message}"));
        Ok(self.finish(at))
    }

    /// 세션 목록을 다시 받았다 (다시 붙었다): 기다리던 세션이 목록에 없으면 끊긴 동안 지워진 것이다
    pub fn reconcile(&mut self, listed: impl Fn(&str) -> bool) -> Vec<Outcome> {
        for b in &mut self.batches {
            let gone: Vec<String> = b.pending.iter().filter(|s| !listed(s)).cloned().collect();
            for s in gone {
                b.pending.remove(&s);
                b.done += 1;
            }
        }
        let mut out = vec![];
        self.batches.retain(|b| {
            if b.finished() {
                out.push(b.outcome());
                false
            } else {
                true
            }
        });
        out
    }

    /// 이 세션을 기다리는 묶음이 있나
    #[cfg(test)]
    pub fn waiting_for(&self, session_id: &str) -> bool {
        self.batches.iter().any(|b| b.pending.contains(session_id))
    }

    fn finish(&mut self, at: usize) -> Option<Outcome> {
        if !self.batches[at].finished() {
            return None;
        }
        Some(self.batches.remove(at).outcome())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acc(ids: &[&str]) -> Answer {
        Answer::Accepted { sessions: ids.iter().map(|i| (i.to_string(), format!("/st/trash/{i}"))).collect() }
    }

    #[test]
    fn a_batch_ends_when_every_accepted_session_is_removed() {
        let mut d = DeleteBatches::default();
        let b = d.start(2);
        assert_eq!(d.answered(b, vec![acc(&["m", "s"]), acc(&["x"])], |_| true), None, "받기만 했다");
        assert!(d.waiting_for("s"));
        assert_eq!(d.removed("m", Some("/st/trash/m")), None);
        assert_eq!(d.removed("x", Some("/st/trash/x")), None);
        let o = d.removed("s", Some("/st/trash/s-1795")).unwrap();
        assert_eq!(o, Outcome { done: 3, trash: Some("/st/trash".into()), errors: vec![] });
        assert!(!d.waiting_for("s"), "끝난 묶음은 없어진다");
        assert_eq!(d.removed("s", None), None, "두 번 와도 그만");
    }

    #[test]
    fn removals_before_the_answer_count_as_done() {
        // 옛 코어: 다 지운 뒤에 답한다 (sessions.removed가 먼저 온다)
        let mut d = DeleteBatches::default();
        let b = d.start(1);
        assert_eq!(d.removed("m", Some("/st/trash/m")), None, "아직 묶음이 모르는 세션");
        let o = d.answered(b, vec![acc(&["m"])], |_| false).unwrap();
        assert_eq!(o, Outcome { done: 1, trash: Some("/st/trash".into()), errors: vec![] });
    }

    #[test]
    fn refusals_and_failures_are_reported_with_the_rest() {
        let mut d = DeleteBatches::default();
        let b = d.start(2);
        let refused = Answer::Refused { label: "둘째".into(), message: "지우는 중이다".into() };
        assert_eq!(d.answered(b, vec![acc(&["m"]), refused], |_| true), None);
        let o = d.failed("m", "첫째", "휴지통으로 옮기지 못했다").unwrap().unwrap();
        assert_eq!(o.done, 0);
        assert_eq!(o.errors, vec!["둘째: 지우는 중이다".to_string(), "첫째: 휴지통으로 옮기지 못했다".to_string()]);
        assert_eq!(d.failed("zz", "다른", "x"), Err(()), "묶음 밖의 실패는 부르는 쪽이 알린다");
    }

    #[test]
    fn all_refused_ends_at_once() {
        let mut d = DeleteBatches::default();
        let b = d.start(1);
        let o = d.answered(b, vec![Answer::Refused { label: "a".into(), message: "옛 코어".into() }], |_| true).unwrap();
        assert_eq!(o.errors.len(), 1);
    }

    #[test]
    fn reconnect_counts_sessions_that_vanished_meanwhile() {
        let mut d = DeleteBatches::default();
        let b = d.start(1);
        d.answered(b, vec![acc(&["m", "s"])], |_| true);
        assert!(d.reconcile(|id| id == "s").is_empty(), "s는 아직 지우는 중");
        let o = d.removed("s", Some("/st/trash/s")).unwrap();
        assert_eq!(o.done, 2);
    }
}
