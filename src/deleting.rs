//! 지우는 중인 세션 묶음 (porchr#25). 확인 창 하나에서 고른 세션을 지우는 일 하나가 묶음 하나다.
//!
//! 코어는 `session.delete`를 받으면 지우는 중으로 표시하고 바로 답한다. 다 지운 세션은 `sessions.removed`, 못 지운 세션은
//! `sessions.delete_failed`로 온다. 묶음은 보낸 지우기의 답이 다 오고 받은 세션이 다 끝났을 때 알림 하나를 낸다 (몇 개를 지웠나·
//! 휴지통 자리·못 지운 것). 코어의 알림과 답은 차례가 정해지지 않는다 (빨리 지운 세션이나 바로 실패한 세션은 알림이 답보다 먼저 온다.
//! 옛 코어는 다 지운 뒤에 답해서 늘 그렇다): 묶음은 지울 줄 아는 세션(고른 것과 같이 지울 sub)의 알림을 답이 오기 전에도 적어 두었다가
//! 답을 받을 때 센다. 적어 둔 것도 없고 목록에도 없는 세션은 지운 것으로 센다.

use std::collections::{HashMap, HashSet};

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
    /// 지울 줄 아는 세션 (보낸 것과 같이 지울 sub): 답이 오기 전에 온 알림을 적어 둔다
    expected: HashSet<String>,
    /// 답보다 먼저 온 `sessions.removed` (옮긴 곳)·`sessions.delete_failed` ("<이름>: <까닭>")
    early_removed: HashMap<String, Option<String>>,
    early_failed: HashMap<String, String>,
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
    /// 답을 받지 못했다 (코어와 끊겼다): 코어가 받았을 수 있다. 목록에 있으면 기다리고, 다시 붙을 때 [`DeleteBatches::reconcile`]이 가른다
    Unknown { session_id: String },
}

#[derive(Debug, Default)]
pub struct DeleteBatches {
    next: u64,
    batches: Vec<Batch>,
}

impl DeleteBatches {
    /// 묶음을 연다: 보낼 지우기 수, 지울 줄 아는 세션. 돌려주는 값은 묶음 번호
    pub fn start(&mut self, asking: usize, expected: impl IntoIterator<Item = String>) -> u64 {
        self.next += 1;
        self.batches.push(Batch { id: self.next, asking, expected: expected.into_iter().collect(), ..Batch::default() });
        self.next
    }

    /// 지우기 답이 다 왔다. `listed`: 그 세션이 지금 목록에 있나 (옛 코어는 답 전에 지웠다)
    pub fn answered(&mut self, id: u64, answers: Vec<Answer>, listed: impl Fn(&str) -> bool) -> Option<Outcome> {
        let at = self.batches.iter().position(|b| b.id == id)?;
        let b = &mut self.batches[at];
        // 보낸 지우기의 답은 한 번에 다 온다
        b.asking = 0;
        for a in answers {
            match a {
                Answer::Accepted { sessions } => {
                    for (sid, trash) in sessions {
                        if let Some(moved) = b.early_removed.remove(&sid) {
                            b.done += 1;
                            b.set_trash(moved.as_deref().unwrap_or(&trash));
                        } else if let Some(m) = b.early_failed.remove(&sid) {
                            b.errors.push(m);
                        } else if listed(&sid) {
                            b.pending.insert(sid);
                        } else {
                            b.done += 1;
                            b.set_trash(&trash);
                        }
                    }
                }
                Answer::Refused { label, message } => b.errors.push(format!("{label}: {message}")),
                Answer::Unknown { session_id } => {
                    if let Some(moved) = b.early_removed.remove(&session_id) {
                        b.done += 1;
                        if let Some(t) = moved {
                            b.set_trash(&t);
                        }
                    } else if let Some(m) = b.early_failed.remove(&session_id) {
                        b.errors.push(m);
                    } else if listed(&session_id) {
                        b.pending.insert(session_id);
                    } else {
                        b.done += 1;
                    }
                }
            }
        }
        self.finish(at)
    }

    /// 세션이 지워졌다 (`sessions.removed`)
    pub fn removed(&mut self, session_id: &str, trash: Option<&str>) -> Option<Outcome> {
        // 받은 묶음이 먼저 (같은 세션을 뒤 묶음도 지울 줄 알 수 있다: 답 전에 적어 두는 것은 받은 묶음이 없을 때만)
        let Some(at) = self.batches.iter().position(|b| b.pending.contains(session_id)) else {
            if let Some(b) = self.early(session_id) {
                b.early_removed.insert(session_id.to_string(), trash.map(String::from));
            }
            return None;
        };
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
        let Some(at) = self.batches.iter().position(|b| b.pending.contains(session_id)) else {
            let Some(b) = self.early(session_id) else { return Err(()) };
            b.early_failed.insert(session_id.to_string(), format!("{label}: {message}"));
            return Ok(None);
        };
        let b = &mut self.batches[at];
        b.pending.remove(session_id);
        b.errors.push(format!("{label}: {message}"));
        Ok(self.finish(at))
    }

