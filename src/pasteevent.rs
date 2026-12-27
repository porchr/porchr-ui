//! Cmd+V로 클립보드 그림 붙이기: kitty clipboard protocol의 붙여넣기 이벤트 (OSC 5522, mode 5522).
//! 명세: <https://sw.kovidgoyal.net/kitty/clipboard/>
//!
//! - **길:** porchr-ui가 mode 5522를 켜면(`CSI ? 5522 h`) 터미널(Ghostty 1.4.0, kitty)은 Cmd+V 때 글을 바로 보내지 않고 클립보드의 MIME
//!   목록과 일회 암호를 보낸다 (붙여넣기 이벤트: `OSC 5522 ; type=read:status=OK:pw=…`, 목록 DATA, DONE). porchr-ui가 그 암호로 읽기
//!   (`OSC 5522 ; type=read:id=…:name=…:pw=… ; <base64 MIME 목록>`)를 보내면 터미널은 그 형식의 바이트를 4096바이트 조각(조각마다 base64)으로
//!   보낸다. 모드를 모르는 터미널은 무시하고 지금처럼 글을 보낸다 (bracketed paste). 끌어 놓은 파일은 붙여넣기가 아니라서 늘 글로 온다
//! - **무엇을 읽나** ([`choose`]): 복사한 파일(`text/uri-list`, Finder)이면 그것과 `text/plain`, 글(`text/plain`)이 있으면 글 (표 계산기 칸처럼
//!   글과 그 그림이 같이 있으면 글, 지금 Cmd+V와 같다), 글 없이 그림만 있으면(화면 갈무리) PNG > JPEG > GIF > WebP 하나. TIFF뿐이면 읽지 않고
//!   알린다 (코어와 Claude가 받지 않는 형식이다. 클립보드 그림 키는 macOS가 PNG로 바꿔 읽는다). 그림은 입력창에만 붙인다
//! - **일회 암호:** 터미널이 이벤트마다 만들고 읽기 한 번에 쓰인다 (사용자가 붙여 넣었으니 터미널이 확인을 묻지 않는다). 명세대로 이름(`name`)이
//!   같이 있어야 암호로 본다: 없으면 Ghostty는 `clipboard-read = ask`(기본)에서 확인 창을 띄운다. 그래서 읽을 형식을 한 번에 묻는다
//! - **받기:** crossterm은 OSC를 읽지 못해 `ESC ]`를 Alt+`]`로, 나머지를 글자 키로 낸다. tmux도 바깥 터미널이 보낸 이 바이트를 키로 읽어 패인에
//!   키로 다시 보낸다 (M-] 5 5 2 2 …). 그래서 키 읽는 스레드가 키 이벤트에서 OSC 5522 묶음을 다시 맞추고([`Assembler`]) 읽는다([`Receiver`]).
//!   읽기 경계에서 ESC가 혼자 떨어지면 crossterm은 Esc 키를 낸다: 묶음 안에서는 Esc 다음 글자와 ESC 하나로 맞추고, 전송 중 묶음 사이에 혼자 온
//!   Esc는 다음 키까지 잡아 둔다 (그 Esc가 입력창을 NORMAL로 바꾸지 않게)
//! - **글:** 터미널 붙여넣기 글과 같은 길로 간다 (찾기 줄·답 창·플러그인 글 받는 줄·입력창). 터미널이 붙여 넣는 글에서 빈칸으로 바꾸는 바이트(NUL·BS·
//!   ESC·DEL과 셸 제어 글자, xterm·Ghostty와 같다)는 여기서도 빈칸으로
//! - **tmux 안:** 모드는 바깥 터미널 창 하나에 걸린다: 켜 둔 동안 같은 창의 다른 tmux 패인(셸·nvim)에서 친 Cmd+V도 이벤트가 되어 그 패인에
//!   글자로 들어간다. 그래서 tmux `focus-events`가 켜져 있을 때만, porchr-ui 패인에 포커스가 있는 동안만 켠다 (tmux가 패인에 보내는 포커스 알림).
//!   `focus-events`가 꺼져 있으면(tmux 기본) 패인·창을 바꿔도 알림이 없어 켜지 않는다 (그때는 클립보드 그림 키로). 모드와 읽기는 passthrough로
//!   바깥 터미널에 보낸다 (`allow-passthrough`). 포커스를 잃었을 때 passthrough가 닿지 않는 클라이언트(떼어 낸 클라이언트, 다른 세션으로 옮긴
//!   클라이언트, `allow-passthrough on`에서 다른 창으로 옮긴 클라이언트: tmux는 그 클라이언트에 보내지 않는다)에는 그 클라이언트의 tty에 바로
//!   끄기를 쓴다. 포커스가 옆 porchr-ui 패인으로 옮을 때 두 패인의 끄기·켜기 차례가 바뀌어도 되게, 켠 뒤 잠깐 있다 한 번 더 켠다

use crate::graphics::b64;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// 모드 켜기·끄기
pub const MODE_ON: &str = "\x1b[?5522h";
pub const MODE_OFF: &str = "\x1b[?5522l";
/// 읽기에 싣는 이름 (명세: 이름 없는 암호는 암호가 아니다. 터미널이 확인 창에 보인다)
const NAME: &str = "porchr";
/// 묶음 하나의 글 한도 (Ghostty 묶음은 메타 + 4096바이트의 base64라 6KB쯤)
const MAX_PACKET: usize = 64 * 1024;
/// 받는 바이트 한도: 그림 하나의 한도 (코어와 같다)
pub const MAX_BYTES: usize = porchr_proto::rpc::PROMPT_IMAGE_MAX_BYTES;
/// 전송 중이면 혼자 온 Esc·묶음 앞머리를 이만큼까지 잡아 둔다
const HOLD_BUSY: Duration = Duration::from_millis(500);
/// 묶음이 끝나고 이만큼 안에 혼자 온 Esc는 다음 묶음의 앞일 수 있다
const AFTER_PACKET: Duration = Duration::from_millis(300);
/// 혼자 온 Esc를 넘긴 뒤 이만큼 안에 `]`가 오면 묶음의 시작 (Esc는 이미 넘겼다)
const AFTER_ESC: Duration = Duration::from_millis(100);
/// 묶음 안에서 이만큼 아무것도 오지 않으면 깨진 묶음 (터미널은 묶음을 한 번에 쓴다)
const PACKET_STALL: Duration = Duration::from_secs(1);
/// 깨진 묶음의 남은 글자를 이만큼까지 버린다 (그 묶음의 끝·다음 묶음이 오면 그때 그친다)
const DISCARD_MAX: Duration = Duration::from_secs(3);
/// 전송(이벤트·읽기 답)이 이만큼 묶음 없이 멈추면 끝난 것으로 본다
const TX_STALL: Duration = Duration::from_secs(3);
/// 진행 알림 사이
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

// ---------------------------------------------------------------- 키 → 묶음

/// 키 이벤트 하나가 나타내는 바이트
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok {
    /// 글자 하나 (ASCII 보이는 글자)
    Char(u8),
    /// 혼자 온 ESC (crossterm Esc 키)
    Esc,
    /// ESC + 글자 (crossterm Alt+글자)
    EscChar(u8),
    /// BEL (crossterm Ctrl+G): 묶음 끝의 다른 모양
    Bel,
}

