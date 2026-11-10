# porchr-ui — UI 클라이언트

> 초안 (2026-10-31). 설계 근거: `../porchr-meta/docs/env-overhaul-plan.md` 3·4·8·9장

porchr 코어에 붙어서 모든 에이전트(Claude Code, Codex, Grok 등)의 대화를 한 화면에 같은 모양으로 그린다. 각 에이전트 CLI의 원래 UI를 쓰지 않는다. `porchr ui`로 실행한다.

## 하는 것

- **통합 렌더러:** 공통 형식(ACP `session/update` 기반)의 이벤트 종류마다 블록 하나로 그린다. 메시지는 스트리밍 Markdown, 생각은 접는 블록, 도구 호출은 카드, 파일 변경은 diff, 계획, 권한 확인
- **키보드로 전부:** 영역 이동, 대화 기록을 블록 단위로 이동, `/` 검색, 턴 점프, 마크
- **맥락 보드:** 결정·정할 것·할 일·메모를 오른쪽 창에 모은다. Claude가 porchr MCP 도구로 적고, 사람도 고친다. 항목을 고르면 원래 메시지로 간다 (단계 5, ADR-0020)
- **세션 찾기:** 모든 세션의 기록(질문·답·생각·도구 제목·질문 창·보드·출력)을 한국어로 찾고, 고르면 그 세션의 그 메시지로 간다 (단계 6, ADR-0026)
- **자동완성:** 대화, 입력 기록, 입력 중인 글에 나온 단어
- **에이전트 표정:** 마당의 동물(고양이, 강아지, 새)이 에이전트 상태(생각 중, 작업 중, 실패, 권한 요청, 완료)를 표정으로 보여준다. kitty 그래픽 애니메이션 (Ghostty 1.4 이상)
- **native 모드 세션:** 터미널 위젯으로 에이전트의 원래 TUI를 보여준다
- **플러그인 플랫폼 (2026-11-02, ADR-0011):** 플러그인 제작자가 자기 플러그인을 등록하고, 사용자는 등록된 플러그인을 골라 설치한다. 등록·설치 명령·마켓플레이스는 P3에서 만든다. 기본 플러그인은 `porchr-nvim`이고 `porchr`를 설치하면 켜진 채로 깔린다
- **플러그인 API**
  - 테마: 색만이 아니라 키맵, 모드, 레이아웃까지 바꾼다. `porchr-nvim`이 기본 테마 중 하나다
  - 패널
  - 터미널 패인: lazygit 같은 TUI를 띄운다

## 지금 상태 (P1 단계 4 묶음 A~E, F5 자동완성, 단계 5 맥락 보드, 단계 6 세션 찾기, 7-1a 처음 실행 창·init.lua, 7-2 설치, 2026-11-07)

P0 UI를 파일마다 읽고 고쳐서 옮겼다. 이벤트는 새 공개 프로토콜(ADR-0012·0014, 프로토콜 1)로 받는다.

