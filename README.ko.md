# porchr-ui

[English](README.md) · 한국어

porchr-ui는 [porchr](https://github.com/porchr/porchr)의 터미널 UI다. 코딩 에이전트 CLI를 그 CLI의 UI 없이 돌리는 porchr 코어에 붙어서, 모든 에이전트의 대화를 한 모양으로 그린다. 에이전트는 Claude Code, Grok, Antigravity, 그리고 시험판 Codex다.

**porchr-ui는 엔진이다:** 대화 글과 입력 글을 그린다. 그 둘레의 화면(배치, 세션 트리, 상태 줄, 답 창, 떠 있는 창, 테마)은 화면 묶음 [porchr-code](https://github.com/porchr/porchr-code)가, 키는 조작 플러그인 하나가 정한다: nvim식 [porchr-nvim](https://github.com/porchr/porchr-nvim)(기본)이나 porchr-code의 normal 조작(Claude Code처럼 모드 없이).

## 설치

[porchr를 설치하면](https://github.com/porchr/porchr/blob/main/README.ko.md#설치) porchr-ui·porchr-nvim·porchr-code가 켜진 채로 깔린다.

소스에서 빌드하려면 네 저장소를 나란히 받는다 (porchr-ui는 코어의 crate를 `../porchr`에서 쓰고, 시험은 `../porchr-nvim`·`../porchr-code`를 읽는다). Rust 1.85 이상.

```sh
git clone https://github.com/porchr/porchr
git clone https://github.com/porchr/porchr-ui
git clone https://github.com/porchr/porchr-nvim
git clone https://github.com/porchr/porchr-code
cd porchr-ui
cargo build && cargo test
```

## 실행

```sh
porchr ui [SESSION] [OPTIONS]
```

`porchr ui`는 `porchr-ui`를 실행하고 인자를 그대로 넘긴다 (`porchr-ui --help`에 다 나온다). 코어가 돌고 있지 않으면 porchr-ui가 띄운다.

| 인자 | 하는 일 |
|---|---|
| `SESSION` | 붙을 세션 id (겹치지 않으면 앞 4글자 이상) |
| `--cwd <폴더>` | welcome에서 여는 새 세션의 작업 폴더 (기본 `.`) |
| `--plugin <폴더\|파일.lua>` | 이 Lua 플러그인을 읽는다 (여러 번 줄 수 있다) |
| `--no-keymap` | 조작 플러그인을 읽지 않는다: 내장 키맵 |

세션 없이 켜면 시작 화면이 뜬다: `f` 세션 찾기, `c` 캔버스 찾기, `s` Restore (이 폴더에서 지난번 닫을 때의 탭·window), `r` 최근 세션, `n` 새 세션 (첫 글을 쓴다), `/` 세션 글 찾기, `e` 세션 트리, `q` 나가기.

키는 조작 플러그인이 정한다: [porchr-nvim](https://github.com/porchr/porchr-nvim/blob/main/README.ko.md), [porchr-code](https://github.com/porchr/porchr-code/blob/main/README.ko.md) (normal 조작).

## 설정

- `~/.config/porchr/config.toml`: porchr-ui는 맨 위 `lang`과 `[ui]` 표를 읽는다. 모든 키: [설정 문서](https://github.com/porchr/porchr/blob/main/docs/config.ko.md)
- `~/.config/porchr/init.lua`: 플러그인 뒤에 읽으니 이 파일이 이긴다. 예: `porchr.keymap.set("normal", "Q", "agent.cancel", "턴 멈추기")`

tmux 안에서는 그림·데스크톱 알림·Cmd+V 화면 갈무리·터미널이 여는 링크를 위해 이 줄을 넣는다 (마지막 줄은 Ghostty용, 다른 터미널은 그 `TERM`). 없어도 porchr는 돈다. tmux·Ghostty 줄 전부: [추천 설정 한눈에](docs/guide.ko.md#추천-설정-한눈에).

```
set -g allow-passthrough on
set -g focus-events on
set -as terminal-features ',xterm-ghostty:hyperlinks'
```

## 더 보기

- [자세한 안내서](docs/guide.ko.md): 화면 배치, 내장 키, 모든 기능, 터미널과 tmux, 플러그인 찾기
- [플러그인 API](docs/plugin-api.ko.md) (플러그인 API 3. 안정판이라고 밝히기 전까지는 바뀔 수 있다)
- [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md)

## 라이선스

Apache-2.0. [LICENSE](LICENSE)를 본다. Neovim·Vim에서 가져온 코드는 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