fn tok(ev: &Event) -> Option<Tok> {
    let Event::Key(KeyEvent { code, modifiers, kind, .. }) = ev else { return None };
    if *kind == KeyEventKind::Release {
        return None;
    }
    let m = *modifiers - KeyModifiers::SHIFT;
    match code {
        KeyCode::Esc if m.is_empty() => Some(Tok::Esc),
        KeyCode::Char(c) if c.is_ascii() && !c.is_ascii_control() => {
            let b = *c as u8;
            if m.is_empty() {
                Some(Tok::Char(b))
            } else if m == KeyModifiers::ALT {
                Some(Tok::EscChar(b))
            } else if m == KeyModifiers::CONTROL && b == b'g' {
                Some(Tok::Bel)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// [`Assembler`]가 낸 것
#[derive(Debug, PartialEq)]
pub enum Fed {
    /// 묶음이 아닌 터미널 이벤트 (그대로 UI로)
    Event(Event),
    /// OSC 5522 묶음 하나의 글 (`5522;` 뒤부터 끝 앞까지)
    Packet(String),
    /// 묶음 하나가 깨져 버렸다 (그 전송은 믿을 수 없다)
    Broken,
}

#[derive(Debug, Default, PartialEq)]
enum St {
    #[default]
    Idle,
    /// 혼자 온 Esc를 잡아 두었다 (전송 중)
    HeldEsc,
    /// `ESC ]` 뒤: 앞머리 `5522;`를 맞추는 중
    Prefix(String),
    /// 묶음 안 (`skip`이면 깨지거나 너무 긴 묶음: 끝이나 다음 묶음까지 남은 글자를 버린다)
    Packet,
}

/// 키 이벤트에서 OSC 5522 묶음을 다시 맞춘다 (키 읽는 스레드). 묶음이 아닌 이벤트는 받은 차례 그대로 낸다
#[derive(Default)]
pub struct Assembler {
    st: St,
    body: String,
    /// 묶음 안: 앞 키가 혼자 온 ESC였다 (다음 글자와 ESC 하나로)
    esc: bool,
    /// 깨지거나 너무 긴 묶음의 남은 글자를 버리는 중 (`since`부터 [`DISCARD_MAX`]까지)
    skip: bool,
    /// 잡아 둔 이벤트 (묶음인지 아직 모른다)
    held: Vec<Event>,
    /// 잡기·묶음을 시작한 때
    since: Option<Instant>,
    /// 마지막으로 이벤트를 받은 때
    last: Option<Instant>,
    /// 마지막 묶음이 끝난 때
    last_packet: Option<Instant>,
    /// 혼자 온 Esc를 넘긴 때
    esc_passed: Option<Instant>,
}

fn within(t: Option<Instant>, now: Instant, d: Duration) -> bool {
    t.is_some_and(|t| now.saturating_duration_since(t) <= d)
}

impl Assembler {
    /// 이벤트 하나. `busy` = 전송이 열려 있다 ([`Receiver::busy`])
    pub fn feed(&mut self, ev: Event, now: Instant, busy: bool) -> Vec<Fed> {
        self.last = Some(now);
        let mut out = vec![];
        self.step(ev, now, busy, &mut out);
        out
    }

    fn step(&mut self, ev: Event, now: Instant, busy: bool, out: &mut Vec<Fed>) {
        let t = tok(&ev);
        match std::mem::take(&mut self.st) {
            St::Idle => match t {
                Some(Tok::EscChar(b']')) => self.start_prefix(ev, now),
                Some(Tok::Char(b']')) if busy || within(self.esc_passed, now, AFTER_ESC) => self.start_prefix(ev, now),
                Some(Tok::Esc) if busy || within(self.last_packet, now, AFTER_PACKET) => {
                    self.held = vec![ev];
                    self.since = Some(now);
                    self.st = St::HeldEsc;
                }
                Some(Tok::Esc) => {
                    self.esc_passed = Some(now);
                    out.push(Fed::Event(ev));
                }
                _ => out.push(Fed::Event(ev)),
            },
            St::HeldEsc => match t {
                Some(Tok::Char(b']')) => {
                    self.held.push(ev);
                    self.st = St::Prefix(String::new());
                }
                _ => {
                    self.flush(out);
                    self.step(ev, now, busy, out);
                }
            },
            St::Prefix(mut p) => match t {
                Some(Tok::Char(c)) => {
                    p.push(c as char);
                    self.held.push(ev);
                    if p == "5522;" {
                        self.held.clear();
                        self.reset_packet();
                        self.since = Some(now);
                        self.st = St::Packet;
                    } else if "5522;".starts_with(&p) {
                        self.st = St::Prefix(p);
                    } else {
                        self.flush(out);
                    }
                }
                _ => {
                    self.flush(out);
                    self.step(ev, now, busy, out);
                }
            },
            St::Packet => {
                // 깨진 묶음을 버린 지 오래면 그친다: 그 뒤 글자는 사용자가 친 것일 수 있다
                if self.skip && !within(self.since, now, DISCARD_MAX) {
                    self.reset_packet();
                    return self.step(ev, now, busy, out);
                }
                self.packet_step(ev, t, now, out)
            }
        }
    }

    fn packet_step(&mut self, ev: Event, t: Option<Tok>, now: Instant, out: &mut Vec<Fed>) {
        match t {
            Some(Tok::Char(c)) if self.esc => {
                self.esc = false;
                match c {
                    b'\\' => self.finish(now, out),
                    // 끝 없이 다음 묶음: 앞 것은 버린다
                    b']' => {
                        self.broke(now, out);
                        self.start_prefix(ev, now);
                    }
                    // 묶음 안에 ESC + 다른 글자는 없다: 깨진 묶음의 남은 글자는 버린다 (키로 새지 않게)
                    _ => self.broke(now, out),
                }
            }
            Some(Tok::Char(c)) => {
                if !self.skip {
                    self.body.push(c as char);
                    if self.body.len() > MAX_PACKET {
                        self.broke(now, out);
                    }
                }
                self.st = St::Packet;
            }
            Some(Tok::EscChar(b'\\')) | Some(Tok::Bel) => self.finish(now, out),
            Some(Tok::EscChar(b']')) => {
                self.broke(now, out);
                self.start_prefix(ev, now);
            }
            Some(Tok::Esc) => {
                self.esc = true;
                self.st = St::Packet;
            }
            // 묶음 사이에 끼어든 키가 아닌 이벤트(포커스·크기·마우스)는 그대로 넘기고 묶음을 이어 간다
            None if !matches!(ev, Event::Key(_)) => {
                out.push(Fed::Event(ev));
                self.st = St::Packet;
            }
            // 묶음 안에 올 수 없는 키: 그 키는 넘기고, 깨진 묶음의 남은 글자는 버린다
            _ => {
                out.push(Fed::Event(ev));
                self.broke(now, out);
            }
        }
    }

    /// 지금 묶음이 깨졌다: 남은 글자를 그 끝이나 다음 묶음까지 버리고([`DISCARD_MAX`]까지), 받는 쪽에 알린다 (한 번)
    fn broke(&mut self, now: Instant, out: &mut Vec<Fed>) {
        // 이미 버리는 중이면 버리기를 늘리지 않는다 (그 뒤 친 키마다 3초씩 늘어 글자 키가 사라지지 않게)
        if !self.skip {
            out.push(Fed::Broken);
            self.since = Some(now);
        }
        self.body = String::new();
        self.esc = false;
        self.skip = true;
        self.st = St::Packet;
    }

    fn reset_packet(&mut self) {
        self.body.clear();
        self.esc = false;
        self.skip = false;
        self.st = St::Idle;
    }

    fn start_prefix(&mut self, ev: Event, now: Instant) {
        self.reset_packet();
        self.held = vec![ev];
        self.since = Some(now);
        self.st = St::Prefix(String::new());
    }

    fn finish(&mut self, now: Instant, out: &mut Vec<Fed>) {
        let body = std::mem::take(&mut self.body);
        let skipped = self.skip;
        self.reset_packet();
        self.last_packet = Some(now);
        if !skipped {
            out.push(Fed::Packet(body));
        }
    }

    fn flush(&mut self, out: &mut Vec<Fed>) {
        out.extend(self.held.drain(..).map(Fed::Event));
        self.st = St::Idle;
    }

    /// 키가 잠깐(키 읽기 한 번) 오지 않았다: 잡아 둔 것을 넘기고, 멈춘 묶음은 깨진 것으로 (전송 중이면 남은 글자가 늦게 와도 버린다)
    pub fn idle(&mut self, now: Instant, busy: bool) -> Vec<Fed> {
        let mut out = vec![];
        let held_long = |s: &Self| !busy || !within(s.since, now, HOLD_BUSY);
        match &self.st {
            St::HeldEsc | St::Prefix(_) if held_long(self) => self.flush(&mut out),
            St::Packet if self.skip && !within(self.since, now, DISCARD_MAX) => self.reset_packet(),
            // 전송이 열리기 전의 묶음(붙여넣기 이벤트의 첫 묶음: 암호가 든다)도 남은 글자가 늦게 오면 버린다
            St::Packet if !self.skip && !within(self.last, now, PACKET_STALL) => self.broke(now, &mut out),
            _ => {}
        }
        out
    }

    /// 잡아 둔 것이 있나 (시험)
    #[cfg(test)]
    fn holding(&self) -> bool {
        self.st != St::Idle
    }
}

// ---------------------------------------------------------------- 묶음 → 메시지

/// 묶음 하나 (`5522;` 뒤): 메타(`key=value`를 `:`로)와 payload(base64)
#[derive(Debug, Default, PartialEq)]
pub struct Packet {
    pub kind: String,
    pub status: String,
    pub id: String,
    /// 풀어 둔 MIME (`mime=`은 base64)
    pub mime: String,
    /// 일회 암호 (터미널이 보낸 base64 그대로: 읽기에 그대로 싣는다)
    pub pw: Option<String>,
    pub primary: bool,
    pub payload: String,
}

impl Packet {
    pub fn parse(body: &str) -> Option<Self> {
        let (meta, payload) = match body.split_once(';') {
            Some((m, p)) => (m, p),
            None => (body, ""),
        };
        let mut p = Packet { payload: payload.to_string(), ..Default::default() };
        for kv in meta.split(':') {
            let (k, v) = kv.split_once('=')?;
            match k {
                "type" => p.kind = v.to_string(),
                "status" => p.status = v.to_string(),
                "id" => p.id = v.to_string(),
                "mime" => p.mime = String::from_utf8(b64_decode(v)?).ok()?,
                "pw" => p.pw = Some(v.to_string()),
                "loc" => p.primary = v == "primary",
                _ => {}
            }
        }
        (!p.kind.is_empty()).then_some(p)
    }
}

/// 받은 것 (키 읽는 스레드 → UI)
#[derive(Debug, PartialEq)]
pub enum Msg {
    /// 붙여넣기 이벤트: 클립보드에 있는 MIME 목록과 일회 암호
    PasteEvent { pw: String, primary: bool, mimes: Vec<String> },
    /// 읽는 중 (지금까지 받은 바이트)
    Progress { id: String, bytes: usize },
    /// 다 읽었다: MIME마다 바이트 (받은 차례)
    Data { id: String, items: Vec<(String, Vec<u8>)> },
    /// 읽지 못했다
    Failed { id: String, why: Why },
}

#[derive(Debug, PartialEq)]
pub enum Why {
    /// 터미널의 답 (`EPERM`·`ENOSYS`·`EIO` …)
    Status(String),
    /// 한도([`MAX_BYTES`])를 넘었다
    TooLarge,
    /// 깨진 base64·묶음
    Bad,
    /// 답이 끝나지 않고 멈췄다
    Stalled,
}

impl Msg {
    /// 키 기록 한 줄 (일회 암호·내용은 적지 않는다)
    pub fn log_line(&self) -> String {
        match self {
            Msg::PasteEvent { mimes, primary, .. } => format!("paste-event mimes={}{}", mimes.join(","), if *primary { " loc=primary" } else { "" }),
            Msg::Progress { id, bytes } => format!("clip-progress id={id} bytes={bytes}"),
            Msg::Data { id, items } => {
                let sizes: Vec<String> = items.iter().map(|(m, b)| format!("{m}={}", b.len())).collect();
                format!("clip-data id={id} {}", sizes.join(" "))
            }
            Msg::Failed { id, why } => format!("clip-failed id={id} {why:?}"),
        }
    }
}

struct EventTx {
    pw: String,
    primary: bool,
    mimes: Vec<String>,
}

struct ReadTx {
    id: String,
    items: Vec<(String, Vec<u8>)>,
    /// MIME마다 base64 이어 풀기 (조각 경계가 4글자 묶음 가운데여도 되게)
    dec: Vec<B64>,
    total: usize,
    too_large: bool,
    bad: bool,
    progress_at: Instant,
}

/// 묶음을 읽어 메시지로 (키 읽는 스레드)
#[derive(Default)]
pub struct Receiver {
    event: Option<EventTx>,
    read: Option<ReadTx>,
    /// 마지막 묶음을 받은 때
    last: Option<Instant>,
}

impl Receiver {
    /// 전송이 열려 있나 (이벤트·읽기 답의 OK 뒤 DONE 앞, 묶음이 [`TX_STALL`] 안에 왔다)
    pub fn busy(&self, now: Instant) -> bool {
        (self.event.is_some() || self.read.is_some()) && within(self.last, now, TX_STALL)
    }

    /// 묶음 하나가 깨졌다 ([`Fed::Broken`]): 열린 읽기는 실패로, 이벤트는 버린다
    pub fn broken(&mut self) {
        self.event = None;
        if let Some(r) = self.read.as_mut() {
            r.bad = true;
            r.items.clear();
        }
    }

    /// 키가 잠깐 오지 않았다: 멈춘 전송을 닫는다 (읽기면 실패로 알린다)
    pub fn idle(&mut self, now: Instant) -> Option<Msg> {
        if within(self.last, now, TX_STALL) {
            return None;
        }
        self.event = None;
        self.read.take().map(|r| Msg::Failed { id: r.id, why: Why::Stalled })
    }

    pub fn packet(&mut self, body: &str, now: Instant) -> Option<Msg> {
        self.last = Some(now);
        let Some(p) = Packet::parse(body) else {
            // 열린 읽기 안의 깨진 묶음: 조각이 빠진 그림을 붙이지 않게
            self.broken();
            return None;
        };
        if p.kind != "read" {
            return None;
        }
        // 붙여넣기 이벤트는 암호가 있고 id가 없다 (읽기 답은 읽기의 id를 싣는다: 답에 암호를 되돌려 싣는 터미널이어도 가른다)
        if let (Some(pw), true) = (p.pw.clone(), p.id.is_empty()) {
            return match p.status.as_str() {
                "OK" => {
                    self.event = Some(EventTx { pw, primary: p.primary, mimes: vec![] });
                    None
                }
                "DATA" if p.mime == "." => {
                    if let Some(e) = self.event.as_mut() {
                        let list = b64_decode(&p.payload).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
                        e.mimes.extend(list.split_whitespace().map(str::to_string));
                    }
                    None
                }
                "DONE" => self.event.take().map(|e| Msg::PasteEvent { pw: e.pw, primary: e.primary, mimes: e.mimes }),
                _ => None,
            };
        }
        match p.status.as_str() {
            "OK" => {
                self.read = Some(ReadTx { id: p.id, items: vec![], dec: vec![], total: 0, too_large: false, bad: false, progress_at: now });
                None
            }
            "DATA" => {
                let r = self.read.as_mut()?;
                if r.too_large || r.bad {
                    return None;
                }
                let i = match r.items.iter().position(|(m, _)| *m == p.mime) {
                    Some(i) => i,
                    None => {
                        r.items.push((p.mime.clone(), vec![]));
                        r.dec.push(B64::default());
                        r.items.len() - 1
                    }
                };
                let before = r.items[i].1.len();
                if r.dec[i].feed(&p.payload, &mut r.items[i].1).is_err() {
                    r.bad = true;
                    r.items.clear();
                    return None;
                }
                r.total += r.items[i].1.len() - before;
                if r.total > MAX_BYTES {
                    r.too_large = true;
                    r.items.clear();
                    return None;
                }
                if now.saturating_duration_since(r.progress_at) >= PROGRESS_EVERY {
                    r.progress_at = now;
                    return Some(Msg::Progress { id: r.id.clone(), bytes: r.total });
                }
                None
            }
            "DONE" => {
                let r = self.read.take()?;
                let why = if r.too_large {
                    Some(Why::TooLarge)
                } else if r.bad || r.dec.iter().any(|d| d.n != 0) {
                    Some(Why::Bad)
                } else {
                    None
                };
                Some(match why {
                    Some(why) => Msg::Failed { id: r.id, why },
                    None => Msg::Data { id: r.id, items: r.items },
                })
            }
            // 오류 답은 OK 없이 한 묶음으로 온다
            s => {
                let id = self.read.take().map(|r| r.id).unwrap_or(p.id);
                Some(Msg::Failed { id, why: Why::Status(s.to_string()) })
            }
        }
    }
}

// ---------------------------------------------------------------- base64

fn sextet(c: u8) -> Option<u32> {
    Some(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    } as u32)
}

/// base64 이어 풀기: 4글자 묶음마다 3바이트, `=`로 끝난 묶음 뒤에는 새로 시작한다 (Ghostty는 조각마다 따로 인코딩해 조각 끝마다 `=`)
#[derive(Default)]
struct B64 {
    acc: u32,
    n: u8,
    pad: u8,
}

impl B64 {
    fn feed(&mut self, s: &str, out: &mut Vec<u8>) -> Result<(), ()> {
        for c in s.bytes() {
            if c == b'=' {
                if self.n < 2 {
                    return Err(());
                }
                self.pad += 1;
                self.acc <<= 6;
                self.n += 1;
            } else {
                if self.pad > 0 {
                    return Err(());
                }
                self.acc = (self.acc << 6) | sextet(c).ok_or(())?;
                self.n += 1;
            }
            if self.n == 4 {
                let b = [(self.acc >> 16) as u8, (self.acc >> 8) as u8, self.acc as u8];
                out.extend_from_slice(&b[..3 - self.pad as usize]);
                *self = Self::default();
            }
        }
        Ok(())
    }
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = vec![];
    let mut d = B64::default();
    d.feed(s, &mut out).ok()?;
    (d.n == 0).then_some(out)
}

// ---------------------------------------------------------------- 무엇을 읽나

/// 받을 그림 형식 (코어·Claude가 받는 것, 좋아하는 차례)
const IMAGE_MIMES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// 붙여넣기 이벤트에서 무엇을 읽나
#[derive(Debug, PartialEq)]
pub enum Choice {
    /// 이 형식들을 한 번에 읽는다
    Read(Want, Vec<&'static str>),
    /// 그림만 있는데 그림을 받을 곳(입력창)이 아니다
    NoImageTarget,
    /// 그림이 TIFF뿐이다
    TiffOnly,
    /// 붙일 것이 없다
    Nothing,
}

/// 읽은 것을 어떻게 붙이나
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// 글 (`text/plain`)
    Text,
    /// 복사한 파일들 (`text/uri-list`, 그림 파일이 아니면 `text/plain` 글)
    Files,
    /// 그림 하나
    Image(&'static str),
}

fn is_text(m: &str) -> bool {
    let m = m.to_ascii_lowercase();
    m == "text/plain" || m.starts_with("text/plain;") || matches!(m.as_str(), "utf8_string" | "text" | "string")
}

/// MIME 목록 → 읽을 것. `image_ok` = 그림을 받을 곳(입력창)에 있다
pub fn choose(mimes: &[String], image_ok: bool) -> Choice {
    let has = |m: &str| mimes.iter().any(|x| x.eq_ignore_ascii_case(m));
    if has("text/uri-list") {
        return Choice::Read(Want::Files, vec!["text/uri-list", "text/plain"]);
    }
    if mimes.iter().any(|m| is_text(m)) {
        return Choice::Read(Want::Text, vec!["text/plain"]);
    }
    if let Some(m) = IMAGE_MIMES.iter().find(|m| has(m)) {
        return if image_ok { Choice::Read(Want::Image(m), vec![m]) } else { Choice::NoImageTarget };
    }
    if has("image/tiff") {
        return if image_ok { Choice::TiffOnly } else { Choice::NoImageTarget };
    }
    Choice::Nothing
}

/// 읽기 요청 (`pw`는 이벤트가 보낸 base64 그대로)
pub fn read_request(id: &str, pw: &str, primary: bool, mimes: &[&str]) -> String {
    let loc = if primary { ":loc=primary" } else { "" };
    format!("\x1b]5522;type=read:id={id}:name={}:pw={pw}{loc};{}\x1b\\", b64(NAME.as_bytes()), b64(mimes.join(" ").as_bytes()))
}

/// `text/uri-list`(RFC 2483) → 파일 경로들. 주석(`#`)·빈 줄은 건너뛴다. 파일 주소가 아닌 줄이 있으면 None
pub fn uri_list_files(data: &[u8]) -> Option<Vec<PathBuf>> {
    let s = std::str::from_utf8(data).ok()?;
    let files: Option<Vec<PathBuf>> = s.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(crate::attach::uri_path).collect();
    files.filter(|f| !f.is_empty())
}

/// 터미널이 붙여 넣는 글에서 빈칸으로 바꾸는 바이트 (xterm, Ghostty 1.4.0 `input/paste.zig`)
const STRIP: [u8; 16] = [0x00, 0x08, 0x05, 0x04, 0x1B, 0x7F, 0x03, 0x1C, 0x15, 0x1A, 0x11, 0x13, 0x17, 0x16, 0x12, 0x0F];

/// 읽은 글 바이트 → 붙일 글 (터미널 붙여넣기와 같게)
pub fn paste_text(data: &[u8]) -> String {
    String::from_utf8_lossy(data).chars().map(|c| if c.is_ascii() && STRIP.contains(&(c as u8)) { ' ' } else { c }).collect()
}

// ---------------------------------------------------------------- 모드 켜고 끄기

/// tmux 안 이 패인 (`display -p`)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaneInfo {
    pub focus_events: bool,
    /// `allow-passthrough`: off·on·all
    pub passthrough: String,
    pub session: String,
    pub window: String,
    /// 지금 포커스가 있다고 볼 수 있나 (그 창의 활성 패인, 세션의 지금 창, 붙은 클라이언트가 있다)
    pub active: bool,
}

/// tmux 클라이언트 하나 (`list-clients`)
#[derive(Clone, Debug, PartialEq)]
pub struct Client {
    pub tty: String,
    pub session: String,
    pub window: String,
}

/// tmux에 묻고 클라이언트 tty에 쓰는 것 (시험은 흉내)
pub trait Tmux {
    fn pane(&self) -> Option<PaneInfo>;
    fn clients(&self) -> Vec<Client>;
    fn write_tty(&self, tty: &str, bytes: &[u8]);
}

/// 사용자 tmux 서버에는 읽기만 하고, 클라이언트 tty에는 끄기 하나만 쓴다
pub struct RealTmux;

/// 클라이언트 tty에 바로 쓴다: 막히지 않게, 그 tty를 제어 터미널로 잡지 않게. tmux가 그 tty에 나눠 쓰는 이스케이프 사이에 끼면 드물게
/// 화면 한 곳이 깨질 수 있다 (tmux가 다시 그리면 사라진다): passthrough가 닿지 않을 때만 쓴다
pub fn write_tty(tty: &str, bytes: &[u8]) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY).open(tty) {
        let _ = f.write_all(bytes);
    }
}

/// 신호(SIGHUP·SIGTERM)를 받는 쪽이 UI 고리를 거치지 않고 모드를 끄는 손잡이 (UI 고리가 막혀 있어도)
#[derive(Clone, Default)]
pub struct OffHandle(std::sync::Arc<std::sync::Mutex<OffState>>);

#[derive(Default)]
struct OffState {
    on: bool,
    tmux: bool,
    ttys: Vec<String>,
}

impl OffHandle {
    /// 켜져 있으면 끈다: tmux 안이면 켠 클라이언트 tty에 바로 (패인이 닫혀 passthrough는 가지 않는다), 밖이면 stdout으로
    pub fn off_now(&self) {
        let Ok(mut st) = self.0.lock() else { return };
        if !st.on {
            return;
        }
        st.on = false;
        if st.tmux {
            for tty in std::mem::take(&mut st.ttys) {
                write_tty(&tty, MODE_OFF.as_bytes());
            }
        } else {
            use std::io::Write;
            let mut out = std::io::stdout();
            let _ = out.write_all(MODE_OFF.as_bytes());
            let _ = out.flush();
        }
    }

    fn set(&self, on: bool, ttys: &[String]) {
        if let Ok(mut st) = self.0.lock() {
            st.on = on;
            st.ttys = ttys.to_vec();
        }
    }
}

const PANE_FORMAT: &str = "#{focus-events}\t#{allow-passthrough}\t#{session_id}\t#{window_id}\t#{pane_active}\t#{window_active}\t#{session_attached}";

pub fn parse_pane(v: &str) -> Option<PaneInfo> {
    let f: Vec<&str> = v.trim_end_matches(['\n', '\r']).split('\t').collect();
    if f.len() < 7 {
        return None;
    }
    let on = |s: &str| matches!(s.trim(), "1" | "on");
    Some(PaneInfo {
        focus_events: on(f[0]),
        passthrough: match f[1].trim() {
            "1" | "on" => "on",
            "2" | "all" => "all",
            _ => "off",
        }
        .into(),
        session: f[2].into(),
        window: f[3].into(),
        active: on(f[4]) && on(f[5]) && f[6].trim().parse::<u32>().unwrap_or(0) > 0,
    })
}

pub fn parse_clients(v: &str) -> Vec<Client> {
    v.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 3 && !f[0].is_empty()).then(|| Client { tty: f[0].into(), session: f[1].into(), window: f[2].into() })
        })
        .collect()
}

