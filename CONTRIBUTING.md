# Contributing · 기여하기

The rules for all three repositories (philosophy, where a change goes, commits, license) are in [porchr's CONTRIBUTING.md](https://github.com/porchr/porchr/blob/main/CONTRIBUTING.md). This page has only what is particular to porchr-ui.

세 저장소에 같은 규칙(철학, 어디에 넣나, 커밋, 라이선스)은 [porchr의 CONTRIBUTING.md](https://github.com/porchr/porchr/blob/main/CONTRIBUTING.md)에 있다. 여기에는 porchr-ui에만 있는 것만 둔다.

## Building and testing · 빌드와 시험

porchr-ui builds against the core crates in `../porchr`, and its screen tests load the default plugin from `../porchr-nvim`. Clone the three side by side.

porchr-ui는 `../porchr`의 코어 crate로 빌드하고, 화면 시험은 `../porchr-nvim`의 기본 플러그인을 읽는다. 셋을 나란히 받는다.

```sh
cargo build && cargo test          # unit tests (pinned to Korean text) and the check that every text has both languages
bash tests/ui_tmux.sh              # screen tests in a separate tmux server with a fake claude (needs tmux, python3, and porchr built in ../porchr)
sh tests/vim_expect.sh             # regenerate tests/vim/nvim.jsonl and screen.jsonl, the expected results of the nvim parity tests, with `nvim --headless --clean`
```

- **Features here, keys in the plugin** ([ADR-0016](https://github.com/porchr/porchr/blob/main/docs/adr/0016-ui-plugin-boundary.md)): a new behavior is an action in porchr-ui (listed in the top comment of `src/plugin.rs`) and a key in porchr-nvim. The built-in keymap is the small modeless fallback for when no plugin is loaded.
- **vim behavior** is checked against real nvim: add the text and keys to `tests/vim/cases.txt` (screen scrolling: `tests/vim/screen.txt`) run `tests/vim_expect.sh`, and commit the regenerated `tests/vim/nvim.jsonl` and `screen.jsonl` with it (`cargo test` reads only that file, no nvim needed). If porchr-ui differs from nvim on purpose, say why in the case file.
- **Text** goes in `locales/<module>.yml` with both `en` and `ko`. Unit tests run in Korean; the English scenes of `tests/ui_tmux.sh` check the English screen.
- **The vendored crossterm** (`vendor/crossterm/`, MIT) carries one patch, described in `vendor/crossterm/PORCHR.md`. Keep changes there to that patch.

- **기능은 여기, 키는 플러그인에** ([ADR-0016](https://github.com/porchr/porchr/blob/main/docs/adr/0016-ui-plugin-boundary.md)): 새 동작은 porchr-ui의 동작(`src/plugin.rs` 맨 위 주석의 목록)과 porchr-nvim의 키 하나다. 내장 키맵은 플러그인이 없을 때 쓰는 모드 없는 최소판이다
- **vim 동작**은 진짜 nvim과 맞댄다: 글과 키를 `tests/vim/cases.txt`(화면 스크롤은 `tests/vim/screen.txt`)에 더하고 `tests/vim_expect.sh`를 돌려 다시 만든 `tests/vim/nvim.jsonl`·`screen.jsonl`을 같이 커밋한다 (`cargo test`는 nvim 없이 그 파일만 읽는다). 일부러 nvim과 다르게 하면 그 까닭을 그 파일에 적는다
- **글**은 `locales/<모듈>.yml`에 `en`·`ko` 둘 다. 단위 시험은 한국어로 돌고, 영어 화면은 `tests/ui_tmux.sh`의 영어 장면이 본다
- **vendor crossterm**(`vendor/crossterm/`, MIT)에는 고친 곳이 하나 있다 (`vendor/crossterm/PORCHR.md`). 그 밖은 바꾸지 않는다
