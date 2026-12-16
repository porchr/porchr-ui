//! 입력창의 앞·뒤 보낸 글 (porchr#26): 엔진 동작 `input.history_prev`·`input.history_next`, 고른 글을 입력창에 넣는 `input.set{text}`,
//! 보낸 글 찾기 창이 쓰는 `porchr.fetch("prompt_history", …)`.
//!
//! - 목록은 코어 `prompt_history.list` (기준 세션 = 지금 세션, 범위 folder, 100개): 이 세션에서 보낸 글 다음 같은 폴더의 다른 세션 글,
//!   새 것부터. 코어가 받은 글만 든다: 보내지 않은 글·턴이 돌아 보내지 못한 글은 들지 않는다
//! - 처음 앞 글로 갈 때 목록을 묻고, 쓰던 글(커서·실행 취소까지)을 따로 둔다. 가장 새 글에서 뒤로 가면 쓰던 글로 돌아오고 불러오기가
//!   끝난다. 불러오지 않는 동안 뒤로 가기는 아무것도 하지 않는다 (셸·Claude Code와 같다)
//! - 불러온 글을 고친 것은 그 자리를 떠나도 남고(돌아오면 고친 글), 쓰던 글로 돌아오거나 보내면 버린다. 목록(코어 기록)은 바뀌지 않는다
//!   (readline과 같다)
//! - 불러온 글은 사용자가 친 글이 아니다: 자동완성이 그 글로 메뉴를 열지 않는다 (`/`로 시작하는 글을 불러와도 슬래시 메뉴가 다음 키를
//!   가로채지 않게)
//! - 세션을 바꾸면 불러오기는 그 세션의 쓰던 글과 같이 남는다 (돌아오면 이어서)
//! - 그림을 붙여 보낸 글은 그 그림(코어가 세션 폴더 `images/`에 둔 파일)을 같은 번호로 다시 붙인다 (멈춘 턴을 되감을 때와 같다, rewind.rs).
//!   파일을 읽지 못하면 알리고 자리 글만 남는다 (보내도 그 그림은 가지 않는다)
//!
//! `porchr.fetch("prompt_history", { scope?, query?, limit? })` → `{ items = { item, … }, more, indexing }`: 기준 세션은 지금 세션,
//! `scope`는 `"session"`·`"folder"`(기본)·`"all"`, `query`는 세션 찾기와 같은 뜻(띄어 쓴 말은 모두 든 것), `limit`은 코어 기본 100.
//! item = `{ session_id, seq, ts, text, cwd, title, images }` (`text`는 보낸 글 그대로, 줄바꿈도. `images`는 붙여 보낸 그림
//! `{ { name = "Image #1", uri, mime_type }, … }`, 없으면 nil: 고른 글을 `input.set{ text, images }`로 넣으면 그 그림도 붙는다).
//! 표는 UI API라 Lua식 snake_case다

use crate::input::TextInput;
use crate::state::{Effect, UiState};
use porchr_proto::rpc::{PromptHistoryParams, PromptHistoryResult, PromptHistoryScope};
use porchr_proto::ResourceLink;
use serde_json::{json, Value};
use std::collections::HashMap;

/// 앞·뒤 보낸 글로 불러오는 수 (Claude Code의 ↑도 100개)
pub const LIMIT: usize = 100;

/// 보낸 글 하나: 글과 붙여 보낸 그림
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sent {
    pub text: String,
    pub images: Vec<ResourceLink>,
}

impl From<&str> for Sent {
    fn from(t: &str) -> Self {
        Sent { text: t.into(), images: vec![] }
    }
}

/// 불러오는 중: 목록·지금 자리·쓰던 글·고친 글
#[derive(Debug, Clone)]
pub struct Browse {
    /// 코어가 준 글 (0이 가장 새 글)
    items: Vec<Sent>,
    /// 지금 입력창에 보이는 글의 자리
    at: usize,
    /// 처음 앞 글로 갈 때 쓰던 글 (커서·실행 취소까지)
    draft: TextInput,
    /// 불러온 글을 고친 것 (그 자리를 떠날 때 둔다)
    edits: HashMap<usize, TextInput>,
}

impl Browse {
    /// (지금 자리 1부터, 모두 몇 개)
    pub fn position(&self) -> (usize, usize) {
        (self.at + 1, self.items.len())
    }
}