    /// 세션 목록을 다시 받았다 (다시 붙었다). `look`: 그 세션이 목록에 있으면 (지우는 중인가, 보이는 이름). 기다리던 세션이 목록에 없으면
    /// 끊긴 동안 지워진 것이고, 있는데 지우는 중이 아니면 끊긴 동안 못 지운 것이다 (그 `delete_failed`는 받지 못했다: 까닭은 `missed`)
    pub fn reconcile(&mut self, look: impl Fn(&str) -> Option<(bool, String)>, missed: &str) -> Vec<Outcome> {
        for b in &mut self.batches {
            let ids: Vec<String> = b.pending.iter().cloned().collect();
            for s in ids {
                match look(&s) {
                    None => {
                        b.pending.remove(&s);
                        b.done += 1;
                    }
                    Some((false, label)) => {
                        b.pending.remove(&s);
                        b.errors.push(format!("{label}: {missed}"));
                    }
                    Some((true, _)) => {}
                }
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

    /// 답을 기다리는 묶음 가운데 이 세션을 지울 줄 아는 것 (답보다 먼저 온 알림을 적어 둔다)
    fn early(&mut self, session_id: &str) -> Option<&mut Batch> {
        self.batches.iter_mut().find(|b| b.asking > 0 && b.expected.contains(session_id) && !b.pending.contains(session_id))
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
        let b = d.start(2, ["m".to_string(), "s".to_string(), "x".to_string()]);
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
        let b = d.start(1, ["m".to_string()]);
        assert_eq!(d.removed("m", Some("/st/trash/m-17")), None, "답이 오기 전: 적어 둔다");
        let o = d.answered(b, vec![acc(&["m"])], |_| false).unwrap();
        assert_eq!(o, Outcome { done: 1, trash: Some("/st/trash".into()), errors: vec![] });
        // 같이 지운 sub처럼 묶음이 몰랐던 세션도: 목록에 없으면 지운 것
        let b = d.start(1, ["n".to_string()]);
        assert_eq!(d.answered(b, vec![acc(&["n", "n-sub"])], |id| id == "n"), None, "n은 아직 지우는 중");
        let o = d.removed("n", Some("/st/trash/n")).unwrap();
        assert_eq!(o.done, 2, "목록에 없던 n-sub는 지운 것으로 셌다: {o:?}");
    }

    #[test]
    fn a_failure_before_the_answer_is_not_lost() {
        // 바로 실패한 세션: 코어의 delete_failed가 답보다 먼저 온다 (차례가 정해지지 않는다). 묶음이 끝나지 않고 남으면 알림이 없다
        let mut d = DeleteBatches::default();
        let b = d.start(2, ["a".to_string(), "b".to_string()]);
        assert_eq!(d.failed("a", "첫째", "휴지통으로 옮기지 못했다"), Ok(None), "적어 둔다 (따로 알리지 않는다)");
        assert_eq!(d.removed("b", Some("/st/trash/b")), None);
        let o = d.answered(b, vec![acc(&["a"]), acc(&["b"])], |_| true).expect("둘 다 이미 끝났다");
        assert_eq!(o, Outcome { done: 1, trash: Some("/st/trash".into()), errors: vec!["첫째: 휴지통으로 옮기지 못했다".into()] });
    }

    #[test]
    fn refusals_and_failures_are_reported_with_the_rest() {
        let mut d = DeleteBatches::default();
        let b = d.start(2, ["m".to_string(), "x".to_string()]);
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
        let b = d.start(1, ["a".to_string()]);
        let o = d.answered(b, vec![Answer::Refused { label: "a".into(), message: "옛 코어".into() }], |_| true).unwrap();
        assert_eq!(o.errors.len(), 1);
    }

    #[test]
    fn reconnect_counts_sessions_that_vanished_meanwhile() {
        let mut d = DeleteBatches::default();
        let b = d.start(1, ["m".to_string(), "s".to_string(), "t".to_string()]);
        d.answered(b, vec![acc(&["m", "s", "t"])], |_| true);
        // m은 끊긴 동안 지워졌고, t는 끊긴 동안 못 지웠다(표시가 풀려 목록에 남았다), s는 아직 지우는 중
        let look = |id: &str| match id {
            "s" => Some((true, "s".to_string())),
            "t" => Some((false, "셋째".to_string())),
            _ => None,
        };
        assert!(d.reconcile(look, "까닭을 받지 못했다").is_empty(), "s는 아직 지우는 중");
        let o = d.removed("s", Some("/st/trash/s")).unwrap();
        assert_eq!((o.done, o.errors), (2, vec!["셋째: 까닭을 받지 못했다".to_string()]));
    }

    #[test]
    fn a_session_in_two_batches_ends_the_one_that_got_it() {
        // 앞 묶음 A가 받아 기다리는 세션 x를 뒤 묶음 B도 지울 줄 안다 (답을 기다리는 동안): x의 끝은 A로 간다
        let mut d = DeleteBatches::default();
        let a = d.start(1, ["x".to_string()]);
        d.answered(a, vec![acc(&["x"])], |_| true);
        let b = d.start(1, ["x".to_string(), "y".to_string()]);
        let o = d.removed("x", Some("/st/trash/x")).expect("A가 끝난다");
        assert_eq!(o.done, 1);
        let o = d.answered(b, vec![acc(&["y"])], |_| false).unwrap();
        assert_eq!((o.done, o.errors.len()), (1, 0));
    }

    #[test]
    fn an_unknown_answer_waits_while_listed() {
        // 답을 받지 못했다 (끊겼다): 목록에 있으면 기다리고, 없으면 지운 것
        let mut d = DeleteBatches::default();
        let b = d.start(2, ["a".to_string(), "b".to_string()]);
        let o = d.answered(b, vec![Answer::Unknown { session_id: "a".into() }, Answer::Unknown { session_id: "b".into() }], |id| id == "a");
        assert_eq!(o, None, "a는 목록에 있다");
        let o = d.reconcile(|_| None, "x").pop().unwrap();
        assert_eq!(o.done, 2);
    }
}