fn tmux_out(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("tmux").args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

impl Tmux for RealTmux {
    fn pane(&self) -> Option<PaneInfo> {
        let pane = std::env::var("TMUX_PANE").unwrap_or_default();
        let mut args = vec!["display", "-p"];
        if !pane.is_empty() {
            args.extend(["-t", pane.as_str()]);
        }
        args.push(PANE_FORMAT);
        parse_pane(&tmux_out(&args)?)
    }

    fn clients(&self) -> Vec<Client> {
        tmux_out(&["list-clients", "-F", "#{client_tty}\t#{session_id}\t#{window_id}"]).map(|v| parse_clients(&v)).unwrap_or_default()
    }

    fn write_tty(&self, tty: &str, bytes: &[u8]) {
        write_tty(tty, bytes);
    }
}

/// passthrough가 그 클라이언트에 닿나 (tmux 3.5a: `all`이면 그 창이 든 세션의 클라이언트, `on`이면 그 창을 보는 클라이언트)
fn reachable(c: &Client, p: &PaneInfo) -> bool {
    match p.passthrough.as_str() {
        "all" => c.session == p.session,
        "on" => c.session == p.session && c.window == p.window,
        _ => false,
    }
}

/// 진행 중인 읽기
#[derive(Debug)]
pub struct Pending {
    pub id: String,
    pub want: Want,
    /// 붙여넣기 이벤트를 받을 때의 세션 (그 세션일 때만 붙인다)
    pub session_id: String,
    /// 선택 영역 붙여넣기 (`loc=primary`)
    pub primary: bool,
    pub started: Instant,
    /// 마지막으로 무언가 받은 때
    pub activity: Instant,
    pub noticed: Option<Instant>,
}

/// 붙여넣기 이벤트 모드와 읽기 (UI 스레드)
pub struct PasteEvents {
    /// 쓴다: tmux 밖이면 늘, tmux 안이면 `focus-events`가 켜져 있고 passthrough가 있을 때. 터미널이 클립보드 읽기를 막으면 끈다
    pub usable: bool,
    /// 켤 때 tmux 안에서 쓸 수 있었다: 포커스 알림을 켰다 (`usable`이 뒤에 꺼져도 끌 때까지 그대로)
    focus: bool,
    tmux: Option<Box<dyn Tmux>>,
    on: bool,
    focused: bool,
    suspended: bool,
    reassert: Option<Instant>,
    /// 켤 때 passthrough가 닿은 클라이언트 tty
    enabled_on: Vec<String>,
    next_id: u32,
    /// 진행 중인 읽기 (Cmd+V를 빨리 두 번 쳐도 하나씩)
    pub pending: Vec<Pending>,
    /// 켜짐·켠 tty를 신호 쪽에 알린다
    off: OffHandle,
}

/// 켠 뒤 다시 켜기까지 (옆 porchr-ui 패인의 끄기가 늦게 닿아도 되게)
const REASSERT: Duration = Duration::from_millis(300);
/// 읽기 답을 이만큼 기다린다 (그 뒤 온 답은 버린다)
pub const READ_TIMEOUT: Duration = Duration::from_secs(60);

impl PasteEvents {
    /// tmux 밖이면 `tmux = None`
    pub fn new(tmux: Option<Box<dyn Tmux>>) -> Self {
        let (usable, focused) = match &tmux {
            None => (true, true),
            Some(t) => match t.pane() {
                Some(p) => (p.focus_events && p.passthrough != "off", p.active),
                None => (false, false),
            },
        };
        let focus = usable && tmux.is_some();
        let off = OffHandle::default();
        if let Ok(mut st) = off.0.lock() {
            st.tmux = tmux.is_some();
        }
        Self { usable, focus, tmux, on: false, focused, suspended: false, reassert: None, enabled_on: vec![], next_id: 0, pending: vec![], off }
    }

    /// 신호를 받는 쪽에 줄 손잡이
    pub fn off_handle(&self) -> OffHandle {
        self.off.clone()
    }

    fn sync_off(&self) {
        self.off.set(self.on, &self.enabled_on);
    }

    /// 켤 때: 환경을 보고 고른다
    pub fn detect() -> Self {
        let in_tmux = std::env::var("TMUX").is_ok_and(|v| !v.is_empty());
        Self::new(in_tmux.then(|| Box::new(RealTmux) as Box<dyn Tmux>))
    }

    /// 포커스 알림이 든다 (켤 때 tmux 안에서 쓸 수 있었다)
    pub fn wants_focus(&self) -> bool {
        self.focus
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// tmux 안이면 passthrough로 싼다
    pub fn wrap(&self, seq: &str) -> String {
        if self.tmux.is_some() {
            crate::graphics::wrap_tmux(seq)
        } else {
            seq.to_string()
        }
    }

    /// 패닉 때 쓸 끄기 (쓰지 않으면 빈 글)
    pub fn panic_off(&self) -> String {
        if self.usable {
            self.wrap(MODE_OFF)
        } else {
            String::new()
        }
    }

    fn enable(&mut self) -> String {
        if !self.usable || self.suspended || !self.focused {
            return String::new();
        }
        if let Some(t) = &self.tmux {
            let reached: Vec<String> = match t.pane() {
                Some(p) => t.clients().into_iter().filter(|c| reachable(c, &p)).map(|c| c.tty).collect(),
                None => vec![],
            };
            // passthrough가 터미널 여럿에 닿으면 켜지 않는다: 모드·읽기가 모두에게 가서 다른 터미널이 확인 창을 띄우거나 제 클립보드로
            // 답하고, 한 터미널이 떨어져 나가도 다른 터미널의 포커스가 그대로면 끄기가 오지 않는다
            if reached.len() != 1 {
                return self.disable();
            }
            for tty in reached {
                if !self.enabled_on.contains(&tty) {
                    self.enabled_on.push(tty);
                }
            }
        }
        self.on = true;
        self.sync_off();
        self.wrap(MODE_ON)
    }

    fn disable(&mut self) -> String {
        if !self.on {
            return String::new();
        }
        self.on = false;
        self.reassert = None;
        if let Some(t) = &self.tmux {
            let ttys = std::mem::take(&mut self.enabled_on);
            if !ttys.is_empty() {
                let pane = t.pane();
                let now: Vec<Client> = t.clients();
                for tty in ttys {
                    let still = pane.as_ref().is_some_and(|p| now.iter().any(|c| c.tty == tty && reachable(c, p)));
                    if !still {
                        t.write_tty(&tty, MODE_OFF.as_bytes());
                    }
                }
            }
        }
        self.sync_off();
        self.wrap(MODE_OFF)
    }

    /// 켤 때 (터미널 준비 뒤)
    pub fn start(&mut self) -> String {
        self.enable()
    }

    /// tmux 포커스 알림
    pub fn focus(&mut self, gained: bool, now: Instant) -> String {
        if self.tmux.is_none() || !self.usable {
            return String::new();
        }
        self.focused = gained;
        if gained {
            let s = self.enable();
            if self.on {
                self.reassert = Some(now + REASSERT);
            }
            s
        } else {
            self.disable()
        }
    }

    /// `$EDITOR` 앞·끝날 때
    pub fn suspend(&mut self) -> String {
        let s = self.disable();
        self.suspended = true;
        s
    }

    /// `$EDITOR`에서 돌아왔을 때 (tmux 안이면 포커스를 다시 묻는다: 그동안의 알림은 에디터가 받았다)
    pub fn resume(&mut self) -> String {
        self.suspended = false;
        if let Some(t) = &self.tmux {
            self.focused = t.pane().is_some_and(|p| p.active);
        }
        self.enable()
    }

    /// 터미널이 클립보드 읽기를 막는다: 이 실행 동안 끈다 (그러면 Cmd+V는 다시 글로 온다)
    pub fn give_up(&mut self) -> String {
        let s = self.disable();
        self.usable = false;
        s
    }

    /// 0.5초마다: 다시 켜기
    pub fn tick(&mut self, now: Instant) -> String {
        match self.reassert {
            Some(t) if now >= t && self.on => {
                self.reassert = None;
                self.wrap(MODE_ON)
            }
            _ => String::new(),
        }
    }

    /// 다음 읽기 id (터미널이 답에 그대로 싣는다)
    pub fn next_id(&mut self) -> String {
        self.next_id += 1;
        format!("porchr{}", self.next_id)
    }
}

/// 바이트 수를 사람이 읽게 (진행 알림, 휴지통)
pub fn human_size(n: usize) -> String {
    if n >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", n as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", n.div_ceil(1024))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn key(c: char, m: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(KeyCode::Char(c), m))
    }

    /// 터미널이 보낸 바이트를 crossterm이 내는 키 이벤트로 (ESC + 글자는 Alt+글자, `split`에 든 자리의 ESC는 혼자 온 Esc 키)
    fn keys_of(bytes: &str, split: &[usize]) -> Vec<Event> {
        let b = bytes.as_bytes();
        let mut out = vec![];
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            if c == 0x1b {
                if split.contains(&i) || i + 1 == b.len() {
                    out.push(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
                    i += 1;
                    continue;
                }
                out.push(key(b[i + 1] as char, KeyModifiers::ALT));
                i += 2;
                continue;
            }
            let m = if c.is_ascii_uppercase() { KeyModifiers::SHIFT } else { KeyModifiers::NONE };
            out.push(key(c as char, m));
            i += 1;
        }
        out
    }

    fn pk(meta: &str, payload: Option<&str>) -> String {
        format!("\x1b]5522;{meta}{}\x1b\\", payload.map(|p| format!(";{p}")).unwrap_or_default())
    }

    /// Ghostty 1.4.0의 붙여넣기 이벤트 모양
    fn event_bytes(pw: &str, mimes: &str) -> String {
        let pw = format!(":pw={}", b64(pw.as_bytes()));
        pk(&format!("type=read:status=OK{pw}"), None)
            + &pk(&format!("type=read:status=DATA:mime={}{pw}", b64(b".")), Some(&b64(format!("{mimes}\n").as_bytes())))
            + &pk(&format!("type=read:status=DONE{pw}"), None)
    }

    /// 읽기 답: 4096바이트 조각마다 따로 base64 (Ghostty 1.4.0)
    fn read_bytes(id: &str, items: &[(&str, &[u8])]) -> String {
        let mut s = pk(&format!("type=read:status=OK:id={id}"), None);
        for (m, data) in items {
            for c in data.chunks(4096) {
                s += &pk(&format!("type=read:status=DATA:id={id}:mime={}", b64(m.as_bytes())), Some(&b64(c)));
            }
        }
        s + &pk(&format!("type=read:status=DONE:id={id}"), None)
    }

    /// 키들을 차례로 넣고 (사이에 idle 없이) 낸 것
    fn run(a: &mut Assembler, r: &mut Receiver, evs: Vec<Event>, now: Instant) -> (Vec<Event>, Vec<Msg>) {
        let (mut passed, mut msgs) = (vec![], vec![]);
        for ev in evs {
            for f in a.feed(ev, now, r.busy(now)) {
                match f {
                    Fed::Event(e) => passed.push(e),
                    Fed::Packet(b) => msgs.extend(r.packet(&b, now)),
                    Fed::Broken => r.broken(),
                }
            }
        }
        (passed, msgs)
    }

    #[test]
    fn paste_event_from_keys() {
        let (mut a, mut r) = (Assembler::default(), Receiver::default());
        let now = Instant::now();
        let mut evs = vec![key('x', KeyModifiers::NONE)];
        evs.extend(keys_of(&event_bytes("secret", "image/png image/tiff"), &[]));
        evs.push(key('y', KeyModifiers::NONE));
        let (passed, msgs) = run(&mut a, &mut r, evs, now);
        assert_eq!(passed, vec![key('x', KeyModifiers::NONE), key('y', KeyModifiers::NONE)], "묶음 앞뒤 키는 그대로, 묶음은 하나도 넘기지 않는다");
        assert_eq!(msgs, vec![Msg::PasteEvent { pw: b64(b"secret"), primary: false, mimes: vec!["image/png".into(), "image/tiff".into()] }]);
        assert!(!a.holding() && !r.busy(now));
    }

    #[test]
    fn read_answer_over_several_chunks_and_mimes() {
        let (mut a, mut r) = (Assembler::default(), Receiver::default());
        let now = Instant::now();
        let png: Vec<u8> = (0..10_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (passed, msgs) = run(&mut a, &mut r, keys_of(&read_bytes("porchr1", &[("text/uri-list", b"file:///a.png\r\n"), ("image/png", &png)]), &[]), now);
        assert!(passed.is_empty());
        assert_eq!(msgs, vec![Msg::Data { id: "porchr1".into(), items: vec![("text/uri-list".into(), b"file:///a.png\r\n".to_vec()), ("image/png".into(), png)] }]);
    }

    /// 읽기 경계에서 ESC가 혼자 떨어져도 (crossterm Esc 키 + 글자): 묶음 안의 끝, 묶음 사이의 시작 모두. 그 Esc는 UI로 가지 않는다
    #[test]
    fn split_escapes_inside_and_between_packets() {
        let (mut a, mut r) = (Assembler::default(), Receiver::default());
        let now = Instant::now();
        let data: Vec<u8> = (0..9000u32).map(|i| i as u8).collect();
        let bytes = read_bytes("porchr2", &[("image/png", &data)]);
        let escs: Vec<usize> = bytes.match_indices('\x1b').map(|(i, _)| i).collect();
        // 모든 ESC가 혼자 온다 (첫 묶음의 시작은 빼고: 전송이 열리기 전에는 Alt+]로 온다)
        let (passed, msgs) = run(&mut a, &mut r, keys_of(&bytes, &escs[1..]), now);
        assert!(passed.is_empty(), "혼자 온 Esc도 넘기지 않는다: {passed:?}");
        assert_eq!(msgs, vec![Msg::Data { id: "porchr2".into(), items: vec![("image/png".into(), data)] }]);
    }

    /// 전송이 열리지 않았을 때 혼자 온 Esc는 바로 넘긴다 (Esc 키가 늦지 않게). 바로 뒤에 `]5522;`가 오면 그래도 묶음으로 본다
    #[test]
    fn lone_escape_outside_transfers() {
        let (mut a, mut r) = (Assembler::default(), Receiver::default());
        let now = Instant::now();
        let esc = Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(a.feed(esc.clone(), now, false), vec![Fed::Event(esc.clone())], "Esc는 바로");
        let bytes = event_bytes("p", "text/plain");
        // 이벤트의 첫 ESC가 혼자 떨어졌다: Esc는 이미 넘겼고 `]`부터 묶음
        let evs = keys_of(&bytes[1..], &[]);
        let (passed, msgs) = run(&mut a, &mut r, evs, now + Duration::from_millis(5));
        assert!(passed.is_empty(), "{passed:?}");
        assert_eq!(msgs.len(), 1);
        // 오래 뒤의 `]`는 글자
        let later = now + Duration::from_secs(5);
        assert_eq!(a.feed(key(']', KeyModifiers::NONE), later, false), vec![Fed::Event(key(']', KeyModifiers::NONE))]);
    }

    /// 묶음이 아닌 Alt+] 뒤 글자: 잡아 둔 것을 차례대로 넘긴다. 키가 멈춰도 (idle) 넘긴다
    #[test]
    fn not_a_packet_is_passed_in_order() {
        let mut a = Assembler::default();
        let now = Instant::now();
        let altb = key(']', KeyModifiers::ALT);
        assert!(a.feed(altb.clone(), now, false).is_empty(), "Alt+]는 잠깐 잡는다");
        assert!(a.feed(key('5', KeyModifiers::NONE), now, false).is_empty());
        assert_eq!(
            a.feed(key('a', KeyModifiers::NONE), now, false),
            vec![Fed::Event(altb.clone()), Fed::Event(key('5', KeyModifiers::NONE)), Fed::Event(key('a', KeyModifiers::NONE))]
        );
        assert!(a.feed(altb.clone(), now, false).is_empty());
        assert_eq!(a.idle(now + Duration::from_millis(60), false), vec![Fed::Event(altb.clone())], "키가 멈추면 Alt+]를 넘긴다");
        // 다른 키(Ctrl+C)도 잡은 것 뒤에 차례대로
        assert!(a.feed(altb.clone(), now, false).is_empty());
        let cc = key('c', KeyModifiers::CONTROL);
        assert_eq!(a.feed(cc.clone(), now, false), vec![Fed::Event(altb), Fed::Event(cc)]);
        assert!(!a.holding());
    }

    /// 묶음 안의 마우스·포커스 이벤트는 넘기고 묶음을 이어 간다. 멈춘 묶음은 1초 뒤 버린다
    #[test]
    fn non_key_events_inside_and_stalled_packets() {
        let (mut a, mut r) = (Assembler::default(), Receiver::default());
        let now = Instant::now();
        let bytes = event_bytes("p", "text/plain");
        let mut evs = keys_of(&bytes, &[]);
        evs.insert(10, Event::FocusGained);
        let (passed, msgs) = run(&mut a, &mut r, evs, now);
        assert_eq!(passed, vec![Event::FocusGained]);
        assert_eq!(msgs.len(), 1);
        // 끝 없이 멈춘 묶음
        for e in keys_of("\x1b]5522;type=read:status=OK:pw=cA==", &[]) {
            a.feed(e, now, false);
        }
        assert!(a.holding());
        assert!(a.idle(now + Duration::from_millis(100), false).is_empty());
        assert!(a.holding(), "1초 안에는 기다린다");
        assert_eq!(a.idle(now + Duration::from_secs(2), false), vec![Fed::Broken], "멈춘 묶음은 버리고 받는 쪽에 알린다 (글자는 넘기지 않는다)");
        // 전송이 열리기 전의 묶음(암호가 든 이벤트 첫 묶음)도 남은 글자가 늦게 오면 버린다
        let late = now + Duration::from_millis(2500);
        for e in keys_of("ZW5k\x1b\\", &[]) {
            assert!(a.feed(e, late, false).is_empty(), "늦게 온 남은 글자·끝");
        }
        assert!(!a.holding(), "끝(ESC \\)이 오면 버리기를 그친다");
        // 끝이 오지 않으면 3초 뒤 그친다
        for e in keys_of("\x1b]5522;type=read:status=OK:pw=cA==", &[]) {
            a.feed(e, now, false);
        }
        assert_eq!(a.idle(now + Duration::from_secs(2), false), vec![Fed::Broken]);
        assert!(a.idle(now + Duration::from_secs(4), false).is_empty());
        assert!(a.holding(), "버리기는 깨진 때부터 3초");
        assert!(a.idle(now + Duration::from_secs(6), false).is_empty());
        assert!(!a.holding());
    }

    /// 깨진 묶음의 남은 글자는 키로 새지 않는다: 묶음 안 ESC + 다른 글자, 묶음 안의 다른 키, 전송 중 1초 넘게 멈춘 묶음. 그 읽기는 실패로
    #[test]
    fn broken_packets_do_not_leak_their_rest() {
        let now = Instant::now();
        let data: Vec<u8> = (0..6000u32).map(|i| i as u8).collect();
        let bytes = read_bytes("porchr7", &[("image/png", &data)]);
        let evs = keys_of(&bytes, &[]);
        // 둘째 DATA 묶음 가운데: ESC + 'x' (깨진 바이트)
        let second = bytes.match_indices("\x1b]5522;type=read:status=DATA").nth(1).unwrap().0;
        let cut = evs.len() - keys_of(&bytes[second + 40..], &[]).len();
        let mut broken = evs[..cut].to_vec();
        broken.push(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        broken.push(key('x', KeyModifiers::NONE));
        broken.extend_from_slice(&evs[cut..]);
        let (mut a, mut r) = (Assembler::default(), Receiver::default());
        let (passed, msgs) = run(&mut a, &mut r, broken, now);
        assert!(passed.is_empty(), "깨진 묶음의 남은 글자는 넘기지 않는다: {} 개", passed.len());
        assert_eq!(msgs, vec![Msg::Failed { id: "porchr7".into(), why: Why::Bad }], "조각이 빠진 그림은 붙이지 않는다");
        // 묶음 안의 Ctrl+C: 그 키는 넘기고 남은 글자는 버린다
        let mut with_key = evs[..cut].to_vec();
        with_key.push(key('c', KeyModifiers::CONTROL));
        with_key.extend_from_slice(&evs[cut..]);
        let (mut a, mut r) = (Assembler::default(), Receiver::default());
        let (passed, msgs) = run(&mut a, &mut r, with_key, now);
        assert_eq!(passed, vec![key('c', KeyModifiers::CONTROL)]);
        assert_eq!(msgs, vec![Msg::Failed { id: "porchr7".into(), why: Why::Bad }]);
        // 전송 중 1초 넘게 멈췄다가 남은 글자가 온다
        let (mut a, mut r) = (Assembler::default(), Receiver::default());
        let (passed, _) = run(&mut a, &mut r, evs[..cut].to_vec(), now);
        assert!(passed.is_empty());
        let later = now + Duration::from_millis(1500);
        let mut fed = a.idle(later, r.busy(later));
        assert_eq!(fed, vec![Fed::Broken], "멈춘 묶음은 깨진 것으로");
        r.broken();
        fed.clear();
        let (passed, msgs) = run(&mut a, &mut r, evs[cut..].to_vec(), later + Duration::from_millis(100));
        assert!(passed.is_empty(), "늦게 온 남은 글자도 버린다: {} 개", passed.len());
        assert_eq!(msgs, vec![Msg::Failed { id: "porchr7".into(), why: Why::Bad }]);
        // 버리기는 3초까지: 그 뒤 글자는 사용자가 친 것으로 넘긴다
        let mut a = Assembler::default();
        for e in keys_of("\x1b]5522;type=read:status=DATA:id=p", &[]) {
            a.feed(e, now, true);
        }
        a.feed(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), now, true);
        assert_eq!(a.feed(key('q', KeyModifiers::NONE), now, true), vec![Fed::Broken], "ESC + 다른 글자: 깨진 묶음, 글자는 버린다");
        assert!(a.feed(key('w', KeyModifiers::NONE), now + Duration::from_secs(1), true).is_empty());
        // 버리는 중 친 Enter는 넘기고 버리기를 늘리지 않는다
        let enter = Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(a.feed(enter.clone(), now + Duration::from_secs(2), false), vec![Fed::Event(enter)]);
        assert_eq!(a.feed(key('e', KeyModifiers::NONE), now + Duration::from_millis(3500), false), vec![Fed::Event(key('e', KeyModifiers::NONE))]);
        assert!(!a.holding());
    }

    /// 끝나지 않은 전송은 3초 뒤 닫는다: busy가 풀리고(Esc를 잡지 않는다) 읽기는 실패로
    #[test]
    fn stalled_transfers_close() {
        let mut r = Receiver::default();
        let now = Instant::now();
        r.packet("type=read:status=OK:id=porchr8", now);
        assert!(r.busy(now));
        assert_eq!(r.idle(now + Duration::from_secs(1)), None);
        assert!(!r.busy(now + Duration::from_secs(4)), "멈춘 전송은 busy가 아니다");
        assert_eq!(r.idle(now + Duration::from_secs(4)), Some(Msg::Failed { id: "porchr8".into(), why: Why::Stalled }));
        assert_eq!(r.idle(now + Duration::from_secs(5)), None);
        // 깨진 메타의 묶음은 열린 읽기를 실패로
        r.packet("type=read:status=OK:id=porchr9", now);
        assert_eq!(r.packet("type=read:status=DATA:id=porchr9:mime=@@@;AAAA", now), None);
        assert_eq!(r.packet("type=read:status=DONE:id=porchr9", now), Some(Msg::Failed { id: "porchr9".into(), why: Why::Bad }));
        // 읽기 답에 암호를 되돌려 싣는 터미널이어도 id가 있으면 읽기 답
        r.packet("type=read:status=OK:id=porchr10:pw=cA==", now);
        r.packet(&format!("type=read:status=DATA:id=porchr10:pw=cA==:mime={};{}", b64(b"text/plain"), b64(b"hi")), now);
        assert_eq!(r.packet("type=read:status=DONE:id=porchr10:pw=cA==", now), Some(Msg::Data { id: "porchr10".into(), items: vec![("text/plain".into(), b"hi".to_vec())] }));
    }

    #[test]
    fn errors_and_limits() {
        let mut r = Receiver::default();
        let now = Instant::now();
        assert_eq!(r.packet("type=read:status=EPERM:id=porchr3", now), Some(Msg::Failed { id: "porchr3".into(), why: Why::Status("EPERM".into()) }));
        r.packet("type=read:status=OK:id=porchr4", now);
        r.packet(&format!("type=read:status=DATA:id=porchr4:mime={};@@@@", b64(b"image/png")), now);
        assert_eq!(r.packet("type=read:status=DONE:id=porchr4", now), Some(Msg::Failed { id: "porchr4".into(), why: Why::Bad }));
        assert!(!r.busy(now));
        assert_eq!(r.packet("type=write:status=DONE", now), None, "쓰기 답은 보지 않는다");
        assert_eq!(r.packet("nonsense", now), None);
        // 진행: 250ms마다
        r.packet("type=read:status=OK:id=porchr5", now);
        let chunk = b64(&[0u8; 4096]);
        let mime = b64(b"image/png");
        assert_eq!(r.packet(&format!("type=read:status=DATA:id=porchr5:mime={mime};{chunk}"), now), None);
        assert_eq!(r.packet(&format!("type=read:status=DATA:id=porchr5:mime={mime};{chunk}"), now + Duration::from_millis(300)), Some(Msg::Progress { id: "porchr5".into(), bytes: 8192 }));
    }

    #[test]
    fn base64_streams() {
        let mut out = vec![];
        let mut d = B64::default();
        // 따로 인코딩한 조각 둘 (조각 끝마다 =)
        d.feed(&b64(b"ab"), &mut out).unwrap();
        d.feed(&b64(b"cde"), &mut out).unwrap();
        assert_eq!(out, b"abcde");
        // 한 흐름을 4글자 가운데에서 자른 것
        let s = b64(b"hello world");
        let (x, y) = s.split_at(5);
        let mut out = vec![];
        let mut d = B64::default();
        d.feed(x, &mut out).unwrap();
        d.feed(y, &mut out).unwrap();
        assert_eq!(out, b"hello world");
        assert_eq!(b64_decode("Zg=="), Some(b"f".to_vec()));
        assert_eq!(b64_decode("Zg="), None, "덜 끝난 묶음");
        assert_eq!(b64_decode("Z=g="), None);
        assert_eq!(b64_decode("Zm 9v"), None, "빈칸은 받지 않는다");
    }

    #[test]
    fn what_to_read() {
        let m = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(choose(&m(&["image/png", "image/tiff"]), true), Choice::Read(Want::Image("image/png"), vec!["image/png"]), "화면 갈무리: png");
        assert_eq!(choose(&m(&["image/tiff", "image/jpeg"]), true), Choice::Read(Want::Image("image/jpeg"), vec!["image/jpeg"]));
        assert_eq!(choose(&m(&["image/png"]), false), Choice::NoImageTarget, "입력창이 아니면 그림을 읽지 않는다");
        assert_eq!(choose(&m(&["image/tiff"]), true), Choice::TiffOnly);
        assert_eq!(choose(&m(&["text/plain"]), true), Choice::Read(Want::Text, vec!["text/plain"]));
        assert_eq!(choose(&m(&["text/plain", "text/html", "image/png"]), true), Choice::Read(Want::Text, vec!["text/plain"]), "글과 그 그림(표 칸)이면 글");
        assert_eq!(choose(&m(&["text/plain;charset=utf-8"]), false), Choice::Read(Want::Text, vec!["text/plain"]));
        assert_eq!(
            choose(&m(&["text/plain", "text/uri-list", "image/tiff"]), true),
            Choice::Read(Want::Files, vec!["text/uri-list", "text/plain"]),
            "Finder 파일: 아이콘 그림은 읽지 않는다"
        );
        assert_eq!(choose(&m(&["text/html"]), true), Choice::Nothing);
        assert_eq!(choose(&[], true), Choice::Nothing);
    }

    #[test]
    fn read_request_shape() {
        assert_eq!(
            read_request("porchr1", "c2VjcmV0", false, &["text/uri-list", "text/plain"]),
            format!("\x1b]5522;type=read:id=porchr1:name={}:pw=c2VjcmV0;{}\x1b\\", b64(b"porchr"), b64(b"text/uri-list text/plain"))
        );
        assert!(read_request("porchr2", "cA==", true, &["text/plain"]).contains(":pw=cA==:loc=primary;"), "가운데 누르기 붙여넣기(primary)는 그 자리에서 읽는다");
        // 묶음으로 다시 읽으면 같은 값
        let s = read_request("porchr1", "c2VjcmV0", false, &["image/png"]);
        let p = Packet::parse(s.trim_start_matches("\x1b]5522;").trim_end_matches("\x1b\\")).unwrap();
        assert_eq!((p.kind.as_str(), p.id.as_str(), p.pw.as_deref(), b64_decode(&p.payload)), ("read", "porchr1", Some("c2VjcmV0"), Some(b"image/png".to_vec())));
    }

    #[test]
    fn uri_lists_and_text() {
        assert_eq!(uri_list_files(b"# comment\r\nfile:///a%20b/1.png\r\nfile://localhost/c.jpg\r\n\r\n"), Some(vec![PathBuf::from("/a b/1.png"), PathBuf::from("/c.jpg")]));
        assert_eq!(uri_list_files(b"https://x/y.png\r\n"), None, "파일이 아닌 주소");
        assert_eq!(uri_list_files(b""), None);
        assert_eq!(paste_text("a\x1bb\x00c\td\ne".as_bytes()), "a b c\td\ne", "ESC·NUL은 빈칸 (탭·줄바꿈은 그대로)");
        assert_eq!(paste_text("한글".as_bytes()), "한글");
        assert_eq!(human_size(500), "1 KB");
        assert_eq!(human_size(3 * 1024 * 1024 + 300_000), "3.3 MB");
    }

    #[test]
    fn tmux_answers() {
        let p = parse_pane("1\tall\t$3\t@7\t1\t1\t2\n").unwrap();
        assert_eq!(p, PaneInfo { focus_events: true, passthrough: "all".into(), session: "$3".into(), window: "@7".into(), active: true });
        assert!(!parse_pane("0\ton\t$3\t@7\t1\t0\t1").unwrap().active, "세션의 지금 창이 아니다");
        assert!(!parse_pane("on\toff\t$3\t@7\t1\t1\t0").unwrap().active, "붙은 클라이언트가 없다");
        assert_eq!(parse_pane("1\tall"), None);
        assert_eq!(parse_clients("/dev/ttys001\t$1\t@1\n/dev/ttys002\t$3\t@7\n\n").len(), 2);
    }

    /// tmux 흉내: 패인·클라이언트를 바꿔 가며, tty에 쓴 것을 적는다
    #[derive(Clone, Default)]
    struct FakeTmux {
        pane: Rc<RefCell<Option<PaneInfo>>>,
        clients: Rc<RefCell<Vec<Client>>>,
        written: Rc<RefCell<Vec<(String, String)>>>,
    }

    impl Tmux for FakeTmux {
        fn pane(&self) -> Option<PaneInfo> {
            self.pane.borrow().clone()
        }
        fn clients(&self) -> Vec<Client> {
            self.clients.borrow().clone()
        }
        fn write_tty(&self, tty: &str, bytes: &[u8]) {
            self.written.borrow_mut().push((tty.into(), String::from_utf8_lossy(bytes).into()));
        }
    }

    fn pane(focus_events: bool, pass: &str, active: bool) -> PaneInfo {
        PaneInfo { focus_events, passthrough: pass.into(), session: "$1".into(), window: "@1".into(), active }
    }

    fn client(tty: &str, session: &str, window: &str) -> Client {
        Client { tty: tty.into(), session: session.into(), window: window.into() }
    }

    #[test]
    fn outside_tmux_mode_follows_the_run() {
        let mut p = PasteEvents::new(None);
        assert!(p.usable && !p.wants_focus());
        assert_eq!(p.start(), MODE_ON);
        assert_eq!(p.focus(false, Instant::now()), "", "tmux 밖은 포커스와 상관없이 켜 둔다 (그 터미널 창은 porchr-ui의 것)");
        assert_eq!(p.suspend(), MODE_OFF, "$EDITOR 앞·끝날 때 끈다");
        assert_eq!(p.suspend(), "");
        assert_eq!(p.resume(), MODE_ON);
        assert_eq!(p.give_up(), MODE_OFF);
        assert_eq!(p.resume(), "", "읽기를 막는 터미널이면 다시 켜지 않는다");
        assert_eq!(p.panic_off(), "");
    }

    #[test]
    fn tmux_needs_focus_events_and_passthrough() {
        for (fe, pass, usable) in [(false, "all", false), (true, "off", false), (true, "on", true), (true, "all", true)] {
            let t = FakeTmux::default();
            *t.pane.borrow_mut() = Some(pane(fe, pass, true));
            *t.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@1")];
            let mut p = PasteEvents::new(Some(Box::new(t)));
            assert_eq!(p.usable, usable, "focus-events {fe}, passthrough {pass}");
            assert_eq!(p.start().is_empty(), !usable);
        }
        let mut p = PasteEvents::new(Some(Box::new(FakeTmux::default())));
        assert!(!p.usable, "tmux에 묻지 못하면 쓰지 않는다");
        assert_eq!(p.start(), "");
    }

    #[test]
    fn tmux_mode_follows_focus() {
        let t = FakeTmux::default();
        *t.pane.borrow_mut() = Some(pane(true, "all", false));
        *t.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@1"), client("/dev/ttys009", "$2", "@5")];
        let mut p = PasteEvents::new(Some(Box::new(t.clone())));
        assert!(p.wants_focus());
        assert_eq!(p.start(), "", "포커스가 없으면 켜지 않는다");
        let now = Instant::now();
        let on = crate::graphics::wrap_tmux(MODE_ON);
        let off = crate::graphics::wrap_tmux(MODE_OFF);
        assert_eq!(p.focus(true, now), on, "포커스가 오면 passthrough로 켠다");
        assert_eq!(p.tick(now + Duration::from_millis(100)), "");
        assert_eq!(p.tick(now + Duration::from_millis(400)), on, "잠깐 뒤 한 번 더 켠다");
        assert_eq!(p.tick(now + Duration::from_millis(900)), "");
        assert_eq!(p.focus(false, now), off, "포커스를 잃으면 끈다");
        assert!(t.written.borrow().is_empty(), "passthrough가 닿는 클라이언트에는 tty에 쓰지 않는다");
        assert_eq!(p.focus(false, now), "", "꺼져 있으면 다시 보내지 않는다");
        // 다른 세션으로 옮긴 클라이언트: passthrough가 닿지 않아 그 tty에 바로 끈다 (켤 때 닿은 클라이언트만)
        p.focus(true, now);
        *t.clients.borrow_mut() = vec![client("/dev/ttys001", "$2", "@5"), client("/dev/ttys009", "$2", "@5")];
        assert_eq!(p.focus(false, now), off);
        assert_eq!(*t.written.borrow(), vec![("/dev/ttys001".to_string(), MODE_OFF.to_string())]);
        // 떼어 낸 클라이언트 (목록에 없다)
        t.written.borrow_mut().clear();
        *t.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@1")];
        p.focus(true, now);
        *t.clients.borrow_mut() = vec![];
        p.focus(false, now);
        assert_eq!(*t.written.borrow(), vec![("/dev/ttys001".to_string(), MODE_OFF.to_string())]);
    }

    /// passthrough가 터미널 여럿에 닿으면 켜지 않는다. 다시 켤 때는 앞서 켠 tty를 잊지 않는다. 패인이 닫히면(SIGHUP) 켠 tty에 바로 끈다
    #[test]
    fn tmux_one_terminal_union_and_hangup() {
        let t = FakeTmux::default();
        *t.pane.borrow_mut() = Some(pane(true, "all", true));
        *t.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@1"), client("/dev/ttys002", "$1", "@1")];
        let mut p = PasteEvents::new(Some(Box::new(t.clone())));
        assert_eq!(p.start(), "", "같은 세션에 터미널 둘: 켜지 않는다");
        assert!(!p.is_on() && p.wants_focus());
        *t.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@1")];
        let now = Instant::now();
        assert!(!p.focus(true, now).is_empty());
        // 둘째 터미널이 붙었다: 다시 포커스가 오면 끈다 (켠 tty는 passthrough로)
        *t.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@1"), client("/dev/ttys002", "$1", "@1")];
        assert_eq!(p.focus(true, now), crate::graphics::wrap_tmux(MODE_OFF));
        assert!(t.written.borrow().is_empty());
        // 한 터미널로 켠 채 같은 터미널에서 다시 포커스: 목록은 하나 그대로. SIGHUP이면(신호 쪽 손잡이) 그 tty에 바로 (시험은 tty 대신 파일)
        let d = crate::testdir::TestDir::new("paste-off");
        let tty = d.join("tty");
        std::fs::write(&tty, "").unwrap();
        let tty = tty.display().to_string();
        *t.clients.borrow_mut() = vec![client(&tty, "$1", "@1")];
        p.focus(true, now);
        p.focus(true, now);
        let h = p.off_handle();
        h.off_now();
        assert_eq!(std::fs::read_to_string(&tty).unwrap(), MODE_OFF, "passthrough가 닿아도 패인이 닫혔으니 바로, 한 번");
        h.off_now();
        assert_eq!(std::fs::read_to_string(&tty).unwrap(), MODE_OFF, "꺼져 있으면 아무것도");
        // 끈 뒤에는 손잡이도 꺼져 있다
        p.focus(true, now);
        p.focus(false, now);
        p.off_handle().off_now();
        assert_eq!(std::fs::read_to_string(&tty).unwrap(), MODE_OFF);
        // 읽기를 막는 터미널(EPERM)로 쓰지 않게 돼도 포커스 알림은 켤 때 값 그대로 (에디터 앞에 끈다)
        p.focus(true, now);
        p.give_up();
        assert!(p.wants_focus());
    }

    #[test]
    fn tmux_passthrough_on_misses_other_windows() {
        let t = FakeTmux::default();
        *t.pane.borrow_mut() = Some(pane(true, "on", true));
        *t.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@1")];
        let mut p = PasteEvents::new(Some(Box::new(t.clone())));
        let now = Instant::now();
        assert!(!p.start().is_empty());
        // 같은 세션의 다른 창으로: on이면 숨은 패인의 passthrough는 버려진다
        *t.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@2")];
        p.focus(false, now);
        assert_eq!(t.written.borrow().len(), 1);
        // all이면 같은 세션에는 닿는다
        let t2 = FakeTmux::default();
        *t2.pane.borrow_mut() = Some(pane(true, "all", true));
        *t2.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@1")];
        let mut p2 = PasteEvents::new(Some(Box::new(t2.clone())));
        p2.start();
        *t2.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@2")];
        p2.focus(false, now);
        assert!(t2.written.borrow().is_empty());
    }

    #[test]
    fn editor_requeries_focus_in_tmux() {
        let t = FakeTmux::default();
        *t.pane.borrow_mut() = Some(pane(true, "all", true));
        *t.clients.borrow_mut() = vec![client("/dev/ttys001", "$1", "@1")];
        let mut p = PasteEvents::new(Some(Box::new(t.clone())));
        assert!(!p.start().is_empty());
        assert!(!p.suspend().is_empty());
        *t.pane.borrow_mut() = Some(pane(true, "all", false));
        assert_eq!(p.resume(), "", "에디터 동안 다른 패인으로 갔으면 켜지 않는다");
        *t.pane.borrow_mut() = Some(pane(true, "all", true));
        p.suspend();
        assert!(!p.resume().is_empty());
        assert_eq!(p.panic_off(), crate::graphics::wrap_tmux(MODE_OFF));
    }
}