impl UiState {
    /// `input.history_prev`: 앞 보낸 글. 불러오지 않는 중이면 코어에 목록을 묻는다 (답은 [`Self::history_loaded`])
    pub fn history_prev(&mut self) -> Option<Effect> {
        match self.browse.as_ref() {
            None => Some(Effect::LoadPromptHistory { session_id: self.session_id.clone() }),
            Some(b) if b.at + 1 < b.items.len() => {
                let to = b.at + 1;
                self.history_go(to);
                None
            }
            Some(_) => None,
        }
    }

    /// `input.history_next`: 뒤 보낸 글. 가장 새 글에서는 쓰던 글로 돌아온다. 불러오지 않는 중이면 아무것도 하지 않는다
    pub fn history_next(&mut self) {
        let Some(b) = self.browse.as_ref() else { return };
        if b.at == 0 {
            self.history_return();
        } else {
            let to = b.at - 1;
            self.history_go(to);
        }
    }

    /// 코어가 준 목록 (app.rs). 그사이 세션을 바꿨거나 이미 불러오는 중이면 버린다
    pub fn history_loaded(&mut self, session_id: &str, items: Vec<Sent>) {
        if session_id != self.session_id || self.browse.is_some() {
            return;
        }
        if items.is_empty() {
            self.notify(t!("prompt_history.none"));
            return;
        }
        let draft = self.input.clone();
        self.browse = Some(Browse { items, at: 0, draft, edits: HashMap::new() });
        self.history_show(0);
    }

    /// 다른 자리로: 지금 글을 고쳤으면 그 자리에 둔다
    fn history_go(&mut self, to: usize) {
        let Some(b) = self.browse.as_mut() else { return };
        let from = b.at;
        if self.input.text() == b.items[from].text {
            b.edits.remove(&from);
        } else {
            b.edits.insert(from, self.input.clone());
        }
        b.at = to;
        self.history_show(to);
    }

    /// 그 자리 글을 입력창에: 고친 것이 있으면 그것(붙인 그림도 그대로), 아니면 보낸 글과 그 그림
    fn history_show(&mut self, i: usize) {
        let Some(b) = self.browse.as_mut() else { return };
        let (t, images) = match b.edits.remove(&i) {
            Some(t) => (t, vec![]),
            None => (self.input.fresh_with(&b.items[i].text), b.items[i].images.clone()),
        };
        self.put_input(t);
        self.attach_sent_images(&images);
    }

    /// 보낸 글의 그림을 같은 번호로 다시 붙인다. 읽지 못한 그림은 알린다
    fn attach_sent_images(&mut self, images: &[ResourceLink]) {
        let images: Vec<crate::model::UserImage> = images.iter().map(crate::model::UserImage::from_link).collect();
        self.restore_images(&images, |name, error| t!("prompt_history.image_lost", name = name, error = error));
    }

    /// 쓰던 글로 돌아온다: 불러오기가 끝난다 (고친 글은 버린다)
    fn history_return(&mut self) {
        if let Some(b) = self.browse.take() {
            self.put_input(b.draft);
        }
    }

    /// 불러오기를 그만둔다 (보냈다): 입력창 글은 그대로
    pub fn history_end(&mut self) {
        self.browse = None;
    }

    /// 둔 입력을 입력창에 놓는다: 지금 모드에 맞추고, 자동완성은 이 글을 새로 친 글로 보지 않는다
    fn put_input(&mut self, mut t: TextInput) {
        if self.input.in_insert() {
            self.vim.insert_abandoned();
        }
        t.settle_mode(self.input.in_insert(), self.input.replacing(), self.vi_normal);
        self.input = t;
        self.input_settled();
    }

    fn input_settled(&mut self) {
        self.completion = None;
        self.compl_ghost = None;
        self.compl_seen = (self.input.text().to_string(), self.input.cursor());
        self.file_forget();
    }

