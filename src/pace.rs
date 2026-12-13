//! 그리기 차례 (porchr-ui#29): 에이전트가 글을 흘리는 동안 코어 알림이 올 때마다 그리지 않고 한 프레임([`FRAME`])에 한 번까지 그린다.
//! 키·마우스·타이머·tick 등 다른 일로 깨면 바로 그린다 (치는 글이 늦지 않게). 미룬 그리기는 앞 그리기에서 한 프레임 뒤에 한다

use std::time::{Duration, Instant};

/// 알림만으로 깬 그리기 사이의 가장 짧은 틈 (초에 30번쯤)
pub const FRAME: Duration = Duration::from_millis(33);

#[derive(Debug, Default)]
pub struct Pacer {
    /// 마지막으로 그린 때
    last: Option<Instant>,
    /// 이번에는 그리지 않고 미룬다
    held: bool,
}

impl Pacer {
    /// 이번 차례에 그리나
    pub fn should_draw(&self) -> bool {
        !self.held
    }

    /// 그렸다
    pub fn drawn(&mut self, now: Instant) {
        self.last = Some(now);
        self.held = false;
    }

    /// 미룬 그리기를 할 때 (미룬 것이 없으면 없다). 깨기를 기다리기 전에 받는다: 그 뒤 [`Pacer::woke`]가 미룸을 푼다
    pub fn due(&self) -> Option<Instant> {
        self.held.then(|| self.last.map(|t| t + FRAME)).flatten()
    }

    /// 무엇으로든 깼다: 다음 차례에 그린다 (알림이면 그 뒤 [`Pacer::note`])
    pub fn woke(&mut self) {
        self.held = false;
    }

    /// 코어 알림으로 깼다: 앞 그리기에서 한 프레임이 지나지 않았으면 미룬다
    pub fn note(&mut self, now: Instant) {
        self.held = self.last.is_some_and(|t| now.saturating_duration_since(t) < FRAME);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 알림이 잇달아 와도 한 프레임에 한 번 그린다. 미룬 그리기는 앞 그리기에서 한 프레임 뒤. 다른 일(키)로 깨면 바로 그린다
    #[test]
    fn notes_draw_at_most_once_a_frame() {
        let t0 = Instant::now();
        let mut p = Pacer::default();
        p.woke();
        p.note(t0);
        assert!(p.should_draw(), "처음은 바로");
        p.drawn(t0);
        // 5ms 뒤 알림: 미룬다, 한 프레임 뒤에 깨어 그린다
        p.woke();
        p.note(t0 + Duration::from_millis(5));
        assert!(!p.should_draw());
        assert_eq!(p.due(), Some(t0 + FRAME));
        // 미룬 동안 또 알림: 그대로 미루고 그리는 때도 그대로
        p.woke();
        p.note(t0 + Duration::from_millis(20));
        assert_eq!((p.should_draw(), p.due()), (false, Some(t0 + FRAME)));
        // 그때가 되어 깼다 (알림이 아닌 깨기): 그린다
        p.woke();
        assert!(p.should_draw());
        p.drawn(t0 + FRAME);
        // 한 프레임이 지난 뒤 온 알림은 바로
        p.woke();
        p.note(t0 + FRAME * 2 + Duration::from_millis(1));
        assert!(p.should_draw());
        // 미룬 동안 키: 바로 그린다
        p.drawn(t0 + FRAME * 3);
        p.woke();
        p.note(t0 + FRAME * 3 + Duration::from_millis(1));
        assert!(!p.should_draw());
        p.woke();
        assert!(p.should_draw() && p.due().is_none());
    }
}
