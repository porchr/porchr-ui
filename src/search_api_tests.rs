//! 세션 찾기·이름 바꾸기 창이 읽는 것·부르는 동작 시험 (로드맵 UP-6c, search_api.rs, ADR-0039): `porchr.fetch("search")`, 찾은 결과로 가기
//! `search.go{hit}`, 세션 이름 `session.title.set{id, title?}`
use super::*;

const PLUGIN: &str = r#"
  function call(name, args)
    local ok, err = pcall(porchr.action, name, args)
    return tostring(ok) .. ":" .. tostring(err)
  end
"#;

fn host() -> (crate::plugin::tests::Loaded, UiState) {
    let mut l = crate::plugin::tests::plugin_src(PLUGIN).expect("읽기");
    let mut st = UiState::new("s1".into(), "/".into(), None);
    l.host.start(&mut st);
    (l, st)
}

fn run(h: &mut PluginHost, st: &mut UiState, src: &str) -> (String, Vec<Effect>) {
    h.push_state(st);
    let r = h.lua.load(src).eval::<String>().unwrap();
    (r, h.drain(st))
}

/// search.go: 다른 세션의 결과면 그 세션으로 바꾸고 그 seq가 오면 간다 (fetch가 준 표 그대로), 이 세션이면 바꾸지 않는다
#[test]
fn search_go_switches_to_the_hit_session_and_waits_for_its_seq() {
    let (mut l, mut st) = host();
    let hit = r#"{ session_id = "s2", seq = 5, kind = "user", ts = 1, cwd = "/w", snippet = "코끼리", matches = { { start = 0, ["end"] = 3 } } }"#;
    let (r, e) = run(&mut l.host, &mut st, &format!(r#"return call("search.go", {{ hit = {hit} }})"#));
    assert_eq!(r, "true:nil");
    assert_eq!(e, vec![Effect::SwitchSession("s2".into())]);
    let p = st.pending_hit.clone().expect("간다");
    assert_eq!((p.session_id.as_str(), p.seq, p.kind, p.matches.len()), ("s2", Some(5), porchr_proto::rpc::SearchKind::User, 1));
    let (r, e) = run(&mut l.host, &mut st, r#"return call("search.go", { hit = { session_id = "s1", seq = 2 } })"#);
    assert_eq!((r.as_str(), e.len()), ("true:nil", 0), "이 세션이면 바꾸지 않는다");
    assert_eq!(st.pending_hit.as_ref().map(|h| h.seq), Some(Some(2)), "그 seq가 오면 간다");
    let (r, _) = run(&mut l.host, &mut st, r#"return call("search.go", { hit = { seq = 2 } })"#);
    assert!(r.starts_with("false:"), "세션이 없으면 오류: {r}");
    let (r, _) = run(&mut l.host, &mut st, r#"return call("search.go")"#);
    assert!(r.starts_with("false:") && r.contains("hit"), "hit이 빠졌다: {r}");
}

/// session.title.set: 그 세션 이름 (title이 없으면 자동 이름으로), title은 글
#[test]
fn session_title_set_renames_or_reverts_to_the_automatic_name() {
    let (mut l, mut st) = host();
    let (r, e) = run(&mut l.host, &mut st, r#"return call("session.title.set", { id = "s9", title = "새 이름" })"#);
    assert_eq!(r, "true:nil");
    assert_eq!(e, vec![Effect::RenameSession { session_id: "s9".into(), title: Some("새 이름".into()) }]);
    let (_, e) = run(&mut l.host, &mut st, r#"return call("session.title.set", { id = "s9" })"#);
    assert_eq!(e, vec![Effect::RenameSession { session_id: "s9".into(), title: None }], "title이 없으면 자동 이름으로");
    let (r, e) = run(&mut l.host, &mut st, r#"return call("session.title.set", { id = "s9", title = 3 })"#);
    assert!(r.starts_with("false:") && e.is_empty(), "title은 글: {r}");
}

/// porchr.fetch("search"): 코어에 묻는 일 (답은 app이 search.query로 받아 콜백에)
#[test]
fn fetch_search_asks_the_core() {
    let (mut l, mut st) = host();
    let (_, e) = run(&mut l.host, &mut st, r#"porchr.fetch("search", { query = "코끼리", cwd = "/w" }, function() end); return """#);
    match e.as_slice() {
        [Effect::Fetch { name, args, .. }] => {
            assert_eq!(name, "search");
            let p = crate::search_api::params(args).unwrap();
            assert_eq!((p.query.as_str(), p.cwd.as_deref()), ("코끼리", Some("/w")));
        }
        other => panic!("{other:?}"),
    }
}

/// 안내 글의 키 이름: 내장 키맵이 화면 플러그인 동작에 묶은 키(Ctrl+O 세션 고르기)는 그 동작을 등록한 플러그인이 있을 때만 (없으면 그 키는
/// 알리기만 한다: 안내 글이 권하지 않는다, 로드맵 UP-6c 검토 R2)
#[test]
fn builtin_key_names_of_screen_actions_follow_registration() {
    let (l, st) = host();
    let _ = l;
    assert_eq!(st.hint_named("session.pick", "가기"), "", "등록한 플러그인이 없으면 안내하지 않는다");
    let mut l = crate::plugin::tests::plugin_src(r#"porchr.action.register("session.pick", function() end)"#).unwrap();
    let mut st = UiState::new("s1".into(), "/".into(), None);
    l.host.start(&mut st);
    assert_eq!(st.hint_named("session.pick", "가기"), " (Ctrl+O 가기)");
}

/// porchr.str.lower·trim: 유니코드 대소문자·빈칸 (고르기 창의 거르기, 이름 바꾸기, 로드맵 UP-6c 검토 R6)
#[test]
fn str_lower_and_trim_are_unicode() {
    let (mut l, mut st) = host();
    let (r, _) = run(&mut l.host, &mut st, r#"return porchr.str.lower("ÉÄ Ａb") .. "|" .. porchr.str.trim("\u{3000} 이름 \n")"#);
    assert_eq!(r, "éä ａb|이름");
}