    /// `input.set{text, images?}` (보낸 글 찾기 창에서 고른 글 등): 입력창 글을 그 글로 바꾼다. 보내지 않는다. 실행 취소 한 번으로 그 앞 글로
    /// (불러오는 중이었으면 쓰던 글로 돌아온 뒤에 바꾼다: 되돌리면 쓰던 글). 바꾼 글이 보이게 입력창을 켜고 포커스를 옮긴다
    /// (`$EDITOR`로 고친 글과 같다: 대화 창에서 찾기 창을 열었거나 입력창을 꺼 두었어도 모르는 새 쓰던 글이 바뀌지 않게).
    /// `images`(보낸 글의 그림)는 같은 번호로 다시 붙인다
    pub fn input_set(&mut self, text: &str, images: &[ResourceLink]) {
        // 고른 글의 자리 글 번호가 쓰던 입력에 붙인 그림 번호와 겹치면 새 번호로: 쓰던 글의 그림은 그대로 남아 실행 취소로 돌아가면 그 글과
        // 같이 가고, 고른 글의 자리 글이 쓰던 글의 그림을 데려가지 않는다 (그림은 실행 취소 기록에 없다). 불러오는 중이면 쓰던 글의 번호로
        let taken = match &self.browse {
            Some(b) => b.draft.image_numbers(),
            None => self.input.image_numbers(),
        };
        let (text, images) = renumber(text, images, &taken);
        self.input_replace(&text);
        self.attach_sent_images(&images);
    }

    /// 입력창 글을 통째로 바꾼다 (실행 취소 한 번으로 그 앞 글, 불러오는 중이었으면 쓰던 글로 돌아온 뒤에). 그림은 건드리지 않는다
    /// (멈춘 턴을 되감을 때: 입력창이 빈 때만이라 남은 그림은 글에 자리 글이 없다, rewind.rs)
    pub fn input_replace(&mut self, text: &str) {
        self.input_shown = true;
        if self.focus != crate::wins::WinName::INPUT {
            self.set_focus(crate::wins::WinName::INPUT);
        }
        self.history_return();
        let normal = self.vi_normal;
        self.input.replace_all(text.to_string(), normal);
        self.input_settled();
    }

    /// 다른 세션으로 바꿀 때 불러오기를 그 세션 몫으로 둔다 (`to`의 것을 되살린다)
    pub fn history_switch(&mut self, from: &str, to: &str, next: &mut UiState) {
        let mut all = std::mem::take(&mut self.other_browse);
        if let Some(b) = self.browse.take() {
            all.insert(from.to_string(), b);
        }
        next.browse = all.remove(to);
        next.other_browse = all;
    }

    /// `porchr.state()`의 `history`: 불러오는 중이면 `{ index, count }` (지금 자리 1부터), 아니면 nil
    pub fn history_json(&self) -> Value {
        self.browse.as_ref().map_or(Value::Null, |b| {
            let (index, count) = b.position();
            json!({ "index": index, "count": count })
        })
    }

    /// 입력창 커서의 글 줄 (0부터)과 글 줄 수 (`porchr.state()`의 `input_line`·`input_lines`)
    pub fn input_line(&self) -> (usize, usize) {
        let t = self.input.text();
        let c = self.input.cursor().min(t.len());
        (t[..c].matches('\n').count(), t.matches('\n').count() + 1)
    }
}

/// `porchr.fetch("prompt_history", { scope?, query?, limit? })`의 인자 → 코어에 물을 것 (기준 세션은 지금 세션)
pub fn params(args: &Value, session_id: &str) -> Result<PromptHistoryParams, String> {
    let bad = |k: &str| t!("plugin.action_arg_missing", name = "prompt_history", arg = k).into_owned();
    let scope = match args.get("scope") {
        None | Some(Value::Null) => PromptHistoryScope::Folder,
        Some(Value::String(s)) => match s.as_str() {
            "session" => PromptHistoryScope::Session,
            "folder" => PromptHistoryScope::Folder,
            "all" => PromptHistoryScope::All,
            _ => return Err(bad("scope")),
        },
        Some(_) => return Err(bad("scope")),
    };
    let query = match args.get("query") {
        None | Some(Value::Null) => None,
        Some(Value::String(q)) => Some(q.clone()).filter(|q| !q.trim().is_empty()),
        Some(_) => return Err(bad("query")),
    };
    let limit = match args.get("limit") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_u64().filter(|n| *n > 0).ok_or_else(|| bad("limit"))? as usize),
    };
    Ok(PromptHistoryParams { session_id: session_id.to_string(), scope, query, limit })
}

