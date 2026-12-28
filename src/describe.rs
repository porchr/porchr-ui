//! 도구 호출을 사람이 읽는 글로 바꾼다. 도구 블록과 권한 창이 같이 쓴다.
//! 무엇을 하려는지는 `rawInput`(에이전트가 준 입력)에서 먼저 찾고, 없으면 ACP `content`의 diff에서 찾는다.
//! diff·도구 카드를 꾸미는 것은 뒤로 미뤘다. 여기서는 한 줄 요약만 낸다.

use porchr_proto::{Diff, ToolKind};
use serde_json::Value;

/// 도구 호출에서 요약에 쓰는 부분
pub struct ToolView<'a> {
    pub name: Option<&'a str>,
    pub kind: Option<ToolKind>,
    pub raw_input: Option<&'a Value>,
    pub diffs: &'a [Diff],
}

impl ToolView<'_> {
    fn input(&self, key: &str) -> Option<&str> {
        self.raw_input.and_then(|i| i.get(key)).and_then(Value::as_str)
    }

    fn is(&self, name: &str, kind: ToolKind) -> bool {
        match self.name {
            Some(n) => n == name,
            None => self.kind == Some(kind),
        }
    }

    /// Bash 명령 (여러 줄일 수 있다)
    pub fn command(&self) -> Option<&str> {
        if self.is("Bash", ToolKind::Execute) {
            self.input("command")
        } else {
            None
        }
    }

    /// 에이전트가 허락을 청하며 준 까닭
    pub fn reason(&self) -> Option<String> {
        self.input("reason").filter(|r| !r.trim().is_empty()).map(|r| t!("describe.reason", reason = r.replace('\n', "⏎")).into())
    }

    /// 허용할지 판단할 수 있게, 무엇을 하려는지 한 줄로. 에이전트가 까닭을 줬으면 다음 줄에
    pub fn detail(&self) -> String {
        let one = |s: &str| s.replace('\n', "⏎");
        let because = |what: String| match self.reason() {
            // 까닭을 앞에: 뒤에 붙으면 줄 수 한도에 잘린다 (명령은 제목에도 다 있다)
            Some(r) => format!("{r}\n{what}"),
            None => what,
        };
        let more = || if self.diffs.len() > 1 { t!("describe.edit_more", n = self.diffs.len() - 1).into() } else { String::new() };
        let diff = self.diffs.first();
        if self.name == Some("Write") || (self.name.is_none() && diff.is_some_and(|d| d.old_text.is_none())) {
            if let Some(c) = self.input("content").or(diff.map(|d| d.new_text.as_str())) {
                return because(t!("describe.write_content", more = more(), content = one(c)).into());
            }
        }
        if matches!(self.name, Some("Edit" | "MultiEdit")) || (self.name.is_none() && diff.is_some_and(|d| d.old_text.is_some())) {
            let old = self.input("old_string").or(diff.and_then(|d| d.old_text.as_deref()));
            let new = self.input("new_string").or(diff.map(|d| d.new_text.as_str()));
            if let (Some(o), Some(n)) = (old, new) {
                return because(t!("describe.edit_change", old = one(o), new = one(n), more = more()).into());
            }
        }
        if let Some(c) = self.command() {
            return because(t!("describe.command", command = one(c)).into());
        }
        match self.raw_input {
            Some(v) if !v.is_null() && v.as_object().is_none_or(|o| !o.is_empty()) => v.to_string(),
            _ => String::new(),
        }
    }

    /// diff를 한 줄로: "새 내용 3줄", "-2 +3줄". diff가 없으면 None
    pub fn diff_summary(&self) -> Option<String> {
        if self.diffs.is_empty() {
            return None;
        }
        let lines = |s: &str| s.lines().count().max(usize::from(!s.is_empty()));
        if self.diffs.iter().all(|d| d.old_text.is_none()) {
            let n: usize = self.diffs.iter().map(|d| lines(&d.new_text)).sum();
            return Some(t!("describe.diff_new", n = n).into());
        }
        let old: usize = self.diffs.iter().map(|d| d.old_text.as_deref().map(lines).unwrap_or(0)).sum();
        let new: usize = self.diffs.iter().map(|d| lines(&d.new_text)).sum();
        let places = if self.diffs.len() > 1 { t!("describe.diff_places", n = self.diffs.len()).into() } else { String::new() };
        Some(t!("describe.diff_change", old = old, new = new, places = places).into())
    }
}

