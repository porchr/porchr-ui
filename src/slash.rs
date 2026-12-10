//! 입력창 슬래시 명령 중 porchr가 맡는 것 (`porchr.slash.register`). 조작·화면은 플러그인 몫이라 명령 이름 → porchr 동작의 표는 화면
//! 묶음(porchr-code)이 엔진에 알린다. 입력창에서 보낸 글이 그 명령이면 엔진은 에이전트에 보내지 않고 그 동작을 부른다 (턴이 도는 중에도).
//! 슬래시 메뉴에는 그 명령이 `(porchr)` 표시로 보이고, 같은 이름의 에이전트 명령은 가린다. 표에 없는 명령은 그대로 에이전트에 간다
//! (그 CLI가 모르는 명령이면 그 CLI의 글이 그대로 보인다)

use serde_json::{Map, Value};

/// porchr가 맡는 슬래시 명령 하나
#[derive(Debug, Clone, PartialEq)]
pub struct SlashCommand {
    /// `/` 없는 이름
    pub name: String,
    /// 다른 이름 (`/` 없이)
    pub aliases: Vec<String>,
    /// 부를 동작: 플러그인이 등록한 동작, 인자를 받는 엔진 동작, 엔진 동작, 화면 플러그인 동작 (`porchr.action`과 같은 차례로 찾는다)
    pub action: String,
    /// 동작에 늘 줄 인자
    pub args: Map<String, Value>,
    /// 명령 뒤 글을 넣을 인자 칸. 없으면 명령 뒤에 글이 있을 때 맡지 않는다 (그 글은 에이전트에 그대로)
    pub arg: Option<String>,
    /// 슬래시 메뉴의 설명
    pub desc: String,
    /// 슬래시 메뉴의 인자 힌트 (`[model]`)
    pub hint: Option<String>,
}

impl SlashCommand {
    /// 이름이나 다른 이름이 이것인가 (`/` 없이, 대소문자 그대로)
    pub fn named(&self, name: &str) -> bool {
        self.name == name || self.aliases.iter().any(|a| a == name)
    }
}

/// 보낼 글이 porchr가 맡는 명령이면 (그 명령, 동작에 줄 인자). 글 앞뒤 빈칸은 뺀다. 명령 이름은 그대로 맞아야 한다 (`/models`는
/// `/model`이 아니다). 인자는 `args`에 명령 뒤 글(앞뒤 빈칸 뺀)을 `arg` 칸으로 더한 표, 둘 다 없으면 없다 (인자 없이 부른다).
/// `arg`가 있으면 명령 뒤 글이 없어도 표다 (빈 표). 뒤에 글이 있는데 `arg`가 없으면 맡지 않는다
pub fn find<'a>(cmds: &'a [SlashCommand], text: &str) -> Option<(&'a SlashCommand, Option<Value>)> {
    let text = text.trim();
    let (head, rest) = match text.find(char::is_whitespace) {
        Some(i) => (&text[..i], text[i..].trim()),
        None => (text, ""),
    };
    let name = head.strip_prefix('/')?;
    let cmd = cmds.iter().find(|c| c.named(name))?;
    if !rest.is_empty() && cmd.arg.is_none() {
        return None;
    }
    let mut args = cmd.args.clone();
    if let (Some(k), false) = (&cmd.arg, rest.is_empty()) {
        args.insert(k.clone(), Value::String(rest.to_string()));
    }
    let args = (cmd.arg.is_some() || !args.is_empty()).then_some(Value::Object(args));
    Some((cmd, args))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cmd(name: &str, action: &str, args: Value, arg: Option<&str>, aliases: &[&str]) -> SlashCommand {
        SlashCommand {
            name: name.into(),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
            action: action.into(),
            args: args.as_object().cloned().unwrap_or_default(),
            arg: arg.map(String::from),
            desc: String::new(),
            hint: None,
        }
    }

    /// 이름·다른 이름이 그대로 맞을 때만, 인자: 늘 주는 칸 + 명령 뒤 글의 칸, 둘 다 없으면 없다. 뒤에 글이 있는데 받을 칸이 없으면 맡지 않는다
    #[test]
    fn a_command_is_found_by_its_exact_name_and_takes_the_rest_as_its_arg() {
        let cmds = vec![
            cmd("model", "session.spec", json!({}), Some("model"), &[]),
            cmd("login", "agent.login", json!({}), None, &[]),
            cmd("plan", "session.spec.set", json!({ "permission_mode": "plan" }), None, &[]),
            cmd("resume", "session.adopt", json!({}), Some("text"), &["continue"]),
        ];
        let got = |t: &str| find(&cmds, t).map(|(c, a)| (c.action.clone(), a));
        assert_eq!(got("/model"), Some(("session.spec".into(), Some(json!({})))), "받을 칸이 있으면 글이 없어도 빈 표");
        assert_eq!(got("  /model   sonnet 5 "), Some(("session.spec".into(), Some(json!({ "model": "sonnet 5" })))));
        assert_eq!(got("/login"), Some(("agent.login".into(), None)), "인자 없이");
        assert_eq!(got("/login now"), None, "받을 칸이 없는데 뒤에 글이 있으면 에이전트에 그대로");
        assert_eq!(got("/plan"), Some(("session.spec.set".into(), Some(json!({ "permission_mode": "plan" })))));
        assert_eq!(got("/plan 이걸 계획해줘"), None);
        assert_eq!(got("/continue abc"), Some(("session.adopt".into(), Some(json!({ "text": "abc" })))), "다른 이름");
        assert_eq!(got("/models"), None);
        assert_eq!(got("/Model"), None, "대소문자 그대로");
        assert_eq!(got("이 /model 은"), None, "글 가운데는 아니다");
        assert_eq!(got("/compact"), None, "표에 없는 명령");
    }
}