/// `porchr.fetch("prompt_history")`의 답
pub fn result_json(r: &PromptHistoryResult) -> Value {
    let items: Vec<Value> = r
        .items
        .iter()
        .map(|i| {
            let mut v = json!({ "session_id": i.session_id, "seq": i.seq, "ts": i.ts, "text": i.text, "cwd": i.cwd, "title": i.title });
            if !i.images.is_empty() {
                v["images"] = images_json(&i.images);
            }
            v
        })
        .collect();
    json!({ "items": items, "more": r.more, "indexing": r.indexing })
}

/// 글의 자리 글 `[Image #N]` 중 `taken`(이미 붙인 그림 번호)과 겹치는 번호를 새 번호로 (그 글의 그림 이름도 같이)
fn renumber(text: &str, images: &[ResourceLink], taken: &[u32]) -> (String, Vec<ResourceLink>) {
    use crate::attach::{name, placeholder, placeholders};
    let used = placeholders(text);
    let mut next = taken.iter().chain(used.iter()).max().copied().unwrap_or(0) + 1;
    let (mut text, mut images) = (text.to_string(), images.to_vec());
    for n in used.into_iter().filter(|n| taken.contains(n)) {
        text = text.replace(&placeholder(n), &placeholder(next));
        for l in images.iter_mut().filter(|l| l.name == name(n)) {
            l.name = name(next);
        }
        next += 1;
    }
    (text, images)
}

/// 보낸 글의 그림 → Lua 표 (`{ name, uri, mime_type }`)
pub fn images_json(images: &[ResourceLink]) -> Value {
    Value::Array(images.iter().map(|l| json!({ "name": l.name, "uri": l.uri, "mime_type": l.mime_type })).collect())
}