- **빌드·시험:** 묶음 폴더에서 `../porchr`(코어)와 `../porchr-nvim`(기본 플러그인)이 옆에 있어야 한다. `cargo build && cargo test`, 화면 시험은 `bash tests/ui_tmux.sh`(따로 띄운 tmux 서버, 가짜 claude). 시험용 이벤트 녹화는 `bash tests/make_event_fixtures.sh`로 다시 만든다
- **글 언어 (로드맵 8a·8b, ADR-0028·0032):** 설정 파일 맨 위 `lang = "ko"`면 한국어, 없으면 영어 (셸 로케일은 보지 않는다). porchr-ui를 띄울 때 한 번 읽는다 (바꾸면 다시 띄운다). 실행 인자 도움말(`--help`), 화면 글, 알림, 처음 실행 창, 터미널 알림이 따른다. 에이전트가 낸 글(대화, Claude Code 경고 원문)은 그대로다. 번역은 `locales/<모듈>.yml` (키 하나에 en·ko), 시험은 모든 키에 두 언어가 있는지 본다(`cargo test`). 단위 시험은 한국어로 못 박고, 영어는 화면 시험의 영어 장면이 본다. 플러그인은 `porchr.lang()`(`"en"` | `"ko"`)으로 자기 글을 고른다
- **알림 (로드맵 8b I7·I8):** 알림 창은 오른쪽 위, 수준마다 테두리 색이 다르고(`Notify` 정보 · `NotifyWarn` 주의 · `NotifyError` 오류) 주의·오류는 테두리에 제목이 붙는다. 글은 `NormalFloat` (8b 전의 `Notify`는 `Warn`을 따라가며 테두리와 글을 같이 칠했다. 이제 `Info`를 따라가며 정보 알림의 테두리만 칠한다). 정보·주의는 5초, 오류는 8초 떠 있다. 화면에서 이미 보이는 일(세션을 바꿨다, 플러그인을 읽었다)은 띄우지 않고 지난 알림(`notify.history`, 수준 칸)에만 남긴다. 플러그인은 `porchr.notify(msg, level)` (`"info"` 기본 · `"warn"` · `"error"` · `"debug"` 지난 알림에만). **터미널 알림**(`[ui] notify`): 새 권한 요청·질문·계획 승인과 **턴 끝**(보는 세션은 턴 끝 이벤트로: 끝남·오류로 끝남·에이전트가 턴 도중에 끝남을 가르고, 멈춘 턴은 알리지 않는다. `notify_scope = "all"`의 다른 세션은 상태가 턴 중에서 쉼으로 바뀔 때). 턴 끝은 `[ui] notify_turn_end = false`로 끈다 (기본 켬). 범위는 `[ui] notify_scope`. Ghostty는 창에 포커스가 있으면 데스크톱 알림을 3초 뒤 스스로 지운다 (Ghostty 소스 `SurfaceView_AppKit.swift` `showUserNotification`)
- **코어 crate:** `porchr-proto`·`porchr-client`를 경로로 붙인다. GitHub에 올린 뒤에는 git 의존 + `.cargo/config.toml`의 `[patch]`로 바꾼다 (ADR-0011)
- **버전:** 붙을 때마다 `core.hello`를 보내고, 프로토콜이 다르면 머리줄과 알림으로 알리고 계속 돈다. 깐 porchr(실행 파일 옆이나 PATH의 `porchr --version`)와 도는 코어의 판이 다르면 알림 한 번과 에이전트 줄(`깐 porchr 0.1.1 · 도는 코어 0.1.0 · 도는 턴이 없을 때 porchr stop`, idle에도)로 알린다. 업그레이드는 도는 코어를 건드리지 않아서다 (ADR-0029). 코어를 끄는 것은 사용자가 정한다. 플러그인 state 표 `core_gap`
- **tmux에서 (E10, 7-2에서 설정 없는 tmux 3.5a로 확인):** porchr-ui는 tmux 설정을 고치지 않는다. 기본값 tmux에서 한글, Esc(escape-time 10ms), Alt+Enter·Ctrl+J 줄바꿈, 벨 알림(`[ui] notify = "bell"`, 기본), 창 크기 바꾸기는 그대로 된다. 다른 것은 아래 줄을 tmux 설정에 더하면 된다 (`tests/ui_tmux.sh` 끝 장면이 기본값을 굳혀 둔다)
  - **Shift+Enter, 한글 입력 상태의 Ctrl 키(Ctrl+ㅜ = Ctrl+N 등, 로드맵 T-3):** `set -s extended-keys on` + `set -as terminal-features ',xterm*:extkeys'`. 이 두 줄이 없으면(기본값 `extended-keys off`) tmux가 Shift+Enter를 그냥 Enter로 보내서 **글이 보내지고**, 한글 상태의 Ctrl+ㅜ는 Ctrl을 빼고 `ㅜ`로 보내서 글자로 들어간다. 그때는 Alt+Enter·Ctrl+J로 줄을 바꾸고, Ctrl 키는 영문 상태로 치거나 답 창·목록에서는 ↓·↑를 쓴다
  - **`[ui] notify = "osc9"`·`"osc777"`, SSH로 붙었을 때의 복사(OSC 52):** tmux를 지나가야 해서 `set -g allow-passthrough on`이 필요하다 (기본은 off라 조용히 사라진다). 이 컴퓨터에서의 복사는 `pbcopy`라 tmux와 상관없다
  - **Esc가 늦으면:** tmux 3.5 전의 기본 escape-time은 500ms다. `set -s escape-time 10`
  - **Ctrl+h/j/k/l 창 이동:** vim-tmux-navigator식 설정이면 `is_vim`에 `porchr-ui` (위 "창 이동")
  - **Ctrl+i (점검 A 2026-11-09):** tmux 안의 porchr-ui는 modifyOtherKeys 1을 요청해서(위 "키보드 확장") Ctrl+i가 Tab(`\t`)으로 온다. 그래서 porchr-nvim의 `Ctrl+i`(뛰기 앞으로)가 Tab(흐린 글 받기)이 된다. tmux 안에서도 가르려면 porchr-ui 패인에만 Ctrl+i를 kitty 모양으로 넣는다 (`extended-keys on`이 있어야 tmux가 Ctrl+i와 Tab을 가른다):
    `bind -n C-i if -F '#{==:#{pane_current_command},porchr-ui}' 'send-keys -H 1b 5b 31 30 35 3b 35 75' 'send-keys C-i'`
    다른 패인은 tmux가 그 앱의 방식대로 보낸다. 패인 이름으로 고르므로 SSH로 붙은 porchr-ui(이름 `ssh`)와 Ctrl+G `$EDITOR` 동안은 해당하지 않는다. 시험용 tmux 3.5a에서 터미널이 보내는 바이트(`CSI 105;5u`·`CSI 27;5;105~`·`\t`)를 넣어 porchr-ui가 Ctrl+i·Tab으로 가르는 것을 봤다 (2026-11-09. Ghostty에서 누르는 것은 사람이 본다)
  - **풀어진(NFD) 한글 (점검 A 2026-11-09):** Finder가 만든 파일 이름처럼 자모로 풀어진 한글은 그릴 때만 완성형으로 합쳐 보낸다. tmux 3.5a는 풀어진 가운뎃소리·끝소리를 한 칸씩 세어 뒤 글자가 밀리기 때문이다 (폭은 같은 2칸). 입력창 글·보낸 글·복사·기록은 원래 글 그대로이고, 합칠 완성형이 없는 옛한글은 그대로 그린다 (`view::compose_hangul`)
- **플러그인 찾기:** `--no-plugins`면 내장 키맵만. 설정의 `[ui] plugins`(이름 또는 경로)가 있으면 그 목록, 없으면 설치된 `porchr-nvim`(있을 때). 이름으로 찾는 곳은 `~/.local/share/porchr/plugins/<이름>`(설치 스크립트, `PORCHR_DATA_DIR`) 다음 실행 파일 옆 `../share/porchr/plugins/<이름>`(Homebrew가 porchr-ui와 같이 깐 곳. 부른 경로와 링크를 푼 경로 둘 다)이고, 이름이 같으면 읽을 수 있는 앞의 것이다 (앞 것이 옛 API거나 망가졌으면 알리고 다음 자리의 것, ADR-0029). `--plugin <폴더|.lua>`를 주면 기본 플러그인 대신 그것을(설정 목록 뒤에) 읽는다. 매니페스트 `porchr-plugin.toml`의 `api`가 2가 아니면 알리고 건너뛴다. porchr-ui는 `~/.config`에 쓰지 않는다
  - **사용자 init.lua (7-1a, ADR-0027):** 설정 파일 옆의 `init.lua`(기본 `~/.config/porchr/init.lua`)가 있으면 그 뒤에 늘 읽는다. 키 하나 바꾸려고 `[ui] plugins`를 다 적지 않아도 된다. `--no-plugins`면 읽지 않는다. 고장 나면 알리고 그 파일만 빼고 돈다. porchr는 이 파일을 만들지 않는다. 예: `porchr.keymap.set("normal", "Q", "agent.cancel", "턴 멈추기")`