/// 비어 있지 않은 첫 줄
pub fn first_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).find(|l| !l.is_empty())
}

/// 작업 폴더 안의 경로는 줄여 쓴다 (코어가 이미 줄여 주지만, 에이전트의 작업 폴더와 UI가 아는 폴더가 다를 수 있다)
pub fn shorten(text: &str, cwd: &str) -> String {
    let cwd = cwd.trim_end_matches('/');
    if cwd.is_empty() {
        return text.to_string();
    }
    text.replace(&format!("{cwd}/"), "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn view<'a>(name: &'a str, input: &'a Value, diffs: &'a [Diff]) -> ToolView<'a> {
        ToolView { name: Some(name), kind: None, raw_input: Some(input), diffs }
    }

    #[test]
    fn detail_like_p0() {
        let w = json!({"file_path": "/a/b.txt", "content": "한 줄\n두 줄"});
        assert_eq!(view("Write", &w, &[]).detail(), "쓸 내용: 한 줄⏎두 줄");
        let e = json!({"file_path": "/a/b.txt", "old_string": "x", "new_string": "y"});
        assert_eq!(view("Edit", &e, &[]).detail(), "바꿀 것: x → y");
        let b = json!({"command": "ls -la\npwd"});
        assert_eq!(view("Bash", &b, &[]).detail(), "명령: ls -la⏎pwd");
        assert_eq!(view("Read", &json!({"file_path": "/a"}), &[]).detail(), r#"{"file_path":"/a"}"#);
        assert_eq!(view("Read", &json!({}), &[]).detail(), "");
    }

    /// 에이전트가 허락을 청하며 준 까닭 (Codex: 샌드박스 밖에서 돌리려는 까닭)
    #[test]
    fn the_reason_for_asking_is_shown() {
        let run = json!({"command": "npm i", "cwd": "/w", "reason": "의존성을\n받아야 한다"});
        assert_eq!(ToolView { name: None, kind: Some(ToolKind::Execute), raw_input: Some(&run), diffs: &[] }.detail(), "까닭: 의존성을⏎받아야 한다\n명령: npm i");
        let d = [Diff { path: "/etc/x".into(), old_text: None, new_text: "a".into() }];
        let edit = json!({"reason": "폴더 밖이다", "grantRoot": null});
        assert_eq!(ToolView { name: None, kind: Some(ToolKind::Edit), raw_input: Some(&edit), diffs: &d }.detail(), "까닭: 폴더 밖이다\n쓸 내용: a");
        let two = [d[0].clone(), Diff { path: "/etc/y".into(), old_text: Some("b".into()), new_text: "c".into() }];
        assert_eq!(ToolView { name: None, kind: Some(ToolKind::Edit), raw_input: None, diffs: &two }.detail(), "쓸 내용 (외 1곳): a", "더 있다는 것");
        let none = json!({"command": "ls", "reason": ""});
        assert_eq!(ToolView { name: None, kind: Some(ToolKind::Execute), raw_input: Some(&none), diffs: &[] }.detail(), "명령: ls");
    }

    #[test]
    fn detail_from_diff_without_raw_input() {
        let d = [Diff { path: "/a".into(), old_text: Some("old".into()), new_text: "new".into() }];
        let v = ToolView { name: None, kind: Some(ToolKind::Edit), raw_input: None, diffs: &d };
        assert_eq!(v.detail(), "바꿀 것: old → new");
        assert_eq!(v.diff_summary().as_deref(), Some("-1 +1줄"));
        let d = [Diff { path: "/a".into(), old_text: None, new_text: "a\nb\nc".into() }];
        let v = ToolView { name: None, kind: Some(ToolKind::Edit), raw_input: None, diffs: &d };
        assert_eq!(v.detail(), "쓸 내용: a⏎b⏎c");
        assert_eq!(v.diff_summary().as_deref(), Some("새 내용 3줄"));
    }

    #[test]
    fn shorten_and_first_line() {
        assert_eq!(shorten("Write /work/sandbox/target.txt", "/work/sandbox"), "Write target.txt");
        assert_eq!(shorten("Write /work/sandbox/target.txt", "/work/sandbox/"), "Write target.txt");
        assert_eq!(shorten("Read /etc/hosts", "/work"), "Read /etc/hosts");
        assert_eq!(first_line("\n  \n 둘째 줄\n셋째"), Some("둘째 줄"));
        assert_eq!(first_line(""), None);
    }
}
