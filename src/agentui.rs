//! 에이전트가 이 화면에 청하는 것 (porchr#53): 코어 알림 `ui.requested`(MCP 도구 `ui_view`·`ui_open`) → 답 `ui.respond`.
//!
//! - 지금 탭에 청한 세션이 보일 때만 따른다 (`canvas.written`과 같은 규칙, [`UiState::sees_session`])
//! - 읽기: 탭마다 window와 그 buffer, 배치. 번호는 엔진의 window 번호다 (탭을 통틀어 하나뿐이고 다시 쓰지 않는다)
//! - 열기: 캔버스나 세션을 청한 세션의 window 옆에 나눠서, 맨 끝 새 탭에, 다른 window에. **포커스·지금 탭·지금 window·입력창이 보내는 세션은
//!   바꾸지 않는다**: 에이전트의 일로 사용자가 치던 글이 다른 세션으로 가지 않게. 이미 보이면 다시 열지 않는다
//! - 닫기·빼기·옮기기는 없다 (사용자가 연 것을 없앨 수 있다)

use crate::splits::{canvas_name, Buf, Split, Tab};
use crate::state::UiState;
use crate::wins::WinName;
use porchr_proto::{
    UiAnswer, UiAnswerStatus, UiBufferKind, UiLayout, UiOpen, UiPlace, UiRefusal, UiRequestKind, UiRequested, UiScreen, UiSplit, UiTab, UiWindow,
};
use std::path::Path;

impl UiState {
    /// 에이전트의 화면 청 하나를 따르고 답을 만든다
    pub fn ui_requested(&mut self, r: &UiRequested) -> UiAnswer {
        if r.kind == UiRequestKind::Unknown {
            return UiAnswer::new(UiAnswerStatus::Unsupported);
        }
        // 고리가 오래 막혔다가(코어의 다른 답을 기다렸다 등) 늦게 봤다: 에이전트는 이미 답이 없었다고 들었으니 그 뒤에 화면을 바꾸지 않는다
        if r.expires_ts.is_some_and(|t| now_ms() > t) {
            return UiAnswer::refused(UiRefusal::Expired);
        }
        if !self.sees_session(&r.session_id) {
            return UiAnswer::new(UiAnswerStatus::NotShown);
        }
        match (r.kind, &r.open) {
            (UiRequestKind::View, _) => UiAnswer { screen: Some(self.ui_screen()), ..UiAnswer::new(UiAnswerStatus::Done) },
            (UiRequestKind::Open, Some(o)) => self.ui_open(&r.session_id, o).unwrap_or_else(UiAnswer::refused),
            _ => UiAnswer::refused(UiRefusal::BadOpen),
        }
    }

    fn ui_screen(&self) -> UiScreen {
        let dirs = self.canvas_dirs();
        let tabs = self.tabs.all(&self.tab).enumerate().map(|(i, t)| {
            let current = i == self.tabs.at;
            let cur = if current { self.cur_win() } else { t.cur };
            let (shown, lead) = (t.shown(), t.session_win());
            let window = |id: u32| {
                let buf = &t.win(id)?.buf;
                let base = UiWindow { window: id, current: id == cur, input: lead == Some(id), hidden: !shown.contains(&id), shows: UiBufferKind::Welcome, session_id: None, name: None, path: None };
                Some(match buf {
                    Buf::Session(s) => UiWindow { shows: UiBufferKind::Session, session_id: Some(s.clone()), name: Some(self.session_label(s)), ..base },
                    Buf::Canvas(p) => UiWindow { shows: UiBufferKind::Canvas, name: Some(canvas_title(p, &dirs)), path: Some(p.to_string_lossy().into_owned()), ..base },
                    Buf::Welcome => base,
                    Buf::Start => UiWindow { shows: UiBufferKind::Start, ..base },
                })
            };
            UiTab { tab: i as u32 + 1, current, windows: t.order().into_iter().filter_map(window).collect(), layout: layout(&t.root) }
        });
        UiScreen { tabs: tabs.collect() }
    }

    fn session_label(&self, id: &str) -> String {
        self.sessions.get(id).map(crate::sessions::label).unwrap_or_else(|| crate::sessions::short(id))
    }

