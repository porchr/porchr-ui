# crossterm 0.28.1 (porchr-ui 패치판)

crates.io의 crossterm 0.28.1을 그대로 옮기고(줄 끝 CRLF는 LF로) 파서 한 곳을 고쳤다. porchr-ui `Cargo.toml`의 `[patch.crates-io]`가 이것을 쓴다 (ratatui 0.29가 쓰는 crossterm도 이것이 된다).

- 옮긴 것: `src/`, `Cargo.toml`, `LICENSE`(MIT), `README.md`. `Cargo.toml`은 두 곳을 고쳤다: `[[example]]` 줄을 뺐다(`examples/`를 옮기지 않았다), `[lints.rust] warnings = "allow"`·`[lints.clippy] all = "allow"`를 더했다(crates.io에서 받을 때 cargo가 거는 `--cap-lints`처럼 이 crate의 경고를 감춘다)
- 고친 곳: `src/event/sys/unix/parse.rs` `parse_csi_special_key_code`의 `first == 27` 갈래와 시험 `test_parse_csi_modify_other_keys`. 표시는 `porchr patch`
- 까닭 (한글 입력 상태의 Ctrl 키, 2026-11-08): xterm modifyOtherKeys 모양 `CSI 27 ; 수식 ; 코드 ~`를 원래 crossterm은 읽지 못하고 버린다 (crossterm master도 같다, 2026-11-08 확인). tmux 3.5a는 `extended-keys-format`의 기본값 `xterm`으로 이 모양을 보낸다. porchr-ui가 키보드 확장(kitty)을 못 쓸 때(tmux 안) modifyOtherKeys 1을 요청하면 한글 상태의 Ctrl+ㅜ가 `CSI 27;5;12636~`로, Shift+Enter가 `CSI 27;2;13~`로 온다 (Ctrl+글자·Alt+키·Tab·Esc가 아닌 수식 키가 모두 이 모양이다: Shift+Tab `27;2;9~`, Ctrl+1 `27;5;49~` …). 같은 뜻의 `CSI 코드 ; 수식 u`로 바꿔 원래 있던 해석에 넘긴다
- 앞으로: 같은 모양을 읽는 고침이 crossterm에 PR로 올라가 있다 ([crossterm-rs/crossterm#1182](https://github.com/crossterm-rs/crossterm/pull/1182)). 이 폴더와 `[patch.crates-io]`는 modifyOtherKeys 요청과 같이 지울 예정이다
- 판을 올릴 때: ratatui가 새 crossterm을 쓰면 이 폴더를 새 판으로 바꾸고 같은 갈래를 다시 넣는다. 원래 crossterm이 이 모양을 읽게 되면 이 폴더와 `[patch.crates-io]`를 지운다. 시험: 이 폴더에서 `cargo test --lib --features events,bracketed-paste modify_other` (dev 의존을 받는다. 생기는 `Cargo.lock`·`target`은 git이 무시한다), porchr-ui의 `src/termkeys.rs` 시험, `tests/ui_tmux.sh`의 "한글 상태 Ctrl" 장면