- **답 창 (단계 1):** 권한 요청·에이전트의 질문(`AskUserQuestion`)·계획 승인(`ExitPlanMode`)에 답한다. ↑↓·Ctrl+N/P·숫자·Enter·Esc, 질문은 ←→, 여러 개 고르기는 Space, 계획은 PgUp/PgDn. 글자 키는 답이 아니고(한글 상태의 ㅛ/ㅜ+Enter가 답이 되지 않게 글자 바로 뒤 Enter는 무시), 막 뜬 창은 0.3초 동안 확정을 받지 않는다. 답 창의 키는 플러그인 키맵보다 먼저다. 설계: `../porchr-meta/docs/p1-plan.md` 13장, 코드: `src/ask.rs`. **답 창은 영문 상태로 쓴다** (사용자 결정, 2026-11-03): 한글 상태의 맨 `ㅜ`는 답도 Ctrl+N도 아니다. 한글 상태의 Ctrl+N/P는 tmux에 위 "tmux에서"의 두 줄이 있으면 된다 (로드맵 T-3, 2026-11-08). 전에는 Ghostty+tmux에서 Ctrl이 빠진 `ㅜ`/`ㅔ`로 왔다 (`../porchr-meta/docs/sessions/2026-11-03-ghostty-check-1-5.md`)
- **키보드 확장 (로드맵 T-3, 2026-11-08):** 터미널이 kitty 키보드 프로토콜을 쓸 수 있으면 그것을, 못 쓰면(tmux 안, kitty가 없는 터미널) xterm modifyOtherKeys 1을 요청한다 (끝날 때·`$EDITOR` 앞·패닉 때 끈다). tmux(`extended-keys on`)는 그러면 Ctrl+글자(n [ h …)·Alt+키·Tab·Esc는 전과 같이 보내고, 그 밖의 수식 키(한글 상태 Ctrl+ㅜ, Shift+Enter, Ctrl+Enter, Ctrl+Tab, Ctrl+숫자·기호, Shift+Tab)를 `CSI 27;수식;코드~`로 넘긴다. 그래서 tmux 밖(kitty)과 같은 키가 된다 (전에는 tmux 안의 Ctrl+Tab이 Tab, Ctrl+1이 `1`이었다). Shift+Space·Shift+BS만은 전처럼 Space·BS로 맞춘다 (Space가 leader). 이 모양은 원래 crossterm이 버려서 porchr-ui가 고친 판을 쓴다 (`vendor/crossterm/PORCHR.md`). **Ctrl과 같이 친 한글 자모는 모든 키 처리 앞에서 두벌식 자판의 같은 자리 영문 키로 바꾼다** (Ctrl+ㅜ → Ctrl+n, Ctrl+ㅃ → Ctrl+Shift+q). Ctrl 없는 자모는 글 그대로다 (답 창의 맨 `ㅜ`는 답이 아니다). 코드: `src/termkeys.rs`. **한글 상태의 Shift 글자(`A` `I` `V` …)는 가를 수 없다:** 터미널이 Shift를 빼고 자모만 보낸다. NORMAL·답 창을 영문으로 쓰려면 플러그인 API `porchr.on_ui`(모드·포커스가 바뀔 때, 로드맵 T-3b)로 macOS 입력기를 바꾼다. porchr는 입력기를 바꾸지 않고, 예는 porchr-nvim README.ko.md "한·중·일 입력기"(macism)
- **키 기록 (진단용, 2026-11-03):** `PORCHR_UI_KEYLOG=<파일>`을 주면 받은 터미널 이벤트를 그때의 포커스와 함께 그 파일에 한 줄씩 적는다 (첫 줄에 `enhanced`·`keys`(kitty·modifyOtherKeys1)·`TERM`·`TMUX`). 터미널·IME·tmux를 거쳐 키가 어떤 모양으로 오는지 볼 때 쓴다. 적는 것은 자모를 바꾸기 전의 키다. 친 글자가 그대로 남으니 진단할 때만 켠다. 코드: `src/keylog.rs`
- **Markdown (단계 2):** 에이전트 글·생각·계획 글을 Markdown으로 그린다 (제목, 목록, 코드 블록, 표, 인용, 링크). 파서는 `pulldown-cmark`, 그리기는 `src/markdown.rs`. 스트리밍 중에는 메시지 전체를 다시 그린다. 한글 옆의 `*` 강조와 `__` 굵게·`~~` 취소선은 CommonMark보다 너그럽게 받는다(`**굵게(설명)**을`도 굵게, `cjk_friendly`. 홑 `_`·`~`는 그대로: 한국어 물결표 `네~?`·식별자가 짝을 짓지 않게). 표 칸 안의 굵게·기울임·인라인 코드도 그대로 그린다. 구문 강조는 아직 없다. 설계: `p1-plan.md` 14장
- **여러 세션 (단계 3):** Ctrl+O 세션 고르기 창(답 대기 → 도는 중 → 최근, 글로 거르기), Ctrl+T 세션 트리(묶음 C에서 곁 창을 바꿈), Ctrl+G 답을 기다리는 다른 세션으로. 에이전트 줄에 "다른 세션 답 대기 n" (묶음 B 전에는 머리줄). 새 권한 요청·질문·턴 끝은 `[ui] notify`(`bell` 기본 / `osc9` / `osc777` / `off`)와 `[ui] notify_scope`(`this` 기본 / `all`)로 알린다 (턴 끝은 로드맵 8b, `[ui] notify_turn_end`). 설계: `p1-plan.md` 15장, 코드: `src/sessions.rs`
- **키 체계 (단계 4 묶음 A, 2026-11-03, ADR-0016):** 플러그인 API 2 (API 1과 호환하지 않는다). 동작은 porchr-ui가 갖고 키는 플러그인이 묶는다. 플러그인이 `porchr.opt.builtin_keys = false`로 내장 전역 키(Ctrl+Q 등, Tab)와 대화 창 기본 키를 끈다 (입력창 글 편집 키는 남는다). **which-key 창:** 여러 키 묶음의 앞 키(Space 등)를 누르고 `timeoutlen`(기본 300ms)이 지나면 아래 오른쪽에 다음 키와 설명이 뜬다. 묶음 이름은 `porchr.keymap.group`, Esc 그만두기, BS 한 키 뒤로. **키맵 목록**(`keymap.list`): 모드·키·설명, 글로 거른다. **알림 창:** 오른쪽 위에 5초(오류는 8초) 떠 있다가 사라지고, 지난 알림 200개는 `notify.history`로 본다 (수준은 로드맵 8b에서 더했다, 위 "알림"). 바닥 안내 줄은 플러그인이 `hintline = false`로 끈다 (내장 키맵일 때는 남는다). 안내 문구의 키("Ctrl+X 멈추기")는 지금 키맵에서 찾는다. `session.prev`·`session.next`(만든 순서, 끝에서 돈다)·`session.other`(바로 전 세션). 코드: `src/plugin.rs`, `src/overlay.rs`, 설계: `../porchr-meta/docs/ui-overhaul.md`
- **화면 (단계 4 묶음 B, 2026-11-03, ADR-0017):** [세션 트리 | 머리줄 / 대화 / 답 창 / 입력창 / (내장 키맵일 때) 바닥 안내 줄]. 아래 상태줄은 없앴다(플러그인 `porchr.statusline`도 없앰).
  - **에이전트 줄:** 대화 맨 아래 한 줄. 대화 창과 아래 창(입력창·답 창) 사이는 늘 한 줄 띄운다 (2026-11-04). 턴 중이면 `✻ 생각 중… 12초 · (도는 도구) · Space ac 멈추기`, 답 대기면 `◆ 권한 대기 1`, 그리고 다른 세션 답 대기, MCP 연결 중(턴 동안만. 턴이 끝난 뒤의 값은 낡아서 안 보인다). idle이면 숨는다. 경과 시간은 코어 이벤트 시각으로 재서 다시 붙어도 맞다. 플러그인이 `porchr.agentline(fn)`으로 문구를 바꾼다. 머리줄에는 세션·상태·모델(과 effort)·로그인·권한 모드·문맥·사용률·연결만 남았다
  - **백그라운드 작업 줄 (로드맵 8b3, 2026-11-10):** 입력창 밑·머리줄 위 한 줄. Claude Code의 background tasks처럼 지금 도는 서브에이전트·백그라운드 명령을 `↻ 백그라운드 2 · general-purpose Review the diff (도구 3 · 토큰 41.8k) · local_bash Build the core · Space ab 가기`로 (턴이 끝나도 도는 동안 남는다). 종류는 받은 이름 그대로(서브에이전트면 `subagent_type`, 아니면 `task_type`), 설명도 받은 글 그대로, 서브에이전트가 띄운 작업은 `↳`. 좁으면 작업 쪽을 줄이고(진행 수는 다 들어갈 때만) `…`, 키 안내는 남긴다. 도는 작업이 없으면 줄이 없고, 프로세스가 끝나면 비운다. 동작 `tasks.jump`: 작업을 띄운 도구 블록으로, 누를 때마다 다음 작업 (내장 키 없음, porchr-nvim `Space ab`). 코어가 Claude Code의 `background_tasks_changed`·`task_started`·`task_progress`를 세션 상태 `backgroundTasks`로 낸다
  - **effort (로드맵 8b3):** 머리줄 모델 옆 `effort xhigh`. 코어가 띄울 때와 `/effort`·`/model` 턴 뒤에 Claude Code에 `get_settings`로 묻는 `applied.effort`(다음 메시지가 쓸 값)만 보인다. effort를 보내지 않는 모델이면 없다. porchr가 설정 파일을 읽어 짐작하지 않는다
  - **입력창 숨기기:** `[ui] input = "show" | "hide"`, `porchr ui --input hide`, 동작 `input.toggle`(켜면 입력창으로)·`input.open`(열고 글을 받는 첫 모드로). 답 창이 뜨면 숨는다. 입력창에 있는 동안(INSERT로 쓰는 중)은 둔다. 숨었을 때 모드는 에이전트 줄 맨 앞에 보인다
  - **세션 트리:** 왼쪽, 화면 위 끝부터 아래 끝까지 (아래 묶음 C)
  - **창 이동:** 동작 `window.left/down/up/right`. 위에서부터 대화 → 답 창 → 입력창. 가장자리에서 더 가면 `tmux select-pane -L/-D/-U/-R` (tmux 안일 때만, vim-tmux-navigator와 같다). 플러그인은 normal 계열에만 묶는다. INSERT의 Ctrl+h는 지우기다. **vim-tmux-navigator식 tmux 설정이면 `is_vim` 정규식에 `porchr-ui`를 더해야 Ctrl+h/j/k/l이 porchr-ui까지 온다**
  - 블록 동작(j/k 등)은 대화 창에 있을 때만 한다
- **세션 트리 (단계 4 묶음 C, 2026-11-03, `../porchr-meta/docs/ui-overhaul.md` 12장):** 왼쪽, 화면 위 끝부터 아래 끝까지 (기본 32칸, `porchr.opt.tree_width`). 폴더(cwd)마다 묶고 접는다. 폴더는 경로 이름순, 폴더 안은 최근에 만든 세션이 위. 커서는 줄 번호가 아니라 세션을 따라간다 (목록이 바뀌어도 튀지 않고, 지운 줄 자리에는 아래 줄이 올라온다). 100칸보다 좁으면 왼쪽에 떠 있는 창으로 뜨고 나가면 닫힌다
  - 동작: `tree.toggle`(열면 트리로, 열려 있으면 닫기), `tree.down/up/first/last`, `tree.open`(세션이면 그리로 가고 포커스는 대화 쪽, 폴더면 접기/펴기), `tree.new`(커서 폴더에 새 세션), `tree.delete`, `tree.select`·`tree.cancel`(여러 개 고르기), `session.delete`(지금 세션). 창 이동: 트리가 열려 있으면 `window.left`가 트리로, 트리에서 `window.right`는 들어오기 전 창으로. 트리 위·아래·왼쪽은 tmux 패인
  - **여러 개 고르기:** `tree.select`로 범위를 시작하고 커서로 늘린다. `tree.open`은 범위(없으면 커서 줄)를 고르거나 풀고 범위를 닫는다. `tree.delete`는 고른 것 + 범위를 지운다
  - **지우기:** 확인 창(`y`·Enter 예, `n`·Esc·`q` 아니오, 한글 ㅛ·ㅜ도) 뒤에 코어 `session.delete`. 에이전트를 멈추고 기록은 상태 폴더의 `trash/<id>/`로 옮긴다. 보던 세션이 지워지면(다른 UI나 `porchr rm`이 지워도) 바로 전 세션 → 가장 최근 세션 → 없으면 같은 폴더에 새 세션으로 간다
  - 트리 코드는 `src/tree.rs` 한 파일이다. 받는 것은 세션 목록, 내놓는 것은 동작 결과와 그릴 줄뿐이다. P3에 패널 API로 Lua 플러그인(따로 저장소)으로 옮긴다 (ADR-0016)
  - 내장 키맵: Ctrl+T 열기/닫기, 트리에서 ↑↓ ←(접기) →(펴기) PgUp PgDn(반 화면) H(모든 세션 ↔ 띄운 폴더 아래) Home End Enter Del, Esc 입력창 (여러 개 고르기는 플러그인 키맵으로)
  - **로드맵 T-1 (2026-11-08, `../porchr-meta/docs/roadmap-review.md` 6-3 T1~T3):** `tree.collapse`(폴더 줄이면 접기, 세션 줄이면 그 폴더 줄로 올라가 접기)·`tree.expand`(접힌 폴더면 펴기, 펼친 폴더면 첫 세션으로)·`tree.fold`(커서 줄의 폴더 접기·펴기) (ADR-0018 4번, neo-tree와 같다), `tree.half_down`·`tree.half_up`(반 화면, 보드와 같다), **보기 범위** `tree.scope`: 기본은 진입 경로(porchr-ui를 띄운 폴더, `--cwd`)와 그 아래 폴더의 세션만 보이고, 지금 세션은 늘 보인다. 고른 것은 그 porchr-ui를 닫을 때까지. 처음 범위는 `porchr.opt.tree_scope = "under"`(기본) `| "all"`(모든 세션)로 바꾼다 (`~/.config/porchr/init.lua`, 점검 A 2026-11-09). 숨은 세션이 있으면 제목이 `~/경로 아래 3/12`, 모든 세션 보기면 `모든 세션 12개`. 답 대기 수·`session.next_waiting`은 범위와 상관없이 모든 세션. 트리 도움말(`keymap.window`)에는 트리 밖의 키(모든 키 보기)를 붙이지 않는다 (트리를 따로 서는 도구로 보는 경계, 저장소 나누기는 P3)
  - **로드맵 5b (2026-11-08, `../porchr-meta/docs/roadmap-review.md` 6-3 T9):** `tree.yank`: 커서 세션의 id 전체를 복사한다 (폴더 줄이면 폴더 경로). 본문 `y`와 같은 길이라 레지스터에 넣고 `porchr.opt.clipboard = "unnamedplus"`면 시스템 클립보드에도 (글자 단위, 입력창에 `p`로 붙는다). 알림 한 줄
  - 묶음 C 뒤 더함 (사용자 요청, 2026-11-03): **숫자 접두**(vim count, `3j`·`2}`·`5G`, 키 처리기가 센다), `tree.prev_folder`·`tree.next_folder`(폴더 단위 이동), `keymap.window`(지금 창 전용 키 도움말), 키맵 옵션 `hidden`(which-key와 도움말에서 뺀다). 턴이 도는 세션을 지우면 코어가 먼저 턴을 멈춘다 (실제 claude로 4.2초 → 0.9초)
- **vim 편집 (단계 4 묶음 D, 2026-11-04, ADR-0016, `../porchr-meta/docs/ui-overhaul.md` 13·14·15장):** 엔진은 여기(Rust)에 있고 키는 플러그인이 묶는다. 글을 받지 않는 플러그인 모드(normal·visual)에서만 쓴다
  - **입력창 (D-1):** 이동 `motion.*`, 연산자 `op.delete/change/yank` + 이동·텍스트 객체(연산자 대기, 숫자 접두 곱하기), 붙이기·실행 취소·visual, 시스템 클립보드(`porchr.opt.clipboard = "unnamedplus"`: 이 컴퓨터면 pbcopy·pbpaste, SSH면 OSC 52). 코드: `src/edit.rs`(순수 함수), `src/input.rs`, `src/clipboard.rs`
  - **본문 읽기 전용 버퍼 (D-2):** 대화 창에 글자 커서. 글은 화면에 보이는 글에서 줄 앞 장식(블록 머리표, 인용·코드 막대, 감긴 줄 들여쓰기)을 빼고 화면 폭 때문에 감긴 줄을 다시 이은 것이라, 문단을 `yy`로 복사하면 한 줄로 들어간다 (목록 표시는 남긴다). 이동·고르기·`y`만 먹고 글은 못 고친다. `j` `k`는 화면 줄 단위. 커서는 (블록, 블록 안 위치)로 기억해서 스트리밍·접기·폭 바뀜에도 같은 글자에 있고, 맨 아래 줄이면 새 글을 따라간다. 처음 들어가면 맨 아래 줄. `block.next/prev`는 블록 처음으로, `block.yank`는 블록 원문(Markdown) 복사. 복사한 곳은 300ms 노랗다. 내장 키맵은 전처럼 블록 단위. 코드: `src/body.rs`, 줄마다 장식 폭·감긴 정보는 `src/wrap.rs` `ScreenRow`
  - **찾기·턴 점프·마크·`$EDITOR` (D-3):** `search.*`(`/` `?` `n` `N` `*` `#`, 지금 창의 글을 글자 그대로 찾는다. 찾기 줄은 머리줄 자리, 치는 동안 따라가고 찾은 곳을 칠한다, 대화 창에서는 접힌 블록도 찾아서 편다, 옵션 `ignorecase`·`smartcase`·`hlsearch`·`incsearch`·`wrapscan`), `turn.next/prev`(앞·다음 사용자 질문 블록), `mark.*`(키 처리기가 글자 하나를 더 받는다. a~z와 뛰기 전 자리 `'`, (블록, 블록 안 위치)로 기억, 세션마다), `editor.open`(입력창 글을 `$VISUAL`·`$EDITOR`로. 화면과 키 읽기를 넘겨주고 그동안 코어 알림은 계속 받는다). 코드: `src/search.rs`(찾기 엔진·찾기 줄), `src/jump.rs`, `src/editor.rs`, 화면 넘기기는 `src/main.rs` `external_editor`
  - **nvim 기본 동작 (로드맵 T-2a·T-2b·T-2c, 2026-11-08, `../porchr-meta/docs/vim-actions.md`):** nvim `:h index`와 맞대어 입력창·본문에서 뜻이 있는 것. 같은 글·같은 키를 `nvim --headless`에 넣은 결과와 맞대는 시험(`tests/vim/cases.txt`, 화면 스크롤은 `tests/vim/screen.txt`, 기대값은 `tests/vim_expect.sh`). T-2b: 화면 스크롤(`src/screen.rs`), 뛰기 목록·바꾼 곳 목록·입력창 마크(`src/inmarks.rs`), 찾기 잇기(`gn` `d/글`), 본문 접기(`zo` `zR` …), 바꿔 쓰기 모드(`porchr.mode.define`의 `replace = true`, `cursor = "underline"`), INSERT `Ctrl+o`, `U`, visual 바꾸기의 `.`, 글자 모음(NFD 한글·결합 부호·ZWJ 그림 글자를 글자 하나로, unicode-segmentation), `gx`(Effect `Open`: macOS `open`). T-2c: 블록 visual(`src/block.rs`: nvim ops.c의 `block_prep`과 블록 연산을 옮겼다. `porchr.mode.define`의 `visual = "block"`, 블록 레지스터는 `Register.block`에 폭, 대화 창은 화면 줄 × 화면 열의 네모), 연산자 뒤 `Ctrl+v`(`op.force_block`), visual에서 커서가 줄 끝 너머 한 칸에 선다(nvim one_more), 탭은 다음 tabstop까지 센다. 동작 이름은 `src/plugin.rs` 맨 위 주석
  - **점검 A 고침 (2026-11-09, `../porchr-meta/docs/roadmap-review.md` 9장):** 세션을 바꿔도 레지스터와 시스템 클립보드 읽기를 그대로 둔다 (전에는 세션을 한 번 바꾸면 `p`가 시스템 클립보드를 읽지 않고 그 세션에서 복사한 것만 붙였다). 쓰던 글(입력창 글·커서·실행 취소·입력창 마크)은 세션마다 두고 돌아오면 되살린다 (porchr-ui를 닫을 때까지, 마크와 같다. INSERT에서 바꾸면 나가는 쪽 INSERT를 마무리하고 들어온 쪽에서 다시 연다). 입력창 편집 키 Alt+← / Alt+B는 단어 처음(`motion.word_prev`), Alt+→ / Alt+F는 단어 끝 뒤(`motion.word_end_after`, 셸·macOS의 Option+→. 단어 갈래는 nvim과 같다. 글을 받지 않는 모드와 대화 창에서는 `e`): Ghostty는 Option+← →를 기본 키(`alt+arrow_left=esc:b`)로 Alt+B·Alt+F로 보내고, Option+B·F는 `macos-option-as-alt`를 켰을 때 Alt로 온다. 플러그인이 내장 전역 키를 꺼도 남는다. `porchr.opt.normal_after_submit`(기본 false): 글을 받는 모드(INSERT)에서 보내고 코어가 받으면 normal로 (턴이 도는 중이라 못 보냈으면 그대로)
- **테마·아이콘 (단계 4 묶음 E, 2026-11-04, ADR-0016, `../porchr-meta/docs/ui-overhaul.md` 16장):** 색을 쓰는 곳마다 **이름표**(nvim highlight group 같은 것)가 있다. 기본 이름표 13개(`Normal` `NormalFloat` `Dim` `Accent` `Attention` `Ok` `Warn` `Error` `Info` `Visual` `Search` `CurSearch` `Yank`)가 바탕 색이고, 부품 이름표 70개(`TreeFolder`, `MdCode`, `AgentBusy`, `BoardSection` …)는 기본값으로 기본 이름표를 따라간다. 목록과 테마 파일 모양은 `src/theme.rs` 맨 위 주석
  - **테마:** 내장은 `terminal`(기본, 터미널의 ANSI 16색이라 Ghostty 테마를 따른다), `catppuccin-mocha`, `catppuccin-latte`(24비트 색, 화면 전체를 `Normal` 바탕으로 칠한다). 테마 파일(TOML)은 `~/.config/porchr/themes/*.toml`(설정 파일 옆, 읽기만 한다)과 플러그인 폴더의 `themes/*.toml`에서도 읽는다. 이름이 같으면 사용자 → 플러그인 → 내장 순으로 이긴다. 예: `themes/catppuccin-mocha.toml`
  - **고르기:** `[ui] theme` > 플러그인 `porchr.opt.theme` > `terminal`. 동작 `theme.pick`(porchr-nvim `Space uC`)은 커서를 옮기면 화면 전체가 그 테마로 바뀐다(미리 보기). Enter 정하기, Esc 되돌리기. 고른 것은 이 porchr-ui를 닫을 때까지 간다 (porchr는 `~/.config`에 쓰지 않는다)
  - **아이콘:** `[ui] icons = "plain"`(기본, 어느 글꼴에나 있는 글리프) `| "nerd"`(Nerd Font 글리프: 세션 상태, 트리 폴더, 도구 상태 + 종류, 블록 머리표, 에이전트 줄) > `porchr.opt.icons`. 글꼴은 터미널이 정한다. **도는 아이콘**(에이전트 줄의 턴 진행, 트리·고르기 창의 도는 세션)은 두 세트 모두 Claude Code와 같은 `· ✢ ✳ ✶ ✻ ✽` 애니메이션(120ms)이고, 보이는 동안 다음 칸 때 다시 그린다. 코드: `src/icons.rs`
- **자동완성 (단계 4 F5, 2026-11-04, `../porchr-meta/docs/ui-overhaul.md` 17장, blink.cmp를 따른다):** `/`에서 슬래시 명령 창(코어가 낸 목록: 설명·인자 힌트·별칭, 첫 줄을 미리 고른다, 설명 창. 글 가운데는 스킬만). 슬래시 명령을 고르면 `/이름 `까지 넣고 인자 힌트를 흐리게 보인다 (보내지 않는다). 낱말(입력창 > 이 세션에서 보낸 글 > 본문)은 첫 후보의 남은 글자를 흐리게, 빈 입력창에는 다음 질문 추천(`prompt_suggestion`)을 흐리게 보이고 `completion.accept_ghost`(porchr-nvim·내장 `Tab`)로 받는다. 낱말 창은 손으로 열 때만. 엔진은 `src/complete.rs`, 키는 플러그인이 묶는다 (`completion.*`, `{ win = "completion" }`. API는 `src/plugin.rs` 맨 위 주석)
- **맥락 보드 (단계 5-2, 2026-11-05, ADR-0020, `../porchr-meta/docs/context-board.md` 9장):** 오른쪽, 화면 위 끝부터 아래 끝까지 (기본 36칸, `porchr.opt.board_width`). 붙은 트리 + 보드 + 대화 60칸이 안 들어가면 오른쪽에 떠 있는 창으로 뜨고 나가면 닫힌다. 내용은 코어의 세션별 `board.md`(5-1)이고, Claude(porchr MCP 도구)·다른 UI·nvim이 고치면 `board.changed`로 바로 바뀐다. 커서는 항목을 따라간다
  - 줄: 칸 넷은 늘 보인다 (`▾ 결정 3`, 할 일은 `2/5` 끝난 수/모두). 항목은 머리표(◆ 결정, ? 정할 것, ○ 할 일, ✓ 끝남, · 메모) + 글(감싼다) + 오른쪽 `#턴`(원래 메시지의 턴), 자세히는 아래에 흐리게 3줄까지. 끝난 항목은 칸 맨 아래에 흐리게
  - 동작: `board.toggle`(열면 보드로), `board.add_block`(대화 창의 지금 블록, visual이면 고른 글을 채운 더하기 창. 원래 메시지는 그 블록), 보드 안 `board.down/up/first/last/prev_section/next_section`, `board.open`(항목이면 원래 메시지로: 대화 창의 그 블록, 뛰기 전 자리는 마크 `'`. 칸 제목이면 접기·펴기), `board.preview`(대화 창만 옮긴다), `board.add`(커서 칸에)·`board.edit`·`board.done`(할 일·정할 것)·`board.delete`(확인 창)·`board.fold`·`board.half_down/half_up`(반 화면)
  - **사용자 칸 (ADR-0021):** 칸은 기본 넷 → 설정 칸(설정 파일 `[board] sections`, 모든 세션) → 세션 칸(board.md 제목, 이 세션만). `board.section_add`(칸 더하기 창: 첫 줄 이름, Alt+Enter 설명), 세션 칸 제목에서 `board.edit`(이름·설명)·`board.delete`(항목은 메모로), 기본·설정 칸은 알리기만. `board.info`(출처·설명, 항목은 원래 메시지). 사용자 칸 항목은 머리표 ▪(nerd: tag), 끝 표시를 쓸 수 있다. 더하기 창의 Tab은 사용자 칸까지 돈다
  - **보드를 보며 쓰기 (2026-11-05 사용자 요청):** 대화 창은 맨 아래가 아닌 곳을 보이고 있었으면(보드의 Enter·`p` 뒤, 대화 창에서 위로 간 뒤) 입력창으로 가도 그 자리를 지킨다 (nvim 창처럼). `p`로 미리 본 블록은 입력창에서도 막대(▌)가 남고, 대화 창에 들어가면 커서가 그 블록으로 간다. 보내면 다시 맨 아래(새 답)를 따라간다
  - 더하기·고치기 창 (가운데 위쪽): 첫 줄이 글, Alt·Shift+Enter로 다음 줄부터 자세히, Tab·Shift+Tab 칸 바꾸기, Enter 저장, Esc 그만. 키맵을 보지 않고 porchr-ui가 받는다
  - 창 이동: 대화 쪽에서 `window.right`는 보드로, 보드에서 `window.left`는 들어오기 전 창으로. 보드의 위·아래·오른쪽은 tmux 패인. 보드가 붙어 있으면 알림 창은 그 왼쪽에 뜬다
  - 대화의 보드 도구 호출(`mcp__porchr__board_*`)은 접혀 있으면 결과 줄 없이 한 줄 (`✓ 보드 + 결정: …`)
  - 내장 키맵: Ctrl+P 열기/닫기, 보드에서 ↑↓ Home End PgUp PgDn Enter Del Esc (더하기·고치기는 플러그인 키맵으로). 코드: `src/board.rs`(창, P3에 Lua로 옮길 경계), `src/board_state.rs`, 그리기는 `src/view.rs`
- **폴더 골라 새 세션 (로드맵 5b T8, 2026-11-08, `../porchr-meta/docs/roadmap-review.md` 6-3 T8):** 동작 `session.new_folder`. `session.new`(Ctrl+N)는 지금 세션의 폴더에, `tree.new`는 커서 폴더에 바로 만들고, 이 창은 다른 폴더를 고른다. 가운데 창, 위에 입력 줄(`폴더 › `), 아래 폴더 줄 `~/경로  세션 n개` (지금 세션의 폴더는 `지금 세션 폴더`)
  - 처음: 세션을 연 적이 있는 폴더가 최근에 움직인 순 (연 때 있는 폴더만). 치면 거른다 (대소문자 무시)
  - `/` `~` `.`로 시작하면 경로: 끝이 `/`이거나 끝 조각이 `~` `.` `..`이면 그 폴더 자신(맨 위)과 그 아래 폴더, 아니면 끝 조각으로 시작하는 폴더 (이름순, 200개까지, 같은 이름이 맨 위). 이름은 NFC로 맞춘다 (Finder가 만든 NFD 한글 폴더도 맞는다). 친 경로를 OS가 폴더로 열면(대소문자를 가리지 않는 볼륨 등) 이름이 맞지 않아도 맨 위에. 숨은 폴더는 이름을 `.`으로 쳤을 때만. 상대 경로(`.` `..` `./…`)는 지금 세션의 폴더에서, `~`는 집 폴더 (`~사용자`·빈 `HOME`이면 풀지 않는다)
  - 창 안 (porchr-ui가 받는다): ↑↓·Ctrl+N/P 옮기기, Tab 경로 채우기 (셸처럼 겹치는 앞부분까지, 하나뿐이면 그 폴더 + `/`. 더 채울 것이 없으면 커서 줄의 폴더 + `/`로 들어간다. 친 모양(`../`)을 지킨다), Enter 커서 줄의 폴더에 새 세션 (실제 경로로 푼다), Esc 닫기, Ctrl+W·Ctrl+C 지우기. 붙여 넣은 글은 한 줄로 (끝 줄바꿈은 뺀다)
  - **없는 폴더는 만들지 않는다** (PHILOSOPHY 9번): 알리고 창은 남는다. 폴더를 읽는 것은 친 글이 바뀔 때뿐이다
  - 내장 키맵에는 묶지 않는다 (`porchr ui --cwd <폴더>`가 같은 일을 한다). 코드: `src/folder_pick.rs`, 그리기는 `src/view.rs`
- **처음 실행 창 (7-1a, 2026-11-07, ADR-0024, `../porchr-meta/docs/first-run.md`):** 켤 때 코어(`setup.get`)가 답도 설정 파일 값도 없다고 하면 가운데에 뜬다. 새 세션을 어떤 권한 모드로 띄울지 manual → auto → bypass에서 고른다 (bypass 아래에 Claude Code 경고 원문)
  - 처음에는 고른 줄이 없다 (추천 표시 없음): ↑↓·Ctrl+N/P·1~3으로 고른 뒤 Enter. Esc는 아무것도 기억하지 않고 닫는다 (다음에 켤 때 다시 묻는다, 그동안은 claude 자기 설정). 창이 모든 키를 먼저 받는다
  - 답은 코어가 state 폴더에 둔다 (`setup.set`). 켤 때 만든 세션도 첫 질문 때 답을 쓴다. 다른 곳에서 답하면 켤 때 뜬 창은 닫힌다
  - 다시 열기: 동작 `setup.permission` (porchr-nvim `Space ap`, 내장 키 없음, CLI는 `porchr setup`). 지금 답에 `(지금)`, 설정 파일 값이 있으면 맨 위에 그것이 이긴다고. 코드: `src/setup.rs`, 그리기는 `src/view.rs` `draw_setup`
- **세션 찾기 (단계 6-2, 2026-11-06, ADR-0026, `../porchr-meta/docs/search.md` 9·10장):** 세션을 넘어 코어 색인(`search.query`, 6-1)에서 찾는 가운데 창. 위에 입력 줄(`찾기 › `), 아래 결과 줄 `시각  세션 이름  종류  …앞뒤 글…` (최신 순, 찾은 말을 칠한다, 서브에이전트 안쪽은 `↳`). 좁으면 시각부터 뺀다. 앞뒤 글은 코어가 자른 요약이다 (ADR-0023 예외 3번)
  - 찾는 법은 코어와 같다: 글자 그대로(낱말 가운데도), 대소문자는 가리지 않는다, 띄어 쓴 말은 모두 든 것, `"…"`는 한 말. 치고 0.15초 멈추면 찾는다. 도는 턴의 글은 그 턴이 끝나야 찾힌다 (지금 세션은 `/`로)
  - 창 안 (porchr-ui가 받는다, 키맵을 보지 않는다): ↑↓·Ctrl+N/P 옮기기, Enter 가기, Esc 닫기, Ctrl+T 이 폴더 아래만 ↔ 모든 세션 (창 제목에 범위, 처음은 모든 세션), Ctrl+W 낱말 지우기, Ctrl+C 다 지우기. 닫아도·세션을 바꿔도 말·결과·커서가 남는다 (다시 열면 그대로, 다시 묻지 않는다)
  - Enter: 그 세션으로 바꾸고(다르면 구독한 때까지의 기록을 받은 뒤) 그 메시지 블록에서 찾은 말 위에 커서를 둔다. 펴야 보이면 펴고, 서브에이전트 안쪽이면 부모 Agent 블록을 전부 편다. 같은 말이 블록에 여럿이면 결과의 앞뒤 글이 맞는 곳 (부모의 지시 글이 아니라 안쪽 도구 줄). 찾은 말(결과 줄의 첫 칠한 곳)이 `/` 찾는 글이 되어 `n` `N`으로 이어 찾는다. 뛰기 전 자리는 마크 `'` (마크는 세션마다다. 다른 세션에서 왔으면 `session.other`로 돌아간다). 원래 메시지가 없는 보드 항목은 보드 창의 그 항목에 커서
  - **세션 id로 (로드맵 5b T10, 2026-11-08):** 말이 세션 id의 앞 4글자 이상(또는 전체 id, 빈칸 없는 한 말, 대소문자 무시)이면 그 세션 줄(`시각  세션 이름  세션  id  폴더`, 시각은 마지막 활동)을 결과 맨 위에 둔다. `porchr ui <id 앞자리>`와 같은 규칙이고, 겹치면 모두(최근에 움직인 것이 위). Enter로 그 세션으로 (지금 세션이면 창만 닫는다). Ctrl+T 범위를 따른다. porchr-ui가 가진 세션 목록에서 맞추니 치는 대로 바로 보이고, 기록 찾기도 그대로 같이 한다 (id를 적은 메시지·보드가 아래에)
  - 동작: `search.sessions`(연다), `search.sessions_word`(대화 창 글자 커서·입력창의 커서 낱말, visual이면 고른 글로. 빈칸이 든 고른 글은 `"…"`로 묶는다)
  - `porchr-ui <id> --seq <n>` (`porchr ui`로도, `--session <id>`도): 그 메시지 블록에서 연다. `porchr search`의 `id:seq`와 짝이다
  - 내장 키맵: Ctrl+F. 코드: `src/search_all.rs`(창·갈 곳 고르기), `src/jump.rs`(`goto_hit`), 그리기는 `src/view.rs`
- **기본 키 (내장 키맵):** Enter 보내기, Alt·Shift+Enter 줄바꿈, Tab 영역(입력창 → 답 창 → 대화 창 → 트리 → 보드, Shift+Tab 거꾸로), Ctrl+C 입력 지우기, Ctrl+X 턴 멈추기, Ctrl+O 세션 고르기, Ctrl+T 세션 트리, Ctrl+P 맥락 보드, Ctrl+F 세션 찾기, Ctrl+G 답 대기 세션으로, Ctrl+N 새 세션, Ctrl+R 코어 다시 붙기, Ctrl+Q 나가기. 자동완성 메뉴가 열려 있으면 ↑↓ 고르기, Enter 넣기(고른 줄이 있을 때), Esc 닫기. 흐린 글이 있으면 Tab은 받기. 사용자 tmux가 prefix 없이 잡는 키(Ctrl+h/j/k/l, Ctrl+\\, Ctrl+Shift+h/l/c)는 쓰지 않는다. 플러그인이 없거나 고장 났을 때 쓰는 모드 없는 최소판이다 (ADR-0016)

## 하지 않는 것

- 에이전트 프로세스 소유 (코어가 맡는다. UI를 꺼도 에이전트는 계속 돈다)
- LLM API 호출, 로그인 토큰 다루기

## 남은 결정

- ~~구현 언어와 TUI 프레임워크~~ → Rust, ratatui + crossterm (ADR-0006)
- ~~코어와의 통신~~ → JSON-RPC 유지, `porchr`의 `proto`·`client` crate를 쓴다 (ADR-0012, 2026-11-02)

## 참고

- Toad (AGPL-3.0): 블록 목록 구조와 스트리밍 Markdown 방식을 참고한다. 코드는 가져오지 않는다
- TUI UX 원칙: lazygit VISION.md, clig.dev