    fn ui_open(&mut self, asker: &str, o: &UiOpen) -> Result<UiAnswer, UiRefusal> {
        let buf = match (&o.canvas, &o.session_id) {
            (Some(c), None) => Buf::Canvas(self.canvas_target(Path::new(c)).map_err(|_| UiRefusal::NotACanvas)?),
            (None, Some(s)) if self.sessions.get(s).is_some_and(|i| !i.deleting) => Buf::Session(s.clone()),
            (None, Some(_)) => return Err(UiRefusal::NoSuchSession),
            _ => return Err(UiRefusal::BadOpen),
        };
        if let Some(a) = self.already_open(&buf, o.place) {
            if let Buf::Canvas(p) = &buf {
                self.canvas.reload(p);
            }
            return Ok(a);
        }
        let opened = |window: u32, tab: usize| UiAnswer { window: Some(window), tab: Some(tab as u32), ..UiAnswer::new(UiAnswerStatus::Done) };
        let here = self.tab_index();
        // 세션을 여는데 대화를 보이는 window가 없으면 그 window가 lead가 되어 입력창이 그리로 간다
        let input_moves = |t: &Tab| t.lead().is_none() && matches!(&buf, Buf::Session(s) if *s != t.session);
        let place = match o.place {
            UiPlace::Right => crate::bufwin::Where::Right,
            UiPlace::Below => crate::bufwin::Where::Below,
            UiPlace::Left => crate::bufwin::Where::Left,
            UiPlace::Above => crate::bufwin::Where::Above,
            UiPlace::Tab => {
                let t = match &buf {
                    Buf::Session(s) => self.tab.sibling(s),
                    b => {
                        let mut t = self.tab.sibling("");
                        let w = t.cur;
                        t.show(w, b.clone());
                        t
                    }
                };
                let (w, n) = (t.cur, self.tabs.push(t));
                // 보이지 않는 곳에 열었으니 알린다 (나눈 window는 보인다)
                let name = match &buf {
                    Buf::Session(s) => self.session_label(s),
                    Buf::Canvas(p) => canvas_title(p, &self.canvas_dirs()),
                    _ => String::new(),
                };
                self.notify(t!("tabs.agent_opened", name = name, tab = n));
                return Ok(opened(w, n));
            }
            UiPlace::Window => {
                let id = o.window.ok_or(UiRefusal::BadOpen)?;
                if self.tab.win(id).is_none() {
                    return Err(UiRefusal::NoSuchWindow);
                }
                if id == self.cur_win() || self.tab.lead() == Some(id) {
                    return Err(UiRefusal::CurrentWindow);
                }
                if input_moves(&self.tab) {
                    return Err(UiRefusal::InputWouldMove);
                }
                self.put_buf(id, buf);
                return Ok(opened(id, here));
            }
            UiPlace::Unknown => return Err(UiRefusal::BadOpen),
        };
        if input_moves(&self.tab) {
            return Err(UiRefusal::InputWouldMove);
        }
        let (dir, before) = place.split_dir().ok_or(UiRefusal::BadOpen)?;
        // 나눌 window: 지금 window가 청한 세션을 보이면 그것, 아니면 그 세션을 보이는 첫 window (없으면 지금 window: 입력창만 그 세션이다)
        let shows = |id: &u32| self.tab.win(*id).is_some_and(|w| w.buf.session() == Some(asker));
        let cur = self.cur_win();
        let base = Some(cur).filter(shows).or_else(|| self.tab.order().into_iter().find(shows)).unwrap_or(cur);
        self.tab.pin_lead();
        let id = self.tab.split_at(base, dir, buf, before).ok_or(UiRefusal::BadOpen)?;
        Ok(opened(id, here))
    }

    /// 이미 열려 있으면 그 window: 지금 탭에서 찾고, 새 탭에 열 청이면 다른 탭에서도 (같은 것을 보이는 탭을 또 만들지 않는다)
    fn already_open(&self, b: &Buf, place: UiPlace) -> Option<UiAnswer> {
        let find = |t: &Tab| t.order().into_iter().find(|id| t.win(*id).is_some_and(|w| w.buf == *b));
        let answer = |t: &Tab, i: usize, id: u32| UiAnswer {
            window: Some(id),
            tab: Some(i as u32 + 1),
            hidden: !t.shown().contains(&id),
            ..UiAnswer::new(UiAnswerStatus::AlreadyShown)
        };
        if let Some(id) = find(&self.tab) {
            return Some(answer(&self.tab, self.tabs.at, id));
        }
        if place != UiPlace::Tab {
            return None;
        }
        self.tabs.all(&self.tab).enumerate().find_map(|(i, t)| find(t).map(|id| answer(t, i, id)))
    }

    /// 지금 window도 lead도 아닌 window의 buffer를 바꾼다: 포커스·입력창·지금 세션은 그대로
    fn put_buf(&mut self, id: u32, b: Buf) {
        // 그 window가 마지막으로 포커스가 있던 canvas면 그 본문 버퍼가 `body`에 있다: 대화 창 것을 되찾고 바꾼다
        if self.body_win == canvas_name(id) {
            self.use_body(WinName::TRANSCRIPT);
        }
        self.tab.pin_lead();
        self.tab.put(id, b);
        if self.tab.win(id).is_some_and(|w| !matches!(w.buf, Buf::Canvas(_))) {
            self.canvas.forget_win(id);
        }
        self.forget_views();
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// 캔버스 이름: 캔버스 폴더 아래 경로에서 `.md`를 뺀 것 (코어가 알리는 이름과 같다). 폴더를 모르면 파일 이름
fn canvas_title(p: &Path, dirs: &[std::path::PathBuf]) -> String {
    match dirs.iter().find_map(|d| p.strip_prefix(d).ok()) {
        Some(rel) => rel.with_extension("").to_string_lossy().into_owned(),
        None => crate::canvas::label(p),
    }
}

fn layout(s: &Split) -> UiLayout {
    match s {
        Split::Leaf(id) => UiLayout { window: Some(*id), split: None, parts: vec![] },
        Split::Node(dir, kids) => {
            let split = if *dir == crate::layout::Dir::Row { UiSplit::Row } else { UiSplit::Column };
            UiLayout { window: None, split: Some(split), parts: kids.iter().map(|(k, _)| layout(k)).collect() }
        }
    }
}

#[cfg(test)]
#[path = "agentui_tests.rs"]
mod tests;
