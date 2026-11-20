# Contributing · 기여하기

The rules for all the code repositories (philosophy, where a change goes, commits, license) are in [porchr's CONTRIBUTING.md](https://github.com/porchr/porchr/blob/main/CONTRIBUTING.md). This page has only what is particular to porchr-ui.

모든 코드 저장소에 같은 규칙(철학, 어디에 넣나, 커밋, 라이선스)은 [porchr의 CONTRIBUTING.md](https://github.com/porchr/porchr/blob/main/CONTRIBUTING.md)에 있다. 여기에는 porchr-ui에만 있는 것만 둔다.

## Building and testing · 빌드와 시험

porchr-ui builds against the core crates in `../porchr`, and its unit tests and screen tests load the default keymap plugin from `../porchr-nvim` and the screen bundle from `../porchr-code`. Clone the four side by side.

porchr-ui는 `../porchr`의 코어 crate로 빌드하고, 단위 시험과 화면 시험은 기본 조작 플러그인을 `../porchr-nvim`에서, 화면 묶음을 `../porchr-code`에서 읽는다. 넷을 나란히 받는다.

```sh
cargo build && cargo test          # unit tests (pinned to Korean text) and the check that every text has both languages
bash tests/ui_tmux.sh              # screen tests in a separate tmux server with a fake claude (needs tmux, python3, and porchr built in ../porchr)
sh tests/vim_expect.sh             # regenerate tests/vim/nvim.jsonl and screen.jsonl, the expected results of the nvim parity tests, with `nvim --headless --clean`
```

- **Where a change goes** ([ADR-0039](https://github.com/porchr/porchr/blob/main/docs/adr/0039-ui-engine-plugin-screens.md)): porchr-ui is the engine. Features go here: actions (everything that goes to the core), reading APIs for plugins, the conversation and input text, and what porchr-ui guards before an answer, a deletion or the first-run choice is taken (with the minimal windows for when no plugin shows them). Screens go in the screen bundle [porchr-code](https://github.com/porchr/porchr-code): layout, session tree, context board, status lines, answer pane, confirm, notification and picker windows, theme. Keys go in a keymap plugin ([porchr-nvim](https://github.com/porchr/porchr-nvim), porchr-code's `keymap`). The built-in keymap is the small modeless fallback for when no keymap plugin is loaded.
- **The plugin API** is described in [docs/plugin-api.md](docs/plugin-api.md) and [docs/plugin-api.ko.md](docs/plugin-api.ko.md). A change to the API (a function, an `on_ui` kind, a field of a reading table, an action name) changes both documents in the same commit.
- **vim behavior** is checked against real nvim: add the text and keys to `tests/vim/cases.txt` (screen scrolling: `tests/vim/screen.txt`) run `tests/vim_expect.sh`, and commit the regenerated `tests/vim/nvim.jsonl` and `screen.jsonl` with it (`cargo test` reads only that file, no nvim needed). If porchr-ui differs from nvim on purpose, say why in the case file.
- **Text** goes in `locales/<module>.yml` with both `en` and `ko`. Unit tests run in Korean; the English scenes of `tests/ui_tmux.sh` check the English screen.
- **The vendored crossterm** (`vendor/crossterm/`, MIT) carries one patch, described in `vendor/crossterm/PORCHR.md`. Keep changes there to that patch.

- **어디에 넣나** ([ADR-0039](https://github.com/porchr/porchr/blob/main/docs/adr/0039-ui-engine-plugin-screens.md)): porchr-ui는 엔진이다. 기능은 여기에: 동작(코어에 가는 일 전부), 플러그인이 쓰는 읽기 API, 대화 글과 입력 글, 답·지우기·처음 실행 창의 고르기를 받기 전에 porchr-ui가 지키는 것 (그것을 보이는 플러그인이 없을 때의 최소판 창도). 화면은 화면 묶음 [porchr-code](https://github.com/porchr/porchr-code)에: 배치, 세션 트리, 맥락 보드, 상태 줄, 답 창, 확인·알림·고르기 창, 테마. 키는 조작 플러그인에 ([porchr-nvim](https://github.com/porchr/porchr-nvim), porchr-code의 `keymap`). 내장 키맵은 조작 플러그인이 없을 때 쓰는 모드 없는 최소판이다
- **플러그인 API** 설명은 [docs/plugin-api.ko.md](docs/plugin-api.ko.md)와 [docs/plugin-api.md](docs/plugin-api.md)에 있다. API를 바꾸면(함수, `on_ui` 종류, 읽기 표의 칸, 동작 이름) 같은 커밋에서 두 문서도 고친다
- **vim 동작**은 진짜 nvim과 맞댄다: 글과 키를 `tests/vim/cases.txt`(화면 스크롤은 `tests/vim/screen.txt`)에 더하고 `tests/vim_expect.sh`를 돌려 다시 만든 `tests/vim/nvim.jsonl`·`screen.jsonl`을 같이 커밋한다 (`cargo test`는 nvim 없이 그 파일만 읽는다). 일부러 nvim과 다르게 하면 그 까닭을 그 파일에 적는다
- **글**은 `locales/<모듈>.yml`에 `en`·`ko` 둘 다. 단위 시험은 한국어로 돌고, 영어 화면은 `tests/ui_tmux.sh`의 영어 장면이 본다
- **vendor crossterm**(`vendor/crossterm/`, MIT)에는 고친 곳이 하나 있다 (`vendor/crossterm/PORCHR.md`). 그 밖은 바꾸지 않는다