/// `input.set`의 `images` (Lua 표 `{ { name, uri, mime_type? }, … }`) → 그림 고리. 없으면 빈 목록
pub fn images_arg(v: Option<&Value>) -> Result<Vec<ResourceLink>, String> {
    let bad = || t!("prompt_history.images_arg").into_owned();
    match v {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| {
                let s = |k: &str| x.get(k).and_then(|v| v.as_str()).map(String::from);
                Ok(ResourceLink { name: s("name").ok_or_else(bad)?, uri: s("uri").ok_or_else(bad)?, mime_type: s("mime_type") })
            })
            .collect(),
        // 빈 Lua 표는 빈 객체로 온다
        Some(Value::Object(o)) if o.is_empty() => Ok(vec![]),
        Some(_) => Err(bad()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use porchr_proto::rpc::PromptHistoryItem;

    fn st() -> UiState {
        UiState::new("s1".into(), "/w".into(), None)
    }

    fn typed(st: &mut UiState, text: &str) {
        for c in text.chars() {
            st.input.insert_char(c);
        }
    }

    fn load(st: &mut UiState, items: &[&str]) {
        assert_eq!(st.history_prev(), Some(Effect::LoadPromptHistory { session_id: "s1".into() }), "처음 앞 글은 목록을 묻는다");
        st.history_loaded("s1", items.iter().map(|s| Sent::from(*s)).collect());
    }

    #[test]
    fn prev_and_next_walk_the_list_and_come_back_to_the_draft_with_its_cursor() {
        let mut s = st();
        typed(&mut s, "쓰던 글");
        s.input.left();
        s.input.left();
        let cursor = s.input.cursor();
        load(&mut s, &["둘째", "첫째"]);
        assert_eq!((s.input.text(), s.input.cursor()), ("둘째", "둘째".len()), "가장 새 글, 커서는 글 끝");
        assert_eq!(s.history_prev(), None);
        assert_eq!(s.input.text(), "첫째");
        assert_eq!(s.history_prev(), None, "더 없으면 그대로");
        assert_eq!(s.input.text(), "첫째");
        s.history_next();
        assert_eq!(s.input.text(), "둘째");
        s.history_next();
        assert_eq!((s.input.text(), s.input.cursor()), ("쓰던 글", cursor), "쓰던 글과 커서 자리로");
        assert!(s.browse.is_none(), "쓰던 글로 돌아오면 불러오기가 끝난다");
        s.history_next();
        assert_eq!(s.input.text(), "쓰던 글", "불러오지 않는 중의 뒤로 가기는 아무것도 하지 않는다");
    }

    #[test]
    fn edits_stay_in_their_slot_until_the_draft_comes_back() {
        let mut s = st();
        load(&mut s, &["둘째", "첫째"]);
        typed(&mut s, " 고침");
        s.history_prev();
        assert_eq!(s.input.text(), "첫째");
        s.history_next();
        assert_eq!(s.input.text(), "둘째 고침", "고친 것은 그 자리에 남는다");
        s.history_next();
        assert_eq!(s.input.text(), "", "쓰던 글 (빈 글)");
        load(&mut s, &["둘째", "첫째"]);
        assert_eq!(s.input.text(), "둘째", "쓰던 글로 돌아온 뒤에는 고친 것이 없다");
    }

    #[test]
    fn a_recalled_slash_command_does_not_open_the_menu_and_empty_lists_only_notify() {
        let mut s = st();
        load(&mut s, &["/effort low"]);
        s.completion_refresh();
        assert!(s.completion.is_none(), "불러온 글로 슬래시 메뉴를 열지 않는다");
        let mut s = st();
        typed(&mut s, "쓰던");
        load(&mut s, &[]);
        assert!(s.browse.is_none() && s.input.text() == "쓰던", "보낸 글이 없으면 알리기만");
        assert!(s.history.iter().any(|n| n.msg == t!("prompt_history.none")));
    }

    #[test]
    fn a_late_answer_for_another_session_is_dropped_and_set_replaces_with_undo_to_the_draft() {
        let mut s = st();
        typed(&mut s, "쓰던");
        s.history_loaded("s2", vec![Sent::from("다른 세션")]);
        assert!(s.browse.is_none() && s.input.text() == "쓰던", "다른 세션의 늦은 답은 버린다");
        load(&mut s, &["둘째"]);
        s.input_set("고른 글", &[]);
        assert_eq!(s.input.text(), "고른 글");
        assert!(s.browse.is_none(), "넣으면 불러오기가 끝난다");
        assert!(s.input.undo());
        assert_eq!(s.input.text(), "쓰던", "되돌리면 쓰던 글");
    }

    #[test]
    fn insert_mode_is_kept_across_recalls() {
        let mut s = st();
        s.input.begin_insert();
        typed(&mut s, "쓰던");
        load(&mut s, &["둘째"]);
        assert!(s.input.in_insert(), "INSERT 안에서 불러오면 INSERT 그대로");
        s.history_next();
        assert!(s.input.in_insert() && s.input.text() == "쓰던");
        s.vi_normal = true;
        s.input.end_insert();
        load(&mut s, &["둘째"]);
        assert!(!s.input.in_insert(), "normal에서 불러오면 INSERT가 아니다");
        assert_eq!(s.input.cursor(), "둘".len(), "normal 커서는 마지막 글자 위");
    }

    #[test]
    fn line_of_the_cursor_and_the_state_table() {
        let mut s = st();
        typed(&mut s, "위\n아래");
        assert_eq!(s.input_line(), (1, 2));
        s.input.up();
        assert_eq!(s.input_line(), (0, 2));
        assert_eq!(s.history_json(), Value::Null);
        load(&mut s, &["둘째", "첫째"]);
        s.history_prev();
        assert_eq!(s.history_json(), json!({ "index": 2, "count": 2 }));
    }

    /// 그림을 붙여 보낸 글을 불러오면 그 그림을 같은 번호로 붙이고 (보내면 같은 그림이 간다), 파일이 없으면 알린다. 고친 자리로 돌아오면 고친 것
    /// (붙인 그림도) 그대로. 찾기 창의 `input.set{text, images}`도 (porchr#33)
    #[test]
    fn recalled_messages_bring_their_images_back() {
        let d = crate::testdir::TestDir::new("history-images");
        let png = d.join("1.png");
        std::fs::write(&png, crate::attach::tests::png(4, 2)).unwrap();
        let link = |name: &str, path: &std::path::Path| ResourceLink { name: name.into(), uri: format!("file://{}", path.display()), mime_type: Some("image/png".into()) };
        let gone = d.join("지운.png");
        let mut s = st();
        assert_eq!(s.history_prev(), Some(Effect::LoadPromptHistory { session_id: "s1".into() }));
        s.history_loaded(
            "s1",
            vec![
                Sent { text: "무슨 색? [Image #1]".into(), images: vec![link("Image #1", &png)] },
                Sent { text: "이것도 [Image #2]".into(), images: vec![link("Image #2", &gone)] },
                Sent::from("그림 없는 글"),
            ],
        );
        let sent = |s: &UiState| s.input.images_for(s.input.text()).iter().map(|i| (i.n, i.data.len())).collect::<Vec<_>>();
        assert_eq!(sent(&s), [(1, std::fs::read(&png).unwrap().len())], "불러온 글에 같은 번호로 그 그림");
        s.history_prev();
        assert_eq!(s.input.text(), "이것도 [Image #2]");
        assert!(sent(&s).is_empty(), "파일이 없으면 붙이지 못한다");
        assert!(s.history.iter().any(|n| n.msg.starts_with(&*t!("prompt_history.image_lost", name = "Image #2", error = "").trim_end_matches("()").trim_end())), "알린다: {:?}", s.history.iter().map(|n| &n.msg).collect::<Vec<_>>());
        s.history_prev();
        assert!(sent(&s).is_empty(), "그림 없는 글");
        s.history_next();
        s.history_next();
        assert_eq!(sent(&s).len(), 1, "다시 와도 그 그림");
        // 찾기 창: input.set에 images
        s.history_next();
        let v = serde_json::json!([{ "name": "Image #1", "uri": format!("file://{}", png.display()), "mime_type": "image/png" }]);
        s.input_set("다시 [Image #1]", &images_arg(Some(&v)).unwrap());
        assert_eq!(sent(&s).iter().map(|x| x.0).collect::<Vec<_>>(), [1], "input.set에 images");
        assert_eq!(images_arg(None).unwrap(), vec![]);
        assert_eq!(images_arg(Some(&serde_json::json!({}))).unwrap(), vec![], "빈 Lua 표");
        assert!(images_arg(Some(&serde_json::json!([{ "name": "Image #1" }]))).is_err(), "uri가 없다");
        assert!(images_arg(Some(&serde_json::json!("x"))).is_err());
        assert_eq!(images_arg(Some(&serde_json::json!({ "name": "Image #1", "uri": "file:///a.png" }))).unwrap_err(), t!("prompt_history.images_arg"), "목록으로 감싸지 않은 표는 모양을 알린다");
        // 이름이 `Image #N` 모양이 아니면 알린다 (글의 자리 글과 이을 수 없다)
        s.input_set("z", &[ResourceLink { name: "그림".into(), uri: format!("file://{}", png.display()), mime_type: None }]);
        assert!(s.history.iter().any(|n| n.msg.contains(&*t!("rewind.image_bad_name"))), "이름 모양 알림");
    }

    #[test]
    fn fetch_args_and_answer() {
        let p = params(&json!({ "scope": "all", "query": "코끼리", "limit": 5 }), "s1").unwrap();
        assert_eq!((p.session_id.as_str(), p.scope, p.query.as_deref(), p.limit), ("s1", PromptHistoryScope::All, Some("코끼리"), Some(5)));
        let p = params(&json!({ "query": "  " }), "s1").unwrap();
        assert_eq!((p.scope, p.query), (PromptHistoryScope::Folder, None), "기본은 같은 폴더, 빈 말은 모두");
        assert!(params(&json!({ "scope": "everywhere" }), "s1").is_err());
        assert!(params(&json!({ "limit": 0 }), "s1").is_err());
        let r = PromptHistoryResult {
            items: vec![PromptHistoryItem { session_id: "s1".into(), seq: 4, ts: 9, text: "첫 줄\n둘째 줄".into(), cwd: "/w".into(), title: None, images: vec![] }],
            more: true,
            indexing: false,
        };
        let v = result_json(&r);
        assert_eq!(v["items"][0]["text"], "첫 줄\n둘째 줄");
        assert_eq!((v["more"].as_bool(), v["items"][0]["seq"].as_u64()), (Some(true), Some(4)));
        assert!(v["items"][0].get("images").is_none(), "그림이 없으면 칸이 없다");
        let r = PromptHistoryResult {
            items: vec![PromptHistoryItem {
                images: vec![ResourceLink { name: "Image #1".into(), uri: "file:///s/images/1.png".into(), mime_type: Some("image/png".into()) }],
                ..r.items[0].clone()
            }],
            ..r
        };
        assert_eq!(result_json(&r)["items"][0]["images"], serde_json::json!([{ "name": "Image #1", "uri": "file:///s/images/1.png", "mime_type": "image/png" }]));
    }
}
