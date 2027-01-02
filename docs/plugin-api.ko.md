# porchr-ui 플러그인 API 3

[English](plugin-api.md) · 한국어

porchr-ui는 porchr의 그리는 엔진이다. 화면(배치, 세션 트리, 상태 줄, 답 창, 확인 창·알림 창, 고르기 창, which-key 창, 자동완성 메뉴, 찾기 줄, 테마)은 Lua 플러그인이고, 키는 조작 플러그인 하나가 정한다. 이 문서는 그 플러그인을 만드는 사람을 위한 설명이다.

**API는 안정판이라고 밝힐 때까지 바뀔 수 있다.** porchr-ui는 매니페스트에 `api = 3`이라고 적힌 플러그인만 읽는다. 안정 약속, 플러그인 등록, 설치 명령은 나중 일이다.

기본 플러그인이 좋은 예다: 화면 묶음 [porchr-code](https://github.com/porchr/porchr-code) (위의 화면 전부와 normal 조작 `porchr-code.keymap`), [porchr-nvim](https://github.com/porchr/porchr-nvim) (nvim 조작).

## 차례

1. [바탕](#바탕)
2. [플러그인과 읽기](#플러그인과-읽기)
3. [옵션 `porchr.opt`](#옵션-porchropt)
4. [모드 `porchr.mode`](#모드-porchrmode)
5. [키맵 `porchr.keymap`](#키맵-porchrkeymap)
6. [동작 `porchr.action`](#동작-porchraction)
7. [버퍼·줄·조각](#버퍼줄조각)
8. [창 `porchr.win`](#창-porchrwin)
9. [배치 `porchr.layout`](#배치-porchrlayout)
10. [이름표·테마·아이콘 세트](#이름표테마아이콘-세트)
11. [마우스](#마우스)
12. [타이머와 작업](#타이머와-작업)
13. [그림과 소리](#그림과-소리)
14. [이벤트 `porchr.on`, `porchr.on_ui`](#이벤트-porchron-porchron_ui)
15. [읽기](#읽기)
16. [맡기와 porchr-ui가 지키는 것](#맡기와-porchr-ui가-지키는-것)
17. [대화 창 꾸미기 고리](#대화-창-꾸미기-고리)
18. [고르기 자리 `porchr.ui`](#고르기-자리-porchrui)
19. [다시 읽기 `porchr.reload()`](#다시-읽기-porchrreload)
20. [도구](#도구)

## 바탕

- 모든 것이 전역 표 `porchr`에 있다. 플러그인은 이 API만 쓰고 코어에 붙지 않는다.
- **Lua는 이벤트·키·타이머·작업 때 돌고, 프레임마다 돌지 않는다.** 그리는 것은 porchr-ui다. 그리는 중에 부르는 Lua는 꾸미기 고리(17장)뿐이고, 그 결과는 담아 둔다.
- **함수 대부분은 할 일을 쌓는다.** 동작, 포커스 옮기기, 알림, 답은 부른 Lua 함수가 끝난 뒤에 한다. 버퍼와 창(`porchr.buf`, `porchr.win`)은 바로 바뀌어서 방금 쓴 것을 바로 읽을 수 있다.
- **읽기 함수는 사본을 돌려준다.** porchr-ui가 그 함수를 부르기 전에 만든 것이다 (`porchr.state()`, `porchr.sessions()` …). 그 표를 고치지 않는다. 큰 표는 바뀔 때만 다시 만들어서 같은 표가 돌아올 수 있다.
- 표의 칸 이름은 Lua식 `snake_case`다. JSON `null`은 `nil`이다.
- 줄·칸 번호는 따로 적지 않으면 0부터다 (`porchr.completion()`의 줄은 1부터, 흐름 단계 `index`는 1부터).
- 창은 이름(`"tree"`)이나 `porchr.win.open`이 돌려준 번호로 가리킨다. 엔진의 창은 `"input"`(입력창)과 `"transcript"`(대화 창)이다. 배치의 대화 창 자리는 buffer 자리라 엔진이 window 나눔으로 푼다 ([window 나누기·buffer 목록](#window-나누기buffer-목록)): 세션의 대화를 보이는 window가 `"transcript"`, 캔버스를 보이는 window는 `"canvas.<번호>"`이다. `"permission"`(답 창), `"confirm"`, `"setup"`, `"tree"`, `"header"`, `"progress"`, `"tasks"`, `"footer"`는 porchr-ui가 아는 이름이고 그 자리는 플러그인의 Lua 창이 채운다.
- porchr-ui가 보이는 글은 설정 `lang`을 따른다. 플러그인은 `porchr.lang()`으로 자기 글을 고른다.

### API 2에서 바뀐 것

porchr-ui는 매니페스트가 `api = 3`인 플러그인만 읽는다 (2와 3을 같이 읽지 않는다). 옮기거나 없앤 것:

- 화면이 플러그인으로 옮겼다: 세션 트리, 상태 줄들, 답 창, 확인 창·알림 창, 고르기 창들, which-key 창, 자동완성 메뉴, 찾기 줄은 화면 묶음(porchr-code)이 그린다. porchr-ui에는 데이터·동작·지키는 것(16장)이 남는다.
- 없앴다: `porchr.agentline`(진행 줄 글을 프레임마다 부르던 Lua 함수: 진행 줄은 이제 플러그인 창이고 `porchr.status()`·`on_ui("status")`로 그린다), `porchr.statusline`.
- porchr-code 플러그인으로 옮긴 옵션 (이름·기본값·뜻은 그대로): `tree_width`, `tree_open`, `tree_scope`(트리), `hintline`(statusline).
- `side.toggle`은 `tree.toggle`이다. `porchr.state()`의 `tree_open`·`tree_selected`는 없다: `porchr.win.get("tree")`를 쓴다.
- 테마와 `nerd` 아이콘 세트는 엔진에 없다: 플러그인 폴더(`themes/*.toml`, `porchr.icons.set`)에서 온다.

### API 3에서 맥락 보드와 같이 빠진 것

코어에 맥락 보드가 없어졌다 (에이전트는 대신 캔버스를 쓴다: `.porchr/canvas/` 아래 파일). 대신하는 것 없이 빠진 것: `porchr.board()`, `porchr.board_sections()`, `porchr.fetch("board")`, `on_ui("board")`, `porchr.state()`의 `board_count`·`board_error`, 엔진 동작 `board.item.*`·`board.section.*`·`board.copy`, 창 이름 `"board"`와 화면 플러그인 동작 이름 `board.*`(porchr-ui 내장 Ctrl+P), 확인 창 종류 `"board_item"`·`"board_section"`, 찾기 결과 종류 `board`와 칸 `board_item_id`, `tool_summary` 고리의 `board` 칸, 이름표 `BoardTool`. `porchr.transcript.jump`·`peek`·`current_block`은 남는다.

## 플러그인과 읽기

### 매니페스트 `porchr-plugin.toml`

플러그인은 `porchr-plugin.toml`이 든 폴더이거나 `.lua` 파일 하나다.

| 칸 | 뜻 |
|---|---|
| `name` | 플러그인 이름. 화면 묶음 안의 플러그인은 `<묶음>.<폴더>`라고 부른다 (`porchr-code.tree`) |
| `version` | 알림에 보인다 |
| `api` | 플러그인 API 판. `3`이어야 한다. 아니면 알리고 그 플러그인만 건너뛴다 |
| `entry` | 폴더 안의 시작 파일 (기본 `init.lua`). 절대 경로나 `..`는 받지 않는다 |
| `kind` | `"keymap"`(조작 플러그인) · `"screen"` · `"theme"`, 또는 없음. 다른 값은 받지 않는다 |
| `style` | `kind = "keymap"`만: 조작 모양 이름 (`"nvim"`, `"normal"`). 플러그인은 `porchr.style()`로 읽는다 |
| `description` | 한 줄, 또는 `{ en = "…", ko = "…" }`. 처음 실행 창에서 조작 플러그인을 고를 때 보인다 |

모르는 칸은 넘긴다. porchr-code의 화면 플러그인은 `styles = ["nvim", "normal"]`(기본 키를 가진 조작 모양)을 적는데, 이 칸은 매니페스트를 읽는 사람을 위한 것이고 porchr-ui는 읽지 않는다 (화면 플러그인은 읽힐 때 `porchr.style()`로 자기 키를 고른다). 폴더 플러그인의 `lua/`는 `package.path` 앞에 놓여서 `require("porchr_code.tree")`가 `lua/porchr_code/tree.lua`나 `lua/porchr_code/tree/init.lua`를 읽는다. 테마는 플러그인 폴더의 `themes/*.toml`에서 읽는다.

### 화면 묶음 `porchr-bundle.toml`

화면 묶음은 맨 위에 `porchr-bundle.toml`이 있고 안에 플러그인 폴더가 든 폴더다: `name`, `version`, `api`(`3`이어야 한다. 아니면 알리고 묶음을 통째로 건너뛴다), `plugins`(읽을 폴더, 이 차례), `keymaps`(묶음에 든 조작 플러그인 폴더, 고를 때만 읽는다). 기본 묶음은 porchr-code다.

### 어떤 플러그인을 읽나

1. `--no-plugins`: 하나도 읽지 않는다. 화면 묶음도 `init.lua`도: 색 없는 최소판과 내장 키맵.
2. 설정 파일에 `[ui] plugins = [...]`가 있으면 그 목록. 항목은 설치한 플러그인 이름, 묶음 안 조작 플러그인(`porchr-code.keymap`), 경로(플러그인 폴더나 `.lua` 파일).
3. 그 키가 없으면 설치한 `porchr-nvim`. `--plugin`을 주면 켜지 않는다.
4. `--plugin <폴더|파일.lua>`를 그 뒤에 더한다 (여러 번 줄 수 있다).
5. **조작 플러그인은 하나만.** 둘이면 뒤의 것을 읽고 앞의 것은 알리고 건너뛴다. `--no-keymap`이면 읽지 않는다 (내장 키맵). 화면 묶음·다른 플러그인·`init.lua`는 그래도 읽는다. 어느 조작 플러그인인가: `--plugin`이나 `[ui] plugins`를 적었으면 그 안의 조작 플러그인 (없으면 내장 키맵) > 처음 실행 창에서 고른 것 (코어가 state 폴더에 둔다) > `porchr-nvim`. 고른 것이 깔려 있지 않거나 `[ui] disable`로 껐으면 알리고 기본으로.
6. **화면 묶음**은 따로 찾는다: `--screen <폴더>` > `PORCHR_SCREEN_DIR` > 설치 자리의 `porchr-code`. `--plugin`·`[ui] plugins`는 그것을 끄지 않는다. `[ui] disable = ["porchr-code.theme"]`은 묶음의 플러그인 하나를, `["porchr-code"]`는 묶음 전체를 끈다.
7. **사용자 파일** 설정 파일 옆 `init.lua` (기본 `~/.config/porchr/init.lua`). 늘 맨 뒤. `--no-plugins`면 읽지 않는다. porchr는 이 파일을 만들지 않는다.

읽는 차례: 조작 플러그인 → 화면 묶음(`plugins` 차례) → 그 밖에 고른 플러그인 → 사용자 `init.lua`. 둘이 같은 것을 정하면(키, 옵션, 배치 함수, 이름표, 꾸미기 고리, `porchr.ui.select`) 뒤가 이긴다 (`{ default = true }`로 정한 이름표는 있는 것을 덮지 않는다). 그래서 사용자 `init.lua`가 기본 플러그인을 이긴다.

설치 자리는 앞이 먼저: `~/.local/share/porchr/plugins/<이름>` (설치 스크립트, `PORCHR_DATA_DIR`로 옮긴다), 그다음 실행 파일 옆 `<prefix>/share/porchr/plugins/<이름>` (Homebrew). 앞의 것을 읽을 수 없으면(옛 API, 망가진 매니페스트) 알리고 다음 것을 쓴다.

### 오류

- 플러그인은 모두 한 Lua 상태에서 돈다. **읽다가 오류가 난 플러그인은 그 플러그인이 등록한 것만 되돌린다** (키맵과 덮은 키, 모드, 묶음 이름, 이벤트 함수, 동작, `porchr.opt` 바꾼 것, 창, 버퍼, 배치 함수, 이름표, 아이콘 세트, 꾸미기 고리, 타이머, 작업). 오류의 첫 줄(`폴더/파일:줄`)을 알리고 다음 플러그인을 읽는다. 사용자 `init.lua`가 고장 나면 그것만 뺀다.
- 그 뒤에 이벤트 함수·키 함수·콜백에서 난 오류는 알림으로 보이고 UI는 계속 돈다.
- 읽은 조작 플러그인이 없으면 porchr-ui의 내장 키맵(모드 없는 최소판)으로 돈다.

### 읽는 동안

플러그인 파일이 도는 동안에는 화면이 아직 없다.

- `porchr.mode.set`이 첫 모드를 정한다 (마지막 것이 이긴다. 없으면 처음 정의한 모드).
- 포커스 옮기기(`enter = true`, `porchr.win.focus`), `porchr.win.hide("input", …)`, `porchr.fetch`, 콜백이 있는 동작은 플러그인을 다 읽은 뒤 시작할 때 한다.
- 읽는 동안 쌓은 다른 동작·알림은 버린다.
- `porchr.theme.list()`는 플러그인을 다 읽을 때까지 빈 표다.

## 옵션 `porchr.opt`

`porchr.opt`는 모든 플러그인이 같이 쓰는 보통 표다. **porchr-ui는 자기 칸을 플러그인을 다 읽은 뒤 한 번 읽는다.** 그 뒤에 바꾸면 먹지 않는다 (`porchr.reload()`로는 된다). 옵션은 Lua로만 바꾼다 (플러그인이나 사용자 `init.lua`): 설정 파일에는 옵션 칸이 없다 (`[ui] theme`·`[ui] icons`는 설정 파일 자기 칸이고 아래 `theme`·`icons`를 이긴다). 화면 플러그인도 자기 옵션을 같은 표에 둔다 (porchr-code: `tree_width`, `tree_open`, `tree_scope`, `hintline`, `header_buttons`, `input_title` …, 그 안내서).

| 옵션 | 기본 | 뜻 |
|---|---|---|
| `leader` | `" "` | `<leader>`가 가리키는 키 |
| `timeoutlen` | `300` | 앞 키를 누르고 which-key 창의 데이터(`porchr.keys.pending()`)가 생기기까지 ms |
| `builtin_keys` | `true` | `false`면 내장 전역 키(Ctrl+Q …, Tab)와 대화 창 기본 키를 끈다. 입력창 글 키(Enter, BS, 화살표, Ctrl+W/A/E, Alt+Enter)는 남는다 |
| `hangul_keys` | `false` | 한글 자모를 두벌식 같은 자리 영문 키로 읽는다: 글을 받지 않는 모드에서, 그리고 글을 받는 모드라도 포커스가 입력창 밖이거나 여러 키 묶음의 다음 키를 기다릴 때 |
| `mouse` | `true` | 마우스를 받는다 (11장) |
| `mousescroll` | `3` | 마우스 바퀴 한 칸에 넘기는 줄 수 (0~100, 0이면 바퀴로 넘기지 않는다) |
| `tmux_pane_is_vim` | `false` | tmux 안이면 porchr-ui 패인에 `@pane-is-vim` 표시를 둔다 (끝날 때·`$EDITOR`에 화면을 넘긴 동안은 0, smart-splits.nvim과 같은 관례): Ctrl+h/j/k/l을 창 이동에 쓰는 조작 플러그인이 켠다 (porchr-nvim). 사용자 tmux 설정이 이 표시를 보고 그 키를 패인에 넘긴다 (안내서 "tmux에서") |
| `mouselinks` | `true` | 링크 칸(대화 창 링크, 조각의 `link`)을 누르면 porchr-ui가 연다 (11장). `[ui] hyperlinks`(OSC 8)와 따로다 |
| `clipboard` | `""` | `"unnamedplus"`면 `y` `d` `c` `x`를 시스템 클립보드에도 넣고 `p`는 거기서 꺼낸다 |
| `autoindent` | `false` | 새 줄이 윗줄 들여쓰기를 따른다 (nvim `autoindent`·`smarttab`) |
| `shiftwidth` | `2` | `>` `<`, `edit.indent`, smarttab BS의 칸 수 (1~16, 늘 공백) |
| `normal_after_submit` | `false` | 글을 받는 모드에서 보내고 코어가 받으면 글을 받지 않고 visual도 아닌 첫 모드로 |
| `transcript_padding_top` | `1` | 내장 기본 배치에서 대화 창 위 빈 줄 수 (0~3) |
| `scrollbar` | `true` | 대화나 canvas를 스크롤하는 동안 그 window의 맨 오른쪽 글 칸에 얇은 스크롤바를 글 위로 겹쳐 그린다. 마지막으로 스크롤한 뒤 1초면 사라진다. 글 폭은 그대로다. `false`면 끈다 |
| `hide_work` | `false` | 작업 과정(Work)을 숨긴 채 시작한다 (`transcript.toggle_work`). 처음 띄울 때 한 번만 본다 |
| `buffer_follow` | `"replace"` | `/clear`·흐름 넘기기로 이어진 새 세션이 buffer 목록의 옛 세션 자리를 갖는다. `"append"`면 옛 세션을 남기고 새 세션을 끝에 ([window 나누기·buffer 목록](#window-나누기buffer-목록)) |
| `buffer_subs` | `false` | `true`면 에이전트가 띄운 sub 세션을 부모 세션이 목록에 있는 탭의 buffer 목록 끝에 넣는다 (보이지는 않는다). `false`면 볼 때 든다 |
| `canvas_open` | `"notify"` | 지금 탭이 보이는 세션에서 에이전트가 캔버스를 쓰면 (코어의 `canvas.written`): `"notify"`는 알리기만 (`canvas.open_last`의 키와 같이), `"split"`은 지금 window를 `canvas_split` 쪽에 나눠서 (porchr가 이렇게 나눈 window가 탭에 남아 porchr가 넣은 캔버스를 보이면 다음 캔버스는 또 나누지 않고 그 window에, 사용자가 연 window나 사용자가 다른 것을 연 그 window는 그대로), `"window"`는 지금 window에, `"tab"`은 맨 끝 새 탭에 두고 알린다 (탭은 그대로). 지금 탭에 이미 보이는 캔버스면 다시 읽기만. 포커스는 옮기지 않는다 ([window 나누기·buffer 목록](#window-나누기buffer-목록)) |
| `canvas_split` | `"right"` | `canvas_open = "split"`과 (대화 window에서 부른) `canvas.open_last`가 캔버스를 놓을 쪽: `"right"`, `"left"`, `"below"`, `"above"` |
| `ignorecase`, `smartcase` | `false` | 찾기, nvim과 같다 |
| `hlsearch`, `incsearch`, `wrapscan` | `true` | 찾기, nvim과 같다 |
| `completion` | `{ ghost = true, auto_show = false, min_length = 2, docs = true }` | 첫 낱말 후보의 흐린 글, 치는 대로 낱말 메뉴 띄우기, 몇 글자부터 (1~10), 슬래시 명령 설명 창 |
| `theme` | 없음 | 플러그인의 기본 테마. 설정 파일 `[ui] theme`이 이긴다 |
| `icons` | `"plain"` | 플러그인의 기본 아이콘 세트. `[ui] icons`가 이긴다 |

**플러그인 자기 옵션.** 화면 묶음 밖의 플러그인은 자기 옵션을 플러그인 이름의 표 하나에 둔다: `porchr.opt.<플러그인 이름>` (예: `porchr.opt.mytheme = { … }`). 이름이 겹치지 않게.

- 자산(그림·소리)은 폴더 통째만이 아니라 하나씩 덮을 수 있게 연다: 예 `porchr.opt.mytheme = { images = { background = "~/x.png" } }`. 파일이 없으면 알리고 플러그인의 자산을 쓴다.
- 옵션은 사용자 `init.lua`를 읽은 뒤에 읽는다. 사용자 `init.lua`는 플러그인을 다 읽은 뒤에 읽는데 그때를 알리는 이벤트가 아직 없어, 첫 `porchr.on_ui("resize")`(첫 그림 앞에 온다)에서 읽는다.
- 같은 것을 정하는 설정 파일 키가 있으면 그것이 이긴다: `[ui] theme` > `porchr.opt.theme`, `[ui] icons` > `porchr.opt.icons`, `[ui.background]` > `porchr.image.background`.

## 모드 `porchr.mode`

### `porchr.mode.define(name, opts?)`

모드를 정한다. 같은 이름이 있으면 바꾼다. `opts`:

| 칸 | 뜻 |
|---|---|
| `label` | 보이는 모드 이름 (기본: `name`을 대문자로). `""`이면 보이는 이름이 없다 (`state().mode_label`이 nil) |
| `input` | `true`면 묶지 않은 키가 입력창에 글로 들어간다. `input`이 없는 모드에서는 글자가 입력창에 들어가지 않는다 |
| `focus` | 이 모드로 갈 때 포커스를 줄 창 (있으면) |
| `cursor` | `"bar"` · `"block"` · `"underline"` |
| `visual` | `"char"` · `"line"` · `"block"`: 들어가면 지금 창(입력창이나 대화 창)에서 고르기를 시작하고 나가면 끝낸다. `input`과 같이 쓰지 않는다 |
| `replace` | `true`면 친 글자가 커서 글자를 덮고 BS는 되살린다 (nvim Replace). `input`이 있어야 한다 |

`operator`라는 이름은 쓸 수 없다 (키맵 참고).

### `porchr.mode.set(name)`

정한 모드로 간다. 모르는 이름은 오류다. 글을 받지 않는 모드에서 받는 모드로 가면 INSERT 하나가 시작된다 (실행 취소 한 번, 나오면 커서가 한 칸 왼쪽으로: vim과 같다).

## 키맵 `porchr.keymap`

### `porchr.keymap.set(mode, keys, target, opts?)`

- `mode`: 모드 이름이나 이름 목록 (`{ "normal", "visual" }`). 특별한 모드 `"operator"`는 연산자가 이동을 기다리는 동안 먼저 찾는다 (nvim omap): 텍스트 객체를 여기 묶는다.
- `keys`: vim 표기. `<leader>`, `<lt>`(`<`), `<C-x>`, `<A-x>`나 `<M-x>`, `<S-x>`, 그리고 `<CR>`(`<Enter>`, `<Return>`), `<Esc>`, `<Space>`, `<Tab>`, `<BS>`, `<Up>` `<Down>` `<Left>` `<Right>`, `<Home>` `<End>`, `<PageUp>` `<PageDown>`, `<Del>`, `<Insert>`. 맨 빈칸은 `<Space>`다. F키는 없다.
- `target`: 동작 이름 (누를 때 푼다. 그래서 조작 플러그인이 뒤에 읽는 화면 플러그인의 동작에 키를 묶어도 된다. 그때 모르는 이름이면 알린다), `"mode.<이름>"`, 또는 Lua 함수. `win`으로 묶은 함수가 `false`를 돌려주면 그 키를 받지 않은 것이다 (묶지 않은 키처럼 다음 차례로).
- `opts`: 설명 글, 또는 표:

| 칸 | 뜻 |
|---|---|
| `desc` | which-key 창과 키맵 목록에 보인다. 기본: 등록한 동작의 `desc`, 엔진 동작의 이름표, 모드 이름표 |
| `win` | 창 전용 키맵: 그 창에 포커스가 있을 때만 맞고, 모드 키맵보다 먼저 찾는다. 창 전용 묶음 중 누른 키로 시작하는 것이 있으면 다른 묶음은 보지 않는다. `win = "canvas"`는 canvas window(`canvas.<번호>`) 모두에 맞는다. `win = "completion"`은 특별하다: 자동완성 메뉴가 열려 있을 때만, 글을 받는 모드에서, 키 하나만 (blink.cmp keymap). 그 동작이 할 일이 없으면(고른 줄 없이 accept …) 묶지 않은 키처럼 처리한다 |
| `hidden` | which-key 창과 창 도움말(`keymap.list({ win })`)에서 뺀다. 전체 키맵 목록에는 남는다 |
| `when` | `function() … end`, 누를 때 부른다. `true`가 아니면 묶지 않은 것처럼 porchr-ui의 기본 처리로 간다. 읽기만 한다 (`porchr.state()`): 안에서 쌓은 동작·알림은 버리고, 오류면 알리고 거짓으로 친다. target이 동작 이름이면 안내 글·`lookup`에는 그 키가 그 동작의 키로 보인다 |

같은 모드·키·창·메뉴 표로 다시 묶으면 앞 것을 바꾼다.

### 다른 키맵 함수

| 함수 | 돌려주는 것 |
|---|---|
| `porchr.keymap.group(prefix, name)` | which-key 창이 보일 앞 키 묶음 이름 (`porchr.keymap.group("<leader>q", "나가기")`) |
| `porchr.keymap.lookup(action)` | 그 동작에 묶인 키의 보이는 이름 (`"Enter"`, `"Space aa"`): 플러그인 키맵에서 처음 묶은 것, 없으면 (`builtin_keys`가 켜져 있을 때) 내장 키, 없으면 nil. 시작 화면 window(`win = "start"`)에만 묶은 키는 뺀다. 안내 글에 쓴다 |
| `porchr.keymap.hints()` | 지금 모드에서 포커스 창에 묶인 키의 `"키 설명"` 글 목록 (창 전용 키가 먼저). 키를 묶은 플러그인이 없으면(내장 키맵) nil |
| `porchr.keymap.list()` | `{ leader, items = { {place, keys, desc}, … } }`: porchr-ui가 만든 키맵 목록 (키·설명·창이 같은 줄은 모드를 합친다, 숨긴 키는 뒤로, 키를 묶은 플러그인이 없으면 내장 키맵 줄). 한글 자모가 든 키(`ㅗ`·`<C-ㅜ>`, 한글 상태용으로 따로 묶은 것)는 여기·창 도움말·바닥 안내에서 뺀다 (키는 그대로 먹는다) |
| `porchr.keymap.list({ win = 이름 })` | `{ label, items = { {keys, desc}, … } }`: 지금 모드에서 그 창에만 묶인 키, 숨긴 것 빼고 정의한 차례. `label`은 그 창의 보이는 이름 |
| `porchr.keymap.normalize(keys)` | porchr-ui가 담는 표기 (`"<enter>"` → `"<CR>"`). 두 표기를 맞댈 때 |

### 키를 처리하는 차례

1. 확인 창·처음 실행 창·찾기 줄은 모든 키를 먼저 받는다 (16장). 답 창의 최소판은 떠 있는 동안 키를 받는다.
2. 포커스가 있는 Lua 창이 `modal`이거나 글 받는 줄(`prompt`)이 있거나 `keys_first`면: 그 창의 키맵 (모드와 상관없이, 지금 모드 것이 먼저) → 글 받는 줄 (글자·한글 그대로, BS, Del, Ctrl+W, Ctrl+U, ←→, Home, End, Ctrl+A, Ctrl+E. `multiline`이면 Alt·Shift+Enter나 Ctrl+J로 줄바꿈. Enter는 `on_submit`. 붙여 넣기) → `modal` 창은 남은 키를 삼킨다 (묶지 않은 Esc는 창은 두고 포커스만 그 앞 창으로). `keys_first` 창은 삼키지 않는다: 묶지 않은 키는 다음 차례로 간다.
3. 그 밖에는: 글자를 기다리는 동작(`m`, `f`, `r` …)의 글자 → 자동완성 메뉴 키 → 숫자 접두 (글을 받지 않는 모드) → 포커스 창의 키맵 → 모드의 키맵 → 내장 키맵. 글을 받지 않는 모드에서 묶지 않은 화살표·Home·End는 이동, Del은 `x`, BS는 `h`다.

숫자 접두(`3j`)는 글을 받지 않는 모드에서 센다. 그 숫자를 묶었으면 묶은 쪽이 먼저다. 세는 동작이 쓰고, Lua 함수는 `porchr.state().count`로 받는다. Esc는 센 숫자나 기다리는 연산자를 버린다. 앞 키를 기다리는 동안 Esc는 그만두기, BS는 한 키 뒤로다.

## 동작 `porchr.action`

### `porchr.action(name, args?, callback?)`

동작을 부른다.

- 플러그인이 `name`을 등록했으면 바로 부른다. `ctx = { args }` (`ctx.count`는 nil). `callback(true, 돌려준 값)`, 오류면 `callback(false, 오류 글)`. 콜백이 없으면 오류를 그대로 낸다.
- 아니면 쌓았다가 부른 함수가 끝난 뒤에 한다. `callback(ok, 값)`은 그 일을 다 한 뒤에 부르고 `ok`는 했다는 뜻이다. 엔진 동작 대부분은 코어가 거절한 것을 알림으로만 보인다. 아래 표에서 "코어의 답"이라고 적은 동작은 콜백에 코어의 답을 준다 (코어가 거절하면 `ok = false`와 보인 글).
- `args`는 표이고 아래 표의 엔진 동작만 받는다. 꼭 있어야 하는 인자가 없거나 모양이 틀리면 Lua 오류다. 모르는 이름도 Lua 오류다.
- 등록한 플러그인이 없는 **화면 플러그인 동작 이름**(아래)은 오류가 아니다: 키로 누를 때처럼 알리고 `callback(false, 글)`.

### `porchr.action.register(name, fn, opts?)`

동작을 등록한다. `fn(ctx)`는 `ctx = { count, args }`를 받는다. `opts`: `desc`(안내에 보인다), `count`(기본 `true`. `false`면 `ctx.count`는 늘 nil). 같은 이름은 뒤에 등록한 것이 이긴다. 엔진 동작 이름은 등록할 수 없다 (오류). 인자를 받는 엔진 동작(`canvas.open`, `session.switch`, … 아래)도 그렇다. `mode.`로 시작하는 이름도 안 된다. 키·버튼·`porchr.action`은 등록한 동작을 먼저 찾는다.

### 인자를 받는 엔진 동작

| 동작 | 인자 | 참고 |
|---|---|---|
| `session.switch` | `id` | 지우는 중인 세션(`deleting`)으로는 가지 않는다: porchr-ui가 알리기만 한다. 지금 window(마지막으로 포커스가 있던 session window, 없으면 지금 window)가 그 세션으로 바뀌고 (다른 window는 그대로) canvas window에 있었으면 포커스가 그리 간다 (대화 창·입력창·트리에 있었거나 글자 커서가 없는 조작이면 입력창). 지금 세션이고 보이는 window가 없으면 지금 window에 보인다 |
| `session.new` | `cwd?`, `agent?`, `model?`, `effort?`, `permission_mode?` | 그 폴더에 새 세션 (인자 없으면 지금 세션의 폴더). `agent`는 `porchr.agents()`의 이름, 없으면 기본 에이전트. `model`·`effort`·`permission_mode`는 그 세션에서 고른 값이 된다 (에이전트 CLI가 받는 이름, 모델은 `porchr.agents()`의 `models`의 `value`). 주지 않은 칸은 설정대로 |
| `agent.login` | `agent?` | 그 에이전트 CLI의 로그인 (없으면 지금 세션의 에이전트) |
| `session.new_sub` | `parent`, `cwd?` | 그 main 아래 sub (sub의 id면 그 main), 폴더는 기본 main의 폴더 |
| `session.delete` | `ids` (목록) | porchr-ui의 확인 창을 연다. 콜백은 답한 뒤: `ok` = 지우기를 시작했다, 값 `"all"` 또는 `"main_only"`. 코어가 뒤에서 지운다: 다 지울 때까지 세션은 `porchr.sessions()`에 `deleting = true`로 남는다 (다 지우거나 못 지운 것이 있으면 porchr-ui가 알림 하나). 지금 세션이 들어 있으면 porchr-ui가 먼저 다른 세션으로 간다. 다른 확인 창이 덮었거나 세션이 바뀌어 닫히면 부르지 않는다 |
| `session.close_agent` | `id` | 그 세션의 에이전트 프로세스만 닫는다 (코어 `session.close`, CLI `porchr close`와 같다): 대화 기록은 남고 다음 글을 보내면 다시 띄운다. 턴이 도는 중(`running`·`awaiting_permission`, 이 판이 모르는 상태 `unknown`도)이거나 백그라운드 작업이 남았으면(`background_task_count` > 0, 닫으면 같이 끝난다) porchr-ui의 확인 창(`kind = "close_agent"`)을 열고, 쉬고 있으면 바로 닫는다. 끝남(`exited`: 프로세스가 없다)·지우는 중이면 알리기만 한다. 닫은 결과는 porchr-ui가 알린다. 닫아서 끝난 턴은 `on_ui("sessions")`의 ended에 `closed = true` |
| `trash.restore` | `entry` | 지운 세션을 세션 목록으로 되살린다 (`entry`는 `porchr.fetch("trash")`의 것). 콜백 값 `{ session_id, promoted_from }` (`promoted_from`: 부모가 목록에 없어 main으로 되살렸으면 그 앞 부모). 그 세션으로 가는 것은 플러그인이 한다 |
| `trash.empty` | `entry`나 `all = true` | 휴지통 항목 하나나 모두를 영구히 지운다. 늘 porchr-ui의 확인 창을 거친다 (`kind = "trash"`). 콜백은 다 지운 뒤에, 값 `{ removed, bytes, failed = { {entry, message} } }`. 그만두었거나 지우지 못한 것이 있으면 `ok = false`. `all = true`면 porchr-ui가 먼저 휴지통을 새로 읽고, 확인 창이 센 세션만 지운다. 인자가 둘 다 없거나 둘 다 있으면 오류이고 아무것도 지우지 않는다. 두 동작의 결과는 porchr-ui가 알린다 |
| `session.fork` | `id` | |
| `session.order.move` | `id`, `with` | 두 세션의 트리 차례를 맞바꾼다 |
| `folder.order.move` | `cwd`, `with` | 두 폴더를 맞바꾼다 |
| `session.title.set` | `id`, `title?` | 이름 바꾸기. `title`이 없으면 자동 이름으로 |
| `session.adopt_id` | `key`, `label?`, `agent?`, `fork?`, `cwd?` | 에이전트 세션 이어받기 (코어의 답 `{status, session_id, agent_session_id, open}`, status `adopted`·`forked`·`taken`·`open_elsewhere`). 그 세션으로 가는 것은 플러그인 몫 |
| `session.adopt_conflict` | `key`, `agent_session_id`, `label?`, `agent?`, `cwd?`, `open?` | porchr-ui의 충돌 확인 창 (`y` 닫은 뒤 다시 · `f` fork · `n` 그만). 콜백은 다시 한 이어받기의 답, 그만두거나 다른 확인 창이 떠 있으면 `ok = false` |
| `search.go` | `hit` | `porchr.fetch("search")`의 결과로 간다 (필요하면 세션을 먼저 바꾼다) |
| `flow.edit_report` | `flow_id`, `index` | 그 단계 보고 파일을 `$EDITOR`로 |
| `flow.end` | `flow_id`, `reopen` (참·거짓, 없어도 된다) | 흐름을 끝낸다 (코어 `flow.end`: 에이전트는 더 넘기지 않고, 사용자는 넘길 수 있고 넘기면 다시 열린다). `reopen = true`면 다시 연다. 바뀐 흐름은 `on_ui("flows")`로 온다 |
| `input.set` | `text`, `images?` | 입력창 글을 그 글로 바꾼다 (보낸 글 찾기 창에서 고른 글). `images`(`prompt_history` 항목의 `images`: `{ { name = "Image #N", uri, mime_type? }, … }`)를 주면 그 그림을 같은 번호로 다시 붙인다 (그림은 `text`에 그 자리 글 `[Image #N]`이 있어야 간다. 파일을 읽지 못하거나 이름이 `Image #N` 모양이 아니면 알리고 자리 글만 남는다). `images`를 주면(빈 목록도) 입력창에 붙어 있던 그림은 이 그림으로 통째로 바뀌고 (빈 목록이면 뗀다, 글이 같아도 그림이 다르면 바꾸기 하나), 주지 않으면 붙어 있던 그림은 그대로 글만 바꾼다. 보내지 않는다. 실행 취소 한 번으로 그 앞 글과 그 그림 (앞·뒤 보낸 글을 불러오는 중이었으면 쓰던 글로 돌아온 뒤에 바꾼다). 입력창을 켜고 포커스를 입력창으로 옮긴다 (`editor.open`으로 고친 글과 같다) |
| `canvas.open` | `path`, `where?` | 캔버스를 canvas buffer로 연다 (`~/`·절대 경로·지금 세션 폴더에서 상대 경로). 캔버스만 연다: porchr가 아는 세션의 main 폴더 `.porchr/canvas/` 아래 `.md` ([window 나누기·buffer 목록](#window-나누기buffer-목록)). 그 밖은 읽지 않고 오류를 돌려준다 (콜백은 `false`와 까닭). `where`: `"auto"`(기본: 지금 window가 canvas·welcome이면 그 window에, 대화를 보이면 오른쪽에 나눠서) · `"here"` · `"right"` · `"below"` · `"left"` · `"above"` · `"tab"`(새 탭에: 맨 끝, 그 탭은 세션이 없다). 나눠 열거나 새 탭이면 포커스는 그 canvas window |
| `buffer.select` | `index` | 이 탭 buffer 목록의 `index`째(1부터)를 지금 window에 (`porchr.tabs()`) |
| `buffer.close` | `index?` | 이 탭 buffer 목록의 `index`째(1부터)를 목록에서 뺀다 (buffer 줄의 닫기 단추). 세션은 지우지 않고, 그 buffer를 보이던 window는 바로 전 buffer로 (인자 없는 `buffer.close`와 같다: 그것은 지금 window의 buffer) |
| `tab.new` | `session?` | 새 탭 (맨 끝)에 그 세션을 (세션 트리 `t`·세션 고르기 창 `Ctrl+T`). `session`이 없으면 welcome (인자 없는 `tab.new`와 같다). 모르는 세션은 오류, 지우는 중인 세션은 알리기만 |
| `tab.select` | `index` | `index`째(1부터) 탭으로 (`porchr.tabs()`의 차례). 없는 번호면 알리기만 |
| `session.spec.set` | `id?`, `model?`, `effort?`, `permission_mode?` | 세션(기본 보는 세션)의 모델·effort·권한 모드를 바꾼다. 준 칸만 바꾼다. 값은 에이전트 CLI가 받는 이름이다 (모델은 `porchr.models()`의 `value`). 코어의 답 `{ spec, delivery, reported, permission_mode, failed }`: `spec`은 바꾼 뒤의 `porchr.status().spec` 모양(`model_name` 빼고), `delivery`는 모델·effort가 에이전트에 가는 때 (`"now"` 쉬던 에이전트에 바로, `"turn_end"` 도는 턴이 끝나면 다음 질문보다 먼저, `"next_launch"` 에이전트가 떠 있지 않아 다음에 띄울 때 실행 인자로. 모델·effort를 바꾸지 않았으면 nil), `reported`는 바로 보냈을 때 에이전트가 알린 `{ model, effort, permission_mode }`, `permission_mode`는 바꾼 권한 모드, `failed`는 준 칸 가운데 일부만 됐을 때만 못 한 칸 `{ {field, error}, … }` (`field`는 `model`·`effort`·`permission_mode`, `error`는 에이전트 CLI의 글이나 porchr의 글): porchr-ui가 된 칸(값과)과 안 된 칸(까닭과)을 주의 알림 하나로 알린다 (콜백은 그래도 `ok = true`, 머리줄은 실제 값). 준 적 없는 칸도 올 수 있다: `model`만 줘도 코어가 spec의 effort를 같이 다시 보내므로, 그것이 거절되면 `failed`는 `{ { field = "effort", … } }`. 거절하면(그 모델이 받지 않는 effort, 쉬던 에이전트가 거절한 값: 그 CLI의 글, 에이전트의 답이 없음, 바꾸기를 모르는 에이전트·옛 코어) porchr-ui가 오류로 알리고 `ok = false`와 그 글. 에이전트의 거절은 대화 창 spec 줄에도 남는다. `"turn_end"`는 코어가 받아 둔 것만 답한다: 턴 끝에 보낸 결과(거절도)는 대화 창 spec 줄로만 보인다 |

이 가운데 몇은 인자 없이 부르면 지금 세션에 하는 보통 엔진 동작이다 (`session.new`, `session.new_sub`, `session.delete`, `session.close_agent`, `session.fork`).

### 화면 플러그인 동작 이름

porchr-ui는 이 이름을 알지만 하지는 않는다. 화면 플러그인이 등록하고, 조작 플러그인·`init.lua`·내장 키맵이 묶는다.

- `tree.*` (세션 트리)
- `keymap.list`, `keymap.window`, `notify.history`, `theme.pick`, `flow.view`, `session.info`, `usage.view`, `trash.view` (목록 창)
- `session.pick`, `session.rename`, `search.sessions`, `session.new_folder`, `session.new_agent`, `session.adopt`, `search.history`, `session.spec`, `session.recent` (고르기 창. `session.new_agent`는 에이전트를 골라 새 세션, `search.history`는 보낸 글 찾기 창, `session.spec`은 모델·effort·권한 모드 창, `session.recent`는 시작 화면의 최근 세션 고르기 창: 최근 활동 순, 맨 위가 직전 세션)
- `image.view` (질문 그림 갤러리, 아래)
- `canvas.pick` (canvas 고르기 창: 고른 파일을 `canvas.open`으로), `buffer.pick` (이 탭 buffer 고르기 창: `buffer.select`로). porchr-code의 두 고르기 창과 세션 고르기 창은 `Ctrl+T`로 새 탭에 연다 (`canvas.open{ where = "tab" }`·`tab.new{ session }`)

porchr-ui가 직접 부르는 것이 둘 있다 (그리고 window 나누기의 `tree.close`와 되살린 탭의 `tree.show`, 아래): 엔진 동작 `search.sessions_word`가 부르는 `search.sessions{ text? }`(커서 낱말이나 고른 글), 대화 창 질문 밑 그림 줄(`[Image #2] 8×4 png`, 아래 "대화")이나 질문 그림 상자를 끌지 않고 한 번 누르거나(뗄 때) 그 줄에서 `block.toggle`(Enter)일 때 부르는 `image.view{ seq, session, index, images }`. `image.view`의 Enter는 글자 커서가 그 그림 줄에 있을 때, 글자 커서가 없는 블록 단위 대화 창(모드 없는 조작)이면 그림이 붙은 질문 블록을 고르고 Enter (첫 그림). 인자: `seq`·`session`은 그 질문 블록의 첫 seq와 세션, `index`는 누른 그림(1부터, 상자를 눌렀으면 1), `images`는 그 질문의 그림 모두 `{ name, uri, path, mime, width, height, missing }` (`path`는 `file://` 주소면 그 경로, `width`·`height`는 픽셀이고 모르면 nil, `missing`은 받을 때 파일이 없었다). 그림을 크게 보이는 것은 플러그인 몫이다 (porchr-code `transcript`의 갤러리 창). 이 동작들을 등록한 플러그인이 없으면 다른 화면 플러그인 동작처럼 알리기만 한다: `image.view`는 그 그림 파일 경로를 알린다. 사용자 키·마우스가 일으킨 것은 그 키 안에서 부르므로 그것이 연 창이 포커스를 받는다.

### `porchr.slash.register(name, opts)`·`porchr.slash.list()`

porchr가 맡는 슬래시 명령. 입력창에서 보낸 글이 `/이름`(또는 다른 이름)이면 porchr-ui는 에이전트에 보내지 않는다: 입력창을 비우고 `opts.action`을 `porchr.action`과 같은 차례로 부른다 (플러그인이 등록한 동작, 인자를 받는 엔진 동작, 엔진 동작, 화면 플러그인 동작 이름. 없는 동작은 알리기만 한다). 턴 중에도 그렇다. 이름은 그대로 맞아야 한다 (`/models`는 `/model`이 아니다). 슬래시 메뉴는 이 명령을 `porchr = true`로 보이고 (porchr-ui 최소판 메뉴는 설명 끝에 `(porchr)`), 이름이 이 명령의 이름·다른 이름과 같은 에이전트 명령은 가린다. 글 맨 앞에서만 보이고 글 가운데에는 없다. 표에 없는 명령은 전처럼 에이전트에 간다 (모르는 명령이면 그 CLI의 글이 그대로 보인다). 기본 화면 묶음 porchr-code가 표를 알린다 (그 안내서에 목록).

| `opts` | |
|---|---|
| `action` | 부를 동작 (꼭 있어야 한다) |
| `args` | 동작에 늘 주는 인자 표 |
| `arg` | 명령 뒤 글(앞뒤 빈칸 뺀)을 넣을 인자 칸. `arg`가 있으면 동작은 늘 표를 받는다 (뒤 글이 없으면 빈 표). 없으면 명령 뒤에 글이 있을 때 맡지 않는다: 글 전체가 에이전트에 간다 |
| `aliases` | 다른 이름 (`/` 없이) |
| `desc`·`hint` | 메뉴의 설명과 인자 힌트 (`[model]`) |

`name`과 다른 이름은 `/`로 시작해도 된다 (뗀다). 비거나 빈칸·`/`가 들어가면 Lua 오류다. 같은 이름은 늦게 알린 것이 이긴다. 읽다가 고장 난 플러그인의 명령은 빠지고 그 플러그인이 덮은 앞 명령이 되살아난다. `porchr.slash.list()`는 알린 차례로 `{ {name, aliases, action, args, arg, desc, hint}, … }`.

### 엔진 동작 이름

원본 목록은 `src/keymap.rs`의 `Action::name`과 `src/edit.rs`·`src/complete.rs`의 `name()`이다. 편집 동작은 입력창에서만 먹는다 (이동·텍스트 객체·`op.yank`·visual은 대화 창의 읽기 전용 버퍼에서도).

- **입력창 글** (글을 받는 모드): `prompt.submit`, `input.newline`, `input.clear`, `input.backspace`, `input.delete_word`, `input.delete`, `input.left`, `input.right`, `input.home`, `input.end`, `input.up`, `input.down`, `input.history_prev`, `input.history_next` (앞·뒤 보낸 글: 이 세션에서 보낸 글 다음 같은 폴더의 다른 세션 글, 새 것부터 100개. 처음 앞 글로 갈 때 코어에 목록을 묻고 쓰던 글과 커서를 따로 둔다. 가장 새 글에서 뒤로 가면 쓰던 글로 돌아온다. 불러온 글을 고친 것은 쓰던 글로 돌아오거나 보낼 때까지 그 자리에 남고, 기록은 바뀌지 않는다. 불러온 글로는 자동완성 메뉴가 뜨지 않는다. 보내지 않은 글은 기록에 들지 않는다), `input.paste_image` (클립보드 그림 붙이기, 아래)
- **입력창 그림:** 붙여 넣은 글이 그림 파일 경로뿐이면(PNG·JPEG·GIF·WebP, 절대 경로·`~/`·`file://`·세션 폴더에서 상대 경로. 터미널에 파일을 끌어 놓을 때처럼 `\ ` 막음과 따옴표를 푼다, 여러 경로는 빈칸으로) 글 대신 그 파일을 붙인다. `input.paste_image`는 클립보드 그림을 붙인다: macOS는 `osascript`로 복사한 파일들(`NSPasteboard`의 파일 주소: Finder에서 여러 파일을 복사했으면 파일마다, 하나라도 그림이 아니면 아무것도 붙이지 않고 알린다)을 먼저, 없으면 그림(`«class PNGf»`, 화면 갈무리 등), Linux는 `wl-paste`(Wayland)나 `xclip`. 뒤에서 읽고 클립보드를 바꾸지 않는다, SSH로 붙었으면 읽지 않는다. 터미널이 붙여넣기 이벤트(kitty clipboard protocol, OSC 5522)를 하면 Cmd+V로도 붙는다: 엔진이 클립보드에 있는 형식을 받아 터미널에서 읽는다. 글은 터미널 붙여넣기 글과 같은 길로 가고(포커스 창의 글 받는 줄, 그 `on_paste`도), Finder에서 복사한 파일은 모두 그림 파일이면 파일마다, 글 없이 그림만 있으면(화면 갈무리) 그 그림을 입력창에 붙인다 (안내서 "질문에 그림"). 그림을 붙이면 커서 자리에 자리 글 `[Image #N]` (N은 그 입력창에서 1부터, 보내면 다시 1). 보내면 글은 친 그대로(자리 글까지) 가고, 그 뒤에 글에 자리 글이 남은 그림만 글에 처음 나온 차례로 간다: 자리 글을 지우면 그 그림은 빠지고 되돌리면 다시 간다. 바이트는 읽은 그대로 (줄이거나 다시 인코딩하지 않는다), 그림 하나 32 MiB까지. 붙이지 못한 경로(못 읽음·너무 큼·그림 아님)는 알리고 글로 붙인다
- **window·buffer** ([window 나누기·buffer 목록](#window-나누기buffer-목록)): `buffer.next`, `buffer.prev` (이 탭 목록의 다음·앞을 지금 window에), `buffer.other` (이 window의 바로 전 buffer: 목록에서 뺀 것도 뺄 때의 목록 자리에 다시 넣는다, nvim `:e #`), `buffer.move_next`, `buffer.move_prev` (지금 buffer의 목록 차례), `buffer.close` (목록에서 빼기: 세션은 지우지 않는다), `buffer.close_others`, `buffer.close_left`, `buffer.close_right`, `window.split` (아래로), `window.vsplit` (오른쪽으로), `window.close`, `window.only` (지금 window만, 화면 플러그인 동작 `tree.close`도 부른다), `window.next`, `window.prev`, `window.wider`, `window.narrower`, `window.taller`, `window.shorter` (숫자 접두는 칸 수), `window.equal`, `window.maximize` (크게 ↔ 되돌리기), `open.file` (커서의 파일을 canvas로: `canvas.open`의 `"auto"` 자리, nvim `gf`), `open.file_split` (아래로 나눠서, nvim `<C-w>f`), `open.file_tab` (새 탭에, nvim `<C-w>gf`)
- **탭** ([window 나누기·buffer 목록](#window-나누기buffer-목록)의 탭): `tab.new` (새 탭: welcome, 맨 끝), `tab.next` (다음 탭, 돈다. 숫자 접두는 그 번호의 탭: vim `{count}gt`), `tab.prev` (앞 탭, 숫자 접두만큼 앞: `{count}gT`), `tab.first`, `tab.last`, `tab.close` (지금 탭 닫기: 오른쪽 탭으로, 마지막 탭이면 왼쪽. 탭이 하나면 welcome), `tab.only` (다른 탭 모두 닫기. 세션은 지우지 않는다)
- **시작 화면** ([시작 화면과 Restore](#시작-화면과-restore)): `start.new` (띄운 폴더에 새 세션을 만들어 시작 화면 자리에 연다, `session.new`처럼. 시작 화면이 아니면 알리기만), `snapshot.restore` (켤 때 읽은 ui-snapshot을 묻지 않고 되살린다: 탭·window 나눔과 크기·window마다 buffer·buffer 목록·세션 트리·지금 탭과 window. 없으면 알리기만)
- **창:** `focus.next`, `focus.prev`, `focus.input`, `window.left`, `window.down`, `window.up`, `window.right` (화면 위 자리로: window·세션 트리·입력창, 가장자리면 tmux `select-pane`), `input.toggle`, `input.open`, `win.cursor_down`, `win.cursor_up`, `win.cursor_first`, `win.cursor_last`, `win.cursor_half_down`, `win.cursor_half_up` (포커스가 있는 Lua 창의 엔진 커서, 숫자 접두를 센다)
- **대화 창:** `block.next`, `block.prev`, `block.first`, `block.last`, `block.page_up`, `block.page_down`, `block.toggle`, `block.full`, `block.close`, `block.open`, `block.close_all`, `block.toggle_all`, `block.open_every`, `block.close_every`, `block.next_fold`, `block.prev_fold`, `block.fold_start`, `block.fold_end`, `block.reveal`, `block.yank`(블록 원문. 접힌 작업 과정 줄이면 그 블록들의 원문), `transcript.toggle_work`(작업 과정 숨김 켜기·끄기), `turn.next`, `turn.prev`, `link.next`, `link.prev`(다음·앞 링크 글 처음: Markdown 링크는 뒤에 보이는 주소가 아니라 링크 글, 표 안 링크 글, 맨 주소. canvas window에서도. 숫자만큼, 모자라면 있는 데까지) 작업 과정(안내서 "작업 과정"): `block.close`는 그 블록이 이미 접혔거나 접을 수 없으면 그 블록이 든 작업 과정을 접고, `block.close_all`은 작업 과정도 접고, `block.close_every`·`block.open_every`는 모든 작업 과정도 접고 편다. 접힌 작업 과정 줄에서 `block.toggle`·`block.open`·`block.full`·`block.toggle_all`·`block.reveal`은 그 작업 과정을 편다
- **답:** `ask.focus`, `ask.leave`(답 창에 오기 전 창으로), `permission.allow`, `permission.deny`
- **세션·에이전트:** `agent.cancel`, `session.new`, `session.new_sub`, `session.fork`, `session.delete`, `session.close_agent`, `session.yank`, `session.next_waiting`, `session.prev`, `session.next`, `session.other`, `tasks.jump`, `subs.jump`, `flow.handoff`, `permission_mode.next`, `usage.refresh`
- **앱:** `core.reconnect`, `quit` (porchr-ui를 닫는다. 먼저 이 porchr-ui가 닫히면 코어가 무엇을 하나(코어 설정 `[core] on_ui_quit`)를 코어에 묻는다: `stop`이면 코어도 끄고, 도는 턴이나 백그라운드 작업이 있으면 확인 창(`kind = "quit"`)을 열어 예일 때만 코어에 다시 묻고 닫는다), `setup.permission`, `setup.keymap`, `editor.open` (입력창 글을 `$VISUAL` → `$EDITOR` → `nvim` → `vi`로 편집한다. 0으로 끝나면 입력창 글을 바꾼다: 실행 취소 한 번, 보내지 않는다), `agent.login` (지금 세션 에이전트 CLI의 로그인: 화면을 넘겨 `porchr login --agent <에이전트>`를 돌리고, 끝나면 Enter를 기다렸다가 돌아온다. 0이 아니면 알린다)
- **찾기:** `search.forward`, `search.backward`, `search.next`, `search.prev`, `search.word_forward`, `search.word_backward`, `search.part_forward`, `search.part_backward`, `search.declaration`, `search.clear`, `search.sessions_word`
- **마크·뛰기:** `mark.set`, `mark.jump`, `mark.jump_line`, `mark.next`, `mark.prev`, `mark.next_line`, `mark.prev_line`, `jump.older`, `jump.newer`, `change.older`, `change.newer`
- **정보:** `info.char`(ga), `info.bytes`(g8), `info.position`(g Ctrl+g), `open.cursor`(gx)
- **글자 하나를 더 받는 것:** `motion.find_forward`, `motion.find_backward`, `motion.till_forward`, `motion.till_backward` (f F t T, 연산자 뒤에서도. flash.nvim(LazyVim)처럼 줄을 넘어 글 끝·처음까지 찾고 `ignorecase`·`smartcase`를 따른다. 찾는 동안 찾는 쪽 글을 흐리게, 보이는 찾는 글자를 이름표 색으로 칠하고, 칠이 남은 동안 같은 찾기 키(`f`·`F` 또는 `t`·`T`)는 글자를 묻지 않고 소문자면 처음 쪽, 대문자면 반대쪽으로 간다. 다른 까닭으로 커서·글·모드가 바뀌거나 Esc면 칠을 끈다), `edit.replace_char`(r), `edit.insert_literal`(INSERT Ctrl+v), `edit.insert_register`(INSERT Ctrl+r: `"`, `+`, `*`), `mark.set`, `mark.jump`, `mark.jump_line`
- **flash 뛰기:** `flash.jump` (flash.nvim의 `s`, 입력창·대화 창·canvas window): 친 글(smartcase)이 맞는 보이는 곳마다 그 뒤 글자 자리에 이름표(`asdfghjklqwertyuiopzxcvbnm`과 대문자, 커서에서 가까운 차례. 보이는 맞는 곳 바로 뒤에 오는 글자는 이름표로 쓰지 않는다: flash.nvim은 보이지 않는 맞는 곳 뒤 글자도 뺀다)를 붙이고, 이름표를 치면 그 맞는 곳 처음으로 간다. 그 밖의 글자는 찾는 글을 늘린다 (늘려도 소문자 이름표는 그 자리에). Enter는 다음 맞는 곳, BS는 한 글자 지우기, Esc·맞는 곳이 없는 글자는 그만두기. 연산자 뒤면 그 글자까지(그 글자도), visual이면 고른 범위를 늘린다. 키를 받는 동안 다른 키맵은 쉰다
- **이동:** `motion.left`, `motion.right`, `motion.up`, `motion.down`, `motion.display_down`, `motion.display_up`(숫자가 없으면 화면 줄 `gj` `gk`, 숫자를 주면 글 줄, 연산자 뒤는 글 줄: LazyVim의 `j` `k`. 입력창의 화면 줄은 그린 대로다: 탭도 한 칸으로 감고 센다 (숫자를 준 글 줄 이동은 nvim처럼 tabstop까지). 대화 창에서는 늘 화면 줄. 입력창 normal·visual의 ↑ ↓도 이것), `motion.word_next`, `motion.word_prev`, `motion.word_end`, `motion.WORD_next`, `motion.WORD_prev`, `motion.WORD_end`, `motion.word_end_prev`, `motion.WORD_end_prev`, `motion.word_end_after`(단어 끝 다음 칸, Option+→처럼), `motion.line_start`, `motion.first_char`, `motion.line_end`, `motion.first_line`, `motion.last_line`, `motion.paragraph_prev`, `motion.paragraph_next`, `motion.sentence_prev`, `motion.sentence_next`, `motion.match_pair`, `motion.next_line_first`, `motion.prev_line_first`, `motion.line_first_down`, `motion.last_nonblank`, `motion.column`, `motion.byte`, `motion.screen_down`, `motion.screen_up`, `motion.screen_line_start`, `motion.screen_first_char`, `motion.screen_line_end`, `motion.screen_middle`, `motion.line_middle`, `motion.buffer_start`, `motion.buffer_end`, `motion.left_wrap`, `motion.repeat_find`, `motion.repeat_find_back`, `motion.window_top`, `motion.window_middle`, `motion.window_bottom`, `motion.unmatched_paren_prev`, `motion.unmatched_brace_prev`, `motion.unmatched_paren_next`, `motion.unmatched_brace_next`
- **텍스트 객체:** `word`, `WORD`, `dquote`, `squote`, `backtick`, `paren`, `bracket`, `brace`, `angle`, `paragraph`, `sentence`, `tag`마다 `textobj.inner_<x>`·`textobj.a_<x>`, 그리고 `textobj.next_match`, `textobj.prev_match` (gn gN)
- **연산자** (이동을 기다린다. 같은 연산자를 다시 누르면 줄 단위, 숫자 접두는 곱한다): `op.delete`, `op.change`, `op.yank`, `op.lower`, `op.upper`, `op.toggle_case`, `op.rot13`, `op.shift_right`, `op.shift_left`. 연산자 뒤 `op.force_char`, `op.force_line`, `op.force_block` (v V Ctrl+v)
- **편집:** `edit.insert`, `edit.append`, `edit.append_end`, `edit.insert_start`, `edit.insert_col1`, `edit.insert_last`, `edit.open_below`, `edit.open_above`, `edit.delete_char`, `edit.delete_char_back`, `edit.delete_to_end`, `edit.change_to_end`, `edit.substitute`, `edit.substitute_line`, `edit.yank_to_end`, `edit.yank_trim`, `edit.paste_after`, `edit.paste_before`, `edit.paste_after_move`, `edit.paste_before_move`, `edit.paste_after_indent`, `edit.paste_before_indent`, `edit.paste_after_inner`, `edit.paste_before_inner`, `edit.join`, `edit.join_nospace`, `edit.toggle_case_char`, `edit.increment`, `edit.decrement`, `edit.increment_seq`, `edit.decrement_seq`, `edit.repeat`, `edit.undo`, `edit.redo`, `edit.undo_older`, `edit.undo_newer`, `edit.undo_line`, `edit.replace_mode`, `edit.normal_once`, `edit.delete_word_back`, `edit.delete_line_back`, `edit.indent`, `edit.dedent`, `edit.char_above`, `edit.move_line_down`, `edit.move_line_up`, `visual.swap`, `visual.swap_corner`, `visual.reselect`
- **스크롤:** `scroll.half_down`, `scroll.half_up`, `scroll.line_down`, `scroll.line_up`, `scroll.page_down`, `scroll.page_up`, `scroll.cursor_top`, `scroll.cursor_top_first`, `scroll.cursor_middle`, `scroll.cursor_middle_first`, `scroll.cursor_bottom`, `scroll.cursor_bottom_first`, `scroll.below_window`, `scroll.above_window`
- **자동완성:** `completion.show`, `completion.hide`, `completion.next`, `completion.prev`, `completion.accept`, `completion.select_and_accept`, `completion.docs`, `completion.docs_down`, `completion.docs_up`, `completion.accept_ghost`

vim 동작은 nvim을 따르고 nvim과 맞대어 시험한다 (`tests/vim/cases.txt`).

## 버퍼·줄·조각

### `porchr.buf`

| 함수 | 뜻 |
|---|---|
| `create()` | 빈 버퍼를 만든다 → 번호 |
| `set_lines(b, lines, { start = 0, stop = -1 }?)` | `[start, stop)` 줄을 바꾼다 (nvim 범위, 0부터, 음수는 끝에서, -1 = 마지막 줄 뒤). 범위를 벗어나면 오류 |
| `get_lines(b, start?, stop?)` | 그 줄들의 글 |
| `line_count(b)` | 줄 수 |
| `get_data(b, row)` | 그 줄의 `data`, 없으면 nil |
| `delete(b)` | 버퍼를 지운다 → 있었나 |

버퍼와 창은 세션을 바꿔도 남는다.

### 줄과 조각

줄은 글이거나 조각 목록이고 `data` 칸(porchr-ui는 들고만 있는 아무 Lua 값)과 `line_hl`(줄 끝까지 칠하는 이름표 이름, 조각의 꾸밈이 그 위에, 빈 글은 없는 것과 같다)을 붙일 수 있다:

```lua
{ { "▾ ", "TreeFolder" }, { "~/x", { fg = "#89b4fa", bold = true } }, data = { kind = "folder" } }
{ { "  " }, { "내 세션", "TreeCurrent" }, line_hl = "TreeCurrentLine" }
```

`line_hl`은 창의 포커스와 상관없이 보인다. 창의 커서 줄(`cursorline`)이 그 위에 덮인다: `CursorLine` 이름표가 바탕을 정하면 커서 줄 바탕이 이기고, 정하지 않으면(terminal 테마) `line_hl` 바탕이 남는다.

조각은 글이거나 `{ 글, 꾸밈 }`이다. 꾸밈은 이름표 이름 (그릴 때 테마로 푼다, 모르는 이름은 꾸밈 없이) 또는 꾸밈 표다: `fg`, `bg` (색: `#rrggbb`, ANSI 이름, 0~255, `none`), `bold`, `italic`, `underline`, `strikethrough`, `reverse`, `dim`. 버퍼 줄의 조각에는 더 붙일 수 있다:

- `click = "동작 이름"` 또는 `click = function(ev) … end`: 버튼 (11장)
- `anim = { frames = { … }, ms = 120 }`: 칸을 차례로 바꾸는 글 (16~60000 ms). 화면에 보이는 동안만 porchr-ui가 그때 깨어난다
- `link = "https://…"`: 링크 (`http://`·`https://`만). 터미널이 여는 OSC 8 하이퍼링크를 싣고, 누르면 porchr-ui도 연다 (`click`이 있으면 `click`만, 11장)

창 제목·바닥 글·글 받는 줄 머리도 조각을 받지만 `click`·`anim`·`link`는 넘긴다.

## 창 `porchr.win`

### `porchr.win.open(buf, opts)` → 번호

버퍼를 보이는 창을 연다. `name`은 꼭 있어야 하고 하나뿐이어야 한다. `"input"`과 `"transcript"`는 엔진 것이다. `float`가 없으면 붙은 창이고 자리는 배치가 정한다 (배치가 놓지 않은 붙은 창은 보이지 않는다).

| 칸 | 뜻 |
|---|---|
| `name` | 창 이름 |
| `float` | 떠 있는 창: `{ relative = "screen"·"cursor"·"win", win, row, col, width, height, max_height, anchor, zindex }`. `relative = "win"`이면 `win`(기본 `"transcript"`). `"cursor"`는 처음 놓을 때의 터미널 커서 자리에 머문다. `width`·`height`: 칸 수, `"60%"`, (높이만) `"content"`. 기본: 폭 `50%`, 높이 `"content"`, `zindex = 50`. `anchor`: `"NW"`(기본) · `"NE"` · `"SW"` · `"SE"` · `"center"` · `"upper"`(가운데, 위에서 1/3) |
| `border` | `"none"`(기본) · `"single"` · `"rounded"` · `"thick"` · 여덟 글자 목록 |
| `title`, `footer` | 조각, 테두리 위에 그린다. `title_pos`, `footer_pos`: `"left"` · `"center"` · `"right"` |
| `padding` | 수, `{ 위아래, 양옆 }`, `{ 위, 오른쪽, 아래, 왼쪽 }` |
| `winhl` | `{ Normal = "NormalFloat", … }`: 이 창 안에서 바꿀 이름표 |
| `cursor` | `"engine"`(기본: porchr-ui가 줄 커서를 갖고 `win.cursor_*`가 옮긴다) · `"plugin"`(플러그인이 놓는다) · `"none"` |
| `cursorline` | 커서 줄을 줄 끝까지 칠한다 (`CursorLine`) |
| `wrap` | 긴 줄을 감는다 |
| `scrolloff` | 커서 위아래에 남길 줄 수 |
| `focusable` | 기본 `true` |
| `enter` | 열며 포커스 |
| `modal` | 키가 이 창에 먼저 오고 묶지 않은 키는 삼킨다 (5장) |
| `keys_first` | 이 창의 키맵을 숫자 접두·연산자보다 먼저 보지만 묶지 않은 키는 다음 차례로 |
| `tab` | Tab 차례 (입력창 1, 답 창 2, 대화 창 3). `false`면 뺀다 |
| `content_height` | `"content"`가 셀 줄 수 (기본: 버퍼 줄 수). `false`면 지운다 |
| `tab_local` | `true`면 연 탭에 속한다: 세션 트리처럼 탭마다 따로 여닫는 창 (아래 "window 나누기·buffer 목록"의 탭). 기본 `false`: 모든 탭에 보인다 (머리줄·답 창처럼 탭 아래 부품은 그 탭의 지금 세션을 따른다) |
| `prompt` | 글 받는 줄: `{ text, prefix, row, multiline, wrap, body_hl, ellipsis, on_change, on_submit, on_paste }` (아래) |
| `on_click` | `function(ev)`: 그 창의 마우스 이벤트 중 조각의 `click`이 받지 않은 것 (11장) |

글 받는 줄 칸: `text`(처음 글), `prefix`(앞에 붙는 조각), `row`(`0` 버퍼 위, `-1` 버퍼 아래, `n ≥ 1` 버퍼 첫 n줄 뒤), `multiline`(창 폭으로 감는다. Alt·Shift+Enter나 Ctrl+J로 줄바꿈, ↑↓는 글 줄 사이, 높이는 감은 줄 수), `wrap`(감지만 하고 줄바꿈 키는 받지 않는다), `body_hl`(첫 줄 다음 줄들의 이름표), `ellipsis`(한 줄 글이 넘쳐 앞을 자르면 그 자리에 `…`), `on_change(글)`, `on_submit(글)`(Enter), `on_paste(글) → 글 | nil`(붙여 넣은 글을 넣기 전에 다듬는다. nil이면 그대로. 한 줄 글 받는 줄은 그 뒤에도 줄바꿈을 빈칸으로). 글 받는 줄이 있는 창에 포커스가 있으면 터미널 커서는 막대다.

떠 있는 창은 `zindex`, 그다음 연 차례로 쌓인다. `zindex` 200 이상은 맨 위 층이다 (알림 창): 다른 떠 있는 창 위, 확인 창·처음 실행 창 밑, 보이는 답 창과 겹치는 동안은 그리지 않는다. porchr-ui가 지키는 창과 최소판은 플러그인 창 위에 그린다.

### 다른 창 함수

| 함수 | 뜻 |
|---|---|
| `set_config(w, opts)` | 준 칸만 바꾼다 (`open`과 같은 칸, `on_click = false`는 지운다). `text` 없이 준 `prompt` 표는 쓰던 글·커서를 둔다 |
| `set_config("input"·"transcript", opts)` | 엔진 창의 틀: `border`, `title`, `title_pos`, `footer`, `footer_pos`, `padding`, `winhl`과 `on_click`(엔진이 쓰지 않는 마우스 단추, 11장)만 (다른 칸은 오류). 글·커서·흐린 글·자동완성 자리는 porchr-ui가 틀 안에 둔다. 기본: 입력창은 한 줄 테두리와 제목 ` 입력 `, 대화 창은 틀 없음. `winhl`은 틀(`Normal`, `WinBorder`, `WinBorderNC`)과 입력창의 `Visual`, `Search`, `CurSearch`, `ComplHint`를 바꾸고 대화 글 안의 이름표는 바꾸지 않는다 |
| `close(w)` | 닫는다. 포커스가 있었으면 그 앞 창으로 |
| `get(name)` | 번호, 없으면 nil |
| `set_cursor(w, row)`, `get_cursor(w)` | 창의 커서 줄 (0부터) |
| `reveal(w, first, last?)` | 그 줄들이 보이게 스크롤한다 |
| `get_view(w)` | `{ width, height, top, floating, placed, rect, inner }`: 마지막 배치의 글 칸 크기와 맨 위 줄, 떠 있었나, 자리가 있었나 (처음 배치 전에는 nil), `rect`(틀까지)·`inner`(틀 안) = 화면 칸 `{ row, col, width, height }`. 엔진 창 `"input"`·`"transcript"`는 `width`, `height`, `floating = false`, `placed`, `rect`, `inner` (`top`은 없다). 처음 그리기 전에는 0이다: `on_ui("win")`을 쓴다 |
| `focus(w)` | 포커스를 옮긴다. 엔진 이름도 받는다 (`"input"`, `"transcript"`, `"permission"`. 지금 없으면 대화 창). `focusable = false` 창은 오류. 답을 기다리는 답 창의 포커스는 가져가지 않는다 (사용자 키 안에서 부를 때는 된다) |
| `hide(w, hide?)` | 숨기기(`true`, 기본)·보이기. `hide("input", …)`은 `input.toggle`처럼 입력창을 켜고 끈다. `"transcript"`는 숨길 수 없다 (배치에서 빼면 된다) |
| `set_term_cursor(w, row?, col?)` | 그 창에 포커스가 있을 때 터미널 커서를 글 칸 안 어디에 둘지 (row가 nil이면 지운다). 찾기 줄을 맡은 창은 포커스가 없어도 쓴다 |
| `get_prompt(w)`, `set_prompt(w, text)` | 글 받는 줄의 글을 읽고 바꾼다 |

떠 있는 `modal` 창(목록 창·글 받는 창)에 포커스가 있는 동안 porchr-ui는 그 창을 연 창을 포커스 모양으로 그리고 `on_ui("focus")`에 그렇다고 싣는다 (`to_modal`, `from_modal`). 그래서 그 창의 플러그인이 "나갔다"로 보지 않는다. 터미널 커서와 키는 진짜 포커스를 따른다.

## 배치 `porchr.layout`

### `porchr.layout.set(fn)`

`fn(screen)`은 `{ width, height }`를 받아 배치 나무를 돌려준다. 마지막으로 부른 것이 이긴다. porchr-ui는 화면 크기가 바뀔 때, Lua 창이 열리고 닫히고 숨고 설정이 바뀔 때, `refresh()` 뒤에 이 함수를 부르고, 나무를 크기로 푸는 것은 고리마다 한다. 오류면 알리고 다음에 부를 때까지 내장 기본 배치를 쓴다. 배치 함수가 없으면 내장 기본 배치다: 창 `transcript`, `progress`, `permission`, `input`, `tasks`, `header`, `footer`를 한 줄기로 (트리는 없다).

마디:

- `{ win = "이름" }`: 창
- `{ dir = "row" | "col", 마디, 마디, … }`: 가로·세로로 나눈다
- `{ gap = n, when_min = m, when_shown = 이름 | { 이름들 } }`: 빈칸 n. 남은 칸이 `when_min`보다 많을 때만, 그 창들 중 하나가 보일 때만

마디 칸: `size`(칸 수, `"N%"`, `"content"`: 창이 바라는 만큼, 입력창의 글 줄 수 같은), `min`, `max`(값 하나나 목록: 그중 큰 것까지. `"content"`에만), `grow`(남은 것의 비율), `float_if`(`true`면 흐름에서 빠지고 부모의 그 쪽 가장자리에 뜨고 포커스가 있을 때만 보인다: 좁은 화면의 트리), `pad_top`. 크기를 정한 마디를 끝(아래·오른쪽)에서부터 먼저 놓고, 그다음 빈칸, 마지막에 남은 것. 그래서 입력창·머리줄이 먼저 자리를 잡고 대화 창이 남은 칸을 갖는다.

### `porchr.layout.refresh()`

다음 고리에서 배치 함수를 다시 부른다.

### window 나누기·buffer 목록

배치의 `{ win = "transcript" }` 자리는 **buffer 자리**다. 엔진이 그 탭의 window 나눔으로 푼다 (배치 함수는 그대로). window가 하나면 전과 같다.

- **buffer:** 목록에 드는 볼 것. **session buffer**(porchr 세션 하나: 그 대화)와 **canvas buffer**(캔버스 하나를 읽기 전용으로, 파일이 바뀌면 다시 그린다)가 있고 목록·옮기기·빼기에서 똑같이 다룬다. 목록은 **탭마다** 따로이고 연 차례다 (`buffer.move_*`로 바꾼다). 그 탭에서 보거나 연 것이 든다 (에이전트가 띄운 sub 세션은 볼 때: 옵션 `buffer_subs`). `/clear`·흐름 넘기기로 이어진 새 세션은 목록의 그 자리를 갖는다 (옵션 `buffer_follow`)
- **window:** buffer 하나를 보인다. 종류가 없다 (종류는 buffer가 갖는다). 이름은 보이는 buffer로 정한다: canvas buffer면 `"canvas.<번호>"` (번호는 그 window의 것, 다른 canvas로 바뀌어도 같다), session buffer를 보이는 window(**session window**)는 마지막으로 포커스가 있던 것이 `"transcript"`, 나머지는 `"transcript.<번호>"`. 그래서 window가 대화 ↔ canvas로 바뀌거나 포커스가 다른 session window로 가면 이름도 바뀐다 (포커스도 따라간다: 포커스가 있는 session window는 늘 `"transcript"`라서 `win = "transcript"` 키맵·`porchr.state().focus`는 그대로다). Lua 창은 `canvas.<번호>`·`transcript.<번호>` 이름을 쓸 수 없다
- **window마다 buffer가 따로다** (nvim처럼): window를 나누면(`window.split`·`window.vsplit`) 새 window는 나눈 window의 buffer를 보이고, 그 뒤 buffer 동작(`buffer.*`)은 그 window만 바꾼다. 한 탭에 다른 세션을 보이는 window를 나란히 둘 수 있고 같은 세션을 여러 window에 보일 수도 있다: window마다 스크롤·글자 커서·고른 블록(`block.*`)이 따로다 (나눈 window의 자리에서 시작한다). 대화 글(블록·접기·그림)은 세션마다 하나다. 세션 고르기·트리·새 세션처럼 window 밖에서 바꾸면 지금 window(마지막으로 포커스가 있던 session window, 그것이 없으면 지금 window)만 바뀐다. `/clear`·흐름 넘기기로 이어진 새 세션은 옛 세션을 보이던 그 탭의 window가 모두 따라간다. window가 다른 세션을 보이게 되면 그 window의 보기만 새로 시작한다
- **탭의 지금 세션:** 지금 window(마지막으로 포커스가 있던 session window)가 보이는 세션. 입력창은 그리로 보내고(`porchr.state().session_id`) 답 창·머리줄·세션 트리의 지금 세션 표시도 그 세션을 따른다. 포커스가 다른 세션의 window로 가면 지금 세션이 바뀐다 (`on_ui("session")`. 그 세션을 다시 받지 않는다. 쓰던 글은 세션마다). 대화를 보이는 window가 없으면 그 탭에서 마지막으로 보인 session buffer (목록에 있는 동안): 보이지 않아도 입력창은 그리로 보낸다. 없으면 **welcome 상태**다
- **보이는 세션은 모두 실시간:** porchr-ui는 탭의 window가 보이는 세션마다 코어 이벤트를 받는다 (포커스가 없는 window도 에이전트 글이 바로 흘러 들어온다). 어느 window에도 보이지 않게 된 세션은 받지 않는다 (다시 보이면 처음부터 다시 받는다). `porchr.on`은 지금 세션의 이벤트만 넘기고, `{ shown = true }`로 등록한 함수에는 다른 window가 보이는 세션의 것도 넘긴다 ([이벤트](#이벤트-porchron-porchron_ui)). 다른 세션의 권한 요청·질문은 전처럼 알림·트리 표시로 알고(`on_ui("sessions")`의 `waits`), 답 창은 지금 세션의 것이다
- **welcome:** 탭에 지금 세션이 없는 상태. 새 탭, 목록의 마지막 세션을 뺐을 때, 마지막 탭의 마지막 window를 닫았을 때, 보던 세션이 지워지고 이 탭 목록에 다른 세션이 없을 때. 보일 것이 없는 window는 **welcome buffer**(목록에 들지 않는다, 종류 이름 `welcome`)를 보인다: 대화 자리라서 이름은 `"transcript"`이고, 글은 꾸미기 고리 `welcome`(아래 "대화 창 꾸미기 고리", 없으면 porchr-ui 기본 글)이다. 세션을 열면 welcome window가 그 세션이 되고, canvas를 열면(`"auto"`) 그 window에. 입력창은 그대로이고 첫 글을 보내면 porchr-ui를 띄운 폴더(`launch_cwd`)에 새 세션을 만들어 보낸다 (쓰던 글·그림이 같이 간다). welcome 상태에서 `porchr.state()`·`porchr.status()`의 `session_id`, `porchr.tabs()`의 `session_id`, `on_ui("session")`의 `to`는 nil이고 `cwd`는 띄운 폴더다. 지금 세션에 하는 동작(`session.delete`·`session.fork`·`agent.cancel`·`permission_mode.next`·`flow.handoff` …)은 알리기만 한다
- **캔버스만:** canvas buffer는 porchr가 아는 세션(어느 프로젝트의 것이든)의 main 폴더 `.porchr/canvas/` 아래 `.md`다 (sub의 main 폴더는 부모 세션의 폴더, 부모가 목록에 없으면 자기 폴더). 경로는 실제 경로로 맞댄다 (symlink로 들어간 캔버스 폴더는 캔버스, 그 안에서 밖을 가리키는 링크는 아니다). 그 밖의 파일은 buffer로 읽지 않는다: `canvas.open`(플러그인이 불러도: 오류)·`open.file*`·고르기 창은 알리기만. canvas buffer는 읽기 전용 보기다: 편집도, 에이전트에 닿는 기능도 없다
- **에이전트가 캔버스를 쓰면** (코어 알림 `canvas.written`, 모든 연결에): 지금 탭이 그 세션을 보이면(탭의 지금 세션이거나 window가 보인다) 옵션 `canvas_open`대로 (`"notify"` · `canvas_split` 쪽으로 `"split"` · `"window"` · 맨 끝 새 탭에 두고 가지 않는 `"tab"`). 지금 탭에 이미 보이는 캔버스면 바로 다시 읽기만 한다 (`"tab"`이면 어느 탭에 보여도, 크게 보기에 가려진 window면 다시 읽고 `"notify"`는 알린다). 포커스는 그대로다. 알림이 그 파일을 쓴 도구 블록보다 먼저 닿을 수 있다. 엔진 동작 `canvas.open_last`는 이 porchr-ui가 보는 세션에서 마지막으로 쓴 캔버스를 연다: 이 탭에 보이면 그 window로, 대화 window면 `canvas_split` 쪽에 나눠서, 아니면 지금 window에. 아직 없으면 알리기만
- **canvas window:** 대화 창과 같은 길로 그린다 (Markdown, 본문 버퍼의 글자 커서·`/` 찾기·고르기·복사·링크·`gx`·마우스). window마다 커서·스크롤이 따로다. `gx`의 상대 경로는 그 파일의 폴더에서. 마크·뛰기 목록은 세션의 대화 것이라 canvas에는 없다. 블록 동작(`block.*`·접기·`turn.*`)은 대화 창에서만. 틀 없이 왼쪽 여백 한 칸
- window 사이는 한 칸 줄 (`│`·`─`, 이름표 `WinBorderNC`). 줄이 만나는 칸은 이음새(`├` `┤` `┬` `┴` `┼`)이고, buffer 자리 맨 위에서 시작하는 세로 줄은 그 위 빈 여백(배치의 `pad_top`)을 지나 올라가 바로 위 가로 줄(buffer 줄 아래 구분선)에 잇는다: 칸 가운데 줄 `─`·`┴`는 `┬`·`┼`로, 칸 맨 위 줄 `▔`는 `│`로 (위 끝이 `▔`와 만난다). 지금 window(마지막으로 포커스가 있던 window, 입력창이 보내는 곳)에 닿는 칸과 그 모서리 이음새는 포커스가 있는 입력창 테두리 색 `WinBorder`다: 포커스가 입력창·세션 트리·목록 창에 있어도 그대로 (nvim의 지금 window처럼). window가 둘 이상이면 window마다 맨 오른쪽 한 칸을 비워 두고(글 폭이 한 칸 준다: 포커스가 옮겨도 다시 감기지 않게 모든 window에서), 지금 window는 그 칸의 위 3줄을 한 칸 통째로 `WinBorder` 색으로 칠한다: 가장 오른쪽 window는 오른쪽에 나눔 줄이 없어 window 안에 그린다. 크게 보기(`window.maximize`)는 지금 window만 buffer 자리 전체에 (다른 window가 보이는 buffer가 바뀌면 그만둔다)
- 목록에서 뺀 buffer를 보이던 window는 그 window의 바로 전 buffer(목록에 있는 것)로, 없으면 지금 세션(다른 window에 보여도: LazyVim `<leader>bd`처럼 window를 남긴다), 그것도 없으면 그 window를 닫는다 (마지막 window면 welcome). 나눈 새 window는 나눈 window의 buffer를 바로 전 buffer로 갖는다 (nvim `:vsplit 파일`의 `#`). 뺀 buffer는 그 window의 바로 전 buffer로 남아 `buffer.other`가 다시 연다 (nvim `:bdelete` 뒤의 `#`). 지운 세션·뺀 사이 없어진 파일은 바로 전 buffer에서도 빠진다 (그때 `buffer.other`는 알리기만). 지금 세션을 빼면 지금 window는 그 window의 바로 전 buffer(세션이면 그 세션이 지금 세션), 없으면 보인 차례로 그 앞 세션, 목록에 세션이 없으면 welcome 상태. 탭의 마지막 window를 닫으면(`window.close`) 다른 탭이 있으면 그 탭을 닫고, 마지막 탭이면 탭이 welcome으로 (buffer 목록도 비운다: 새 탭과 같다). porchr-ui를 나가는 것은 `quit`
- 보던 세션이 지워지면(다른 UI·`porchr rm`이 지워도) 이 탭 목록에서 가장 최근에 보인 세션으로, 그다음 목록의 다른 세션 차례로 (`buffer_subs`가 넣은 sub), 없으면 welcome
- 글 속 경로 (`open.file`·`open.file_split`): 커서 아래 경로(링크면 그 주소, `file://`도, 끝의 `:줄`·`:줄:칸`·`#조각`은 뗀다) → 커서가 있는(글자 커서가 없으면 고른) 도구 블록이 쓴 파일(Write·Edit의 `file_path`, 바꾼 내용의 경로) → nvim `gf`처럼 커서 뒤 같은 줄의 있는 파일. 상대 경로는 세션 폴더에서, canvas window면 그 파일의 폴더에서 (canvas는 상대 링크를 `글 (경로)`로 그려서 글 위에서도). 캔버스가 아니면(`.md`가 아니거나 캔버스 폴더 밖)·없는 파일·경로가 없으면 알리기만 (파일을 읽지 않는다)
- 대화로 뛰는 동작(세션 찾기 결과·`tasks.jump`·`porchr.transcript.jump`)은 대화를 보이는 window가 없으면 지금 window에 대화를 보인다
- window를 나누면(`window.split`·`window.vsplit`) 새 window(아래·오른쪽)도 같은 buffer를 보이고 포커스가 그리 간다: 대화 window면 그 세션, canvas window면 같은 canvas, welcome window와 시작 화면이면 welcome (시작 화면은 하나뿐)
- **크기는 nvim(`equalalways`)처럼:** window를 닫으면 그 window가 있던 묶음의 쪽(나란히 선 쪽)으로 크기를 고르게 한다: 닫은 뒤의 지금 window가 그 묶음에 바로 들었으면 그 묶음만, 묶음이 window 하나로 줄어 사라졌거나 다른 묶음의 window를 닫았으면 모든 window를 그 쪽으로. 나누면 나눈 window를 반으로 나누고, 같은 묶음의 다른 window(안에서 또 나뉘지 않은 것) 가운데 그 반보다 큰 것이 있으면 그 쪽으로 고르게 한다. 고르게 할 때와 `window.equal`은 window마다 같은 칸이라 안에서 또 나뉜 묶음은 그 window 수만큼 받는다. 칸은 nvim처럼 앞 window부터 반올림해 나눈다 (121칸을 셋이면 40·40·39)
- **탭:** window 나눔과 그 배치·buffer 목록·지금 세션·포커스를 탭마다 따로 갖는다. 새 탭(`tab.new`)은 welcome이고 맨 끝에, 탭을 닫으면(`tab.close`) 오른쪽 탭으로 가고 마지막 탭이면 왼쪽으로 (vim과 같다). 탭의 마지막 window를 닫으면(`window.close`) 다른 탭이 있으면 그 탭을 닫고, 마지막 탭이면 위처럼 welcome. 마지막 탭의 `tab.close`도 welcome. 탭을 닫아도 세션은 지우지 않는다
- 다른 세션을 보이는 탭으로 가면 porchr-ui가 그 세션에 붙는다 (`on_ui("session")`), 지금 세션이 없는 탭이면 welcome 상태. 포커스는 그 탭에 있던 창으로 (그 창이 없으면 그 탭의 지금 window). 코어와 끊겨 있으면 다른 세션의 탭으로 가지 않고 알린다
- **`tab_local = true`로 연 Lua 창은 연 탭에 속한다** (porchr-code의 세션 트리): 다른 탭에 있는 동안은 없는 것처럼 (이름으로도 번호로도 찾지 못한다, 그리지 않는다) 치워 두고, 그 탭으로 돌아오면 같은 번호로 되살린다. 닫은 탭의 창은 버린다. 그래서 탭마다 같은 이름의 창을 따로 열 수 있다 (porchr-code 세션 트리는 탭마다 열림·커서·접힘·보기 범위가 따로). 화면 플러그인은 `on_ui("tabs")`에서 지금 탭(`porchr.tabs()`의 `current`, 그 `id`)을 보고 자기 상태를 탭마다 둔다. 다른 Lua 창(머리줄·진행 줄·답 창·buffer 줄·떠 있는 창 …)은 모든 탭에 그대로다
- window 번호는 탭들이 같이 센다 (`canvas.<번호>`가 탭 사이에 겹치지 않는다). 다른 탭의 canvas window도 커서·스크롤을 지키고, 파일이 바뀌면 다시 읽는다
- 지운 세션은 모든 탭의 목록에서 빠진다 (그 탭의 지금 세션이었으면 그 탭은 위 규칙대로 다른 세션이나 welcome). `buffer_subs`는 부모 세션이 목록에 있는 모든 탭에 넣는다

### 시작 화면과 Restore

- **시작 화면:** porchr-ui를 세션 없이 켜면 첫 탭의 window 하나가 시작 화면이다 (종류 `start`, buffer 목록에 들지 않는다, window 이름 `"start"`, `porchr.state().focus`는 `"start"`). 제목과 메뉴만 있고 입력창은 없다 (지금 window가 다른 것을 보이면 입력창이 돌아온다). 키는 시작 화면 window의 키맵(`win = "start"`)이고 한 글자다. 조작 플러그인과 상관없이 같다 (`f` `session.pick` · `c` `canvas.pick` · `s` `snapshot.restore` · `r` `session.recent` · `n` `start.new` · `/` `search.sessions` · `e` `tree.toggle` · `q` `quit`, porchr-ui 내장 키맵도 묶는다). 메뉴는 거기 묶인 키를 짧은 이름으로 보인다 (꾸미기 고리 `start`·`start_title`). 세션을 열면(세션 트리·고르기 창·찾기) welcome처럼 시작 화면 자리에 그 세션이 뜨고, canvas도 그 자리에 연다. 시작 화면을 나누면 새 window는 welcome이다. 세션 id를 주고 켜면 시작 화면 없이 그 세션을 연다
- **ui-snapshot:** porchr-ui를 닫을 때(와 갑자기 끝날 때를 대비해 몇 초마다, 바뀌었으면) 탭들, 탭마다 window 나눔과 크기·window마다 buffer(세션·캔버스)·buffer 목록·세션 트리 열림·포커스, 지금 탭을 띄운 폴더(`--cwd`)마다 하나씩 상태 폴더에 남긴다 (`ui-snapshots/`, 형식 판 번호가 있고 모르는 판은 읽지 않고 알린다). 되살릴 것(세션·캔버스)이 없으면 남기지 않는다: 시작 화면에서 닫아도 지난 것이 남는다. 같은 폴더에서 porchr-ui를 여럿 띄웠으면 마지막에 닫힌 것이 남는다
- **Restore** (`snapshot.restore`, `s`): 이 porchr-ui를 켤 때 읽은 ui-snapshot을 묻지 않고 되살린다. 지운 세션·캔버스로 열 수 없게 된 파일은 건너뛴다 (그 window는 빠지고 남는 것이 없는 탭은 뺀다). 세션 트리가 열려 있던 탭은 처음 지금 탭이 될 때 화면 플러그인의 `tree.show`를 부른다 (등록한 플러그인이 없으면 알리지 않는다)
- 배치는 porchr-ui를 닫으면 사라진다

읽기는 `porchr.tabs()`, 바뀌면 `on_ui("tabs")` (탭을 바꾸면 같은 고리의 `on_ui("session")`·`on_ui("focus")`보다 먼저 온다).

## 이름표·테마·아이콘 세트

### `porchr.hl`

| 함수 | 뜻 |
|---|---|
| `set(name, spec, { default = true }?)` | 이름표를 정한다. `name`은 `[A-Z][A-Za-z0-9]*` (엔진 이름표나 자기 이름). `spec`: `fg`, `bg`, `sp`(밑줄 색), `bold`, `italic`, `underline`, `undercurl`(밑줄로 그린다), `strikethrough`, `reverse`, `dim`, `link`(다른 이름표를 따라간다), `default`(아직 정한 것이 없을 때만) |
| `get(name)` | 푼 꾸밈 표 (이긴 정의가 link면 `link`도), 모르는 이름이면 `{}` |
| `list()` | 이름표 이름 전부 |

이기는 정의: `porchr.hl.set` > 테마 파일 > 엔진 기본값 (색 없이: 굵게·뒤집기·흐리게와 link) > `set(…, { default = true })`. 그래서 사용자 `init.lua`의 색은 테마를 바꿔도 남고, 부품 플러그인은 테마를 덮지 않고 자기 기본값을 놓을 수 있다.

엔진 이름표 (`src/theme.rs`의 `Hl`): `Normal` `NormalFloat` `Dim` `Accent` `Attention` `Ok` `Warn` `Error` `Info` `Visual` `Search` `CurSearch` `Yank` (기본) 그리고 `FlashBackdrop` `FlashMatch` `FlashCurrent` `FlashLabel`(flash.nvim과 같은 이름: 흐린 글, 맞는 곳, 다음 맞는 곳, 이름표·찾는 글자) `StateIdle` `StateRunning` `StateWaiting` `StateExited` `AgentBusy` `UserPrompt` `UserPromptMark` `UserPromptBg` `Thinking` `ToolRunning` `ToolDone` `ToolFailed` `ToolTitle` `ToolOutput` `DiffAdd` `DiffDelete` `Asking` `Allowed` `Denied` `PlanDone` `PlanActive` `TurnEnd` `TurnCancelled` `TurnError` `ErrorMsg` `BlockBar` `ScrollBar` `MdH1` `MdH2` `MdH3` `MdCode` `MdCodeBlock` `MdQuote` `MdDeco` `MdLink` `WinBorder` `WinBorderNC` `CursorLine` `AskBorder` `AskSelected` `AskHint` `TreeCursorLine` `TreeFolder` `TreeCurrent` `FloatBorder` `FloatHint` `ConfirmBorder` `Notify` `NotifyWarn` `NotifyError` `WhichKey` `WhichKeyGroup` `WhichKeyDesc` `PickerCursor` `PickerPrompt` `CmdlinePrompt` `NotFound` `Pmenu` `PmenuSel` `PmenuMatch` `PmenuExtra` `PmenuBorder` `ComplHint`. 화면 플러그인은 자기 이름표를 정한다 (porchr-code: `AgentVerb`, `PermissionAuto`, `TreeCursor` …).

### `porchr.theme`

| 함수 | 뜻 |
|---|---|
| `list()` | `{ {name, background, desc, source}, … }` (읽는 동안은 빈 표). `source`는 보이는 글 |
| `set(name)` | 읽는 동안이면 기본 테마를 놓는다 (`porchr.opt.theme`). 그 뒤면 이 porchr-ui가 꺼질 때까지 그 테마로 (모르는 이름은 오류) |

### 테마 파일

porchr-ui 안에는 테마가 없다. 테마는 이름표를 정하는 TOML 파일이다. porchr-ui는 읽은 플러그인 폴더(매니페스트가 있는 폴더)의 `themes/*.toml`을 모두 읽고(기본 셋 `terminal`, `catppuccin-mocha`, `catppuccin-latte`는 porchr-code의 `theme` 플러그인에 있다), 그다음 설정 파일 옆 `~/.config/porchr/themes/*.toml`을 읽는다 (읽기만 한다). 이름이 같으면 뒤의 것이 이기므로 사용자 것이 이긴다. 쓰는 테마: `[ui] theme` > `porchr.opt.theme` > 테마 없음 (색 없는 엔진 기본). `porchr.theme.set`과 `theme.pick` 창은 이 porchr-ui가 꺼질 때까지만 바꾼다.

```toml
name = "catppuccin-mocha"        # 없으면 파일 이름
background = "dark"              # "dark" | "light" (테마 고르기 창에 보인다)
desc = { en = "…", ko = "…" }    # 선택: 설명 (글 하나도 된다)
[palette]                        # 선택: [hl]에서 쓸 색 이름
base = "#1e1e2e"
text = "#cdd6f4"
[hl]                             # 이름표 이름 = 정의
Normal = { fg = "text", bg = "base" }
CurSearch = { fg = "base", bg = "red", bold = true }
TreeFolder = { link = "Info" }               # 다른 이름표를 따라간다
AgentBusy = { link = "Warn", bold = false }  # 따라가면서 조금 바꾼다
```

- `[hl]`의 키는 이름표 이름이다: 엔진 것(위)과 화면 플러그인 것 (porchr-code의 `AgentVerb`, `TreeCursor` …). 정의는 `porchr.hl.set`과 같은 칸을 받는다: `fg`, `bg`, `sp`, `bold`, `italic`, `underline`, `undercurl`(밑줄로 그린다), `strikethrough`, `reverse`, `dim`, `link`. 꾸밈을 `false`로 적으면 따라간 이름표의 그 꾸밈을 뺀다.
- 색: `#rrggbb`, ANSI 이름 (`red`, `bright-red`, `dark-gray` …), 0~255, palette 이름, `none`(터미널 기본색).
- 테마가 적은 이름표는 그 이름표의 엔진 기본값을 통째로 바꾼다 (nvim `nvim_set_hl`과 같다). 적지 않은 이름표는 기본값 그대로. 플러그인·`init.lua`의 `porchr.hl.set`은 그래도 테마를 이긴다.
- 이름표 이름이 아닌 것이나 모르는 색은 그 항목만 건너뛰고 알린다.
- `Normal`에 바탕색이 있으면 porchr-ui가 화면 전체를 그 색으로 칠한다 (떠 있는 창은 `NormalFloat`). `[ui] transparent = true`면 `Normal`의 바탕색(과 같은 바탕색을 가진 이름표)을 칠하지 않고, `[ui] transparent = "all"`이면 `NormalFloat`의 바탕색(과 같은 바탕색을 가진 이름표)도 칠하지 않는다.

### `porchr.icons`

| 함수 | 뜻 |
|---|---|
| `set(name, { 아이콘이름 = "글리프", … })` | 아이콘 세트를 정하거나 더한다. 글리프는 한 칸이거나 빈 글. 이름: 엔진 아이콘 이름, 또는 이름표 꼴의 자기 이름 |
| `get(name, default?)` | 지금 세트의 글리프. 세트에 없으면 엔진 아이콘은 `plain` 글리프(`ToolKind*`는 `plain` 글리프가 없어 `default`나 `""`), 자기 이름은 `default` (없으면 `""`). `"SessionRunning"`은 도는 아이콘(모든 세트에서 점자 스피너 `⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏`, 80 ms)의 지금 칸 |

쓰는 세트: `[ui] icons` > `porchr.opt.icons` > `plain` (없는 세트면 알리고 `plain`). 엔진 아이콘 이름: `SessionIdle` `SessionWaiting` `SessionExited` `ToolRunning` `ToolDone` `ToolFailed` `ToolUnknown` `Plan` `Permission` `Question` `Error` `Mail` `MailReport` `FlowGate` `FlowReport` `Forked` `Adopted` `AutoWaiting` `AutoContinued` `AutoStopped` `NotifyWarn` `NotifyError`, 도구 종류 아이콘 `ToolKindRead` `ToolKindEdit` `ToolKindDelete` `ToolKindMove` `ToolKindSearch` `ToolKindExecute` `ToolKindThink` `ToolKindFetch` `ToolKindSwitchMode` `ToolKindOther` (세트가 정했을 때만 상태 아이콘 뒤에 붙는다).

## 마우스

기본으로 켜져 있다 (`porchr.opt.mouse`, `false`면 끈다). 그래서 터미널의 글 고르기는 Shift+끌기다. Neovim의 `mouse=a`와 같은 길이다:

- 왼쪽 단추로 누르면 누르는 중인 키(연산자, 숫자 접두, which-key 창)를 버리고, 마우스 밑 창(맨 위 창)이 포커스를 받으면 그 창으로 가고, visual 고르기는 끝난다. 글을 받는 모드(INSERT)에서 이렇게 다른 창으로 가면 (입력창·답 창·떠 있는 목록 창 밖. 대화 창은 늘) 글을 받지 않고 visual도 아닌 첫 모드로 간다 (Esc와 같다, 조작 플러그인에 그런 모드가 있으면). 포커스를 잃은 떠 있는 목록·고르기 창은 그 플러그인이 닫는다 (porchr-code pickers는 Esc와 같게). 그 창 밖의 포커스를 받는 것이 없는 곳을 누르면 포커스는 그 창을 연 창으로 돌아간다. 오른쪽·가운데 단추는 플러그인에 넘기기만 한다 (아래): 포커스·모드·누르는 중인 키는 그대로다.
- **대화 창과 입력창**(엔진 창), 왼쪽 단추: 한 번은 그 글자로 커서 (블록 단위 대화 창, 곧 모드 없는 조작에서는 그 블록을 고른다), 두 번은 낱말, 세 번은 줄을 고른다. 끌면 누른 글자부터 고른다. 누른 창 안에서만: 가장자리를 넘기면 거기서 멈추고, 창 위·아래로 넘기면 그쪽으로 넘어가며 고르기가 늘어난다 (마우스를 멈춰 두어도 놓을 때까지 넘어가고, 창에서 멀수록 빠르다). 조작 플러그인이 그 종류의 visual 모드(`visual = "char"`, 세 번은 `"line"`)를 정의했으면 그 모드로 들어가 고른 채 남는다 (porchr-nvim: VISUAL, 그다음 `y`). 아니면 단추를 놓을 때 고른 글을 클립보드로 복사하고 알리며 고르기는 남지 않는다. 여러 번 누르기는 같은 칸을 같은 단추로 0.5초 안에 (Neovim `mousetime`), 넷째는 다시 한 번이다. 오른쪽·가운데 단추는 그 창의 `on_click(ev)`로 (`porchr.win.set_config("transcript", { on_click = fn })`), `ev = { win, row, col, button, kind = "press", clicks }` (`row`는 그 창 글의 위에서부터 화면 줄, `col`은 글 칸 안 칸). porchr-ui는 그 밖에 아무것도 하지 않는다. 대화 창 질문 밑 그림 줄의 글자를 왼쪽 단추로 끌지 않고 한 번 누르면 뗄 때 화면 플러그인 동작 `image.view`를 부른다 (그 줄은 장식이라 두 번 누르기를 기다리지 않는다. 글 뒤 빈칸은 아니다. 그 칸의 두 번·세 번 누르기의 이어진 누르기는 버린다: 연 창을 닫거나 낱말을 고르지 않게, [동작](#화면-플러그인-동작-이름)). 질문 그림 상자(대화 글 줄에 붙은 그림 상자 `float` 중 `anchor`가 이 세션의 그림이 붙은 질문 seq인 것)에 그려진 그림을 그렇게 눌러도 같다: 그 질문의 첫 그림부터 (그림보다 큰 상자의 빈 곳은 아니다).
- **링크 칸**(대화 창의 링크 글·보이는 ` (주소)`·표 안 링크 글·맨 주소·두 줄로 나뉜 링크, Lua 창 조각의 `link`): 왼쪽 단추로 끌지 않고 한 번 누르고 뗀 뒤, 두 번 누르기 시간 안에 같은 칸을 이어 누르지 않으면 porchr-ui가 그 주소를 연다 (macOS `open`, 그 밖 `xdg-open`). 다른 칸을 누르면 그때, 0.5초보다 오래 누르면 뗄 때 연다. 누르기가 하는 다른 일(커서 놓기, 블록 고르기, `on_click`)은 그대로 같이 한다. 어느 클릭인가는 바깥 터미널로 정한다: macOS의 Ghostty·Warp는 그냥 클릭 (Cmd는 마우스 보고에 실리지 않아 Cmd+클릭도 그냥 클릭으로 온다), 그 밖은 Ctrl·Alt가 실린 클릭만, 마우스를 받는 앱 위에서도 스스로 링크를 여는 터미널(VS Code)에서는 열지 않는다. tmux 안이면 클릭할 때마다 tmux 클라이언트의 `client_termname`·`client_termtype`으로 본다. 떠 있는 창이 덮은 칸은 열지 않는다. 조각에 `click`이 있으면 `click`만 한다. `porchr.opt.mouselinks = false`면 열지 않는다.
- **Lua 창:** 버퍼 조각에 `click`이 있으면 왼쪽 단추로 누를 때 그 동작을 하거나(`click = "이름"`) 그 함수를 부른다(`click = fn(ev)`). 나머지는 모두 창의 `on_click(ev)`로: 모든 단추의 누르기, 그 창에서 누른 왼쪽 단추의 끌기와 떼기 (창 밖이어도 누른 창에, 가장 가까운 줄로). `on_click`이 없는 엔진 커서 창은 왼쪽 단추로 누른 줄로 커서가 간다. 바퀴가 그 창을 넘긴 뒤에도 `kind = "wheel"`, `button = "up" | "down"`, `lines`로 온다 (보이는 줄만 그리는 창은 스스로 커서를 옮긴다: porchr-code pickers). `ev = { win, row, col, button = "left" | "right" | "middle" | "up" | "down", kind = "press" | "drag" | "release" | "wheel", clicks, lines, data }` (`row`는 버퍼 줄, `col`은 창 안 칸, `clicks`는 위와 같이 1~3, `data`는 그 줄의 `data`). 앞 판의 porchr-ui는 왼쪽 누르기만 보냈다: `ev.kind`와 `ev.button`을 보고 움직인다.
- 바퀴는 마우스 밑 창으로 포커스를 옮기고 그 창을 `porchr.opt.mousescroll`줄(3) 넘긴다. 포커스를 받지 않는 창(머리줄, 알림 창) 위에서는 누르는 중인 키만 버리고 아무것도 하지 않으며 (떠 있는 창도 그대로), 가로 바퀴는 버린다. 엔진 커서는 보이는 줄 안으로 따라오고 (Ctrl+e·Ctrl+y처럼) 끝까지 내리면 마지막 줄로 간다. 블록 단위 대화 창에서는 고른 블록이 보이는 곳으로 따라온다. 위로 굴려 둔 동안 새 글이 오면 대화 창은 그 자리에 머물고, 맨 아래로 오면 다시 따라간다 (누른 블록을 밀어내지는 않는다). 플러그인 커서는 `on_ui("scroll")`로 따라가게 한다.
- 창 경계를 끌어 크기를 바꾸지는 않는다.
- 확인 창·처음 실행 창·찾기 줄이 떠 있는 동안 마우스는 받지 않는다.

## 타이머와 작업

| 함수 | 뜻 |
|---|---|
| `porchr.timer.start(ms, fn, { rep = true }?)` | `ms`(1 이상) 뒤에, `rep`면 `ms`마다 `fn()`을 부른다 → 타이머 번호 |
| `porchr.timer.stop(id)` | 멈춘다 → 있었나 |
| `porchr.system(argv, opts?, fn?)` | 명령을 뒤에서 돌린다 (nvim `vim.system` 모양) → `{ id, pid, kill }` (`job:kill()`) |

`porchr.system`의 opts: `cwd`, `env`(porchr-ui의 환경에 더한다. 값이 `false`면 그 변수를 물려주지 않는다: `GIT_DIR` 같은 것), `stdin`(글), `timeout`(ms). `fn(res)`는 `{ code, signal, stdout, stderr, timed_out, truncated }`를 받는다 (출력은 저마다 1 MiB까지). 작업은 제 프로세스 묶음에서 돈다: 터미널을 읽지 못하고, 시간 넘김·`kill()`·porchr-ui가 꺼질 때 묶음째 끈다. 콜백은 출력 파이프가 닫힌 뒤에 온다 (명령이 남긴 자식 프로세스가 쥐고 있으면 timeout에). 띄우지 못하는 명령은 Lua 오류다. 읽다가 고장 난 플러그인의 타이머·작업은 지운다.

## 그림과 소리

### 그림 `porchr.image`

창 안의 그림. kitty graphics protocol로 그린다. 그림을 터미널에 보내고 창 글 칸에 놓는 것은 porchr-ui가 하고, 플러그인은 어디에 둘지만 정한다.

| 함수 | 뜻 |
|---|---|
| `porchr.image.load(path)` | PNG·GIF·JPEG·WebP를 읽는다 → 그림 번호, 못 읽으면 `nil, 까닭`. 상대 경로는 플러그인을 읽는 동안 그 플러그인의 시작 파일(`entry`)이 있는 폴더에서 (그 뒤에는 절대 경로를 준다: `info(img).path`). GIF는 프레임을 두고 터미널이 끝없이 돌린다. JPEG·WebP는 풀어서 PNG 한 장으로 보낸다 (움직이는 WebP는 첫 장면). 한도: 파일 64 MiB, 한 변 8192픽셀, GIF 프레임 500개. 파일을 읽고 머리(크기·프레임 수)와 한도만 보고 바로 돌아온다: GIF·JPEG·WebP의 프레임은 porchr-ui가 뒤에서 풀고, 그동안 그 그림의 칸은 비어 보인다 (다 풀면 그린다). 머리는 맞는데 풀다 틀린 그림(깨진 자료)은 그림 번호를 받고, porchr-ui가 그 오류를 알리고 그 그림은 그리지 않는다: 그 그림의 놓기는 칸도 대화 창 상자 자리도 차지하지 않는다. 그 파일이 그대로면 다음 `load`는 바로 `nil, 까닭`이다 (PNG는 전처럼 터미널이 푼다) |
| `porchr.image.info(img)` | `{ width, height, frames, path }` (픽셀), 없으면 nil. 다 풀기 전에도 다 있다 |
| `porchr.image.unload(img)` | 그 그림과 그 놓기를 지운다 → 있었나 |
| `porchr.image.place(img, opts)` | 놓는다 → 놓기 번호 |
| `porchr.image.set(id, opts)` | 준 칸만 바꾼다 → 있었나 |
| `porchr.image.remove(id)` | 치운다 → 있었나 |
| `porchr.image.support()` | `{ mode, under_text, cell }`: 여기서 그리는 길(아래), `z < 0`을 그리나, 칸 하나의 픽셀 크기 `{ width, height }` (터미널이 알려 주지 않으면 nil) |
| `porchr.image.background(at, value, opts?)` | 화면 배경(`at = "screen"`)이나 창 배경을 정한다 ([배경](#배경)) |

`place`의 opts:

| 칸 | 뜻 |
|---|---|
| `win` | 꼭 준다. 창 이름이나 번호, 엔진 창 `"input"`·`"transcript"`. 그 창을 그리는 동안 보인다 |
| `row`, `col` | 창 글 칸(틀 안)에서 상자가 시작하는 자리, 0부터. 음수면 위·왼쪽으로 나가서 시작한다 (나간 곳은 잘린다) |
| `width`, `height` | 상자 크기: 칸 수나 글 칸의 `"50%"` (가로·세로 297칸까지). 없으면 `row`·`col`부터 글 칸 끝까지 |
| `fit` | `"contain"`(기본: 그림 전체를 비율 그대로 가운데), `"fill"`(상자에 맞게 늘인다), `"cover"`(비율 그대로 상자를 채우고 가운데를 남긴다) |
| `z` | 정수, 기본 0. 0 이상: 글 위 (밑 칸은 빈 칸). 음수: 글 아래. -1073741824보다 작으면 제 바탕색이 있는 칸 밑으로도 |
| `float` | `win = "transcript"`일 때만: `"left"`·`"right"`면 대화 글이 비켜 흐르는 그림 상자가 된다 (아래). `set`에서 `false`면 보통 놓기로 돌아간다 |
| `anchor` | `float`일 때: 상자가 대화 글 어디에 붙나. `"end"`(기본: 상자 아래 끝이 대화 마지막 줄), `"start"`(대화 첫 줄), 이벤트 `seq`(그 이벤트가 든 블록의 첫 줄, `porchr.transcript.current_block().seq` 같은 것) |
| `session` | `seq`에 붙일 때: 그 세션을 볼 때만 상자를 보인다 (seq는 세션마다 따로다). 없으면 그 seq가 있는 어느 세션이든 |
| `clear` | `seq`·`"start"`에 붙일 때: `true`면 그 블록이 상자 아래 끝까지 차지한다. 다음 블록은 상자 밑 한 줄 뒤에서 시작하고 (그 사이는 빈 줄), 대화 끝 블록이면 대화가 상자 아래 끝까지 늘어난다. 기본 `false`: 다음 블록 글도 상자를 비켜 감긴다 |

`support().mode`:

- `"kitty"`: tmux 밖, kitty graphics 물음에 답한 터미널 (Ghostty, kitty 등). 그림을 바로 놓는다. `z < 0`도 된다.
- `"tmux"`: tmux 안. 그림 자료는 tmux를 지나 보내고(`allow-passthrough`가 `on`이나 `all`이어야 한다) 상자는 유니코드 자리 글자(U+10EEEE)로 채운다. tmux가 글처럼 두고 옮긴다 (스크롤, 창 바꾸기). 바깥 터미널이 자리 글자를 그려야 한다: Ghostty 1.4.0 이상, kitty 0.28.0 이상. 글 아래 그림(`z < 0`)은 자리 글자로 그릴 수 없고(자리 글자 칸에는 글을 둘 수 없다), tmux를 지나 바로 놓으면 tmux가 그림을 몰라서 창 바꾸기·copy-mode 스크롤·다른 클라이언트 붙기에서 남거나 어긋난다. 그래서 엔진이 다 그린 화면의 빈 칸 하나에 1x1 투명 그림의 자리 글자(닻)를 쓰고 (오른쪽 아래부터 고른다. 그 칸이 비어 있는 동안은 그대로, 글이 덮으면 옮긴다) 그림의 보이는 부분마다 그 칸을 기준으로 놓는다. 바깥 터미널은 닻이 화면에 있을 때만 그리니 tmux가 다시 그릴 때 닻과 같이 사라지고 돌아온다. 상대 놓기를 아는 바깥 터미널이 있어야 한다: Ghostty 1.4.0 이상, kitty 0.31.0 이상 (kitty 0.28~0.30은 `under_text = false`). 그림이 패인으로 잘리지 않고, tmux 팝업이 닻을 덮으면 숨고, tmux `choose-tree` 미리보기가 닻을 베낀다 (porchr-ui 안내서 "tmux에서").
- `"none"`: 그리지 않는다. 글 위 그림은 빈 상자, 글 아래 그림은 없다.

tmux 안(`"tmux"`, `auto`)에서는 붙은 터미널에 따라 바뀔 수 있다: 자리 글자를 못 그리는 터미널(이름을 모르는 터미널, Ghostty 1.4.0·kitty 0.28.0보다 옛 판)이 같이 붙어 있는 동안은 `"none"`이다 (porchr-ui가 2초마다·포커스·크기 바뀜 때 본다. 붙은 터미널이 없는 동안은 `"tmux"` 그대로). kitty 0.28~0.30만 붙었으면 `under_text = false`. 바뀌어도 플러그인에 알리지 않는다: 그 뒤에 부른 것부터 바뀐 값이다.

설정 파일 `[ui] images = "auto"`(기본) `| "always" | "never"`가 고른다. `auto`는 tmux 밖이면 켤 때 터미널에 묻고, tmux 안이면 묻지 않고(답이 키로 바뀌어 다른 패인에 들어갈 수 있다) tmux에 `allow-passthrough`와 바깥 터미널 이름(`client_termtype`)을 읽는다. `always`는 보지 않고 켠다 (글 아래 그림도).

- 그림은 다 그린 뒤에도 그 창 것인 칸에만 보인다: 위에 뜬 창이 덮은 곳은 보이지 않는다 (떠 있는 창은 양옆 한 칸도 지운다).
- tmux 안에서 tmux는 `allow-passthrough on`이면 숨은 패인(다른 창, 다른 패인을 확대했을 때)이 보낸 것을, `on`·`all` 모두 copy-mode·choose-tree 중인 패인이 보낸 것을 버린다. porchr-ui는 그 패인이 보낼 수 있을 때 그림 자료와 지우기를 보내고(1초마다 다시 본다), 자료를 보내는 중에 그 패인이 숨거나 copy-mode에 들어갔으면 보일 때 다시 보낸다. 다른 터미널이 붙으면(그린 그림이 있는 동안 2초마다, 포커스·크기 바뀜 때 붙은 클라이언트를 본다) 그림을 다시 보낸다. 크기가 바뀌기만 했으면 놓기만 다시 한다 (자료마다 가상 놓기를 붙여 두어 화면 지우기에 남는다).
- tmux는 클라이언트로 나갈 출력이 한도(가로×세로×8바이트)를 넘으면 버퍼를 통째로 버리고 잠깐(100ms 단위) 막는다. 글은 tmux가 다시 그리지만 그림 자료는 다시 보내지 않는다. 그래서 porchr-ui는 한 프레임의 그림 명령을 글보다 먼저 보내고 (tmux는 passthrough가 남아 있는 동안 넘친 출력을 버리지 않는다), 그림 명령을 보낸 뒤 그 패인의 세션에 붙은 클라이언트가 버린 양(`#{client_discarded}`)이 늘었으면 더 늘지 않게 된 뒤(계속 늘면 3초 뒤) 그림을 모두 다시 보낸다 (이어서 버려지면 세 번까지). 상자 픽셀보다 큰 그림은 `contain`도 비율을 지켜 상자 안으로 줄여 보낸다
- 같은 tmux 세션에 자리 글자를 그리지 못하는 터미널로 붙은 클라이언트에는 자리 글자가 이상한 글자로 보인다.
- `$EDITOR`로 나갈 때와 porchr-ui가 끝날 때 그림을 지운다. `$EDITOR`에서 돌아오면 다시 그린다.
- 읽다가 고장 난 플러그인의 그림·놓기는 지운다. `porchr.reload()`는 그림 없이 시작한다.

**대화 창 안 그림 상자 (`float`).** 상자는 대화 글의 일부다: 글과 같이 스크롤한다. 상자 옆 줄은 창 폭에서 상자와 한 칸을 뺀 폭이라 글이 상자를 비켜 감기고, 상자 아래에서는 다시 창 폭으로 감긴다. 상자 옆이 아닌 줄은 상자가 없을 때와 같다. 글자는 하나도 버리지 않는다: 복사·찾기·커서가 상자가 없을 때와 같은 글을 본다. 왼쪽 상자는 블록 여백 2칸 뒤에 놓이고 그 옆 줄은 상자 뒤에서 시작한다.

- `row`·`col`은 쓰지 않는다. `width` 기본은 대화 창의 `"25%"`, `height` 기본은 그 폭에 그림이 드는 높이 (`fit`은 상자 안에서 그대로).
- 한쪽 상자가 겹치면 뒤 상자를 아래로 민다. 양쪽 상자 사이 글이 10칸보다 좁아져도 뒤 상자를 민다. 글이 10칸보다 좁아지는 상자는 놓지 않는다.
- `"end"` 상자는 밀 수 없다: 한쪽에 하나, 둘 사이 글이 10칸보다 좁아지는 둘째 것은 놓지 않고, 같은 쪽 `"end"` 상자에 닿거나 반대쪽 `"end"` 상자 옆에서 글을 10칸보다 좁히는 다른 상자도 놓지 않는다.
- `"end"` 상자 옆은 상자 첫 줄부터 끝까지 좁게 감는다. 그 글이 상자 높이에 딱 맞지 않으면 상자 위 몇 줄도 좁다 (상자가 창에 비해 넓을수록 더).
- 접힌·숨긴 작업 과정(`block.close`·`transcript.toggle_work`) 안 블록의 `seq`면 상자는 그다음 보이는 줄에 붙는다. 그 뒤에 보이는 줄이 없으면 상자가 없다.
- 대화 마지막 줄 아래로 나가거나 위 상자에 밀려 그 아래로 간 상자는 대화 밑 빈 줄에 그리고 대화 창 아래에서 잘린다 (스크롤 범위는 늘지 않는다). 대화에 줄이 하나도 없으면 상자가 없다.
- 상자는 다른 그림처럼 그린다 (tmux 안에서는 자리 글자라 거기서도 된다). `mode = "none"`이면 상자 자리는 빈 칸이다.

### 배경

화면 전체 밑에 그림 한 장, 창마다 한 장: `porchr.image.background(at, value, opts?)`.

| 인자 | 뜻 |
|---|---|
| `at` | `"screen"`(화면 배경)이나 창 이름: 엔진 창(`"transcript"`·`"input"`), 화면 플러그인의 창(porchr-code: `"tree"`·`"header"` …), 다른 플러그인의 창 (아직 열리지 않은 창도) |
| `value` | 그림 번호(`load`가 준 것). `"screen"`: 그 창에 화면 배경이 비친다 (창에만). `"none"`: 그 자리에 배경 없음. `nil`: 정한 것을 지운다 (기본값으로) |
| `opts` | 그림과만. `fit`: `"cover"`(기본)·`"contain"`·`"fill"` (`place`와 같다). `border`(창 배경만): `true`(기본)면 창 테두리까지 덮고, `false`면 틀 안만 덮고 테두리에는 화면 배경이 비친다 |

- **창 배경이 그 창을 덮고, 나머지는 화면 배경이 채운다:** 화면 배경이 비치는 창, 테두리, 창 사이 빈 줄. 모드는 없다: 화면 전체에 한 장이면 화면 배경만, "트리만 따로"면 화면 배경 + `tree` 창 배경. 다른 플러그인이 더한 창에도 같은 규칙이 맞는다.
- **자리마다 하나.** 같은 자리에 다시 정하면 바뀐다 (어느 플러그인이 정했든). 배경은 `place`와 따로라 두 플러그인이 한 창에 그림 둘을 겹치지 못한다.
- **기본값:** 화면 배경은 없다. 창은 화면 배경이 비치는데, 입력창과 떠 있는 창(고르기 창·알림·which-key·자동완성 메뉴 …)은 비치지 않는다: 그 자리는 화면 배경에서 빠진다 (거기서 치거나 보이는 글이 읽히게). 바꾸려면 `"screen"`이나 그림을 준다. 화면이 배치의 경계보다 좁아 붙은 창이 떠 있는 창이 되면(porchr-code의 트리) 그때는 떠 있는 창의 기본값을 따른다.
- **설정 파일이 이긴다.** 설정 파일 `[ui.background]`(키는 `screen`과 창 이름, 값은 그림 경로·`"none"`·`"screen"`)가 적은 키는 플러그인이 정한 것보다 먼저다. 적지 않은 키는 플러그인이 정한다. 그래서 플러그인이 옵션을 열어 두지 않은 곳도 사용자가 배경을 바꿀 수 있다.
- 배경은 글 아래 그림과 같은 길로 그린다 (`support().under_text`: tmux 밖은 바로 놓고, tmux 안은 닻에서 상대 놓기). `z`는 porchr-ui가 그 자리 바탕(`Normal`, 떠 있는 창 안은 `NormalFloat`)으로 고른다: 테마가 그 바탕을 칠하면 모든 칸에 바탕색이 있어 바탕색 위·글 밑(-1073741824), 칠하지 않으면 바탕색이 있는 칸 밑(-2000000000)이라 고른 줄·찾기 칠하기가 그림 위에 보인다. 플러그인이 그보다 큰 `z`로 글 아래에 놓은 그림은 배경 위에 그린다. 297칸 한도(자리 글자의 한도)는 없다.
- 떠 있는 창의 창 배경, 또는 `"screen"`으로 그 창에 비치는 화면 배경은 그 창을 그린 뒤에 그린다. 뒤에 그 위에 그린 떠 있는 창은 그 자리를 뺀다. 떠 있는 창은 양옆 한 칸도 지운다: 배경(`"screen"`이나 그림)이 있으면 거기에 화면 배경이 비치고, 없으면 그 칸도 비운다. `border = false`는 붙은 창과 같다: 테두리에 화면 배경이 비친다.
- 읽다가 오류가 난 플러그인이 정한 배경은 지운다. `unload(img)`는 그 그림을 쓰는 배경을 지운다. `porchr.reload()`는 배경 없이 시작한다 (설정 파일 것은 다시 읽는다).

```lua
-- "화면 전체" / "트리만 따로"를 고르게 하는 테마 플러그인
local bg = assert(porchr.image.load("assets/background.png"))
porchr.image.background("screen", bg)
if tree_apart then
  porchr.image.background("tree", assert(porchr.image.load("assets/tree.png")))
end
```

### 소리 `porchr.sound`

porchr-ui가 운영체제의 소리 명령으로 뒤에서 소리 파일을 낸다: macOS `afplay`, Linux `paplay`(PulseAudio·PipeWire), `paplay`가 없으면 `aplay`(ALSA: WAV만, 소리 크기 없음). 명령은 porchr-ui가 켤 때 `PATH`에서 찾는다. 소리는 터미널을 지나지 않아 tmux와 상관없다. ssh로 먼 곳에서 띄우면 porchr-ui가 도는 기계에서 난다.

| 함수 | 뜻 |
|---|---|
| `porchr.sound.load(path)` | 소리 파일을 본다 → 소리 번호, 못 쓰면 `nil, 까닭`. 64 MiB 이하 파일인지만 본다 (형식은 명령이 읽는다). 상대 경로는 플러그인을 읽는 동안 그 플러그인의 시작 파일이 있는 폴더에서: 플러그인의 소리는 읽을 때 load해 두고 뒤에 낸다 |
| `porchr.sound.play(sound, opts?)` | 소리 번호나 경로(절대 경로·`~/`, 상대 경로는 읽는 동안만)를 낸다 → 낸 번호, 못 내면 `nil, 까닭` (명령이 없다, 너무 많이 나고 있다, 명령을 띄우지 못했다). `opts.volume`: 0~1, 기본 1 |
| `porchr.sound.stop(id)` | 끈다 → 나고 있었나 |
| `porchr.sound.support()` | `{ player }`: `"afplay"`·`"paplay"`·`"aplay"`, 없으면 nil |

- 한 번에 8개까지 난다.
- 명령은 제 프로세스 묶음으로 돈다 (터미널을 읽지 못한다). porchr-ui가 끝날 때(죽였을 때는 아니다)와 `porchr.reload()` 때 나고 있는 소리를 끈다.
- 읽다가 고장 난 플러그인이 읽은 소리는 지운다.
- porchr-ui는 스스로 소리를 내지 않는다: 어느 때 소리를 낼지는 플러그인이 정한다 (porchr-code `notify`는 준 파일을 낸다).

## 이벤트 `porchr.on`, `porchr.on_ui`

### `porchr.on(kind | "*", fn(event))`

코어 이벤트를 코어가 보낸 모양 그대로 받는다: `{ seq, sessionId, ts, kind, payload }` (camelCase, 코어 프로토콜). porchr-ui가 모르는 종류도 넘긴다. 세션을 열면 그 세션의 지난 이벤트를 처음부터 다시 넘긴다. `porchr.state().replay_seq`가 다시 받는 마지막 seq다. 보이지 않던 세션을 다시 보일 때마다 그렇다 (buffer·탭을 바꾸면 어느 window도 보이지 않는 세션의 구독을 끊는다): 이벤트마다 한 번 알리거나 하는 함수는 `ev.seq <= porchr.state().replay_seq`를 건너뛴다. 턴 끝에 알리려면 다시 넘기는 일이 없는 `on_ui("sessions")`의 ended가 쉽다.

`porchr.on(kind, fn, { shown = true })`: 지금 세션 것뿐 아니라 탭의 다른 window가 보이는 세션의 이벤트도 받는다 (window마다 다른 세션을 보일 수 있다: `ev.sessionId`로 가린다). 그 세션을 처음 보일 때도 지난 이벤트를 처음부터 다시 넘긴다 (그 세션의 이벤트가 지난 것인지는 `porchr.state().replay_seq`로 가리지 못한다: 지금 세션의 것이다). 없으면(기본) 지금 세션 것만: 포커스로 지금 세션이 바뀌어도 그 세션의 지난 이벤트는 다시 넘기지 않는다.

### `porchr.on_ui(kind, fn(ev))`

UI 쪽이 바뀌면 부른다. 모르는 종류는 오류다. 고리마다 그리기 바로 전에: 배치 함수 → 창 크기 → `on_ui` → 그리기. 함수가 바꾼 것도 같은 고리에서 알린다 (네 번까지). 모든 이벤트에 `ev.kind`가 있다.

| 종류 | 언제 | 칸 |
|---|---|---|
| `resize` | 처음과 화면 크기가 바뀔 때 | `width`, `height` |
| `session` | 처음과 보는 세션(탭의 지금 세션)이 바뀔 때: 포커스가 다른 세션의 window로 갈 때도 | `from`(처음과 welcome 상태에서 올 때는 nil), `to` (welcome 상태로 가면 nil) |
| `win` | Lua 창이 열리거나 글 칸 크기가 바뀔 때, 엔진 창(`input`, `transcript`, `permission`)의 자리 크기가 바뀔 때 | `name`, `width`, `height`, `engine` (엔진 창: 틀까지의 크기, 숨으면 0) |
| `mode` | 모드나 그 보이는 이름이 바뀔 때 | `from`, `to`, `input`, `label`, `once` (INSERT Ctrl+o) |
| `focus` | 포커스가 옮을 때 | `from`, `to`, `to_modal`, `from_modal`, `tab_changed` (탭을 바꾸며 옮겼다: `from`은 앞 탭의 창이고, 그 탭에 속한 `tab_local` 창이면 지금은 치워 두었다) |
| `keys` | 누르는 중인 키(showcmd)나 which-key 데이터가 바뀔 때, 처음 한 번 | `showcmd` (`"d2"`나 nil), `pending` (= `porchr.keys.pending()`) |
| `cursor` | Lua 창의 커서 줄이 바뀔 때 | `win`, `row` |
| `scroll` | Lua 창의 맨 위 줄이 바뀔 때 (처음 열 때는 아니다) | `win`, `top` |
| `sessions` | 세션 목록이 바뀌거나(백그라운드 작업 수·턴만 바뀌어도), 세션이 턴을 마쳤거나, 답 대기가 새로 생겼을 때 | `ended = { {session_id, state = "idle"·"exited", opener, from_session_id, stop_reason, is_error, background_task_count, closed} }` (지난번 뒤로 턴을 마친 세션, 보는 세션도. porchr-ui가 붙을 때 이미 쉬던 것은 아니다. 코어와 끊겼다 다시 붙거나 코어가 이 porchr-ui의 목록 알림을 버려(`changes.missed`: porchr-ui가 한동안 읽지 못했다) 목록을 다시 읽으면 그사이 턴을 마친 세션(그때 턴 중이었고 코어가 그 턴의 끝 까닭을 아는 것: 코어가 다시 떴으면 없다, 쉬던 세션이 그사이 턴을 열고 마치기까지 했으면 모른다)도 온다. 한 턴의 끝은 한 번만 온다. 칸은 턴이 끝난 때의 값이다: 받을 때의 `porchr.sessions()`는 이미 다음 턴일 수 있다. `opener`·`from_session_id`·`stop_reason`·`is_error`는 그 턴의 `turn`(아래 `porchr.sessions()`), 옛 코어면 nil·false. 글을 보내지 못해 턴 없이 쉼으로 돌아왔으면 `stop_reason`이 nil. `closed` = 사용자가 이 porchr-ui에서 `session.close_agent`로 프로세스를 닫아 끝났다), `waits = { {session_id, request_id, kind = "permission"·"plan"·"held"·"question", text} }` (지난번 뒤로 새로 생긴 것. porchr-ui가 처음 붙을 때 이미 기다리던 것은 없고, 다시 붙거나 목록을 다시 읽을 때 그사이 생긴 것은 온다) |
| `status` | `porchr.status()`가 바뀔 때 (턴 중에는 1초마다) | |
| `usage` | `porchr.usage()`가 바뀔 때 | |
| `agents` | `porchr.agents()`가 바뀔 때 | |
| `pinned` | `porchr.pinned()`가 바뀔 때 | |
| `search` | 마지막 `/` 찾기 결과가 바뀔 때 (`state().search`) | |
| `flows` | `porchr.flows()`가 바뀔 때 | |
| `tabs` | `porchr.tabs()`가 바뀔 때 (탭·buffer 목록·지금 window·window 나눔). 같은 고리의 `session`·`focus`보다 먼저 온다 (탭을 바꾸면 그 탭의 상태로 먼저 바꾸게) | |
| `asks` | 기다리는 요청·보는 세션·흐름 문의 보고 파일 글이 바뀔 때 | |
| `completion` | 자동완성 메뉴가 열리고 닫히고 바뀔 때 (설명 창을 보일 때가 될 때도) | |
| `cmdline` | 찾기 줄이 열리고 닫히고 바뀔 때 | |
| `setup` | 처음 실행 창이 열리고 닫히고 바뀔 때 | |
| `confirm` | 확인 창이 열리고 닫히고 다른 것으로 바뀔 때 | |
| `notify` | 새 알림 | `new = { {id, level, msg, ttl_ms, age_ms} }` (지난번 뒤로, 처음에는 그 전의 것도) |

한 고리 안의 차례: resize, session, win, mode, focus, keys, cursor, scroll, sessions, status, usage, agents, flows, tabs, search, asks, completion, cmdline, setup, confirm, notify.

지난 이벤트를 다시 받는 동안(세션을 막 열었을 때)은 `mode`·`focus`·`asks`를 알리지 않는다 (끝난 뒤 끝 모양으로 한 번). 나머지는 알린다. `$EDITOR`가 떠 있는 동안은 `on_ui`를 부르지 않는다. 오류를 낸 `notify` 함수는 한 번 알리고 뺀다 (그 뒤 알림은 porchr-ui가 보인다).

## 읽기

### `porchr.state()`

UI의 사본:

| 칸 | 뜻 |
|---|---|
| `mode`, `mode_label` | 지금 모드와 보이는 이름 (이름표가 `""`이면 nil) |
| `showcmd` | 누르는 중인 키 (`"d2"`)나 nil |
| `count` | 숫자 접두. 키가 부른 함수 안에서만 |
| `focus` | 포커스 창 이름 |
| `visual` | `"char"` · `"line"` · `"block"`이나 nil |
| `operator` | 기다리는 연산자 (`"op.delete"`)나 nil |
| `session_id`, `session_title`, `cwd`, `launch_cwd` | 보는 세션(탭의 지금 세션: 그 대화를 보이는 window가 없어도, welcome 상태면 nil), 그 이름, 그 폴더(welcome이면 띄운 폴더), porchr-ui를 띄운 폴더 (`--cwd`) |
| `tab`, `tab_id`, `window` | 지금 탭의 차례 번호 (1부터), 그 탭 번호 (`porchr.tabs()`의 `id`: 닫거나 옮겨도 바뀌지 않는다), 지금 window 이름 (`"transcript"`·`"canvas.<번호>"`: 포커스가 입력창·트리에 있어도 마지막으로 있던 window) |
| `session_state`, `in_turn`, `connected` | 세션 상태 이름, 턴 중인가, 코어에 붙어 있나 |
| `model`, `login`, `agent_version`, `effort`, `context` | 알린 그대로 (context 0~1) |
| `permission_mode` | 에이전트가 알린 모드, 없으면 porchr가 넘기는 모드 |
| `rate_limit` | `{ five_hour, seven_day }` (옛 모양. `porchr.status()` 참고) |
| `pending`, `ask_kind` | 이 세션의 기다리는 요청 수, 맨 앞의 종류 (`"permission"` · `"plan"` · `"question"`) |
| `waiting_others` | 답을 기다리는 다른 세션 수 |
| `mcp_pending` | 아직 연결 중인 MCP 서버 수 |
| `input`, `input_shown`, `input_visible` | 입력창 글, 켜 두었나, 지금 보이나 |
| `input_line`, `input_lines` | 입력창 커서의 글 줄 (0부터), 글 줄 수 (줄바꿈으로 나눈 줄: 화면 줄이 아니다) |
| `history` | 앞·뒤 보낸 글을 불러오는 중이면 `{ index, count }` (지금 글의 자리 1부터, 목록 수), 아니면 nil |
| `turn_seconds`, `running_tool` | 턴 시간, 도는 도구 제목 |
| `theme`, `icons` | 지금 테마 이름 (없으면 nil), 아이콘 세트 |
| `search` | 마지막 찾기 `{ pattern, backward, index, total, wrapped }`, 칠하기를 끄면 nil |
| `cmdline` | 찾기 줄이 열렸나 |
| `completion` | `{ kind = "slash"·"word"·"file", selected (1부터), total, item }`이나 nil |
| `ghost` | `{ kind = "hint"·"word"·"suggestion", text }`이나 nil |
| `compat` | 프로토콜이 맞지 않는다는 글이나 nil |
| `core_gap` | 깐 porchr와 도는 코어가 다르면 `{ installed, running }` |
| `replay_seq` | 이 seq까지는 다시 받는 지난 이벤트 |
| `screen` | 마지막으로 그린 화면 `{ width, height }` |
| `ask_minimal` | porchr-ui의 최소판 답 고르기가 플러그인 답 창 위에 떠 그 키를 받는 중 |
| `clipboard` | 레지스터가 시스템 클립보드에도 가나 |
| `sessions_dir`, `usage_unsupported` | 코어의 세션 폴더, 코어가 `usage.get`을 모른다 |
| `notify` | 설정 파일의 `{ method = "bell"·"osc9"·"osc777"·"off", scope = "this"·"all", wait, turn_end, message_turn_end, flow_turn_end }`: `[ui] notify`·`notify_scope`와 알림 종류마다 켜고 끄기 (`notify_wait` 답 대기, `notify_turn_end` 사용자가 보낸 글로 연 턴의 끝, `notify_message_turn_end` 다른 porchr 세션이 보낸 글로 연 턴의 끝, `notify_flow_turn_end` 흐름 넘기기로 연 턴의 끝). 알림을 내는 화면 플러그인이 따른다 |
| `background_tasks` | `{ {task_id, task_type, subagent_type, description, tool_uses, total_tokens} }` |

### `porchr.status()`

보는 세션의 상태 묶음 (상태 줄용): `session_id`, `agent`, `cwd`, `state`, `in_turn`, `model`, `model_name`(CLI 표시 이름), `context`(0~1), `effort`, `permission_mode`(에이전트가 알린 것), `requested_mode`(porchr가 넘긴 것, 아직 정하지 않은 세션은 처음 띄울 때 넘길 것: 세션 목록을 따른다), `rate_limit`(이 세션이 받은 한도 `{ ts, windows, overage_status, overage_disabled_reason, using_overage }`), `turn`(`{ started, seconds, chars, doing = "thinking"·"writing"·"tool", tool }`, 턴이 아니면 nil), `asks`(`{ kind, count }`), `waiting_others`, `mcp_pending`, `background_tasks`(위와 같고 `parent_task_id`도), `connected`, `compat`(`{ tag, message }`), `core_gap`, `spec`(porchr가 넘기는 agent spec `{ model, model_name, model_origin, effort, effort_origin, pending, model_differs, effort_differs }`, 정한 것이 없으면 nil. `model_origin`·`effort_origin`은 `"session"`(이 세션에서 고름)·`"config"`(설정 파일 `[claude] default_model`·`default_effort`), `model_name`은 `porchr.models()`의 표시 이름, `pending`은 도는 턴이 끝나면 보낼 것이 있다, `model_differs`·`effort_differs`는 에이전트가 받아들였지만 알린 값(`model`·`effort`)이 spec과 다르다: porchr는 다시 덮어쓰지 않는다). 값은 알린 그대로다. 글과 색으로 바꾸는 것은 플러그인 몫이다.

### `porchr.usage()`

에이전트 이름 → 코어가 모든 세션에서 모은 가장 최근 구독 사용량: `{ agent, ts (ms), windows = { {name, utilization, resets_at, status} }, overage_status, overage_disabled_reason, using_overage, session_id, source = "event"·"get_usage" }`. `windows`는 받은 차례다.

### `porchr.agents()`

에이전트 이름 → 에이전트 CLI의 상태: `{ agent, command, found, version, login, login_checked, display_name, permission_modes, models, default }`. 코어가 뜰 때 뒤에서 확인한다 (Claude Code: `claude --version`, `claude auth status`). `command`는 코어가 띄우는 실행 파일 (이름이나 경로), `found = false`는 찾지 못했거나 실행하지 못했다, `version`은 CLI 판, `login = false`는 로그인하지 않았다 (API 키·Bedrock·Vertex는 `false`가 아니다), `login_checked`는 `login`이 이 코어가 뜬 뒤 본 값인가 (false면 코어가 막 떠 지난번 코어가 적어 둔 값이다). `display_name`은 사람에게 보이는 이름, `permission_modes`는 고를 수 있는 권한 모드 (그 CLI의 차례대로), `models`는 그 CLI가 마지막으로 알린 모델 목록 (`porchr.models()`와 같은 모양, 그 에이전트의 세션이 없어도. 받은 적이 없으면 nil), `default`는 에이전트를 고르지 않은 새 세션의 에이전트인가. 모르는 칸은 nil (확인 전, 옛 코어면 빈 표). 기본 에이전트나 지금 세션의 에이전트를 찾지 못했거나 로그인하지 않았으면(이 코어가 본 것) porchr-ui가 오른쪽 위에 주의 알림을 한 번 띄운다. 로그인을 다시 보려면 `porchr.fetch("agent_check")`

### `porchr.pinned()`

설정 파일 `[[pinned]]`에 이름을 붙여 둔 spec, 적은 차례: `{ {name, agent, model, effort, permission_mode}, … }`. `name`은 사용자가 붙인 이름, `agent`는 그 항목의 에이전트 (코어가 모르는 에이전트여도 온다), `model`·`effort`·`permission_mode`는 적은 값 그대로다 (적지 않았으면 nil: 그 칸은 바꾸지 않는다). 에이전트가 달라도 한 목록이다: 보는 세션에서 고르면 무엇을 할지는 플러그인이 정한다 (`agent`를 `porchr.status().agent`와 맞대어). 같은 에이전트면 그 칸들을 `session.spec.set`으로, 다른 에이전트면 새 세션(`session.new`)에 넘긴다 (코어가 그때 다른 값처럼 본다). 설정 파일에 없거나, 읽지 못하거나, 옛 코어면 빈 목록. porchr-ui가 도는 동안 설정 파일을 따라 바뀐다 (`on_ui("pinned")`)

### 세션·명령·흐름

| 함수 | 돌려주는 것 |
|---|---|
| `porchr.sessions()` | 만든 차례의 세션: `session_id`, `title`, `cwd`, `agent`, `state` (`idle`·`running`·`awaiting_permission`·`exited`·`unknown`), `waiting`, `created_ts`, `updated_ts`, `current`, `parent_session_id` (main이면 nil), `order`, `folder_order` (0부터), `flow_step` (`{ flow_id, index, name }`), `queued_messages`, `title_source`, `agent_session_id`, `adopted_from` (`{ agent_session_id, fork, title }`), `forked_from`, `forked_to`, `cleared_from`, `cleared_to`, `permission_mode`, `spawned_by`, `started`, `deleting` (뒤에서 지우는 중: 그리로 바꾸면 알리기만 하고, 다 지우면 목록에서 빠진다), `turn` (지금 턴(턴 중이면)이나 이 코어에서 마지막으로 열린 턴: `{ opener = "user"·"session"·"flow"·"agent"·"unknown", from_session_id, stop_reason, is_error }`. `opener`는 턴을 연 것: 사용자가 보낸 글(porchr-ui·`porchr prompt`·`porchr send`·턴 중 쌓은 글), 다른 porchr 세션이 보낸 글(`session_send`·`session_spawn`의 첫 글·sub의 끝 보고, `from_session_id`가 보낸 세션), 흐름 넘기기, 에이전트가 스스로(백그라운드 작업이 끝났다는 알림을 받았을 때 등. 그 끝을 main에 보고하는 sub의 턴이면 `from_session_id`가 그 일을 맡긴 main), 이 판이 모르는 것. 사용량 한도 뒤 porchr가 이어 간 턴은 멈춘 턴의 것 그대로. `stop_reason`·`is_error`는 끝난 턴의 `turn_ended` 값 (도는 중이면 nil). 코어가 다시 뜬 뒤 턴이 없었거나 옛 코어면 nil), `background_task_count` (지금 도는 백그라운드 작업 수: 턴이 끝나도 남을 수 있다, 끝남이면 0), `compactions` (이 porchr 세션에서 대화 맥락이 압축된 횟수: `/compact`와 자동 압축, 이어받은 앞 대화의 것은 빼고), `tokens` (이 세션이 porchr에서 돈 턴의 토큰: `{ turns, main_loop_only, models = { { model, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cost_usd }, … } }`, 모델은 처음 쓴 차례. `cost_usd`는 에이전트 CLI가 셈한 정가 어림 비용이고 청구액이 아니다, 모르면 nil. `main_loop_only` = 본 고리의 몫만 알리던 에이전트 CLI로 센 턴이 있어 서브에이전트 몫과 비용이 빠졌다. 아직 센 턴이 없거나 옛 코어면 nil) |
| `porchr.commands()` | 슬래시 명령 `{ name, description, hint, aliases, skill }` |
| `porchr.tabs()` | 탭 차례대로 `{ index, id, current, session_id, session_shown, welcome_shown, buffers, buffer, window, windows, layout, zoom }` (`index`는 차례 번호, `id`는 탭 번호: 한 porchr-ui 안에서 다시 쓰지 않는다, `current`는 지금 탭, `session_id`는 그 탭의 지금 세션이고 welcome 상태면 nil, `welcome_shown`은 welcome window가 보이나. 다른 탭의 `window`·`buffer`는 그 탭에서 마지막으로 있던 window): `buffers`는 목록 차례 `{ kind = "session", id, name }` · `{ kind = "canvas", path, name }` (`name`은 세션 이름·파일 이름), `buffer`는 지금 window가 보이는 buffer의 차례 (1부터), `session_shown`은 지금 세션을 보이는 window가 있나, `windows`는 나눔 차례 `{ name, kind, buffer, session, shown, current }` (`name`은 `"transcript"`·`"transcript.<번호>"`·`"canvas.<번호>"`·`"start"`, `kind`는 `session`·`canvas`·`welcome`·`start`, welcome·시작 화면 window의 `buffer`는 nil, `session`은 그 window가 보이는 세션 id (canvas·welcome·시작 화면이면 nil), `shown`: 크게 보기로 숨지 않았다), `layout`은 나눔 나무 `{ dir = "row" \| "col", children }` · `{ win }`, `zoom`은 크게 보는 window 이름이나 nil |
| `porchr.flows()` | `{ {flow_id, cwd, created_ts, ended_ts (사용자가 흐름을 끝낸 시각, 아니면 nil), steps = { {index, name, session_id, earlier_session_ids, started_ts, report_path, handoff = { state = "awaiting"·"approved"·"done"·"unknown", by = "agent"·"user"·"unknown", edited, next_step } } } } }` |
| `porchr.flow.report(flow_id, index)` | 그 단계 보고 파일의 지금 글. 보고 파일이 없으면 nil, 읽지 못하면 nil과 까닭 |
| `porchr.models()` | 보는 세션의 에이전트 CLI가 고를 수 있다고 알린 모델, 그 CLI의 차례: `{ value, display_name, description, resolved_model, supports_effort, effort_levels }` (`value`는 `session.spec.set`의 `model`로 넘기는 이름, `effort_levels`는 그 모델이 받는 effort. 값은 알린 그대로, 에이전트가 아직 알리지 않았으면 빈 목록) |
| `porchr.lang()` | `"en"`이나 `"ko"` (설정 파일 `lang`, porchr-ui가 도는 동안 바뀌지 않는다) |
| `porchr.style()` | 읽은 조작 플러그인의 조작 모양 (`"nvim"`, `"normal"`)이나 nil |

### 대화

| 함수 | 뜻 |
|---|---|
| `porchr.transcript.turn_of(seq)` | 그 이벤트의 턴 번호 (1부터. 첫 턴 앞이거나 아직 받지 않은 seq면 0) |
| `porchr.transcript.current_block()` | 커서 블록의 `{ seq, text, kind }`, 없으면 nil. `kind`: `user`, `agent`, `thought`, `tool`, `plan`, `permission`, `question`, `turn_end`, `error`, `output`, `cleared`, `message`, `flow`, `auto_continue`, `adopted`, `prior`, `forked`, `spec` (porchr가 모델·effort·권한 모드를 바꾼 블록: 바꾼 값, 누가, 언제 가나, 에이전트의 결과. 접힌 한 줄이고 펴면 그 모델 바꾸기로 에이전트 CLI가 남긴 기록 줄도) |
| `porchr.transcript.jump(seq, session?)` | 그 메시지 블록으로 (다른 세션이면 바꾼 뒤) |
| `porchr.transcript.peek(seq)` | 입력창 포커스를 둔 채 미리 보기 |
| `porchr.register.set(text)` | 레지스터에 넣는다 (`unnamedplus`면 시스템 클립보드에도) |

질문에 붙인 그림: 코어는 그림마다 세션 폴더에 두고 기록에는 그 질문의 글 바로 뒤에 `content`가 `resource_link`(`uri` = 그 파일의 `file://` 주소, `name` = `Image #1`, `mimeType`)인 `user_message_chunk`로 남긴다. porchr-ui는 그것을 그 사용자 블록에 붙이고(그 seq가 그 블록이라 `porchr.image.place`의 `anchor = seq`로 상자를 둔다) 질문 밑에 그림마다 한 줄을 그린다: `[Image #1] 16×16 png` (파일이 없으면 `· 파일 없음`). 그 줄은 장식이다 (찾기·복사에 걸리지 않는다). 그 줄이나 그 질문에 붙은 그림 상자를 누르거나 그 줄에서 Enter면 porchr-ui가 화면 플러그인 동작 `image.view`를 부른다 ([동작](#화면-플러그인-동작-이름)). 그림 자체를 그릴지는 화면 플러그인이 정한다 (porchr-code `transcript`가 첫 그림 상자를 놓고 `image.view`로 갤러리를 연다)

멈춘 턴을 에이전트의 대화에서 되감으면(빈 입력창에서 글·도구 호출이 나오기 전에 멈췄다, 이벤트 `turn_rewound`) 그 턴의 블록(사용자 글·생각·멈춤 줄·턴 끝)은 대화 창에서 빠진다 (그 사이에 온 에이전트 CLI의 다른 출력은 남는다). 그 턴의 seq는 앞 블록을 가리킨다 (`turn_of`는 앞 턴, `jump`는 앞 블록). 엔진이 멈춘 글을 입력창에 넣는 것은 그 UI가 멈추기를 보냈고 입력창이 아직 비었을 때뿐이다

### `porchr.fetch(name, args?, fn(ok, value))`

뒤에서 코어에 묻는다. 콜백은 꼭 있어야 한다. 묻지 못하면 `ok = false`, `value`는 보일 글.

| 이름 | 인자 | 값 |
|---|---|---|
| `sessions` | | `porchr.sessions()`와 같은 모양 |
| `search` | `{ query, cwd? }` | `{ hits = { {session_id, seq, kind, ts, cwd, title, parent_tool_call_id, snippet, matches = { {start, end} }} }, more, indexing }`. `kind`: `user`·`agent`·`thought`·`tool`·`ask`·`output`·`message`·`unknown`. `matches`는 `snippet` 안의 글자 자리 (0부터, end는 빼고). `cwd`를 주면 그 폴더와 그 아래만 |
| `agent_sessions` | `{ agent? }` | `{ sessions = { {agent_session_id, cwd, title, first_prompt, git_branch, created_ts, modified_ts, porchr_session_id, open = {pid, kind, entrypoint, cwd, text}} }, skipped, unreadable, unsupported }`, 고친 때가 늦은 것부터 |
| `prompt_history` | `{ scope?, query?, limit? }` | 사용자가 보낸 글 `{ items = { {session_id, seq, ts, text, cwd, title, images} }, more, indexing }` (`images`는 붙여 보낸 그림 `{ {name = "Image #1", uri, mime_type}, … }`, 없으면 nil): 보는 세션의 글(새 것부터) 다음 다른 세션의 글(새 것부터), 같은 글은 하나. `scope`는 `"session"`(보는 세션만)·`"folder"`(기본, 보는 세션과 폴더가 같은 세션)·`"all"`, `query`는 `search`와 같은 뜻 (띄어 쓴 말은 모두 든 것), `limit`은 기본 100·많아야 1000. `text`는 보낸 글 그대로 (줄바꿈도). 다른 세션·에이전트가 보낸 글, 사용량 한도 뒤 porchr가 이어 간 글은 없다 |
| `agent_check` | `{ agent? }` (기본: 보는 세션의 에이전트) | 그 에이전트의 로그인을 코어가 다시 본 상태 (`porchr.agents()`의 한 칸과 같은 모양). 로그인했으면 코어가 세션 없이 모델 목록을 받아 둔다 (기다리지 않는다: 바뀐 상태는 `on_ui("agents")`, 바뀐 목록은 세션에 `available_models`로) |
| `trash` | | 지운 세션, 지운 때가 늦은 것부터 `{ entries = { {entry, session_id, title, cwd, agent, parent_session_id, deleted_ts, bytes, size} }, total_bytes, total_size }` (`entry`는 `trash.restore`·`trash.empty`에 주는 이름, `size`·`total_size`는 읽기 좋은 글. `title`·`cwd`·`agent`·`parent_session_id`·`deleted_ts`는 모르면 nil). 코어가 폴더 크기를 재느라 조금 걸릴 수 있다 |

## 맡기와 porchr-ui가 지키는 것

플러그인이 그리지만 중요한 것에 답하는 창이 있다 (권한, 지우기). 무엇을 보일지와 답은 porchr-ui가 갖고, 플러그인은 그것을 그리고 **맡는다**(claim). 맡기는 그것을 부른 함수가 오류 없이 끝나야 남는다. **지금 것을 맡아 보이는 플러그인 창이 없으면 porchr-ui가 최소판을 그린다** (같은 글·키, 색 없이). 보이지 않은 채 기다리는 것이 없게 하려는 것이다. 답은 porchr-ui를 거쳐서만 코어에 간다.

### 답 창

창 이름 `permission`.

- `porchr.asks()` → 기다리는 요청, 맨 앞이 먼저: `{ request_id, kind = "permission"·"plan"·"flow_gate"·"held"·"question" }`. 권한 요청 계열은 `title`, `detail` (porchr-ui의 글: 대화 창 블록 제목과 같다), `text` (계획·보고·잡아 둔 글), `options = { {option_id, name, kind = "allow_once"·"allow_always"·"reject_once"·"reject_always"·"other"} }`. 흐름 문은 `report`(지금 보고 파일 글), `report_changed`, `report_path`, `report_path_short`, `edit_option_id`도. 질문은 `message`와 `fields = { {key, kind = "choice"·"string"·"number"·"multi"·"unknown", title, description, hint, required, allow_other, options = { {value, title, description} }, minimum, maximum, default} }`.
- `porchr.ask.claim(request_id)`: `permission` 창이 이 요청을 보인다.
- `porchr.ask.respond(request_id, answer)` → `true` 또는 `false, 까닭`. 권한 요청 `{ option_id, message? }`, 질문 `{ action = "accept"·"decline", content = { 칸 = 글·수·글 목록 } }`.
- `porchr.ask.edit_report(request_id)` → `true` 또는 `false, 까닭`: 흐름 문에서 보고 파일을 `$EDITOR`로 열고, 0으로 끝나면 "보고를 고쳐서 승인".
- `porchr.ask.ready(request_id)` → `true` 또는 `false, 까닭`: 지금 답하면 받는가 (까닭은 창에 보인다).

답을 받는 때: 맨 앞 요청이고 그것을 맡은 창에 지금 보일 때 (`cursor = "plugin"`이면 커서 줄, 곧 고른 답이 화면에 있어야 한다), 보이기 시작하고 0.3초가 지났을 때, 그 0.3초 안에(또는 보이기 전에) 키가 왔으면 그 뒤 첫 확정은 아니다, 답 창이 받지 않은 글자 키 바로 뒤의 Enter가 아닐 때 (한글 상태 ㅛ+Enter), 사용자가 누른 키나 마우스를 처리하는 동안일 때 (타이머·이벤트가 아니다). 요청이 오고 입력창이 비어 있으면 porchr-ui가 포커스를 답 창으로 옮긴다. `ask.leave`가 돌아간다. `permission.allow`·`permission.deny`도 같은 0.3초 규칙을 따른다. 최소판이 플러그인 창 위에 떠 있으면 `state().ask_minimal`이 참이고 플러그인 창의 키는 최소판으로 간다.

### 확인 창

창 이름 `confirm`. 확인 창은 엔진 동작이 연다 (세션 지우기, 흐름 넘기기, 이어받기·보내기 충돌). 예를 고르면 할 일은 porchr-ui가 갖고 있다.

- `porchr.confirm.get()` → nil 또는 `{ id, kind = "delete"·"flow_handoff"·"adopt_open"·"prompt_open"·"close_agent"·"trash"·"quit", title, lines, hint, alt = nil | { key = "m"·"f", keys } }`.
- `porchr.confirm.claim(id)`, `porchr.confirm.answer(id, "yes"·"alt"·"no")` → `true` 또는 `false, 까닭`.

확인 창이 떠 있는 동안 키는 모두 확인 창으로 간다 (포커스와 상관없이 맡은 창의 키맵, 묶지 않은 키는 삼킨다). 마우스는 받지 않는다. 답은 모두 사용자가 누른 키로만 받는다. 예와 둘째 갈래는 지난 그림에 글이 다 보인 그 확인 창에만 받는다. 사용자 키로 열지 않은 확인 창 (코어의 답으로 뜬 충돌 창, 타이머) 은 보인 뒤 0.3초 안의 예와 그 안에 친 키 뒤 첫 예도 받지 않고, 답이 아닌 키가 올 때마다 그 시간을 다시 잰다. 맡아서 다 보이는 창이 없으면 가운데에 최소판 확인 창이 뜬다.

### 처음 실행 창

창 이름 `setup`. porchr-ui가 연다 (켤 때, `setup.permission`, `setup.keymap`).

- `porchr.setup.get()` → nil, 또는 권한 모드 쪽 `{ id, kind = "permission", agent, auto, esc, answer, config_value, errors, choices = { {choice, mode, description, current, warning = nil | {title, lines, url, source}} } }`, 조작 고르기 쪽 `{ id, kind = "keymap", auto, esc, answer, loaded, forced = nil·"cli"·"config", choices = { {choice, style, description, current, loaded} } }` (글은 코어가 준 그대로).
- `esc`는 Esc를 누르면 어떻게 되는지다 (창의 안내 글에 쓴다): `"later"` 권한 모드 답도 설정 파일 값도 없다, 다음에 켤 때 다시 묻는다 · `"skip"` 켤 때의 조작 고르기 쪽, 이번에는 건너뛰고 지금 읽은 조작(`loaded`) 그대로 권한 모드 쪽으로 간다 (조작은 처음 실행에만 물으니 권한 모드에 답하면 다음에 켤 때 다시 묻지 않는다) · `"keep"` 답이나 설정 파일 값이 있는 권한 모드 쪽이나 동작으로 연 조작 고르기 쪽, 아무것도 바꾸지 않고 닫는다.
- `porchr.setup.claim(id)`, `porchr.setup.answer(id, choice)` → `true` 또는 `false, 까닭`, `porchr.setup.close(id)` (Esc: 아무것도 기억하지 않는다).

떠 있는 동안 키는 모두 그 창으로 가고 마우스는 받지 않는다. 답은 지난 그림에 다 보인 그 창에만, 사용자 키로만 받는다. 창이 받지 않은 키나 다 보이기 전에 온 키 뒤의 첫 답은 받지 않는다 (숫자는 고르기만 하고 이것을 풀지 않는다, ↑↓는 푼다). 플러그인·타이머가 연 창과, 조작을 고른 뒤 이어지는 권한 모드 쪽은 0.3초도 기다린다. 조작 고르기 쪽에 답하면 그 답을 코어에 남긴다. 고른 것이 지금 읽은 것과 다르고 `--plugin`·`[ui] plugins`가 이기지 않을 때만 플러그인을 다시 읽는다 (`porchr.reload()`, 아니면 알리기만). 그 뒤 처음 실행이면 권한 모드 쪽을 보인다.

### 알림

알림은 porchr-ui가 갖는다 (수준, 떠 있는 시간, 지난 200개).

- `porchr.notify(msg, level?)`: `"info"`(기본), `"warn"`, `"error"`는 알림 창에 뜨고 `"debug"`는 지난 알림에만 남는다. 모르는 수준은 오류다.
- `porchr.notify.history()` → `{ {id, level, msg, ttl_ms, age_ms} }`, 오래된 것부터 (지난 알림에만 남는 것은 `ttl_ms`가 0). `porchr.desktop_notify`로 낸 데스크톱 알림도 `debug` 줄로 든다.
- `porchr.notify.claim(id)`: 이 플러그인이 보인다. 아무 플러그인도 맡지 않은 떠 있을 알림은 porchr-ui가 창 없이 보인다 (최소판 상태 줄 끝, 없으면 맨 아래 줄 끝).

### 자동완성 메뉴·찾기 줄·which-key 창

- `porchr.completion()` → nil 또는 `{ rev, kind = "slash"·"word"·"file", items = { {label, matched (1부터 글자 자리), source = "input"·"history"·"body", source_label, hint, desc, aliases, via_alias, skill, porchr (porchr가 맡는 명령: `porchr.slash.register`)} }, selected (1부터), top (1부터), max_rows, mid (글 가운데: 스킬만), dir (옛 코어가 낸 CLI 파일 후보의 기준 폴더가 세션 폴더와 다를 때. 지금 코어의 후보는 `label`이 세션 폴더 기준이거나 물은 모양 그대로라 없다. 파일 후보의 `label`은 목록에 보일 글이고, 고르면 엔진이 코어가 준 경로를 넣는다: 셸이 다른 폴더거나 턴이 도는 중이면 절대 경로), docs = nil | { scroll }, keyword_width, anchor = nil | { row, col, first_row, input = {row, col, width, height} } }`. `anchor`(입력창 안 터미널 커서 칸)는 porchr-ui가 그리기 전에 이 프레임의 배치로 센다.
- `porchr.cmdline()` → nil 또는 `{ rev, prompt = "/"·"?", text, cursor (바이트), found = nil | {index, total, wrapped}, incsearch }`.
- `porchr.completion.claim(rev, win)`, `porchr.cmdline.claim(rev, win)`: 그 창이 지금 `rev`를 보인다 (보이는 것이 바뀔 때마다 는다). 지금 `rev`를 맡은 창이 보이지 않으면 porchr-ui가 최소판을 그린다 (메뉴: 고른 줄 뒤집기, 맞은 글자 굵게, 설명 창 없음). 옛 메뉴를 맡았던 창은 그리지 않는다. 찾기 줄을 맡은 창이 놓은 터미널 커서는 찾기 줄이 떠 있는 동안 포커스가 없어도 쓴다 (입력기가 한글을 조합하는 자리).
- `porchr.keys.pending()` → nil 또는 `{ prefix, items = { {key, desc, group} } }`: 앞 키를 누르고 `timeoutlen`이 지난 뒤 (마크를 기다리면 마크 목록). which-key 창에는 최소판이 없다: 창이 없어도 키는 같다.

이 셋의 키는 porchr-ui 것이다 (자동완성 키는 `completion.*` 동작이다). 찾기 줄은 키맵을 보지 않고 키를 스스로 받는다: 글자, BS·Ctrl+H(빈 줄이면 닫는다), Alt+BS·Ctrl+W, Ctrl+U, Del, ←→, Home·Ctrl+B, End·Ctrl+E, ↑↓·Ctrl+P/N(지난 찾기), Enter(찾기, 빈 줄이면 마지막 것), Esc·Ctrl+C(닫고 원래 자리로). 한글 자모를 영문 키로 바꾸지 않는다.

### 최소판이 없는 창

목록 창, 세션 고르기, 세션 찾기, 이름 바꾸기, 폴더 고르기, 이어받기 창에는 최소판이 없다: 사용자 키로만 열리고, 스스로 하는 일이 없고, 하는 일은 되돌릴 수 있다. 플러그인이 없으면 그 키는 등록한 플러그인이 없다고 알린다.

## 대화 창 꾸미기 고리

대화 글(에이전트 글, Markdown, 도구 결과)은 porchr-ui가 그린다. 플러그인은 그 둘레의 꾸밈 넷과 세션이 없는 탭의 welcome 글, 시작 화면을 바꾼다.

### `porchr.transcript.decorate(kind, fn)`

`fn(ctx)`는 조각 (`tool_summary`·`welcome`·`start`·`start_title`은 줄 목록)을 돌려주고, nil이면 porchr-ui 기본이다. `fn = nil`이면 그 종류의 고리를 모두 뺀다. 같은 종류는 뒤에 놓은 것이 이기고, 같은 플러그인이 다시 놓으면 자기 것을 바꾼다.

| 종류 | 돌려주는 것 | ctx |
|---|---|---|
| `block_marker` | 조각 한 줄: 블록 머리 줄 맨 앞 장식 (감긴 줄은 그 폭만큼 들여 쓴다, 줄 폭의 반을 넘으면 줄인다) | `block` (`user`·`thought`·`tool`·`plan`·`permission`·`question`·`error`·`output`·`peer`·`message`·`prior`·`auto_continue`·`spec`)과 그 블록에 있는 칸: `open`, `nested`, `status`, `tool_name`, `tool_kind`, `variant`, `decided`, `state`, `live`, `failed`, `source` |
| `fold_summary` | 한 줄: 접힌 블록 줄의 글 (넘치면 자른다) | `block = "thought"` (`chars`, `nested`) · `"output"` (`label`, `first`, `source`) · `"prior"` (`cli`, `lines`) · `"work"` (접힌 작업 과정 줄 전부, 빈 글이면 기본: `count` 블록 수, `tools`·`thoughts`·`messages`(중간 글)·`others` 종류별 수, `running` 도는 턴의 마지막 작업 과정) |
| `tool_summary` | 접힌 도구 블록 머리 아래 줄 목록. 줄은 `"글"`이나 `{ 조각, …, cut = true? }`. 조각이 둘 이상이면 첫 조각은 장식이다 (찾기·복사에 걸리지 않는다). `cut`이면 감지 않고 한 줄로 자른다 | `status`, `tool_name`, `tool_kind`, `title`, `first`, `image = {mime, bytes, width, height}`, `subagent = {name, tools, texts}`, `diff` |
| `turn_end` | 한 줄: 턴 끝 줄 (넘치면 감는다, 오류 글은 porchr-ui 그대로) | `stop_reason`, `is_error`, `errors`(수), `took_ms`, `at_ms`, `day`(오늘, `YYYY-MM-DD`) |
| `welcome` | welcome window의 줄 목록 (`tool_summary`와 같은 모양, `cut`은 없다). porchr-ui가 줄 묶음을 가운데에 놓는다 (가로 가운데, 세로 위에서 1/3), 넘치는 줄은 감는다. 조각이 여럿인 줄의 빈칸만 있는 첫 조각은 들여쓰기로 지킨다 (감기는 줄 머리 빈칸을 버린다: 제목을 묶음 가운데에 놓을 때 등). 본문 버퍼가 아니다 (커서·찾기 없음) | `launch_cwd` (첫 글이 새 세션을 여는 폴더). 키 이름은 함수 안에서 `porchr.keymap.lookup`으로 |
| `start` | 시작 화면의 모든 줄 (제목과 메뉴, `welcome`과 같은 모양), `welcome`처럼 가운데에 | `title` (`start_title` 고리의 줄, 없으면 `porchr`. 글과 이름표만: 조각의 인라인 `style`·`anim`·`link`는 넘기지 않으니 테마는 제목을 이름표로 칠한다), `items` (메뉴 차례대로 `{ key, label, action, available }`: 시작 화면 window에 묶인 키, `available`은 되살릴 ui-snapshot이 없으면 Restore가 false), `launch_cwd`, `connected`, `restore` (되살릴 ui-snapshot이 있다), `default` (porchr-ui 기본 줄) |
| `start_title` | 시작 화면의 제목 줄 (기본 `porchr`): 테마 플러그인이 제목만 바꾸고 `start` 고리는 그것을 `ctx.title`로 받는다 | `default` |

모든 ctx에 `default`(porchr-ui 기본 모양. 그대로 돌려주면 기본과 같은 줄)가 있다. 머리표·접힌 줄·턴 끝 줄 ctx에는 있으면 `hl`(이름표 이름)과 `icon`(아이콘 이름)도 있다.

- **같은 ctx면 같은 결과로 본다.** 그 ctx를 처음 그릴 때만 부르고 결과를 담아 둔다 (64 프레임 동안 쓰지 않으면 버린다). ctx는 화면 폭과 상관없다: 감기·자르기는 porchr-ui가 한다. 고리를 놓거나 빼면 담아 둔 것을 비운다.
- 오류면 알리고 그 고리를 뺀다 (앞에 놓은 고리나 기본이 이어받는다).
- 고리는 그리는 중에 부르므로 글만 돌려준다. 그 안에서 `porchr.transcript.decorate`는 오류이고, 쌓은 동작·알림은 버린다 (한 번 알린다). 창·버퍼를 바꾸거나 타이머·작업을 열지 않는다. 돌려준 조각의 `click`·`link`는 넘기고 `anim`은 지금 칸을 그린다.
- 원문 보기(`block.yank`)와 대화 글은 porchr-ui 그대로다.

## 고르기 자리 `porchr.ui`

porchr-ui는 `porchr.ui`를 빈 표로 둔다. 기본 화면 묶음이 nvim `vim.ui` 모양의 `porchr.ui.select(items, opts, on_choice)`와 `porchr.ui.input(opts, on_confirm)`을 놓는다 (opts는 [porchr-code 안내서](https://github.com/porchr/porchr-code/blob/main/docs/guide.ko.md) "고르기 창"). 뒤에 읽은 플러그인이 덮을 수 있고, 그러면 그 위에 선 목록 창이 모두 따라 바뀐다. 없으면 nil이니 부르기 전에 본다.

## 다시 읽기 `porchr.reload()`

부른 함수가 끝난 뒤 porchr-ui가 켤 때와 같은 인자로 플러그인을 다시 찾고 (처음 실행 창의 조작 답은 코어에서 다시 읽는다) 새 Lua 상태로 읽는다. 옛 Lua 상태는 버린다: 창, 버퍼, 키맵, 모드, 동작, 타이머, 작업, 꾸미기 고리, 플러그인 이름표, 아이콘 세트. 테마는 켤 때처럼 다시 고른다. 쓰던 글, 세션, 대화, porchr-ui가 지키는 창(답·확인·처음 실행)은 그대로이고 그 막기도 이어진다. 읽는 동안 부른 `porchr.reload()`는 하지 않는다.

## 도구

### `porchr.str`

porchr-ui의 글 폭 규칙 (한글은 두 칸, 글자 모음은 한 덩어리):

| 함수 | 돌려주는 것 |
|---|---|
| `width(s)` | 칸 수 |
| `truncate(s, w, tail = "…")` | `w`칸으로 자른 글 |
| `pad(s, w)` | `w`칸까지 빈칸을 채운 글 |
| `wrap(s, w)` | `w`칸으로 감은 줄 목록 |
| `graphemes(s)` | 글자 모음 목록 |
| `lower(s)`, `trim(s)` | 유니코드 소문자, 앞뒤 빈칸을 뗀 글 (Lua `string.lower`·`%s`는 ASCII만) |
| `nfc(s)` | 유니코드 NFC (풀어진 한글 폴더 이름을 친 글과 맞댈 때) |

### `porchr.fuzzy.filter(items, query, { key = "text" }?)`

porchr-ui의 슬래시 명령 거르기: 앞부분 → 가운데 → 띄엄띄엄. `items`는 글이나 표 (`key` 칸으로 맞댄다). 맞은 것을 그 차례로 돌려준다. 빈 글이면 모두.

### `porchr.fs`

읽기만 한다 (porchr는 사용자 파일을 만들거나 고치지 않는다). 경로는 받은 그대로 본다 (`~`·상대 경로는 부르는 쪽이 푼다).

| 함수 | 돌려주는 것 |
|---|---|
| `realpath(path)` | 실제 절대 경로, 없으면 nil |
| `is_dir(path)` | 폴더인가 (링크는 따라간다) |
| `dir(path)` | `{ {name, dir}, … }` 이름순 (`name`은 디스크의 이름 그대로라 NFD일 수 있다, `dir`은 링크를 따라간다, `.` `..`은 없다). 읽지 못하면 nil과 까닭 |

### `porchr.markdown.lines(text, width, base?)`

대화 창과 같이 Markdown을 그린다: 줄 목록, 줄마다 `{ {글, 꾸밈 표}, … }` (색은 지금 테마로 푼 것). `base`는 모든 것 밑의 꾸밈 표다.

### `porchr.desktop_notify(title, body?)`

터미널 알림을 보낸다. 언제·어떤 글로 낼지는 플러그인이, 어떻게 낼지는 porchr-ui가 정한다 (`[ui] notify`: 벨, OSC 9, OSC 777, 끔. tmux 안이면 감싼다). 벨이면 글은 쓰지 않는다. 제어 문자는 빼고 `;`는 `,`로 바꾸고 글마다 200자까지. porchr-ui는 스스로 보내지 않는다: 턴 끝·답 대기 알림은 화면 플러그인(porchr-code의 `notify`)이 `porchr.state().notify`를 읽고 보낸다. 부를 때마다 지난 알림(`porchr.notify.history()`, 목록 창 `notify.history`)에도 기록 수준(`debug`: 알림 창에는 뜨지 않는다)으로 `제목: 본문` 한 줄을 남긴다 (`[ui] notify = "off"`여도, 같은 것을 두 번 부르면 두 줄): 데스크톱 알림을 놓쳐도 porchr 안에서 다시 본다.
