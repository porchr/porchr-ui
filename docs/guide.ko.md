# porchr-ui 안내서

[English](guide.md) · 한국어

자세한 안내서다. 짧은 판은 [README](../README.ko.md).

porchr-ui는 [porchr](https://github.com/porchr/porchr)의 터미널 UI다. 코딩 에이전트 CLI를 그 CLI의 UI 없이 돌리는 porchr 코어에 붙어서, 모든 에이전트의 대화를 한 모양으로 그린다. 에이전트는 Claude Code, Grok, Antigravity, 그리고 시험판 Codex다.

`porchr ui`로 실행한다. [porchr를 설치하면](https://github.com/porchr/porchr/blob/main/docs/guide.ko.md#설치) porchr-ui, 기본 조작 플러그인 [porchr-nvim](https://github.com/porchr/porchr-nvim/blob/main/README.ko.md), 기본 화면 묶음 [porchr-code](https://github.com/porchr/porchr-code/blob/main/README.ko.md)가 켜진 채로 깔려서 기본 조작이 nvim/LazyVim식이다. 처음 실행 창에서 porchr-code의 normal 조작(Claude Code처럼 모드 없이: `porchr-code.keymap`)도 고를 수 있다. **porchr-ui는 엔진이다**: 기능(동작, 코어 읽기, 답이 코어에 가기 전에 지키는 것)을 갖고 대화 글과 입력 글을 그린다. 그 둘레의 화면(배치, 세션 트리, 상태 줄, 답 창, 떠 있는 창, 테마)은 porchr-code의 플러그인이고, 키와 모드는 조작 플러그인 하나가 정한다. 플러그인이 없으면 porchr-ui는 색 없는 최소판으로 돈다.

## 하는 것

- **모든 에이전트를 한 렌더러로:** 이벤트는 porchr 공통 모양(ACP `session/update` 기반)으로 오고, 종류마다 블록 하나로 그린다. 메시지는 스트리밍 Markdown, 생각은 접는 블록, 도구 호출은 상태와 diff 요약, 계획, 권한 요청과 질문. porchr-ui는 agent CLI의 출력을 고치지 않고 보이는 모양만 바꾼다
- **키보드로 전부:** 창 사이 이동, 대화를 블록 단위로 이동, `/` 찾기, 턴 점프, 마크, 입력창과 읽기 전용 대화 창의 vim 편집 엔진
- **여러 세션:** 세션 고르기 창, 폴더마다 묶은 세션 트리, 답을 기다리는 세션으로 가기, 터미널 알림
- **세션 찾기:** 모든 세션의 기록(질문·답·생각·도구 제목·질문 창·에이전트 출력)에서 찾고, 고르면 그 메시지로 간다
- **캔버스:** 에이전트에게 시켜 쓴 Markdown 파일(계획·정리·이슈 목록)이 세션 main 폴더의 `.porchr/canvas/` 아래에 남고, 대화 옆 window·새 탭·지금 window에서 읽기 전용으로 본다. 에이전트가 캔버스를 쓰면 porchr-ui가 알린다 (또는 띄운다, `porchr.opt.canvas_open`)
- **자동완성:** 슬래시 명령, `@` 파일 경로, 입력창·보낸 글·대화에 나온 낱말, Claude가 추천한 다음 질문
- **보낸 글 불러오기:** 입력창에서 앞·뒤 보낸 글(이 세션 다음 같은 폴더의 다른 세션, 셸·Claude Code의 지난 글처럼), 보낸 글 찾기 창
- **플러그인:** Lua 5.4 플러그인이 화면(창, 배치, 이름표, 테마, 아이콘)을 그리고 키를 묶고 모드를 정한다. 기본 조작 플러그인은 porchr-nvim(nvim식), porchr-code의 `keymap`은 normal 조작(Claude Code식)이다. 처음 실행 창에서 고른다
- **테마·아이콘·두 언어:** 색 테마, 보통 아이콘이나 Nerd Font 아이콘, 영어와 한국어 글

## 실행

```sh
porchr ui [SESSION] [OPTIONS]
```

`porchr ui`는 `porchr-ui`를 실행하고 인자를 그대로 넘긴다 (`porchr-ui --help`에 다 나온다).

| 인자 | 하는 일 |
|---|---|
| `SESSION`, `--session <id>` | 붙을 세션 id (겹치지 않으면 앞 4글자 이상). 없으면 세션 없이 시작 화면으로 켠다 (입력창이 없다: `n`은 welcome으로, 처음 보낸 글이 `--cwd`에 새 세션을 연다. `s`는 이 폴더에서 지난번 닫을 때의 탭·window를 되살린다. 아래 "window 나누기·buffer") |
| `--cwd <폴더>` | welcome에서 여는 새 세션의 작업 폴더 (기본 `.`). 세션 트리가 처음에 보이는 진입 경로이고, 시작 화면의 Restore가 되살리는 화면의 폴더이기도 하다 |
| `--permission-mode <모드>` | 새 세션의 권한 모드. 없으면 설정 파일, 그다음 처음 실행 답, 그것도 없으면 Claude Code 자기 설정 |
| `--seq <n>` | 이 seq의 메시지 블록에서 연다. 세션과 같이 준다. `porchr search`의 `id:seq`와 짝이다 |
| `--input show\|hide` | 입력창을 켜 둘지. 없으면 설정 파일의 `[ui] input`, 그것도 없으면 `show` |
| `--plugin <폴더\|파일.lua>` | 이 Lua 플러그인을 읽는다 (여러 번 줄 수 있다). 그러면 기본 플러그인은 켜지 않는다. `[ui] plugins`가 있으면 그것을 먼저 읽는다 |
| `--no-keymap` | 조작 플러그인(porchr-nvim, porchr-code.keymap …)을 읽지 않는다: 내장 키맵. 화면 묶음·그 밖의 플러그인·`init.lua`는 읽는다 |
| `--screen <폴더>` | 설치한 화면 묶음 대신 이 폴더(porchr-code)를 읽는다 (개발할 때. `PORCHR_SCREEN_DIR`도 같다) |
| `--no-plugins` | 플러그인을 하나도 읽지 않는다. 화면 묶음도 `init.lua`도 (테마가 없어 색 없는 최소판, 내장 키맵) |

- 코어가 돌고 있지 않으면 porchr-ui가 띄운다. 그렇게 띄운 코어가 마지막 porchr-ui가 닫힐 때 무엇을 하나는 코어 설정 `[core] on_ui_quit`이다 ([설정 안내][config-core]): `drain`(기본)은 하던 일(도는 턴, 에이전트가 남긴 백그라운드 작업, 세션 사이에 쌓인 글, 승인된 흐름의 다음 단계. 답을 기다리는 턴은 아니다)을 마치면 코어가 스스로 꺼지고, `keep`은 코어를 남기고, `stop`은 porchr-ui와 같이 끈다 (도는 턴이나 백그라운드 작업이 있으면 porchr-ui가 먼저 묻는다: 그 일도 멈춘다). 사용자가 직접 띄운 코어(`porchr daemon`)나 다른 porchr-ui가 아직 붙어 있는 코어는 그대로 두고, 에이전트도 거기서 계속 돈다. 닫은 뒤 코어가 아직 돌면 porchr-ui가 터미널에 한 줄 남긴다: 까닭, 남은 턴과 백그라운드 작업 수, 지금 끄는 명령 `porchr stop`. 신호로 닫히면(터미널이 닫혔다) 묻지 않고, 코어는 설정대로 한다 (`stop`이면 `drain`처럼)
- 코어와 연결이 끊기면 머리줄에 `[코어와 연결 끊김]`이 뜨고, 코어가 다시 뜨면 저절로 다시 붙는다 (사용자가 끈 코어를 되살리지는 않는다). `core.reconnect`(내장 Ctrl+R)는 코어가 없으면 띄운다. 어느 쪽이든 마지막으로 받은 이벤트 다음부터 이어받는다
- **버전:** 붙을 때마다 `core.hello`를 보낸다. 프로토콜이 다르면 머리줄과 알림으로 알리고 계속 돈다. 깐 porchr(실행 파일 옆이나 PATH의 `porchr --version`)와 도는 코어의 판이 다르면 알림 한 번과 에이전트 줄 `porchr 0.1.1 installed · core 0.1.0 running · porchr stop when no turn is running`으로 알린다 (idle에도, 영어 하나: 아래 "에이전트 줄"). 업그레이드는 도는 코어를 건드리지 않는다. 코어를 끄는 것은 사용자가 정한다. 플러그인은 state 표의 `core_gap`으로 받는다
- **설정 파일:** `~/.config/porchr/config.toml` (`PORCHR_CONFIG`). porchr-ui는 맨 위 `lang`과 `[ui]` 표를 읽고, 나머지는 코어가 읽는다. porchr-ui는 `~/.config`에 쓰지 않는다. 모든 키: [설정 문서][config]

## 화면

왼쪽부터 세션 트리, 가운데 열 (배치·세션 트리는 porchr-code의 `layout`·`tree` 플러그인). 트리는 화면 위 끝부터 아래 끝까지이고 처음에는 닫혀 있다 (`porchr.opt.tree_open = true`면 띄울 때 열어 둔다. 그리로 가지는 않는다). 가운데 열은 위에서부터 대화 창(맨 아래 줄이 에이전트 줄) → 답 창(답을 기다리는 것이 있을 때만) → 입력창 → 백그라운드 작업 줄(작업이 돌 때만) → 도는 sub 줄(지금 main의 sub가 돌 때만) → 머리줄 → 바닥 안내 줄(플러그인이 끄지 않았을 때. porchr-nvim은 끈다). 에이전트 줄·백그라운드 작업 줄·도는 sub 줄·머리줄·바닥 안내 줄은 porchr-code의 `statusline` 플러그인이 그린다. 그 플러그인이 없으면(`--no-plugins`, `[ui] disable = ["porchr-code.statusline"]`) 머리줄 자리에 porchr-ui의 최소 상태 한 줄 `<세션 id 앞 8글자> · <상태> · <권한 모드>`(색 없이, bypass는 뒤집기)만 보이고 나머지는 없다.

- **머리줄:** 왼쪽 끝에 세션 트리를 열고 닫는 버튼(`◧`)이 있다: 누른다 (마우스는 기본으로 켜져 있다). 키와 같이 `tree.toggle`을 부르고, 닫혀 있으면 흐리게(`HeaderButton`), 열려 있으면 색(`HeaderButtonOn`), `porchr.opt.header_buttons = false`면 없다. 그 뒤 왼쪽은 에이전트 값을 Claude Code 상태줄 모양으로 `[Opus 5.5] | porchr-ui | main* | ctx 34% | ses 5% (4h32m) | wk 7% (4d23h) | eff high` (모델 표시 이름 · 세션 폴더 이름 · git 브랜치(고친 것이 있으면 `*`) · 문맥 · 5시간 창 · 7일 창 · effort), 오른쪽은 porchr 것으로 `⏵⏵ acceptEdits · 3f2a9c1b · idle · <main 앞 8글자>의 sub · ② 분석 · ⑂ 세션 이름` (권한 모드 · 세션 id 8자 · 상태 · sub면 그 main · 흐름의 단계 · 세션 이름은 남는 칸만큼). 권한 모드는 Claude Code 터미널 모드 줄의 글리프와 모드 이름이다: `⏵⏵ auto`·`⏸ plan`·`⏵⏵ acceptEdits`·`⏵⏵ bypass`·`⏸ manual`, 그 밖은 `⏵ <받은 값>` (`manual`은 Claude Code가 안에서 `default`라고 부르는 모드다. 알림·세션 정보 창도 `manual`, 기록은 `default` 그대로) (글리프는 아이콘 세트와 상관없이 같다. 색 이름표 `PermissionAuto`·`PermissionPlan`·`PermissionAcceptEdits`·`PermissionDefault`·`PermissionDanger`, terminal 테마는 Claude Code 모드 줄 색이고 bypass만 빨강 그대로). 모드를 아직 모르면(claude를 띄우기 전, 그 CLI 설정을 따를 때) 글리프 없이 id부터. 세션 id는 늘 흐리게 보이고, 이름이 없으면 이름 칸은 빈다. 이름 앞의 `⑂`·`⤷`는 출처 (아래 "에이전트 세션 이어받기·fork"). 연결 끊김·프로토콜 차이·찾은 결과는 오른쪽 앞에. 폭이 모자라면 폴더 → 브랜치 → effort → 한도의 남은 시간 괄호 → sub·흐름 → 한도 차례로 빼고, 이름은 30칸에서 8칸까지 줄다가 권한·id·상태를 빼야 할 만큼 좁으면 이름을 먼저 뺀다 (그 뒤 권한까지 빠져 칸이 남으면 세션 id·상태가 보이는 동안은 이름이 그 칸을 쓴다). 세션 id 전체·로그인은 세션 정보 창(`session.info`). `/` 찾기 줄이 이 자리에 열린다 (화면 묶음의 statusline이 그리고, 없으면 porchr-ui 최소판: 색 없이). 입력창과 머리줄은 화면 세로의 반까지 쓰고, 입력창은 커서 위아래에 4줄을 남기고 스크롤한다
  - 값은 에이전트가 알려 준 것만: 모델 표시 이름은 Claude Code가 `initialize` 답으로 준 이름, 문맥은 `usage_update`, effort는 `get_settings`의 `applied.effort`. 모르는 칸은 빠진다
  - **한도(`ses`·`wk`)는 코어가 모든 세션에서 모은 가장 최근 값**이다 (지금 세션 것만이 아니다, `usage.get`·`usage.changed`). 괄호는 풀릴 때까지 남은 시간이고 색은 1시간 안(`ResetSoon`, 초록) / 12시간 안(`ResetMid`, 노랑) / 그 밖(`ResetFar`, 흐림). 창이 경고면 `UsageHigh`, 막혔으면 `HeaderAlert`. 풀리는 때가 지난 창은 낡은 값이라 빠지고, 100%를 넘은 값은 100%로 (Claude Code 상태줄과 같다). effort 색은 low 흐림 · medium 보통 · high 노랑 · 그 위 초록
  - **브랜치:** statusline 플러그인이 세션 폴더에서 `porchr.system`으로 `git --no-optional-locks status --porcelain=v2 --branch`를 불러 읽기만 한다 (에이전트 CLI는 브랜치를 알리지 않는다. porchr-ui를 띄운 환경의 `GIT_DIR` 같은 저장소 변수는 물려주지 않는다). 켤 때·세션을 바꿀 때·지금 세션의 턴이 끝날 때·1분마다. git 저장소가 아니면 칸이 없다
- **에이전트 줄(진행 줄):** 대화 창의 맨 아래 한 줄. 본문과 사이에 빈 줄 하나를 두고(대화 창이 아주 낮으면 빼고), 자리가 있으면 아래 창과 사이도 한 줄 띄운다. Claude Code 터미널의 진행 줄 모양이고 **설정 `lang`과 상관없이 영어 하나다**: 턴 중이면 `⠼ Thinking… (12s · ↓ 1.2k tokens) · (도는 도구) · <leader>ac to stop`(상태 말은 `Thinking`·`Writing`·`Running a tool`이고 Claude Code의 동사 목록은 옮기지 않는다. 토큰은 코어가 알린 이번 턴의 응답 길이 `turnChars` ÷ 4로 Claude Code가 세는 것과 같고, 0.5초마다쯤 늘어난다), 답 대기면 `◆ Waiting for permission (1)`, 그리고 다른 세션 답 대기 `1 other session waiting · Ctrl+G to go`, MCP 연결 중 `Connecting MCP servers (1)`(턴 동안만. 턴이 끝난 뒤의 값은 낡았다). 도는 도구의 제목은 에이전트가 보낸 그대로다. idle이면 숨는다. 보이는 키는 지금 키맵에서 찾는다. 경과 시간은 코어 이벤트 시각으로 재서 다시 붙어도 맞다. 바꾸려면 statusline 플러그인을 바꾸거나 갈아 끼운다 (프레임마다 Lua를 부르던 `porchr.agentline`은 플러그인 API 3에서 없앴다: 플러그인이 `porchr.status()`·`on_ui("status")`로 이 줄을 그린다). 입력창이 숨었을 때는 모드가 이 줄 맨 앞에 보인다. 색은 이름표 `AgentVerb`(글리프·상태 말)·`AgentDetail`(괄호·도구·키 안내)·`AgentWaiting`
- **입력창:** `[ui] input = "show" | "hide"`, `porchr ui --input hide`, 동작 `input.toggle`(켜면 입력창으로)·`input.open`(열고 글을 받는 첫 모드로). 답 창이 떠 있는 동안은 입력창에 있지 않으면 입력창이 숨는다. 틀(테두리·제목·바닥 글·여백)은 플러그인이 `porchr.win.set_config("input", …)`로 정하고, 정하지 않으면 한 줄 테두리와 제목 ` 입력 `. 제목의 모드·누르는 중인 키(` 입력 · NORMAL · d2 `)는 화면 묶음 porchr-code의 statusline 플러그인이 붙인다. 대화 창 틀도 같은 길(`"transcript"`, 기본은 틀 없음)
- **곁 창:** 세션 트리는 32칸(`porchr.opt.tree_width`, porchr-code tree 플러그인의 옵션)이고 화면이 100칸보다 좁으면 왼쪽에 떠 있는 창으로 뜬다. 떠 있는 트리는 나가면 닫힌다
- **위 여백:** `porchr.opt.transcript_padding_top`(기본 `1`, 0~3, `0`이면 없음)만큼 대화 창 위에만 빈 줄을 둔다. 트리는 그대로 화면 위 끝까지. porchr-code 배치는 buffer 줄이 보이는 동안 여백을 뺀다. 대화 창이 3줄보다 낮아지면 여백을 줄인다. 대화 칸 오른쪽 위 알림 창도 같이 내려온다
- **창 이동:** 동작 `window.left/down/up/right`: 화면 위 자리로 (나눈 window 사이도). 위에서부터 대화 창 → 답 창 → 입력창. `window.left`는 열린 트리로 가고, 거기서 나오면 들어오기 전 창으로 돌아간다. 가장자리에서 더 가면 `tmux select-pane -L/-D/-U/-R` (tmux 안일 때만, vim-tmux-navigator와 같다). 플러그인은 normal 계열 모드에만 묶는다 (INSERT의 Ctrl+h는 지우기). vim-tmux-navigator식 설정은 "tmux에서"
- **window 나누기·buffer:** 대화 창 자리는 window로 나눌 수 있다 (nvim처럼). window는 buffer 하나를 보인다: **session buffer**(세션의 대화)나 **canvas buffer**(캔버스 하나를 읽기 전용으로, 파일이 바뀌면 다시 그린다: 에이전트에게 시켜 쓴 계획·정리를 대화 옆에 띄워 본다. 글자 커서·`/` 찾기·복사·링크는 대화 창과 같다. 아래 "캔버스"). 대화 window를 나누면 새 window도 그 세션이고 window마다 스크롤·글자 커서가 따로다 (긴 대화의 앞을 보며 맨 아래를 지켜본다). 그 뒤로는 nvim처럼 window마다 buffer가 따로다: 다른 세션으로 가면(buffer 키·세션 고르기·트리) 지금 window만 바뀌어 두 세션을 나란히 볼 수 있다. 입력창은 지금 window(마지막으로 포커스가 있던 window)의 세션으로 보낸다. 포커스를 다른 세션의 window로 옮기면 머리줄·답 창·입력창이 그 세션으로 바뀌고 쓰던 글은 세션마다다. window에 보이는 세션은 포커스가 없어도 실시간이다. 지금 window에 닿는 나눔 줄은 입력창 테두리 색이다. buffer 목록은 탭마다 따로이고(그 탭에서 보거나 연 것), 둘 이상이면 맨 위 buffer 줄에 보인다. 대화를 보이는 window가 없어도 입력창은 탭의 지금 세션으로 보내고 입력창 제목에 그 이름(`입력 → 이름`). 키는 조작 플러그인의 것 (porchr-nvim: `<leader>ff` canvas 열기, `<leader>fc` 에이전트가 쓴 캔버스, `H` `L` buffer, `<C-w>`·`<leader>-`·`<leader>|` window, normal 조작: Ctrl+X e·Ctrl+X E·Tab·q). 엔진 동작 `buffer.*`·`window.*`·`canvas.open`·`canvas.open_last`, 플러그인 API `porchr.tabs()` ([플러그인 API](plugin-api.ko.md) "window 나누기·buffer 목록"). 배치는 porchr-ui를 닫으면 사라진다
- **탭:** window 나눔·buffer 목록·지금 세션·세션 트리를 탭마다 따로 갖는다 (nvim 탭처럼, 탭마다 다른 세션을 볼 수 있다). 새 탭은 welcome이고 맨 끝에, 탭을 닫으면 오른쪽 탭으로 (마지막 탭이면 왼쪽), 탭의 마지막 window를 닫으면 그 탭을 닫는다. 탭이 둘 이상이면 buffer 줄 오른쪽에 탭 번호. 다른 세션을 보이는 탭으로 가면 그 세션에 붙는다. 키는 조작 플러그인의 것 (porchr-nvim: `<leader><tab>` 묶음·`gt` `gT`·`<C-w>gf`, 세션 트리 `t`·고르기 창 `Ctrl+T`, normal 조작: Ctrl+X `+` `{` `}` `1`~`9` `x`). 탭을 닫아도 세션은 지우지 않는다. 엔진 동작 `tab.*`, 플러그인 API `porchr.tabs()`
- **시작 화면:** porchr-ui를 세션 없이 켜면(새 세션을 만들지 않는다) LazyVim 첫 화면 같은 시작 화면이 뜬다: 제목과 메뉴만 있고 입력창은 없다. 키는 한 글자이고 조작 플러그인과 상관없이 같다: `f` 세션 찾기 (세션 고르기 창), `c` 캔버스 찾기, `s` Restore (이 폴더에서 지난번 porchr-ui를 닫을 때의 화면을 묻지 않고 바로 되살린다), `r` 최근 세션 (최근 활동 순 고르기 창), `n` 새 세션 (welcome, 입력창), `/` 세션 글 찾기, `e` 세션 트리 (조작 플러그인의 트리 키도 된다), `q` 나가기. 트리나 고르기 창에서 연 세션이 시작 화면 자리에 뜨고 입력창이 돌아온다. 세션 id를 주고 켜면 시작 화면 없이 그 세션을 연다. 메뉴는 화면 플러그인이 그리고 (꾸미기 고리 `start`), 제목 줄 `porchr`는 테마 플러그인이 바꿀 수 있다 (고리 `start_title`)
- **Restore (ui-snapshot):** porchr-ui를 닫을 때(와 갑자기 끝날 때를 대비해 도는 동안 몇 초마다) 탭들, 탭마다 window 나눔과 크기·window마다 buffer·buffer 목록·세션 트리 열림, 지금 탭과 window를 띄운 폴더(`--cwd`)마다 하나씩 상태 폴더(`ui-snapshots/`)에 남긴다. 열린 세션·캔버스가 없으면 남기지 않아 지난 것이 남는다. 같은 폴더에서 porchr-ui를 여럿 띄웠으면 마지막에 닫힌 것이 남는다. 되살릴 때 지운 세션·없어진 캔버스는 건너뛴다 (남는 것이 없는 탭은 뺀다)
- **welcome:** 탭에 지금 세션이 없는 상태. 시작 화면에서 `n`, 새 탭, 목록의 마지막 세션을 뺐을 때, 마지막 탭의 마지막 window를 닫았을 때(buffer 목록도 비운다), 보던 세션이 지워지고 이 탭 목록에 다른 세션이 없을 때. 대화 자리의 welcome window에 짧은 사용 안내가 보인다 (화면 묶음이 그린다: 조작 플러그인에 맞는 주요 키). 입력창은 그대로 있고, 첫 글을 보내면 porchr-ui를 띄운 폴더(`--cwd`)에 새 세션을 만들고 welcome window가 그 세션이 된다. 세션·canvas를 열면 welcome은 사라진다. 지금 세션에 하는 동작(지우기·fork·턴 멈추기·권한 모드 …)은 알리기만 한다. 머리줄은 `welcome`
- **글 속 경로 (`gf`):** 동작 `open.file`은 커서의 파일을 canvas buffer로 연다: 대화 글의 파일 경로, 도구 블록(Write·Edit)이 쓴 파일, canvas 안 상대 링크 (그 파일의 폴더에서). 커서 아래가 경로가 아니면 nvim처럼 같은 줄 뒤에서 찾는다 (canvas는 상대 링크를 `글 (경로)`로 그려서 글 위에서도). 지금 window가 canvas·welcome이면 그 window에, 대화면 오른쪽에 나눠서. `open.file_split`은 아래로 나눠서, `open.file_tab`은 새 탭에. 캔버스가 아니면(`.md`가 아니거나 캔버스 폴더 밖) 읽지 않고 알리기만
- **buffer 목록 옵션:** `porchr.opt.buffer_follow` (`"replace"` 기본: `/clear`·흐름 넘기기로 이어진 새 세션이 목록의 그 자리를 갖는다, `"append"`: 옛 세션을 남기고 새 세션을 끝에), `porchr.opt.buffer_subs` (`false` 기본: 에이전트가 띄운 sub는 볼 때 든다, `true`: 부모 세션이 목록에 있는 탭에 넣는다)

## 내장 키

내장 키맵은 조작 플러그인이 없거나(`--no-keymap`, `--no-plugins`) 고장 났을 때 porchr-ui가 쓰는 모드 없는 최소판이다. 기본 조작 플러그인 porchr-nvim은 다른 키를 묶는다: [porchr-nvim 안내서](https://github.com/porchr/porchr-nvim/blob/main/docs/guide.ko.md). normal 조작은 [porchr-code 안내서](https://github.com/porchr/porchr-code/blob/main/docs/guide.ko.md). 내장 키맵은 전역 키로는 tmux 설정이 흔히 prefix 없이 잡는 키(Ctrl+h/j/k/l, Ctrl+\\, Ctrl+Shift+h/l/c)를 쓰지 않는다.

| 어디서 | 키 | 동작 |
|---|---|---|
| 어디서나 | Ctrl+Q | 나가기 (`quit`) |
| | Ctrl+X | 턴 멈추기 (`agent.cancel`) |
| | Ctrl+C | 입력 지우기 (`input.clear`. 턴을 멈추지 않는다) |
| | Ctrl+N | 지금 세션의 폴더에 새 세션 (`session.new`) |
| | Ctrl+O | 세션 고르기 (`session.pick`) |
| | Ctrl+T | 세션 트리 (`tree.toggle`) |
| | Ctrl+F | 세션 찾기 (`search.sessions`) |
| | Ctrl+G | 답을 기다리는 세션으로 (`session.next_waiting`) |
| | Ctrl+R | 코어 다시 붙기 (`core.reconnect`) |
| | Tab / Shift+Tab | 다음·앞 창: 입력창 → 답 창 → 대화 창 → 세션 트리 (보이는 것만). 흐린 글이 있으면 Tab은 받기 |
| 입력창 | Enter | 보내기 (`prompt.submit`) |
| | Alt+Enter, Shift+Enter, Ctrl+J | 줄바꿈 |
| | BS, Ctrl+H / Alt+BS, Ctrl+W / Del | 앞 글자 지우기 / 낱말 지우기 / 뒤 글자 지우기 |
| | ← → ↑ ↓, Home·Ctrl+A, End·Ctrl+E | 이동 |
| | Alt+← · Alt+B / Alt+→ · Alt+F | 단어 처음 / 단어 끝 뒤 (셸·macOS의 Option+← →와 같다) |
| 자동완성 메뉴가 열려 있을 때 | ↑ ↓ / Enter / Esc | 고르기 / 고른 줄 넣기 (고른 줄이 없으면 보내기) / 닫기 |
| 대화 창 | ↑ ↓ / Home End / PgUp PgDn | 앞·다음 블록 / 처음·끝 블록 / 블록 5개씩 |
| | Enter, Space / → / ← | 펼치기·접기 / 전부 펴기 / 한 단계 접기 |
| | Esc | 입력창으로 |
| 세션 트리 | ↑ ↓ / Home End / PgUp PgDn | 이동 / 처음·끝 / 반 화면 |
| | ← / → / H / M | 접기 / 펴기 (폴더·main) / 모든 세션 ↔ 띄운 폴더 아래 / 지금 main만 ↔ 되돌리기 |
| | Enter / Del / Esc | 세션으로 가기·폴더 접기/펴기 / 지우기 / 입력창으로 |

답 창, 처음 실행 창, 확인 창, 목록 창·세션 고르기·세션 찾기·이름 바꾸기·폴더 고르기·이어받기 창(화면 묶음 porchr-code의 `pickers`가 그리는 창)은 자기 키를 먼저 받는다 (각 절). 트리의 여러 개 고르기는 플러그인 키맵으로 한다.

## 기능

### 대화 창

- 이벤트 종류마다 블록 하나: 사용자 글(Claude Code 모양 `❯ 글`, 줄 끝까지 바탕, 여러 줄은 머리표 폭만큼 들여 쓴다. 칠한 칸은 복사되지 않는다), 에이전트 글, 생각(접힘), 도구 호출(제목, 상태, diff 요약, 결과 첫 줄), 계획(할 일마다 상태), 권한 요청과 질문, 턴 끝 줄(모양은 화면 묶음 porchr-code의 transcript 플러그인: Claude Code 모양 `✻ Worked for 30s · done 3:10 AM`, 영어 하나. 그 플러그인이 없으면 최소 줄 `턴 끝 (end_turn) · 30초`. 걸린 시간은 턴 시작부터 턴 끝까지의 이벤트 시각이라 지난 세션도 같다. 오류 글이 있으면 줄에 수를 붙이고 그 글은 여기서 편다), 오류, 그 밖의 에이전트 출력(흐린 한 줄. 이름표는 두 언어 모두 원래 종류 그대로(`system/task_notification`), porchr가 붙인 이름표(표준 에러, JSON 아닌 출력)만 번역한다. 펴면 글 전부와 원래 JSON). 서브에이전트가 하는 일은 부모 도구 블록 안에 보인다. porchr-ui가 모르는 종류(더 새 코어가 보낸 것)는 건너뛴다. 표 전체는 `src/model.rs` 맨 위
- **Markdown:** 에이전트 글·생각·계획 글을 Markdown으로 그린다 (제목, 목록, 코드 블록, 표, 인용, 링크). HTML은 흐린 글 그대로 그리되 `<br>`·`<br/>`·`<br />`은 줄바꿈이다 (표 칸 안에서도, GitHub처럼). 파서는 `pulldown-cmark`, 그리기는 `src/markdown.rs`. 스트리밍 중에는 메시지 전체를 다시 그린다. 한글 옆의 `*` 강조와 `__` 굵게·`~~` 취소선은 CommonMark보다 너그럽게 받는다 (`**굵게(설명)**을`도 굵게, `cjk_friendly`). 홑 `_`·`~`는 그대로라 한국어 물결표(`네~?`)나 식별자가 짝을 짓지 않는다. 표 칸 안의 굵게·기울임·인라인 코드도 그린다
- **스크롤바:** 대화나 canvas를 스크롤하는 동안(키·바퀴·뛰기) 그 window의 맨 오른쪽 글 칸에 얇은 막대가 글 위로 겹쳐 떠서 어디쯤인지 보인다. 마지막으로 스크롤한 뒤 1초면 사라지고, 맨 아래에서 새 글을 따라 내려갈 때는 뜨지 않는다. `porchr.opt.scrollbar = false`면 끄고, 색은 이름표 `ScrollBar`다. 코드: `src/scrollbar.rs`
- **링크 (클릭·OSC 8):** 대화 창의 링크 칸(링크 글과 보이는 ` (주소)`, 표 칸 안 링크 글, 글 속 맨 `http(s)://` 주소, 다음 줄로 넘어간 링크)은 **누르면 porchr-ui가 연다** (`gx`와 같은 길: macOS `open`, 그 밖 `xdg-open`). macOS의 Ghostty·Warp는 그냥 클릭이다 (Cmd는 마우스 보고에 실리지 않아 Cmd+클릭도 그냥 클릭으로 온다). 그 밖의 터미널은 Ctrl+클릭·Alt+클릭이고, VS Code 터미널은 터미널이 스스로 열어서 porchr-ui는 열지 않는다. tmux 안이면 클릭할 때마다 tmux 클라이언트의 터미널(`client_termname`·`client_termtype`)로 본다. 끌지 않고 한 번 누르고 뗀 뒤 두 번 누르기 시간(0.5초)이 지나면 연다: 두 번·세 번 누르기(낱말·줄 고르기)와 끌어 고르기는 열지 않고, 누른 칸의 커서 놓기·블록 고르기는 같이 한다. 떠 있는 창이 덮은 칸은 열지 않는다. 플러그인 창 조각의 `link`도 같다 (조각에 `click`이 있으면 `click`만). 끄려면 `porchr.opt.mouselinks = false` (`[ui] hyperlinks`와 따로다). 키로는 porchr-nvim `gx`: 커서가 링크 칸 위면 그 링크 주소를, 입력창에서는 커서 둘레 `[글](주소)`의 주소를(글·괄호·주소 어디서나), 그 밖은 커서 밑 주소·경로를 연다. 같은 칸에 OSC 8 하이퍼링크도 실어서 터미널도 연다: porchr-ui가 마우스를 받는 동안(기본)은 Ghostty **Cmd+Shift+클릭**(터미널이 열고 그 클릭은 porchr-ui에 보내지 않는다), 마우스를 끄면(`porchr.opt.mouse = false`) Cmd+클릭. 앱이 마우스를 받는 동안 터미널은 Shift를 같이 눌러야 마우스 밑 링크를 본다 (Ghostty 1.4.0은 이것을 바꾸는 설정이 없다). 터미널이 스스로 찾지 못하는 링크 글, 다음 줄로 넘어간 주소(한 링크 한 id), 표 안 링크도 된다. 주소는 `http://`·`https://`만이고, 맨 주소는 공백, 한중일 문장부호·전각 기호(`。` `「` `，`), 낱말에 붙은 ASCII 밖 글자(한국어 조사 `https://a.b에서`) 앞에서 끝난다. `/` `=` `#` `?` `&` 바로 뒤의 한글은 주소다 (`/wiki/한글`, 조사 하나뿐이면 아니다: `…:3000/으로`). 끝의 문장부호와 짝 없는 `)` `]`는 뺀다. 코드 안은 아니다. 링크 글에 다른 호스트의 주소(`https://…`·`www.…`)가 들어 있으면 링크 칸을 두지 않는다 (표 안에서는 주소가 보이지 않아 보이는 곳과 다른 곳이 열리므로. 그때는 누르기로 열지 않고, 터미널과 `gx`는 보이는 글의 주소를 연다). scheme 없는 도메인 글(`[good.com](https://evil.com)`)은 `README.md` 같은 파일 이름과 가를 수 없어 그대로 링크 칸이다 (표 안에서는 누르기 전에 가리키는 곳을 본다). 보이는 글은 그대로다. `[ui] hyperlinks = "auto"`(기본: Claude Code 2.1.327이 하이퍼링크를 쓰는 터미널에서 켠다. Ghostty·iTerm2·WezTerm·kitty·VS Code·Alacritty·Windows Terminal·VTE 0.50 이상, tmux 3.4 이상 안. `FORCE_HYPERLINK=0`·`1`이 먼저) `| "always" | "never"`. tmux 안이면 OSC 8이 바깥 터미널까지 가는 데 tmux 한 줄이 필요하다: "tmux에서" (porchr-ui가 여는 클릭과 `gx`는 이 줄 없이도 된다). ratatui는 OSC 8을 몰라서 백엔드를 감싼다: 프레임 차이로 나가는 링크 칸을 OSC 8 안에 쓰고, 글은 같은데 링크만 바뀐 칸은 다시 쓴다. 코드: `src/hyperlink.rs`(OSC 8)·`src/linkopen.rs`(어느 클릭을 여나)·`src/mouse.rs`
- **접기:** `block.toggle`은 접힘 ↔ 펼침 (도구는 앞 30줄), `block.full`은 전부 펴기 (도구는 명령·입력 전체·결과 전체·서브에이전트 안쪽까지), `block.close`는 한 단계 접기 (전부 → 30줄 → 접힘). 에이전트 출력·오류 글이 있는 턴 끝 줄도 같이 접고 편다. 블록 동작은 대화 창에 있을 때만 한다
- **작업 과정(Work):** 한 턴에서 그 턴을 연 글(사용자 글, 다른 세션이 보낸 글, 자동 이어 가기가 보낸 글) 다음부터 그 턴의 마지막 에이전트 글 앞까지(생각·명령·도구 호출·할 일 목록·중간 글, 그 사이 에이전트 CLI의 메시지가 아닌 출력: 훅 출력·스킬 본문·백그라운드 작업 알림 …)를 한 묶음으로 본다. 도구 없이 답만 한 턴도 그 사이의 CLI 출력은 작업 과정이다. 여는 글과 권한 요청·질문·오류, porchr가 남긴 줄(agent spec 바꿈·자동 이어 가기의 기다림·`/clear`·fork·흐름 이어짐)은 늘 밖이고 묶음을 가른다 (한 턴에 작업 과정이 여럿일 수 있다: 턴 중에 모델을 바꾸면 spec 줄 앞뒤로 나뉜다). porchr 줄은 턴을 열지 않는다: 그 뒤 여는 글 없이 에이전트가 스스로 연 턴(백그라운드 작업이 끝났다)의 첫 알림은 그 턴을 연 것이라 밖이다. 턴이 도는 동안은 지금까지의 마지막 글이 밖에 보이다가 뒤에 도구 호출이 오면 든다. 경계 규칙은 porchr-proto(`work_spans`) 한 곳에 있다. 보기 셋: **펼침**(처음 모양, 작업 과정이 없던 대화 창 그대로), **접힘**(작업 과정의 첫 블록 자리에 흐린 한 줄 `⋯ 작업 과정 · 도구 3 · 생각 2 · 글 1`, 0인 종류는 빼고, 도는 턴의 마지막 작업 과정이면 끝에 `진행 중`. 영어는 `⋯ Work · 3 tools · 2 thoughts · 1 message`), **숨김**(`transcript.toggle_work`, porchr-nvim `<leader>ut`: 모든 작업 과정이 줄 없이 빠진다. 턴 끝 줄은 남는다). 접기는 블록 키 그대로다: 이미 접혔거나 접을 수 없는 블록에서 `block.close`(vim `zc`)는 그 블록이 든 작업 과정을 접고(vim에서 접힌 접기의 `zc`가 바깥 접기를 접듯이), `block.close_all`(`zC`)은 그 블록과 작업 과정을 다 접고, `block.close_every`·`block.open_every`(`zM` `zR`)는 모든 작업 과정도 접고 편다. 접힌 줄에서 `block.toggle`·`block.open`·`block.full`·`block.toggle_all`·`block.reveal`·Enter·클릭은 그 작업 과정을 편다. 접으면 커서는 접힌 줄로 간다. 블록 이동은 접힌 작업 과정을 한 블록으로, 숨긴 작업 과정은 없는 블록으로 센다. 접힌 줄에서 `block.yank`는 그 블록들의 원문을 다 잇는다. 숨김 동안 `/` 찾기가 작업 과정 안에서 맞거나 `porchr.transcript.jump`·백그라운드 작업·세션 찾기 결과로 그 안 블록에 가면 그 작업 과정만 펼쳐 보인다 (숨김을 끄고 켜면 다시 숨고, 그때 펴진 접혀 있던 것은 다시 접힌다). 숨김은 그 porchr-ui 전체에 걸리고(세션을 바꿔도 그대로) 켤 때마다 꺼진 채로 시작한다. 숨긴 채로 시작하려면 `porchr.opt.hide_work = true`. 끄면 작업 과정마다 펼침·접힘이 그대로 돌아온다. 접힘은 세션마다 블록 접힘처럼 둔다. 보기일 뿐이라 기록과 코어는 그대로다
- **이어받은 세션·fork한 세션:** 아래 "에이전트 세션 이어받기·fork". 이어받은 세션 맨 위의 이어받음 줄과 앞 대화 블록(처음에 접힘), fork로 이어진 두 세션을 잇는 줄(Enter로 그 세션, `/clear` 이어짐 줄과 같다)
- **읽기 전용 버퍼와 복사:** 글을 받지 않는 플러그인 모드에서 대화 창에 글자 커서가 있다. 이동·고르기·복사(`y`)만 하고 글은 못 고친다. 글은 화면에 보이는 글에서 줄 앞 장식(블록 머리표, 인용·코드 막대, 감긴 줄 들여쓰기)을 빼고 화면 폭 때문에 감긴 줄을 다시 이은 것이라, 문단을 `yy`로 복사하면 한 줄로 들어간다 (목록 표시는 남긴다). `j` `k`는 화면 줄 단위
- 커서는 (블록, 블록 안 위치)로 기억해서 스트리밍·접기·폭 바뀜에도 같은 글자에 있고, 맨 아래 줄이면 새 글을 따라간다. 처음 들어가면 맨 아래 줄. `block.next/prev`는 블록 처음으로, `block.yank`는 블록 원문 복사 (에이전트 글은 Markdown, 도구는 명령·결과 전체). 복사한 곳은 300ms 칠한다. 내장 키맵은 블록 단위로 움직인다. 코드: `src/body.rs`, `src/wrap.rs` (`ScreenRow`)
- **찾기·턴 점프·마크:** `search.*`(`/` `?` `n` `N` `*` `#`)는 지금 창의 글을 글자 그대로 찾는다. 찾기 줄은 머리줄 자리에 열리고, 치는 동안 따라가고 찾은 곳을 칠한다. 대화 창에서는 접힌 블록도 찾아서 편다. 옵션 `porchr.opt.ignorecase`·`smartcase`·`hlsearch`·`incsearch`·`wrapscan`. `turn.next/prev`는 다음·앞 사용자 질문 블록으로. `mark.*`는 글자 하나를 더 받는다: `a`~`z`와 `'`(뛰기 전 자리), (블록, 위치)로 기억하고 세션마다다. 코드: `src/search.rs`, `src/jump.rs`

### 입력창과 vim 편집

- vim 편집 엔진은 porchr-ui(Rust)에 있고 키는 플러그인이 묶는다. 글을 받지 않는 플러그인 모드(normal·visual)에서 쓴다. 내장 키맵은 모드가 없어서 vim 동작을 묶지 않는다. 키는 porchr-nvim 안내서에 있다
- **입력창:** 이동 `motion.*`, 연산자(`op.delete/change/yank` 등) + 이동·텍스트 객체 (연산자 대기, 숫자 접두는 곱한다), 붙이기, 실행 취소 (nvim처럼 나무: 되돌린 뒤 고쳐도 되돌린 상태가 갈래로 남고, `edit.undo_older`·`edit.undo_newer`는 갈래를 건너 만든 차례로 앞·뒤 상태로 간다. `g-` `g+`와 같다), 글자·줄·블록 visual, `.` 되풀이, 레지스터 (복사한 곳은 대화 창처럼 300ms 칠한다: `Yank`), 줄 옮기기(`edit.move_line_down`·`edit.move_line_up`: 지금 줄, visual이면 고른 줄들을 숫자만큼 아래·위로. LazyVim `<A-j>` `<A-k>`와 같고 INSERT에서도). 코드: `src/edit.rs` (순수 함수), `src/input.rs`
- **nvim 기본 동작:** nvim `:h index`와 맞대어 입력창·대화 창에서 뜻이 있는 것: 화면 스크롤(`src/screen.rs`), 뛰기 목록·바꾼 곳 목록·입력창 마크(`src/inmarks.rs`), 찾기 잇기(`gn`, `d/글`), 대화 창 접기(`zo` `zR` …), 바꿔 쓰기 모드(`porchr.mode.define`의 `replace = true`), INSERT `Ctrl+o`, `U`, visual 바꾸기의 `.`, 글자 모음(NFD 한글·결합 부호·ZWJ 그림 글자를 글자 하나로, unicode-segmentation), `gx`(macOS `open`으로 연다, 링크 글 위면 그 링크 주소)
- **블록 visual** (`src/block.rs`, Neovim `ops.c`의 `block_prep`과 블록 연산을 옮겼다): `porchr.mode.define`의 `visual = "block"`. 블록 레지스터는 폭을 기억한다(`Register.block`). 대화 창에서는 화면 줄 × 화면 열의 네모다. 연산자 뒤 `Ctrl+v`(`op.force_block`). visual에서 커서는 줄 끝 너머 한 칸에 설 수 있고 (nvim과 같다), 탭은 다음 tabstop까지 센다
- **nvim과 맞댄다:** 같은 글·같은 키를 `nvim --headless --clean`에 넣은 결과와 맞댄다 ("시험")
- **시스템 클립보드:** `porchr.opt.clipboard = "unnamedplus"`면 `y` `d` `c` `x`가 시스템 클립보드에도 넣고 `p`는 거기서 꺼낸다. 이 컴퓨터에서는 `pbcopy`·`pbpaste`(macOS), SSH로 붙었거나 `pbcopy`가 없으면 OSC 52 (넣기만 한다. 그때 `p`는 porchr 안 레지스터를 붙인다). 코드: `src/clipboard.rs`
- **세션마다:** 세션을 바꿔도 레지스터와 시스템 클립보드 읽기는 그대로다. 쓰던 글(입력창 글·커서·실행 취소·입력창 마크)은 세션마다 두고 돌아오면 되살린다 (porchr-ui를 닫을 때까지). INSERT에서 바꾸면 나가는 쪽 INSERT를 마무리하고 들어온 쪽에서 다시 연다
- **단어 키:** 입력창에서 Alt+← / Alt+B는 단어 처음(`motion.word_prev`), Alt+→ / Alt+F는 단어 끝 뒤(`motion.word_end_after`, 셸·macOS의 Option+→. 단어 갈래는 nvim과 같다. 글을 받지 않는 모드와 대화 창에서는 `e`). Ghostty는 Option+← →를 기본 키(`alt+arrow_left=esc:b`)로 Alt+B·Alt+F로 보내고, Option+B·F는 `macos-option-as-alt`를 켰을 때 Alt로 온다. 플러그인이 내장 전역 키를 꺼도 이 키는 남는다
- `porchr.opt.normal_after_submit` (기본 false): 글을 받는 모드(INSERT)에서 보내고 코어가 받으면 normal로 (턴이 도는 중이라 못 보냈으면 그대로). `porchr.opt.autoindent`·`porchr.opt.shiftwidth`: nvim autoindent·smarttab 같은 들여쓰기
- **`$EDITOR`:** `editor.open`은 입력창 글을 `$VISUAL`·`$EDITOR`(없으면 nvim, vi)로 편집한다. 화면과 키 읽기를 넘겨주고 그동안 코어 이벤트는 계속 받는다. 편집기가 0으로 끝나면 입력창 글이 바뀐다 (실행 취소 한 번, 보내지 않는다). 코드: `src/editor.rs`, `src/main.rs`의 `external_editor`
- **로그인:** `agent.login`은 `$EDITOR`처럼 화면과 키 읽기를 넘겨 `porchr login --agent <지금 세션의 에이전트>`를 돌린다 (그 명령이 같은 터미널에서 Claude Code의 `claude auth login`을 띄운다: Claude Code는 porchr 안(`claude -p`)에서 `/login`을 막는다). 로그인 화면과 자격 증명은 Claude Code의 것이고 porchr-ui는 띄우기만 한다. 끝나면 Claude Code가 쓴 글을 읽을 수 있게 `[porchr] Enter를 누르면 porchr-ui로 돌아간다`를 보이고 Enter를 기다린다 (vim `:!`처럼). 그동안 코어 이벤트는 계속 받고, porchr-ui는 Ctrl+C·Ctrl+\\를 무시한다 (화면을 넘긴 터미널은 같은 프로세스 그룹에 보낸다: 로그인을 그만두는 Ctrl+C가 porchr-ui를 끄지 않게). 0이 아닌 값으로 끝나면 알린다. 키는 조작 플러그인이 묶는다 (porchr-nvim `<leader>al`, porchr-code normal `Ctrl+X L`). 코드: `src/main.rs`의 `agent_login`
- **에이전트 CLI 상태:** 코어가 뜰 때 뒤에서 에이전트 CLI를 확인한다 (Claude Code: 판, 로그인, 필요할 때만 세션 없이 받는 모델 목록). porchr-ui는 붙을 때 `agents.get`으로 받고 `agents.changed`로 고쳐 화면 플러그인에 `porchr.agents()`로 넘긴다 (porchr-code 모델 창의 로그인 안내·CLI 없음 안내). CLI를 찾지 못했거나 로그인하지 않았으면 오른쪽 위에 주의 알림을 한 번 띄운다 (붙을 때 이미 그렇거나 붙은 뒤 확인이 끝나 그렇게 됐을 때. 같은 문제는 다시 알리지 않고, 풀렸다가 다시 생기면 알린다). 코드: `src/agents.rs`
- **질문에 그림 (Claude Code처럼):** 그림 파일 경로를 붙여 넣거나 터미널에 파일을 끌어 놓으면(경로를 붙여 넣는다) 입력창에 경로 대신 `[Image #1]` (PNG·JPEG·GIF·WebP). `input.paste_image`는 클립보드 그림을 붙인다 (porchr-nvim INSERT `Alt+v`, porchr-code normal 조작 `Ctrl+V`. macOS `osascript`, Linux `wl-paste`·`xclip`). **Cmd+V(터미널 붙여넣기)로도 붙는다:** 터미널이 붙여넣기 이벤트(kitty clipboard protocol, OSC 5522: Ghostty 1.4.0 이상, kitty)를 하면 porchr-ui가 켜 두고, Cmd+V 때 클립보드에 무엇이 있는지 받아 글 대신 필요한 것만 터미널에서 읽는다. 글이 있으면 글 (지금 붙여넣기와 같다), Finder에서 복사한 파일이면 파일마다 `[Image #N]` (그림 파일이 아니면 경로 글), 글 없이 그림만 있으면(화면 갈무리) `[Image #N]`. 터미널을 거쳐 읽으니 SSH로 붙어도 된다. 그림은 입력창에서만, TIFF뿐인 그림은 보낼 수 없어 알린다 (클립보드 그림 키는 macOS가 PNG로 바꿔 읽는다). 큰 그림은 받는 동안 알림. 읽을 때마다 터미널이 그 붙여넣기에만 쓰는 일회 암호를 싣는다: Ghostty `clipboard-read = ask`(기본)여도 묻지 않는다. 터미널이 클립보드 읽기를 막으면(`clipboard-read = deny`) 그 실행 동안 끄고 Cmd+V는 전처럼 글로 온다. macOS Ghostty 1.4.0의 선택 영역 붙여넣기(Shift+가운데 클릭 등)는 Ghostty가 그 읽기에 답하지 않아(ENOSYS) 붙지 않는다: 복사해서 Cmd+V로. tmux 안에서는 "tmux에서"의 한 줄이 든다. 보내면 친 글 그대로와 그 뒤에 자리 글이 남은 그림이 간다 (`[Image #1]`을 지우면 그 그림은 가지 않는다). 코어는 그림을 세션 폴더(`images/`)에 두고, 대화 창은 질문 밑에 그림마다 한 줄 (`[Image #1] 16×16 png`, porchr-code는 옆에 첫 그림도). 그 줄을 누르거나 그 줄에서 Enter면 화면 플러그인이 그 질문의 그림을 크게 보인다 (porchr-code는 갤러리 창, 화면 플러그인이 없으면 그 그림 파일 경로를 알린다). 자세한 것은 [플러그인 API](plugin-api.ko.md) ("입력창 그림"). 코드: `src/attach.rs`

### 답 창

- 권한 요청·에이전트의 질문(`AskUserQuestion`)·계획 승인(`ExitPlanMode`)·흐름 넘기기·잡아 둔 글에 답한다. **답 창은 porchr-code의 `ask` 플러그인이 그린다** (기본 화면 묶음: 창 `permission`, 줄과 키는 porchr-code 안내서): ↑↓·Ctrl+N/P 고르기, 숫자는 바로 답, Enter 확정, Esc 나가기 (요청은 기다린다). 질문은 ←→로 질문 사이를 옮기고 여러 개 고르기는 Space로 체크, 계획은 PgUp/PgDn으로 계획 글을 넘긴다. 답 창의 키는 조작 플러그인 키보다 먼저다 (답 창이 받지 않는 leader Space·Tab 등은 조작 플러그인으로)
- **어느 답 창 플러그인이든 porchr-ui가 지키는 것**: 답은 맨 앞 요청을 맡은(`porchr.ask.claim`) 플러그인 창에 지금 보일 때만 (고른 답 줄이 화면에 있을 때만) 코어에 간다. 보인 뒤 0.3초 안의 답은 받지 않고, 그 0.3초 안에 무슨 키든 눌렀으면 그 뒤 첫 확정도 받지 않는다 (입력창·대화 창에 치던 키가 새 요청의 답이 되지 않게). 답 창이 받지 않은 글자 키 바로 뒤의 Enter로 부른 답도 받지 않는다 (한글 입력 상태에서 친 자모는 확정 키를 누를 때에야 와서 ㅜ+Enter가 답이 되지 않게). 답은 사용자가 누른 키·마우스로만. 요청이 오면(입력창이 비어 있을 때) 답 창으로 포커스를 옮기는 것과 답 창에서 나가기(`ask.leave`: 답 창에 오기 전 창으로)도 porchr-ui다. 답 창을 거치지 않는 동작 `permission.allow`·`permission.deny`(기본 키 없음)도 답 창에 보인 지 0.3초가 지난 맨 앞 요청에만
- **최소판 답 고르기:** 맨 앞 요청을 보이는 플러그인 창이 없으면 (화면 묶음이 없다, 플러그인이 꺼졌거나 고장 났다, 창이 숨었거나 자리가 없다, 다른 요청을 맡았다) porchr-ui가 답 창 자리에, 또는 그 창 위에 자기 답 고르기를 띄운다: 같은 줄·글 받는 칸·키, 색 없이 (계획·보고는 꾸미지 않은 글 그대로), 고른 답 줄이 보이게 넘긴다. 그래도 보이지 못하면 확정 키는 삼키고 알린다. 0.3초·글자 뒤 Enter도 같다. 세션을 열 때 다시 받는 지난 이벤트로는 플러그인 창 위에 띄우지 않는다
- 답 창은 영문 상태로 쓴다: 한글 상태의 맨 `ㅜ`는 답도 Ctrl+N도 아니다. 한글 상태의 Ctrl+N/P는 tmux 안이면 "tmux에서"의 두 줄이 있을 때 된다. 코드: `src/ask_api.rs`(맡기와 규칙), `src/ask.rs`(최소판의 줄·키)

### 확인 창

- 되돌리기 어려운 동작 앞에서 묻는다: 세션 지우기, 흐름 넘기기, 이어받기·보내기 충돌. 무엇을 할지는 porchr-ui가 갖고, **창은 porchr-code의 `confirm` 플러그인이 그린다** (창 `confirm`, 화면 가운데): `y`·Enter 예, `n`·Esc·`q` 아니오, 둘째 갈래가 있으면 `m`(sub가 딸린 main만 지우기)·`f`(fork), 한글 상태의 자모(ㅛ·ㅜ·ㅡ·ㄹ)도 같다
- **어느 확인 창 플러그인이든 porchr-ui가 지키는 것**: 확인 창이 떠 있는 동안 키는 모두 확인 창으로 간다 (포커스와 상관없이, 창이 묶지 않은 키는 삼킨다: leader·숫자도). 예·둘째 갈래는 지난 그림에 글이 다 보인 그 확인 창에만, 사용자가 누른 키로만 받는다 (그리기 전에 친 `y`, 화면이 낮아 다 보이지 않는 확인 창의 `y`는 답이 아니다: 알린다). 사용자 키로 열지 않은 확인 창(이어받기·보내기 충돌처럼 코어의 답으로 뜬 것)은 답 창처럼 보인 뒤 0.3초 안의 예와 그 안에 친 키 뒤 첫 예를 받지 않고, 답이 아닌 키가 올 때마다 다시 잰다 (치던 글자가 답이 되지 않게: 계속 치는 동안은 답이 아니다). 아니오는 늘 된다. 확인 창이 떠 있는 동안 마우스는 받지 않는다
- **최소판 확인 창:** 지금 확인 창을 맡아 글이 다 보이는 플러그인 창이 없으면 (화면 묶음이 없다, 플러그인이 꺼졌거나 고장 났다, 다른 확인 창을 맡았다, 화면이 낮다) porchr-ui가 가운데에 자기 확인 창을 띄우고 그 창은 그리지 않는다: 같은 글·키, 색 없이. 코드: `src/confirm_api.rs`(맡기와 규칙), `src/overlay.rs`(키)

### 세션과 세션 트리

- **세션 고르기 창** (`session.pick`, 내장 Ctrl+O): 답을 기다리는 세션 → 도는 세션 → 최근 순, 글을 치면 이름·폴더·id로 거른다. `session.next_waiting`(내장 Ctrl+G)은 답을 기다리는 세션으로 가고, 에이전트 줄에 `n other sessions waiting`이 보인다. `session.prev`·`session.next`(만든 순서, 끝에서 돈다), `session.other`(바로 전 세션). 창은 화면 묶음 porchr-code의 `pickers`가 그린다 (없으면 그 키는 등록한 플러그인이 없다고 알린다). 코드: `src/sessions.rs`(세션 목록)
- **세션 트리:** 화면 묶음 porchr-code의 `tree` 플러그인이 그린다 (줄·보기 범위·동작·키와 옵션 `tree_width`·`tree_open`·`tree_scope`는 porchr-code 안내서). porchr-ui 내장 키맵은 Ctrl+T와 트리 안 키(↑ ↓ Home End ← → PgUp PgDn H M Enter Del)를 그 동작(`tree.*`)에 묶는다: 플러그인이 없으면 그 키는 알리기만 한다. 배치 함수는 트리 폭을 `require("porchr_code.tree").width(화면 폭)`으로 묻는다
- **이름:** 세션 이름과 그 출처(`titleSource`: 에이전트 제목, 사용자)는 코어가 가진다. 에이전트 제목은 첫 질문을 보내면 claude가 짓는 세션 제목이다 (답이 없으면 그 턴 끝이나 다음 질문 때 다시, 제목 없음(`null`)이면 다음 질문의 글로 다시, 합쳐 3번까지. 코어 안내서의 `generate_session_title`). 제목이 없는 세션은 id를 보이고, 첫 질문은 이름이 되지 않는다. `session.rename`·`tree.rename`은 지금 이름이 든 한 줄 창을 열고, Enter로 바꾼다(RPC `session.rename`, claude에도 알린다). 비우고 Enter면 자동 이름으로 되돌린다. 사용자가 정한 이름이 늘 이긴다. `session.info`는 지금 세션의 이름과 출처, porchr 세션 id, 에이전트(claude) 세션 id, 폴더, main·sub, 세션의 출처(이어받은 Claude 세션·fork로 이어받은 Claude 세션·fork한 앞 세션·fork해 간 세션, 있으면 `<id> (<이름>)`), 흐름 단계, 만든 때, 상태, 모델·effort, 권한 모드, 로그인, 세션 폴더를 보인다. 거르기 줄이 없는 창이라 `j` `k` `gg` `G`로 움직이고 `q`·Esc로 닫는다 (글자는 거르지 않는다). `Enter` 그 줄의 값 복사, `y` 세션 id 복사, `r` 이름 바꾸기. `session.yank`는 지금 세션 id 복사. 이름 바꾸기 창은 화면 묶음 porchr-code의 `pickers`가 그리고 이름은 엔진 동작 `session.title.set{id, title?}`로 바꾼다
- **지우기:** 확인 창(`y`·Enter 예, `n`·Esc·`q` 아니오, 한글 ㅛ·ㅜ도) 뒤에 코어 `session.delete`가 에이전트를 멈추고 기록을 상태 폴더의 `trash/<id>/`로 옮긴다. sub가 딸린 main이면 갈래가 둘이다: `y`·Enter는 sub도 같이 지우고, `m`(ㅡ)은 main만 지우고 sub를 main으로 올린다 (창에 딸린 sub 수가 보인다). 도는 턴은 먼저 멈춘다. 보던 세션이 지워지면(다른 UI나 `porchr rm`이 지워도) 이 탭 목록에서 가장 최근에 본 세션(그다음 목록의 다른 세션)으로 가고, 없으면 welcome (새 세션을 만들지 않는다)
- **휴지통:** 동작 `trash.view` (porchr-nvim `<leader>ft`, porchr-code의 normal 조작 `Ctrl+X z`, 내장 키 없음. 창은 porchr-code의 `pickers`)가 지운 세션을 크기와 함께 보이고, 되살리고, 하나나 모두를 영구히 지운다 (늘 확인 창을 거친다). `porchr trash`처럼 코어의 `trash.list`·`trash.restore`·`trash.empty`를 쓴다. porchr의 기록만 지운다: 에이전트 CLI 자신의 대화 기록은 그대로다. 코드: `src/trash_api.rs`
- **`/clear`:** Claude가 새 대화를 열고 코어가 같은 폴더의 새 세션으로 가른다. porchr-ui는 보던 세션에서 새 세션으로 옮겨 가고(쓰던 글도 같이) 알림으로 알린다. 앞 세션 끝과 새 세션 맨 위에 서로를 가리키는 줄이 있다 (`── /clear: 새 대화는 세션 5cc15978에서 이어진다 (Enter) ──`). 그 줄에서 Enter로 그 세션에 가고, 복사하면 그 세션 id. 트리에는 같은 폴더에 세션이 하나 더 생긴다. `session.other`로 돌아간다
- **porchr가 맡는 슬래시 명령:** 화면 묶음이 슬래시 명령과 그 porchr 동작의 표를 porchr-ui에 알린다 (`porchr.slash.register`. porchr-code의 표: `/model`·`/effort`·`/plan`·`/login`·`/status`·`/resume`·`/branch`·`/tasks`·`/help`·`/exit`, 목록은 그 안내서). 입력창에서 보낸 글이 그 명령이면 Claude에 보내지 않는다: 입력창을 비우고 그 동작을 부른다 (턴 중에도). 슬래시 메뉴에는 `(porchr)`로 보이고 같은 이름의 Claude 명령은 가린다. 다른 명령은 그대로 Claude에 간다 (Claude Code가 `-p`에서 받지 않는 명령이면 Claude Code의 `Unknown command` 글이 그대로 보인다)
- **`/model`·`/effort`:** Claude에 보내지 않고 화면 묶음의 모델·effort·권한 모드 창을 연다 (턴 중에도, `/model sonnet`처럼 값을 붙이면 그 모델에 커서를 두고). 창에서 정한 것은 코어가 그 세션의 agent spec으로 기억하고 Claude에 보낸다: 쉬고 있으면 바로, 턴이 도는 중이면 그 턴이 끝난 뒤 다음 질문보다 먼저 (한 턴이 한 모델로 돌게), Claude가 떠 있지 않으면 다음에 띄울 때 `--model`·`--effort`로. 대화 창에는 도구 블록처럼 접힌 한 줄 `▸ spec: 모델 → Sonnet 5.5 · effort high (사용자, 턴 끝에 보냄)`이 남고 (모델은 그 CLI가 알린 표시 이름), 결과가 그 줄에 붙는다 (Claude가 거절하면 앞 값으로 돌아갔다는 것과 Claude의 글, Claude의 답이 없으면 값이 남아 다음에 띄울 때 넘긴다는 것, 받아들였지만 다르게 알리면 알린 값: 주의 색). 모델을 바꾸면 Claude Code가 낸 `/model` 기록 줄은 그 블록 안에 들어가 펴면 그대로 보인다 (Enter·za. 기록은 그대로: 보이는 곳만 다르다). 머리줄은 spec 값과, 다르게 알린 값·턴 끝에 바뀜을 같이 보인다. 설정 파일 `[[defaults]]`(폴더별·세션 종류별: main·sub·흐름 단계)와 `[claude] default_model`·`default_effort`가 새 세션의 처음 값이고, `[[pinned]]`는 창 맨 위에 보이는 이름 붙인 spec이다 (코어 안내서의 설정)

### 세션 찾기

- 세션을 넘어 코어 색인(`search.query`)에서 찾는 가운데 창. 위에 입력 줄(`찾기 › `), 아래 결과 줄 `시각  세션 이름  종류  …앞뒤 글…` (최신 순, 찾은 말을 칠한다, 서브에이전트 안쪽은 `↳`). 좁으면 시각부터 뺀다. 앞뒤 글은 코어가 자른 요약이다 ([porchr가 출력에서 손대는 몇 안 되는 곳](https://github.com/porchr/porchr/blob/main/docs/guide.ko.md#porchr가-claude-출력에서-손대는-것)의 하나. 글 전부는 Enter로 그 메시지에 가서 본다)
- 찾는 법은 코어와 같다: 글자 그대로(낱말 가운데도), 대소문자는 가리지 않는다, 띄어 쓴 말은 모두 든 것, `"…"`는 한 말. 치고 0.15초 멈추면 찾는다. 도는 턴의 글은 그 턴이 끝나야 찾힌다 (지금 세션은 `/`로)
- 창은 화면 묶음 porchr-code의 `pickers`가 그린다 (창 안 키는 그 안내서). ↑↓·Ctrl+N/P 옮기기, Ctrl+D·Ctrl+U 목록 반 화면 (고르기·목록 창 모두 같다: 이 창, 세션 고르기, 폴더 고르기, 이어받기, 그리고 porchr-code `pickers`의 키맵·테마·지난 알림·흐름 보기·세션 정보·구독 사용량. 세션 정보·구독 사용량 창만 거르기 줄이 없고 `j` `k` `gg` `G`·`q`), Enter 가기, Esc 닫기, Ctrl+T 이 폴더 아래만 ↔ 모든 세션 (창 제목에 범위, 처음은 모든 세션), Ctrl+W 낱말 지우기, Ctrl+C 다 지우기. 닫아도 말·결과·커서가 남는다 (다시 열면 그대로, 다시 묻지 않는다. 보는 세션이 바뀌면 창은 닫히고 말은 남는다). porchr-ui는 찾기(`porchr.fetch("search")`)와 고른 결과로 가기(`search.go{hit}`)를 내놓는다
- **Enter:** 그 세션으로 바꾸고(다르면 그 기록을 받은 뒤) 그 메시지 블록에서 찾은 말 위에 커서를 둔다. 펴야 보이면 펴고, 서브에이전트 안쪽이면 부모 Agent 블록을 전부 편다. 같은 말이 블록에 여럿이면 결과의 앞뒤 글이 맞는 곳. 찾은 말(결과 줄의 첫 칠한 곳)이 `/` 찾는 글이 되어 `n` `N`으로 이어 찾는다. 뛰기 전 자리는 마크 `'` (마크는 세션마다다. 다른 세션에서 왔으면 `session.other`로 돌아간다)
- **세션 id로:** 말이 세션 id의 앞 4글자 이상(또는 전체 id, 빈칸 없는 한 말, 대소문자 무시)이면 그 세션 줄(`시각  세션 이름  세션  id  폴더`, 시각은 마지막 활동)을 결과 맨 위에 둔다. `porchr ui <id 앞자리>`와 같은 규칙이고, 겹치면 모두(최근에 움직인 것이 위). Enter로 그 세션으로 (지금 세션이면 창만 닫는다). Ctrl+T 범위를 따른다. porchr-ui가 가진 세션 목록에서 맞추니 치는 대로 바로 보이고, 기록 찾기도 같이 한다 (id를 적은 메시지가 아래에)
- 동작: `search.sessions`(연다, 화면 플러그인), `search.sessions_word`(대화 창·입력창의 커서 낱말, visual이면 고른 글로 연다. 빈칸이 든 고른 글은 `"…"`로 묶는다: porchr-ui가 말을 만들어 화면 플러그인의 `search.sessions{ text }`를 부른다)
- `porchr ui <id> --seq <n>`은 그 메시지 블록에서 연다. `porchr search`의 `id:seq`와 짝이다. 코드: `src/search_api.rs`(화면 플러그인이 읽는 것), `src/search_all.rs`(갈 곳 고르기), `src/jump.rs`(`goto_hit`)

### 캔버스

- **캔버스**는 사용자가 대화에서 시켰을 때(또는 코어 설정 `[canvas] keep`에 적은 것) 에이전트가 쓰는 Markdown 파일이다: 세션 main 폴더의 `.porchr/canvas/<이름>.md` (sub의 main 폴더는 그 main 세션의 폴더, 하위 폴더로 나눠도 된다). 같은 폴더의 세션이 같이 본다. 에이전트는 Claude Code 자기 Write·Edit로 사용자 권한 모드대로 쓰고, 코어가 porchr-ui에 알린다 (`canvas.written`). 자리와 설정 `[canvas]`는 코어 안내서
- **캔버스만 연다:** canvas buffer는 porchr가 아는 세션(어느 프로젝트의 것이든)의 main 폴더 `.porchr/canvas/` 아래 `.md`만 연다. 그 밖의 파일은 porchr의 관심사 밖이라 buffer로 읽지도 않는다: `canvas.open`·`gf`·`<C-w>f`·`<C-w>gf`·canvas 고르기 창은 알리기만 하고, 플러그인이 부른 `canvas.open`은 오류를 돌려준다. 경로는 실제 경로로 맞댄다: symlink로 들어간 캔버스 폴더는 캔버스, 캔버스 폴더 안에서 밖을 가리키는 링크는 아니다
- **읽기 전용 보기:** canvas buffer는 파일을 보이기만 한다 (바뀌면 다시 그린다). 편집과 에이전트에 닿는 기능은 없다. 고치려면 편집기로 연다
- **에이전트가 캔버스를 쓰면** (지금 탭에 보이는 세션에서) `porchr.opt.canvas_open`대로: `"notify"`(기본)는 알리기만 (그 캔버스를 여는 키와 같이: `canvas.open_last`, porchr-nvim `<leader>fc`, normal 조작 Ctrl+X E), `"split"`은 지금 window를 `porchr.opt.canvas_split` 쪽(`"right"` 기본·`"left"`·`"below"`·`"above"`)에 나눠서 (그 window가 porchr가 넣은 캔버스를 보이는 동안 다음 캔버스도 그 window에), `"window"`는 나누지 않고 지금 window에, `"tab"`은 맨 끝 새 탭에 두고 알린다 (그 탭으로 가지는 않는다). 지금 탭에 이미 보이는 캔버스면 다시 그리기만 한다. 포커스는 치던 곳 그대로다
- **에이전트에게 열어 달라고 하기** ([porchr#53](https://github.com/porchr/porchr/issues/53)): "캔버스를 오른쪽에 띄워 줘", "그 sub 세션을 새 탭에 열어 줘". 에이전트가 MCP 도구 `ui_open`으로 캔버스나 세션을 그 세션의 window 옆(오른쪽·아래·왼쪽·위)·맨 끝 새 탭·다른 window에 열고, `ui_view`로 탭과 window를 읽는다. 지금 탭에 그 세션이 보이는 porchr-ui만 따른다. 포커스·지금 탭·지금 window·입력창이 보내는 세션은 그대로이고 (그래서 지금 탭에 대화가 하나도 보이지 않으면 다른 세션을 옆에 열지 않는다: 새 탭에만), 이미 열려 있으면 다시 열지 않는다. 새 탭에 열면 알린다. 닫는 도구는 없다. `canvas_open`과 상관없이 연다. 끄기는 코어 설정 `[ui_tools] enabled = false`. 코드: `src/agentui.rs`
- **손으로 열기:** canvas 고르기 창(porchr-code `canvas.pick`: porchr-nvim `<leader>ff`, normal 조작 Ctrl+X e)은 지금 세션 main 폴더의 캔버스를 보인다. 대화의 캔버스 경로·캔버스 안 상대 링크에서 `gf`. 코드: `src/canvas.rs`
- **대화를 보며 쓰기:** 대화 창이 맨 아래가 아닌 곳을 보이고 있었으면(플러그인의 `porchr.transcript.jump`·`peek` 뒤, 대화 창에서 위로 간 뒤) 입력창으로 가도 그 자리를 지킨다 (nvim 창처럼). `peek`로 미리 본 블록은 입력창에서도 막대(▌)가 남고, 대화 창에 들어가면 커서가 그 블록으로 간다. 보내면 다시 맨 아래(새 답)를 따라간다

### 보낸 글 불러오기

- 엔진 동작 `input.history_prev`·`input.history_next`(porchr-nvim 입력창 Ctrl+P/N, normal 조작은 첫 줄 ↑·마지막 줄 ↓): 코어의 보낸 글 목록(`prompt_history.list`: 사용자가 보내 코어가 받은 글 그대로, 이 세션 다음 같은 폴더의 다른 세션, 새 것부터 100개)을 하나씩 입력창에 불러온다. 처음 앞 글로 갈 때 쓰던 글과 커서를 따로 두고, 가장 새 글을 지나면 그 글로 돌아온다 (보내지 않은 글은 기록에 들지 않는다). 불러온 글을 고친 것은 보내거나 쓰던 글로 돌아올 때까지 그 자리에 남고, 기록은 바뀌지 않는다. 그림을 붙여 보낸 글은 그 그림(코어가 세션 폴더 `images/`에 둔 파일)을 같은 번호로 다시 붙인다: 파일을 읽지 못하면 알리고 자리 글만 남는다 (보내도 그 그림은 가지 않는다). 불러온 글로는 자동완성 메뉴가 뜨지 않는다
- 보낸 글 찾기 창은 화면 묶음 porchr-code의 `pickers`가 그린다 (`search.history`, 창 안 Ctrl+T로 범위). porchr-ui는 목록 읽기(`porchr.fetch("prompt_history")`, 항목의 `images`는 붙여 보낸 그림)와 고른 글 넣기(`input.set{text, images}`: 보내지 않는다. 글과 그림을 보낸 번호 그대로 통째로 바꾸고, 실행 취소 한 번이면 쓰던 글과 그 그림이 같이 돌아온다. `images`가 없으면 붙인 그림은 그대로 글만)를 내놓는다. 코드: `src/prompt_history.rs`

### 멈춘 턴의 글을 입력창으로

- Claude Code 터미널처럼, 빈 입력창에서 턴을 멈췄고(`agent.cancel`) 에이전트가 아직 글·도구 호출을 내지 않았으면(생각만 나왔어도) 그 턴이 대화 창에서 빠지고 보낸 글이 입력창에 돌아온다 (보내지 않는다). 코어가 에이전트의 대화를 그 글 앞으로 되감은 뒤라 에이전트는 그 글을 모른다: 고쳐서 다시 보내면 된다
- 그 밖에는 지금 그대로 (글이 나온 뒤, 입력창에 글이 있을 때, 다른 세션이 보낸 글·자동 이어 가기로 연 턴, 쌓인 글이 있을 때, 에이전트가 되감지 못할 때): 대화에 사용자 글과 멈춤 줄이 남고 에이전트는 그 글을 안다
- 멈춘 그 UI에만 넣는다 (다른 UI와 세션을 다시 열 때는 대화 창에서만 뺀다). 되감은 사이 입력창에 글을 썼으면 넣지 않고 알린다: 그 글은 보낸 글 목록(앞 보낸 글)에 있다. 이벤트·원본 기록에는 다 남는다 (`porchr events <세션>`의 `turn_rewound`). 코드: `src/rewind.rs`

### 자동완성

- `/`에서 슬래시 명령 창이 열린다 (코어가 낸 목록: 설명·인자 힌트·별칭, 첫 줄을 미리 고른다, 설명 창). 글 가운데의 `/`는 스킬만. 명령을 고르면 `/이름 `까지 넣고 인자 힌트를 흐리게 보인다 (보내지 않는다). 세션의 첫 질문 전에는 코어가 그 에이전트·폴더마다 기억한 목록이다
- `@`(글 맨 앞이나 빈칸 뒤)에서 파일 경로 창이 열린다. 후보는 코어에 묻는다 (`session.file_suggestions`, 15개까지): 늘 세션 폴더를 기준으로 `.gitignore`를 따라 찾고, `../`·`/`·`~/`로 시작하면 그 폴더를 한 단계씩 보인다. 쓰기를 잠깐 멈추면 묻고, 답이 오기 전에는 앞 답을 친 글로 걸러 보인다. 첫 줄을 미리 고른다. 목록에는 보일 글(세션 폴더 기준이거나 물은 모양 그대로 `../x/`·`~/x/`)이 보이고, 고르면 코어가 준 경로를 `@경로 `까지 넣는다 (보내지 않는다. 파일 내용은 Claude Code가 펼친다). Claude Code는 상대 `@경로`를 에이전트 셸이 마지막으로 `cd`한 폴더 기준으로 풀어서, 넣는 경로는 셸이 세션 폴더에 있고 턴이 돌지 않을 때만 상대 경로고 셸이 다른 폴더거나 턴이 도는 중이면 절대 경로다. 폴더는 `@폴더/`까지 넣고 그 안을 다시 묻는다. 빈칸이 든 경로는 `@"경로"`. 창 제목의 폴더(예: `@ · ./docs`)는 옛 코어가 Claude Code의 후보를 그대로 낼 때만 (그 후보는 셸 폴더 기준이다)
- 낱말(입력창 > 이 세션에서 보낸 글 > 대화): 첫 후보의 남은 글자를 흐리게 보인다. 빈 입력창에는 Claude가 추천한 다음 질문(`prompt_suggestion`)을 흐리게 보인다. `completion.accept_ghost`(porchr-nvim·내장 `Tab`)로 받는다. 낱말 창은 손으로 열 때만 뜬다. 다음 질문 추천은 기본으로 켜져 있고, 설정 파일의 `[claude] prompt_suggestions = false`로 끈다
- 엔진은 `src/complete.rs`, 키는 플러그인이 묶는다 (`completion.*`, `{ win = "completion" }`. [플러그인 API 설명](plugin-api.ko.md)). 동작은 blink.cmp를 따른다
- **메뉴와 설명 창은 화면 묶음이 그린다** (porchr-code의 `pickers`): 무엇을 보이고 커서가 어디인지는 porchr-ui가 정하고(`porchr.completion()`, `on_ui("completion")`) 플러그인이 `porchr.completion.claim(rev, win)`으로 메뉴를 맡는다. 없으면(또는 지금 메뉴를 보이지 않는 동안) porchr-ui가 최소판 메뉴를 그린다: 같은 줄·자리, 색 없이 (고른 줄 뒤집기, 맞은 글자 굵게, 힌트 흐리게), 설명 창 없이

### 처음 실행 창

- 켤 때 코어(`setup.get`)가 답도 설정 파일 값도 없다고 하면 가운데에 뜬다. 새 세션을 어떤 권한 모드로 띄울지 manual → auto → bypass에서 고른다 (bypass 아래에 Claude Code 경고 원문). porchr는 답을 Claude Code에 `--permission-mode`로 넘기고 Claude Code 설정 파일은 고치지 않는다. 다른 에이전트면 그 에이전트의 경고와 porchr가 모드를 거는 길을 보인다
- 처음에는 고른 줄이 없다 (추천 표시 없음): ↑↓·Ctrl+N/P·1~3으로 고른 뒤 Enter. Esc는 아무것도 기억하지 않고 닫는다 (답도 설정 파일 값도 없으면 다음에 켤 때 다시 묻는다. 그동안은 Claude Code 자기 설정. 있으면 그대로다). 창의 안내 줄이 Esc가 하는 일을 보인다. 창이 모든 키를 먼저 받는다
- 답은 코어가 상태 폴더에 둔다 (`setup.set`). 켤 때 만든 세션도 첫 질문 때 답을 쓴다. 다른 곳에서 답하면 켤 때 뜬 창은 닫힌다
- 다시 열기: 동작 `setup.permission` (porchr-nvim `<leader>ap`, 내장 키 없음, 셸에서는 `porchr setup`). 지금 답에 `(지금)`, 설정 파일 값이 있으면 맨 위에 그것이 이긴다고 보인다
- **조작 고르기:** 처음 실행(권한 모드 답도 설정 파일 값도 없다)이고 `--plugin`도 `[ui] plugins`도 없고 깔린 조작 플러그인이 둘 이상이면, 같은 창이 먼저 어떤 조작 플러그인을 쓸지 묻는다: 깔린 것(porchr-nvim, porchr-code의 normal 조작 `porchr-code.keymap`)이 이름 차례로, 그 매니페스트의 설명과 같이, 처음엔 고른 줄 없이. 고르면 답을 상태 폴더에 두고(`setup.keymap.set`, 설정 파일은 고치지 않는다) 그 플러그인으로 다시 읽은 뒤(`porchr.reload()`와 같다) 권한 모드를 묻는다. Esc는 아무것도 기억하지 않고 이번에는 건너뛰어 권한 모드로 간다 (조작은 지금 읽은 것 그대로. 조작은 처음 실행에만 묻기 때문에 권한 모드에 답하면 다음에 켤 때 다시 묻지 않는다). 다시 열기: 동작 `setup.keymap` (porchr-nvim `<leader>ak`, normal 조작 `Ctrl+X k`, 내장 키 없음, 셸에서는 `porchr setup --keymap <이름>`), 거기서 고르면 바로 다시 읽고, Esc는 바꾸지 않고 닫는다. `--plugin`·`[ui] plugins`를 적었으면 그것이 이긴다: 창이 그렇다고 알리고 답만 남긴다. 키와 가드는 권한 모드와 같다
- **창은 화면 묶음이 그리고 답은 porchr-ui가 지킨다** (porchr-code의 `pickers`): 창을 여는 것과 답을 남기는 것은 porchr-ui, 그리기와 키는 플러그인 (`porchr.setup.get()`·`claim`·`answer`·`close`). 지금 창을 맡아 다 보이는 플러그인 창이 없으면 porchr-ui가 최소판(같은 글·키, 색 없이)을 띄운다: 화면 플러그인이 없어도 권한 모드를 고를 수 있다. 답은 지난 그림에 다 보인 창에만, 사용자가 누른 키로만 받는다. **창이 받지 않는 키(치던 글) 뒤의 첫 Enter는 답이 아니다** (숫자는 고르기만 하고 이것을 풀지 않는다: `… 3⏎`를 치던 중이면 bypass를 고른 채 Enter가 막힌다. ↑↓로 고르면 풀린다). 플러그인·타이머가 연 창(사용자 키도 켤 때도 아니다)과 조작을 고른 뒤 이어 여는 권한 모드 쪽은 답 창처럼 보인 뒤 0.3초도 답을 받지 않는다. 창이 다 보이기 전·그 잠깐 안의 키(Esc 밖)는 창에 가지도 않는다 (보지 못한 숫자가 고른 줄을 옮기지 않게). 창이 떠 있는 동안 마우스는 받지 않는다. 코드: `src/setup.rs`(최소판의 키)·`src/setup_api.rs`, 최소판 그리기는 `src/view.rs`의 `draw_setup`

### 구독 사용량

- 동작 `usage.view` (porchr-nvim `<leader>au`, 내장 키 없음, 창은 화면 묶음 porchr-code의 `pickers`): 에이전트마다 코어가 모은 가장 최근 구독 사용량을 떠 있는 창에 보인다 (열 때 코어에 다시 묻는다: 동작 `usage.refresh`). Claude Code는 5시간·7일 창(과 계정에 따라 다른 창)마다 쓴 비율 · 풀릴 때까지 남은 시간과 풀리는 시각 · 상태, 추가 사용량(상태와 못 쓰는 까닭), 받은 때, 알린 세션. 창 이름·상태 글은 Claude Code가 준 그대로다. 떠 있는 동안 새 값이 오면 다시 그린다. 거르기 줄이 없고 `j` `k` `gg` `G`로 움직인다. `q`·Esc·Enter로 닫는다
- 출처는 Claude Code가 API 응답의 한도 값이 바뀌었을 때(1% 단위) 내는 `rate_limit_event`(응답마다가 아니다)와, UI가 세션을 구독하거나 사용량을 물을 때(`usage.get`) 코어가 떠 있는 claude에 보내는 Claude Code의 `get_usage` 제어 요청이다 (그것 때문에 claude를 띄우지는 않는다). 그래서 어느 세션의 claude도 돈 적이 없으면 비어 있다. porchr가 회사 API를 따로 부르지 않는다
- 코어가 다시 떠도 남는다 (코어 state 폴더의 `usage.json`). 옛 코어(`usage.get`이 없다)면 지금 세션의 값만 보인다
- **사용량 한도 자동 이어 가기:** 코어가 사용량 한도로 멈춘 턴을 한도가 풀리면 이어 갈 때(코어의 `auto_continue`) 대화에 한 줄씩 (기다리는 줄은 주의 색, 이어 간 줄은 알림 색, 끝난 줄은 흐리게): 기다리는 동안 `⏸ 사용량 한도 · 15:40에 풀림 · 15:41에 자동으로 이어 간다 (1/3) · <leader>ac 취소`(취소 키는 턴 멈추기 키, 아직 기다리는 줄에만), 이어 가면 `▶ 사용량 한도가 풀렸다 · 자동으로 이어 간다 (1/3)`(그 턴의 처음이라 `[[`가 친다), 그만두면 `■ 자동으로 이어 가지 않는다: 까닭`. porchr가 보낸 글은 사용자 글처럼 그리지 않는다 (`porchr events <세션>`, 이어 간 줄의 블록 원문 `Y`)

### 세션 안에서 권한 모드 바꾸기

- 동작 `permission_mode.next` (porchr-nvim 입력창 `Shift+Tab`, NORMAL·INSERT, 내장 키 없음): 지금 세션의 권한 모드를 Claude Code 터미널의 Shift+Tab과 같은 차례로 다음 것으로 바꾼다: manual(Claude Code의 `default`) → acceptEdits → plan → bypassPermissions(그렇게 띄운 세션만) → auto(계정에서 켜졌을 때만) → manual. Claude Code가 거절한 모드는 건너뛴다 (건너뛴 것은 기록에). 바뀐 모드는 알림과 머리줄에. claude가 아직 안 떴으면 코어가 띄운 뒤 바꾼다 (RPC `session.permission_mode.set`)
- 새 세션을 어떤 모드로 띄울지는 위의 처음 실행 창이다. 세션 안에서 바꾼 모드는 이어가기로 claude를 다시 띄워도 남는다 (코어가 claude가 마지막으로 알린 모드를 넘긴다: Claude Code의 `--resume`과 같다). 새 대화는 그 세션에 정한 모드로 뜬다. sub는 만들 때 main의 지금 모드를 이어받는다 (main에서 첫 질문 전에 바꾼 모드도. 계획 모드는 빼고 main에 정한 모드: 계획 모드 sub는 일을 하지 못한다)

### 폴더 골라 새 세션

- 동작 `session.new_folder`. `session.new`(내장 Ctrl+N)는 지금 세션의 폴더에, `tree.new`는 커서 폴더에 바로 만들고, 이 창은 다른 폴더를 고른다. 가운데 창, 위에 입력 줄(`폴더 › `), 아래 폴더 줄 `~/경로  세션 n개` (지금 세션의 폴더는 `지금 세션 폴더`)
- 처음: 세션을 연 적이 있는 폴더가 최근에 움직인 순 (있는 폴더만). 치면 거른다 (대소문자 무시)
- `/` `~` `.`로 시작하면 경로다. 끝이 `/`이거나 끝 조각이 `~` `.` `..`이면 그 폴더 자신(맨 위)과 그 아래 폴더, 아니면 끝 조각으로 시작하는 폴더 (이름순, 200개까지, 같은 이름이 맨 위). 이름은 NFC로 맞춘다 (Finder가 만든 NFD 한글 폴더도 맞는다). 친 경로를 OS가 폴더로 열면(대소문자를 가리지 않는 볼륨 등) 이름이 맞지 않아도 맨 위에. 숨은 폴더는 이름을 `.`으로 쳤을 때만. 상대 경로(`.` `..` `./…`)는 지금 세션의 폴더에서, `~`는 집 폴더 (`~사용자`·빈 `HOME`이면 풀지 않는다)
- 창 안 (창은 화면 묶음 porchr-code의 `pickers`): ↑↓·Ctrl+N/P 옮기기, Ctrl+D·Ctrl+U 목록 반 화면. Tab은 셸처럼 경로를 채운다: 겹치는 앞부분까지, 하나뿐이면 그 폴더 + `/`, 더 채울 것이 없으면 커서 줄의 폴더 + `/`로 들어간다 (친 모양 `../`를 지킨다). Enter는 커서 줄의 폴더에 새 세션 (실제 경로로 푼다), Esc 닫기, Ctrl+W·Ctrl+C 지우기. 붙여 넣은 글은 한 줄로 (끝 줄바꿈은 뺀다)
- **없는 폴더는 만들지 않는다:** 알리고 창은 남는다. 폴더를 읽는 것은 친 글이 바뀔 때뿐이다
- 내장 키맵에는 묶지 않는다 (`porchr ui --cwd <폴더>`가 같은 일을 한다). 창은 화면 플러그인 동작이라 `pickers`가 없으면 그 키는 등록한 플러그인이 없다고 알린다. 폴더는 porchr-ui가 읽어 준다 (`porchr.fs`, 읽기만: `src/fs_api.rs`)

### 에이전트 세션 이어받기·fork

porchr 밖(터미널)에서 만든 Claude Code 세션이나, 지운 porchr 세션의 대화를 새 porchr 세션으로 잇는다. 한 에이전트 세션은 porchr 세션 하나에만 붙고(휴지통의 세션은 세지 않는다), 다른 곳에서 열려 있는 대화는 같이 잇지 않는다 (두 프로세스가 같은 기록에 덧붙여 대화가 섞인다). 무엇을 읽는지는 porchr 안내서 "porchr가 읽는 Claude Code 파일"

- **이어받기 창** (동작 `session.adopt`, 내장 키 없음, porchr-nvim `<leader>fa`): 연 때 코어에 그 CLI 기록의 세션 목록을 묻는다 (RPC `agent_session.list`). 고친 때가 늦은 것부터, **지금 세션의 폴더와 그 아래에서 시작한 것이 먼저**, 그 뒤 다른 폴더. 줄마다 이름(그 CLI가 보이는 이름, 없으면 첫 글) · 폴더(`.`·`./아래`·`~/경로`) · 고친 때, 그 대화를 가진 porchr 세션이 있으면 `porchr <이름>`(지우는 중이면 그렇게), porchr 밖에서 열려 있으면 `열림 pid …`. 목록 아래에 커서 줄 자세히(id·브랜치, 폴더·만든 때·고친 때, 첫 글, Enter가 할 일)
- 목록에는 porchr가 만든 세션도 있다 (Claude Code 터미널의 `claude --resume` 고르는 창에는 보이지 않는 것: 지운 porchr 세션의 대화를 다시 붙이는 길)
- 창 안 (창은 화면 묶음 porchr-code의 `pickers`, 없으면 그 키는 등록한 플러그인이 없다고 알린다): 치면 거른다(이름·첫 글·폴더·브랜치·id·가진 porchr 세션 이름), ↑↓·Ctrl+N/P·Ctrl+D/U, Esc 닫기, 붙여 넣은 글은 한 줄로. **Enter:** 그 대화를 가진 porchr 세션이 있으면 그 세션으로 (이어받지 않는다), 아니면 새 porchr 세션으로 이어받는다 (`session.adopt`). **맞는 줄이 없으면 친 글을 세션 id·이름으로** 이어받는다: 목록은 기록을 읽기만 해서 빠질 수 있고, 늘 되는 길은 id·이름이다 (Claude Code `/status`에 둘 다 보인다). 기록을 읽지 못하면 목록은 비고, 친 id는 지금 세션의 폴더를 그 세션의 시작 폴더로 같이 준다
- 이어받기는 코어가 claude를 띄워 앞 대화를 받을 때까지 걸린다 (보통 1초 안, 30초까지): 그동안 창 아래 `이어받는 중: …`, Enter는 받지 않는다. 이어받았으면 그 세션으로 간다 (그 사이 창을 닫았거나 다른 것을 이어받으려 했으면 화면은 그대로 두고 알리기만 한다). 맨 위에 `이어받음: Claude Code 세션 <이름> (<id 8자>) · <폴더>` 줄(이름이 없으면 id만)과 **앞 대화 블록** `▸ Claude Code가 내보낸 앞 대화 · 마지막 압축 뒤 · N줄` (처음에 접힘, `block.toggle`로 펴면 그 CLI가 내보낸 글 그대로: Claude Code `/export`와 같은 글이고, 마지막 압축 뒤의 대화만, 도구는 접힌 한 줄, 생각은 빠진다). 이름은 그 CLI의 이름, 권한 모드는 새 세션처럼 정한다
- **충돌 창** (`porchr 밖에서 열려 있다`): 이어받으려는 대화를 porchr 밖의 프로세스가 열고 있으면 그 프로세스(pid·종류·폴더)를 보이고 고르게 한다. `y`·Enter 그 프로세스를 닫은 뒤 다시 (porchr는 남의 프로세스를 끄지 않는다: 터미널에서 닫고 누른다), `f` fork (원래 세션은 그대로 두고 그 대화를 이어받은 새 대화로, 맨 위 줄은 `fork로 이어받음`), `n`·Esc 그만 (아무것도 만들지 않았다). 한글 ㅛ·ㄹ·ㅜ도 된다
- **이어 가기·보내기가 막히면:** 어느 세션이든(이어받은 세션만이 아니다) 질문을 보냈는데 그 대화가 porchr 밖에서 열려 있으면 코어 글 그대로의 같은 충돌 창이 뜬다 (그 세션의 porchr claude가 떠 있어도: Claude Code는 터미널에서 같은 대화를 다시 열어도 막지 않아서 코어가 보낼 때마다 본다): `y`·Enter 닫은 뒤 다시 보내기, `f` 이 세션을 fork해서 그 글을 새 세션에 보내기, `n`·Esc 그만 (글은 입력창에 남는다). 그 세션의 porchr claude가 떠 있는 동안 바깥에서 턴을 더했으면 코어가 보내기 전에 그 claude를 다시 띄워 바깥 턴까지 잇는다 (따로 할 것은 없다). 다만 그 claude가 백그라운드 작업을 돌리는 동안은 보내기가 코어 글로 실패하고(글은 입력창에 남는다) `porchr close <세션>`으로 끝낸 뒤 다시 보내면 된다. 그 CLI가 오래된 기록을 지워 이어 갈 대화가 없거나(Claude Code `cleanupPeriodDays`, 기본 30일) 다른 porchr 세션이 그 대화를 가졌으면 코어 글 그대로 알린다 (세션에도 같은 오류 블록)
- **에이전트 프로세스 닫기** (동작 `session.close_agent`는 지금 세션, `{ id }`면 그 세션, 내장 키 없음, porchr-nvim `<leader>bx`·트리 `x`, normal 조작 `Ctrl+X Q`): 그 세션의 에이전트 프로세스만 닫는다 (CLI `porchr close`와 같다). 대화 기록은 남고 다음 글을 보내면 다시 띄운다. 턴이 도는 중이거나 백그라운드 작업(백그라운드 명령·하위 에이전트)이 남았으면 확인 창으로 묻는다 (닫으면 그것도 같이 끝난다), 쉬고 있으면 바로 닫는다, 끝남이면 알리기만. 스스로 닫아 끝난 턴은 턴 끝 알림이 없다
- **세션 fork** (동작 `session.fork`는 지금 세션, 트리 `tree.fork`는 커서 세션, 내장 키 없음, porchr-nvim `<leader>bf`·트리 `c`): 같은 폴더에 새 porchr 세션을 만들고 그리로 간다. 그 대화는 첫 질문 때 앞 세션의 대화를 이어받은 새 대화로 뜨고 (Claude: `--resume <앞> --fork-session --session-id <새 세션 id>`), 앞 세션은 그대로 쓸 수 있다. 새 세션 맨 위에 `fork: 세션 <앞>에서 fork했다 (Enter)`, 앞 세션 끝에 `fork: 세션 <새>로 fork했다 (Enter)`. 이름·권한 모드는 앞 세션의 것 (제목은 첫 질문 때 다시 물어서, 새 대화의 제목이 오면 앞 세션에 사용자가 붙인 이름도 그것으로 바뀐다). 쓰던 입력창 글은 앞 세션에 남는다 (`/clear`로 옮겨 갈 때와 다르다: 앞 세션을 그대로 쓰기 때문이다). 턴 도중이거나 아직 대화가 없으면 하지 않고 알린다
- 세션 정보 창(`session.info`)에 `fork한 앞 세션` 줄, 앞 세션에는 `fork해 간 세션` 줄 (`<id> (<이름>)`, 코어의 `forkedFrom`·`forkedTo`)
- **출처 표시** (porchr#10): 이어받은 세션은 이름 앞에 `⤷`, fork한 세션(세션 fork, fork로 이어받기)은 `⑂` (트리·머리줄·세션 고르기 창·세션 찾기 창. nerd 아이콘이면 `nf-md-import`·`nf-oct-repo_forked`). 앞 세션 쪽에는 없다. 세션 정보 창에 `이어받은 Claude 세션` 또는 `fork로 이어받은 Claude 세션` `<id> (<이름>)` (코어의 `adoptedFrom`: 이어받을 때 그 CLI가 보이던 이름)
- 코드: 목록·이어받기·충돌 창은 `src/adopt_api.rs`(`porchr.fetch("agent_sessions")`·`session.adopt_id`·`session.adopt_conflict`), 코어 호출은 `src/app.rs`. 창은 porchr-code `pickers`

### 백그라운드 작업 줄과 effort

- **백그라운드 작업 줄:** 입력창 밑·머리줄 위 한 줄. Claude Code의 background tasks처럼 지금 도는 서브에이전트·백그라운드 명령을 보인다: `↻ 백그라운드 2 · general-purpose Review the diff (도구 3 · 토큰 41.8k) · local_bash Build the core · <leader>ab 가기`. 턴이 끝나도 도는 동안 남는다. 종류는 받은 이름 그대로(서브에이전트면 `subagent_type`, 아니면 `task_type`), 설명도 받은 글 그대로, 서브에이전트가 띄운 작업은 `↳`
- 좁으면 작업 쪽을 `…`로 줄이고 (진행 수는 다 들어갈 때만), 키 안내는 남긴다. 도는 작업이 없으면 줄이 없고, 에이전트 프로세스가 끝나면 비운다
- 동작 `tasks.jump`: 작업을 띄운 도구 블록으로, 누를 때마다 다음 작업 (내장 키 없음, porchr-nvim `<leader>ab`). 코어가 Claude Code의 `background_tasks_changed`·`task_started`·`task_progress`를 세션 상태 `backgroundTasks`로 낸다
- **effort:** 머리줄 왼쪽 끝 `eff xhigh`. 코어가 띄울 때와 `/effort`·`/model` 턴 뒤에 Claude Code에 `get_settings`로 묻는 `applied.effort`(다음 메시지가 쓸 값)만 보인다. effort를 알리지 않는 모델이면 없다. porchr가 설정 파일을 읽어 짐작하지 않는다

### 세션 우편함 (세션 사이의 글)

코어의 세션 우편함으로 다른 porchr 세션이 보낸 글과 sub의 끝 보고가 대화에 보인다. 에이전트가 부르는 조율 도구(`session_spawn`·`session_send`·`session_wait`·`session_list`)와 `porchr send`는 코어 안내서 "코어가 하는 것"의 세션 사이의 조율

- **받은 글 줄:** 그 글로 연 턴의 처음에 글마다 한 블록. 머리 한 줄 `✉ 세션 1a2b3c4d "이름"가 보낸 글 (Enter)` 밑에 글 전부(Markdown, 줄이지 않는다). sub의 끝 보고는 `↩ sub 1a2b3c4d "이름"의 끝 보고 (Enter)` 밑에 sub의 마지막 글 그대로. 끝 보고가 보통 끝(`end_turn`)이 아니면 까닭을 붙이고(`· cancelled`) 오류 색. 이름·sub 여부는 지금 세션 목록에서 (지운 세션은 id만, `(Enter)` 없이 Enter는 알리기만). Enter로 보낸 세션에 간다 (`/clear` 이어짐 줄과 같다). 복사(`block.yank`)는 글 그대로. 사용자가 `porchr send`로 보낸 글은 보통 질문 블록이다
- **Claude Code 세션이 보낸 글:** Claude Code 자체의 세션끼리 메시지(`SendMessage`, porchr 우편함 밖)로 받은 글도 그 글로 연 턴의 처음에 보인다 (코어의 `agent_output` `peer_message`). 머리 한 줄 `✉ Claude Code 세션 <이름>가 보낸 글` 밑에 보낸 글 전부(Markdown). 이름은 보낸 쪽이 댄 Claude Code 세션 이름(없으면 주소)이고 porchr 세션이 아니라 갈 곳이 없다: Enter(`za`)는 펴기이고, 펴면 에이전트가 받은 글 그대로(Claude Code가 붙인 틀 포함)와 원래 JSON이 보인다. 이 줄도 턴을 연다 (`[[ ]]`, 턴 가운데 받은 글·잇단 글은 턴을 가르지 않는다). 같은 세션 안 백그라운드 서브에이전트가 보낸 글은 `✉ Claude Code 서브에이전트 <이름>가 보낸 글`, 그 끝 보고는 `↩ Claude Code 서브에이전트 <이름>의 끝 보고`. 복사는 보낸 글 그대로
- 받은 글로 연 턴도 턴이다: 턴 점프(porchr-nvim `[t` `]t`)·턴 번호는 첫 받은 글에서 시작한다 (쌓인 글은 한 턴에 묶여 잇달아 온다)
- **조율 도구 블록:** `session_spawn` 블록에는 띄운 sub, `session_send`에는 받는 세션, `session_wait`에는 기다리는 세션마다 한 줄 `⇢ sub 1a2b3c4d "이름" · 도는 중 · 우편함 1`. 상태(답 대기 n·도는 중·쉼·끝남·우편함 n)는 그릴 때 세션 목록에서. 접혀 있으면 띄우기는 결과 첫 줄 대신이고, 보내기·기다리기는 결과 첫 줄(전함·대기·잡아 둠, 시간이 다 됐다)도 남는다. 펴면(`block.open`) porchr MCP 서버가 돌려준 결과 글 그대로, 실패면 오류 첫 줄 그대로. 가리키는 세션이 하나이고 목록에 있으면 `(Enter)`가 붙고 `block.toggle`(Enter)이 그 세션으로 간다 (여럿이거나 실패면 펴기·접기)
- **도는 sub 줄:** 백그라운드 작업 줄 밑 한 줄 `⇉ 도는 sub 2 · 이름 도는 중 · 이름 답 대기 1 · <leader>as 가기`. 지금 세션의 main에 딸린 sub 가운데 턴 중이거나 우편함에 전할 글이 있는 것 (코어가 같이 도는 sub 상한으로 세는 것과 같다), 만든 차례. sub에서도 그 main의 sub들이 보이고 지금 세션은 지금 색. 좁으면 뒤를 `…`로 줄이고 키 안내는 남긴다
- 동작 `subs.jump`: main이면 첫 도는 sub, 도는 sub면 다음 sub, 끝이면 main, 쉬는 sub면 첫 도는 sub (내장 키 없음, porchr-nvim `<leader>as`)
- **잡아 둔 글:** 받는 세션이 우회 모드라 코어가 잡아 둔 글은 답 창 `잡아 둔 글`로 뜬다: 코어가 붙인 제목(보낸 세션)과 글 전부(길면 계획 승인처럼 넘기며 본다), 답은 코어가 준 둘(`전한다`·`버린다`)뿐이다 (버릴 때 쓴 글은 어디에도 가지 않아서 "거절하고 할 말 쓰기"가 없다). 대화에는 `✉ 잡아 둔 글 · …` 블록과 고른 답, 글 전부가 남는다. 터미널 알림 글은 `잡아 둔 글: …` (권한 요청과 같은 알림이다). 우편함 글이 닿거나 sub가 끝나는 것은 따로 알리지 않는다 (턴 끝 알림이 있다)

### 흐름 (단계 이어받기)

코어의 흐름에서 단계 하나가 main 세션 하나다. 넘기기·보고 파일·틀·`porchr handoff`는 코어 안내서 "코어가 하는 것"의 흐름

- **사용자의 문:** 단계 main의 에이전트가 `flow_handoff`로 넘기려 하면 답 창 `흐름 넘기기`가 뜬다: 코어가 붙인 제목(`흐름 넘기기: 단계 1 "요청 파악" → 단계 2 "분석"`), 보고 전부(Markdown, 길면 PgUp/PgDn), 보고 파일 자리. 요청 뒤에 보고 파일을 고쳤으면 그 글(승인하면 넘어가는 글)을 보이고 그렇다고 적는다. 답은 코어가 준 셋(`승인`·`보고를 고쳐서 승인`·`거절`)과 `거절하고 할 말 쓰기`(까닭이 에이전트의 도구 결과로 간다). **보고를 고쳐서 승인**은 보고 파일을 `$EDITOR`로 열고, 에디터가 0으로 끝나면 승인한다 (`:cq`면 문은 그대로 기다린다. 코어는 승인할 때 보고 파일을 다시 읽는다). 대화에는 `⇥ 흐름 넘기기: …` 블록과 고른 답 이름이 남는다. 터미널 알림은 권한 요청과 같다
- **따라가기:** 보던 단계가 다음 단계로 넘어가면(승인한 턴이 끝나 다음 단계 세션이 생기면) porchr-ui는 다음 단계 세션으로 옮겨 가고 알림으로 알린다. 쓰던 글은 앞 단계 세션에 남는다 (세션마다 쓰던 글). 지난 이벤트를 다시 받을 때는 옮기지 않는다
- **이어짐 줄:** 앞 단계 세션 끝 `── 흐름: 다음 단계(2 "분석")는 세션 5cc15978에서 이어진다 (Enter) ──`, 다음 단계 세션 맨 위 `── 흐름: 단계 2 "분석" · 앞 단계(1 "요청 파악")는 세션 1a2b3c4d에 있다 (Enter) ──`. Enter로 그 세션, 복사하면 세션 id (`/clear` 이어짐 줄과 같다). 가리키는 세션을 지웠으면 `(Enter)`가 없고 Enter는 알리기만 (`/clear` 이어짐 줄도)
- **앞 단계 보고 줄:** 다음 단계의 첫 글은 `⇤ 단계 1 "요청 파악"의 보고 (에이전트가 썼다 | 사용자가 고쳤다 | 사용자가 넘겼다) · 세션 1a2b3c4d "이름" (Enter)` 밑에 보고 그대로. porchr가 에이전트에게 붙이는 틀(영어)은 보이지 않는다 (원본 기록과 코어 안내서에 있다)
- **흐름 보기** (`flow.view`, 내장 키 없음, porchr-nvim `<leader>af`, 창은 화면 묶음 porchr-code의 `pickers`: `porchr.flows()`·`porchr.flow.report`·동작 `flow.edit_report`·`flow.end`): 지금 세션(sub면 그 main)이 든 흐름의 떠 있는 창. 단계마다 한 줄: 보는 세션 표시 `●`, `① 요청 파악`, 상태(`넘김`·`고침`·`사용자가 넘김` / `승인 기다림` / `승인함, 턴이 끝나면 넘긴다` / `진행 중`, 끝낸 흐름의 마지막 단계는 `흐름 끝`), 세션 이름(지웠으면 `지움`). 커서 줄 단계의 보고 파일 글을 목록 아래에 미리 본다. Enter로 그 단계 세션, Ctrl+G로 그 보고 파일을 `$EDITOR`로 (승인을 기다리는 동안 고치면 그 글이 넘어간다), Ctrl+E로 흐름 끝내기 (제목에 `· 끝남`: 에이전트는 더 넘기지 않고, 사용자는 넘길 수 있고 넘기면 다시 열린다), 끝낸 흐름이면 다시 열기. 글자를 치면 거른다. 흐름이 바뀌면 다시 그린다
- **직접 넘기기** (`flow.handoff`, 내장 키 없음, porchr-nvim `<leader>ah`): 입력창의 글이 보고다. 입력창이 비었으면 마지막으로 끝난 턴의 마지막 에이전트 글 (`porchr handoff --last`처럼). 턴이 도는 동안은 입력창의 글만 (흘러 들어오는 글이 보고가 되지 않게). 확인 창(무엇을 보고로 넘기나, 어느 단계를 마치나, 도는 턴이 있으면 그 턴이 끝난 뒤, 끝낸 흐름이면 넘기면 다시 열린다)에서 `y`. 사용자가 넘기면 묻지 않는다. 흐름에 없는 세션이면 그 세션이 1단계인 새 흐름이 생긴다. 넘기면 입력창을 비운다. sub, 이미 넘긴 단계, 넘기기가 걸린 단계, `/clear`로 갈린 앞 세션은 확인 창 없이 까닭을 알린다
- 흐름 목록은 붙을 때 `flow.list`로 읽고 `flows.changed`·`flows.removed`로 고친다

### 알림

- **알림 창:** 화면 묶음 porchr-code의 `notify` 플러그인이 그린다: 대화 창 오른쪽 위, 새것이 위에 셋까지, 수준마다 테두리 색(`Notify` 정보 · `NotifyWarn` 주의 · `NotifyError` 오류)과 주의·오류의 테두리 제목. 고르기·목록·이름 바꾸기 창 위에 뜬다 (확인·처음 실행 창 밑이고, 보이는 답 창과 겹치면 그동안 그리지 않는다: 그동안은 떠 있는 새 알림 하나를 porchr-ui가 맨 아래 줄 끝에). 정보·주의는 5초, 오류는 8초 떠 있다 (porchr-ui가 정한다)
- 알림 창 플러그인이 맡지 않은 알림(화면 묶음이 없다, `notify`를 껐거나 고장 났다)은 porchr-ui가 새것 하나를 창 없이 보인다: 최소판 상태 줄이 있으면 그 끝에, 없으면 맨 아래 줄 오른쪽 끝에 (주의·오류는 `주의: …`처럼 수준과 굵게)
- 화면에서 이미 보이는 일(세션을 바꿨다, 플러그인을 읽었다)과 데스크톱 알림(`porchr.desktop_notify`, `제목: 본문`)은 띄우지 않고 지난 알림(`notify.history`, 수준 칸, 최근 200개)에만 남긴다. 플러그인은 `porchr.notify(msg, level)` (`"info"` 기본 · `"warn"` · `"error"` · `"debug"` 지난 알림에만)
- **터미널 알림** (`[ui] notify`: `"bell"` 기본 · `"osc9"` · `"osc777"` · `"off"`): 화면 플러그인이 `porchr.desktop_notify`로 부른 알림을 porchr-ui가 내보내는 길. 벨은 tmux 창 목록에 표시가 붙고, `osc9`·`osc777`은 데스크톱 알림이다 (tmux 안이면 passthrough가 있어야 한다, "tmux에서")
- **답 대기:** 새 권한 요청·질문·계획 승인·잡아 둔 글을 언제·어떤 글로 알릴지는 화면 묶음 porchr-code의 `notify` 플러그인이 정한다 (다른 세션의 답 대기는 알림 창에도). porchr-ui는 사실만 갖는다 (`on_ui("sessions")`의 `waits`: 처음 붙을 때 이미 기다리던 요청은 없다. 다시 붙거나, 코어가 이 화면의 목록 알림을 버려(`changes.missed`: porchr-ui가 한동안 읽지 못했다) 목록을 다시 읽으면 그사이 생긴 것은 있다). 그 플러그인이 없으면 답 대기는 알리지 않는다 (답을 기다리는 다른 세션 수는 statusline 플러그인의 진행 줄에, 그것도 없으면 porchr-ui 최소판 상태 줄에 보인다)
- **턴 끝:** 언제·어떤 글로 알릴지는 화면 묶음 porchr-code의 `notify` 플러그인이 정한다 (턴을 연 것으로 종류를 가른다: 사용자가 보낸 글로 연 턴은 알리고, 다른 porchr 세션이 보낸 글·흐름 넘기기로 연 턴은 켜야, 에이전트가 스스로 연 턴은 알리지 않는다. 백그라운드 작업이 남으면 다 끝났을 때 한 번. 그 플러그인의 안내서 "알림"). porchr-ui는 내보내기(방법 `[ui] notify`, tmux 감싸기)와 세션이 턴을 마친 사실(`on_ui("sessions")`의 `ended`: 끝난 때의 턴을 연 것·끝 까닭·백그라운드 작업 수)만 갖는다. 그 플러그인이 없으면 턴 끝은 알리지 않는다
- **알림 설정** (설정 파일 `[ui]`, 플러그인은 `porchr.state().notify`로 읽는다): `notify_scope = "this"`(기본, 보는 세션) `| "all"`(모든 세션: 아래 종류 설정은 그대로 따른다), 종류마다 켜고 끄기 `notify_wait`(답 대기, 기본 켬)·`notify_turn_end`(사용자가 보낸 글로 연 턴의 끝, 기본 켬)·`notify_message_turn_end`(다른 porchr 세션이 보낸 글로 연 턴의 끝: main이 띄운 sub의 턴 등, 기본 끔)·`notify_flow_turn_end`(흐름 넘기기로 연 턴의 끝, 기본 끔)
- Ghostty는 창에 포커스가 있으면 데스크톱 알림을 3초 뒤 스스로 지운다 (Ghostty 소스 `SurfaceView_AppKit.swift` `showUserNotification`)

### 테마·아이콘

- 색을 쓰는 곳마다 **이름표**(nvim highlight group 같은 것)가 있다. 기본 이름표 13개(`Normal` `NormalFloat` `Dim` `Accent` `Attention` `Ok` `Warn` `Error` `Info` `Visual` `Search` `CurSearch` `Yank`)가 바탕 색이고, 부품 이름표(`TreeFolder`, `MdCode`, `AgentBusy` …)는 기본값으로 기본 이름표를 따라간다. 세션 트리 자신의 이름표(`TreeCursor` …)는 그 porchr-code 플러그인이 정한다. 목록과 테마 파일 모양은 `src/theme.rs` 맨 위 주석
- **테마:** porchr-ui 안에는 테마가 없다. 기본 테마 셋은 화면 묶음 [porchr-code](https://github.com/porchr/porchr-code)의 theme 플러그인에 있다: `terminal`(기본, 터미널의 ANSI 16색이라 터미널 테마를 따른다. 다만 Claude Code를 따라간 진행 줄·턴 끝 줄·사용자 글의 이름표 `AgentVerb` `AgentDetail` `TurnEnd` `UserPrompt` `UserPromptMark` `UserPromptBg`는 Claude Code 어두운 테마의 256색 174·246·246·231·246·237, 머리줄 권한 모드 `PermissionAuto` `PermissionPlan` `PermissionAcceptEdits` `PermissionDefault`는 Claude Code 모드 줄의 220·73·147·246이라 밝은 터미널이면 `catppuccin-latte`를 고른다), `catppuccin-mocha`, `catppuccin-latte`(24비트 색, 화면 전체를 `Normal` 바탕으로 칠한다). 테마 파일(TOML)은 `~/.config/porchr/themes/*.toml`(설정 파일 옆, 읽기만 한다)과 읽은 플러그인 폴더의 `themes/*.toml`에서 읽는다. 이름이 같으면 사용자 것이 이긴다. 테마가 없으면(화면 묶음이 없을 때, `--no-plugins`, 없는 이름) 색 없는 기본(굵게·뒤집기·흐리게)으로 그린다. 플러그인은 `porchr.hl.set`으로 이름표를 더하고 바꾼다
- **고르기:** `[ui] theme` > 플러그인 `porchr.opt.theme`(porchr-code theme 플러그인이 `terminal`로 놓는다) > 테마 없음. 동작 `theme.pick`(porchr-nvim `<leader>uC`, 창은 화면 묶음 porchr-code의 `pickers`)은 커서를 옮기면 화면 전체가 그 테마로 바뀐다 (미리 보기). Enter 정하기, Esc 되돌리기. 고른 것은 이 porchr-ui를 닫을 때까지 간다 (porchr는 `~/.config`에 쓰지 않는다)
- **투명:** `[ui] transparent = true`(기본 false)면 테마의 바탕색(`Normal`의 bg)을 칠하지 않는다 (catppuccin.nvim `transparent_background`와 같은 뜻). 떠 있는 창·고른 줄·찾기 칠하기·사용자 글 줄(`UserPromptBg`) 같은 다른 바탕은 그대로. `transparent = "all"`이면 떠 있는 창(고르기·확인·답 창, 알림, 자동완성 메뉴: `NormalFloat`의 bg와 같은 바탕색을 가진 이름표)도 칠하지 않는다. 고른 줄·찾기 칠하기는 그대로 칠한다. 떠 있는 창은 아래 칸을 지우고 그려서 대화 글이 비쳐 보이지는 않지만, 창의 경계는 테두리로만 보인다. 테마 하나만 그렇게 하려면 그 테마에 `NormalFloat = { bg = "none" }`. **창의 불투명도는 터미널이 정한다** (Ghostty `background-opacity`): 터미널은 칠한 칸에는 투명도를 주지 않아서 바탕을 칠하는 테마(catppuccin)에서는 비치지 않는데, 이 설정이 그 칸을 칠하지 않는다. `terminal` 테마는 원래 칠하지 않는다. 다른 길: Ghostty `background-opacity-cells = true` (nvim 등 다른 프로그램에도 같이 든다)
- **아이콘:** `[ui] icons = "plain"`(기본, porchr-ui의 어느 글꼴에나 있는 글리프) `| "nerd"`(porchr-code theme 플러그인이 정의하는 Nerd Font 글리프: 세션 상태, 트리 폴더, 도구 상태 + 종류, 블록 머리표, 에이전트 줄) > `porchr.opt.icons`. 플러그인이 `porchr.icons.set`으로 정의한 세트 이름이면 무엇이든, 없는 세트면 알리고 plain. 글꼴은 터미널이 정한다. 도는 아이콘(에이전트 줄의 턴 진행, 트리·buffer 줄·고르기 창의 도는 세션)은 모든 세트가 점자 스피너 `⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏`(80ms, 한 방향)다 (흔한 고정폭 글꼴에 점자가 있고 Ghostty 같은 터미널은 직접 그려 칸마다 가운데에 있다): 화면 플러그인이 도는 조각(`anim`)으로 그리고, porchr-ui는 화면에 보이는 동안만 다시 그린다. 코드: `src/icons.rs`
- **마우스:** 기본으로 켠다 (`porchr.opt.mouse`, `false`면 끈다). Neovim의 `mouse=a`와 같은 길이다. 누르면 그 창으로 포커스: 대화 창·입력창은 그 글자로 커서 (모드 없는 조작의 대화 창은 그 블록), 플러그인 창은 버튼을 누르거나 그 줄로. 두 번 누르면 낱말, 세 번은 줄을 고르고, 끌면 누른 창 안에서만 고른다 (창 위·아래로 넘기면 넘어간다): visual 모드가 있는 조작(porchr-nvim)은 VISUAL로 남아 `y`로 복사하고, 없는 조작(porchr-code keymap)은 놓을 때 클립보드로 복사하고 알린다. 바퀴는 마우스 밑 창으로 포커스를 옮기고 `porchr.opt.mousescroll`줄(3) 넘긴다. 그래서 **터미널 자체의 글 고르기는 Shift+끌기**다. 링크 칸은 porchr-ui가 누르기로 연다 (macOS Ghostty·Warp는 그냥 클릭, 그 밖은 Ctrl·Alt+클릭, 위 "링크"). 플러그인 쪽은 플러그인 API "마우스"

### 플러그인 그림

- 플러그인은 `porchr.image`로 PNG·GIF·JPEG·WebP 그림을 창 안에 놓는다 (kitty graphics protocol, [플러그인 API 설명](plugin-api.ko.md#그림-porchrimage)). GIF는 끝없이 돈다 (터미널이 돌린다). 그림은 그 창이 떠 있는 창에 덮이지 않은 곳에만 보인다
- **어디서 그리나:** tmux 밖에서 kitty graphics 물음에 답하는 터미널(Ghostty, kitty 등)이면 바로 놓는다. 글 아래(`z < 0`)도 된다. tmux 안에서는 유니코드 자리 글자로 그리고 tmux가 글처럼 옮긴다: `allow-passthrough`("tmux에서")와 자리 글자를 그리는 바깥 터미널(Ghostty 1.4.0 이상, kitty 0.28.0 이상)이 있어야 한다. tmux 안 글 아래 그림은 porchr-ui가 화면의 빈 자리 한 칸에 자리 글자 하나(닻)를 쓰고 그 칸을 기준으로 놓는다. 그래서 tmux가 다시 그릴 때 그림이 그 칸을 따른다. 상대 놓기를 아는 바깥 터미널(Ghostty 1.4.0 이상, kitty 0.31.0 이상)이 있어야 한다. 그 밖에는 빈 상자
- `[ui] images = "auto"`(기본: tmux 밖이면 켤 때 터미널에 묻고, tmux 안이면 묻지 않고 tmux에 `allow-passthrough`와 바깥 터미널 이름을 읽는다) `| "always" | "never"`. 코드: `src/graphics.rs`(터미널 쪽), `src/image_api.rs`(Lua API)
- **대화 창 안 그림 상자:** 대화 창에 `float = "left" | "right"`로 놓으면 대화 글이 비켜 흐르는 그림 상자가 된다: 상자 옆 줄은 좁고 아래는 다시 창 폭이다. 상자는 대화 글의 일부라 같이 스크롤한다 (기본은 대화 끝, 처음이나 블록에도). 복사·찾기·커서는 상자가 없을 때와 같은 글을 본다. tmux 안에서는 자리 글자로 그려서 거기서도 된다. 코드: `src/boxflow.rs`
- **배경:** 화면 전체 밑에 그림 한 장, 창마다 한 장 (`porchr.image.background`, [플러그인 API 설명](plugin-api.ko.md#배경)). 창 배경이 그 창을 덮고, 나머지는 화면 배경이 채운다: 다른 창, 테두리, 창 사이 빈 줄. 입력창과 떠 있는 창은 따로 정하지 않으면 화면 배경이 비치지 않는다. 설정 파일 `[ui.background]`가 플러그인을 이긴다: 예 `screen = "~/Pictures/bg.png"`, `tree = "~/Pictures/tree.png"`, `input = "screen"` (porchr [설정 안내](https://github.com/porchr/porchr/blob/main/docs/config.ko.md#uibackground)). tmux 안에서는 다른 글 아래 그림처럼 그린다 (위). 코드: `src/background.rs`

### 플러그인 소리

- 플러그인은 `porchr.sound`로 소리 파일을 낸다 ([플러그인 API 설명](plugin-api.ko.md#소리-porchrsound)): porchr-ui가 macOS `afplay`, Linux `paplay`(없으면 `aplay`)를 뒤에서 띄운다. 소리는 터미널을 지나지 않아 tmux와 상관없다. porchr-ui는 스스로 소리를 내지 않는다 (porchr-code `notify`는 준 파일을 낸다). 코드: `src/sound.rs`

### 글 언어

- 설정 파일 맨 위 `lang = "ko"`면 한국어, 없으면 영어다. 셸 로케일은 보지 않는다. porchr-ui를 띄울 때 한 번 읽는다 (바꾸면 다시 띄운다). 실행 인자 도움말(`--help`), 화면 글, 알림, 처음 실행 창, 터미널 알림이 따른다. 에이전트가 낸 글(대화, Claude Code 경고 원문)은 그대로다
- 번역은 `locales/<모듈>.yml` (키 하나에 `en`·`ko`). 플러그인은 `porchr.lang()`(`"en"` | `"ko"`)으로 자기 글을 고른다

## 터미널

### 추천 설정 한눈에

porchr는 터미널·tmux 설정을 고치지 않는다. 아래 줄은 사용자가 넣는다. 없어도 porchr는 돌고, 없으면 그 칸의 기능만 빠진다. 자세한 것은 아래 "tmux에서"·"키보드 확장"과 각 안내서.

**tmux** (`~/.tmux.conf`, tmux 안에서 쓸 때):

| 줄 | 되는 것 | 없으면 |
|---|---|---|
| `set -g allow-passthrough on` (또는 `all`) | 플러그인 그림·배경, 데스크톱 알림(`[ui] notify = "osc9"`·`"osc777"`), SSH로 붙었을 때의 복사(OSC 52), Cmd+V로 화면 갈무리 | 그림은 빈 상자, 알림·복사는 조용히 사라진다, Cmd+V는 글만 |
| `set -g focus-events on` | Cmd+V로 화면 갈무리 (porchr-ui 패인에 포커스가 있는 동안만 켠다) | Cmd+V는 글만 (화면 갈무리는 클립보드 그림 키: porchr-nvim INSERT `Alt+v`, normal 조작 `Ctrl+V`) |
| `set -as terminal-features ',xterm-ghostty:hyperlinks'` (다른 터미널은 그 `TERM`) | 터미널이 여는 대화 창 링크(Cmd+Shift+클릭): 링크 글, 두 줄로 나뉜 주소, 표 안 링크 | 터미널은 화면 글에서 스스로 찾는 주소만 (porchr-ui가 여는 링크 칸 클릭과 `gx`는 이 줄 없이도 된다) |
| `set -s escape-time 10` | Esc가 바로 온다 | tmux 3.5부터는 기본이 10ms라 넣지 않아도 된다 (그 전은 500ms) |
| Ctrl+h/j/k/l 바인딩이 패인 표시 `#{@pane-is-vim}`을 보게 (아래 "tmux에서" Ctrl+h/j/k/l) | nvim식 조작(porchr-nvim)에서 Ctrl+h/j/k/l이 porchr-ui 안 창 사이도 옮긴다 | tmux 패인만 옮긴다 |
| (고를 것) porchr-ui 패인만 Ctrl+i를 kitty 모양으로 보내는 `bind` (아래 "tmux에서" Ctrl+i) | porchr-nvim `Ctrl+i`(뛰기 앞으로) | Tab(흐린 글 받기)이 된다 |

`extended-keys`는 켜지 않는 것(기본 `off`)을 권한다: 켜면 한글 입력 상태의 Ctrl 키가 자모로 온다 (아래 "tmux에서"). `allow-passthrough`·`focus-events`는 porchr-ui가 켤 때 읽으니 바꾸면 porchr-ui를 다시 띄우고, `terminal-features`는 클라이언트가 붙을 때 적용되니 떼었다가 다시 붙는다.

**Ghostty** (`~/.config/ghostty/config`, 다른 터미널은 그 터미널의 같은 설정):

| 줄 | 되는 것 | 없으면 |
|---|---|---|
| `keybind = shift+enter=text:\x1b\r` | tmux 안에서도 Shift+Enter가 줄바꿈 (Alt+Enter 바이트를 보낸다) | tmux 안 Shift+Enter는 보내기, 줄바꿈은 Alt+Enter·Ctrl+J (tmux 밖은 넣지 않아도 된다) |
| `keybind = alt+v=esc:v` | Option+V가 Alt+V: porchr-nvim INSERT `Alt+v` 클립보드 그림 (Cmd+V 화면 갈무리를 못 쓸 때: tmux `focus-events`를 끈 채 등) | Option+V는 `√` 글자 |
| `keybind = super+j=text:\x1bj`, `keybind = super+k=text:\x1bk` | porchr-nvim Cmd+j·Cmd+k(입력창 줄·트리 옮기기, Alt+j·Alt+k를 보낸다) | Ghostty 기본 키(선택으로 스크롤·화면 지우기) |
| 주 글꼴 다음 줄에 한글 글꼴 `font-family = Apple SD Gothic Neo` | 한글이 엉뚱한 기호로 그려지지 않는다 (porchr `docs/troubleshooting.ko.md`) | 대체 글꼴이 섞여 한글이 기호로 보일 수 있다 |

`macos-option-as-alt`를 켜도 Option+V가 Alt+V가 되지만 다른 Option 글자(`√` `ƒ` …)도 모두 Alt로 바뀐다. Ghostty `clipboard-read`는 기본(`ask`) 그대로 둔다: Cmd+V 화면 갈무리는 터미널이 그 붙여넣기에만 주는 일회 암호로 읽어 묻지 않는다. 한글 입력기를 NORMAL에서 영문으로 바꾸는 것은 [porchr-nvim 안내서](https://github.com/porchr/porchr-nvim/blob/main/docs/guide.ko.md) "한·중·일 입력기" (macism).

### tmux에서

porchr-ui는 tmux 설정을 고치지 않는다. 기본값 tmux(설정 없는 tmux 3.5a로 확인)에서 한글, Esc(escape-time 10ms), Alt+Enter·Ctrl+J 줄바꿈, 벨 알림(`[ui] notify = "bell"`, 기본), 창 크기 바꾸기는 그대로 된다. 다른 것은 아래와 같다. 더할 줄이 있으면 tmux 설정에 더한다 (`tests/ui_tmux.sh`의 "기본값 tmux" 장면이 기본값을 굳혀 둔다).

- **Shift+Enter, 한글 입력 상태의 Ctrl 키(Ctrl+ㅜ = Ctrl+N 등):** tmux 안의 porchr-ui는 키보드 확장을 요청하지 않아서 tmux가 옛 방식으로 보내는 키를 그대로 받는다 (아래 "키보드 확장"). 그래서 무엇이 오는지는 바깥 터미널과 tmux 설정에 달렸다. Ghostty 1.4.0과 tmux 3.5a에서 본 것:
  - **기본값(`extended-keys off`), 권하는 것:** tmux가 터미널에 새 방식을 요청하지 않아서 Ghostty가 옛 방식으로 보낸다. 한글 상태의 Ctrl+ㅜ도 Ctrl+N으로 온다. Shift+Enter는 Enter와 같은 바이트로 와서 **글이 보내진다**: 줄바꿈은 Alt+Enter·Ctrl+J, 또는 터미널에서 Shift+Enter를 Alt+Enter 바이트로 보낸다 (Ghostty `keybind = shift+enter=text:\x1b\r`)
  - **`set -s extended-keys on`(과 `terminal-features`의 `extkeys`)이면:** tmux가 터미널에서 새 방식으로 받고, 요청하지 않은 porchr-ui에는 옛 방식으로 바꿔 보낸다. 옛 방식에 없는 키는 수식이 빠진다: 한글 상태의 Ctrl+ㅜ는 Ctrl을 빼고 `ㅜ`로 와서 글자로 들어간다. 그때는 Ctrl 키를 영문 상태로 치거나 답 창·목록에서는 ↓·↑를 쓴다
  - Ctrl+Enter·Ctrl+Tab·Ctrl+숫자처럼 옛 방식에 없는 키는 tmux 안에서는 수식이 빠지거나 다른 키로 온다 (tmux 밖 kitty 프로토콜 터미널에서는 된다)
- **터미널이 여는 링크 (OSC 8, Cmd+Shift+클릭):** tmux 3.4 이상은 porchr-ui의 하이퍼링크를 받아 두지만, 바깥 터미널에 `hyperlinks` 기능이 있을 때만 넘긴다 (tmux 기본값의 `xterm*`에는 없다). Ghostty(`TERM=xterm-ghostty`)면:
  ```
  set -as terminal-features ',xterm-ghostty:hyperlinks'
  ```
  다른 터미널은 그 `TERM`(tmux 밖에서 `echo $TERM`)으로. 클라이언트가 붙을 때 적용되니 떼었다가 다시 붙는다. 이 줄이 없으면 터미널의 링크 열기는 터미널이 화면 글에서 주소를 스스로 찾는 곳만 된다 (Ghostty `link-url`): 링크 글, 두 줄로 나뉜 주소, 표 안 링크는 안 된다. tmux 안의 Claude Code도 같다. porchr-ui가 여는 링크 칸 클릭과 `gx`는 바깥 터미널을 거치지 않아 이 줄 없이도 된다 (그냥 클릭으로 여는지는 클릭할 때마다 tmux 클라이언트의 터미널로 본다: Ghostty면 `client_termname`이 `xterm-ghostty`)
- **`[ui] notify = "osc9"`·`"osc777"`, SSH로 붙었을 때의 복사(OSC 52):** tmux를 지나가야 해서 `set -g allow-passthrough on`이 필요하다 (기본은 off라 조용히 사라진다). 이 컴퓨터에서의 복사는 `pbcopy`라 tmux와 상관없다
- **Cmd+V로 화면 갈무리 붙이기 (붙여넣기 이벤트, OSC 5522):** 이 모드는 바깥 터미널 창 하나에 걸린다. 켜 둔 동안에는 같은 창의 다른 tmux 패인(셸·nvim)에서 친 Cmd+V도 이벤트가 되어 그 패인에 글자로 들어가므로, porchr-ui는 제 패인에 포커스가 있는 동안만 켜고 떠나면 끈다. 그래서 tmux가 패인에 포커스 알림을 보내야 한다 (기본은 꺼져 있어 패인·창을 바꿔도 알리지 않는다):
  ```
  set -g focus-events on
  set -g allow-passthrough on
  ```
  모드와 읽기는 passthrough로 바깥 터미널에 간다 (`on`이나 `all`). 켤 때 이 두 줄을 읽으니 바꾸면 porchr-ui를 다시 띄운다. 없으면 Cmd+V는 전처럼 글만이고 화면 갈무리는 클립보드 그림 키로 붙인다. 떠날 때 passthrough가 닿지 않는 터미널(떼어 낸 클라이언트, 다른 세션으로 옮긴 클라이언트, `on`에서 다른 창으로 옮긴 클라이언트: tmux가 그 클라이언트에는 보내지 않는다)과 패인을 닫을 때(`kill-pane` 등)는 porchr-ui가 그 클라이언트의 tty에 끄기 하나를 바로 쓴다 (tmux가 그 tty에 쓰는 것과 겹치면 드물게 화면 한 곳이 깨질 수 있다: 다시 그리면 사라진다). passthrough가 닿는 터미널(클라이언트: `all`이면 그 세션에 붙은 것, `on`이면 그 창을 보는 것)이 둘 이상이면 켜지 않는다 (passthrough가 모두에게 가서 다른 터미널이 확인 창을 띄우거나 제 클립보드로 답한다. 켠 뒤에 붙었으면 porchr-ui 패인을 떠났다 돌아올 때부터). porchr-ui 패인에 포커스가 있는 동안 tmux 명령 줄(`prefix :`·이름 바꾸기), 팝업, copy-mode 찾기에서 친 Cmd+V도 이벤트 글자가 된다 (tmux는 이때 패인의 포커스를 바꾸지 않는다): 그곳에는 tmux의 붙여넣기(`prefix ]`)나 글로. porchr-ui가 죽어서(`kill -9`) 끄지 못했으면 tmux 밖 셸에서 `printf '\e[?5522l'`, tmux 안 셸이면 passthrough로 `printf '\ePtmux;\e\e[?5522l\e\\'` (tmux 안의 `reset`은 tmux가 받아 바깥 터미널에 닿지 않는다)
- **플러그인 그림(`porchr.image`):** 그림 자료가 tmux를 지나가야 해서 `set -g allow-passthrough on`(또는 `all`)이 필요하고, 바깥 터미널이 유니코드 자리 글자를 그려야 한다 (Ghostty 1.4.0 이상, kitty 0.28.0 이상). `on`이면 숨은 패인이, 둘 다 copy-mode 중인 패인이 보낸 것을 tmux가 버려서, porchr-ui는 그 패인이 보낼 수 있을 때 그림을 보내고 다른 터미널에서 붙으면 다시 보낸다. 자리 글자를 못 그리는 터미널(Terminal.app 등)이 같이 붙어 있는 동안은 그림 자리를 빈 칸으로 둔다 (`[ui] images = "always"`면 그대로 그린다). 큰 화면 갱신이 tmux가 클라이언트마다 쌓아 두는 출력 한도를 넘으면 tmux가 그림 자료까지 통째로 버린다: porchr-ui는 그림 자료를 글보다 먼저 보내고, tmux가 버렸다고 알리면(`#{client_discarded}`) 그림을 다시 보낸다. 글 아래 그림(배경)은 porchr-ui가 제 화면의 빈 자리에 쓴 보이지 않는 자리 글자 한 칸(닻)에 매달린다: 바깥 터미널은 그 칸이 화면에 있을 때만 그림을 그리니, 창 바꾸기·떼기와 붙기·패인 옮기기 때 그 칸과 같이 사라지고 돌아온다 (porchr-ui가 따로 지우지 않는다). 그래서:
  - 바깥 터미널이 상대 놓기를 알아야 한다 (Ghostty 1.4.0 이상, kitty 0.31.0 이상). kitty 0.28~0.30은 글 위 그림만 그린다
  - 그림이 패인으로 잘리지 않는다: 패인이 줄면 porchr-ui가 새 크기로 다시 그릴 때까지 옆 패인에 걸칠 수 있다
  - tmux 팝업(`display-popup`)이 닻 칸을 덮으면 떠 있는 동안 배경 전체가 사라진다. 그림 일부를 덮으면 팝업의 빈 칸으로 그림이 비칠 수 있다
  - `choose-tree` 미리보기(`prefix w`, `prefix s`)는 닻 칸을 미리보기에 베껴 그려서, 목록이 떠 있는 동안 배경이 미리보기 자리에 그려질 수 있다 (tmux가 그리는 미리보기)
- **Esc가 늦으면:** tmux 3.5 전의 기본 escape-time은 500ms다. `set -s escape-time 10`
- **Ctrl+h/j/k/l 창 이동:** 조작 플러그인이 `porchr.opt.tmux_pane_is_vim`을 켜면(porchr-nvim) porchr-ui는 tmux 안에서 제 패인에 사용자 옵션 `@pane-is-vim`을 1로 두고, 끝날 때와 `$EDITOR`·로그인에 화면을 넘긴 동안은 0으로 둔다 (smart-splits.nvim의 tmux 백엔드가 nvim 패인에 두는 것과 같은 이름·값. 켤 때 이미 1이면 같은 패인의 바깥 프로그램 것이라 건드리지 않는다). 모드 없는 normal 조작은 Ctrl+K·Ctrl+L을 글 편집에 쓰니 두지 않는다: 그때 Ctrl+h/j/k/l은 tmux 패인을 옮긴다 (아래 줄을 넣으면 normal 조작에서 tmux 안 줄바꿈 키 Ctrl+J도 패인 이동이 된다: 줄바꿈은 Alt+Enter). porchr-ui가 끄지 못하고 끝나(`kill -9` 등) 표시가 1로 남았으면 그 패인에서 `tmux set -pu @pane-is-vim`. 사용자 tmux 설정의 Ctrl+h/j/k/l 바인딩이 이 표시를 먼저 보게 한다 (vim-tmux-navigator의 `is_vim` 정규식에 `porchr-ui`를 넣었으면 뺀다. 아래는 nvim은 전처럼 프로세스 이름으로 찾고, porchr-ui와 smart-splits.nvim을 쓰는 nvim은 표시로 찾는 모양):
  ```
  is_vim="ps -o state= -o comm= -t '#{pane_tty}' | grep -iqE '^[^TXZ ]+ +(\\S+\\/)?g?(view|l?n?vim?x?|fzf)(diff)?$'"
  bind -n C-h if -F '#{@pane-is-vim}' { send-keys C-h } { if-shell "$is_vim" 'send-keys C-h' 'select-pane -L' }
  bind -n C-j if -F '#{@pane-is-vim}' { send-keys C-j } { if-shell "$is_vim" 'send-keys C-j' 'select-pane -D' }
  bind -n C-k if -F '#{@pane-is-vim}' { send-keys C-k } { if-shell "$is_vim" 'send-keys C-k' 'select-pane -U' }
  bind -n C-l if -F '#{@pane-is-vim}' { send-keys C-l } { if-shell "$is_vim" 'send-keys C-l' 'select-pane -R' }
  ```
  smart-splits.nvim만 쓰면 `if-shell` 갈래 없이 `bind -n C-h if -F '#{@pane-is-vim}' 'send-keys C-h' 'select-pane -L'`. porchr-ui가 가장자리 window에서 Ctrl+h/j/k/l을 받으면 그 쪽 tmux 패인으로 넘긴다 (vim-tmux-navigator와 같다). 물려받은 `TMUX_PANE`이 다른 패인이면(tmux 안 셸에서 띄운 다른 터미널 창: 그 패인의 tty가 porchr-ui의 tty가 아니다) 표시를 두지 않고 넘기지도 않는다. SSH로 붙은 porchr-ui는 표시를 둘 tmux가 그 패인의 tmux가 아니라 두지 않는다
- **Ctrl+i:** tmux 안에서는 Ctrl+i가 Tab(`\t`)으로 온다 (옛 방식에서는 같은 바이트다). 그래서 porchr-nvim의 `Ctrl+i`(뛰기 앞으로)가 Tab(흐린 글 받기)이 된다. tmux 안에서도 가르려면 porchr-ui 패인에만 Ctrl+i를 kitty 모양으로 넣는다 (`extended-keys on`이 있어야 tmux가 Ctrl+i와 Tab을 가른다. 그러면 위처럼 한글 상태의 Ctrl 키가 자모로 온다):
  ```
  bind -n C-i if -F '#{==:#{pane_current_command},porchr-ui}' 'send-keys -H 1b 5b 31 30 35 3b 35 75' 'send-keys C-i'
  ```
  다른 패인은 tmux가 그 앱의 방식대로 보낸다. 패인 이름으로 고르므로 SSH로 붙은 porchr-ui(이름 `ssh`)와 porchr-ui에서 띄운 `$EDITOR` 동안은 해당하지 않는다

### 키보드 확장

- 터미널이 kitty 키보드 프로토콜을 쓸 수 있으면 그것을 켠다 (끝날 때·`$EDITOR` 앞·패닉 때 끈다). 그러면 Shift+Enter·Ctrl+Enter·한글 상태 Ctrl+ㅜ 같은 키가 가려져 온다
- 못 쓰면(tmux 안, kitty가 없는 터미널) 아무것도 요청하지 않고 옛 방식 키를 그대로 받는다. 옛 방식에는 한글 상태 Ctrl+ㅜ·Shift+Enter·Ctrl+Enter·Ctrl+Tab·Ctrl+숫자가 없거나 다른 키와 같다 (위 "tmux에서"). xterm modifyOtherKeys는 요청하지 않는다: tmux가 그것으로 보내는 `CSI 27;수식;코드~`를 crossterm이 읽지 못한다
- Shift+Space·Shift+BS는 Space·BS로 받는다 (Shift를 쥔 채 쳐도 Space가 leader)
- **Ctrl과 같이 친 한글 자모는 모든 키 처리 앞에서 두벌식 자판의 같은 자리 영문 키로 바꾼다** (Ctrl+ㅜ → Ctrl+n, Ctrl+ㅃ → Ctrl+Shift+q). Ctrl 없는 자모는 글 그대로다 (답 창의 맨 `ㅜ`는 답이 아니다). 다만 `porchr.opt.hangul_keys = true`(기본 false, porchr-nvim은 켠다)면 글을 받지 않는 모드의 키맵은 Ctrl 없는 자모도 같은 자리 영문 키로 본다 (`ㅇㅇ` = `dd`). 글을 받는 모드라도 포커스가 입력창 밖이거나 여러 키 묶음의 다음 키를 기다릴 때도 같다 (normal 조작: 트리의 `ㅂ` = `q`, `Ctrl+X ㄴ` = `Ctrl+X s`). 코드: `src/termkeys.rs`
- **한글 상태의 Shift 글자(`A` `I` `V` …)는 가를 수 없다:** 터미널이 Shift를 빼고 자모만 보낸다. NORMAL·답 창을 영문으로 쓰려면 플러그인 API `porchr.on_ui`(모드·포커스가 바뀔 때)로 macOS 입력기를 바꾼다. porchr는 입력기를 바꾸지 않고, macism 예는 [porchr-nvim 안내서](https://github.com/porchr/porchr-nvim/blob/main/docs/guide.ko.md) "한·중·일 입력기"

### 풀어진(NFD) 한글

- Finder가 만든 파일 이름처럼 자모로 풀어진 한글은 그릴 때만 완성형으로 합쳐 보낸다. tmux 3.5a는 풀어진 가운뎃소리·끝소리를 한 칸씩 세어 뒤 글자가 밀리기 때문이다 (폭은 같은 2칸). 입력창 글·보낸 글·복사·기록은 원래 글 그대로이고, 합칠 완성형이 없는 옛한글은 그대로 그린다 (`view::compose_hangul`)

### 키 기록

- `PORCHR_UI_KEYLOG=<파일>`을 주면 받은 터미널 이벤트를 그때의 포커스와 함께 그 파일 끝에 한 줄씩 적는다 (첫 줄에 `enhanced`·`keys`(kitty·legacy)·`TERM`·`TMUX`). 터미널·입력기·tmux를 거쳐 키가 어떤 모양으로 오는지 볼 때 쓴다. 적는 것은 자모를 바꾸기 전의 키다. 친 글자가 그대로 남으니 진단할 때만 켠다. 코드: `src/keylog.rs`

## 플러그인

porchr-ui는 Lua 5.4를 내장한다. 플러그인은 porchr-ui의 API만 쓰고 코어에 직접 붙지 않는다. 동작은 porchr-ui가 갖고 플러그인이 창에 둔 것을 porchr-ui가 그린다. 화면을 만들고 키를 묶는 것은 플러그인이다. 종류는 셋이다: 조작 플러그인(한 번에 하나: porchr-nvim이나 `porchr-code.keymap`), 화면 묶음(porchr-code), 그 밖의 플러그인. 그리고 사용자 `init.lua`.

### 플러그인 찾기

1. `--no-plugins`: 하나도 읽지 않는다 (화면 묶음도 `init.lua`도: 색 없는 최소판과 내장 키맵)
2. 설정 파일에 `[ui] plugins = [...]`가 있으면 그 목록. 항목은 설치한 플러그인 이름이거나 경로(플러그인 폴더 또는 `.lua` 파일). `[ui] plugins = []`면 조작 플러그인 없이 내장 키맵 (화면 묶음은 읽는다)
3. 그 키가 없으면(설정 파일이 없을 때도) 설치된 기본 플러그인 `porchr-nvim` (깔려 있을 때). `--plugin`을 주면 켜지 않는다
4. `--plugin <폴더|.lua>`를 그 뒤에 더한다
5. **조작 플러그인은 하나만** (매니페스트 `kind = "keymap"`: porchr-nvim, porchr-code의 `porchr-code.keymap`): 둘이면 뒤의 것을 읽고 앞의 것은 알리고 건너뛴다. `--no-keymap`이면 읽지 않는다. 어느 것: `--plugin`·`[ui] plugins`를 적었으면 그 안의 조작 플러그인(없으면 지금까지처럼 내장 키맵, `[ui] plugins = []`도) > 처음 실행 창에서 고른 것(상태 폴더: 기본 자리만 바꾼다) > `porchr-nvim`. `[ui] disable`로 끈 조작 플러그인은 어느 쪽으로도 읽지 않는다. `[ui] plugins`와 답에는 화면 묶음 안의 조작 플러그인을 `<묶음>.<폴더>`(`porchr-code.keymap`)로 적는다. 고른 것이 깔려 있지 않으면 알리고 기본으로
6. **화면 묶음**(기본 [porchr-code](https://github.com/porchr/porchr-code), 맨 위 `porchr-bundle.toml`)은 따로 찾는다: `--screen <폴더>`·`PORCHR_SCREEN_DIR` > 설치 위치의 `porchr-code`. `--plugin`·`[ui] plugins`는 화면 묶음을 끄지 않는다. 묶음 안 플러그인 이름은 `porchr-code.theme`처럼, 하나 끄기는 설정 파일 `[ui] disable = ["porchr-code.theme"]`(묶음 전체는 `["porchr-code"]`)
7. 읽는 차례: 조작 플러그인 → 화면 묶음 → 그 밖에 고른 플러그인 → 설정 파일 옆의 `init.lua`(아래, 늘 맨 뒤)

- 이름으로 찾는 곳은 `~/.local/share/porchr/plugins/<이름>`(설치 스크립트, `PORCHR_DATA_DIR`) 다음 실행 파일 옆 `../share/porchr/plugins/<이름>`(Homebrew가 porchr-ui와 같이 깐 곳. 부른 경로와 링크를 푼 경로 둘 다)이다. 이름이 같으면 읽을 수 있는 앞의 것이다 (앞 것이 옛 API거나 매니페스트가 망가졌으면 알리고 다음 자리의 것)
- 매니페스트 `porchr-plugin.toml`: `name`, `version`, `api`(플러그인 API 버전), `entry`(시작 파일, 기본 `init.lua`), `kind`(`keymap` | `screen` | `theme`), `style`(조작 플러그인의 모양 이름, `porchr.style()`), `description`(한 줄, 또는 `{ en = "…", ko = "…" }`: 조작 고르기에 보인다). `api`가 3이 아니면 알리고 그 플러그인을 건너뛴다. 같은 시작 파일은 한 번만 읽는다
- porchr-ui는 `~/.config`에 쓰지 않는다. 설정이 없어도 기본 플러그인이 켜지는 까닭이다

### 사용자 init.lua

- 설정 파일 옆의 `init.lua`(기본 `~/.config/porchr/init.lua`)가 있으면 플러그인 뒤에 늘 읽는다. 키 하나 바꾸려고 `[ui] plugins`를 다 적지 않아도 된다. `--no-plugins`면 읽지 않는다 (`--no-keymap`이면 읽는다). 고장 나면 알리고 그 파일만 빼고 돈다. porchr는 이 파일을 만들지 않는다
- 맨 뒤에 읽으니 플러그인과 같은 것(키, 옵션, 이름표, 배치)을 정하면 이 파일이 이긴다. 옵션(`porchr.opt.*`)은 여기나 플러그인에서만 바꾼다: 설정 파일에는 옵션 칸이 없다 (`[ui] theme`·`icons`는 설정 파일의 자기 키이고 옵션을 이긴다)
- 예: `porchr.keymap.set("normal", "Q", "agent.cancel", "턴 멈추기")`

### 플러그인 API

- 지금 API는 플러그인 API 3이다. **설명은 [docs/plugin-api.ko.md](plugin-api.ko.md)** (영어: [docs/plugin-api.md](plugin-api.md)). 안정판이라고 밝히기 전까지는 바뀔 수 있다
- 플러그인이 할 수 있는 것: 옵션 `porchr.opt.*`, 모드, 키맵, 동작 (엔진 동작 부르기, 자기 동작 등록), 버퍼와 창 (붙은 창·떠 있는 창, 틀, 글 받는 줄), 배치 함수, 이름표, 테마와 아이콘 세트, 마우스 버튼, 타이머와 뒤에서 도는 명령, 코어·UI 이벤트, 세션 상태·세션 목록·흐름·사용량·코어 찾기 읽기, 입력창·대화 창의 틀, 대화 창 꾸미기 고리, `porchr.ui.select`/`input`, 플러그인 다시 읽기
- 답·지우기·처음 실행 창의 고르기는 porchr-ui가 지킨다: 플러그인은 그 창을 그리고 보이는 것을 맡고, porchr-ui는 보였고 사용자가 누른 키로 온 답만 받는다. 그것을 보이는 플러그인 창이 없으면 porchr-ui가 최소판을 그린다
- `porchr.opt.builtin_keys = false`면 내장 전역 키(Ctrl+Q 등, Tab)와 대화 창·세션 트리 기본 키를 끈다. 입력창 글 편집 키는 남는다. 플러그인이 묶지 않은 키는 내장 키맵으로 넘어간다 (`builtin_keys = false`면 그 입력창 글 편집 키로만)
- **which-key 창:** 여러 키 묶음의 앞 키(Space 등)를 누르고 `timeoutlen`(기본 300ms)이 지나면 아래 오른쪽에 다음 키와 설명이 뜬다. 묶음 이름은 `porchr.keymap.group`, Esc 그만두기, BS 한 키 뒤로. 키는 porchr-ui가 정하고(`porchr.keys.pending()`) 창은 화면 묶음(porchr-code의 `pickers`)이 그린다: 없으면 창이 없다. **키맵 목록**(`keymap.list`, 창은 porchr-code의 `pickers`): 모드·키·설명, 글로 거른다. 화면 플러그인이 등록하는 동작(키맵 목록·세션 트리 …)의 키는 그 플러그인이 없으면 누를 때 그렇다고 알린다. 화면의 키 안내("Ctrl+X 멈추기")는 지금 키맵에서 찾는다. leader 아래 묶은 키는 LazyVim 문서처럼 `<leader>ac`로 쓰고, leader가 무엇인지는 키맵 목록 제목에 (`<leader> = Space`, `porchr.opt.leader`)
- **숫자 접두** (`3j`, `2}`, `5G`): 글을 받지 않는 모드에서 키 처리기가 센다
- **동작 이름:** `src/keymap.rs`의 `Action::name`. [플러그인 API 설명](plugin-api.ko.md#엔진-동작-이름)이 기능마다 늘어놓는다

## 소스에서 빌드

porchr-ui는 코어의 crate `porchr-proto`·`porchr-client`로 코어와 JSON-RPC로 주고받는다. 이 crate를 경로 의존(`../porchr/crates/porchr-proto`, `../porchr/crates/porchr-client`)으로 붙이므로 porchr를 porchr-ui 옆에 받는다. 단위 시험과 화면 시험은 기본 조작 플러그인을 `../porchr-nvim`에서, 화면 묶음을 `../porchr-code`에서 읽으니 둘도 옆에 받는다. Rust 1.85 이상.

```sh
git clone https://github.com/porchr/porchr
git clone https://github.com/porchr/porchr-ui
git clone https://github.com/porchr/porchr-nvim
git clone https://github.com/porchr/porchr-code
cd porchr-ui
cargo build && cargo test
```

### 시험

- `cargo test`: 단위 시험. 글 언어를 한국어로 못 박고, 영어는 화면 시험의 영어 장면이 본다. `locales/`의 모든 키에 두 언어가 있는지도 보고, porchr-nvim·porchr-code의 Lua를 `../porchr-nvim`·`../porchr-code`에서 읽어 돌린다. 시험마다 쓴 임시 폴더(`$TMPDIR/porchr-<이름>-<pid>-<n>`)는 지나면 지우고, 실패하면 남긴다
- `bash tests/ui_tmux.sh`: 화면 시험. 따로 띄운 tmux 서버(`-L`, 설정 파일 없음)에서 가짜 claude(사용량 없음)로 porchr-ui를 띄운다. 코어는 `../porchr`의 바이너리(먼저 거기서 `cargo build`), porchr-nvim은 `../porchr-nvim`, 화면 묶음은 `../porchr-code`를 쓴다. 사용자의 tmux 서버와 클립보드는 건드리지 않는다. 다 지나면 임시 폴더(`$TMPDIR/porchr-uitest.*`)를 지우고, 실패하면 남긴다 (그 폴더 경로를 맨 처음에 찍는다). 앞 회차가 끊겨(SIGKILL) 남긴 시험 코어와 tmux 서버는 새 회차가 먼저 끈다 (코어 저장소의 `tests/test_tmp.sh`)
- **nvim 맞대기:** `tests/vim/cases.txt`(키와 글)와 `tests/vim/screen.txt`(화면 스크롤, 창 높이 10)를 porchr-nvim 키맵으로 입력창에 넣고, 같은 것을 `nvim --headless --clean`에 넣은 결과(`tests/vim/nvim.jsonl`, `tests/vim/screen.jsonl`)와 맞댄다. `cargo test`는 nvim 없이 이 파일만 읽는다. 시험 줄을 고치면 `sh tests/vim_expect.sh`로 다시 만들고 같이 커밋한다. 코드: `src/vim_parity.rs`
- `bash tests/make_event_fixtures.sh`: 시험이 쓰는 이벤트 녹화(`fixtures/events/*.jsonl`)를 가짜 claude로 다시 만든다 (먼저 `../porchr`를 빌드)

## 하지 않는 것

- 에이전트 프로세스 소유: 코어가 맡는다. porchr-ui를 꺼도 porchr-ui가 에이전트를 멈추지 않는다: 그 뒤 코어가 할 일은 코어 설정 `[core] on_ui_quit` (위)
- LLM API 호출, 로그인 토큰 다루기
- agent CLI 출력 고치기 (보이는 모양만 바꾼다)
- `~/.config`에 쓰기, tmux·터미널 설정 고치기
- porchr-ui 안에 터미널 패인 두기: lazygit 같은 TUI는 사용자 멀티플렉서에서 띄운다 (아래 native 모드는 에이전트 자신의 TUI만 보인다)
- 입력기 바꾸기, 폴더 만들기

## 아직 없는 것

- Claude Code, Grok, Antigravity, Codex 말고 다른 에이전트
- native 모드 세션: 에이전트의 원래 TUI를 터미널 위젯으로 보이기
- 에이전트 표정: 동물(고양이, 강아지, 새)이 에이전트 상태를 kitty 그래픽 애니메이션으로 보인다
- 안정판 플러그인 API, 플러그인 등록, 설치 명령, 마켓플레이스
- 코드 블록 구문 강조

## 참고

- [Toad](https://github.com/batrachianai/toad) (AGPL-3.0): 블록 목록 구조와 스트리밍 Markdown 방식을 설계에서만 참고했다. 코드는 가져오지 않는다
- [Neovim](https://neovim.io): vim 동작은 Neovim을 따르고 Neovim과 맞대어 시험한다. 블록 visual(`src/block.rs`)은 Neovim `ops.c`에서 옮겼고 `src/edit.rs`의 글자 갈래 표는 `mbyte.c`에서 가져왔다 (Vim 라이선스, [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md))
- 쓴 것: [ratatui](https://ratatui.rs), [crossterm](https://github.com/crossterm-rs/crossterm), [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark), [mlua](https://github.com/mlua-rs/mlua) (Lua 5.4)
- 키 동작은 [blink.cmp](https://github.com/Saghen/blink.cmp)(자동완성), [which-key.nvim](https://github.com/folke/which-key.nvim), [neo-tree.nvim](https://github.com/nvim-neo-tree/neo-tree.nvim)(트리), [vim-tmux-navigator](https://github.com/christoomey/vim-tmux-navigator)(창 이동)를 따른다
- TUI UX 원칙: lazygit [VISION.md](https://github.com/jesseduffield/lazygit/blob/master/VISION.md), [clig.dev](https://clig.dev)

## 라이선스

Apache-2.0. [LICENSE](../LICENSE)를 본다. Neovim·Vim에서 가져온 코드는 [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md).

[config]: https://github.com/porchr/porchr/blob/main/docs/config.ko.md
[config-core]: https://github.com/porchr/porchr/blob/main/docs/config.ko.md#core
