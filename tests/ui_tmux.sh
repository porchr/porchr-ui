#!/bin/bash
# porchr-ui를 tmux 안에 실제로 띄우고 키를 보내 본다 (가짜 claude, 사용량 없음).
# 사용자의 tmux 서버·설정은 건드리지 않는다: 따로 소켓(-L)을 쓰고 설정 파일은 읽지 않는다(-f /dev/null).
# 코어는 옆 저장소(../porchr)의 바이너리를, 기본 플러그인은 옆 저장소(../porchr-nvim)를, 화면 묶음은 옆 저장소(../porchr-code)를 시험용 데이터 폴더에 깔아서 쓴다.
# 확인: 여러 턴(UI로), 답 창(↑↓·숫자·Enter, 거절 이유, 글자+Enter 막기), 질문(AskUserQuestion), 계획 승인(ExitPlanMode),
#       사용자 tmux와 비슷한 설정의 tmux에서 답 창 키(↑↓·Ctrl+N/P·숫자·Enter·Esc), 중단(Ctrl+X), UI를 껐다 켜도 기록과 에이전트가 남음, Ctrl+C는 입력만 지움, 블록 이동, 새 세션,
#       코어가 다시 뜨면 저절로 다시 붙기, Ctrl+R, 턴 도중 코어가 죽었을 때, porchr-nvim, 한글 자모,
#       플러그인 찾기(설치된 기본 플러그인, --no-plugins, [ui] plugins, API 버전이 다른 플러그인, --plugin),
#       창 이동(패인 표시 @pane-is-vim), 입력창 숨기기, 세션 트리(트리 키, 지우기 확인 창, 다른 곳에서 지운 세션, 좁은 화면, 띄운 폴더 아래 ↔ H, h l za, Ctrl+d·Ctrl+u,
#       트리 y 세션 id 복사, 세션 찾기에 세션 id 앞자리, Space fN·트리 A 폴더 골라 새 세션),
#       입력창 vim 편집(이동·연산자·showcmd·실행 취소·visual·붙이기, nvim 기본 동작이 터미널 키로 닿는지),
#       본문 읽기 전용 버퍼(글자 커서, [[ 블록, } 블록 안 문단, yy·V·Y 복사, 감긴 문단은 한 줄, 읽기 전용),
#       찾기·턴 점프·마크·$EDITOR(/ 찾기 줄, n W, Esc 칠하기 끄기, [t ]t, m ' '', Ctrl+G로 화면 넘기기·:cq),
#       테마·아이콘([ui] theme·icons, 24비트 바탕, nerd 글리프, Space uC 미리 보기·되돌리기·정하기, 도는 아이콘·에이전트 줄 아래 한 줄),
#       자동완성(슬래시 명령 설명·인자 힌트·설명 창, 첫 질문 전 기억한 목록, 글 가운데 스킬, 흐린 낱말·다음 질문 추천과 Tab, blink.cmp 키),
#       세션 찾기(Space sg 창, Ctrl+T 범위, Enter로 다른 세션의 그 블록·/ 찾는 글, 서브에이전트, Space sw, --seq, 내장 Ctrl+F)
#       처음 실행 창(셋의 순서·Claude Code 경고·처음엔 고른 줄 없음, Esc는 기억하지 않음, 켤 때 만든 세션도 답을 씀, Space ap, porchr setup과 같은 답),
#       사용자 init.lua(플러그인 뒤에 읽기, --no-plugins, 고장 나면 빼고), 한·중·일 입력기(porchr.on_ui와 porchr-nvim 안내서의 macism 예),
#       설치(실행 파일 옆 share의 플러그인, 깐 porchr와 도는 코어의 판 차이), NFD 한글(그릴 때만 완성형), 기본값 tmux(한글·줄바꿈 키·Esc·Shift+Enter·passthrough),
#       /clear 새 세션(보던 화면이 옮겨 감, 앞뒤 이어짐 줄 Enter)
#       세션 우편함 화면(session_spawn 블록의 sub 줄·Enter, 도는 sub 줄·Space as, 받은 글·끝 보고 줄 Enter, 트리 우편함 수, 잡아 둔 글 답 창)
#       흐름 화면(사용자의 문 답 창·고쳐서 승인은 $EDITOR, 다음 단계로 따라가기, 앞뒤 단계 이어짐 줄 Enter, 앞 단계 보고 줄, Space af 흐름 보기, 트리 단계 표시, Space ah 직접 넘기기)
#       Claude Code 자체 세션끼리 메시지(다른 Claude 세션의 글로 연 턴의 받은 글 줄, [t로 그 턴 처음, Enter로 에이전트가 받은 글 그대로)
#       대화 창 위 여백(porchr-ui#1: transcript_padding_top = 1이면 가운데 칸 맨 위 줄만 비고 트리는 위 끝까지)
#       사용량 한도 자동 이어 가기(기다리는 줄과 취소 키, 이어 간 줄, 보낸 글은 그리지 않는다, [t로 그 턴 처음, Space ac로 취소)
#       트리 이름·차례·세션 정보(트리 r 이름 바꾸기, <A-j> <A-k> 같은 폴더 안 자리 맞바꾸기와 코어 차례, <leader>bc, 비우고 Enter면 자동 이름)
#       Claude Code 제어 요청(@ 경로 창과 Enter, 입력창 Shift+Tab 다음 권한 모드·건너뛰기, 첫 턴 뒤 CLI 제목)
#       머리줄·구독 사용량·투명(Claude Code 상태줄 모양의 머리줄과 남은 시간 색, 다른 세션의 턴으로 바뀌는 한도, Space au 창, [ui] transparent)
#       에이전트 세션 이어받기·fork(Space fa 이어받기 창, 앞 대화 블록, 충돌 창 n·f·y, 친 id, Space bf·트리 c fork와 이어짐 줄, 막힌 질문을 fork해서 보내기)
#       세션 표시(porchr-ui#9·porchr#10·porchr-ui#7: 머리줄 권한 글리프·세션 id·색, 세션 정보·구독 사용량 창 j k q, 이어받기·fork 아이콘 ⤷ ⑂·세션 정보 출처 줄)
#       대화 창 링크(porchr-ui#10: 링크 글·(주소)·맨 주소·표 안 링크 글의 OSC 8, 두 줄로 나뉜 링크는 한 id, 화면이 밀려도 그 칸에만, never)
#       Lua 패널(플러그인 API 3: 시험 플러그인의 붙은 창·떠 있는 고르기 창·배치 함수·창 키맵·글 받는 줄·Ctrl+hjkl, 좁으면 떠 있는 창),
#       고장 난 플러그인 하나(그것만 빼고 앞뒤 플러그인은 돈다),
#       버튼(마우스 기본 켬, 누르면 등록한 동작·Lua 함수, 이름표 default, porchr.system, porchr.style), 타이머(1초마다 바뀌는 패널)
#       화면 묶음(테마는 porchr-code theme 플러그인, --no-plugins면 테마도 없다, 실행 파일 옆 share의 묶음)
#       세션 트리는 화면 플러그인(내장 Ctrl+T도 등록한 tree.toggle, 트리 플러그인을 끄면 알리기만), 세션 500개 트리(키 반응 시간)
#       머리줄·진행 줄·바닥 줄은 화면 플러그인(statusline을 끄면 엔진의 최소 상태 한 줄), 트리 켜기 버튼(머리줄 왼쪽 끝 ◧)
#       대화 창 꾸미기 고리(시험 플러그인의 머리표·접힌 줄·도구 요약·턴 끝 줄, 기본 턴 끝 줄은 porchr-code transcript, 끄면 엔진 최소 줄)
#       엔진 창 틀·턴 끝 알림(시험 플러그인의 입력창·대화 창 틀, 입력창 제목의 모드는 porchr-code statusline·끄면 엔진 최소 제목, 턴 끝 벨은 porchr-code notify)
#       normal 조작(porchr-code keymap, 모드 없는 입력·Claude Code 키·Ctrl+X 묶음, 화면 플러그인의 normal 키), 처음 실행 창의 조작 고르기(다시 읽기·[ui] plugins가 이긴다·최소판)
#       세션 지우기를 뒤에서(porchr#25: 30개를 지우는 동안 키, 지우는 중 아이콘·흐린 이름, 그 줄로 바꾸기는 알림만, 고르기 창 아이콘)
#       보낸 글 불러오기(porchr#26: Ctrl+P/N·쓰던 글·고친 글·자동완성 창, <leader>si 찾기 창의 범위·거르기·넣기, normal 조작 ↑↓·Ctrl+R)
#       멈춘 턴의 글을 입력창으로(porchr#27: 생각만 나온 턴을 빈 입력창에서 멈추면 대화 창에서 빼고 입력창에, 다시 그리기·세션 바꾸기·다시 띄우기, 그대로 두는 때)
#       세션 고르기 창 폴더 묶기(porchr-code#1), 트리 지금 세션 줄 바탕(porchr-code#2: 포커스와 상관없이, 커서 줄이 이긴다, 테마 둘), 세션 정보 창 토큰(porchr#28: 모델마다·sub 합·옛 판)
#       그림(porchr#24: 떠 있는 창 안 그림의 자리 글자·덮인 칸·never면 빈 상자, 대화 글이 비켜 흐르는 그림 상자·오른쪽·왼쪽·대화 처음·끝, 소리)
#       입력창 그림(porchr#30: 경로 붙여 넣기·끌어 놓기·클립보드 Alt+V·Ctrl+V → [Image #N], 보낸 글의 그림 블록·세션 폴더 images/, 대화 창 그림 한 줄·상자)
#       질문 그림 갤러리(porchr#35: 첫 그림만 상자, 그림 줄 누르기·Enter로 갤러리, ←/→·h/l, Esc·q, normal 조작 Enter, never면 경로 알림)
#       마우스(porchr-ui#11: 클릭 커서·끌어 고르기 VISUAL과 normal 조작의 놓을 때 복사·두 번 낱말·세 번 줄·바퀴 포커스와 세 줄·고르기 창 밖·on_click 단추·트리 두 번 열기)
#       tmux 안 글 아래 그림(porchr-ui#21: 빈 칸 하나의 닻 자리 글자, 창 글은 그대로, 덮이면 닻이 옮음, 치우면 없음, never)
#       화면 배경(porchr#36: 플러그인 화면 배경의 닻·창 글은 그대로·치우기, 설정 파일 [ui.background]가 플러그인을 이긴다·설정만으로도, 모르는 값은 알림)
#       Claude Code 로그인(porchr#6: Space al·Ctrl+X L로 화면을 넘겨 porchr login, Enter로 돌아오기, 0이 아니면 알림)
#       링크 칸 클릭(porchr#37: Ctrl+클릭으로 링크 글·(주소)·표 안·두 줄 링크·플러그인 조각 link를 연다, 두 번 누르기·끌기·덮인 칸·click 조각은 아니다, porchr#38 gx는 링크 글 위에서도)
#       에이전트 CLI 상태(porchr#43: 로그인 안 됨이면 붙을 때 주의 알림·모델 창 로그인 안내·Enter로 porchr login 뒤 목록, claude를 찾지 못하면 주의 알림·모델 창 안내·띄우지 못한 글)
#       창 나누기·canvas buffer·buffer 목록(porchr#46: Space ff canvas 고르기 창·대화 옆 window·buffer 줄·파일이 바뀌면 다시 그리기·H L·Space bd·Space |·<C-w>o·Space Space·Space ,, normal Ctrl+X e·Tab·q)
#       welcome·글 속 경로(porchr#46: 세션 없이 켜기·첫 글이 띄운 폴더에 새 세션·gf·canvas 안 상대 링크·<C-w>f·.md가 아니면 알림·마지막 세션 빼기와 마지막 window 닫기는 welcome)
#       탭(porchr#46: 새 탭은 welcome·탭마다 지금 세션과 세션 트리·gt gT·buffer 줄 탭 번호·트리 t·Ctrl+T·<C-w>gf 새 탭·마지막 window를 닫으면 탭 닫기·다른 탭 닫기·normal Ctrl+X + { } 1~9 x)
#       캔버스(porchr#47: 캔버스 밖 .md는 gf·고르기 창에 없음, 에이전트가 쓴 캔버스 알림 canvas_open notify·Space fc·split below·tab, 보이면 다시 그리기만)
#       스크롤바(porchr-ui#38: 스크롤하는 동안만 맨 오른쪽 칸에, 새 글을 따라갈 때는 없음, 끄기)
#       휴지통 창(porchr#66: Space ft·Ctrl+X z, 확인 창을 거쳐 영구히 지우기, 되살리기, 비우기)
#       화면 도구(porchr#53: 에이전트가 ui_open으로 캔버스·다른 세션을 오른쪽·아래·새 탭에, ui_view, 포커스·지금 탭·보내는 세션은 그대로)
# 실행: bash tests/ui_tmux.sh   (먼저 이 저장소와 ../porchr에서 cargo build). 장면 몇 개만: bash tests/ui_scene.sh --list
set -euo pipefail
# tests/ui_scene.sh는 고른 장면으로 만든 스크립트와 바이너리 사본을 임시 폴더에서 돌리며 둘을 준다
UI_ROOT="${PORCHR_UI_ROOT:-$(cd "$(dirname "$0")/.." && pwd)}"
CORE="$(cd "$UI_ROOT/../porchr" && pwd)"
NVIM="$(cd "$UI_ROOT/../porchr-nvim" && pwd)"
CODE="$(cd "$UI_ROOT/../porchr-code" && pwd)"
BIN="$CORE/target/debug/porchr"
UI="${PORCHR_UI_BIN:-$UI_ROOT/target/debug/porchr-ui}"
[ -x "$BIN" ] || { echo "코어 바이너리가 없다: $BIN (../porchr에서 cargo build)"; exit 1; }
[ -x "$UI" ] || { echo "porchr-ui 바이너리가 없다: $UI (cargo build)"; exit 1; }
# 임시 폴더 (코어 저장소의 tests/test_tmp.sh): 다 지나면 지우고(아래 cleanup) 실패하면 남긴다. 앞 회차가 SIGKILL로 끊겨(trap이 돌지
# 않아) 남긴 시험 코어는 먼저 끈다 (그 회차를 돌린 셸이 없는 폴더만)
. "$CORE/tests/test_tmp.sh"
# 끊긴 회차의 tmux 서버도 끈다 (그 안의 porchr-ui는 코어가 꺼져도 다시 붙기를 기다리며 남는다). 서버 이름은 그 회차의 셸 pid로 짓는다 (아래)
test_tmp_on_stale() {
  local n
  for n in "porchr-uitest-$2" "porchr-uitest-ext-$2" "porchr-uitest-nav-$2"; do
    tmux -L "$n" kill-server >/dev/null 2>&1 || true
    rm -f "${TMUX_TMPDIR:-/tmp}/tmux-$(id -u)/$n"
  done
}
TMP="$(test_tmp_new porchr-uitest "$BIN")"
# 링크를 푼 자리로: macOS의 /tmp·/var는 링크라, 화면과 기록에 보이는 경로(푼 것)가 $TMP와 달라진다
TMP="$(cd "$TMP" && pwd -P)"
SANDBOX="$TMP/sandbox"; mkdir -p "$SANDBOX"
export LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8
export PORCHR_SOCKET="$TMP/core.sock" PORCHR_STATE_DIR="$TMP/state" PORCHR_CONFIG="$TMP/config.toml" PORCHR_DATA_DIR="$TMP/data"
# 코어 설정 [core] on_ui_quit: porchr-ui가 띄운 코어도 마지막 porchr-ui를 닫으면 남긴다 (keep). 장면들이 porchr-ui를 닫은 뒤 같은 코어에
# 다시 붙거나 코어에서 계속 돈 것을 본다. 기본 drain과 stop은 "닫을 때 코어" 장면이 본다
CORE_KEEP='[core]\non_ui_quit = "keep"\n'
# 화면 시험은 한국어로 (lang이 없으면 영어). 설정을 쓸 때마다 맨 위에 둔다 (KO는 [core] 표로 끝난다: 뒤에 붙이는 것은 표 머리부터)
KO='lang = "ko"\n'"$CORE_KEEP"
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_CLAUDE_BIN="$CORE/tests/fake_claude.py"
# 코어가 뜰 때의 확인이 사용자의 grok·agy·codex를 띄우지 않게 (코어의 e2e_grok.sh·e2e_antigravity.sh·e2e_codex.sh가 본다)
export PORCHR_GROK_BIN=/no-such-dir/grok PORCHR_ANTIGRAVITY_BIN=/no-such-dir/agy PORCHR_CODEX_BIN=/no-such-dir/codex
# HOME은 빈 시험 폴더로: 코어는 claude를 이어 가기 전에 Claude Code 기록(claude가 보는 HOME/.claude)에 그 대화가 있는지, 다른 곳에서
# 열려 있는지 본다 (이어받기·fork). 진짜 ~/.claude를 읽으면 가짜 세션은 기록이 없어 이어 가지 못한다 (기록 폴더가 없으면 "모름"으로 띄운다)
export HOME="$TMP/home"; mkdir -p "$HOME"
# 가짜 claude가 턴마다 내는 rate_limit_info (5시간 비율, 7일 비율). 풀리는 때는 시험을 시작한 때부터 3시간 30분·3일 4시간 30분 뒤 (30분 안에 끝나면 남은 시간 글이 3h…m·3d4h)
NOW="$(date +%s)"
usage_file() {
  printf '{"status":"allowed","resetsAt":%s,"rateLimitType":"five_hour","overageStatus":"rejected","overageDisabledReason":"org_level_disabled_until","isUsingOverage":false,"unifiedWindows":{"five_hour":{"utilization":%s,"resetsAt":%s,"status":"allowed"},"seven_day":{"utilization":%s,"resetsAt":%s,"status":"allowed"}}}' \
    $((NOW + 12600)) "$1" $((NOW + 12600)) "$2" $((NOW + 275400)) > "$TMP/fake-usage.json"
}
usage_file 0.09 0.22
export PORCHR_FAKE_USAGE_FILE="$TMP/fake-usage.json"
# y d c x가 사용자의 시스템 클립보드를 덮지 않게 (porchr-nvim은 clipboard = "unnamedplus")
export PORCHR_UI_CLIPBOARD=off
# UI가 코어를 띄울 때(Ctrl+R) 같은 폴더에 porchr가 없으면 PATH에서 찾는다. 개발 중에는 저장소가 달라서 PATH 앞에 둔다
export PATH="$CORE/target/debug:$PATH"
TM=(tmux -u -L "porchr-uitest-$$" -f /dev/null)

TM_DEFAULT=("${TM[@]}")
TM_EXT=(tmux -u -L "porchr-uitest-ext-$$" -f "$TMP/tmux-ext.conf")
# tmux는 -L 서버를 끝내도 소켓 파일을 남긴다. 시험 서버의 것만 지운다
TMUX_SOCK_DIR="${TMUX_TMPDIR:-/tmp}/tmux-$(id -u)"
# 시험 코어 하나를 끈다: porchr stop을 5초까지 기다리고, 넘으면(받기만 하고 답하지 않는 코어) 그 소켓을 쥔 프로세스를 끝낸다
# (앞 회차 정리 test_tmp_sweep과 같다: 끝낼 때 trap이 멈추지 않게)
stop_core_at() {
  local sp i
  PORCHR_SOCKET="$1" "$BIN" stop >/dev/null 2>&1 &
  sp=$!
  for i in $(seq 1 50); do kill -0 "$sp" 2>/dev/null || break; sleep 0.1; done
  if kill -0 "$sp" 2>/dev/null; then
    kill "$sp" 2>/dev/null || true
    lsof -t -- "$1" 2>/dev/null | xargs kill 2>/dev/null || true
  fi
  wait "$sp" 2>/dev/null || true
}
cleanup() {
  "${TM_DEFAULT[@]}" kill-server >/dev/null 2>&1 || true
  "${TM_EXT[@]}" kill-server >/dev/null 2>&1 || true
  tmux -L "porchr-uitest-nav-$$" kill-server >/dev/null 2>&1 || true
  rm -f "$TMUX_SOCK_DIR/porchr-uitest-$$" "$TMUX_SOCK_DIR/porchr-uitest-ext-$$" "$TMUX_SOCK_DIR/porchr-uitest-nav-$$"
  # 장면마다 제 소켓(PORCHR_SOCKET)으로 바꾼다: 장면을 골라 돌리면(ui_scene.sh) 앞 소켓의 코어를 끄는 장면이 빠져 그 코어가 남고, 이 폴더를
  # 지우면 소켓도 없어져 다음 회차가 끄지 못한다 (porchr-ui가 띄운 코어는 `porchr daemon`이라 폴더 이름으로 찾을 수도 없다, porchr-ui#26).
  # 이 회차의 소켓마다 끈다 (지금 소켓도 이 폴더 안이다)
  local s
  for s in "$TMP"/*.sock; do
    if [ -S "$s" ]; then stop_core_at "$s"; fi
  done
  # 다 지났으면 임시 폴더를 지운다 (빌드 산출물·상태 폴더가 돌 때마다 쌓여 디스크를 채웠다). 실패하면 남겨 둔다 (화면·기록을 본다)
  test_tmp_done "$TMP" "${UI_TMUX_PASSED:-}"
}
trap cleanup EXIT
screen() { "${TM[@]}" capture-pane -t ui -p 2>/dev/null || echo "(UI 없음)"; }
fail() { echo "FAIL: $*"; echo "--- 화면"; screen; echo "--- core.log"; tail -5 "$TMP/state/logs/core.log" 2>/dev/null; exit 1; }
pass() { echo "  ok  $*"; }
# 글 $1이 든 첫 줄에 글자색이 있나. 줄 번호와 색을 **한 번 뜬 화면**에서 본다: 따로 뜨면 그사이 메뉴가 줄어 줄이 움직였을 때 다른 줄을 본다
row_colored() {
  local s n
  s="$("${TM[@]}" capture-pane -t ui -p -e 2>/dev/null)" || return 1
  n="$(sed $'s/\x1b\\[[0-9;:]*m//g; s/\x1b\\]8;[^\x1b]*\x1b\\\\//g' <<<"$s" | grep -n -- "$1" | head -1 | cut -d: -f1)" || return 1
  [ -n "$n" ] && sed -n "${n}p" <<<"$s" | grep -qE $'\e''\[([0-9]+;)*(3[0-7]|38|9[0-7])[;m]'
}
# 따로 쓰는 상태 폴더에도 처음 실행 답을 둔다 (창이 뜨지 않게. 코어를 띄우는 porchr setup 대신 파일을 옮긴다:
# 몇 구역은 코어가 띄울 때의 환경을 먼저 정한다)
answered() { mkdir -p "$PORCHR_STATE_DIR"; cp "$TMP/state/setup.json" "$PORCHR_STATE_DIR/setup.json"; }
has() { local s; s="$(screen)"; grep -q -- "$1" <<<"$s"; }
# 임시 폴더 경로가 든 글은 화면 폭에서 접히는 자리가 경로 길이에 따라 달라진다 ($TMPDIR는 돌리는 곳마다 다르다: macOS 기본은 49글자). 그런 글은
# 접힌 것을 편 화면에서 찾는다: 창마다(테두리·가름 줄 사이) 줄을 잇고 빈칸을 모두 뺀다. 찾는 글도 빈칸을 뺀다
flat() { screen | python3 -I -c 'import re, sys, unicodedata as u
SEP = "│┌┐└┘├┤┬┴┼"
runs, open_ = [], {}
for l in sys.stdin.read().split("\n"):
    at, x = [], 0
    for c in l:
        if c in SEP:
            at.append(x)
        x += 2 if u.east_asian_width(c) in "WF" else 1
    parts = re.split("[" + SEP + "]", l)
    at = [None] + at + [None]
    now = {(at[i], at[i + 1]): t for i, t in enumerate(parts)}
    for k, t in now.items():
        if k not in open_:
            open_[k] = len(runs)
            runs.append("")
        runs[open_[k]] += "".join(t.split())
    # 테두리가 끊긴 창은 끝났다
    open_ = {k: n for k, n in open_.items() if k in now}
print("\n".join(runs))'; }
has_flat() { local s; s="$(flat)"; grep -q -- "${1// /}" <<<"$s"; }
wait_flat() { for _ in $(seq 1 100); do has_flat "$1" && return 0; sleep 0.1; done; return 1; }
# 색까지 든 화면
sgr() { "${TM[@]}" capture-pane -t ui -p -e 2>/dev/null; }
# 답 창은 뜬 뒤 0.3초 동안 확정을 받지 않는다 (ask.rs SETTLE). 그래서 창이 뜨면 조금 기다렸다가 누른다
settle() { sleep 0.4; }
count() { local s; s="$(screen)"; grep -c -- "$1" <<<"$s" || true; }
wait_for() { for _ in $(seq 1 100); do has "$1" && return 0; sleep 0.1; done; return 1; }
wait_for_gone() { for _ in $(seq 1 100); do has "$1" || return 0; sleep 0.1; done; return 1; }
# 에이전트 줄(진행 줄)의 도는 아이콘 (아무 칸이나) + 하는 일. 설정 lang과 상관없이 영어 하나 ("Thinking…", "Writing…", "Running a tool…", porchr#8)
SPIN='^  [⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏] [A-Z][a-z ]*…'
# 턴 끝 줄 (Claude Code 모양 `✻ Worked for 3s · done 3:10 AM`, 영어 하나)
TE='✻ Worked for '
wait_count() { for _ in $(seq 1 100); do [ "$(count "$1")" -ge "$2" ] && return 0; sleep 0.1; done; return 1; }
# 터미널 커서의 줄 (0부터), 글이 처음 보이는 화면 줄 (1부터)
cur_y() { "${TM[@]}" display -p -t ui '#{cursor_y}'; }
cur_x() { "${TM[@]}" display -p -t ui '#{cursor_x}'; }
# 터미널 커서가 보이나 (1이면 보인다)
cur_shown() { "${TM[@]}" display -p -t ui '#{cursor_flag}'; }
line_of() { screen | grep -n -- "$1" | head -1 | cut -d: -f1; }
# 화면 글 $1(그대로 맞대기)이 처음 보이는 칸: "칸 줄" (SGR 1006: 1부터, 넓은 글자는 두 칸). $2는 그 글 안 몇째 글자(0부터)
pos_of() {
  local row
  row="$(screen | grep -nF -- "$1" | head -1 | cut -d: -f1)"
  [ -n "$row" ] || return 1
  screen | sed -n "${row}p" | python3 -I -c 'import sys, unicodedata
l = sys.stdin.read(); i = l.index(sys.argv[1]) + int(sys.argv[2])
print(1 + sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in l[:i]), sys.argv[3])' "$1" "${2:-0}" "$row"
}
at() { MX=""; MY=""; read -r MX MY <<<"$(pos_of "$@")" || true; [ -n "$MX" ] || fail "누를 글이 없다: $1"; }
# 마우스 바이트 (SGR 1006): 단추 번호(0 왼쪽·1 가운데·2 오른쪽, +32 끌기, +16 Ctrl·+8 Alt, 64·65 바퀴 위·아래) 칸 줄 M(누르기·끌기·바퀴)|m(떼기)
m_send() { keys -l $'\e[<'"$1;$2;$3$4"; }
click() { m_send 0 "$1" "$2" M; m_send 0 "$1" "$2" m; }
# 머리줄 (porchr-ui#9): 오른쪽이 `<권한 글리프 모드> · <세션 id 8자> · <상태> · … · <세션 이름>`(이름이 없으면 이름 칸이 빈다). 트리가 열려 있으면 그 칸 안
HDR_RE='[0-9a-f]{8} · (idle|running|awaiting_permission|exited|unknown)'
header_line() { screen | grep -E -- "$HDR_RE" | tail -1; }
header_row() { screen | grep -nE -- "$HDR_RE" | tail -1 | cut -d: -f1; }
wait_header() { for _ in $(seq 1 100); do [ -n "$(header_line)" ] && return 0; sleep 0.1; done; return 1; }
hdr_has() { header_line | grep -qF -- "$1"; }
wait_hdr() { for _ in $(seq 1 100); do hdr_has "$1" && return 0; sleep 0.1; done; return 1; }
# 세션의 보이는 이름 (porchr ls의 "이름", 없으면 id 8자). 머리줄이 그 세션인가
label_of() { local t; t="$("$BIN" ls | grep "^$1" | sed -n 's/.*  "\(.*\)".*/\1/p')"; if [ -n "$t" ]; then echo "$t"; else echo "${1:0:8}"; fi; }
# 이름은 남는 칸만큼 줄어든다: 칸이 모자라면 이름 칸은 아이콘까지 합쳐 8칸이고 넘치는 글은 …다. 이어받은 세션·fork한 세션은 이름 앞에 아이콘
# (⤷ ⑂ + 빈칸 = 2칸, porchr#10). 그래서 아이콘이 없으면 앞 7칸, 있으면 앞 5칸으로 맞댄다 (넓은 글자는 2칸: 한글 이름은 2~3글자,
# porchr-ui#15). 이름이 없는 세션은 세션 id 8자 (권한 모드 바로 뒤, 모드를 모르면 맨 앞, porchr-ui#9)
# 앞에서 7칸·5칸에 드는 만큼 (두 줄)
name_heads() { python3 -I -c 'import sys, unicodedata as u
def head(s, n):
    w, o = 0, ""
    for c in s:
        cw = 2 if u.east_asian_width(c) in "WF" else 1
        if w + cw > n:
            break
        w, o = w + cw, o + c
    return o
print(head(sys.argv[1], 7)); print(head(sys.argv[1], 5))' "$1"; }
on_header() {
  local l h7 h5; l="$(label_of "$1")"; { IFS= read -r h7; IFS= read -r h5; } < <(name_heads "$l")
  # 자르지 못했으면(python 실패) 아무 머리줄에나 맞지 않게
  [ -n "$h7" ] && [ -n "$h5" ] || return 1
  hdr_has " · $h7" || hdr_has "⤷ $h5" || hdr_has "⑂ $h5" || hdr_has "${l:0:8} · "
}
wait_session() { for _ in $(seq 1 100); do on_header "$1" && return 0; sleep 0.1; done; return 1; }
keys() { "${TM[@]}" send-keys -t ui "$@"; }
text() { "${TM[@]}" send-keys -t ui -l "$1"; }
# 시작 화면에서 세션 없이 welcome으로 (porchr-nvim): 나누면 새 window가 welcome이고, 시작 화면 window는 닫는다. 시작 화면의 n은 새 세션을 만든다
to_welcome() { keys C-w; text "v"; wait_flat "세션을 연다" || return 1; keys C-w; text "o"; wait_for_gone "Restore"; }
# 바깥(터미널)의 Claude Code 기록을 손으로 쓴다 (이어받기·fork 장면, 코어 e2e와 같은 모양). ud_record <id> <시작 폴더> <custom 제목|-> <첫 글> <ai 제목|-> <고친 때(유닉스 초)>
ud_record() {
  python3 -I - "$HOME/.claude" "$@" <<'PY'
import json, os, sys, unicodedata
root, sid, cwd, title, prompt, ai, mtime = sys.argv[1:8]
b = unicodedata.normalize("NFC", os.path.realpath(cwd)).encode("utf-16-le")
name = "".join(chr(u) if u < 128 and chr(u).isalnum() else "-" for u in (int.from_bytes(b[i:i + 2], "little") for i in range(0, len(b), 2)))
d = os.path.join(root, "projects", name)
os.makedirs(d, exist_ok=True)
base = {"sessionId": sid, "cwd": cwd, "isSidechain": False, "entrypoint": "cli", "version": "2.1.325", "gitBranch": "main"}
lines = [{"type": "user", "message": {"role": "user", "content": prompt}, "uuid": "u1", "timestamp": "2026-11-15T01:00:00.000Z", "userType": "external", **base},
         {"type": "assistant", "message": {"role": "assistant", "content": [{"type": "text", "text": "바깥에서 한 답"}]}, "uuid": "u2", "timestamp": "2026-11-15T01:00:05.000Z", **base}]
if ai != "-":
    lines.append({"type": "ai-title", "aiTitle": ai, "sessionId": sid})
if title != "-":
    lines.append({"type": "custom-title", "customTitle": title, "sessionId": sid})
p = os.path.join(d, sid + ".jsonl")
with open(p, "w", encoding="utf-8") as f:
    for l in lines:
        f.write(json.dumps(l, ensure_ascii=False) + "\n")
os.utime(p, (int(mtime), int(mtime)))
PY
}
# UI가 끝나도 화면을 읽을 수 있게 끝난 뒤 잠깐 남겨 둔다
# 시험 창 높이는 대화 창 위 여백(porchr.opt.transcript_padding_top, 기본 1)만큼, 그리고 진행 줄 위 빈 줄(porchr#8)만큼 두 줄 높다:
# 장면의 대화 창 높이는 둘 다 없던 때와 같다 (2026-11-14 여백 기본값을 1로, 2026-11-18 진행 줄 위 빈 줄). 여백 자체는 아래 "대화 창 위 여백"
# 장면과 단위 시험이, 빈 줄은 "대화 창 모양" 장면이 본다.
# 패인의 sh는 porchr-ui와 같은 프로세스 그룹이다 (작업 제어가 없다): 화면을 넘긴 동안(cooked 모드)의 Ctrl+C가 sh도 끄지 않게 trap을 건다
# (무시가 아니라 처리기라 exec한 porchr-ui와 그 자식은 기본 처리 그대로다. 사용자의 셸은 porchr-ui를 따로 작업으로 띄운다)
ui() {
  "${TM[@]}" kill-session -t ui >/dev/null 2>&1 || true
  "${TM[@]}" new-session -d -s ui -x 100 -y 36 -c "$SANDBOX" \
    "trap : INT; env PATH='$PATH' VISUAL='$TMP/fake-editor.sh' EDITOR='$TMP/fake-editor.sh' PORCHR_UI_CLIPBOARD=off PORCHR_SOCKET='$PORCHR_SOCKET' PORCHR_STATE_DIR='$PORCHR_STATE_DIR' PORCHR_CONFIG='$PORCHR_CONFIG' PORCHR_DATA_DIR='$PORCHR_DATA_DIR' ${UI_ENV:-} '$UI' $*; echo '[ui 끝남]'; sleep 60"
  # 세션 없이 켜면 시작 화면 (porchr#79): 머리줄에 세션 id 대신 welcome
  for _ in $(seq 1 100); do [ -n "$(header_line)" ] && return 0; has "welcome" && return 0; sleep 0.1; done
  fail "UI가 떠야 한다 (머리줄)"
}

echo "임시 폴더: $TMP"

# 기본 플러그인과 화면 묶음(porchr-code)을 설치 스크립트처럼 데이터 폴더에 깐다. 그래서 아래 처음부터 있던 시험들은 --no-keymap으로
# 내장 키맵을 쓴다 (화면 묶음은 켠 채: 테마가 porchr-code에 있다. --no-plugins는 아무것도 없는 최소판)
mkdir -p "$PORCHR_DATA_DIR/plugins/porchr-nvim"
cp "$NVIM/porchr-plugin.toml" "$NVIM/init.lua" "$PORCHR_DATA_DIR/plugins/porchr-nvim/"
install_code() {
  local to="$1/porchr-code" d
  mkdir -p "$to"
  cp "$CODE/porchr-bundle.toml" "$to/"
  for d in "$CODE"/*/; do
    [ -f "$d/porchr-plugin.toml" ] && cp -R "${d%/}" "$to/"
  done
  return 0
}
install_code "$PORCHR_DATA_DIR/plugins"

# --- 처음 실행 창: 설정 파일 값도 답도 없으면 켤 때 뜬다. 아래 장면은 모두 답한 뒤에 돈다 ---
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002 PORCHR_FAKE_ARGV_LOG="$TMP/argv-setup.log"
FIRST="claude를 어떤 권한 모드로 띄울까"
ui --no-keymap --cwd "'$SANDBOX'"
wait_for "$FIRST" || fail "답도 설정 파일 값도 없으면 처음 실행 창이 뜬다"
for w in "1\. manual" "2\. auto" "3\. bypass" "sandboxed container/VM" "porchr setup"; do has "$w" || fail "처음 실행 창에 $w"; done
[ "$(line_of '1\. manual')" -lt "$(line_of '2\. auto')" ] && [ "$(line_of '2\. auto')" -lt "$(line_of '3\. bypass')" ] || fail "manual → auto → bypass 순서"
has "❯" && fail "처음에는 고른 줄이 없다 (추천 표시 없음)"
has "Esc 다음에 다시" || fail "답이 없으면 Esc 안내는 다음에 다시"
keys Enter; sleep 0.3
has "$FIRST" || fail "고르지 않은 Enter는 아무것도 하지 않는다"
keys Escape; sleep 0.3
has "$FIRST" && fail "Esc로 닫는다"
[ -e "$TMP/state/setup.json" ] && fail "Esc는 아무것도 기억하지 않는다"
keys C-q; wait_for "\[ui 끝남\]"
pass "처음 실행 창: manual → auto → bypass, bypass 줄에 Claude Code 경고, 처음엔 고른 줄 없음, Esc는 기억하지 않음"
ui --no-keymap --cwd "'$SANDBOX'"
wait_for "$FIRST" || fail "Esc로 닫았으면 다음에 켤 때 다시 묻는다"
keys 2; wait_for "❯ 2\. auto" || fail "2로 auto를 고른다"
keys Up; wait_for "❯ 1\. manual" || fail "↑로 옮긴다"
keys Down; wait_for "❯ 2\. auto" || fail "↓로 옮긴다"
keys Enter; sleep 0.3
has "$FIRST" && fail "Enter로 정하면 닫힌다"
grep -q '"auto"' "$TMP/state/setup.json" || fail "답은 state 폴더에"
text "n"; wait_for "┌ 입력" || fail "시작 화면 n: 새 세션"
text "hi"; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다"
tail -1 "$TMP/argv-setup.log" | grep -q -- '"--permission-mode", "auto"' || fail "답한 뒤 시작 화면 n으로 연 세션은 첫 질문 때 답을 쓴다: $(tail -1 "$TMP/argv-setup.log")"
keys C-q; wait_for "\[ui 끝남\]"
ui --no-keymap --cwd "'$SANDBOX'"
sleep 0.5; has "$FIRST" && fail "답했으면 다시 띄우지 않는다"
keys C-q; wait_for "\[ui 끝남\]"
pass "처음 실행 창: Esc 뒤엔 다시 묻고, 숫자·↑↓·Enter로 정하면 그 뒤 n으로 연 세션은 첫 질문에 --permission-mode auto, 다음엔 안 뜬다"
ui --cwd "'$SANDBOX'"
wait_for "Restore" || fail "시작 화면"
text "n"; wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys Space; text "ap"
wait_for "$FIRST" || fail "Space ap로 처음 실행 창을 다시 연다"
has "2\. auto.*지금" || fail "다시 열면 지금 답을 보인다"
has "❯" && fail "다시 열어도 고른 줄은 없다"
has "Esc 바꾸지 않고 닫기" || fail "답이 있으면 Esc 안내는 바꾸지 않고 닫기 (다시 묻지 않는다)"
keys Escape; sleep 0.3
printf "$KO"'[claude]\ndefault_permission_mode = "plan"\n' > "$PORCHR_CONFIG"
keys Space; text "ap"
wait_for "설정 파일.*plan.*이긴다" || fail "설정 파일 값이 있으면 창 위에 알린다"
keys 1; keys Enter; sleep 0.3
grep -q '"manual"' "$TMP/state/setup.json" || fail "다시 고른 답을 남긴다"
printf "$KO" > "$PORCHR_CONFIG"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" setup --permission-mode auto > /dev/null
ui --cwd "'$SANDBOX'"
wait_for "Restore" || fail "시작 화면"
text "n"; wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys Space; text "ap"; wait_for "2\. auto.*지금" || fail "porchr setup으로 바꾼 답이 창에도 보인다"
keys 1; keys Enter; sleep 0.3
grep -q '"manual"' "$TMP/state/setup.json" || fail "manual로 되돌린다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "Space ap로 다시 고르기 (지금 답, 설정 파일이 이기면 알림), porchr setup과 같은 답"

# --- 여러 턴, 입력창, 블록 이동, 나가기와 다시 켜기 ---
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SID="$("$BIN" new --cwd "$SANDBOX")"
ui "$SID" --no-keymap
has "· NORMAL" && fail "--no-keymap이면 설치된 조작 플러그인을 켜지 않는다"
text "암호는 '바나나'야. 'ok'라고만 답해."; keys Enter
wait_for "$TE" || fail "턴 1이 끝나야 한다"
[ -z "$(screen | sed -n "$(( $(line_of "┌ 입력") - 1 ))p" | tr -d ' ')" ] || fail "idle이어도 대화 창과 입력창 사이는 한 줄 띄운다"
has "❯ 암호는 '바나나'야. 'ok'라고만 답해." || fail "보낸 질문이 한글 그대로 보여야 한다"
has "^  ok" || fail "답 ok가 보여야 한다"
hdr_has "구독" && fail "로그인은 머리줄에 없다 (세션 정보 창)"
hdr_has "ctx 2%" || fail "머리줄에 문맥 사용량(usage_update)이 보여야 한다"
header_line | grep -qE '\| ses 9% \([0-9dhm]+\) \| wk 22% \([0-9dhm]+\)' || fail "머리줄에 5시간·7일 사용률과 남은 시간 (가짜 claude의 rate_limit_event)"
text "암호가 뭐였지? 단어 하나로만 답해."; keys Enter
wait_count "$TE" 2 || fail "턴 2가 끝나야 한다"
has "^  바나나" || fail "답 바나나가 보여야 한다"
pass "UI에서 질문 → 답이 그려지고, 둘째 턴도 앞 대화를 기억. 상태줄에 문맥·사용률"

text "첫 줄"; keys M-Enter; text "둘째 줄"
wait_for "│둘째 줄" || fail "Alt+Enter로 줄을 바꿔야 한다"
keys C-c; sleep 0.3
has "첫 줄" && fail "Ctrl+C는 입력을 지워야 한다"
LS="$("$BIN" ls)"; grep "$SID" <<<"$LS" | grep -q " idle " || fail "Ctrl+C가 에이전트에 닿으면 안 된다: $LS"
pass "Alt+Enter 줄바꿈, Ctrl+C는 입력만 지우고 에이전트는 그대로"

keys Tab; wait_for "↑↓ 블록" || fail "Tab으로 대화 창에 가야 한다"
has "▌ $TE" || fail "대화 창에 들어가면 마지막 블록이 골라져야 한다"
keys Up; keys Up; sleep 0.2
has "▌ ❯ 암호가 뭐였지?" || fail "↑로 블록을 옮겨야 한다"
keys Escape; wait_for "Enter 보내기" || fail "Esc로 입력창에 돌아와야 한다"
pass "Tab·↑↓·Esc로 대화 창의 블록을 오간다"

keys C-q
wait_for "\[ui 끝남\]" || fail "Ctrl+Q로 UI가 끝나야 한다"
has "에이전트는 코어에서 계속 돈다" || fail "나갈 때 안내가 보여야 한다"
LS="$("$BIN" ls)"; grep "$SID" <<<"$LS" | grep -q " idle " || fail "UI를 꺼도 세션은 살아 있어야 한다: $LS"
grep -q "세션 $SID: 에이전트 끝남" "$TMP/state/logs/core.log" && fail "UI를 꺼도 claude 프로세스는 돌아야 한다"
ui "${SID:0:8}" --no-keymap
wait_for "^  바나나" || fail "다시 켜면 그동안의 기록이 보여야 한다"
pass "UI를 꺼도 에이전트는 돌고, 다시 켜면(앞 8글자로) 기록이 그대로 보인다"
keys C-q; wait_for "\[ui 끝남\]"

# --- 권한: 답 창 (↑↓·숫자·Enter, 거절 이유, 글자+Enter 막기) ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/permission_stdio.jsonl"
SID2="$("$BIN" new --cwd "$SANDBOX")"
ui "$SID2" --no-keymap
text "target.txt 파일의 내용을 정확히 allowed 한 단어로 바꿔줘."; keys Enter
wait_for "❯ 1. 허용" || fail "답 창이 떠야 한다 (처음 선택은 허용)"
has "쓸 내용: allowed" || fail "무엇을 쓰려는지 보여야 한다"
has "2. 이번 세션 동안 편집은 묻지 않기" || fail "세션 동안 답에 무엇을 묻지 않는지 보여야 한다"
has "awaiting_permission" || fail "상태줄이 awaiting_permission이어야 한다"
has "새 내용 1줄" || fail "Write 도구 블록에 diff 요약이 보여야 한다"
settle
text "ㅛ"; keys Enter; sleep 0.3
has "글자 키는 답이 아니다" || fail "한글 ㅛ+Enter는 답이 되지 않고 안내해야 한다"
has "기다리는 중" || fail "ㅛ+Enter로 답하면 안 된다"
keys Enter
wait_for "→ 허용 (porchr-ui)" || fail "Enter로 처음 선택(허용)을 골라야 한다"
wait_for "$TE" || fail "허용 뒤 턴이 끝나야 한다"
has "✓ Write" || fail "허용한 도구는 끝난 표시(✓)여야 한다"
text "이번엔 target.txt 내용을 denied 한 단어로 바꿔줘."; keys Enter
wait_for "쓸 내용: denied" || fail "두 번째 답 창이 떠야 한다"
settle
keys 4; wait_for "거절 이유" || fail "4로 거절 이유 쓰기"
text "다른 파일로 해"; keys Enter
wait_for "→ 거절 (porchr-ui) 다른 파일로 해" || fail "거절 이유가 같이 가야 한다"
wait_count "$TE" 2 || fail "거절 뒤 턴이 끝나야 한다"
has "✗ Write" || fail "거절된 도구는 실패 표시(✗)여야 한다"
grep -q '"behavior":"deny","message":"다른 파일로 해"' "$TMP/state/sessions/$SID2/raw.jsonl" || fail "claude에 거절 이유를 보내야 한다"
pass "답 창: Enter 허용, 4 거절하고 이유 쓰기, 한글 ㅛ+Enter는 답이 아님. 도구 블록에 상태와 diff 요약"
keys C-q; wait_for "\[ui 끝남\]"

# --- 질문 (AskUserQuestion) ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/ask_user_question.jsonl"
SIDQ="$("$BIN" new --cwd "$SANDBOX")"
ui "$SIDQ" --no-keymap
text "좋아하는 색을 물어봐"; keys Enter
wait_for "Claude의 질문" || fail "질문 창이 떠야 한다"
has "1. 빨강  빨간색" || fail "답과 설명이 보여야 한다"
has "3. 직접 쓰기…" || fail "직접 쓰기가 있어야 한다"
settle
keys Down; keys Enter
wait_for "색상: 파랑" || fail "↓ Enter로 파랑을 골라야 한다"
has "→ 답함 (porchr-ui)" || fail "누가 답했는지 보여야 한다"
wait_for "$TE" || fail "답한 뒤 턴이 끝나야 한다"
grep -q '"answers":{"좋아하는 색은 무엇인가요?":"파랑"}' "$TMP/state/sessions/$SIDQ/raw.jsonl" || fail "claude에 answers를 보내야 한다"
pass "질문: 답 창에서 고르면 claude에 answers로 가고, 대화에 질문과 답이 남는다"
keys C-q; wait_for "\[ui 끝남\]"

# --- 계획 승인 (ExitPlanMode) ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/exit_plan_mode.jsonl"
SIDP="$("$BIN" new --cwd "$SANDBOX")"
ui "$SIDP" --no-keymap
text "계획을 세워"; keys Enter
wait_for "계획 승인" || fail "계획 승인 창이 떠야 한다"
has "hello.txt 생성" || fail "계획 글이 보여야 한다"
settle
keys 2
wait_for "→ 승인하고 이번 세션 동안 편집은 묻지 않기 (porchr-ui)" || fail "2로 승인 + 편집은 묻지 않기"
grep -q '"updatedPermissions":\[{"destination":"session","mode":"acceptEdits","type":"setMode"}\]' "$TMP/state/sessions/$SIDP/raw.jsonl" || fail "setMode acceptEdits를 실어야 한다"
wait_for "쓸 내용: hi" || fail "녹화의 Write 권한 요청이 떠야 한다"
settle
keys 1
wait_for "$TE" || fail "턴이 끝나야 한다"
pass "계획 승인: 계획 글, 2 = 승인하고 편집은 묻지 않기(setMode acceptEdits)"
keys C-q; wait_for "\[ui 끝남\]"

# --- Markdown: 실제 claude 녹화의 스트리밍 조각 그대로 ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/markdown.jsonl" PORCHR_FAKE_DELAY=0.02
SIDM="$("$BIN" new --cwd "$SANDBOX")"
ui "$SIDM" --no-keymap
text "Markdown으로만 답해."; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다"
has "^  정리" || fail "제목은 # 없이"
has "• 첫 번째 항목" || fail "글머리 목록"
has "╭ rust" || fail "코드 블록 언어"
has "│ fn main() {" || fail "코드 블록 막대"
has "철수 │ 개발   │ 진행 중" || fail "표는 열을 맞춘다"
has "▎ 짧고 분명하게" || fail "인용"
has '\*\*' && fail "** 는 보이지 않아야 한다"
has '```' && fail '코드 울타리(백틱 셋)는 보이지 않아야 한다'
pass "Markdown: 제목·목록·코드 블록·표·인용 (스트리밍 조각 그대로 다시 그림)"
keys C-q; wait_for "\[ui 끝남\]"

# --- 여러 세션: 다른 세션의 답 대기, Ctrl+G, Ctrl+O 고르기 창, 벨 ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/permission_stdio.jsonl" PORCHR_FAKE_DELAY=0.002
SA="$("$BIN" new --cwd "$SANDBOX")"
SB="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$SA" "A 세션 작업: target.txt를 allowed로" --wait > /dev/null &
for _ in $(seq 1 100); do "$BIN" allow "$SA" > /dev/null 2>&1 && break; sleep 0.05; done; wait
ui "$SA" --no-keymap
wait_for "A 세션 작업" || fail "머리줄에 세션 이름(첫 질문)이 보여야 한다"
"$BIN" prompt "$SB" "B 세션 작업: target.txt를 allowed로" --wait > /dev/null &
PB=$!
wait_for "1 other session waiting · Ctrl+G to go" || fail "다른 세션이 권한을 기다리면 에이전트 줄에 보여야 한다"
has "다른 세션이 답을 기다린다" || fail "알림 줄로도 알려야 한다"
keys C-g
wait_for "B 세션 작업" || fail "Ctrl+G로 답을 기다리는 세션으로 가야 한다"
wait_for "❯ 1. 허용" || fail "간 세션의 답 창이 보여야 한다"
settle; keys Enter
wait "$PB" || fail "B의 턴이 끝나야 한다"
has "other session waiting" && fail "답하면 대기 표시가 없어져야 한다"
keys C-o; wait_for "세션 고르기 (" || fail "Ctrl+O로 고르기 창"
has "│지" && fail "고르기 창 테두리 밖에 넓은 글자 반쪽이 남으면 안 된다"
text "A 세션"; wait_for "❯ ·  A 세션 작업" || fail "이름으로 걸러야 한다"
keys Enter
wait_session "$SA" || fail "Enter로 그 세션으로 바꿔야 한다"
pass "여러 세션: 다른 세션 답 대기 표시 → Ctrl+G로 가서 답하기, Ctrl+O 고르기 창에서 이름으로 거르기"
keys C-t; wait_for "^┌ 세션 [0-9]*개" || fail "100칸이면 Ctrl+T로 세션 트리를 왼쪽 위 끝에 편다"
has "B 세션 작업" || fail "트리에 다른 세션이 보여야 한다"
keys Up; keys Enter; wait_session "$SB" || fail "내장 키맵: 트리에서 ↑ Enter로 그 세션으로 (B는 A 뒤에 만들어서 위)"
keys C-t; sleep 0.3
has "┌ 세션 [0-9]*개" && fail "Enter 뒤에는 대화 쪽에 있다. 열린 트리를 Ctrl+T로 닫는다"
"${TM[@]}" resize-window -t ui -x 80 -y 36 >/dev/null 2>&1
keys C-t; wait_for "^┌ 세션 [0-9]*개" || fail "80칸이면 트리는 떠 있는 창으로"
keys Down; keys Enter; wait_session "$SA" || fail "떠 있는 트리에서 ↓ Enter로 A로 돌아간다"
sleep 0.3
has "┌ 세션 [0-9]*개" && fail "떠 있는 트리는 세션을 열면(나가면) 닫힌다"
"${TM[@]}" resize-window -t ui -x 100 -y 36 >/dev/null 2>&1
pass "세션 트리 (내장 키맵): Ctrl+T, ↑ Enter로 바꾸기, 좁으면 떠 있는 창"
# 벨: UI 창이 뒤에 있을 때 그 세션에 권한 요청이 오면 tmux 창에 벨 표시가 붙는다
"${TM[@]}" new-window -d -t ui:1 "sleep 60"
"${TM[@]}" select-window -t ui:1
"$BIN" prompt "$SA" "이번엔 target.txt 내용을 denied로" --wait > /dev/null &
PA=$!
for _ in $(seq 1 50); do [ "$("${TM[@]}" display -p -t ui:0 '#{window_bell_flag}')" = 1 ] && break; sleep 0.1; done
[ "$("${TM[@]}" display -p -t ui:0 '#{window_bell_flag}')" = 1 ] || fail "뒤에 있는 UI 창에 벨 표시가 붙어야 한다"
"${TM[@]}" select-window -t ui:0
settle; keys 3
wait "$PA" || fail "A의 턴이 끝나야 한다"
pass "벨: 뒤에 있는 UI 창에 새 권한 요청이 오면 tmux 창 목록에 벨 표시 (기본 [ui] notify = bell)"
keys C-q; wait_for "\[ui 끝남\]"

# --- 사용자 tmux와 비슷한 설정에서 답 창 키 ---
# 사용자 설정 파일은 읽지 않는다. 키에 닿는 옵션만 같게 둔 설정으로 따로 서버를 띄운다 (extended-keys는 기본값 off.
# porchr-ui는 tmux 안에서 키보드 확장을 요청하지 않는다: 한글 상태 Ctrl 키·Shift+Enter는 바깥 터미널이 보내는 대로라 send-keys로는 볼 수 없다)
cat > "$TMP/tmux-ext.conf" <<'CONF'
set -g default-terminal "xterm-256color"
set -s escape-time 10
set -g allow-passthrough all
CONF
TM=("${TM_EXT[@]}")
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/permission_stdio.jsonl"
SIDX="$("$BIN" new --cwd "$SANDBOX")"
ui "$SIDX" --no-keymap
text "target.txt 파일의 내용을 정확히 allowed 한 단어로 바꿔줘."; keys Enter
wait_for "❯ 1. 허용" || fail "답 창이 떠야 한다"
settle
keys Down; wait_for "❯ 2. 이번 세션" || fail "↓"
keys Up; wait_for "❯ 1. 허용" || fail "↑"
keys C-n; wait_for "❯ 2. 이번 세션" || fail "Ctrl+N"
keys C-n; wait_for "❯ 3. 거절" || fail "Ctrl+N 두 번"
keys C-p; wait_for "❯ 2. 이번 세션" || fail "Ctrl+P"
keys Escape; wait_for "Enter 보내기" || fail "Esc로 답 창에서 나와 입력창으로 가야 한다 (escape-time 10)"
has "요청은 기다린다 (Tab 답 창으로)" || fail "나와도 요청은 기다린다 (안내는 내장 키 Tab)"
keys Tab; wait_for "❯ 2. 이번 세션" || fail "Tab 한 번으로 답 창에 돌아오면 고른 줄이 그대로 (입력창 다음이 답 창)"
keys 1
wait_for "→ 허용 (porchr-ui)" || fail "숫자 1로 바로 허용"
wait_count "$TE" 1 || fail "턴이 끝나야 한다"
pass "사용자 tmux와 같은 키 설정(escape-time 10, allow-passthrough all): ↑↓·Ctrl+N/P·Esc·Tab·숫자"
keys C-q; wait_for "\[ui 끝남\]" || fail "Ctrl+Q (나가기)"
"${TM[@]}" kill-server >/dev/null 2>&1 || true
TM=("${TM_DEFAULT[@]}")

# --- 중단, 새 세션 ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/interrupt.jsonl" PORCHR_FAKE_DELAY=0.05
SID3="$("$BIN" new --cwd "$SANDBOX")"
ui "$SID3" --no-keymap
text "1부터 400까지 숫자를 한 줄에 하나씩 써줘."; keys Enter
wait_for "$SPIN" || fail "에이전트 줄에 턴 진행(도는 아이콘)이 보여야 한다"
# 도는 아이콘은 80ms마다 칸이 바뀐다 (점자 스피너 ⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏). 1초 동안 두 가지 넘는 칸이 보여야 한다
samples="$(for _ in 1 2 3 4 5 6 7 8 9 10; do screen | grep "$SPIN" | head -1 | awk '{print $1}'; sleep 0.1; done)"
# 바이트로 견준다 (UTF-8 정렬 규칙에서는 이 기호들이 모두 같은 글자로 묶인다)
frames="$(LC_ALL=C sort -u <<<"$samples" | wc -l | tr -d ' ')"
[ "$frames" -ge 3 ] || fail "도는 아이콘이 돌아야 한다 (1초 동안 본 칸: ${frames}가지: $(tr '\n' ' ' <<<"$samples"))"
agent_row=$(line_of "$SPIN"); input_row=$(line_of "┌ 입력")
[ $(( input_row - agent_row )) = 2 ] || fail "에이전트 줄(대화 창 맨 아래)과 입력창 사이는 한 줄 (에이전트 줄 ${agent_row}, 입력창 ${input_row})"
text "기다리는 동안 쓴 글"; keys Enter; sleep 0.2
has "턴이 도는 중이다" || fail "턴 중에 보내면 안내해야 한다"
has "기다리는 동안 쓴 글" || fail "보내지 못한 글은 입력창에 남아야 한다"
keys C-x
wait_for "✻ Interrupted after [0-9]*s · [0-9]*:[0-9][0-9] [AP]M · errors 1" || fail "Ctrl+X로 턴이 멈춰야 한다 (가짜 claude는 중단 때 오류 글 하나를 낸다)"
keys C-c; text "'ok'라고만 답해."; keys Enter
wait_for "$TE" || fail "중단 뒤 다음 턴이 돌아야 한다"
pass "Ctrl+X로 멈추고, 같은 세션에서 다음 턴. 에이전트 줄의 도는 아이콘(1초에 3칸 넘게), 대화 창과 입력창 사이 한 줄"
keys C-n
for _ in $(seq 1 100); do on_header "$SID3" || break; sleep 0.1; done
on_header "$SID3" && fail "Ctrl+N으로 새 세션을 만들면 머리줄이 새 세션으로 바뀌어야 한다"
has "이전 세션" && fail "세션을 바꾼 것은 알림 창에 띄우지 않는다 (지난 알림에만)"
[ "$("$BIN" ls | wc -l | tr -d ' ')" -ge 2 ] || fail "세션이 하나 늘어야 한다"
pass "Ctrl+N 새 세션 (이전 세션은 남는다)"
keys C-q; wait_for "\[ui 끝남\]"

# --- 코어가 다시 뜨면 UI가 저절로 다시 붙는다 ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002 PORCHR_FAKE_ARGV_LOG="$TMP/argv4.log"
SID4="$("$BIN" new --cwd "$SANDBOX")"
ui "$SID4" --no-keymap
text "암호는 '바나나'야. 'ok'라고만 답해."; keys Enter
wait_for "$TE" || fail "턴 1이 끝나야 한다"
"$BIN" stop > /dev/null
wait_for "코어와 연결 끊김" || fail "코어가 꺼지면 UI가 알려야 한다"
text "끊긴 동안 쓴 글"; keys Enter; sleep 0.2
has "끊긴 동안 쓴 글" || fail "끊긴 동안 보낸 글은 입력창에 남아야 한다"
keys C-c
sleep 1.5
has "코어에 다시 붙었다" && fail "사용자가 끈 코어를 UI가 혼자 되살리면 안 된다"
"$BIN" ls > /dev/null        # 다른 클라이언트가 코어를 다시 띄운다
wait_for "코어에 다시 붙었다" || fail "코어가 다시 뜨면 UI가 저절로 다시 붙어야 한다"
has "프로토콜 다름" && fail "같은 프로토콜이면 버전 경고가 없어야 한다"
text "암호가 뭐였지? 단어 하나로만 답해."; keys Enter
wait_count "$TE" 2 || fail "다시 붙은 뒤 질문이 돌아야 한다"
sed -n 2p "$TMP/argv4.log" | grep -q -- '"--resume"' || fail "코어가 다시 뜬 뒤에는 --resume으로 이어가야 한다"
pass "코어를 껐다 켜면 UI가 저절로 다시 붙고(혼자 되살리지는 않음, core.hello로 버전 확인), 다음 질문은 --resume"

"$BIN" stop > /dev/null
wait_for "코어와 연결 끊김" || fail "코어가 꺼지면 UI가 알려야 한다"
keys C-r
# 앞에서 다시 붙은 알림이 아직 남아 있을 수 있다: 알림이 아니라 끊긴 표시가 없어지는 것으로 본다
wait_for_gone "코어와 연결 끊김" || fail "Ctrl+R로 코어를 띄우고 붙어야 한다"
STATUS="$("$BIN" status)"; grep -q "실행 중" <<<"$STATUS" || fail "Ctrl+R이 코어를 띄워야 한다"
pass "Ctrl+R: 코어가 없으면 띄우고 다시 붙는다"
keys C-q; wait_for "\[ui 끝남\]"

"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/interrupt.jsonl" PORCHR_FAKE_DELAY=0.05
SID5="$("$BIN" new --cwd "$SANDBOX")"
ui "$SID5" --no-keymap
text "1부터 400까지 숫자를 한 줄에 하나씩 써줘."; keys Enter
wait_for "$SPIN" || fail "턴이 돌아야 한다 (에이전트 줄)"
CORE_PID="$(grep '코어 시작' "$TMP/state/logs/core.log" | tail -1 | grep -o 'pid [0-9]*' | grep -o '[0-9]*$')"
kill -9 "$CORE_PID"
wait_for "코어와 연결 끊김" || fail "코어가 죽으면 UI가 알려야 한다"
"$BIN" ls > /dev/null
wait_for "✻ The porchr core restarted · [0-9]*:[0-9][0-9] [AP]M" || fail "다시 뜬 코어가 끊긴 턴을 닫고 UI에 보여야 한다"
has "running" && fail "상태가 running으로 남으면 안 된다"
LS="$("$BIN" ls)"; grep "$SID5" <<<"$LS" | grep -q " exited " || fail "세션은 exited여야 한다: $LS"
pass "턴 도중 코어가 죽어도(kill -9) 다시 뜬 코어가 턴을 닫고(core_restarted), UI는 저절로 맞춰진다"
keys C-q; wait_for "\[ui 끝남\]"

# --- porchr-nvim 플러그인, 한글 자모: 설정이 없으니 설치된 기본 플러그인을 찾아서 켠다 ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SID6="$("$BIN" new --cwd "$SANDBOX")"
ui "$SID6"
wait_for "입력 · NORMAL" || fail "설치된 porchr-nvim이 켜져서 입력창 제목이 NORMAL로 떠야 한다"
has "플러그인: porchr-nvim" && fail "읽은 플러그인은 알림 창에 띄우지 않는다 (지난 알림에만)"
has "Enter 보내기" && fail "porchr-nvim은 바닥 안내 줄을 끈다 (hintline = false)"
keys Space; wait_for "q  *→ +나가기" || fail "Space를 누르고 잠깐 있으면 which-key 창이 떠야 한다"
has "a  *→ +에이전트" || fail "which-key 창에 묶음 이름"
text "q"; wait_for "┌ <leader>q " || fail "묶음으로 들어가면 which-key 창이 바로 바뀐다"
keys Escape; sleep 0.2
has "┌ <leader>" && fail "Esc로 which-key 창을 닫는다"
keys C-q; sleep 0.3
has "\[ui 끝남\]" && fail "porchr-nvim은 내장 전역 키(Ctrl+Q)를 끈다 (builtin_keys = false)"
keys Space; text "sk"; wait_for "키맵 (" || fail "Space sk 키맵 목록"
has "NORMAL·VISUAL·V-LINE  *h  *왼쪽" && fail "숨긴 기본 이동은 목록 뒤로 간다"
text "나가"; wait_for "<leader>qq  나가기" || fail "키맵 목록을 글로 거른다"
has "<leader>ac" && fail "거르면 맞지 않는 줄은 빠진다"
keys Escape; sleep 0.2
keys Space; text "sk"; wait_for "키맵 (" || fail "Space sk 키맵 목록 (다시)"
text "멈추"; wait_for "<leader>ac  턴 멈추기" || fail "키맵 목록에 Space ac"
keys Escape; sleep 0.2
keys Space; text "sk"; wait_for "키맵 (" || fail "Space sk 키맵 목록 (또)"
text "다음"; wait_for "NORMAL·VISUAL·V-LINE·V-…  *w  *다음 단어" || fail "같은 키·동작은 모드를 한 줄로 합친다 (V-BLOCK까지 넷, 칸이 모자라 줄인다)"
keys Escape; sleep 0.2
pass "porchr-nvim: which-key 창(Space, 묶음 이름, Esc), Ctrl+Q 꺼짐, Space sk 키맵 목록"
text "xq"; sleep 0.2
has "│xq" && fail "NORMAL에서는 글자가 입력창에 들어가면 안 된다"
text "i"; wait_for "입력 · INSERT" || fail "입력창에서 i로 INSERT가 되어야 한다"
text "암호는 '바나나'야. 'ok'라고만 답해."; keys Enter
wait_for "$TE" || fail "INSERT에서 Enter로 보내야 한다"
wait_hdr "[Opus 5.5] | " || fail "머리줄 맨 앞에 모델 표시 이름 (로그인은 머리줄에 없다)"
hdr_has "ctx 2%" || fail "머리줄에 문맥 사용량이 보여야 한다"
has " NORMAL │" && fail "아래 상태줄은 없앴다"
keys Escape; wait_for "입력 · NORMAL" || fail "Esc로 NORMAL이 되어야 한다 (입력창에 남는다)"
keys C-k; wait_for "▌ $TE" || fail "Ctrl+k로 대화 창에 가면 커서가 맨 아래 줄 (마지막 블록)"
text "i"; wait_for "입력 · INSERT" || fail "본문에서 i는 입력창으로 가서 INSERT (porchr-nvim#1)"
keys Escape; wait_for "입력 · NORMAL" || fail "Esc로 NORMAL"
keys C-k; wait_for "▌ $TE" || fail "Ctrl+k로 대화 창에 다시 (맨 아래 줄)"
text "[["; wait_for "▌ ok" || fail "[[로 앞 블록"
text "gg"; wait_for "▌ ❯ 암호는" || fail "gg로 맨 위 줄"
text "ㅓㅓ"; wait_for "▌ ok" || fail "한글 입력 상태의 ㅓ도 j로 먹어야 한다 (화면 줄 이동)"
text "G"; wait_for "▌ $TE" || fail "G로 맨 아래 줄"
pass "기본 플러그인 찾기 + porchr-nvim: NORMAL/INSERT, Ctrl+k, [[ gg j G (본문 글자 커서), 본문 i는 입력창 INSERT / 한글 자모 ㅓ→j"
keys Space; text "ui"; sleep 0.3
has "┌ 입력" && fail "Space ui로 입력창을 끈다"
has "  NORMAL" || fail "입력창이 꺼지면 모드는 에이전트 줄에"
keys Space; text "ui"; wait_for "┌ 입력 · NORMAL" || fail "Space ui로 다시 켠다"
pass "porchr-nvim: Space ui 입력창 켜기/끄기, 꺼지면 모드는 에이전트 줄"
keys Space; text "n"; wait_for "지난 알림 (" || fail "Space n 지난 알림"
has "플러그인: porchr-nvim 0.2.0" || fail "지난 알림에 읽은 플러그인(매니페스트의 이름과 버전)이 남아 있어야 한다"
keys Escape; sleep 0.2
keys Space; text "ㅂㅂ"
wait_for "\[ui 끝남\]" || fail "한글 상태의 Space ㅂㅂ(= Space qq)로 나가야 한다"
pass "leader 키 (Space n 지난 알림, Space ㅂㅂ = Space qq 나가기)"

"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/permission_stdio.jsonl"
SIDN="$("$BIN" new --cwd "$SANDBOX")"
ui "$SIDN"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
text "i"; text "target.txt를 allowed로 바꿔줘."; keys Enter; keys Escape
wait_for "❯ 1. 허용" || fail "답 창이 떠야 한다"
wait_for "◆ Waiting for permission (1)" || fail "에이전트 줄에 권한 대기"
has "┌ 입력" && fail "답 창이 뜨면 입력창을 숨긴다"
settle
text "j"; wait_for "❯ 2. 이번 세션" || fail "답 창에서 j는 답 줄 이동"
keys Enter
wait_for "→ 이번 세션 동안 편집은 묻지 않기 (porchr-ui)" || fail "porchr-nvim에서도 Enter는 블록 접기가 아니라 답 (답 창이 먼저)"
wait_for "┌ 입력 · NORMAL" || fail "답하면 입력창이 돌아온다"
pass "porchr-nvim + 답 창: j로 줄 이동, Enter로 답 (플러그인 키맵보다 답 창이 먼저), 답 창 동안 입력창 숨김"
keys Space; text "qq"; wait_for "\[ui 끝남\]"

ui "$SID6" --no-keymap
has "· NORMAL" && fail "--no-keymap이면 모드가 없어야 한다"
has "Enter 보내기" || fail "플러그인 없이는 기본 키맵 안내"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\nplugins = []\n' > "$PORCHR_CONFIG"
ui "$SID6"
has "· NORMAL" && fail "[ui] plugins = [] 이면 기본 플러그인도 켜지 않는다"
has "Enter 보내기" || fail "빈 목록이면 기본 키맵"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\nplugins = ["porchr-nvim"]\n' > "$PORCHR_CONFIG"
ui "$SID6"
wait_for "입력 · NORMAL" || fail "[ui] plugins의 이름은 설치 폴더에서 찾는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "플러그인 찾기: --no-keymap, [ui] plugins = [] (끄기), [ui] plugins = [\"porchr-nvim\"] (이름)"

mkdir -p "$PORCHR_DATA_DIR/plugins/future"
printf 'name = "future"\nversion = "9.0.0"\napi = 4\nentry = "init.lua"\n' > "$PORCHR_DATA_DIR/plugins/future/porchr-plugin.toml"
printf 'porchr.mode.define("x", {label = "FUTURE"})\n' > "$PORCHR_DATA_DIR/plugins/future/init.lua"
printf "$KO"'[ui]\nplugins = ["future"]\n' > "$PORCHR_CONFIG"
ui "$SID6"
wait_for "API 4용이라" || fail "API 버전이 다른 플러그인은 알리고 건너뛰어야 한다"
has "FUTURE" && fail "건너뛴 플러그인은 읽지 않아야 한다"
wait_for "Enter 보내기" || fail "건너뛰면 기본 키맵이어야 한다 (알림이 사라진 뒤)"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
pass "플러그인 API 버전이 다르면 알리고 건너뛴다 (기본 키맵으로 돈다)"

# 사용자 init.lua: 설정 파일 옆의 init.lua를 플러그인 뒤에 늘 읽는다. --no-plugins면 읽지 않는다. 고장 나면 알리고 빼고 돈다
printf 'porchr.keymap.set("normal", "Q", function() porchr.notify("사용자 init.lua의 키") end)\n' > "$TMP/init.lua"
ui "$SID6"
wait_for "입력 · NORMAL" || fail "init.lua가 있어도 기본 플러그인은 켜진다"
keys Q; wait_for "사용자 init.lua의 키" || fail "설정 폴더의 init.lua를 기본 플러그인 뒤에 읽는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
ui "$SID6" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "--plugin으로 준 플러그인이 켜진다"
keys Q; wait_for "사용자 init.lua의 키" || fail "--plugin만 줘도 init.lua를 읽는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
ui "$SID6" --no-plugins
keys Q; sleep 0.3
has "사용자 init.lua의 키" && fail "--no-plugins면 init.lua도 읽지 않는다"
keys C-q; wait_for "\[ui 끝남\]"
printf 'error("일부러 낸 오류")\n' > "$TMP/init.lua"
ui "$SID6"
wait_for "사용자 init.lua를 읽지 못해 빼고 돈다" || fail "고장 난 init.lua는 알린다"
wait_for "입력 · NORMAL" || fail "init.lua가 고장 나도 기본 플러그인은 돈다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
rm "$TMP/init.lua"
pass "사용자 init.lua: 플러그인 뒤에 읽는다 (--plugin일 때도), --no-plugins면 안 읽는다, 고장 나면 알리고 빼고 돈다"

# 동작 이름은 누를 때 푼다 (플러그인 API 3): 모르는 이름은 읽을 때 오류가 아니라서 읽다가 오류를 일부러 낸다
printf 'porchr.keymap.set("normal", "j", "no.such.action")\nerror("일부러 낸 오류")\n' > "$TMP/bad.lua"
ui "$SID6" --plugin "'$TMP/bad.lua'"
wait_for "플러그인을 읽지 못해 기본 키맵으로 돈다" || fail "고장 난 플러그인이면 알리고 기본 키맵으로 돌아야 한다"
wait_for "Enter 보내기" || fail "기본 키맵이어야 한다 (알림이 사라진 뒤)"
keys C-q; wait_for "\[ui 끝남\]"
rm -r "$PORCHR_DATA_DIR/plugins/porchr-nvim"
ui "$SID6" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "--plugin <폴더>로 설치하지 않은 플러그인도 읽어야 한다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
ui "$SID6"
has "· NORMAL" && fail "기본 플러그인이 설치되어 있지 않으면 내장 키맵"
has "Enter 보내기" || fail "기본 플러그인이 없으면 기본 키맵 안내"
keys C-q; wait_for "\[ui 끝남\]"
pass "고장 난 플러그인은 알리고 기본 키맵, --plugin <폴더>, 기본 플러그인이 없으면 내장 키맵"

# --- 한·중·일 입력기: porchr-nvim docs/guide.md "CJK input methods"(docs/guide.ko.md "한·중·일 입력기")의 예를 그대로 init.lua에 넣는다.
# 가짜 macism이 불린 것을 적는다: 켤 때(NORMAL), INSERT를 나갈 때, 답 창이 뜰 때. 지난 권한 요청으로는 부르지 않는다 ---
mkdir -p "$TMP/fakebin"
printf '#!/bin/sh\necho "$*" >> "%s"\n' "$TMP/macism.log" > "$TMP/fakebin/macism"
chmod +x "$TMP/fakebin/macism"
# 안내서는 영어(docs/guide.md)·한국어(docs/guide.ko.md) 둘이다: 영어 쪽 예를 돌리고, 두 예는 주석 말고 같아야 한다
lua_block() { awk -v h="$1" 'index($0, h){f=1} f&&/^  ```lua$/{b=1;next} b&&/^  ```$/{exit} b{sub(/^  /,"");print}' "$2"; }
code_only() { sed -e 's/[[:space:]]*--.*$//' -e '/^[[:space:]]*$/d' "$1"; }
lua_block "**CJK input methods:**" "$NVIM/docs/guide.md" > "$TMP/init.lua"
lua_block "**한·중·일 입력기:**" "$NVIM/docs/guide.ko.md" > "$TMP/init.ko.lua"
[ -s "$TMP/init.ko.lua" ] && [ "$(code_only "$TMP/init.lua")" = "$(code_only "$TMP/init.ko.lua")" ] || fail "docs/guide.md와 docs/guide.ko.md의 macism 예는 주석 말고 같아야 한다"
grep -q 'porchr.on_ui("mode"' "$TMP/init.lua" && grep -q 'porchr.on_ui("focus"' "$TMP/init.lua" || fail "porchr-nvim 안내서의 macism 예를 꺼내야 한다: $(cat "$TMP/init.lua")"
macs() { if [ -f "$TMP/macism.log" ]; then wc -l < "$TMP/macism.log" | tr -d ' '; else echo 0; fi; }
wait_macs() { for _ in $(seq 1 50); do [ "$(macs)" -ge "$1" ] && return 0; sleep 0.1; done; return 1; }
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/permission_stdio.jsonl" PORCHR_FAKE_DELAY=0.002
SID_IME="$("$BIN" new --cwd "$SANDBOX")"
OLD_PATH="$PATH"; PATH="$TMP/fakebin:$PATH"
ui "$SID_IME" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim"
wait_macs 1 || fail "켤 때 NORMAL이면 영문으로 (on_ui mode, from = nil)"
[ "$(head -1 "$TMP/macism.log")" = "com.apple.keylayout.ABC 0" ] || fail "안내서 예의 인자: $(head -1 "$TMP/macism.log")"
text "i"; wait_for "입력 · INSERT" || fail "INSERT"
text "가나다"; settle
[ "$(macs)" = 1 ] || fail "INSERT에 들어가거나 치는 동안은 부르지 않는다 ($(macs))"
keys Escape; wait_for "입력 · NORMAL" || fail "Esc로 NORMAL"
wait_macs 2 || fail "INSERT를 나가면 영문으로"
text "cc"; wait_for "입력 · INSERT" || fail "cc로 INSERT (줄 지우고)"
keys C-o; wait_for "(INSERT)" || fail "INSERT Ctrl+o"
text "0"; wait_for "입력 · INSERT" || fail "명령 하나 뒤 INSERT로"
settle; [ "$(macs)" = 2 ] || fail "INSERT Ctrl+o의 명령 하나로는 바꾸지 않는다 (안내서 예의 once, $(macs))"
text "target.txt 파일의 내용을 정확히 allowed 한 단어로 바꿔줘."
MAC0="$(macs)"
keys Enter
# porchr-nvim은 INSERT에서 보내면 NORMAL로 간다 (normal_after_submit): 그때 한 번, 답 창이 뜰 때 한 번
wait_macs $((MAC0 + 1)) || fail "INSERT에서 보내 NORMAL이 되면 영문으로"
wait_for "❯ 1. 허용" || fail "답 창이 떠야 한다"
wait_macs $((MAC0 + 2)) || fail "답 창이 뜨면 영문으로 (on_ui focus = permission)"
settle; [ "$(macs)" = $((MAC0 + 2)) ] || fail "보낼 때 한 번, 답 창이 뜰 때 한 번 ($(macs), 전 $MAC0)"
keys 1
wait_for "→ 허용 (porchr-ui)" || fail "숫자 1로 허용"
wait_count "$TE" 1 || fail "턴이 끝나야 한다"
settle; [ "$(macs)" = $((MAC0 + 2)) ] || fail "답한 뒤 입력창(NORMAL)으로 돌아올 때는 바꾸지 않는다 ($(macs))"
text "i"; wait_for "입력 · INSERT" || fail "INSERT"
keys Escape; wait_macs $((MAC0 + 3)) || fail "Esc로 NORMAL이면 영문으로"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# 다시 열면: 기록에 답한 권한 요청이 있어도 켤 때 한 번뿐
MAC1="$(macs)"
ui "$SID_IME" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "다시 연 porchr-ui"
wait_for "→ 허용 (porchr-ui)" || fail "기록이 다 그려진다"
wait_macs $((MAC1 + 1)) || fail "다시 켤 때도 NORMAL이면 영문으로"
settle
[ "$(macs)" = $((MAC1 + 1)) ] || fail "지난 권한 요청으로는 부르지 않는다 ($(macs), 켜기 전 $MAC1)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
PATH="$OLD_PATH"
rm "$TMP/init.lua"
pass "한·중·일 입력기: 안내서의 macism 예가 켤 때·INSERT를 나갈 때(보내서 NORMAL이 될 때도)·답 창이 뜰 때 불리고, 지난 권한 요청으로는 불리지 않는다 ($(macs)번)"

# --- 창 이동과 tmux 넘기기 (porchr-ui#35): 사용자 tmux 설정(안내서 "tmux에서")이 패인 표시 @pane-is-vim을 본다 ---
# send-keys는 tmux 키 묶음을 거치지 않는다. 그래서 둘을 따로 본다: nvim식 조작(porchr-nvim)이면 porchr-ui 패인에 @pane-is-vim이 1이고
# 끝나면 0인지 (normal 조작이면 두지 않는다), porchr-ui가 가장자리에서 tmux select-pane을 불러 옆 패인으로 넘기는지
cat > "$TMP/tmux-nav.conf" <<'CONF'
set -s escape-time 10
is_vim="ps -o state= -o comm= -t '#{pane_tty}' | grep -iqE '^[^TXZ ]+ +(\\S+\\/)?g?(view|l?n?vim?x?|fzf)(diff)?$'"
bind -n C-h if -F '#{@pane-is-vim}' { send-keys C-h } { if-shell "$is_vim" 'send-keys C-h' 'select-pane -L' }
bind -n C-j if -F '#{@pane-is-vim}' { send-keys C-j } { if-shell "$is_vim" 'send-keys C-j' 'select-pane -D' }
bind -n C-k if -F '#{@pane-is-vim}' { send-keys C-k } { if-shell "$is_vim" 'send-keys C-k' 'select-pane -U' }
bind -n C-l if -F '#{@pane-is-vim}' { send-keys C-l } { if-shell "$is_vim" 'send-keys C-l' 'select-pane -R' }
CONF
TM_NAV=(tmux -u -L "porchr-uitest-nav-$$" -f "$TMP/tmux-nav.conf")
TM=("${TM_NAV[@]}")
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
cp -r "$NVIM" "$TMP/nvim-copy"
SID7="$("$BIN" new --cwd "$SANDBOX")"
ui "$SID7" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
"${TM[@]}" split-window -v -d -t ui "sleep 120"
active() { "${TM[@]}" display -p -t ui '#{pane_index}'; }
mark() { "${TM[@]}" show-options -pqv -t "$1" @pane-is-vim; }
UI_PANE="$("${TM[@]}" display -p -t ui:0.0 '#{pane_id}')"
[ "$(mark "$UI_PANE")" = 1 ] || fail "nvim식 조작이면 porchr-ui 패인에 @pane-is-vim 1 ($(mark "$UI_PANE"))"
[ -z "$(mark ui:0.1)" ] || fail "다른 패인에는 표시가 없다 ($(mark ui:0.1))"
"${TM[@]}" list-keys -T root C-j | grep -qF "if-shell -F \"#{@pane-is-vim}\"" || fail "안내서의 tmux 줄이 읽혀야 한다: $("${TM[@]}" list-keys -T root C-j)"
[ "$(active)" = 0 ] || fail "처음에는 porchr-ui 패인"
keys i; text "안녕"; keys Enter; wait_for "$TE" || fail "턴이 끝나야 한다"
keys Escape; keys C-k; wait_for "▌ $TE" || fail "Ctrl+k로 대화 창"
[ "$(active)" = 0 ] || fail "porchr-ui 안에서 옮겼으면 tmux 패인은 그대로"
keys C-j; sleep 0.3
[ "$(active)" = 0 ] || fail "대화 창에서 Ctrl+j는 porchr-ui 안 입력창으로"
has "┌ 입력 · NORMAL" || fail "입력창에 와야 한다"
keys C-j
for _ in $(seq 1 30); do [ "$(active)" = 1 ] && break; sleep 0.1; done
[ "$(active)" = 1 ] || fail "입력창(맨 아래)에서 Ctrl+j는 tmux 아래 패인으로 넘겨야 한다"
"${TM[@]}" select-pane -t ui:0.0
keys i; keys C-k; sleep 0.3
[ "$(active)" = 0 ] || fail "INSERT에서 Ctrl+k는 tmux로 넘기지 않는다"
has "입력 · INSERT" || fail "INSERT 그대로"
keys C-c; wait_for "입력 · NORMAL" || fail "INSERT의 Ctrl+C는 NORMAL로"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
[ "$(mark "$UI_PANE")" = 0 ] || fail "끝나면 @pane-is-vim 0 ($(mark "$UI_PANE"))"
# 모드 없는 normal 조작은 표시를 두지 않는다 (Ctrl+h/j/k/l은 tmux 패인 이동)
OLD_CONF="$(cat "$PORCHR_CONFIG")"
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
ui "$SID7"
wait_for "입력" || fail "normal 조작 porchr-ui"
sleep 0.4
[ -z "$(mark ui:0.0)" ] || fail "normal 조작이면 표시가 없다 ($(mark ui:0.0))"
keys C-c; keys C-c; wait_for "\[ui 끝남\]" || fail "normal 조작 나가기 (Ctrl+C 두 번)"
printf '%s\n' "$OLD_CONF" > "$PORCHR_CONFIG"
# TMUX_PANE을 물려받은 다른 터미널 흉내 (tmux 안 셸에서 띄운 다른 터미널 창): 그 패인의 tty가 porchr-ui의 tty가 아니면 두지 않는다
"${TM[@]}" new-session -d -s other "sleep 120"
"${TM[@]}" split-window -v -d -t other "sleep 120"
OTHER_PANE="$("${TM[@]}" display -p -t other '#{pane_id}')"
other_active() { "${TM[@]}" display -p -t other '#{pane_index}'; }
UI_ENV="TMUX_PANE='$OTHER_PANE'"
ui "$SID7" --plugin "'$TMP/nvim-copy'"
UI_ENV=""
wait_for "입력 · NORMAL" || fail "porchr-nvim (물려받은 TMUX_PANE)"
sleep 0.4
[ -z "$(mark "$OTHER_PANE")" ] || fail "물려받은 TMUX_PANE의 패인에는 두지 않는다 ($(mark "$OTHER_PANE"))"
[ -z "$(mark ui:0.0)" ] || fail "제 패인 번호를 모르니 제 패인에도 두지 않는다 ($(mark ui:0.0))"
# 가장자리 넘기기도 같은 tty 판정을 거친다: 물려받은 TMUX_PANE의 세션 활성 패인을 옮기지 않는다 (입력창 맨 아래에서 Ctrl+j)
"${TM[@]}" select-pane -t ui:0.0
has "┌ 입력 · NORMAL" || fail "입력창에서 (물려받은 TMUX_PANE)"
keys C-j; sleep 0.6
[ "$(other_active)" = 0 ] || fail "물려받은 TMUX_PANE의 세션 패인을 옮기지 않는다 (활성 $(other_active))"
[ "$(active)" = 0 ] || fail "제 패인 번호를 모르니 넘기지 않는다 (활성 $(active))"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (물려받은 TMUX_PANE)"
"${TM[@]}" kill-server >/dev/null 2>&1 || true
rm -f "$TMUX_SOCK_DIR/porchr-uitest-nav-$$"
TM=("${TM_DEFAULT[@]}")
pass "창 이동: nvim식 조작이면 porchr-ui 패인에 @pane-is-vim 1·끝나면 0, normal 조작·물려받은 TMUX_PANE은 두지 않음, Ctrl+j 대화 → 입력창 → (가장자리) tmux 아래 패인, INSERT·물려받은 TMUX_PANE에서는 넘기지 않음"

ui "$SID7" --plugin "'$TMP/nvim-copy'" --input hide
sleep 0.5
has "┌ 입력" && fail "--input hide면 입력창 없이 시작한다"
has "  NORMAL" || fail "입력창이 없으면 모드는 에이전트 줄에"
keys Space; text "ui"; wait_for "┌ 입력 · NORMAL" || fail "Space ui로 띄운다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\ninput = "hide"\n' > "$PORCHR_CONFIG"
ui "$SID7" --plugin "'$TMP/nvim-copy'"
sleep 0.5
has "┌ 입력" && fail "[ui] input = \"hide\"면 입력창 없이 시작한다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
pass "입력창 숨기기: --input hide, [ui] input = \"hide\""

# --- 세션 트리: Space e, 트리 안 키(j k gg G Enter a d V), Ctrl+h로 들어가기, 지우기 확인 창, 다른 곳에서 지운 지금 세션, 좁은 화면 ---
"$BIN" stop > /dev/null
# 앞 구역의 세션이 섞이지 않게 상태 폴더를 따로 쓴다
export PORCHR_STATE_DIR="$TMP/state-tree"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
mkdir -p "$SANDBOX/other"
T1="$("$BIN" new --cwd "$SANDBOX")"
T2="$("$BIN" new --cwd "$SANDBOX")"
T3="$("$BIN" new --cwd "$SANDBOX/other")"
"$BIN" prompt "$T1" "첫째 세션" --wait > /dev/null
"$BIN" prompt "$T2" "둘째 세션" --wait > /dev/null
"$BIN" prompt "$T3" "셋째 세션" --wait > /dev/null
ui "$T1" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys Space; text "e"; wait_for "┌ 세션 3개" || fail "Space e로 세션 트리 (왼쪽 위 끝)"
has "│❯   ·  첫째 세션" || fail "커서는 지금 세션"
has "│  ▾ .*sandbox (2)" || fail "폴더마다 묶는다"
has "│  ▾ .*sandbox/other (1)" || fail "다른 폴더"
text "k"; wait_for "│❯   ·  둘째 세션" || fail "트리에서 k는 위 줄 (최근에 만든 것이 위)"
keys Down; wait_for "│❯   ·  첫째 세션" || fail "트리에서 ↓"
keys Up; wait_for "│❯   ·  둘째 세션" || fail "트리에서 ↑"
text "}"; wait_for "│❯ ▾ .*sandbox/other (1)" || fail "} 다음 폴더"
text "{"; wait_for "│❯ ▾ .*sandbox (2)" || fail "{ 앞 폴더"
text "2j"; wait_for "│❯   ·  첫째 세션" || fail "2j 두 줄 아래 (숫자 접두)"
text "?"; wait_for " 트리 키 " || fail "? 트리 키 도움말"
has "모든 키 보기" && fail "트리 도움말에는 바깥 키(모든 키 보기)가 없다"
has "새 세션 (이 폴더)" || fail "도움말에 a 새 세션"
keys Escape; sleep 0.2
has " 트리 키 " && fail "Esc로 도움말을 닫는다"
text "k"; wait_for "│❯   ·  둘째 세션"
keys Enter; wait_session "$T2" || fail "Enter로 그 세션으로"
has "┌ 세션 3개" || fail "트리는 열린 채"
keys C-h; text "G"; wait_for "│❯   ·  셋째 세션" || fail "Ctrl+h로 트리에 들어가서 G로 맨 아래"
text "a"; wait_for "┌ 세션 4개" || fail "a로 커서 폴더에 새 세션"
has "│  ▾ .*sandbox/other (2)" || fail "새 세션은 커서가 있던 폴더(other)에"
NEW="$("$BIN" ls | grep -v -e "$T1" -e "$T2" -e "$T3" | grep sandbox/other | cut -d' ' -f1)"
[ -n "$NEW" ] || fail "새 세션이 코어 목록에 있어야 한다: $("$BIN" ls)"
wait_session "$NEW" || fail "새 세션으로 간다"
text "d"; wait_for "세션 1개 지우기" || fail "d로 확인 창"
has "· 셋째 세션" || fail "확인 창에 지울 세션 이름"
text "n"; sleep 0.2
has "세션 1개 지우기" && fail "n으로 그만둔다"
text "d"; wait_for "세션 1개 지우기"; text "y"
wait_for "세션 1개를 휴지통으로 옮겼다" || fail "y로 지운다"
[ -d "$PORCHR_STATE_DIR/trash/$T3" ] || fail "휴지통에 옮겨야 한다"
grep -q "$T3" <<<"$("$BIN" ls)" && fail "코어 목록에서 빠져야 한다"
text "ggVjj"; wait_for "┌ 고르기 2개" || fail "V로 범위를 고른다 (폴더 줄은 빼고)"
text "d"; wait_for "세션 2개 지우기" || fail "고른 것을 지우는 확인 창"
keys Enter; wait_for "세션 2개를 휴지통으로 옮겼다" || fail "Enter도 예"
[ -d "$PORCHR_STATE_DIR/trash/$T1" ] && [ -d "$PORCHR_STATE_DIR/trash/$T2" ] || fail "둘 다 휴지통에"
wait_for "┌ 세션 1개" || fail "트리에 하나만 남는다"
pass "세션 트리: Space e, k/↑↓/{ }/2j/G, ? 도움말, Enter로 바꾸기, Ctrl+h, a 새 세션(커서 폴더), d·n·y, V 여러 개 지우기(Enter 확인)"
"$BIN" rm "$NEW" > /dev/null || fail "porchr rm이 돼야 한다"
wait_for "다른 곳에서 지워졌다" || fail "보던 세션이 다른 곳에서 지워지면 알린다"
wait_for "┌ 세션 0개" || fail "트리에 세션이 없다"
wait_flat "세션을 연다" || fail "이 탭에 다른 세션이 없으면 welcome (porchr#46)"
[ -z "$("$BIN" ls | grep -E '^[0-9a-f]{8}-')" ] || fail "새 세션을 만들지 않는다: $("$BIN" ls)"
pass "보던 세션을 다른 곳(porchr rm)에서 지우면 이 탭의 다른 세션으로 (남은 게 없으면 welcome, 새 세션을 만들지 않는다)"
"${TM[@]}" resize-window -t ui -x 80 -y 31; sleep 0.3
keys Escape; keys C-l; sleep 0.2
has "┌ 세션" && fail "좁으면 트리에서 나갈 때 떠 있는 트리를 닫는다"
keys Space; text "e"; wait_for "┌ 세션 0개" || fail "좁은 화면에서도 Space e로 (떠 있는) 트리"
keys C-l; sleep 0.3
has "┌ 세션" && fail "떠 있는 트리는 나가면 닫힌다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "좁은 화면(80칸): 트리는 떠 있는 창, 나가면 닫힌다"

# --- 트리 접기·반 화면·보기 범위: h l za, Ctrl+d Ctrl+u, H 모든 세션 ↔ 띄운 폴더 아래, ? 도움말에 바깥 키 없음 ---
mkdir -p "$SANDBOX/proj/sub" "$SANDBOX/elsewhere"
U1="$("$BIN" new --cwd "$SANDBOX/proj")"
U2="$("$BIN" new --cwd "$SANDBOX/proj/sub")"
U3="$("$BIN" new --cwd "$SANDBOX/elsewhere")"
"$BIN" prompt "$U1" "프로젝트 세션" --wait > /dev/null
"$BIN" prompt "$U2" "아래 폴더 세션" --wait > /dev/null
"$BIN" prompt "$U3" "다른 곳 세션" --wait > /dev/null
ALL="$("$BIN" ls | grep -c .)"
ui "$U1" --cwd "'$SANDBOX/proj'" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys Space; text "e"; wait_for "┌ .*proj 아래 2/$ALL " || fail "기본은 띄운 폴더(--cwd)와 그 아래 세션만, 제목에 보이는 수/모든 수"
has "아래 폴더 세션" || fail "아래 폴더의 세션도 보인다"
has "다른 곳 세션" && fail "띄운 폴더 밖의 세션은 숨는다"
text "H"; wait_for "┌ 모든 세션 ${ALL}개 " || fail "H로 모든 세션"
has "다른 곳 세션" || fail "모든 세션이면 밖의 세션도"
text "H"; wait_for "┌ .*proj 아래 2/$ALL " || fail "H로 다시 아래만"
has "│❯   ·  프로젝트 세션" || fail "커서는 지금 세션"
text "h"; wait_for "│❯ ▸ .*proj (1)" || fail "h: 세션 줄이면 그 폴더 줄로 올라가 접는다"
has "│    ·  프로젝트 세션" && fail "접힌 폴더의 세션 줄은 숨는다"
text "l"; wait_for "│❯ ▾ .*proj (1)" || fail "l: 접힌 폴더를 편다"
text "l"; wait_for "│❯   ·  프로젝트 세션" || fail "l: 펼친 폴더면 첫 세션으로"
text "za"; wait_for "│❯ ▸ .*proj (1)" || fail "za: 세션 줄이면 그 폴더를 접는다"
text "za"; wait_for "│❯ ▾ .*proj (1)" || fail "za: 편다"
keys C-d; wait_for "│❯   ·  아래 폴더 세션" || fail "Ctrl+d 반 화면 아래 (끝에서 멈춘다)"
keys C-u; wait_for "│❯ ▾ .*proj (1)" || fail "Ctrl+u 반 화면 위"
text "?"; wait_for " 트리 키 " || fail "? 트리 키 도움말"
has "모든 세션 ↔ 띄운 폴더 아래" || fail "도움말에 H"
has "모든 키 보기" && fail "트리 도움말에는 트리 밖의 키(Space sk)를 보이지 않는다"
keys Escape; sleep 0.2
keys C-l; keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "세션 트리: 띄운 폴더 아래 ↔ H 모든 세션, h l za 접기·펴기, Ctrl+d·Ctrl+u, ? 도움말에 바깥 키 없음"

# --- main·sub 세션: 트리 경로 > main > sub, sub가 있는 main 줄의 h l za, M 지금 main만,
#     트리 s·Space fs sub 만들기, 머리줄 sub 표시, 지우기 창 같이(y) / main만(m) ---
# 앞 구역의 코어(그 세션들)는 그대로 두고, 따로 쓰는 소켓·상태 폴더로 코어를 하나 더 띄운다 (끝나면 끄고 되돌린다)
export PORCHR_SOCKET="$TMP/core-sub.sock" PORCHR_STATE_DIR="$TMP/state-sub"; answered
mkdir -p "$SANDBOX/fam/deep"
M1="$("$BIN" new --cwd "$SANDBOX/fam")"
S1="$("$BIN" new --cwd "$SANDBOX/fam" --parent "$M1")"
S2="$("$BIN" new --cwd "$SANDBOX/fam/deep" --parent "$M1")"
M2="$("$BIN" new --cwd "$SANDBOX/fam")"
"$BIN" prompt "$M1" "메인 세션" --wait > /dev/null
"$BIN" prompt "$S1" "sub 하나" --wait > /dev/null
"$BIN" prompt "$S2" "sub 둘" --wait > /dev/null
"$BIN" prompt "$M2" "다른 메인" --wait > /dev/null
ui "$S1" --cwd "'$SANDBOX/fam'" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
hdr_has "· ${M1:0:8}의 sub · $(label_of "$S1")" || fail "머리줄에 sub 표시 (상태 뒤, 세션 이름 앞에 부모 main 앞 8글자)"
keys Space; text "e"; wait_for "┌ 세션 4개" || fail "Space e 트리"
has "│  ▾ .*fam (4)" || fail "폴더 줄은 sub까지 센다"
has "│    ·  다른 메인" || fail "sub가 없는 main 줄은 전과 같다"
has "│  ▾ ·  메인 세션" || fail "sub가 있는 main 줄에 접기 표시"
has "│      ·  sub 둘 · deep" || fail "sub는 main 아래 한 칸 더 들여서, 폴더가 다르면 main 폴더에서의 상대 경로"
has "│❯     ·  sub 하나" || fail "커서는 지금 세션 (sub)"
[ "$(line_of "·  sub 하나")" -gt "$(line_of "·  메인 세션")" ] && [ "$(line_of "·  메인 세션")" -gt "$(line_of "·  다른 메인")" ] || fail "main은 최근 것이 위, sub는 그 main 아래"
text "h"; wait_for "│❯ ▸ ·  메인 세션 (2)" || fail "h: sub 줄이면 그 main 줄로 올라가 접는다 (sub 수)"
has "·  sub 하나" && fail "접힌 main의 sub 줄은 숨는다"
text "l"; wait_for "│❯ ▾ ·  메인 세션" || fail "l: 접힌 main을 편다"
text "l"; wait_for "│❯     ·  sub 둘" || fail "l: 펼친 main이면 첫 sub로"
text "za"; wait_for "│❯ ▸ ·  메인 세션 (2)" || fail "za: sub 줄이면 그 main을 접는다"
text "za"; wait_for "│❯ ▾ ·  메인 세션" || fail "za: 편다"
text "h"; text "h"; wait_for "│❯ ▸ .*fam (4)" || fail "접힌 main 줄의 h는 그 폴더로 올라가 접는다"
text "l"; text "jj"; wait_for "│❯ ▸ ·  메인 세션 (2)" || fail "폴더를 다시 펴도 접어 둔 main은 접힌 채"
text "l"; wait_for "│❯ ▾ ·  메인 세션" || fail "l로 main을 편다"
keys Enter; wait_session "$M1" || fail "main 줄의 Enter는 main 세션으로"
hdr_has "의 sub ·" && fail "main의 머리줄에는 sub 표시가 없다"
keys C-h; text "M"; wait_for "┌ 지금 main만 3/4 " || fail "M: 지금 main과 그 sub만, 제목에 보이는 수/모든 수"
has "·  다른 메인" && fail "다른 main은 숨는다"
has "·  sub 둘" || fail "지금 main의 sub는 보인다"
text "M"; wait_for "┌ 세션 4개" || fail "M으로 다시"
text "?"; wait_for " 트리 키 " || fail "? 트리 키 도움말"
has "지금 main만" && has "sub 세션 (이 main 아래)" || fail "도움말에 M·s"
keys Escape; sleep 0.2
text "gg"; text "j"; wait_for "│❯   ·  다른 메인"
text "s"; wait_for "│. ▾ ·  다른 메인" || fail "s: 커서 main 아래에 sub를 만든다"
N1="$("$BIN" ls | grep "부모=${M2:0:8}" | cut -d' ' -f1 || true)"
[ -n "$N1" ] || fail "새 sub의 부모는 커서의 main: $("$BIN" ls)"
wait_session "$N1" && hdr_has "${N1:0:8} · idle · ${M2:0:8}의 sub" || fail "새 sub로 간다 (이름이 없는 sub: 이름 칸이 빈다)"
keys C-l; keys Space; text "fs"; wait_for "┌ 세션 6개" || fail "Space fs: 지금 세션이 sub면 그 main 아래에 sub"
[ "$("$BIN" ls | grep -c "부모=${M2:0:8}")" = 2 ] || fail "Space fs로 만든 sub도 같은 main 아래: $("$BIN" ls)"
pass "main·sub 트리: 경로 > main > sub, sub 줄 들여쓰기·상대 경로, main 줄 h l za·Enter, M 지금 main만, s·Space fs sub 만들기, 머리줄 sub 표시"
keys C-h; text "G"; text "h"; wait_for "│❯ ▸ ·  메인 세션 (2)" || fail "G h: 맨 아래 sub에서 그 main으로 올라가 접는다"
text "d"; wait_for "세션 1개 지우기" || fail "main 지우기 확인 창"
has "· 메인 세션 · sub 2개" || fail "확인 창에 딸린 sub 수"
has "m main만" || fail "확인 창에 m main만 (sub는 main으로)"
text "m"; wait_for "세션 1개를 휴지통으로 옮겼다" || fail "m: main만 지운다"
[ -d "$PORCHR_STATE_DIR/trash/$M1" ] && [ -d "$PORCHR_STATE_DIR/sessions/$S1" ] || fail "main만 휴지통으로, sub는 남는다"
wait_for "│.   ·  sub 하나" || fail "남은 sub는 main 줄로 올라간다"
"$BIN" ls | grep "^$S2 " | grep -q "부모=" && fail "남은 sub는 코어에서도 main"
text "gg"; text "j"; wait_for "│❯ ▾ ·  다른 메인"
text "d"; wait_for "· 다른 메인 · sub 2개" || fail "sub가 있는 main"
text "y"; wait_for "세션 3개를 휴지통으로 옮겼다" || fail "y: sub까지 같이 지운다 (지운 수에 sub도)"
[ -d "$PORCHR_STATE_DIR/trash/$M2" ] && [ -d "$PORCHR_STATE_DIR/trash/$N1" ] || fail "main과 sub 모두 휴지통에"
wait_for "지금 세션을 지워서 " || fail "지금 세션(sub)이 같이 지워지면 다른 세션으로"
keys C-l; keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "main·sub 지우기: 확인 창의 sub 수, m main만(sub는 main으로), y 같이(지금 세션이 sub여도)"
# 다음 구역은 앞 트리 구역의 코어와 세션(U1)을 쓴다
"$BIN" stop > /dev/null
export PORCHR_SOCKET="$TMP/core.sock" PORCHR_STATE_DIR="$TMP/state-tree"

# --- 새 세션 폴더 지정·작은 것: 트리 y 세션 id 복사(입력창에 P로 붙여 확인), Space sg에 세션 id 앞자리,
#     Space fN 폴더 골라 새 세션(최근 폴더, 경로 Tab 채우기, 없는 폴더는 만들지 않는다), 트리 A ---
mkdir -p "$SANDBOX/proj/sub2"
ui "$U1" --cwd "'$SANDBOX/proj'" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys Space; text "e"; wait_for "│❯   ·  프로젝트 세션" || fail "트리 커서는 지금 세션"
text "y"; wait_for "세션 id를 복사했다: $U1" || fail "트리 y: 커서 세션의 id 전체 (알림 한 줄)"
keys C-l; text "P"; wait_for "│$U1" || fail "트리 y는 레지스터에도 들어간다 (입력창에 P로 붙는다)"
text "ggdG"; sleep 0.2
keys C-h; text "k"; wait_for "│❯ ▾ .*proj (1)" || fail "트리 폴더 줄로"
text "y"; wait_for "폴더 경로를 복사했다" || fail "트리 y: 폴더 줄이면 폴더 경로"
keys C-l
pass "트리 y: 세션 줄은 id 전체(레지스터에도), 폴더 줄은 폴더 경로"
keys Space; text "sg"; wait_for "┌ 세션 찾기 · 모든 세션" || fail "Space sg"
text "${U3:0:6}"; wait_for "세션  $U3" || fail "세션 id 앞자리(6글자)를 치면 그 세션 줄 (다른 곳 세션도, 범위는 모든 세션)"
has "다른 곳 세션" || fail "세션 줄에 세션 이름"
keys Enter; wait_session "$U3" || fail "Enter로 그 세션으로"
has "┌ 세션 찾기" && fail "가면 창이 닫힌다"
pass "세션 찾기: 세션 id 앞자리로 그 세션 줄, Enter로 그 세션"
keys Space; text "fN"; wait_for "┌ 새 세션 · 폴더 고르기" || fail "Space fN 폴더 골라 새 세션 창"
has "지금 세션 폴더" || fail "세션을 연 폴더가 보인다 (지금 세션의 폴더도)"
has "proj/sub .*세션 1개" || fail "폴더마다 세션 수"
text "$SANDBOX/pro"; keys Tab; wait_for "폴더 › .*sandbox/proj/" || fail "Tab으로 경로를 채운다 (하나뿐이면 그 폴더 + /)"
wait_for "sandbox/proj/sub2" || fail "채우면 그 아래 폴더가 보인다"
keys Down; keys Down; keys Down; sleep 0.2
# 새 세션 알림은 기록이라 뜨지 않는다: 창이 닫히는 것을 기다린다 ("새 세션 "은 창 제목에도 맞는다)
keys Enter; for _ in $(seq 1 100); do has "┌ 새 세션 · 폴더 고르기" || break; sleep 0.1; done
has "┌ 새 세션 · 폴더 고르기" && fail "Enter로 그 폴더에 새 세션을 만들면 창이 닫힌다"
for _ in $(seq 1 100); do NEW5="$("$BIN" ls | grep "proj/sub2" | cut -d' ' -f1)"; [ -n "$NEW5" ] && break; sleep 0.1; done
[ -n "$NEW5" ] || fail "새 세션이 고른 폴더(proj/sub2)에 있어야 한다: $("$BIN" ls)"
wait_session "$NEW5" || fail "새 세션으로 간다"
keys Space; text "fN"; wait_for "┌ 새 세션 · 폴더 고르기"
text "$SANDBOX/없는폴더"; keys Enter; wait_for "폴더가 없다" || fail "없는 폴더는 알린다"
[ -e "$SANDBOX/없는폴더" ] && fail "없는 폴더를 만들지 않는다"
has "┌ 새 세션 · 폴더 고르기" || fail "알린 뒤 창은 남는다"
keys Escape; sleep 0.2
has "┌ 새 세션 · 폴더 고르기" && fail "Esc로 닫는다"
keys C-h; text "A"; wait_for "┌ 새 세션 · 폴더 고르기" || fail "트리 A도 같은 창"
keys Escape; keys C-l; keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "Space fN·트리 A: 최근 폴더·세션 수, 경로 Tab 채우기, Enter로 그 폴더에 새 세션, 없는 폴더는 만들지 않고 알림"

# --- 입력창 vim 편집 ---
SIDV="$("$BIN" new --cwd "$SANDBOX")"
ui "$SIDV" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
text "ifoo bar baz"; keys Escape; wait_for "입력 · NORMAL" || fail "Esc로 NORMAL"
text "0wdw"; wait_for "│foo baz " || fail "0 w dw: 단어 하나를 지운다"
text "u"; wait_for "│foo bar baz" || fail "u 실행 취소"
text "d"; wait_for "입력 · NORMAL · d " || fail "연산자를 기다리는 동안 입력창 제목에 d (showcmd)"
text "2"; wait_for "입력 · NORMAL · d2 " || fail "숫자 접두도 showcmd에"
keys Escape; wait_for "┌ 입력 · NORMAL ─" || fail "Esc로 연산자를 그만둔다"
text "ciwqux"; keys Escape; wait_for "│foo qux baz" || fail "ciw로 바꾸기"
text "u"; wait_for "│foo bar baz" || fail "ciw + 입력은 실행 취소 한 번"
text "yyp"; wait_count "│foo bar baz" 2 || fail "yy p로 줄을 복사해 아래에 붙인다"
text "dd"; sleep 0.2; [ "$(count "│foo bar baz")" = 1 ] || fail "dd로 줄을 지운다"
text "0vee"; wait_for "입력 · VISUAL" || fail "v로 visual"
text "d"; wait_for "│ baz" || fail "visual에서 d는 고른 것을 지운다"
has "입력 · NORMAL" || fail "visual에서 연산자를 쓰면 NORMAL로"
text "\$p"; wait_for "│ bazfoo bar" || fail "\$ p: 지운 글을 줄 끝 뒤에 붙인다"
text "ㅕ"; wait_for "│ baz " || fail "한글 상태의 ㅕ도 u (실행 취소)"
keys C-k; text "dd"; keys C-j; sleep 0.2
has "│ baz " || fail "대화 창의 dd는 입력창을 건드리지 않는다"
screen | grep -A1 "^└" | tail -1 | grep -qE -- "$HDR_RE" || fail "머리줄은 입력창 바로 아래"
# porchr-nvim은 autoindent: " baz" 아래 새 줄도 한 칸 들여 쓴다
below_baz() { screen | grep -A1 "│ baz *│" | tail -1; }
text "A"; keys M-Enter; keys M-Enter; text "둘째 문단"; wait_for "│ 둘째 문단" || fail "빈 줄을 두고 둘째 문단"
grep -q "│ *│" <<<"$(below_baz)" || fail "사이에 빈 줄: $(below_baz)"
keys Escape; text "gg}"; text "dd"
for _ in $(seq 1 50); do grep -q "│ 둘째 문단" <<<"$(below_baz)" && break; sleep 0.1; done
grep -q "│ 둘째 문단" <<<"$(below_baz)" || fail "} 다음 빈 줄로 가서 dd: 빈 줄 하나만 지운다: $(below_baz)"
pass "입력창 vim 편집: 0 w dw u, d·d2 showcmd, Esc 그만두기, ciw, yy p, dd, v e d, \$ p, ㅕ, 대화 창에서는 먹지 않음, 머리줄은 입력창 아래, } dd"
keys Space; text "qq"; wait_for "\[ui 끝남\]"

# --- nvim 기본 동작: 키가 실제 터미널에서도 엔진에 닿는지 본다. 동작 자체는 src/vim_parity.rs가 nvim과 맞댄다 ---
SIDT="$("$BIN" new --cwd "$SANDBOX")"
ui "$SIDT" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
text "i  foo bar 7"; keys Escape
text "0fbcwX"; keys Escape; wait_for "│  foo X 7" || fail "f b, cw"
text "w."; wait_for "│  foo X X" || fail ". 되풀이"
text "u"; wait_for "│  foo X 7" || fail "u"
text "\$"; keys C-a; wait_for "│  foo X 8" || fail "Ctrl+a 숫자 더하기"
text "oqux"; keys Escape; wait_for "│  qux" || fail "o는 윗줄 들여쓰기를 따른다 (autoindent)"
text "kJ"; wait_for "│  foo X 8 qux" || fail "J 줄 잇기"
text "0wgUiw"; wait_for "│  FOO X 8 qux" || fail "gUiw"
text ">>"; wait_for "│    FOO X 8 qux" || fail ">> 들여쓰기"
text "A 한글abc"; keys C-w; keys Escape; wait_for "│    FOO X 8 qux 한글 " || fail "INSERT Ctrl+w는 nvim 단어 갈래로 (abc만)"
text "vip"; wait_for "입력 · V-LINE" || fail "vip는 줄 단위 고르기"
keys Escape; text "gv"; wait_for "입력 · V-LINE" || fail "gv 지난 고르기"
keys Escape
pass "nvim 기본 동작: f cw . u Ctrl+a, o 자동 들여쓰기, J, gUiw, >>, INSERT Ctrl+w, vip, gv"
# R과 Insert 키(tmux IC), INSERT Ctrl+o, ga 알림, 숫자를 세다가 Del. 동작은 src/vim_parity.rs가 nvim과 맞댄다
text "ggdG"; text "iabc"; keys Escape
text "0R"; wait_for "입력 · REPLACE" || fail "R 바꿔 쓰기 (모드 이름 REPLACE)"
text "xy"; keys IC; wait_for "입력 · INSERT" || fail "Insert 키로 INSERT"
text "z"; keys Escape; wait_for "│xyzc" || fail "R xy 뒤 Insert z (덮고 나서 끼워 넣기)"
text "A"; keys C-o; wait_for "입력 · (INSERT)" || fail "INSERT Ctrl+o: 모드 이름 (INSERT)"
text "0"; wait_for "입력 · INSERT" || fail "명령 하나 뒤 INSERT로"
text "!"; keys Escape; wait_for "│!xyzc" || fail "Ctrl+o 0 뒤 줄 처음에서 친다"
text "ga"; wait_for "<!> 33, 16진 21" || fail "ga 알림"
text "3"; keys DC; text "x"; wait_for "│xyzc" || fail "3 Del은 숫자를 지우고 x는 한 글자"
pass "nvim 기본 동작: R, Insert 키, INSERT Ctrl+o, ga, 숫자 Del"
# 블록 visual. 실제 터미널의 Ctrl+v가 엔진까지 닿는지 (V-BLOCK, I로 줄마다, \$A, u 한 번). 동작은 src/vim_parity.rs가 nvim과 맞댄다
text "ggdG"; text "iabcd"; keys C-j; text "efgh"; keys C-j; text "ijkl"; keys Escape
text "gg0l"; keys C-v; wait_for "입력 · V-BLOCK" || fail "Ctrl+v로 블록 visual (모드 이름 V-BLOCK)"
text "jjIX"; keys Escape; wait_for "│iXjkl" || fail "블록 I: 나오면 고른 줄마다"
has "│aXbcd" && has "│eXfgh" || fail "블록 I: 첫 줄과 가운데 줄도"
text "u"; wait_for "│ijkl" || fail "블록 I는 u 한 번으로 되돌린다"
text "gg"; keys C-v; text "jj\$A!"; keys Escape; wait_for "│ijkl!" || fail "블록 \$A: 줄마다 줄 끝에"
pass "블록 visual: Ctrl+v, I, \$A, u"
# 실행 취소 나무: 되돌린 뒤 새로 고쳐도 되돌렸던 갈래가 남고, g- g+는 시간 순으로 갈래를 건너 간다. 동작은 src/vim_parity.rs가 nvim과 맞댄다
text "ggdG"; text "iundo tree"; keys Escape
text "0x"; wait_for "│ndo tree" || fail "x"
text "u~"; wait_for "│Undo tree" || fail "u 뒤 ~ (새 갈래)"
text "g-"; wait_for "│ndo tree" || fail "g-: 시간 순으로 앞 상태 (되돌렸던 갈래의 x 뒤)"
text "g-"; wait_for "│undo tree" || fail "g- 또 한 번: x 전"
text "2g+"; wait_for "│Undo tree" || fail "2g+: 가장 나중 상태 (~ 뒤)"
pass "실행 취소 나무: g- g+, 숫자"
# INSERT Option+← →(Ghostty는 기본 키로 ESC b·ESC f를 보낸다. 다른 터미널은 Alt+화살표 CSI 1;3D·1;3C)가
# 터미널·tmux를 지나 입력창 편집 키까지 닿는지, INSERT Enter로 보내면 NORMAL(normal_after_submit). 동작은 단위 시험(edit.rs·plugin.rs)이 본다
text "ggdG"; text "ifoo bar baz"
keys -H 1b 62; text "X"; wait_for "│foo bar Xbaz" || fail "ESC b(Option+←): 단어 처음"
keys M-Left M-Left; text "<"; wait_for "│foo <bar Xbaz" || fail "Alt+←: 단어 처음"
keys -H 1b 66; text ">"; wait_for "│foo <bar> Xbaz" || fail "ESC f(Option+→): 단어 끝 뒤"
keys M-Right; text "."; wait_for "│foo <bar> Xbaz\." || fail "Alt+→: 다음 단어 끝 뒤"
has "입력 · INSERT" || fail "단어 뛰기는 INSERT 그대로"
keys Enter; wait_for "입력 · NORMAL" || fail "INSERT Enter로 보내면 NORMAL (normal_after_submit)"
pass "INSERT ESC b·f·Alt+← → 단어 뛰기, INSERT Enter로 보내면 NORMAL"
keys Space; text "qq"; wait_for "\[ui 끝남\]"

# --- 본문 읽기 전용 버퍼: 글자 커서, { } 블록, yy·V·Y 복사(입력창에 P로 붙여 확인), 감긴 문단은 한 줄, 읽기 전용 ---
# 대화가 화면에 다 들어가서(스크롤 없음) 화면 줄 번호가 본문 줄 번호와 같다
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/markdown.jsonl" PORCHR_FAKE_DELAY=0.002
SIDB="$("$BIN" new --cwd "$SANDBOX")"
ui "$SIDB" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
# 빈 대화 창 (첫 질문 전): 빈 버퍼의 nvim처럼 첫 줄 첫 칸(블록 여백 2칸 뒤)에 글자 커서, 안내 줄 앞에 ▌. 움직이는 키는 그 자리 그대로
EMPTY_HINT="질문을 입력하고 Enter"
has "▌ $EMPTY_HINT" && fail "입력창에 있을 때 빈 대화 창의 안내 줄에는 ▌가 없다"
keys C-k; wait_for "▌ $EMPTY_HINT" || fail "빈 대화 창으로 가면 안내 줄 앞에 ▌ (포커스가 보인다)"
[ "$(cur_y)" = "$(( $(line_of "▌ $EMPTY_HINT") - 1 ))" ] && [ "$(cur_x)" = 2 ] && [ "$(cur_shown)" = 1 ] \
  || fail "빈 대화 창: 글자 커서가 첫 줄 첫 칸에 보인다 (커서 $(cur_x),$(cur_y) 보임 $(cur_shown))"
text "jGggl"; sleep 0.3
[ "$(cur_x)" = 2 ] && has "▌ $EMPTY_HINT" || fail "빈 대화 창의 j G gg l은 커서를 옮기지 않는다 (커서 $(cur_x),$(cur_y))"
# 입력창 제목의 모드는 대화 창에 있을 때도 보인다: ▌가 사라지기를 기다린다
keys C-j; for _ in $(seq 1 50); do has "▌ $EMPTY_HINT" || break; sleep 0.1; done
has "▌ $EMPTY_HINT" && fail "Ctrl+j로 입력창에 돌아오면 ▌가 없다"
pass "빈 대화 창 (porchr-nvim): Ctrl+k로 가면 첫 줄 첫 칸에 글자 커서·안내 줄 앞에 ▌, 움직이는 키는 그대로"
text "iMarkdown으로만 답해."; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다"
keys Escape; keys C-k; wait_for "▌ $TE" || fail "대화 창에 들어가면 커서는 맨 아래 줄 (그 블록에 ▌)"
[ "$(cur_y)" = "$(( $(line_of "▌ $TE") - 1 ))" ] || fail "글자 커서가 맨 아래 줄에 있어야 한다 (커서 줄 $(cur_y))"
text "[["; wait_for "▌ 정리" || fail "[[로 앞 블록(에이전트 글) 처음"
# }는 vim 문단: 블록 안 빈 줄에 서고 블록을 나가지 않는다 (▌는 그대로 에이전트 글에)
y0=$(cur_y); text "}"; for _ in $(seq 1 30); do [ "$(cur_y)" != "$y0" ] && break; sleep 0.1; done
[ "$(cur_y)" -gt "$y0" ] && [ "$(cur_y)" -lt "$(( $(line_of "$TE") - 2 ))" ] && has "▌ 정리" || fail "}는 블록 안 다음 빈 줄 (커서 줄 $y0 → $(cur_y))"
# 화면 줄 → 대화 창 줄 (gg 뒤 j 수): 화면 맨 위 한 줄은 대화 창 위 여백(기본 1)이다
row() { echo $(( $(line_of "$1") - 2 )); }
clear_input() { text "ggdG"; sleep 0.2; }
# 화면에서 감긴 문단: yy → 입력창 P → \$가 둘째 화면 줄로 가면 한 글 줄이다
text "gg$(row "이 문서는")jyy"; keys C-j; text "P\$"
wait_for "│이 문서는 마크다운" || fail "yy로 복사한 문단을 입력창에 붙인다 (블록 여백 없이)"
top=$(line_of "┌ 입력")
[ "$(cur_y)" = "$(( top + 1 ))" ] || fail "화면에서 감긴 문단은 한 글 줄로 복사된다 (\$가 입력창 둘째 화면 줄로 가야 한다, 커서 줄 $(cur_y))"
clear_input
keys C-k; text "gg$(row "• 첫 번째")jyy"; keys C-j; text "P"
wait_for "│• 첫 번째 항목" || fail "목록 표시는 글로 남는다"
clear_input
keys C-k; text "gg$(row "│ fn main")jyy"; keys C-j; text "P"
wait_for "│fn main() {" || fail "코드 막대는 장식이라 빠진다"
clear_input
keys C-k; text "gg$(row "1. 프로젝트")jV"; wait_for "입력 · V-LINE" || fail "대화 창에서 V로 줄 고르기 (모드는 입력창 제목에)"
text "jy"; wait_for "입력 · NORMAL" || fail "y 뒤 NORMAL"
keys C-j; text "P"; wait_for "│2. 코드를 실행합니다." || fail "V j y로 두 줄"
has "│1. 프로젝트를 만듭니다." || fail "V j y: 첫 줄도"
clear_input
keys C-k; text "gg$(row "1. 프로젝트")j0"; keys C-v; wait_for "입력 · V-BLOCK" || fail "대화 창에서 Ctrl+v로 블록 고르기"
text "jly"; wait_for "입력 · NORMAL" || fail "블록 y 뒤 NORMAL"
keys C-j; text "P"; wait_for "│2." || fail "대화 창 블록 복사: 줄마다 블록 글"
has "│1." || fail "대화 창 블록 복사: 첫 줄도"
clear_input
keys C-k; text "Y"; wait_for "블록 원문을 복사했다" || fail "Y 알림"
keys C-j; text "P"; wait_for "│# 정리" || fail "Y는 블록 원문 (Markdown 그대로)"
has '이 문서는 \*\*마크다운 렌더링\*\*을' || fail "Y: 굵게 표시(**)도 원문 그대로"
clear_input
keys C-k; text "xpdduo"; sleep 0.3
has "입력 · NORMAL" || fail "본문에서 편집 키는 아무것도 하지 않는다 (INSERT로도 가지 않는다)"
has "▌ 정리" || fail "본문 글은 그대로"
pass "본문 읽기 전용 버퍼: 맨 아래 줄에서 시작, [[ 블록, } 블록 안 문단, j 화면 줄, yy(감긴 문단은 한 줄·목록 표시는 글·코드 막대는 빠짐), V j y, Y 원문, 편집 키 없음"

# --- 찾기·턴 점프·마크. 같은 대화에서 이어서 ---
text "gg/항목"; wait_for "^/항목" || fail "/로 찾기 줄이 머리줄 자리(맨 아래 줄)에"
[ "$(cur_y)" = "$(( $("${TM[@]}" display -p -t ui '#{pane_height}') - 1 ))" ] && [ "$(cur_y)" = "$(( $(line_of "^/항목") - 1 ))" ] || fail "터미널 커서가 찾기 줄(화면 맨 아래 줄)에 있어야 한다 (한글 조합 글자가 여기에 그려진다, 커서 줄 $(cur_y))"
wait_for "\[1/5\]" || fail "치는 동안 찾은 결과"
keys Escape; sleep 0.2; wait_header || fail "Esc로 찾기 줄을 닫고 머리줄로"
text "/항목"; keys Enter; wait_for "/항목 \[1/5\]" || fail "Enter로 찾고 머리줄 오른쪽에 결과"
text "3n"; wait_for "/항목 \[4/5\]" || fail "3n"
[ "$(cur_y)" = "$(( $(line_of "안쪽 항목 B") - 1 ))" ] || fail "커서가 넷째 찾은 곳 줄에 (커서 줄 $(cur_y))"
text "nn"; wait_for "W \[1/5\]" || fail "끝에서 처음으로 돌면 W (nvim과 같다)"
keys Escape; sleep 0.3; has "\[1/5\]" && fail "normal Esc로 칠하기와 결과를 끈다"
text "G[t"; wait_for "▌ ❯ Markdown으로만" || fail "[t로 턴 처음 (사용자 질문)"
text "]t"; wait_for "▌ $TE" || fail "]t는 다음 턴이 없으면 맨 아래 줄"
text "[t]]ma"; text "G'a"; wait_for "▌ 정리" || fail "ma 뒤 'a로 마크 줄"
text "''"; wait_for "▌ $TE" || fail "''로 뛰기 전 자리"
text "gg"; keys C-o; wait_for "▌ $TE" || fail "Ctrl+o로 뛰기 목록 앞 자리"
pass "찾기·턴 점프·마크: / 찾기 줄(맨 아래 줄, 커서), 치는 동안 [1/5], Esc, Enter, 3n, W, Esc 칠하기 끄기, [t ]t, ma 'a '', Ctrl+o"

# --- $EDITOR: 화면과 키를 에디터에 넘겨준다. 가짜 에디터는 터미널에서 한 줄을 읽어 덧붙인다 (cancel이면 1로 끝난다) ---
cat > "$TMP/fake-editor.sh" <<'SH'
#!/bin/sh
printf 'EDITOR-OPEN\n'
IFS= read -r line
[ "$line" = cancel ] && exit 1
printf '%s\n%s\n' "$(cat "$1")" "$line" > "$1"
SH
chmod +x "$TMP/fake-editor.sh"
keys C-j; text "i원래 글"; keys Escape; sleep 0.2; keys C-g
wait_for "EDITOR-OPEN" || fail "Ctrl+G로 에디터에 화면을 넘겨준다"
text "에디터에서 쓴 글"; keys Enter
wait_for "│에디터에서 쓴 글" || fail "에디터가 끝나면 입력창 글이 바뀐다 (키가 porchr-ui가 아니라 에디터로 갔다)"
has "│원래 글" || fail "에디터는 입력창 글을 받았다"
has "$TE" || fail "돌아오면 다시 그린다"
text "u"; sleep 0.3; has "│에디터에서 쓴 글" && fail "u로 되돌린다 (실행 취소 한 번)"
keys C-g; wait_for "EDITOR-OPEN" || fail "다시 Ctrl+G"
text "cancel"; keys Enter
wait_for "에디터가 1(으)로 끝나서" || fail ":cq처럼 0이 아니면 그대로 두고 알린다"
has "│원래 글" || fail "입력창 글은 그대로"
pass "\$EDITOR: Ctrl+G로 화면·키를 넘겨주고, 끝나면 입력창 글을 바꾼다 (u로 되돌림), 0이 아니면 그대로"
keys Space; text "qq"; wait_for "\[ui 끝남\]"

# --- 테마·아이콘: [ui] theme·icons, 24비트 색 바탕, nerd 글리프, Space uC 미리 보기·Esc 되돌리기·Enter 정하기 ---
# 색은 tmux가 기억한 칸 속성(capture-pane -e)의 24비트 바탕색 코드로 본다 (latte base #eff1f5, mocha base #1e1e2e)
LATTE='48;2;239;241;245'; MOCHA='48;2;30;30;46'
printf "$KO"'[ui]\ntheme = "catppuccin-latte"\nicons = "nerd"\n' > "$PORCHR_CONFIG"
ui "$SIDB" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
sgr | grep -q "$LATTE" || fail "[ui] theme = catppuccin-latte: 화면 바탕이 latte base"
# 사용자 글 머리표는 아이콘 세트와 상관없이 ❯ (porchr-ui#8, Claude Code와 같다)
keys C-k; text "gg"; wait_for "❯ Markdown으로만" || fail "[ui] icons = nerd: 사용자 글 머리표는 nerd여도 ❯ (대화 맨 위)"
keys C-j
keys Space; text "uC"; wait_for "테마 고르기 (3개)" || fail "Space uC로 테마 고르기 창"
has "catppuccin-latte .*지금 테마" || fail "지금 테마 표시"
keys C-n; sleep 0.3
sgr | grep -q "$MOCHA" || fail "Ctrl+N으로 커서를 옮기면 바로 mocha로 미리 본다"
sgr | grep -q "$LATTE" && fail "미리 보기 동안 latte 바탕은 없다"
keys Escape; sleep 0.3
has "테마 고르기" && fail "Esc로 닫는다"
sgr | grep -q "$LATTE" || fail "Esc는 원래 테마(latte)로 되돌린다"
keys Space; text "uC"; wait_for "테마 고르기" || fail "다시 Space uC"
text "terminal"; sleep 0.3; keys Enter
wait_for 'theme = "terminal"' || fail "Enter로 정하면 설정 파일에 적는 법을 알린다"
sgr | grep -q '48;2;' && fail "terminal 테마는 바탕을 칠하지 않는다 (24비트 색이 없다)"
pass "테마·아이콘: [ui] theme latte 바탕, [ui] icons nerd 글리프, Space uC 미리 보기(Ctrl+N mocha), Esc 되돌리기, 거르고 Enter로 terminal"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# 테마는 화면 묶음 porchr-code의 theme 플러그인에 있다: 고르기 창에 출처, --no-plugins면 테마가 없어 색 없는 기본
printf "$KO"'[ui]\ntheme = "catppuccin-latte"\n' > "$PORCHR_CONFIG"
ui "$SIDB" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (테마 출처)"
keys Space; text "uC"; wait_for "테마 고르기 (3개)" || fail "Space uC로 테마 고르기 창 (테마 출처)"
has "플러그인 porchr-code" || fail "테마는 화면 묶음의 theme 플러그인에서 온다 (출처 칸)"
keys Escape
keys Space; text "qq"; wait_for "\[ui 끝남\]"
ui "$SIDB" --no-plugins
wait_for "테마 catppuccin-latte이(가) 없어서" || fail "--no-plugins면 화면 묶음도 없어서 고른 테마가 없다고 알린다"
sgr | grep -q "$LATTE" && fail "--no-plugins면 latte 바탕을 칠하지 않는다"
sgr | grep -q '38;2;\|38;5;' && fail "--no-plugins면 색이 없다 (24비트·256색 글자색이 없다)"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
pass "화면 묶음: 테마는 porchr-code theme 플러그인, --no-plugins면 테마가 없어 색 없는 기본"

# --- 투명: [ui] transparent = true면 테마의 Normal 바탕(mocha base)을 칠하지 않는다. 떠 있는 창 바탕(mocha mantle #181825)은 그대로, "all"이면 그것도 ---
MANTLE='48;2;24;24;37'
printf "$KO"'[ui]\ntheme = "catppuccin-mocha"\ntransparent = true\n' > "$PORCHR_CONFIG"
ui "$SIDB" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (투명)"
sgr | grep -q "$MOCHA" && fail "[ui] transparent = true: mocha base 바탕을 칠하지 않는다"
sgr | grep -q '38;2;' || fail "글 색은 테마 그대로 (24비트 글자색)"
keys Space; text " "; wait_for "세션 고르기 (" || fail "Space Space 세션 고르기 창"
sgr | grep -q "$MANTLE" || fail "떠 있는 창 바탕(NormalFloat mantle)은 그대로"
keys Escape
pass "투명: [ui] transparent = true면 Normal 바탕을 칠하지 않고, 떠 있는 창 바탕·글 색은 테마 그대로"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# transparent = "all"이면 떠 있는 창 바탕(NormalFloat mantle)도 칠하지 않는다 (porchr-ui#6). 자동완성 메뉴의 고른 줄(PmenuSel → Visual surface1) 바탕은 그대로
printf "$KO"'[ui]\ntheme = "catppuccin-mocha"\ntransparent = "all"\n' > "$PORCHR_CONFIG"
ui "$SIDB" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (투명 all)"
has "transparent" && fail "transparent = \"all\"은 받는 값이다 (설정 오류 알림이 없다)"
sgr | grep -q "$MOCHA" && fail "[ui] transparent = \"all\": mocha base 바탕을 칠하지 않는다"
keys Space; text " "; wait_for "세션 고르기 (" || fail "Space Space 세션 고르기 창 (투명 all)"
sgr | grep -q "$MANTLE" && fail "[ui] transparent = \"all\": 떠 있는 창 바탕(mantle)도 칠하지 않는다"
keys Escape
# 슬래시 명령 메뉴 (앞 장면의 가짜 claude가 initialize에 답해 코어가 명령 목록을 기억한다): Ctrl+N으로 둘째 줄을 고른다
text "i/comp"; wait_for "/compact .*Free up context" || fail "슬래시 명령 메뉴 (투명 all)"
keys C-n; wait_for "│/computer-use" || fail "Ctrl+N으로 다음 줄 (투명 all)"
sgr | grep -q "$MANTLE" && fail "[ui] transparent = \"all\": 자동완성 메뉴 바탕(Pmenu → NormalFloat mantle)도 칠하지 않는다"
sgr | grep -q '48;2;69;71;90' || fail "자동완성 메뉴의 고른 줄 바탕(PmenuSel → Visual surface1)은 그대로 칠한다"
keys Escape; wait_for "입력 · NORMAL" || fail "Esc로 메뉴를 닫고 NORMAL"
text "ggdG"; sleep 0.2
pass "투명 all: [ui] transparent = \"all\"이면 떠 있는 창 바탕도 칠하지 않고, 고른 줄 바탕은 그대로"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"

# --- 자동완성: 슬래시 명령(initialize의 설명·인자 힌트, 새 세션은 첫 질문 전에도), 낱말 (porchr-nvim, blink.cmp 키) ---
# 앞의 시험에서 가짜 claude가 initialize에 답했으니 코어가 명령 목록을 기억하고 있다 (상태 폴더의 commands.json)
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl"
# 가짜 claude는 --prompt-suggestions로 띄우면 턴 끝마다 이 글로 다음 질문 추천을 낸다
export PORCHR_FAKE_SUGGESTION="다음엔 시험을 돌려 줘"
SIDC="$("$BIN" new --cwd "$SANDBOX")"
ui "$SIDC" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (자동완성)"
text "i/comp"; wait_for "/compact .*Free up context" || fail "첫 질문 전에도 슬래시 명령 메뉴에 설명이 보여야 한다 (기억한 목록)"
has "<optional custom" || fail "메뉴에 인자 힌트 칸"
has "/computer-use" || fail "앞부분이 맞는 명령이 같이 보인다"
wait_for "┌ /compact ─" || fail "고른 줄에 잠깐 머물면 설명 창"
has "인자: <optional custom" || fail "설명 창에 인자 힌트"
has "┌ 입력 · INSERT" || fail "커서가 입력창 첫 줄이면 메뉴는 입력창 테두리(제목) 위에"
keys C-n; wait_for "│/computer-use" || fail "Ctrl+N으로 다음 줄, 고른 글을 미리 넣는다"
keys C-p; wait_for "│/compact" || fail "Ctrl+P로 앞 줄"
keys Enter; wait_for "│/compact <optional custom summarization instructions>" || fail "Enter는 /이름 까지 넣고 인자 힌트를 흐리게 보인다 (보내지 않는다)"
has "$TE" && fail "Enter 한 번으로는 보내지 않는다"
keys Enter; wait_for "$TE" || fail "Enter를 한 번 더 누르면 보낸다"
has "❯ /compact" || fail "보낸 글은 /compact"
pass "자동완성 슬래시 명령: 첫 질문 전에도 설명·인자 힌트, 설명 창, Ctrl+N/P 미리 넣기, Enter는 넣기만 → 다시 Enter로 보내기"
wait_for "│다음엔 시험을 돌려 줘" || fail "턴이 끝나면 다음 질문 추천이 빈 입력창에 흐리게 (--prompt-suggestions)"
has "┌ 입력 · NORMAL" || fail "INSERT에서 보내면 NORMAL (porchr-nvim normal_after_submit)"
keys Tab; text "A!"; wait_for "│다음엔 시험을 돌려 줘!" || fail "NORMAL Tab으로 다음 질문 추천을 넣는다 (보내지 않는다)"
[ "$(count "$TE")" -ge 2 ] && fail "Tab은 보내지 않는다"
keys Escape; text "cc"; sleep 0.2
pass "다음 질문 추천: 턴 끝 뒤 빈 입력창에 흐리게, Tab으로 넣기"
text "co"; wait_for "│compact" || fail "낱말: 보낸 글의 첫 후보를 두 글자부터 커서 뒤에 흐리게"
has "compact *기록" && fail "낱말 창은 쓰는 대로 뜨지 않는다 (손으로 열 때만)"
keys Tab; text "!"; wait_for "│compact!" || fail "Tab으로 흐린 낱말을 받는다"
keys BSpace BSpace BSpace BSpace BSpace BSpace BSpace BSpace; text "c"; sleep 0.2
has "│compact" && fail "한 글자는 흐린 글을 띄우지 않는다"
keys C-Space; wait_for "compact *기록" || fail "Ctrl+Space로 낱말 창을 연다"
keys C-Space; sleep 0.2
has "compact *기록" && fail "열린 메뉴에서 Ctrl+Space는 닫는다"
keys C-Space; wait_for "compact *기록" || fail "Ctrl+Space로 다시 연다"
keys C-n; wait_for "│compact" || fail "Ctrl+N으로 고르면 미리 넣는다"
keys Enter; sleep 0.3
has "compact *기록" && fail "고른 줄이 있으면 Enter는 넣고 닫는다"
[ "$(count "$TE")" -ge 2 ] && fail "고른 줄이 있으면 Enter는 보내지 않는다"
keys Escape; wait_for "입력 · NORMAL" || fail "Esc로 NORMAL"
text "cc"; text "xx /comp"; wait_for "/computer-use" || fail "글 가운데 /: 스킬 메뉴 (가짜 claude의 init에 스킬 52개)"
has "/compact .*Free up" && fail "글 가운데에서는 내장 명령(compact)을 보이지 않는다"
has "└ 스킬 " || fail "글 가운데 메뉴 아래 테두리에 스킬 표시"
keys Enter; wait_for "│xx /computer-use " || fail "글 가운데에서도 Enter는 /이름 까지 넣기"
keys Escape; wait_for "입력 · NORMAL" || fail "Esc로 NORMAL (글 가운데 뒤)"
pass "자동완성 글 가운데 /: 스킬만, Enter로 넣기"
pass "자동완성 낱말: 흐린 글(두 글자부터) Tab으로 받기, Ctrl+Space 창 열고 닫기, Ctrl+N 미리 넣기, Enter 넣기, Esc NORMAL"
keys Space; text "qq"; wait_for "\[ui 끝남\]"

# --- 세션 찾기: Space sg 찾기 창(위에 입력 줄, 아래 결과 줄), 치고 멈추면 찾는다, Ctrl+T 범위, Ctrl+N,
#     Enter로 다른 세션의 그 블록·찾은 말 위(/ 찾는 글이 되어 n으로 이어 찾는다), Space bb로 돌아오기, 다시 열면 그대로,
#     서브에이전트 안쪽(부모 블록을 편다), Space sw, --seq, 내장 Ctrl+F ---
"$BIN" stop > /dev/null
export PORCHR_STATE_DIR="$TMP/state-search"; answered
mkdir -p "$SANDBOX/sa" "$SANDBOX/sb"
# 가짜 claude 녹음은 코어가 띄울 때의 환경을 따른다. 세션마다 다른 녹음을 쓰려고 사이에 코어를 다시 띄운다
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SA="$("$BIN" new --cwd "$SANDBOX/sa")"
"$BIN" prompt "$SA" "코끼리 첫 질문" --wait > /dev/null
"$BIN" prompt "$SA" "둘째 질문도 코끼리" --wait > /dev/null
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/subagent_image.jsonl"
SB="$("$BIN" new --cwd "$SANDBOX/sb")"
"$BIN" prompt "$SB" "서브에이전트로 txt 파일을 읽어 줘" --wait > /dev/null
for _ in $(seq 1 50); do grep -q "코끼리" <<<"$("$BIN" search 코끼리 2>/dev/null)" && break; sleep 0.1; done
ui "$SB" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (세션 찾기)"
keys Space; text "sg"; wait_for "┌ 세션 찾기 · 모든 세션" || fail "Space sg로 세션 찾기 창 (처음 범위는 모든 세션)"
text "코끼리"; wait_for "질문 *코끼리 첫 질문" || fail "치고 멈추면 찾는다 (다른 세션의 질문)"
has "질문 *둘째 질문도 코끼리" || fail "같은 세션의 다른 질문도"
# 세션 이름도 첫 질문("코끼리 첫 질문")이라 종류 칸까지 넣어 찾는다
[ "$(line_of '질문  둘째 질문도 코끼리')" -lt "$(line_of '질문  코끼리 첫 질문')" ] || fail "최신 순"
keys C-t; wait_for "┌ 세션 찾기 · .*sb 아래" || fail "Ctrl+T 이 폴더 아래만 (창 제목에 범위)"
wait_for "찾은 것 없음" || fail "이 폴더(sb) 아래에는 코끼리가 없다"
keys C-t; wait_for "질문 *코끼리 첫 질문" || fail "Ctrl+T 다시 모든 세션"
pass "세션 찾기: Space sg 창, 치고 멈추면 찾기, 질문 결과 줄, 최신 순, Ctrl+T 범위"
# 첫 줄(둘째 질문) → 둘째 줄(첫 질문)
keys C-n; sleep 0.2
keys Enter; wait_session "$SA" || fail "Enter로 그 세션으로 바꾼다"
has "┌ 세션 찾기" && fail "Enter로 가면 창이 닫힌다"
wait_for "▌ ❯ 코끼리 첫 질문" || fail "그 메시지 블록으로 간다"
wait_for "/코끼리 \[1/2\]" || fail "찾은 말이 / 찾는 글이 되고 커서는 첫 질문의 그 말 위 [1/2]"
text "n"; wait_for "/코끼리 \[2/2\]" || fail "n으로 이어 찾는다"
has "▌ ❯ 둘째 질문도 코끼리" || fail "n은 둘째 질문으로"
keys Space; text "bb"; wait_session "$SB" || fail "Space bb로 찾기 전 세션에 돌아온다"
keys Space; text "sg"; wait_for "찾기 › 코끼리" || fail "다시 열면 지난 말이 그대로"
# 결과 줄은 세션을 바꿀 때 뜬 알림에 덮일 수 있어서 안내 줄로 본다 (둘 중 둘째에 커서)
has "Esc 닫기 · 2/2" || fail "다시 열면 지난 결과와 커서가 그대로"
pass "세션 찾기: Enter로 다른 세션의 그 블록, / 찾는 글·n, Space bb로 돌아오기, 다시 열면 그대로"
# 서브에이전트 안쪽 도구 제목: 부모 Agent 블록을 펴고 그 말 위로 (같은 세션)
keys C-c; text "printf"; wait_for "↳도구 .*for f in .*printf" || fail "서브에이전트 안쪽 결과는 ↳"
# 부모의 지시 글에도 같은 명령이 있다 (셋 중 둘째가 안쪽 도구 줄): 결과의 앞뒤 글이 맞는 곳으로
keys Enter; wait_for "/printf \[2/3\]" || fail "서브에이전트 안쪽: 지시 글이 아니라 안쪽 도구 줄의 그 말 위"
has "┌ 세션 찾기" && fail "창이 닫힌다 (서브에이전트)"
[ "$(cur_y)" -eq "$(( $(line_of "✓ Bash for f in") - 1 ))" ] || fail "커서는 펴진 부모 블록 안의 그 줄 (커서 $(cur_y), 그 줄 $(line_of "✓ Bash for f in"))"
pass "세션 찾기: 서브에이전트 안쪽은 부모 블록을 펴고 그 말 위로"
# Space sw: 커서 낱말로 연다 (대화 창에서 /로 낱말 위에 둔다). Space bb로 SA에 돌아가 그 대화 창에서 (세션 찾기의 Enter로 대화 창에 있다)
keys Space; text "bb"; wait_session "$SA" || fail "Space bb로 SA에"
# 머리줄의 이름이 대화보다 먼저 바뀔 수 있다: 대화가 그려진 뒤에 찾는다
wait_for "❯ 코끼리 첫 질문" || fail "SA의 대화"
text "/첫"; keys Enter; wait_for "/첫 .*\[1/1\]" || fail "/로 찾는다"
keys Space; text "sw"; wait_for "찾기 › 첫" || fail "Space sw는 커서 낱말로 연다"
wait_for "질문 *코끼리 첫 질문" || fail "Space sw로 연 창도 바로 찾는다"
keys Escape; sleep 0.2
has "┌ 세션 찾기" && fail "Esc로 닫는다"
pass "세션 찾기: Space sw 커서 낱말, Esc 닫기"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# porchr ui <id> --seq <n>: 그 자리에서 연다 (세션은 앞 인자나 --session)
SEQ1="$("$BIN" search 첫 --session "$SA" --kind user --json | python3 -I -c 'import json,sys; print(json.loads(sys.stdin.readline())["seq"])')"
ui "$SA" --seq "$SEQ1" --plugin "'$TMP/nvim-copy'"
wait_for "▌ ❯ 코끼리 첫 질문" || fail "--seq로 그 메시지 블록에서 연다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
ui --session "$SA" --seq "$SEQ1" --plugin "'$TMP/nvim-copy'"
wait_for "▌ ❯ 코끼리 첫 질문" || fail "--session <id> --seq도"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "세션 찾기: porchr ui <id> --seq <n> (--session도)"
# 내장 키맵 (플러그인 없이): Ctrl+F
ui "$SA" --no-keymap
keys C-f; wait_for "┌ 세션 찾기 · 모든 세션" || fail "내장 키맵 Ctrl+F로 세션 찾기"
keys Escape; sleep 0.2
keys C-q; wait_for "\[ui 끝남\]"
pass "세션 찾기: 내장 키맵 Ctrl+F"

# --- 설치: 실행 파일 옆 share의 플러그인(Homebrew 자리), 깐 porchr와 도는 코어의 버전 차이 ---
TM=("${TM_DEFAULT[@]}")
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SIDI="$("$BIN" new --cwd "$SANDBOX")"
mkdir -p "$TMP/brew/Cellar/porchr/9/bin" "$TMP/brew/bin" "$TMP/brew/Cellar/porchr/9/share/porchr/plugins" "$TMP/empty-data"
cp "$UI" "$TMP/brew/Cellar/porchr/9/bin/porchr-ui"
ln -s ../Cellar/porchr/9/bin/porchr-ui "$TMP/brew/bin/porchr-ui"
cp -R "$NVIM" "$TMP/brew/Cellar/porchr/9/share/porchr/plugins/porchr-nvim"
install_code "$TMP/brew/Cellar/porchr/9/share/porchr/plugins"
# 깐 porchr인 척: --version만 다른 판으로 답하고 나머지는 진짜에게
printf '#!/bin/sh\n[ "$1" = --version ] && { echo "porchr 9.9.9"; exit 0; }\nexec "%s" "$@"\n' "$BIN" > "$TMP/brew/bin/porchr"; chmod +x "$TMP/brew/bin/porchr"
"${TM[@]}" kill-session -t ui >/dev/null 2>&1 || true
"${TM[@]}" new-session -d -s ui -x 100 -y 36 -c "$SANDBOX" \
  "env PATH='$PATH' PORCHR_UI_CLIPBOARD=off PORCHR_SOCKET='$PORCHR_SOCKET' PORCHR_STATE_DIR='$PORCHR_STATE_DIR' PORCHR_CONFIG='$PORCHR_CONFIG' PORCHR_DATA_DIR='$TMP/empty-data' '$TMP/brew/bin/porchr-ui' $SIDI; echo '[ui 끝남]'; sleep 60"
wait_header || fail "링크로 부른 porchr-ui가 떠야 한다"
wait_for "입력 · NORMAL" || fail "데이터 폴더가 비어 있으면 실행 파일 옆 ../share/porchr/plugins의 porchr-nvim (Homebrew)"
"${TM[@]}" capture-pane -t ui -p -e | grep -q "38;5;" || fail "실행 파일 옆 share의 화면 묶음도 찾는다 (terminal 테마의 256색: 머리줄 권한 모드)"
wait_for "porchr 9.9.9 installed · core $("$BIN" --version | cut -d' ' -f2) running · porchr stop when no turn is running" || fail "옆의 porchr가 도는 코어와 판이 다르면 에이전트 줄에 (idle에도)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "설치: 실행 파일 옆 share의 플러그인(Homebrew 자리), 깐 porchr와 도는 코어의 판 차이는 에이전트 줄에"

# --- NFD 한글: Finder가 만든 이름처럼 풀어진 한글은 그릴 때만 완성형으로 보낸다.
# tmux 3.5a는 풀어진 가운뎃소리·끝소리 자모를 한 칸씩 세어 뒤 글자를 민다 (porchr-ui는 2칸으로 센다) ---
ui "$SIDI" --no-keymap
NAME="[보고서_최종.txt] 끝"; PAT='│\[보고서_최종\.txt\] 끝'
text "$NAME"; wait_for "$PAT" || fail "NFC로 친 이름"
L_NFC="$(screen | grep -- "$PAT")"; X_NFC="$("${TM[@]}" display -p -t ui '#{cursor_x}')"
keys C-c; sleep 0.3; has "$PAT" && fail "Ctrl+C로 입력을 지운다"
text "$(python3 -c 'import sys, unicodedata; sys.stdout.write(unicodedata.normalize("NFD", sys.argv[1]))' "$NAME")"
wait_for "$PAT" || fail "NFD로 친 이름도 tmux에는 완성형으로 그린다"
[ "$(screen | grep -- "$PAT")" = "$L_NFC" ] || fail "NFD 줄이 NFC 줄과 같아야 한다 (뒤 글자·테두리가 밀리지 않는다)"
[ "$("${TM[@]}" display -p -t ui '#{cursor_x}')" = "$X_NFC" ] || fail "커서 열도 같다"
keys C-q; wait_for "\[ui 끝남\]"
pass "NFD 한글: 그릴 때만 완성형으로, tmux 화면 줄·커서가 NFC로 친 것과 같다"

# --- 기본값 tmux: 설정 파일 없는 tmux 서버(-f /dev/null). 위 시험 대부분도 이 서버에서 돈다.
# 사용자 tmux와 다른 기본값을 굳혀 둔다. 바뀌면 porchr-ui 안내서 "tmux에서" 줄도 고친다 ---
ui "$SIDI" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim"
TV="$("${TM[@]}" -V)"
[ "$("${TM[@]}" show -sv extended-keys)" = off ] || fail "기본값 tmux의 extended-keys는 off ($TV)"
[ "$("${TM[@]}" show -gv allow-passthrough)" = off ] || fail "기본값 tmux의 allow-passthrough는 off ($TV)"
ESC_TIME="$("${TM[@]}" show -sv escape-time)"
text "i"; wait_for "입력 · INSERT" || fail "INSERT"
text "가나다 한글"; wait_for "│가나다 한글" || fail "한글 글자가 입력창에"
keys M-Enter; text "둘째"; keys C-j; text "셋째"
wait_for "│셋째" || fail "Alt+Enter·Ctrl+J는 기본값 tmux에서도 줄바꿈"
# 한글 상태 Ctrl 키: tmux가 C-ㅜ 키를 받으면(send-keys, extended-keys on으로 터미널에서 새 방식으로 받을 때도) 키보드 확장을 요청하지 않은
# porchr-ui에는 Ctrl을 빼고 자모만 보낸다 → 글자로 들어간다 (안내서). 기본값 tmux에서 Ghostty가 옛 방식으로 보내는 ^N은 send-keys로 볼 수 없다
keys C-ㅜ; wait_for "│셋째ㅜ" || fail "tmux가 받은 C-ㅜ 키는 맨 ㅜ로 온다 (안내서의 안내가 맞는지)"
keys BSpace; sleep 0.3; has "│셋째ㅜ" && fail "BS로 ㅜ를 지운다"
has "│둘째" || fail "Alt+Enter 줄바꿈"
has "❯ 가나다" && fail "줄바꿈 키로 보내면 안 된다"
T0="$(python3 -c 'import time; print(time.time())')"
keys Escape; wait_for "입력 · NORMAL" || fail "Esc로 NORMAL"
ESC_MS="$(python3 -c "import time; print(int((time.time() - $T0) * 1000))")"
# 문턱은 tmux 3.5 전 기본값(500ms)을 가려낼 만큼
[ "$ESC_MS" -lt 400 ] || fail "Esc는 0.4초 안에 먹어야 한다 (${ESC_MS}ms, escape-time $ESC_TIME. 안내서: 3.5 전 tmux면 escape-time 10)"
# Shift+Enter: 키보드 확장을 요청하지 않은 porchr-ui에는 tmux가 그냥 Enter로 보낸다 → 글이 보내진다 (안내서에 적는다)
keys S-Enter
wait_for "❯ 가나다 한글" || fail "기본값 tmux의 Shift+Enter는 Enter로 온다 (안내서의 안내가 맞는지)"
wait_count "$TE" 1 || fail "턴이 끝나야 한다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "기본값 tmux ($TV, escape-time $ESC_TIME): 한글, Alt+Enter·Ctrl+J 줄바꿈, Esc ${ESC_MS}ms, Shift+Enter는 Enter로·tmux가 받은 C-ㅜ는 ㅜ로 옴 (extended-keys off), allow-passthrough off"

# --- 백그라운드 작업 줄·effort: 첫 턴이 끝나도 남은 작업 둘(백그라운드 명령·서브에이전트)이 입력창 밑 한 줄에, 트리에 ↻,
# Space ab로 그 작업을 띄운 블록, 둘째 턴에서 다 끝나면 줄이 없다. 머리줄 모델 옆에 get_settings의 effort ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/background_tasks.jsonl" PORCHR_FAKE_DELAY=0.002 PORCHR_FAKE_EFFORT=xhigh
SBG="$("$BIN" new --cwd "$SANDBOX")"
ui "$SBG" --plugin "'$TMP/nvim-copy'"
wait_for "┌ 입력 · NORMAL" || fail "porchr-nvim"
keys Space; text "ab"; wait_for "도는 백그라운드 작업이 없다" || fail "작업이 없으면 Space ab는 알린다"
text "i"; text "빌드는 백그라운드로"; keys Enter
wait_for "$TE" || fail "첫 턴 끝"
wait_for "↻ 백그라운드 2 · local_bash Build the core · general-purpose Review the diff" || fail "턴이 끝나도 도는 작업 둘이 입력창 밑에 (받은 종류·설명 그대로)"
has "Review the diff… · <leader>ab 가기$" || fail "100칸에서는 다 들어가지 않는 진행 수를 빼고 …, 키 안내는 남긴다"
[ "$(line_of '↻ 백그라운드 2')" = "$(( $(header_row) - 1 ))" ] || fail "백그라운드 작업 줄은 머리줄 바로 위"
[ "$(line_of '↻ 백그라운드 2')" = "$(( $(line_of '^└') + 1 ))" ] || fail "입력창 바로 밑"
wait_hdr "| eff xhigh" || fail "머리줄 왼쪽 끝 effort (get_settings의 applied.effort)"
# 세션 트리: 쉬지만 백그라운드 작업이 남은 세션은 ↻ (코어 세션 목록의 backgroundTaskCount, porchr#56)
keys Space; text "e"; wait_for "│.*↻  " || fail "트리: 쉬지만 백그라운드 작업이 남은 세션은 ↻"
text "q"; wait_for_gone "│.*↻  " || fail "트리 q로 닫기"
keys Space; text "ab"; sleep 0.3
screen | grep -q "▌.*Bash cargo build" || fail "Space ab는 대화 창의 첫 작업(백그라운드 명령)을 띄운 블록으로"
keys Space; text "ab"; sleep 0.3
screen | grep -q "▌.*Agent Review the diff" || fail "다시 누르면 다음 작업(서브에이전트)을 띄운 블록"
keys C-j; wait_for "┌ 입력 · NORMAL" || fail "Ctrl+j로 입력창"
text "i"; text "끝났어?"; keys Enter
wait_for "둘 다 끝났다." || fail "둘째 턴"
sleep 0.3; has "↻ 백그라운드" && fail "다 끝나면 줄이 없다"
keys Space; text "e"; wait_for "┌ 세션 " || fail "트리"
has "│.*↻  " && fail "작업이 다 끝나면 트리도 쉼 아이콘"
text "q"; sleep 0.2
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# 이 녹화·effort로 띄운 코어를 끈다: 뒤 장면이 제 녹화로 돌게
"$BIN" stop > /dev/null
unset PORCHR_FAKE_EFFORT
pass "백그라운드 작업 줄: 턴이 끝나도 입력창 밑에·트리에 ↻, Space ab로 그 블록, 끝나면 사라진다. 머리줄 모델 옆 effort"

# --- 영어: 설정 파일에 lang이 없으면 porchr-ui 글이 영어다 (셸 로케일은 보지 않는다).
# 단위 시험은 한국어로 못 박혀 있어서 영어 글은 여기서 본다. 데이터 폴더의 porchr-nvim은 앞 장면이 지웠다 → 사본 ---
printf "$CORE_KEEP" > "$PORCHR_CONFIG"
LC_ALL=ko_KR.UTF-8 "$UI" --help | grep -q "attaches to the core and shows one agent session" || fail "lang이 없으면 --help는 영어 (로케일이 ko여도)"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SEN="$("$BIN" new --cwd "$SANDBOX")"
ui "$SEN" --plugin "'$TMP/nvim-copy'"
wait_for "┌ Input · NORMAL" || fail "영어 입력창 제목 (porchr-nvim 모드 이름은 그대로)"
keys Space; text "ap"
wait_for "Which permission mode should claude start in?" || fail "영어 처음 실행 창 (Space ap)"
has "First run · Permission mode" || fail "영어 처음 실행 창 제목"
keys Escape; sleep 0.3
text "i"; text "hi"; keys Enter
wait_for "$TE" || fail "영어 턴 끝 줄"
# porchr-nvim 키 설명·묶음 이름도 영어 (porchr.lang())
keys Space; wait_for "a  *→ +agent" || fail "영어 which-key 창에 porchr-nvim 묶음 이름"
has "q  *→ +quit" || fail "영어 which-key 창의 묶음 이름 (나가기)"
keys Escape; sleep 0.2
keys Space; text "sk"; wait_for "Keymap (" || fail "영어 키맵 목록"
text "background"; wait_for "<leader>ab  Go to background task" || fail "영어 키맵 목록에 porchr-nvim 설명 (Space ab)"
keys Escape; sleep 0.2
keys Space; text "n"; wait_for "Notifications (" || fail "영어 지난 알림 창"
has "Plugins: " || fail "지난 알림에 영어 기록 (읽은 플러그인)"
keys Escape; sleep 0.2
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$CORE_KEEP"'[ui]\nnotify = "loud"\n' > "$PORCHR_CONFIG"
ui "$SEN" --plugin "'$TMP/nvim-copy'"
wait_for "Couldn't read the notification setting, using the bell" || fail "영어 주의 알림"
has "┌ Warning" || fail "주의 알림은 테두리에 제목"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "영어 (lang 없음): --help, 입력창 제목, 처음 실행 창, 턴 끝 줄, porchr-nvim which-key·키맵 목록, 지난 알림, 주의 알림 제목"
# 턴 끝 알림: UI 창이 뒤에 있을 때 그 세션의 턴이 끝나면 벨. notify_turn_end = false면 울리지 않는다
bell_after_turn() {
  "${TM[@]}" new-window -d -t ui:1 "sleep 60"
  "${TM[@]}" select-window -t ui:1
  "$BIN" prompt "$SEN" "$1" --wait > /dev/null || true
  sleep 0.5
  "${TM[@]}" display -p -t ui:0 '#{window_bell_flag}'
  "${TM[@]}" select-window -t ui:0
  "${TM[@]}" kill-window -t ui:1
}
printf "$CORE_KEEP"'[ui]\nnotify_turn_end = false\n' > "$PORCHR_CONFIG"
ui "$SEN" --plugin "'$TMP/nvim-copy'"; wait_for "┌ Input · NORMAL" || fail "porchr-nvim"
[ "$(bell_after_turn "둘째 턴")" = 0 ] || fail "notify_turn_end = false면 턴 끝에 벨이 없다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$CORE_KEEP" > "$PORCHR_CONFIG"
ui "$SEN" --plugin "'$TMP/nvim-copy'"; wait_for "┌ Input · NORMAL" || fail "porchr-nvim"
[ "$(bell_after_turn "셋째 턴")" = 1 ] || fail "뒤에 있는 UI 창의 세션 턴이 끝나면 벨 표시 (기본 notify_turn_end = true)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
pass "턴 끝 알림: 뒤에 있는 UI 창의 세션 턴이 끝나면 tmux 벨 표시, notify_turn_end = false면 없음"

# --- 에이전트 프로세스 닫기 (이어서: 앞 장면의 세션, porchr#57): porchr-nvim Space bx는 쉬는 세션의 에이전트 프로세스를 묻지 않고
#     닫는다 (코어 session.close: porchr ls에 exited, 닫았다는 알림), 끝남이면 알리기만, 다음 글이 다시 띄운다 ---
ui "$SEN" --plugin "'$TMP/nvim-copy'"; wait_for "┌ 입력 · NORMAL" || fail "porchr-nvim"
LS="$("$BIN" ls)"; grep "$SEN" <<<"$LS" | grep -q " idle " || fail "닫기 전에는 쉼: $LS"
keys Space; text "bx"
wait_for "닫았다" || fail "Space bx: 쉬는 세션은 묻지 않고 닫는다"
has "에이전트 프로세스 닫기 " && fail "쉬는 세션은 확인 창이 없다"
LS="$("$BIN" ls)"; grep "$SEN" <<<"$LS" | grep -q " exited " || fail "프로세스가 끝났다: $LS"
keys Space; text "bx"
wait_for "프로세스가 없다" || fail "끝남이면 알리기만"
"$BIN" prompt "$SEN" "닫은 뒤 다시" --wait > /dev/null || fail "다음 글이 에이전트를 다시 띄운다"
LS="$("$BIN" ls)"; grep "$SEN" <<<"$LS" | grep -q " idle " || fail "다시 띄운 뒤 쉼: $LS"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "에이전트 프로세스 닫기: Space bx는 쉬는 세션을 바로 닫는다(exited, 알림), 끝남이면 알리기만, 다음 글이 다시 띄운다"

# --- /clear 새 세션: 보던 화면이 새 세션으로 옮겨 간다(쓰던 글도), 맨 위 이어짐 줄 Enter로 앞 세션 끝에,
#     그 끝 줄 Enter로 다시 새 세션 ---
"$BIN" stop > /dev/null
STATE_BEFORE_CLEAR="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-clear"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SCL="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$SCL" "첫 질문" --wait > /dev/null
ui "$SCL" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (/clear)"
keys i; text "이어 쓰던 글"; keys Escape
# 다른 클라이언트가 /clear를 보내도 이 세션을 보던 UI는 같이 옮겨 간다
"$BIN" prompt "$SCL" "/clear" --wait > /dev/null
NEWC="$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["clearedTo"][0])' "$PORCHR_STATE_DIR/sessions/$SCL/session.json")"
wait_for "── /clear: 앞 대화는 세션 ${SCL:0:8}에 있다 (Enter) ──" || fail "보던 화면이 새 세션으로 옮겨 가고 맨 위에 앞 세션을 가리키는 줄"
has "/clear: 새 대화는 세션 ${NEWC:0:8}다" || fail "옮겨 갔다고 알린다"
has "이어 쓰던 글" || fail "쓰던 글도 같이 간다"
has "❯ 첫 질문" && fail "새 세션에는 앞 대화가 없다"
keys C-c; keys C-k; sleep 0.2
keys g g; sleep 0.2; keys Enter
wait_for "── /clear: 새 대화는 세션 ${NEWC:0:8}에서 이어진다 (Enter) ──" || fail "맨 위 줄 Enter로 앞 세션 (끝에 새 세션을 가리키는 줄)"
has "❯ 첫 질문" || fail "앞 세션에는 앞 대화"
keys C-k; sleep 0.2; keys G; sleep 0.2; keys Enter
wait_for "── /clear: 앞 대화는 세션 ${SCL:0:8}에 있다 (Enter) ──" || fail "끝 줄 Enter로 다시 새 세션"
pass "/clear: 보던 화면이 새 세션으로 옮겨 간다(쓰던 글도), 앞뒤 세션을 잇는 줄의 Enter로 오간다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
export PORCHR_STATE_DIR="$STATE_BEFORE_CLEAR"

# --- 세션 우편함 화면: main이 띄운 sub의 도구 블록(그 sub 줄, Enter로 sub), 입력창 밑 도는 sub 줄·Space as,
#     sub 맨 앞 받은 글 줄(Enter로 main), 트리 sub 줄의 우편함 수, 기다리지 않고 쉰 main이 끝 보고로 연 턴(끝 보고 줄, Enter로 sub),
#     우회 모드 세션의 잡아 둔 글 답 창(전한다 → 받은 글로 턴) ---
"$BIN" stop > /dev/null
STATE_BEFORE_MAIL="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-mail"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
export PORCHR_FAKE_SCRIPT_DIR="$TMP/mail-script"; mkdir -p "$PORCHR_FAKE_SCRIPT_DIR" "$SANDBOX/mailmain/w" "$SANDBOX/mailbp"
printf '%s' '{"calls":[{"name":"session_spawn","arguments":{"message":"w를 맡아 줘","cwd":"w"}}],"reply":"기다리지 않고 쉰다"}' > "$PORCHR_FAKE_SCRIPT_DIR/mailmain.0.json"
printf '%s' '{"reply":"보고 받음"}' > "$PORCHR_FAKE_SCRIPT_DIR/mailmain.1.json"
printf '%s' '{"sleep":14,"reply":"w 결과 첫 줄\n\nw 결과 둘째 줄"}' > "$PORCHR_FAKE_SCRIPT_DIR/w.0.json"
printf '%s' '{"reply":"덧붙인 일 끝"}' > "$PORCHR_FAKE_SCRIPT_DIR/w.1.json"
MM="$("$BIN" new --cwd "$SANDBOX/mailmain")"
"$BIN" prompt "$MM" "w에게 맡겨" --wait > /dev/null
SUBW="$(python3 -I - "$PORCHR_STATE_DIR/sessions" "$MM" <<'PY'
import json, os, sys
for d in os.listdir(sys.argv[1]):
    p = os.path.join(sys.argv[1], d, "session.json")
    if os.path.exists(p) and json.load(open(p)).get("parentSessionId") == sys.argv[2]:
        print(d)
PY
)"
[ -n "$SUBW" ] || fail "가짜 claude 각본으로 main이 sub를 띄운다"
ui "$MM" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (우편함)"
wait_for "⇢ sub ${SUBW:0:8} \"w를 맡아 줘\" · 도는 중 (Enter)" || fail "session_spawn 블록에 띄운 sub 줄 (이름·상태)"
wait_for "⇉ 도는 sub 1 · w를 맡아 줘 도는 중 · <leader>as 가기" || fail "입력창 밑에 도는 sub 줄"
OUT="$("$BIN" send "$SUBW" "끝나면 이것도")"; grep -q "대기" <<<"$OUT" || fail "도는 sub에 보낸 글은 대기: $OUT"
keys Space; text "e"; wait_for "w를 맡아 줘.*✉1" || fail "트리 sub 줄에 우편함에 기다리는 글 수"
keys Space; text "e"; sleep 0.3
keys Space; text "as"
wait_for "✉ 세션 ${MM:0:8} \"w에게 맡겨\"가 보낸 글 (Enter)" || fail "Space as로 도는 sub에 가고, 맨 앞에 받은 글 줄"
has "^  w를 맡아 줘" || fail "받은 글 그대로"
has "의 sub" || fail "sub 머리줄"
keys C-k; sleep 0.2; keys g g; sleep 0.2; keys Enter
wait_for "기다리지 않고 쉰다" || fail "받은 글 줄의 Enter로 보낸 세션(main)에"
keys C-k; sleep 0.2; text "/sub 띄우기"; keys Enter; sleep 0.2; keys Enter
wait_for "✉ 세션 ${MM:0:8}" || fail "session_spawn 블록의 Enter로 그 sub에"
wait_for "w 결과 둘째 줄" || wait_for "w 결과 둘째 줄" || fail "sub의 턴이 끝난다"
keys C-k; sleep 0.2; keys g g; sleep 0.2; keys Enter
wait_for "↩ sub ${SUBW:0:8} \"w를 맡아 줘\"의 끝 보고 (Enter)" || fail "기다리지 않고 쉰 main은 sub의 끝 보고로 턴을 연다 (끝 보고 줄)"
wait_for "보고 받음" || fail "끝 보고로 연 main 턴"
has "^  w 결과 첫 줄" || fail "끝 보고에 sub의 마지막 글 그대로"
has "⇢ sub ${SUBW:0:8} \"w를 맡아 줘\" · 쉼 (Enter)" || fail "sub 줄 상태가 바뀐다"
wait_for_gone "⇉ 도는 sub" || fail "도는 sub가 없으면 줄도 없다"
keys C-k; sleep 0.2; text "/의 끝 보고"; keys Enter; sleep 0.2; keys Enter
wait_for "✉ 세션 ${MM:0:8}" || fail "끝 보고 줄의 Enter로 그 sub에"
pass "우편함 화면: session_spawn 블록의 sub 줄(Enter), 도는 sub 줄·Space as, 받은 글 줄·끝 보고 줄(Enter로 보낸 세션), 트리 우편함 수"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
BYP="$("$BIN" new --cwd "$SANDBOX/mailbp" --permission-mode bypassPermissions)"
"$BIN" send --from "$MM" "$BYP" "잡아 둘 글"$'\n'"둘째 줄" > /dev/null
ui "$BYP" --plugin "'$TMP/nvim-copy'"
wait_for "잡아 둔 글" || fail "우회 모드 세션에 다른 세션이 보낸 글은 잡아 둔 글 답 창"
has "세션 ${MM:0:8} \"w에게 맡겨\"가 보낸 글" || fail "잡아 둔 글 답 창에 보낸 세션"
has "둘째 줄" || fail "잡아 둔 글 답 창에 글 전부"
has "1\. 전한다" || fail "답은 전한다·버린다"
settle; keys Enter
wait_for "✉ 세션 ${MM:0:8} \"w에게 맡겨\"가 보낸 글 (Enter)" || fail "전하면 받은 글로 턴"
wait_for "$TE" || fail "받은 글로 연 턴이 끝난다"
pass "우편함 화면: 우회 모드 세션의 잡아 둔 글 답 창(보낸 세션·글 전부), 전한다 → 받은 글 줄로 턴"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_SCRIPT_DIR
export PORCHR_STATE_DIR="$STATE_BEFORE_MAIL"

# --- 흐름 화면: 에이전트가 넘기면 사용자의 문 답 창(제목·보고 전부·답 넷), 보고를 고쳐서 승인($EDITOR로 보고 파일),
#     승인하면 보던 화면이 다음 단계로 따라간다(맨 앞 이어짐 줄·앞 단계 보고 줄), 이어짐 줄 Enter로 오가기, 흐름 보기(Space af: 단계 줄·상태·
#     보고 미리 보기, Enter로 그 단계), 트리 main 줄의 단계 표시, 사용자가 직접 넘기기(Space ah: 입력창의 글이 보고,
#     이름을 주지 않으면 "Step N"), 흐름 보기 Ctrl+E로 흐름 끝내기·다시 열기. 단계 이름은 에이전트가 넘길 때 준다 (기본 틀은 없다) ---
"$BIN" stop > /dev/null
STATE_BEFORE_FLOW="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-flow"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
# 단계마다 새 프로세스가 같은 폴더에 뜬다: 각본은 `<폴더>.g<몇째 프로세스>.<n>.json`
export PORCHR_FAKE_SCRIPT_DIR="$TMP/flow-script"; mkdir -p "$PORCHR_FAKE_SCRIPT_DIR" "$SANDBOX/flowui"
printf '%s' '{"calls":[{"name":"flow_handoff","arguments":{"report":"# 요청 파악 보고\n\n- 목표: 화면 시험\n- 남은 것: 분석","step":"요청 파악","next_step":"분석"}}],"reply":"넘겼다"}' > "$PORCHR_FAKE_SCRIPT_DIR/flowui.g0.0.json"
printf '%s' '{"reply":"보고를 받았다"}' > "$PORCHR_FAKE_SCRIPT_DIR/flowui.g1.0.json"
printf '%s' '{"reply":"리서치를 시작한다"}' > "$PORCHR_FAKE_SCRIPT_DIR/flowui.g2.0.json"
step_of() { python3 -I - "$PORCHR_STATE_DIR/flows" "$1" <<'PY'
import json, os, sys
for d in os.listdir(sys.argv[1]):
    p = os.path.join(sys.argv[1], d, "flow.json")
    steps = json.load(open(p))["steps"] if os.path.exists(p) else []
    if len(steps) >= int(sys.argv[2]):
        print(steps[int(sys.argv[2]) - 1]["sessionId"])
PY
}
FL1="$("$BIN" new --cwd "$SANDBOX/flowui")"
ui "$FL1" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (흐름)"
keys i; text "흐름 시작"; keys Enter
wait_for "┌ 흐름 넘기기" || fail "에이전트가 넘기면 사용자의 문 답 창"
has '흐름 넘기기: 단계 1 "요청 파악" → 단계 2 "분석"' || fail "문의 제목: 앞뒤 단계"
has "남은 것: 분석" || fail "답 창에 보고 전부"
has "보고 파일: " || fail "답 창에 보고 파일 자리"
has "1\. 승인" && has "2\. 보고를 고쳐서 승인" && has "3\. 거절" || fail "답: 승인·고쳐서 승인·거절"
settle; keys 2
wait_for "EDITOR-OPEN" || fail "보고를 고쳐서 승인: \$EDITOR로 보고 파일"
text "cancel"; keys Enter
wait_for "승인하지 않았다" || fail "에디터가 0이 아니면(:cq) 승인하지 않는다"
has "┌ 흐름 넘기기" || fail "문은 그대로 기다린다"
settle; keys 2
wait_for "EDITOR-OPEN" || fail "다시 고쳐서 승인"
text "사용자가 고친 줄"; keys Enter
wait_for '── 흐름: 단계 2 "분석" · 앞 단계(1 "요청 파악")는 세션 '"${FL1:0:8}"'에 있다 (Enter) ──' || fail "승인하면 보던 화면이 다음 단계로 따라간다 (맨 앞 이어짐 줄)"
FL2="$(step_of 2)"; [ -n "$FL2" ] || fail "다음 단계 세션"
has "흐름: 다음 단계로 왔다 · 단계 2 \"분석\", 세션 ${FL2:0:8}" || fail "옮겨 왔다고 알린다"
wait_for '⇤ 단계 1 "요청 파악"의 보고 (사용자가 고쳤다) · 세션 '"${FL1:0:8}"' "흐름 시작" (Enter)' || fail "다음 단계 첫 글은 앞 단계 보고 줄"
has "사용자가 고친 줄" || fail "고친 보고 그대로"
wait_for "보고를 받았다" || fail "다음 단계는 보고로 첫 턴"
has "❯ 흐름 시작" && fail "다음 단계에는 앞 단계 대화가 없다"
keys Escape; keys C-k; sleep 0.2; keys g g; sleep 0.2; keys Enter
wait_for '── 흐름: 다음 단계(2 "분석")는 세션 '"${FL2:0:8}"'에서 이어진다 (Enter) ──' || fail "맨 위 줄 Enter로 앞 단계 (끝에 다음 단계를 가리키는 줄)"
has "→ 보고를 고쳐서 승인 (porchr-ui)" || fail "앞 단계 대화에 문의 답"
keys C-k; sleep 0.2; keys G; sleep 0.2; keys Enter
wait_for '── 흐름: 단계 2 "분석" · 앞 단계(' || fail "끝 줄 Enter로 다시 다음 단계"
pass "흐름: 사용자의 문 답 창(보고 전부·고쳐서 승인은 \$EDITOR), 승인하면 다음 단계로 따라간다, 앞뒤 단계를 잇는 줄의 Enter로 오간다"
keys Space; text "af"; wait_for "┌ 흐름 · " || fail "Space af: 흐름 보기"
has "① 요청 파악 *넘김 · 고침" || fail "흐름 보기에 단계 줄과 상태 (넘김·고침)"
has "② 분석 *진행 중" || fail "지금 단계"
keys Up; sleep 0.2; wait_for "목표: 화면 시험" || fail "고른 단계의 보고 미리 보기"
keys Enter; wait_for '── 흐름: 다음 단계(2 "분석")는 세션' || fail "흐름 보기 Enter로 그 단계 세션"
keys Space; text "e"; wait_for "흐름 시작 *① 요청 파악" || fail "트리 main 줄에 단계 표시"
has "② 분석" || fail "다음 단계 줄에도 단계 표시"
keys Space; text "e"; sleep 0.3
keys Space; text "bb"; wait_for '── 흐름: 단계 2 "분석" · 앞 단계(' || fail "Space bb로 다음 단계에 돌아온다"
pass "흐름: 흐름 보기(단계 줄·상태·보고 미리 보기, Enter로 그 단계), 트리 main 줄의 단계 표시"
keys C-k; sleep 0.2; keys C-j; sleep 0.2; keys i; text "분석 보고: 사용자가 쓴 것"; keys Escape
keys Space; text "ah"; wait_for "┌ 흐름 넘기기" || fail "Space ah: 사용자가 직접 넘기기 확인 창"
has "입력창의 글(1줄)을 보고로 넘긴다" || fail "입력창의 글이 보고"
keys y
wait_for '── 흐름: 단계 3 "Step 3" · 앞 단계(2 "분석")는 세션 '"${FL2:0:8}"'에 있다 (Enter) ──' || fail "사용자가 넘기면 쉬던 단계는 바로 다음 단계로 (따라간다)"
wait_for '⇤ 단계 2 "분석"의 보고 (사용자가 넘겼다)' || fail "사용자가 넘긴 보고 줄"
has "^  분석 보고: 사용자가 쓴 것" || fail "입력창의 글 그대로 보고"
wait_for "리서치를 시작한다" || fail "셋째 단계 첫 턴"
FL3="$(step_of 3)"; [ -n "$FL3" ] || fail "셋째 단계 세션"
[ "$(cat "$(dirname "$(grep -l "\"$FL3\"" "$PORCHR_STATE_DIR"/flows/*/flow.json)")/02-분석.md")" = "분석 보고: 사용자가 쓴 것" ] || fail "보고 파일은 입력창의 글 그대로"
pass "흐름: Space ah로 사용자가 직접 넘기기 (입력창의 글이 보고, 다음 단계로 따라간다)"
keys Space; text "af"; wait_for "┌ 흐름 · " && wait_for "③ Step 3 *진행 중" || fail "Space af: 흐름 보기 (셋째 단계)"
has "Ctrl+E 흐름 끝내기" || fail "흐름 보기 안내 줄에 끝내기 키"
keys C-e; wait_for "③ Step 3 *흐름 끝" || fail "Ctrl+E로 흐름을 끝내면 마지막 단계 줄에 끝 표시 (제목의 것은 폴더 이름이 길면 잘린다: 단위 시험이 본다)"
[ -n "$(grep -l '"endedTs"' "$PORCHR_STATE_DIR"/flows/*/flow.json)" ] || fail "흐름 파일에 끝난 시각"
keys C-e; wait_for "③ Step 3 *진행 중" || fail "다시 Ctrl+E로 다시 연다"
keys Escape; sleep 0.2
pass "흐름: 흐름 보기 Ctrl+E로 흐름을 끝내고(마지막 단계 줄·흐름 파일) 다시 연다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_SCRIPT_DIR
export PORCHR_STATE_DIR="$STATE_BEFORE_FLOW"

# --- Claude Code 자체의 세션끼리 메시지: 첫 턴 뒤 쉬던 세션이 다른 Claude 세션의 글(SendMessage)로
#     스스로 턴을 연다. 보던 화면에 받은 글 줄 `✉ Claude Code 세션 <이름>가 보낸 글`과 글 전부, [t로 그 턴 처음, Enter로 펴면
#     에이전트가 받은 글 그대로(Claude Code가 붙인 틀)와 원래 JSON ---
"$BIN" stop > /dev/null
STATE_BEFORE_PEER="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-peer"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
export PORCHR_FAKE_PEER='{"name":"alpha-proj-92","body":"**ping** from alpha","reply":"pong을 보냈다"}'
SPE="$("$BIN" new --cwd "$SANDBOX")"
ui "$SPE" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (받은 글)"
keys i; text "첫 질문"; keys Enter
wait_for "✉ Claude Code 세션 alpha-proj-92가 보낸 글" || fail "다른 Claude 세션의 글로 연 턴: 받은 글 줄"
has "^  ping from alpha" || fail "받은 글 전부 (Markdown)"
wait_for "pong을 보냈다" || fail "받은 글로 연 턴의 답"
has "cross-session-message" && fail "접혀 있으면 Claude Code가 붙인 틀은 보이지 않는다"
has "alpha-proj-92가 보낸 글 (Enter)" && fail "porchr 세션이 아니라 갈 곳 표시가 없다"
keys C-k; sleep 0.2; keys G; sleep 0.2; keys "["; keys "t"; sleep 0.2
wait_for "▌.*✉ Claude Code 세션 alpha-proj-92가 보낸 글" || fail "[t로 받은 글로 연 턴의 처음"
keys Enter
wait_for "에이전트가 받은 글 그대로 (그 CLI가 붙인 틀 포함):" || fail "Enter로 펴면 에이전트가 받은 글 그대로"
has "<cross-session-message from=" || fail "Claude Code가 붙인 틀"
pass "Claude Code 세션끼리 메시지: 받은 글로 연 턴의 받은 글 줄(보낸 세션 이름·글 전부), [t로 그 턴 처음, Enter로 에이전트가 받은 글 그대로"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_PEER
export PORCHR_STATE_DIR="$STATE_BEFORE_PEER"

# --- 대화 창 위 여백 (porchr-ui#1): 기본(transcript_padding_top 1, 2026-11-14)이면 가운데 칸(대화 창) 맨 위 한 줄만 비고, 세션 트리는
#     그대로 화면 위 끝까지 닿는다. init.lua에 = 0이면 여백 없음. 140칸으로 띄운다
#     (트리가 열려 있어 머리줄은 `┘porchr`로 시작한다. 그래서 ui 대신 직접 띄운다. 깐 porchr-nvim은 앞에서 지웠다: 복사본을 --plugin으로) ---
printf 'porchr.opt.tree_open = true\n' > "$TMP/init.lua"
SPAD="$("$BIN" new --cwd "$SANDBOX")"
ui_pad() {
  "${TM[@]}" kill-session -t ui >/dev/null 2>&1 || true
  "${TM[@]}" new-session -d -s ui -x 140 -y 34 -c "$SANDBOX" \
    "env PATH='$PATH' PORCHR_UI_CLIPBOARD=off PORCHR_SOCKET='$PORCHR_SOCKET' PORCHR_STATE_DIR='$PORCHR_STATE_DIR' PORCHR_CONFIG='$PORCHR_CONFIG' PORCHR_DATA_DIR='$PORCHR_DATA_DIR' '$UI' $SPAD --plugin '$TMP/nvim-copy'; echo '[ui 끝남]'; sleep 60"
}
ui_pad
wait_session "$SPAD" && header_line | grep -q "┘" || fail "트리를 연 채 떠야 한다 (위 여백: 머리줄이 트리 아래 모서리 바로 옆)"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (위 여백)"
keys i; text "여백 시험"; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다 (위 여백)"
TOP="$(screen | sed -n 1p)"; SECOND="$(screen | sed -n 2p)"
grep -qE '^┌[^┐]*┐ *$' <<<"$TOP" || fail "맨 위 줄: 트리는 위 끝부터, 가운데 칸은 빈 줄: $TOP"
grep -q '^│[^│]*│  ❯ 여백 시험' <<<"$SECOND" || fail "대화 창 첫 줄은 둘째 줄로 내려온다: $SECOND"
pass "대화 창 위 여백: 기본(1)이면 가운데 칸 맨 위 줄만 비고 트리는 위 끝까지"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf 'porchr.opt.transcript_padding_top = 0\nporchr.opt.tree_open = true\n' > "$TMP/init.lua"
ui_pad
wait_for "$TE" || fail "다시 띄운 UI (여백 0)"
TOP="$(screen | sed -n 1p)"
grep -q '^┌[^┐]*┐  ❯ 여백 시험' <<<"$TOP" || fail "transcript_padding_top = 0이면 대화 창 첫 줄이 화면 맨 위: $TOP"
pass "대화 창 위 여백: = 0이면 여백 없음"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
rm "$TMP/init.lua"

# --- 사용량 한도 자동 이어 가기 (porchr#1): 가짜 claude가 첫 턴을 한도로 끝낸다 (PORCHR_FAKE_LIMIT). 대화에 한도 안내 글
#     그대로와 기다리는 줄(`⏸ … 자동으로 이어 간다 (1/3) · Space ac 취소`), 풀리면 이어 간 줄(`▶ …`)로 턴이 열린다. porchr가 보낸 글은
#     그리지 않는다. [t는 이어 간 줄을 턴 처음으로 친다. 둘째 세션은 기다리는 동안 Space ac로 취소한다 ---
"$BIN" stop > /dev/null
STATE_BEFORE_LIMIT="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-limit"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
export PORCHR_FAKE_LIMIT='{"times":1,"resets_in":1}' PORCHR_TEST_AUTO_CONTINUE_DELAY_MS=1500
SLI="$("$BIN" new --cwd "$SANDBOX")"
ui "$SLI" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (자동 이어 가기)"
keys i; text "긴 작업"; keys Enter
wait_for "You've hit your limit" || fail "한도 안내 글은 그대로 보인다"
wait_for "⏸ 사용량 한도 · .*에 풀림 · .*에 자동으로 이어 간다 (1/3) · <leader>ac 취소" || fail "기다리는 줄과 취소 키"
wait_for "▶ 사용량 한도가 풀렸다 · 자동으로 이어 간다 (1/3)" || fail "한도가 풀리면 이어 간 줄로 턴이 열린다"
wait_for "$TE" || fail "이어 간 턴이 끝난다"
has "<leader>ac 취소" && fail "이어 간 뒤 기다리던 줄에는 취소 안내가 없다"
has "Your claude.ai usage limit" && fail "porchr가 보낸 글은 대화에 그리지 않는다"
keys C-k; sleep 0.2; keys G; sleep 0.2; keys "["; keys "t"; sleep 0.2
wait_for "▌.*▶ 사용량 한도가 풀렸다" || fail "[t로 이어 간 턴의 처음"
pass "자동 이어 가기: 한도 안내 글, 기다리는 줄과 취소 키, 이어 간 줄로 턴이 열리고 보낸 글은 그리지 않는다, [t로 그 턴 처음"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
export PORCHR_TEST_AUTO_CONTINUE_DELAY_MS=600000
SLC="$("$BIN" new --cwd "$SANDBOX")"
ui "$SLC" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (자동 이어 가기 취소)"
keys i; text "작업"; keys Enter
wait_for "· <leader>ac 취소" || fail "기다리는 줄 (취소)"
keys Escape; sleep 0.2; keys Space; text "ac"
wait_for "■ 자동으로 이어 가지 않는다: 취소했다" || fail "Space ac로 기다리기를 취소한다"
has "<leader>ac 취소" && fail "취소한 기다리기 줄에는 안내가 없다"
pass "자동 이어 가기: 기다리는 동안 Space ac(턴 멈추기)로 취소"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_LIMIT PORCHR_TEST_AUTO_CONTINUE_DELAY_MS
export PORCHR_STATE_DIR="$STATE_BEFORE_LIMIT"

# --- 트리 이름·차례·넓게, 세션 정보: 코어 RPC 왕복. 트리 r로 이름을 바꾸면 트리·porchr ls에 보이고, <A-j>(tmux M-j)로
#     같은 폴더의 아래 세션과 자리를 맞바꾸면 코어 차례(porchr ls)도 바뀐다. <leader>bc 세션 정보, 비우고 Enter면 자동 이름으로 ---
"$BIN" stop > /dev/null
STATE_BEFORE_UA="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-ua"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
UA1="$("$BIN" new --cwd "$SANDBOX")"
sleep 0.05
UA2="$("$BIN" new --cwd "$SANDBOX")"
ui "$UA2" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys Space; text "e"; wait_for "┌ 세션 2개" || fail "트리"
# 트리 칸 안의 세션 줄만 센다 (오른쪽 알림 상자에도 이름이 보일 수 있다). above A B: A 줄이 B 줄보다 위가 될 때까지 기다린다
tree_row() { screen | grep -n -- "^│[^│]*·  $1" | head -1 | cut -d: -f1; }
above() { for _ in $(seq 1 50); do local a b; a="$(tree_row "$1")"; b="$(tree_row "$2")"; [ -n "$a" ] && [ -n "$b" ] && [ "$a" -lt "$b" ] && return 0; sleep 0.1; done; return 1; }
above "${UA2:0:8}" "${UA1:0:8}" || fail "새 세션이 위: $(screen)"
text "r"; wait_for "세션 이름 바꾸기 ${UA2:0:8}" || fail "트리 r로 이름 바꾸기 창"
text "둘째 이름"; keys Enter
wait_for "이름을 바꿨다: 둘째 이름" || fail "바꾼 이름 알림"
wait_for "❯.*둘째 이름" || fail "트리에 바꾼 이름 (커서 줄)"
"$BIN" ls | grep -q "둘째 이름" || fail "코어 목록에도 바꾼 이름: $("$BIN" ls)"
keys M-j
above "${UA1:0:8}" "둘째 이름" || fail "<A-j>로 아래 세션과 자리를 맞바꾼다: $(screen)"
[ "$("$BIN" ls | grep -n "${UA1:0:8}" | cut -d: -f1)" -lt "$("$BIN" ls | grep -n "${UA2:0:8}" | cut -d: -f1)" ] || fail "코어 차례도 바뀐다: $("$BIN" ls)"
has "❯.*둘째 이름" || fail "커서는 옮긴 세션을 따라간다"
keys M-k
above "둘째 이름" "${UA1:0:8}" || fail "<A-k>로 되돌린다: $(screen)"
pass "트리 r 이름 바꾸기(트리·porchr ls), <A-j> <A-k>로 같은 폴더 안 자리 맞바꾸기(코어 차례), 커서는 세션을 따라간다"
keys Escape; keys Space; text "bc"
wait_for "세션 정보 · 둘째 이름" || fail "<leader>bc 세션 정보 창"
has "둘째 이름 (사용자가 정함)" || fail "이름과 출처"
has "porchr 세션 id *${UA2}" || fail "porchr 세션 id 전체"
text "r"; wait_for "세션 이름 바꾸기 ${UA2:0:8}" || fail "정보 창 r로 이름 바꾸기 창"
keys C-u; keys Enter
wait_for "자동 이름으로 되돌렸다" || fail "비우고 Enter면 자동 이름으로"
"$BIN" ls | grep -q "둘째 이름" && fail "코어 목록에서도 사용자 이름이 지워진다: $("$BIN" ls)"
pass "<leader>bc 세션 정보(이름·출처·id), 창 안 r로 이름 바꾸기, 비우고 Enter면 자동 이름으로"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
export PORCHR_STATE_DIR="$STATE_BEFORE_UA"

# --- Claude Code 제어 요청: @ 경로 창(claude가 뜨기 전에는 코어가 세션 폴더에서, 뜬 뒤에는 CLI 후보), Enter는 @경로 까지,
#     입력창 Shift+Tab(tmux BTab)이 다음 권한 모드 (claude가 없으면 띄운 뒤, bypass는 차례에 없다: 이름을 골라 바꿀 때만),
#     첫 턴 뒤 세션 이름이 CLI 제목으로 ---
"$BIN" stop > /dev/null
STATE_BEFORE_UB="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-ub"; answered
# 가짜 claude는 PORCHR_FAKE_TITLES가 있을 때만 제목을 만든다 (`제목: <글 앞 20글자>`)
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002 PORCHR_FAKE_TITLES=1
UBDIR="$TMP/ub-folder"; mkdir -p "$UBDIR/notes"; echo "a" > "$UBDIR/notes/alpha-plan.md"; echo "b" > "$UBDIR/beta.txt"
UB="$("$BIN" new --cwd "$UBDIR")"
ui "$UB" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys i; text "읽어 @alpha"
wait_for "@notes/alpha-plan.md" || fail "@ 뒤를 치면 파일 경로 창 (claude가 뜨기 전: 코어가 세션 폴더에서)"
keys Enter
wait_for "│읽어 @notes/alpha-plan.md *│" || fail "Enter는 @경로 까지 넣는다"
has "$TE" && fail "Enter로 보내지 않는다"
pass "@ 경로 창: 코어가 세션 폴더에서 찾은 후보, Enter는 @경로 까지 (보내지 않는다)"
keys BTab
wait_for "권한 모드: acceptEdits" || fail "Shift+Tab: claude를 띄운 뒤 다음 모드 (manual = default 다음)"
wait_hdr "⏵⏵ acceptEdits" || fail "머리줄에 바뀐 모드 (알림 글이 아니라 머리줄)"
has "│읽어 @notes/alpha-plan.md" || fail "글은 그대로"
keys BTab; wait_for "권한 모드: plan" || fail "Shift+Tab 둘째: plan"
keys BTab; wait_for "권한 모드: auto" || fail "Shift+Tab 셋째: bypass는 건너뛰고(보내지 않고) auto"
keys BTab; wait_for "권한 모드: manual" || fail "Shift+Tab 넷째: default(사람에게는 manual)로 돈다"
"$BIN" raw "$UB" > "$TMP/ub-raw.jsonl"
grep -c '"subtype":"set_permission_mode"' "$TMP/ub-raw.jsonl" | grep -q '^[4-9]' || fail "원본에 set_permission_mode 넷: $(grep -c set_permission_mode "$TMP/ub-raw.jsonl")"
[ "$(grep '"subtype":"set_permission_mode"' "$TMP/ub-raw.jsonl" | grep -c bypassPermissions || true)" = 0 ] || fail "다음 권한 모드는 bypass를 보내지 않는다: $(grep set_permission_mode "$TMP/ub-raw.jsonl")"
pass "Shift+Tab: claude가 없으면 띄운 뒤 바꾸고, acceptEdits → plan → auto(bypass는 차례에 없다) → manual(Claude Code의 default), 머리줄·원본"
keys C-u; text "@be"
wait_for "@beta.txt" || fail "claude가 뜬 뒤에도 @ 경로 창 (CLI 후보)"
keys Escape; keys Escape; sleep 0.2; keys i; keys C-u
text "암호는 '바나나'야. 'ok'라고만 답해."; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다"
for _ in $(seq 1 50); do "$BIN" ls | grep -q "${UB:0:8}.*제목: 암호는" && break; sleep 0.1; done
"$BIN" ls | grep "${UB:0:8}" | grep -q "제목: 암호는" || fail "첫 질문 뒤 세션 이름이 CLI 제목: $("$BIN" ls)"
"$BIN" ls | grep "${UB:0:8}" | grep -q "\"암호는" && fail "첫 질문은 이름이 되지 않는다: $("$BIN" ls)"
keys Escape; keys Space; text "e"
wait_for "제목: 암호는" || fail "트리에도 CLI 제목 (머리줄은 100칸이면 이름 칸이 남지 않는다)"
pass "첫 질문을 보내면 세션 이름 = CLI 제목 (porchr ls, 트리, 첫 질문은 이름이 되지 않는다)"
keys Escape; keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_TITLES
export PORCHR_STATE_DIR="$STATE_BEFORE_UB"

# --- @ 후보 (porchr#61): 코어가 세션 폴더 기준으로 낸 후보를 보일 글(물은 모양 그대로: ../side/)로 보이고, 넣기는 코어가 준 경로다.
#     셸이 세션 폴더에 있고 턴이 아니면 상대 경로, ../ 밖은 절대 경로(그 폴더를 고르면 넣은 경로로 그 안을 다시 묻는다), 턴이 도는 동안은
#     세션 폴더 안도 절대 경로 (보낼 때까지 셸이 옮겨 갈 수 있다) ---
"$BIN" stop > /dev/null
STATE_BEFORE_AT="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-at"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
export PORCHR_FAKE_SCRIPT_DIR="$TMP/at-script"; mkdir -p "$PORCHR_FAKE_SCRIPT_DIR"
ATROOT="$TMP/at-root"; mkdir -p "$ATROOT/atwork/src" "$ATROOT/side"; echo a > "$ATROOT/atwork/src/main.rs"; echo b > "$ATROOT/side/plan.md"
printf '%s' '{"sleep":30,"reply":"오래 걸린 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/atwork.0.json"
AT="$("$BIN" new --cwd "$ATROOT/atwork")"
ui "$AT" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (@ 후보)"
keys i; text "@mai"
wait_for "@src/main.rs" || fail "세션 폴더 안 후보"
keys Enter
wait_for "│@src/main.rs *│" || fail "셸이 세션 폴더에 있고 턴이 아니면 상대 경로를 넣는다"
keys C-u; text "@../si"
wait_for "@\.\./side/" || fail "../ 후보는 물은 모양 그대로 보인다"
has "at-root/side/" && fail "목록에는 절대 경로가 아니라 보일 글"
keys Enter
wait_for "at-root/side/plan\.md" || fail "../ 폴더를 고르면 넣은 절대 경로로 그 안을 다시 묻는다"
keys Enter
wait_flat "─@$ATROOT/side/plan\.md─" || fail "넣기는 절대 경로"
pass "@ 후보: 세션 폴더 안은 상대 경로, ../는 보일 글 그대로·넣기는 절대 경로·고른 폴더 안을 다시 묻기"
# 턴이 도는 동안: 보일 글은 세션 폴더 기준 그대로, 넣기는 절대 경로
keys C-u; text "오래 걸리는 질문"; keys Enter
wait_for "$SPIN" || fail "턴이 돌아야 한다 (@ 후보)"
keys i; text "@mai"
wait_for "@src/main\.rs" || fail "턴 중에도 보일 글은 세션 폴더 기준"
keys Enter
wait_flat "─@$ATROOT/atwork/src/main\.rs─" || fail "턴이 도는 동안은 세션 폴더 안도 절대 경로를 넣는다"
pass "@ 후보: 턴이 도는 동안은 세션 폴더 안도 절대 경로"
"$BIN" cancel "$AT" > /dev/null
keys Escape; keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (@ 후보)"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_SCRIPT_DIR
export PORCHR_STATE_DIR="$STATE_BEFORE_AT"

# --- 머리줄·구독 사용량: 머리줄 왼쪽은 Claude Code 상태줄 모양 [모델 표시 이름] | 폴더 | 브랜치* | ctx | ses | wk | eff,
#     오른쪽은 [권한 모드 ·] 세션 id · 상태 · 세션 이름 (porchr-ui#9). 한도는 코어가 모든 세션에서 모은 최근 값이라 다른 세션의 턴으로도 바뀐다 (usage.changed). Space au 사용량 창 ---
"$BIN" stop > /dev/null
STATE_BEFORE_UC="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-uc"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
usage_file 0.09 0.22
UCDIR="$TMP/uc-repo"; mkdir -p "$UCDIR"
git -C "$UCDIR" init -q -b work; git -C "$UCDIR" -c user.name=t -c user.email=t@t commit -q --allow-empty -m a; echo x > "$UCDIR/new.txt"
UC1="$("$BIN" new --cwd "$UCDIR")"
UC2="$("$BIN" new --cwd "$UCDIR")"
ui "$UC1" --plugin "'$TMP/nvim-copy'"
"${TM[@]}" resize-window -t ui -x 160 -y 36 >/dev/null 2>&1
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
wait_hdr "uc-repo | work*" || fail "머리줄 왼쪽: 세션 폴더 이름 | git 브랜치 (고친 것이 있으면 *)"
hdr_has "${UC1:0:8} · idle" || fail "오른쪽: 세션 id · 상태 (띄우기 전에는 처음 띄울 때 넘길 권한 모드가 앞에, 이름이 없으면 이름 칸이 빈다)"
has "^porchr · " && fail "porchr 글은 머리줄에 없다"
keys i; text "암호는 '바나나'야. 'ok'라고만 답해."; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다"
wait_hdr "[Opus 5.5] | uc-repo | work* | ctx " || fail "맨 앞은 모델 표시 이름 (initialize 답의 models[])"
header_line | grep -qE '\| ses 9% \(3h[0-9]+m\) \| wk 22% \(3d4h\) \| eff high' || fail "ses·wk와 남은 시간, effort: $(header_line)"
# 색 (terminal 테마): 12시간 안은 노랑, 그 밖은 흐림, effort high는 노랑
sgr | grep -qF "$(printf '\033[38;5;3m(3h')" || fail "12시간 안에 풀리는 창의 남은 시간은 노랑 (ResetMid)"
sgr | grep -qF "$(printf '\033[38;5;8m(3d4h)')" || fail "그 밖은 흐리게 (ResetFar)"
# 턴 끝에 브랜치를 다시 읽는다: 셸에서 커밋한 뒤 턴이 끝나면 * 가 없다 (1분마다 읽기를 기다리지 않는다)
git -C "$UCDIR" add -A; git -C "$UCDIR" -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q -m b
keys i; text "암호가 뭐였지? 단어 하나로만 답해."; keys Enter
wait_count "$TE" 2 || fail "둘째 턴이 끝나야 한다"
wait_hdr "uc-repo | work | ctx" || fail "턴 끝에 브랜치를 다시 읽는다 (커밋해서 * 없음): $(header_line)"
pass "머리줄: [Opus 5.5] | 폴더 | 브랜치* | ctx | ses·wk(남은 시간·색) | eff, 오른쪽 끝 세션 이름, 턴 끝에 브랜치 다시 읽기"
# 다른 세션의 턴이 한도를 바꾸면 이 머리줄도 바뀐다 (코어가 모은다)
usage_file 0.42 0.25
"$BIN" prompt "$UC2" "다른 세션" --wait > /dev/null
wait_hdr "ses 42%" || fail "다른 세션(UC2)이 받은 rate_limit으로 이 머리줄의 ses가 바뀐다: $(header_line)"
hdr_has "wk 25%" || fail "7일도: $(header_line)"
"$BIN" usage | grep -q "42%" || fail "porchr usage도 같은 값: $("$BIN" usage)"
keys Escape; keys Space; text "au"
wait_for "┌구독 사용량" || fail "Space au 구독 사용량 창"
has "Claude Code" || fail "에이전트 머리 줄"
has "5시간 .*42% · 3h[0-9]*m 뒤 풀림" || fail "5시간 창: 쓴 비율 · 남은 시간 · 풀리는 시각"
has "7일 .*25% · 3d4h 뒤 풀림" || fail "7일 창"
has "추가 사용량 .*rejected (org_level_disabled_until)" || fail "추가 사용량은 받은 글 그대로"
has "알린 세션 .*${UC2:0:8}" || fail "알린 세션은 UC2"
keys Escape; sleep 0.2
has "┌구독 사용량" && fail "Esc로 닫는다"
pass "구독 사용량: 다른 세션의 턴으로 머리줄이 바뀐다 (usage.changed), Space au 창 (창마다 비율·남은 시간, 추가 사용량, 알린 세션), porchr usage"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
export PORCHR_STATE_DIR="$STATE_BEFORE_UC"

# --- 에이전트 세션 이어받기·fork: <leader>fa 이어받기 창(지금 폴더와 그 아래가 먼저, porchr 세션이 가진 대화는 그 세션 이름이고
#     Enter로 그 세션, porchr 밖에서 열린 것은 pid), 이어받은 세션 맨 위 이어받음 줄과 앞 대화 블록(접힘, Enter로 펴면 CLI가 내보낸 글 그대로),
#     열려 있으면 충돌 창(n 그만 · f fork · y 닫은 뒤 다시), 맞는 줄이 없으면 친 id·이름으로, <leader>bf 세션 fork(앞뒤 이어짐 줄 Enter),
#     트리 c, 이어 가기가 막히면(밖에서 열림) 충돌 창 f로 fork해서 보내기.
#     바깥(터미널)의 Claude Code 기록은 손으로 쓴다 (코어 e2e와 같은 모양). 가짜 claude는 PORCHR_FAKE_HISTORY일 때만 시험 HOME의 기록을 읽고 쓴다 ---
"$BIN" stop > /dev/null
STATE_BEFORE_UD="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-ud"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002 PORCHR_FAKE_HISTORY=1
mkdir -p "$TMP/ud-here/sub" "$TMP/ud-other"
UDDIR="$(cd "$TMP/ud-here" && pwd -P)"; UDOTHER="$(cd "$TMP/ud-other" && pwd -P)"
# ud_open <pid> <대화 id> <폴더>: porchr 밖에서 그 대화를 연 프로세스 (Claude Code의 sessions/<pid>.json, procStart = `LC_ALL=C TZ=UTC ps -o lstart=`)
ud_open() {
  python3 -I - "$HOME/.claude" "$@" <<'PY'
import json, os, subprocess, sys
root, pid, sid, cwd = sys.argv[1:5]
ps = subprocess.run(["ps", "-o", "lstart=", "-p", pid], capture_output=True, text=True, env={**os.environ, "LC_ALL": "C", "TZ": "UTC"}).stdout.strip()
d = os.path.join(root, "sessions")
os.makedirs(d, exist_ok=True)
with open(os.path.join(d, pid + ".json"), "w") as f:
    json.dump({"pid": int(pid), "sessionId": sid, "cwd": cwd, "startedAt": 0, "procStart": ps, "version": "2.1.325", "kind": "interactive", "entrypoint": "cli", "status": "idle"}, f)
PY
}
# fork할 porchr 세션 (그 대화도 Claude Code 기록에 남는다: porchr가 만든 세션도 이어받기 창에)
UF="$("$BIN" new --cwd "$UDDIR")"
"$BIN" prompt "$UF" "fork할 질문" --wait > /dev/null
OD1=bbbbbbbb-0001-4001-8001-000000000001
OD2=bbbbbbbb-0002-4002-8002-000000000002
OD3=bbbbbbbb-0003-4003-8003-000000000003
ud_record "$OD1" "$UDDIR" "바깥 세션" "바깥에서 한 질문" - $((NOW - 600))
ud_record "$OD2" "$UDDIR/sub" - "열린 세션의 질문" "열린 세션 자동 제목" $((NOW - 1200))
# 다른 폴더의 것이 가장 최근이어도 지금 폴더와 그 아래가 먼저
ud_record "$OD3" "$UDOTHER" "다른 폴더 세션" "다른 폴더의 질문" - $((NOW + 60))
sleep 300 > /dev/null 2>&1 & UD_SLEEP=$!
ud_open "$UD_SLEEP" "$OD2" "$UDDIR/sub"
UD0="$("$BIN" new --cwd "$UDDIR")"
ui "$UD0" --plugin "'$TMP/nvim-copy'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys Space; text "fa"
wait_for "에이전트 세션 이어받기 · Claude Code" || fail "<leader>fa 이어받기 창"
wait_for "바깥 세션" || fail "지금 폴더의 바깥 세션 (Claude Code 기록에서)"
has "열린 세션 자동 제목" || fail "아래 폴더의 세션 (이름이 없으면 자동 제목)"
has "다른 폴더 세션" || fail "다른 폴더의 세션도"
[ "$(line_of '열린 세션 자동 제목')" -lt "$(line_of '다른 폴더 세션')" ] || fail "지금 폴더와 그 아래가 먼저 (다른 폴더가 더 최근이어도)"
has "열린 세션 자동 제목.*열림 pid $UD_SLEEP" || fail "porchr 밖에서 열린 세션은 pid"
has "fork할 질문.*porchr fork할 질문" || fail "porchr 세션이 가진 대화는 그 세션 이름"
pass "이어받기 창: Claude Code 기록의 세션(지금 폴더와 그 아래가 먼저), 열린 것은 pid, porchr 세션이 가진 대화는 그 세션"
text "바깥"; wait_for "❯ 바깥 세션" || fail "치면 거른다"
has "$OD1" || fail "커서 줄 자세히: 세션 id 전체"
keys Enter
wait_for "── 이어받음: Claude Code 세션 바깥 세션 (${OD1:0:8})" || fail "이어받은 세션 맨 위에 이어받음 줄"
wait_for "Claude Code가 내보낸 앞 대화 · 마지막 압축 뒤" || fail "앞 대화 블록 (마지막 압축 뒤를 밝힌다)"
has "❯ 바깥에서 한 질문" && fail "앞 대화 블록은 처음에 접혀 있다"
has "에이전트 세션 이어받기 · Claude Code" && fail "이어받으면 창이 닫힌다"
UA="$("$BIN" ls | grep '"바깥 세션"' | awk '{print $1}')"
[ -n "$UA" ] || fail "porchr ls에 이어받은 세션: $("$BIN" ls)"
wait_session "$UA" || fail "보던 화면이 이어받은 세션으로: $(header_line)"
keys C-k; sleep 0.2; keys g g; sleep 0.2; keys "]"; keys "]"; sleep 0.2; keys Enter
wait_for "❯ 바깥에서 한 질문" || fail "Enter로 펴면 CLI가 내보낸 글 그대로"
has "⏺ 바깥에서 한 답" || fail "답도 그대로"
pass "이어받기: Enter로 새 세션, 맨 위 이어받음 줄, 앞 대화 블록(마지막 압축 뒤, 접힘 → Enter로 CLI 글 그대로)"
keys Space; text "fa"; wait_for "에이전트 세션 이어받기" || fail "다시 연다"
text "fork할"; wait_for "❯ fork할 질문" || fail "porchr 세션이 가진 대화"
keys Enter
wait_session "$UF" || fail "porchr 세션이 가진 대화의 Enter는 그 세션으로: $(header_line)"
pass "porchr 세션이 가진 대화의 Enter는 그 세션으로 (이어받지 않는다)"
N0="$("$BIN" ls | wc -l)"
keys Space; text "fa"; wait_for "에이전트 세션 이어받기" || fail "다시 연다 (열린 세션)"
text "열린"; wait_for "❯ 열린 세션 자동 제목" || fail "열린 세션 줄"
keys Enter
wait_for "┌ porchr 밖에서 열려 있다" || fail "열려 있으면 충돌 창"
has "pid $UD_SLEEP" || fail "충돌 창에 pid"
has "f fork" || fail "충돌 창 안내: f fork"
keys n; sleep 0.3
has "┌ porchr 밖에서 열려 있다" && fail "n으로 그만"
[ "$("$BIN" ls | wc -l)" -eq "$N0" ] || fail "그만이면 아무것도 만들지 않는다"
has "에이전트 세션 이어받기" || fail "그만이면 이어받기 창으로 돌아간다"
keys Enter; wait_for "┌ porchr 밖에서 열려 있다" || fail "다시 충돌 창"
# 코어의 답으로 뜬 충돌 창은 보인 뒤 0.3초 안의 예·fork를 받지 않는다 (치던 글자가 답이 되지 않게): 답 창 장면의 settle처럼
sleep 0.4; keys f
wait_for "── fork로 이어받음: Claude Code 세션 열린 세션 자동 제목 (${OD2:0:8})" || fail "f로 fork해서 이어받는다 (원래 세션은 그대로)"
wait_for "Claude Code가 내보낸 앞 대화" || fail "fork해도 앞 대화 블록"
pass "열린 세션: 충돌 창(pid, n 그만이면 아무것도 안 만든다, f로 fork해서 이어받기)"
keys Space; text "fa"; wait_for "에이전트 세션 이어받기" || fail "다시 연다 (닫고 다시)"
text "열린"; wait_for "❯ 열린 세션 자동 제목" || fail "fork해도 원래 세션은 남는다"
keys Enter; wait_for "┌ porchr 밖에서 열려 있다" || fail "아직 열려 있다"
kill "$UD_SLEEP"; wait "$UD_SLEEP" 2>/dev/null || true
sleep 0.4; keys y
wait_for "── 이어받음: Claude Code 세션 열린 세션 자동 제목 (${OD2:0:8})" || fail "그 프로세스를 닫고 y면 다시 해서 이어받는다"
pass "충돌 창 y: 닫은 뒤 다시"
keys Space; text "fa"; wait_for "에이전트 세션 이어받기" || fail "다시 연다 (친 id)"
text "cccccccc-9999-4999-8999-999999999999"; wait_for "맞는 세션이 없다" || fail "맞는 줄이 없다"
keys Enter
wait_for "을 이어받지 못했다" || fail "맞는 줄이 없으면 친 글(id·이름)로 이어받는다 (코어가 찾지 못했다는 알림)"
has "에이전트 기록에" || fail "알림은 코어 글 그대로"
keys Escape; sleep 0.2
pass "맞는 줄이 없으면 친 id·이름으로 (코어가 찾는다)"
keys Space; text "fa"; wait_for "에이전트 세션 이어받기" || fail "다시 연다 (UF로)"
text "fork할"; wait_for "❯ fork할 질문" || fail "UF 줄"; keys Enter
wait_session "$UF" || fail "UF로"
keys Space; text "bf"
wait_for "── fork: 세션 ${UF:0:8}에서 fork했다 (Enter) ──" || fail "<leader>bf: 새 세션 맨 위에 앞 세션을 가리키는 줄"
has "fork했다: 새 세션" || fail "fork 알림"
FK="$(python3 -I -c 'import json,os,sys; d=sys.argv[1]; print(next(s for s in os.listdir(d) if json.load(open(os.path.join(d,s,"session.json"))).get("forkedFrom")==sys.argv[2]))' "$PORCHR_STATE_DIR/sessions" "$UF")"
wait_session "$FK" || fail "보던 화면이 fork한 세션으로: $(header_line)"
has "❯ fork할 질문" && fail "fork한 세션에는 porchr 기록이 없다 (첫 질문 때 앞 대화를 이어받아 뜬다)"
keys C-k; sleep 0.2; keys g g; sleep 0.2; keys Enter
wait_for "── fork: 세션 ${FK:0:8}로 fork했다 (Enter) ──" || fail "맨 위 줄 Enter로 앞 세션 (끝에 fork한 세션을 가리키는 줄)"
has "❯ fork할 질문" || fail "앞 세션에는 앞 대화"
pass "<leader>bf 세션 fork: 보던 화면이 fork한 세션으로, 앞뒤 이어짐 줄 Enter로 오가기"
keys Space; text "e"; wait_for "▾ .*ud-here" || fail "트리"
keys c
wait_for "── fork: 세션 ${UF:0:8}에서 fork했다 (Enter) ──" || fail "트리 c: 커서 세션을 fork"
[ "$(grep -l "\"forkedFrom\": *\"$UF\"" "$PORCHR_STATE_DIR"/sessions/*/session.json | wc -l | tr -d ' ')" -eq 2 ] || fail "UF에서 fork한 세션이 둘"
keys q; sleep 0.2
pass "트리 c: 커서 세션 fork"
"$BIN" close "$UA" > /dev/null
sleep 300 > /dev/null 2>&1 & UD_SLEEP2=$!
ud_open "$UD_SLEEP2" "$OD1" "$UDDIR"
keys Space; text "fa"; wait_for "에이전트 세션 이어받기" || fail "다시 연다 (UA로)"
text "바깥"; wait_for "❯ 바깥 세션.*porchr" || fail "UA가 가진 대화"; keys Enter
wait_session "$UA" || fail "UA로"
keys i; text "막힌 질문"; keys Enter
wait_for "┌ porchr 밖에서 열려 있다" || fail "이어 가기가 밖에서 열려 막히면 충돌 창"
has "pid $UD_SLEEP2" || fail "충돌 창에 코어 글 (pid)"
sleep 0.4; keys f
wait_for "── fork: 세션 ${UA:0:8}에서 fork했다 (Enter) ──" || fail "f: fork한 세션으로"
wait_for "❯ 막힌 질문" || fail "막힌 글을 fork한 세션에 보낸다"
wait_for "$TE" || fail "fork한 세션의 턴"
kill "$UD_SLEEP2"; wait "$UD_SLEEP2" 2>/dev/null || true
pass "이어 가기가 막히면(밖에서 열림) 충돌 창 f로 fork해서 그 글을 보낸다"
keys Escape; keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_HISTORY
export PORCHR_STATE_DIR="$STATE_BEFORE_UD"

# --- 대화 창 모양 (porchr#8·porchr#9·porchr-ui#8): 진행 줄은 설정 lang = "ko"여도 영어 하나 `✻ Writing… (Ns · ↓ N tokens) · <키> to stop`
#     (토큰은 코어 turnChars ÷ 4), 본문과 진행 줄 사이 빈 줄, 턴 끝 줄 `✻ Worked for Ns · done H:MM AM`(흐린 회색 246), 사용자 글 `❯ `와
#     줄 끝까지 바탕 237(terminal 테마). 작업 과정(porchr#62): porchr-nvim zc로 한 줄 `⋯ 작업 과정 · 도구 2 · …`로 접고 Enter로 펴고,
#     <leader>ut로 줄 없이 숨기고(턴 끝 줄·마지막 글은 남는다) 다시 보이기 ---
"$BIN" stop > /dev/null
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/markdown.jsonl" PORCHR_FAKE_DELAY=0.05
UE1="$("$BIN" new --cwd "$SANDBOX")"
ui "$UE1" --no-keymap
text "모양 시험 질문"; keys Enter
wait_for "$SPIN"' (' || fail "진행 줄: 글리프 + 영어 상태 말 + 괄호 (경과)"
wait_for "$SPIN"' ([0-9]*s · ↓ [0-9.]*k* tokens) · Ctrl+X to stop' || fail "진행 줄: 받은 글자 수 ÷ 4 토큰 (코어 turnChars), 멈추기 키도 영어"
screen | grep "$SPIN" | grep -q "생각\|쓰는\|멈추기" && fail "lang = ko여도 진행 줄에 한국어가 없다 (바닥 안내 줄은 lang을 따른다)"
agent_row=$(line_of "$SPIN")
[ -z "$(screen | sed -n "$((agent_row - 1))p" | tr -d ' ')" ] || fail "본문과 진행 줄 사이 빈 줄 (Claude Code와 같다)"
wait_for "${TE}[0-9]*s · done [0-9]*:[0-9][0-9] [AP]M" || fail "턴 끝 줄: Claude Code 모양"
has "$SPIN" && fail "턴이 끝나면 진행 줄이 없다"
keys C-q; wait_for "\[ui 끝남\]"
# 짧은 답으로 사용자 글과 턴 끝 줄을 한 화면에 (위 답은 길어서 사용자 글이 위로 넘어갔다)
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
UE3="$("$BIN" new --cwd "$SANDBOX")"
ui "$UE3" --no-keymap
text "모양 시험 질문"; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다 (짧은 답)"
has "❯ 모양 시험 질문" || fail "사용자 글 앞머리 ❯"
# -N: 줄 끝 공백도 (칠한 바탕을 본다)
E="$("${TM[@]}" capture-pane -t ui -p -e -N)"
grep "Worked for" <<<"$E" | grep -q '38;5;246m' || fail "턴 끝 줄은 흐린 회색 246: $(grep "Worked for" <<<"$E" | cat -v)"
grep "모양 시험 질문" <<<"$E" | grep -q '48;5;237m' || fail "사용자 글 줄 바탕 237: $(grep "모양 시험 질문" <<<"$E" | cat -v)"
grep "모양 시험 질문" <<<"$E" | grep -q '질문[^ ]* \{20,\}' || fail "사용자 글 바탕은 줄 끝까지: $(grep "모양 시험 질문" <<<"$E" | cat -v)"
keys C-q; wait_for "\[ui 끝남\]"
pass "대화 창 모양: 진행 줄 영어 하나·괄호 안 경과와 토큰·본문과 사이 빈 줄, 턴 끝 줄 Claude Code 모양·흐린 회색, 사용자 글 ❯·줄 끝까지 바탕"
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/subagent_image.jsonl" PORCHR_FAKE_DELAY=0.002
UE2="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$UE2" "서브에이전트로 txt 파일을 읽어 줘" --wait > /dev/null
ui "$UE2" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (작업 과정)"
wait_for "↳ 서브에이전트" || fail "처음은 펼침: 작업 과정의 도구 블록이 보인다 (서브에이전트 블록)"
has "작업 과정 ·" && fail "처음은 접힌 줄이 없다"
# 대화 창 맨 아래(턴 끝 줄)에서 [[ 둘: 마지막 글 → 작업 과정의 마지막 블록(접힌 백그라운드 작업 알림). 작업 과정은 도구 둘(Agent·Read)과
# 마지막 도구와 마지막 글 사이의 알림 (메시지가 아닌 CLI 출력은 그 턴을 연 글과 마지막 글 사이면 안이다)
keys C-k; wait_for "▌ $TE" || fail "Ctrl+k로 대화 창 (턴 끝 줄)"
text "[["; wait_for "▌ I opened dot.png" || fail "[[: 마지막 글은 작업 과정 밖"
text "[["; wait_for "▌ · system/task_notification" || fail "[[: 작업 과정의 마지막 블록 (마지막 도구와 마지막 글 사이 알림)"
text "zc"; wait_for "▌ ⋯ 작업 과정 · 도구 2 · 기타 1" || fail "zc: 이미 접힌 블록이면 작업 과정을 한 줄로 접고 커서는 그 줄"
has "↳ 서브에이전트" && fail "접으면 작업 과정의 블록 줄이 없다"
has "I opened dot.png" || fail "접어도 마지막 글은 그대로"
keys Enter; wait_for "↳ 서브에이전트" || fail "접힌 줄에서 Enter: 작업 과정을 편다"
has "작업 과정 ·" && fail "펴면 접힌 줄이 없다"
keys C-j; keys Space; text "ut"; wait_for_gone "↳ 서브에이전트" || fail "<leader>ut: 작업 과정을 줄 없이 숨긴다"
wait_for "작업 과정 숨김" || fail "<leader>ut 알림"
has "⋯ 작업 과정" && fail "숨기면 자리 줄도 없다"
has "✓ Read" && fail "숨기면 도구 블록 줄이 없다"
has "task_notification" && fail "숨기면 작업 과정 안 알림도 없다"
has "I opened dot.png" || fail "숨겨도 마지막 글은 그대로"
has "$TE" || fail "숨겨도 턴 끝 줄은 남는다"
keys Space; text "ut"; wait_for "↳ 서브에이전트" || fail "<leader>ut 다시: 그대로 돌아온다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "작업 과정: zc로 한 줄로 접고 Enter로 펴고, <leader>ut로 줄 없이 숨기고(턴 끝 줄·마지막 글은 남는다) 다시 누르면 그대로"

# --- 세션 표시 (porchr-ui#9·porchr#10·porchr-ui#7): 머리줄 오른쪽 `⏵⏵ auto · <세션 id 8자, 흐리게> · idle · <이름>` (글 "권한" 없음, 이름이 없으면
#     이름 칸이 비고 id는 한 번), 모드 글리프·이름은 Claude Code 2.1.327 모드 줄 색(terminal 테마 256색: auto 220, acceptEdits 147, plan 73, default 246),
#     좁으면 이름이 먼저 줄고 id는 남는다. 세션 정보·구독 사용량 창은 거르기 줄이 없고 j k gg G로 움직이고 q로 닫는다 (글자는 거르지 않는다).
#     이어받은 세션은 이름 앞에 ⤷, fork(세션 fork·fork로 이어받기)는 ⑂ (트리·머리줄·세션 고르기, nerd 아이콘이면 nf-md-import·nf-oct-repo_forked),
#     세션 정보 창의 출처 줄 (이어받은·fork로 이어받은 Claude 세션, fork한 앞 세션, fork해 간 세션) ---
"$BIN" stop > /dev/null
STATE_BEFORE_UF="$PORCHR_STATE_DIR"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002 PORCHR_FAKE_TITLES=1 PORCHR_FAKE_HISTORY=1
# 처음 실행 답은 auto로 (앞 장면들이 고른 답과 상관없이: 첫 턴 뒤 머리줄이 ⏵⏵ auto). porchr setup이 코어를 띄우니 환경을 먼저 정한다
export PORCHR_STATE_DIR="$TMP/state-uf"; "$BIN" setup --permission-mode auto > /dev/null
# 트리는 porchr-ui를 띄운 폴더($SANDBOX) 아래만 보인다 (porchr.opt.tree_scope 기본)
mkdir -p "$SANDBOX/uf-here"; UFDIR="$(cd "$SANDBOX/uf-here" && pwd -P)"
# 이 장면만 돌려도 되게 (porchr-nvim 사본은 앞 장면 "porchr-nvim"이 만든다)
[ -d "$TMP/nvim-copy" ] || cp -r "$NVIM" "$TMP/nvim-copy"
UF1="$("$BIN" new --cwd "$UFDIR")"
ui "$UF1" --plugin "'$TMP/nvim-copy'"
"${TM[@]}" resize-window -t ui -x 160 -y 36 >/dev/null 2>&1
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
# 권한 모드는 claude를 처음 띄울 때 정한다: 그전에도 처음 띄울 때 넘길 모드(처음 실행 답 auto, 코어의 launchPermissionMode)를 보인다.
# 이름이 없으면 이름 칸이 빈다 (id를 두 번 쓰지 않는다)
wait_hdr "${UF1:0:8} · idle" || fail "머리줄: 세션 id 8자 · 상태: $(header_line)"
header_line | grep -qE "^◧ uf-here +⏵⏵ auto · ${UF1:0:8} · idle$" || fail "띄우기 전에도 처음 띄울 때 넘길 모드, 이름 칸은 빈다 (왼쪽 끝은 트리 버튼): $(header_line)"
keys i; text "세션 표시 질문"; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다"
wait_hdr "⏵⏵ auto · ${UF1:0:8} · idle · 제목: 세션 표시 질문" || fail "글리프 + 모드 이름 · 세션 id · 상태 · 이름: $(header_line)"
hdr_has "권한" && fail "글 '권한'은 없다: $(header_line)"
[ "$(header_line | grep -o "${UF1:0:8}" | wc -l | tr -d ' ')" = 1 ] || fail "세션 id는 한 번: $(header_line)"
sgr | grep -qF "$(printf '\033[38;5;220m⏵⏵ auto')" || fail "auto는 Claude Code 노랑 220: $(sgr | grep -F "${UF1:0:8}" | cat -v)"
sgr | grep -qF "$(printf '\033[38;5;8m') · ${UF1:0:8}" || fail "세션 id는 흐리게: $(sgr | grep -F "${UF1:0:8}" | cat -v)"
# Shift+Tab: Claude Code 차례 default(manual) → acceptEdits → plan → auto (bypass는 차례에 없다: 이름을 골라 바꿀 때만)
keys i; keys BTab
wait_hdr "⏸ manual · ${UF1:0:8}" || fail "Shift+Tab: auto 다음은 ⏸ manual (Claude Code의 default): $(header_line)"
sgr | grep -qF "$(printf '\033[38;5;246m⏸ manual')" || fail "manual은 246: $(sgr | grep -F "${UF1:0:8}" | cat -v)"
keys BTab; wait_hdr "⏵⏵ acceptEdits · ${UF1:0:8}" || fail "⏵⏵ acceptEdits: $(header_line)"
sgr | grep -qF "$(printf '\033[38;5;147m⏵⏵ acceptEdits')" || fail "acceptEdits는 147: $(sgr | grep -F "${UF1:0:8}" | cat -v)"
keys BTab; wait_hdr "⏸ plan · ${UF1:0:8}" || fail "⏸ plan: $(header_line)"
sgr | grep -qF "$(printf '\033[38;5;73m⏸ plan')" || fail "plan은 73: $(sgr | grep -F "${UF1:0:8}" | cat -v)"
keys BTab; wait_hdr "⏵⏵ auto · ${UF1:0:8}" || fail "bypass는 건너뛰고 auto로 돌아온다: $(header_line)"
keys Escape
"${TM[@]}" resize-window -t ui -x 72 -y 36 >/dev/null 2>&1; sleep 0.3
wait_hdr "⏵⏵ auto · ${UF1:0:8} · idle" || fail "좁아도 모드·id·상태는 남는다: $(header_line)"
hdr_has "제목: 세션 표시 질문" && fail "좁으면 이름이 먼저 준다: $(header_line)"
"${TM[@]}" resize-window -t ui -x 160 -y 36 >/dev/null 2>&1; sleep 0.3
pass "머리줄: ⏵⏵ auto · 세션 id(흐리게, 한 번) · 상태 · 이름, 글 '권한' 없음, 모드마다 글리프·Claude Code 색, 좁으면 이름부터 준다"
keys Space; text "bc"
wait_for "세션 정보 · 제목: 세션 표시 질문" || fail "<leader>bc 세션 정보 창"
has "거르기 ›" && fail "세션 정보 창에는 거르기 줄이 없다"
has "❯ 이름 " || fail "커서는 첫 줄"
keys j; wait_for "❯ porchr 세션 id" || fail "j로 아래"
text "G"; wait_for "❯ 세션 폴더" || fail "G로 맨 아래"
keys k; wait_for "❯ 로그인" || fail "k로 위"
text "gg"; wait_for "❯ 이름 " || fail "gg로 맨 위"
text "x"; sleep 0.2; has "❯ 이름 " || fail "글자는 거르지 않는다"
has "j k · q 닫기" || fail "안내 줄에 j k·q"
text "q"; sleep 0.3; has "세션 정보 ·" && fail "q로 닫는다"
keys Space; text "au"
wait_for "┌구독 사용량" || fail "<leader>au 구독 사용량 창"
has "거르기 ›" && fail "구독 사용량 창에는 거르기 줄이 없다"
text "q"; sleep 0.3; has "┌구독 사용량" && fail "q로 닫는다 (구독 사용량)"
pass "세션 정보·구독 사용량 창: 거르기 줄 없음, j k gg G, 글자는 거르지 않는다, q로 닫는다"
OA=cccccccc-0001-4001-8001-000000000001
OB=cccccccc-0002-4002-8002-000000000002
ud_record "$OA" "$UFDIR" "바깥 이름" "바깥 질문" - $((NOW - 600))
ud_record "$OB" "$UFDIR" "fork할 바깥" "fork할 질문" - $((NOW - 900))
UFA="$("$BIN" new --agent-session "$OA")"
UFB="$("$BIN" new --agent-session "$OB" --fork)"
UFC="$("$BIN" fork "$UF1")"
keys Space; text "e"; wait_for "▾ .*uf-here" || fail "트리"
wait_for "⤷ 바깥 이름" || fail "트리: 이어받은 세션 이름 앞에 ⤷"
has "⑂ fork할 바깥" || fail "트리: fork로 이어받은 세션 이름 앞에 ⑂"
has "⑂ 제목: 세션 표시 질문" || fail "트리: fork한 세션 이름 앞에 ⑂"
[ "$(count "⤷ \|⑂ ")" = 3 ] || fail "아이콘은 그 셋만 (앞 세션 UF1은 없다): $(screen)"
keys Escape; keys Space; text " "
wait_for "⤷ 바깥 이름" || fail "세션 고르기 창: 이름 앞 ⤷"
has "⑂ fork할 바깥" || fail "세션 고르기 창: ⑂"
text "바깥 이름"; wait_for "❯ .*⤷ 바깥 이름" || fail "골라서"; keys Enter
wait_session "$UFA" || fail "이어받은 세션으로: $(header_line)"
hdr_has "· ⤷ 바깥 이름" || fail "머리줄: 이름 앞 ⤷: $(header_line)"
keys Space; text "bc"; wait_for "세션 정보 · " || fail "세션 정보 (이어받은)"
has "이어받은 Claude 세션 *$OA (바깥 이름)" || fail "이어받은 Claude 세션 줄"
text "q"; sleep 0.2
keys Space; text " "; text "fork할 바깥"; wait_for "❯ .*⑂ fork할 바깥" || fail "UFB 고르기"; keys Enter
wait_session "$UFB" || fail "fork로 이어받은 세션으로: $(header_line)"
hdr_has "· ⑂ fork할 바깥" || fail "머리줄: 이름 앞 ⑂: $(header_line)"
keys Space; text "bc"; wait_for "세션 정보 · " || fail "세션 정보 (fork로 이어받은)"
has "fork로 이어받은 Claude 세션 *$OB (fork할 바깥)" || fail "fork로 이어받은 Claude 세션 줄"
text "q"; sleep 0.2
keys Space; text " "; text "${UFC:0:8}"; wait_for "❯ .*⑂ 제목: 세션 표시" || fail "UFC 고르기"; keys Enter
wait_session "$UFC" || fail "fork한 세션으로: $(header_line)"
keys Space; text "bc"; wait_for "세션 정보 · " || fail "세션 정보 (fork한)"
has "fork한 앞 세션 *$UF1 (제목: 세션 표시 질문)" || fail "fork한 앞 세션 줄: id (이름)"
text "q"; sleep 0.2
keys Space; text " "; text "${UF1:0:8}"; wait_for "❯ .*${UF1:0:8}" || fail "UF1 고르기"; keys Enter
wait_session "$UF1" || fail "앞 세션으로: $(header_line)"
keys Space; text "bc"; wait_for "세션 정보 · " || fail "세션 정보 (앞 세션)"
has "fork해 간 세션 *$UFC (제목: 세션 표시 질문)" || fail "fork해 간 세션 줄"
keys j; keys j; keys j; keys j; keys j; keys Enter
wait_for "복사했다 (fork해 간 세션.*${UFC:0:8}" || fail "출처 줄에서 Enter: 그 줄의 값(세션 id) 복사"
pass "이어받기·fork 출처: 트리·세션 고르기·머리줄의 이름 앞 ⤷ ⑂, 세션 정보 줄(이어받은·fork로 이어받은 Claude 세션, fork한 앞 세션, fork해 간 세션)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\nicons = "nerd"\n' > "$PORCHR_CONFIG"
ui "$UFA" --plugin "'$TMP/nvim-copy'"
"${TM[@]}" resize-window -t ui -x 160 -y 36 >/dev/null 2>&1
wait_for "입력 · NORMAL" || fail "porchr-nvim (nerd)"
wait_hdr "$(python3 -I -c 'print(chr(0xF02FA), end="")') 바깥 이름" || fail "nerd: 이어받기는 nf-md-import: $(header_line)"
keys Space; text "e"; wait_for "$(python3 -I -c 'print(chr(0xF402), end="")') fork할 바깥" || fail "nerd: fork는 nf-oct-repo_forked"
keys Escape; keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
pass "nerd 아이콘: 이어받기 nf-md-import, fork nf-oct-repo_forked"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_TITLES PORCHR_FAKE_HISTORY
export PORCHR_STATE_DIR="$STATE_BEFORE_UF"

# --- 대화 창 링크 (porchr-ui#10): 링크 글과 보이는 (주소)·글 속 맨 주소·표 안 링크 글에 OSC 8 하이퍼링크. 한 링크는 한 id(두 줄로
#     나뉘어도), 보이는 글은 그대로. 이 tmux(3.4 이상) 안이면 [ui] hyperlinks = auto로 켜진다: tmux가 받아 두어 capture-pane -e에 남는다
#     (바깥 터미널까지 넘기는 것은 사용자 tmux.conf의 hyperlinks 줄). 턴이 더해져 화면이 밀려도 링크는 그 글 칸에만, never면 없다 ---
"$BIN" stop > /dev/null
STATE_BEFORE_UH="$PORCHR_STATE_DIR"
export PORCHR_STATE_DIR="$TMP/state-uh"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
export PORCHR_FAKE_SCRIPT_DIR="$TMP/uh-script"; mkdir -p "$PORCHR_FAKE_SCRIPT_DIR" "$SANDBOX/uhlinks"
python3 -I - "$PORCHR_FAKE_SCRIPT_DIR" <<'PY'
import json, os, sys
reply = ("문서는 [설치 안내](https://example.com/install) 보기.\n\n"
         "주소만: https://example.com/a_b?c=1&d=2 끝.\n\n"
         "아주 긴 [링크 글 하나가 여기서 줄을 넘어 다음 줄까지 가는 아주 길고 긴 글입니다 정말로](https://example.com/long) 뒤\n\n"
         "| 이름 | 곳 |\n|---|---|\n| 표 | [표 링크](https://example.com/table) |")
json.dump({"reply": reply}, open(os.path.join(sys.argv[1], "uhlinks.0.json"), "w"), ensure_ascii=False)
json.dump({"reply": "\n\n".join(f"줄 {i}" for i in range(1, 41))}, open(os.path.join(sys.argv[1], "uhlinks.1.json"), "w"), ensure_ascii=False)
PY
# capture-pane -e에서 OSC 8 구간을 뽑는다: 줄마다 "id<TAB>주소<TAB>글" (SGR은 뺀다)
osc_links() {
  "${TM[@]}" capture-pane -t ui -p -e | python3 -I -c '
import re, sys
tok = re.compile(r"\x1b\]8;([^;\x1b\x07]*);([^\x1b\x07]*)(?:\x1b\\|\x07)|\x1b\[[0-9;:]*m|(.)", re.S)
for line in sys.stdin.read().split("\n"):
    cur, buf = None, ""
    for m in tok.finditer(line):
        if m.group(3) is not None:
            if cur:
                buf += m.group(3)
        elif m.group(0).startswith("\x1b]8"):
            if cur and buf:
                print(cur[0], cur[1], buf, sep="\t")
            cur, buf = ((m.group(1), m.group(2)) if m.group(2) else None), ""
    if cur and buf:
        print(cur[0], cur[1], buf, sep="\t")
'
}
# 뽑은 링크가 기대와 맞는지: 주소마다 이은 글, 한 주소는 한 id, 모르는 주소·글 없음
check_links() {
  osc_links | python3 -I -c '
import sys
want = {"https://example.com/install": "설치 안내 (https://example.com/install)",
        "https://example.com/a_b?c=1&d=2": "https://example.com/a_b?c=1&d=2",
        "https://example.com/long": "링크 글 하나가 여기서 줄을 넘어 다음 줄까지 가는 아주 길고 긴 글입니다 정말로 (https://example.com/long)",
        "https://example.com/table": "표 링크"}
got = {}
for line in sys.stdin.read().splitlines():
    p, u, t = line.split("\t")
    got.setdefault(u, []).append((p, t))
bad = []
for u, segs in got.items():
    if u not in want:
        bad.append(f"모르는 주소 {u}: {segs}")
        continue
    ids = {p for p, _ in segs}
    if len(ids) != 1 or not next(iter(ids)).startswith("id="):
        bad.append(f"{u}: id가 하나가 아니다 {ids}")
    text = " ".join(t for _, t in segs)
    if text != want[u]:
        bad.append(f"{u}: 글 {text!r} != {want[u]!r}")
for u in sys.argv[1:]:
    if u not in got:
        bad.append(f"{u} 링크가 없다")
    elif u == "https://example.com/long" and len(got[u]) < 2:
        bad.append(f"긴 링크는 두 줄: {got[u]}")
if len({next(iter({p for p, _ in s})) for s in got.values()}) != len(got):
    bad.append("다른 링크는 다른 id")
print("\n".join(bad))
sys.exit(1 if bad else 0)
' "$@"
}
UH="$("$BIN" new --cwd "$SANDBOX/uhlinks")"
"$BIN" prompt "$UH" "링크 보여 줘" --wait > /dev/null
ui "$UH" --no-keymap
wait_for "설치 안내 (https://example.com/install) 보기" || fail "링크 글과 보이는 주소는 그대로"
has "표   │ 표 링크" || fail "표 안 링크는 글만 (주소는 보이지 않는다)"
R="$(check_links https://example.com/install https://example.com/a_b?c=1\&d=2 https://example.com/long https://example.com/table)" || fail "OSC 8 링크: $R"
pass "대화 창 링크: 링크 글과 (주소)·맨 주소·두 줄로 나뉜 링크(한 id)·표 안 링크 글에 OSC 8, 보이는 글은 그대로"
# 긴 둘째 답(80줄)이 첫 답을 화면 밖으로 밀어낸다: 밀려 나간 링크가 다른 글 칸에 남지 않는다. 다시 첫 답 블록을 고르면(↑) 다른 줄에서 링크가 맞다
y1="$(line_of '설치 안내 (https')"
text "더 써 줘"; keys Enter
wait_for "줄 40" || fail "긴 둘째 답"
wait_for "$TE" || fail "둘째 턴이 끝나야 한다"
has "설치 안내 (https" && fail "긴 둘째 답에 첫 답이 밀려 올라가야 한다"
R="$(check_links)" || fail "밀려 나간 링크가 다른 글 칸에 남지 않는다: $R"
keys Tab; for _ in 1 2 3 4 5 6 7 8; do has "▌ 문서는 설치 안내" && break; keys Up; sleep 0.15; done
has "▌ 문서는 설치 안내" || fail "↑로 첫 답 블록을 고른다"
y2="$(line_of '설치 안내 (https')"
[ "$y2" != "$y1" ] || fail "첫 답이 다른 줄에 보여야 한다 ($y1 → $y2)"
R="$(check_links https://example.com/install https://example.com/a_b?c=1\&d=2 https://example.com/long https://example.com/table)" || fail "옮겨 보인 링크도 그 글 칸에: $R"
keys Escape
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\nhyperlinks = "never"\n' > "$PORCHR_CONFIG"
ui "$UH" --no-keymap
wait_for "줄 40" || fail "never (다시 켬)"
keys Tab; for _ in 1 2 3 4 5 6 7 8; do has "▌ 문서는 설치 안내" && break; keys Up; sleep 0.15; done
has "▌ 문서는 설치 안내 (https://example.com/install) 보기" || fail "never여도 글은 그대로"
[ "$("${TM[@]}" capture-pane -t ui -p -e | grep -c $'\e\\]8;' || true)" = 0 ] || fail "[ui] hyperlinks = never면 OSC 8이 없다"
keys Escape
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
pass "대화 창 링크: 긴 답에 밀려 나간 링크는 남지 않고 다시 보이면 그 글 칸에, [ui] hyperlinks = never면 없다"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_SCRIPT_DIR
export PORCHR_STATE_DIR="$STATE_BEFORE_UH"

# --- Lua 패널 (플러그인 API 3): 시험 플러그인 fixtures/plugins/panel을 porchr-nvim 뒤에 읽는다. 배치 함수가 왼쪽에 붙인 Lua 창
#     panel(테두리·제목, 크기는 on_ui("win")로 받아 줄을 자른다), Ctrl+h/l로 Lua 창과 Rust 창(입력창)을 오가고, 창 키맵 j k와 숫자 접두로
#     엔진 커서(on_ui("cursor")), o로 연 떠 있는 고르기 창(modal, 글 받는 줄)에는 숫자·Space·한글이 거르는 글로 간다(숫자 접두·leader·
#     자모 바꾸기가 아니다), 창 키 Ctrl+n, Enter는 on_submit, 닫으면 연 창으로 포커스, 붙여 넣은 글도 글 받는 줄로. 좁으면(90칸 아래)
#     panel은 떠 있는 창: 포커스가 있을 때만 보이고 Ctrl+h로 들어간다. on_ui의 resize·session도 처음 한 번과 바뀔 때 ---
PANEL="$UI_ROOT/fixtures/plugins/panel"
SLP="$("$BIN" new --cwd "$SANDBOX")"
ui "$SLP" --plugin "'$NVIM'" --plugin "'$PANEL'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (Lua 패널)"
wait_for "┌ 패널 " || fail "배치 함수가 왼쪽에 panel 창을 붙인다 (테두리·제목)"
has "사과 apple" && has "포도 grape 22" || fail "panel 창에 버퍼 줄"
wait_for "size=22x" || fail "on_ui(\"win\")로 창의 글 칸 크기 (24칸 - 테두리 2)"
wait_for "resize=100x36" || fail "on_ui(\"resize\") 처음 한 번"
has "session=${SLP:0:8}" || fail "on_ui(\"session\") 처음 한 번: 보는 세션"
has "focus=input" || fail "처음 포커스는 입력창 (on_ui focus)"
has "긴 줄은 창 폭에 맞춰 …" || fail "porchr.str.truncate로 창 폭(22칸)에 맞춰 자른다"
[ "$(line_of '┌ 패널 ')" = 1 ] || fail "panel은 화면 위 끝부터 (붙은 창)"
screen | grep -q '^│❯ 사과 apple' || fail "panel은 왼쪽 끝, 커서 줄 표시 ❯는 플러그인이 on_ui(cursor)로"
keys C-h; wait_for "focus=panel" || fail "Ctrl+h로 입력창(Rust 창)에서 panel(Lua 창)로"
keys j; wait_for "❯ 바나나 banana" || fail "창 키맵 j = win.cursor_down, on_ui(\"cursor\")"
keys 3 j; wait_for "❯ 포도 grape 22" || fail "숫자 접두 3j (끝에서 멈춘다)"
keys k; wait_for "❯ 참외 melon 2" || fail "창 키맵 k"
keys C-l; wait_for "focus=input" || fail "Ctrl+l로 panel에서 입력창(최근 창)으로"
keys C-k; wait_for "focus=transcript" || fail "Ctrl+k로 대화 창"
keys C-h; wait_for "focus=panel" || fail "대화 창에서도 Ctrl+h로 panel"
keys o; wait_for "╭ 고르기 " || fail "o로 떠 있는 고르기 창 (enter = true)"
wait_for "focus=picker" || fail "고르기 창이 포커스"
[ "$(count '사과 apple')" = 2 ] || fail "고르기 창에 목록 전부 (panel 줄과 둘)"
keys 2; wait_for "> 2" || fail "숫자는 숫자 접두가 아니라 글 받는 줄로"
[ "$(count '포도 grape 22')" = 2 ] && [ "$(count '참외 melon 2')" = 2 ] || fail "on_change로 거른다 (2): 둘은 고르기 창에도"
[ "$(count '사과 apple')" = 1 ] || fail "거른 목록에 사과는 없다 (panel 줄 하나만)"
keys Space; text "x"; wait_for "> 2 x" || fail "Space는 leader가 아니라 글 받는 줄로"
sleep 0.5; has "q  *→ +나가기" && fail "Space로 which-key 창이 뜨지 않는다"
keys BSpace BSpace BSpace; sleep 0.2
[ "$(count '사과 apple')" = 2 ] || fail "BS로 다 지우면 목록 전부"
text "참"; wait_for "> 참" || fail "한글은 영문 자리로 바뀌지 않고 글 받는 줄로"
[ "$(count '참외 melon 2')" = 2 ] && [ "$(count '바나나 banana')" = 1 ] || fail "한글로 거른다"
keys BSpace; text "a"; wait_for "> a" || fail "다시 a로 거른다"
keys C-n; sleep 0.2
keys Enter; wait_for "picked=바나나 banana" || fail "창 키 Ctrl+n으로 둘째 줄, Enter는 on_submit (고른 줄)"
has "╭ 고르기 " && fail "on_submit에서 닫는다"
wait_for "focus=panel" || fail "고르기 창을 닫으면 연 창(panel)으로"
keys o; wait_for "╭ 고르기 " || fail "다시 연다"
"${TM[@]}" set-buffer "붙인 글"; "${TM[@]}" paste-buffer -p -t ui
wait_for "> 붙인 글" || fail "붙여 넣은 글은 포커스 창의 글 받는 줄로"
keys Escape; sleep 0.3
has "╭ 고르기 " && fail "창 키 Esc로 닫는다"
has "붙인 글" && fail "붙여 넣은 글은 입력창으로 가지 않았다"
wait_for "focus=panel" || fail "Esc로 닫아도 연 창으로"
keys C-l; wait_for "focus=transcript" || fail "panel에서 Ctrl+l은 가운데 줄의 최근 창(대화 창)으로"
"${TM[@]}" resize-window -t ui -x 80 -y 36 >/dev/null 2>&1
sleep 0.5; has "사과 apple" && fail "좁으면 panel은 떠 있는 창: 포커스가 없으면 안 보인다"
keys C-h; wait_for "사과 apple" || fail "좁아도 Ctrl+h로 떠 있는 panel에 들어간다"
has "focus=panel" || fail "떠 있는 panel이 포커스"
has "resize=80x36" || fail "on_ui(\"resize\") 바뀔 때"
keys C-l; sleep 0.3
has "사과 apple" && fail "떠 있는 panel을 나가면 안 보인다"
"${TM[@]}" resize-window -t ui -x 100 -y 36 >/dev/null 2>&1
wait_for "사과 apple" || fail "넓히면 다시 붙은 창"
keys C-j; wait_for "focus=input" || fail "대화 창에서 Ctrl+j로 입력창"
keys i; text "엔진 입력창"; wait_for "엔진 입력창" || fail "Rust 입력창은 그대로 글을 받는다"
keys Escape
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "Lua 패널: 붙은 창·크기 이벤트·창 키맵·숫자 접두·엔진 커서, Ctrl+hjkl로 Lua 창 ↔ Rust 창, 떠 있는 고르기 창에 숫자·Space·한글·붙여넣기, 좁으면 떠 있는 창"

# --- 고장 난 플러그인 하나: porchr-nvim, fixtures/plugins/broken(키·옵션·창·이벤트를 등록하다가 오류), 시험 플러그인 panel 차례로 읽는다.
#     고장 난 것만 알리고 뺀다: 그것이 등록한 키(Q, j 덮기)·옵션(hintline)·창·이벤트는 남지 않고 앞뒤 플러그인은 그대로 돈다 ---
PANEL="$UI_ROOT/fixtures/plugins/panel"
SBR="$("$BIN" new --cwd "$SANDBOX")"
ui "$SBR" --plugin "'$NVIM'" --plugin "'$UI_ROOT/fixtures/plugins/broken'" --plugin "'$PANEL'"
wait_for "broken" || fail "고장 난 플러그인의 이름을 알린다"
has "일부러 낸 오류" || fail "그 오류 글"
wait_for "입력 · NORMAL" || fail "앞의 porchr-nvim은 그대로 돈다"
wait_for "┌ 패널 " || fail "뒤의 시험 플러그인도 읽는다"
has "┌ 고장 " && fail "고장 난 플러그인의 창은 남지 않는다"
[ "$(header_row)" = 36 ] || fail "고장 난 플러그인이 켠 hintline은 되돌린다 (머리줄이 맨 아래 줄)"
keys Q; sleep 0.3
has "고장 난 플러그인의 키" && fail "고장 난 플러그인의 키는 남지 않는다"
keys j; sleep 0.3
has "고장 난 플러그인이 덮은 j" && fail "고장 난 플러그인이 덮은 j는 되돌린다 (porchr-nvim의 j)"
keys C-h; wait_for "focus=panel" || fail "panel로"
has "고장 난 플러그인의 이벤트" && fail "고장 난 플러그인의 이벤트 함수는 남지 않는다"
keys C-l
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "고장 난 플러그인 하나: 알리고 그것만 빼고 (키·옵션·창·이벤트), 앞뒤 플러그인은 돈다"

# --- 버튼: 마우스는 기본으로 켠다 (porchr.opt.mouse). 시험 플러그인 clock의 떠 있는 창: 조각의 click이 등록한 동작
#     (porchr.action.register "clock.press")·Lua 함수를 부른다. 이름표 default(먼저 정한 빨강 그대로), porchr.system의 글, porchr.style() ---
# 화면 글 $1(그대로 맞대기)이 처음 보이는 칸을 마우스 왼쪽 단추로 누르고 뗀다 (SGR 1006: 줄·칸은 1부터, 넓은 글자는 두 칸)
click_text() {
  local row col
  row="$(screen | grep -nF -- "$1" | head -1 | cut -d: -f1)"
  [ -n "$row" ] || fail "누를 글이 없다: $1"
  col="$(screen | sed -n "${row}p" | python3 -I -c 'import sys, unicodedata
l = sys.stdin.read(); i = l.index(sys.argv[1])
print(1 + sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in l[:i]))' "$1")"
  keys -l $'\e[<0;'"$col;$row"'M'
  keys -l $'\e[<0;'"$col;$row"'m'
}
CLOCK="$UI_ROOT/fixtures/plugins/clock"
SCK="$("$BIN" new --cwd "$SANDBOX")"
ui "$SCK" --plugin "'$NVIM'" --plugin "'$CLOCK'"
wait_for "┌ 시계 " || fail "시험 플러그인 clock의 떠 있는 창"
wait_for "sys=hello:0" || fail "porchr.system의 글과 끝 코드"
has "style=nvim" || fail "porchr.style()은 읽은 조작 플러그인의 모양 (porchr-nvim의 nvim)"
has "presses=0 calls=0" || fail "아직 누르지 않았다"
sgr | grep -q '38;2;255;0;0' || fail "이름표 default = true는 먼저 정한 것(빨강)을 덮지 않는다"
sgr | grep -q '38;2;0;255;0' && fail "default로 놓은 초록은 쓰지 않는다"
click_text "[press]"; wait_for "presses=1 calls=0" || fail "버튼을 누르면 등록한 동작 clock.press"
click_text "[fn]"; wait_for "presses=1 calls=1" || fail "Lua 함수 버튼"
has "입력 · NORMAL" || fail "포커스를 받지 않는 창을 눌러도 포커스는 입력창 그대로"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# porchr.opt.mouse = false면 마우스를 받지 않는다 (터미널이 고르기를 맡는다)
printf 'porchr.opt.mouse = false\n' > "$TMP/init.lua"
ui "$SCK" --plugin "'$NVIM'" --plugin "'$CLOCK'"
wait_for "presses=0 calls=0" || fail "다시 띄운 clock"
click_text "[press]"; sleep 0.5
has "presses=0" || fail "porchr.opt.mouse = false면 버튼을 누르지 않는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
rm "$TMP/init.lua"
pass "버튼: 마우스 기본 켬, 누르면 등록한 동작·Lua 함수, 이름표 default, porchr.system, porchr.style, mouse = false면 받지 않는다"

# --- 타이머: porchr.timer로 1초마다 바뀌는 패널. 키·코어 알림이 없어도 엔진이 타이머 때에 깨어나 다시 그린다 ---
CLOCK="$UI_ROOT/fixtures/plugins/clock"
STM="$("$BIN" new --cwd "$SANDBOX")"
ui "$STM" --plugin "'$NVIM'" --plugin "'$CLOCK'"
wait_for "tick 1" || fail "1초 뒤 tick 1 (키를 누르지 않아도)"
wait_for "tick 2" || fail "다시 1초 뒤 tick 2"
wait_for "tick 3" || fail "되풀이 타이머 (rep = true)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "타이머: 1초마다 바뀌는 패널 (엔진이 타이머 때에 깨어난다)"

# --- 세션 트리는 화면 플러그인: 트리는 화면 묶음 porchr-code의 tree 플러그인이 그린다. 내장 키맵(--no-keymap)의 Ctrl+T도
#     누를 때 플러그인이 등록한 tree.toggle을 찾는다(뒤에 읽는 init.lua가 덮으면 그것), 트리 플러그인을 끄면([ui] disable)·--no-plugins면 알리기만 ---
SUT="$("$BIN" new --cwd "$SANDBOX")"
printf 'porchr.action.register("tree.toggle", function() porchr.notify("init.lua의 트리 동작") end)\n' > "$TMP/init.lua"
ui "$SUT" --no-keymap
keys C-t; wait_for "init.lua의 트리 동작" || fail "내장 키맵의 Ctrl+T도 누를 때 등록한 동작을 찾는다 (뒤에 읽은 init.lua가 이긴다)"
has "┌ 세션 [0-9]*개" && fail "덮은 동작만 돈다 (트리는 열리지 않는다)"
keys C-q; wait_for "\[ui 끝남\]"
rm "$TMP/init.lua"
printf "$KO"'[ui]\ndisable = ["porchr-code.tree"]\n' > "$PORCHR_CONFIG"
ui "$SUT" --no-keymap
keys C-t; wait_for "기본 화면 플러그인" || fail "트리 플러그인을 끄면 Ctrl+T는 알리기만 (기본 화면 플러그인이 맡는 동작)"
has "┌ 세션 [0-9]*개" && fail "트리 플러그인이 없으면 트리도 없다"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
ui "$SUT" --no-plugins
keys C-t; wait_for "기본 화면 플러그인" || fail "--no-plugins(최소판)에서도 Ctrl+T는 알리기만"
has "┌ 세션 [0-9]*개" && fail "최소판에는 트리가 없다"
keys C-q; wait_for "\[ui 끝남\]"
pass "세션 트리는 화면 플러그인: 내장 Ctrl+T도 등록한 tree.toggle(init.lua가 덮으면 그것), 트리 플러그인을 끄거나 --no-plugins면 알리기만"

# --- 세션 500개 트리: 트리를 Lua로 옮겨도 세션이 많을 때 키 반응이 비슷하다. 따로 쓰는 코어에 세션 500개(폴더 20개),
#     porchr-nvim으로 트리를 열고 j 40번 + gg, G, H를 시간 안에 (걸린 시간을 찍는다) ---
STATE_BEFORE_MANY="$PORCHR_STATE_DIR"
export PORCHR_SOCKET="$TMP/core-many.sock" PORCHR_STATE_DIR="$TMP/state-many"; answered
for f in $(seq 1 20); do mkdir -p "$SANDBOX/many/f$f"; done
MANY0="$("$BIN" new --cwd "$SANDBOX/many/f1")"
seq 2 500 | xargs -P 8 -I{} sh -c '"$0" new --cwd "$1/many/f$(( {} % 20 + 1 ))" > /dev/null' "$BIN" "$SANDBOX"
[ "$("$BIN" ls | grep -c .)" = 500 ] || fail "세션 500개를 만든다: $("$BIN" ls | grep -c .)"
ui "$MANY0" --cwd "'$SANDBOX/many'" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
ms() { python3 -c 'import time; print(int(time.time() * 1000))'; }
t0="$(ms)"; keys Space; text "e"; wait_for "┌ 세션 500개" || fail "세션 500개 트리"
t_open=$(( $(ms) - t0 ))
t0="$(ms)"; text "jjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjj"; text "gg"; wait_for "│❯ ▾ .*many/f" || fail "j 40번 뒤 gg로 맨 위 폴더 줄"
t_move=$(( $(ms) - t0 ))
t0="$(ms)"; text "G"; wait_for "│❯   ·  " || fail "G로 맨 아래 세션 줄"
text "gg"; wait_for "│❯ ▾ .*many/f" || fail "gg로 다시 맨 위"
t_jump=$(( $(ms) - t0 ))
t0="$(ms)"; text "H"; wait_for "┌ 모든 세션 500개" || fail "H 모든 세션"
text "H"; wait_for "┌ 세션 500개" || fail "H로 다시"
t_scope=$(( $(ms) - t0 ))
echo "      세션 500개: 열기 ${t_open}ms, j 40번 + gg ${t_move}ms, G + gg ${t_jump}ms, H 두 번 ${t_scope}ms"
[ "$t_move" -lt 4000 ] && [ "$t_jump" -lt 3000 ] && [ "$t_scope" -lt 3000 ] && [ "$t_open" -lt 3000 ] || fail "세션 500개에서 트리 키가 느리다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
export PORCHR_SOCKET="$TMP/core.sock" PORCHR_STATE_DIR="$STATE_BEFORE_MANY"
pass "세션 500개 트리: 열기·j 40번·G·gg·H가 시간 안에"

# --- 머리줄·진행 줄·바닥 줄은 화면 플러그인: 머리줄·진행 줄·작업 줄·바닥 안내 줄은 화면 묶음 porchr-code의
#     statusline 플러그인이 그린다. statusline 플러그인을 끄거나([ui] disable) --no-plugins면 머리줄 자리에 엔진의 최소 상태 한 줄
#     `<세션 id 8자> · <상태> · <권한 모드>`(폴더·모델·사용량 없음)만 남고 바닥 안내 줄도 없다 ---
SSL="$("$BIN" new --cwd "$SANDBOX")"
printf "$KO"'[ui]\ndisable = ["porchr-code.statusline"]\n' > "$PORCHR_CONFIG"
ui "$SSL" --no-keymap
header_line | grep -qE "^ *${SSL:0:8} · idle · manual *$" || fail "statusline 플러그인을 끄면 머리줄 자리에 최소 상태 한 줄만 (세션 id · 상태 · 띄우기 전에도 처음 띄울 때 넘길 권한 모드): $(header_line)"
has "Enter 보내기" && fail "statusline 플러그인을 끄면 바닥 안내 줄도 없다"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
ui "$SSL" --no-plugins
header_line | grep -qE "^ *${SSL:0:8} · idle · manual *$" || fail "--no-plugins(최소판)도 최소 상태 한 줄 (띄우기 전에도 처음 띄울 때 넘길 권한 모드): $(header_line)"
has "Enter 보내기" && fail "최소판에는 바닥 안내 줄이 없다"
keys C-q; wait_for "\[ui 끝남\]"
ui "$SSL" --no-keymap
header_line | grep -qE "^◧ sandbox .* ${SSL:0:8} · idle$" || fail "statusline 플러그인이 켜져 있으면 머리줄 왼쪽에 폴더 (왼쪽 끝은 트리 버튼): $(header_line)"
has "Enter 보내기" || fail "statusline 플러그인의 바닥 안내 줄 (내장 키맵)"
keys C-q; wait_for "\[ui 끝남\]"
pass "머리줄·바닥 줄은 화면 플러그인: statusline을 끄거나 --no-plugins면 엔진의 최소 상태 한 줄만, 켜져 있으면 폴더·바닥 안내 줄"

# --- 트리 켜기 버튼: 마우스는 기본으로 켜져 있다. 머리줄 왼쪽 끝 ◧를 누르면 세션 트리가 열리고 닫힌다
#     (등록한 tree.toggle을 부른다: 키와 같다, 열면 그 창으로) ---
click_text() {
  local row col
  row="$(screen | grep -nF -- "$1" | tail -1 | cut -d: -f1)"
  [ -n "$row" ] || fail "누를 글이 없다: $1"
  col="$(screen | sed -n "${row}p" | python3 -I -c 'import sys, unicodedata
l = sys.stdin.read(); i = l.index(sys.argv[1])
print(1 + sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in l[:i]))' "$1")"
  keys -l $'\e[<0;'"$col;$row"'M'
  keys -l $'\e[<0;'"$col;$row"'m'
}
SBT="$("$BIN" new --cwd "$SANDBOX")"
ui "$SBT" --no-keymap
"${TM[@]}" resize-window -t ui -x 160 -y 36 >/dev/null 2>&1; sleep 0.3
header_line | grep -q "^◧ " || fail "머리줄 왼쪽 끝에 트리 버튼 ◧: $(header_line)"
click_text "◧"; wait_for "┌ 세션 [0-9]*개" || fail "◧를 누르면 세션 트리가 열린다"
click_text "◧"; sleep 0.3
has "┌ 세션 [0-9]*개" && fail "다시 누르면 트리가 닫힌다"
keys C-q; wait_for "\[ui 끝남\]"
pass "트리 켜기 버튼: 머리줄 왼쪽 끝 ◧를 누르면 트리가 열리고 닫힌다"

# --- 대화 창 꾸미기 고리: 블록 머리표·접힌 줄 글·도구 요약 줄·턴 끝 줄은 플러그인이 porchr.transcript.decorate로
#     바꾼다 (시험 플러그인 fixtures/plugins/decorate, nil이면 엔진 기본). 턴 끝 줄의 기본 모양 `✻ Worked for Ns · done H:MM AM`은 화면 묶음
#     porchr-code의 transcript 플러그인이 놓는다: 그것을 끄거나([ui] disable) --no-plugins면 엔진의 최소 턴 끝 줄 `턴 끝 (end_turn) · N초` ---
"$BIN" stop > /dev/null
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/subagent_image.jsonl" PORCHR_FAKE_DELAY=0.002
SDC="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$SDC" "서브에이전트로 txt 파일을 읽어 줘" --wait > /dev/null
DECOR="$UI_ROOT/fixtures/plugins/decorate"
ui "$SDC" --no-keymap --plugin "'$DECOR'"
wait_for "== END end_turn errors=0 ==" || fail "turn_end 고리: 턴 끝 줄을 플러그인이 정한다"
has "$TE" && fail "turn_end 고리를 놓으면 기본 턴 끝 줄 대신"
has "^  » 서브에이전트로 txt" || fail "block_marker 고리: 사용자 글 머리표 »"
has "\[completed\] " || fail "block_marker 고리: 도구 블록 머리표에 상태 이름"
has "=> sub tools=2 texts=0" || fail "tool_summary 고리: 접힌 서브에이전트 도구 블록의 요약 줄"
has "↳ 서브에이전트" && fail "tool_summary 고리가 돌려준 줄이 엔진 기본 요약 줄 대신"
keys C-q; wait_for "\[ui 끝남\]"
ui "$SDC" --plugin "'$NVIM'" --plugin "'$DECOR'"
wait_for "== END end_turn" || fail "porchr-nvim과 같이 읽어도 꾸미기 고리"
keys C-k; text "zM"; wait_for "~~ work 3 · tools 2 · thoughts 0 · messages 0 · others 1 ~~" || fail "fold_summary 고리: 접힌 작업 과정 줄 (블록 수·종류별 수)"
has "작업 과정 ·" && fail "fold_summary 고리가 돌려준 글이 엔진 기본 글 대신"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\ndisable = ["porchr-code.transcript"]\n' > "$PORCHR_CONFIG"
ui "$SDC" --no-keymap
wait_for "턴 끝 (end_turn) · [0-9]*초" || fail "transcript 플러그인을 끄면 엔진의 최소 턴 끝 줄"
has "$TE" && fail "transcript 플러그인을 끄면 Claude Code 모양 턴 끝 줄이 없다"
has "↳ 서브에이전트" || fail "고리가 없으면 엔진 기본 요약 줄"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
ui "$SDC" --no-plugins
wait_for "턴 끝 (end_turn) · [0-9]*초" || fail "--no-plugins(최소판)도 엔진의 최소 턴 끝 줄"
keys C-q; wait_for "\[ui 끝남\]"
ui "$SDC" --no-keymap
wait_for "${TE}[0-9]*s · done [0-9]*:[0-9][0-9] [AP]M" || fail "porchr-code transcript 플러그인이 켜져 있으면 Claude Code 모양 턴 끝 줄"
keys C-q; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
pass "대화 창 꾸미기 고리: 머리표·접힌 줄·도구 요약·턴 끝 줄을 플러그인이, 기본 턴 끝 줄은 porchr-code transcript, 끄거나 --no-plugins면 엔진 최소 줄"

# --- 엔진 창 틀·턴 끝 데스크톱 알림: 입력창·대화 창의 틀(테두리·제목·바닥 글·여백)은 플러그인이
#     porchr.win.set_config("input"|"transcript", …)로 정한다 (시험 플러그인 fixtures/plugins/frames, 글은 엔진이 채운다). 입력창 제목의
#     모드·누르는 중인 키(`입력 · NORMAL · d2`)는 화면 묶음 porchr-code의 statusline 플러그인이 on_ui("mode"/"keys")로 정한다: 그것을 끄거나
#     --no-plugins면 엔진의 최소 제목 ` 입력 `. 턴 끝 데스크톱 알림을 언제·어떤 글로 낼지는 porchr-code의 notify 플러그인이
#     (porchr.desktop_notify, 방법은 엔진의 [ui] notify): 그것을 끄면 턴이 끝나도 벨이 없고, 다른 플러그인이 desktop_notify를 부르면 울린다 ---
"$BIN" stop > /dev/null
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SFR="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$SFR" "틀 장면 첫 질문" --wait > /dev/null
FRAMES="$UI_ROOT/fixtures/plugins/frames"
# 입력창 제목은 statusline 플러그인도 정한다 (모드): 시험 플러그인의 제목을 보려고 그것을 끈다
printf "$KO"'[ui]\ndisable = ["porchr-code.statusline"]\n' > "$PORCHR_CONFIG"
ui "$SFR" --no-keymap --plugin "'$FRAMES'"
wait_for "╭ 글 쓰는 곳 ─" || fail "입력창 틀: 둥근 테두리·제목을 플러그인이 정한다"
has "╰ 틀 아래 ─" || fail "입력창 틀: 바닥 글"
has "┌ 대화 틀 ─" || fail "대화 창 틀: 테두리·제목을 플러그인이 정한다"
has "^│.*틀 장면 첫 질문" || fail "대화 글은 대화 창 틀 안에"
has "┌ 입력" && fail "플러그인이 정한 입력창 제목이 엔진 제목 대신"
text "abc"; wait_for "│ abc" || fail "입력창 글은 왼쪽 여백 1칸 뒤에"
[ "$("${TM[@]}" display -p -t ui '#{cursor_x}')" = 5 ] || fail "터미널 커서도 틀 안 (테두리 1 + 여백 1 + abc): $("${TM[@]}" display -p -t ui '#{cursor_x}')"
keys C-q; wait_for "\[ui 끝남\]"
# 입력창 제목의 모드·누르는 중인 키: porchr-code statusline
printf "$KO" > "$PORCHR_CONFIG"
ui "$SFR" --plugin "'$NVIM'"
wait_for "┌ 입력 · NORMAL ─" || fail "porchr-code statusline이 입력창 제목에 모드"
text "d2"; wait_for "┌ 입력 · NORMAL · d2 ─" || fail "누르는 중인 키도 입력창 제목에 (on_ui keys)"
keys Escape; wait_for "┌ 입력 · NORMAL ─" || fail "Esc로 누르는 중인 키를 지운다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\ndisable = ["porchr-code.statusline"]\n' > "$PORCHR_CONFIG"
ui "$SFR" --plugin "'$NVIM'"
wait_for "┌ 입력 ─" || fail "statusline 플러그인을 끄면 엔진의 최소 입력창 제목"
has "입력 · NORMAL" && fail "statusline 플러그인을 끄면 입력창 제목에 모드가 없다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
ui "$SFR" --no-plugins
wait_for "┌ 입력 ─" || fail "--no-plugins(최소판)도 입력창 테두리·제목"
keys C-q; wait_for "\[ui 끝남\]"
# 턴 끝 데스크톱 알림: UI 창이 뒤에 있을 때 그 세션의 턴이 끝나면 벨 (기본 [ui] notify = bell)
frames_bell() {
  "${TM[@]}" new-window -d -t ui:1 "sleep 60"
  "${TM[@]}" select-window -t ui:1
  "$BIN" prompt "$SFR" "$1" --wait > /dev/null || true
  sleep 0.5
  "${TM[@]}" display -p -t ui:0 '#{window_bell_flag}'
  "${TM[@]}" select-window -t ui:0
  "${TM[@]}" kill-window -t ui:1
}
printf "$KO"'[ui]\ndisable = ["porchr-code.notify"]\n' > "$PORCHR_CONFIG"
ui "$SFR" --no-keymap
[ "$(frames_bell "둘째 질문")" = 0 ] || fail "notify 플러그인을 끄면 턴이 끝나도 벨이 없다"
keys C-q; wait_for "\[ui 끝남\]"
ui "$SFR" --no-keymap --plugin "'$FRAMES'"
[ "$(frames_bell "셋째 질문")" = 1 ] || fail "다른 플러그인이 porchr.desktop_notify를 부르면 벨"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
ui "$SFR" --no-keymap
[ "$(frames_bell "넷째 질문")" = 1 ] || fail "porchr-code notify 플러그인이 켜져 있으면 턴 끝에 벨"
keys C-q; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
pass "엔진 창 틀: 입력창·대화 창 틀은 플러그인이, 입력창 제목의 모드·누르는 키는 porchr-code statusline(끄면 엔진 최소 제목), 턴 끝 벨은 porchr-code notify"

# --- 답 고르기는 화면 플러그인: 답 창(권한·질문·계획 승인·흐름 문·잡아 둔 글)은 화면 묶음 porchr-code의 ask
#     플러그인이 porchr.asks()를 읽어 그리고 porchr.ask.claim으로 맡는다 (위 답 창 장면들이 그것을 본다: 테마 색 그대로). 그것을 끄거나
#     --no-plugins면 엔진의 최소판 답 고르기: 같은 줄·글 받는 칸, 색 없이. 엔진이 지키는 것(글자 바로 뒤 Enter는 답이 아니다)은 어느 쪽이든.
#     권한 요청·질문 데스크톱 알림은 porchr-code의 notify 플러그인이 낸다: 그것을 끄면 벨이 없다 ---
"$BIN" stop > /dev/null
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/permission_stdio.jsonl" PORCHR_FAKE_DELAY=0.002
ASK_ESC=$'\e'
# 그 글이 든 화면 줄에 글자색(SGR 30~37·38·90~97)이 있나
ask_colored() { "${TM[@]}" capture-pane -t ui -p -e 2>/dev/null | grep -- "$1" | head -1 | grep -qE "${ASK_ESC}\[([0-9]+;)*(3[0-7]|38|9[0-7])[;m]"; }
SAK="$("$BIN" new --cwd "$SANDBOX")"
ui "$SAK" --no-keymap
text "target.txt 파일의 내용을 정확히 allowed 한 단어로 바꿔줘."; keys Enter
wait_for "❯ 1. 허용" || fail "porchr-code ask 플러그인의 답 창"
ask_colored "┌ 권한 요청" || fail "ask 플러그인의 답 창 테두리는 테마 색 (terminal: AskBorder = Attention)"
settle; keys Enter
wait_for "→ 허용 (porchr-ui)" || fail "ask 플러그인 답 창에서 Enter로 허용"
wait_for "$TE" || fail "허용 뒤 턴이 끝나야 한다"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\ndisable = ["porchr-code.ask"]\n' > "$PORCHR_CONFIG"
ui "$SAK" --no-keymap
text "이번엔 target.txt 내용을 denied 한 단어로 바꿔줘."; keys Enter
wait_for "쓸 내용: denied" || fail "ask 플러그인을 끄면 엔진 최소판 답 고르기 (요청 글)"
has "❯ 1. 허용" || fail "최소판도 같은 줄 (처음 선택은 허용)"
ask_colored "┌ 권한 요청" && fail "최소판 답 고르기는 색이 없다 (테두리)"
ask_colored "❯ 1. 허용" && fail "최소판 답 고르기는 색이 없다 (고른 줄)"
settle
text "ㅛ"; keys Enter; sleep 0.3
has "글자 키는 답이 아니다" || fail "최소판도 한글 ㅛ+Enter는 답이 아니다"
keys 4; wait_for "거절 이유" || fail "최소판: 4로 거절 이유 쓰기"
text "다른 파일로 해"; keys Enter
wait_for "→ 거절 (porchr-ui) 다른 파일로 해" || fail "최소판: 거절 이유가 같이 간다"
wait_count "$TE" 2 || fail "거절 뒤 턴이 끝나야 한다"
keys C-q; wait_for "\[ui 끝남\]"
# 질문도 최소판으로 (글 받는 칸: 직접 쓰기)
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/ask_user_question.jsonl"
SAQ="$("$BIN" new --cwd "$SANDBOX")"
ui "$SAQ" --no-keymap
text "좋아하는 색을 물어봐"; keys Enter
wait_for "Claude의 질문" || fail "최소판 질문 창"
has "1. 빨강  빨간색" || fail "최소판 질문: 답과 설명"
ask_colored "Claude의 질문" && fail "최소판 질문 창은 색이 없다"
settle; keys 3; wait_for "직접 쓴 답" || fail "최소판 질문: 3으로 직접 쓰기"
text "초록"; keys Enter
wait_for "→ 답함 (porchr-ui)" || fail "최소판 질문: 직접 쓴 답을 보낸다"
grep -q '"answers":{"좋아하는 색은 무엇인가요?":"초록"}' "$PORCHR_STATE_DIR/sessions/$SAQ/raw.jsonl" || fail "직접 쓴 답이 claude에 간다"
keys C-q; wait_for "\[ui 끝남\]"
# 권한 요청 벨은 porchr-code notify: ask 플러그인을 꺼도 울리고, notify를 끄면 울리지 않는다
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/permission_stdio.jsonl"
SAB="$("$BIN" new --cwd "$SANDBOX")"
ask_bell() {
  "${TM[@]}" new-window -d -t ui:1 "sleep 60"
  "${TM[@]}" select-window -t ui:1
  "$BIN" prompt "$SAB" "$1" --wait > /dev/null &
  ASK_BG=$!
  for _ in $(seq 1 30); do [ "$("${TM[@]}" display -p -t ui:0 '#{window_bell_flag}')" = 1 ] && break; sleep 0.1; done
  ASK_BELL="$("${TM[@]}" display -p -t ui:0 '#{window_bell_flag}')"
  "${TM[@]}" select-window -t ui:0
  "${TM[@]}" kill-window -t ui:1
}
ui "$SAB" --no-keymap
ask_bell "target.txt 파일의 내용을 정확히 allowed 한 단어로 바꿔줘."
[ "$ASK_BELL" = 1 ] || fail "ask 플러그인을 꺼도 권한 요청 벨은 notify 플러그인이 낸다"
wait_for "❯ 1. 허용" || fail "뒤에서 온 요청도 최소판 답 고르기"
settle; keys 1
wait "$ASK_BG" || fail "1로 허용하면 턴이 끝난다"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\ndisable = ["porchr-code.ask", "porchr-code.notify"]\n' > "$PORCHR_CONFIG"
ui "$SAB" --no-keymap
ask_bell "이번엔 target.txt 내용을 denied 한 단어로 바꿔줘."
[ "$ASK_BELL" = 0 ] || fail "notify 플러그인을 끄면 권한 요청 벨이 없다"
wait_for "❯ 1. 허용" || fail "벨이 없어도 최소판 답 고르기는 뜬다"
settle; keys 3
wait "$ASK_BG" || fail "3으로 거절하면 턴이 끝난다"
keys C-q; wait_for "\[ui 끝남\]"
# --no-plugins (아무것도 없음): 최소판
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null
SAN="$("$BIN" new --cwd "$SANDBOX")"
ui "$SAN" --no-plugins
text "target.txt 파일의 내용을 정확히 allowed 한 단어로 바꿔줘."; keys Enter
wait_for "❯ 1. 허용" || fail "--no-plugins면 최소판 답 고르기"
settle; keys 1
wait_for "→ 허용 (porchr-ui)" || fail "--no-plugins 최소판에서 1로 허용"
keys C-q; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
pass "답 고르기: porchr-code ask 플러그인(테마 색), 끄거나 --no-plugins면 엔진 최소판(색 없이 같은 줄·거절 이유·직접 쓰기·ㅛ+Enter 막기), 요청 벨은 notify 플러그인"

# --- 답 창 플러그인 오류: 답 창 이름(permission)의 Lua 창을 연 시험 플러그인(fixtures/plugins/ask_stale)이 요청을 맡지 않으면
#     엔진이 최소판 답 고르기를 그 창 위에 띄운다. 옛 글이 답할 요청처럼 보이지 않고, 권한 요청이 안 보인 채 멈추지 않는다 ---
printf "$KO"'[ui]\ndisable = ["porchr-code.ask"]\n' > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/permission_stdio.jsonl" PORCHR_FAKE_DELAY=0.002
STALE="$UI_ROOT/fixtures/plugins/ask_stale"
SAS="$("$BIN" new --cwd "$SANDBOX")"
ui "$SAS" --no-keymap --plugin "'$STALE'"
wait_for "STALE 옛 답 창" || fail "시험 플러그인이 답 창 이름(permission)의 Lua 창을 연다"
text "target.txt 파일의 내용을 정확히 allowed 한 단어로 바꿔줘."; keys Enter
wait_for "❯ 1. 허용" || fail "맡은 창이 없으면 엔진 최소판 답 고르기"
has "STALE" && fail "최소판이 맡지 않은 답 창을 덮는다 (옛 글이 보이면 안 된다)"
settle; keys Enter
wait_for "→ 허용 (porchr-ui)" || fail "최소판에서 Enter로 허용"
wait_for "STALE 옛 답 창 (시험 플러그인) · 요청 0" || fail "답하면 최소판이 사라지고 플러그인 창이 다시 보인다"
keys C-q; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null
pass "답 창 플러그인 오류: 요청을 맡지 않은 permission 창 위에 엔진 최소판 답 고르기"

# --- 확인 창·알림 창은 화면 플러그인: 엔진 동작이 여는 확인 창(세션 지우기·흐름 넘기기·
#     이어받기 충돌)은 화면 묶음 porchr-code의 confirm 플러그인이 porchr.confirm()을 읽어 그리고 porchr.confirm.claim으로 맡는다, 알림 창은
#     notify 플러그인이 porchr.notify.claim으로 (위 장면들이 그것을 본다: 글·색 그대로). 그것을 끄거나 --no-plugins면 엔진 최소판:
#     확인 창은 같은 글·키를 색 없이 가운데에, 알림은 창 없이 맨 아래 줄 끝에 (최소판이면 상태 줄 끝) ---
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
CN_ESC=$'\e'
# 그 글이 든 화면 줄에 글자색(SGR 30~37·38·90~97)이 있나, 맨 아래 줄
# (글 줄은 꾸밈 없는 화면에서 찾는다: 테두리와 제목 사이에 꾸밈 바이트가 끼어도)
cn_colored() { row_colored "$1"; }
last_row() { screen | tail -1; }
# 읽는 동안의 알림은 버린다 (화면이 없다): 키로 낸다
printf 'porchr.keymap.set("normal", "<C-x>", function() porchr.notify("시험 주의 알림", "warn") end)\n' > "$TMP/init.lua"
SCF="$("$BIN" new --cwd "$SANDBOX")"
SCK="$("$BIN" new --cwd "$SANDBOX")"
ui "$SCF" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys C-x; wait_for "시험 주의 알림" || fail "init.lua 키의 알림 (notify 플러그인의 알림 창)"
cn_colored "┌ 주의 " || fail "notify 플러그인의 알림 창: 주의는 테두리 색과 제목 (terminal 테마 NotifyWarn)"
last_row | grep -q "시험 주의 알림" && fail "알림 창 플러그인이 있으면 맨 아래 줄에 알리지 않는다"
keys Space; text "bD"; wait_for "세션 1개 지우기" || fail "Space bD로 지우기 확인 창 (confirm 플러그인)"
cn_colored "세션 1개 지우기" || fail "confirm 플러그인의 확인 창 테두리는 테마 색 (ConfirmBorder)"
has "y·Enter 지우기 · n·Esc 그만두기" || fail "확인 창 안내 줄"
text "n"; sleep 0.3
has "세션 1개 지우기" && fail "n으로 그만둔다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\ndisable = ["porchr-code.confirm", "porchr-code.notify"]\n' > "$PORCHR_CONFIG"
ui "$SCF" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys C-x; wait_for "시험 주의 알림" || fail "알림 창 플러그인을 끄면 엔진이 알린다"
has "┌ 주의 " && fail "엔진 최소판 알림은 창이 아니다"
last_row | grep -q "주의: 시험 주의 알림" || fail "최소판 알림은 맨 아래 줄 끝에 수준과 같이"
keys Space; text "bD"; wait_for "세션 1개 지우기" || fail "confirm 플러그인을 끄면 엔진 최소판 확인 창"
cn_colored "세션 1개 지우기" && fail "최소판 확인 창은 색이 없다 (제목)"
cn_colored "y·Enter 지우기" && fail "최소판 확인 창은 색이 없다 (안내 줄)"
has "돌던 에이전트는 멈추고" || fail "최소판도 같은 글"
text "y"; wait_for "세션 1개를 휴지통으로 옮겼다" || fail "최소판 확인 창에서 y로 지운다"
[ -d "$PORCHR_STATE_DIR/trash/$SCF" ] || fail "휴지통에 옮겨야 한다"
last_row | grep -q "휴지통으로 옮겼다" || fail "그 알림도 맨 아래 줄 끝에"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
ui "$SCK" --no-plugins
keys C-o; wait_for "기본 화면 플러그인" || fail "--no-plugins에서도 알린다 (Ctrl+O 세션 고르기)"
last_row | grep -qE "${HDR_RE}.*기본 화면 플러그인" || fail "--no-plugins(최소판)면 알림은 상태 줄 끝에"
has "┌ 정보" && fail "최소판 알림은 창이 아니다"
keys C-q; wait_for "\[ui 끝남\]"
rm "$TMP/init.lua"
"$BIN" stop > /dev/null
pass "확인 창·알림 창: porchr-code confirm·notify 플러그인(테마 색), 끄거나 --no-plugins면 엔진 최소판(확인 창은 색 없이 같은 글·키, 알림은 맨 아래 줄 끝)"

# --- 확인 창·알림 창 플러그인 오류: 확인 창 이름(confirm)의 Lua 창을 연 시험 플러그인(fixtures/plugins/screen_stale)이
#     확인 창을 맡지 않으면 엔진이 최소판 확인 창을 띄우고 그 창은 그리지 않는다 (옛 글이 지금 확인 창처럼 보이지 않게). 알림을 받는 함수가
#     오류면 엔진이 그 오류를 맨 아래 줄 끝에 한 번 알리고 그 함수를 뺀다: 그 뒤 알림은 엔진이 맨 아래 줄 끝에 (오류가 오류를 낳지 않는다) ---
printf "$KO"'[ui]\ndisable = ["porchr-code.confirm", "porchr-code.notify"]\n' > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SSTALE="$UI_ROOT/fixtures/plugins/screen_stale"
SCS="$("$BIN" new --cwd "$SANDBOX")"
SCT="$("$BIN" new --cwd "$SANDBOX")"
ui "$SCS" --plugin "'$NVIM'" --plugin "'$SSTALE'"
wait_for "STALE 옛 확인 창" || fail "시험 플러그인이 확인 창 이름(confirm)의 Lua 창을 연다"
# 읽은 뒤 첫 알림(지난 알림의 기록)부터 알림 함수가 오류: 엔진이 한 번 알리고 그 함수를 뺀다 (켤 때라 지난 알림 목록으로 본다)
keys Space; text "n"; wait_for "이 함수는 더 부르지 않는다" || fail "알림을 받는 함수가 오류면 엔진이 알린다 (지난 알림)"
has "일부러 알림 창 오류" || fail "그 오류 글"
keys Escape; sleep 0.3
keys Space; text "bD"; wait_for "세션 1개 지우기" || fail "맡은 창이 없으면 엔진 최소판 확인 창"
has "STALE" && fail "확인 창이 떠 있는 동안 맡지 않은 confirm 창은 그리지 않는다"
text "n"; wait_for "STALE 옛 확인 창 (시험 플러그인) · 없음" || fail "그만두면 최소판이 사라지고 플러그인 창이 다시 보인다"
keys Space; text "bD"; wait_for "세션 1개 지우기"
text "y"; wait_for "세션 1개를 휴지통으로 옮겼다" || fail "최소판에서 y로 지운다, 뺀 알림 함수 대신 그 알림은 엔진이 보인다"
last_row | grep -q "휴지통으로 옮겼다" || fail "맨 아래 줄 끝에 (오류 알림이 가리지 않는다: 오류가 오류를 낳지 않는다)"
[ -d "$PORCHR_STATE_DIR/trash/$SCS" ] || fail "휴지통에 옮겨야 한다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null
pass "확인 창·알림 창 플러그인 오류: 맡지 않은 confirm 창 대신 엔진 최소판 확인 창, 오류 난 알림 함수 대신 맨 아래 줄 끝"

# --- which-key·자동완성 창·찾기 줄은 화면 플러그인: which-key 창·자동완성 메뉴·설명 창은 화면 묶음 porchr-code의
#     pickers 플러그인이, 찾기 줄(/)은 머리줄 자리의 statusline 플러그인이 그린다 (위 장면들이 글을 본다: 글·색 그대로). 키와 상태는 엔진이 갖는다.
#     둘을 끄면 which-key 창은 없고, 자동완성 메뉴·찾기 줄은 엔진 최소판 (같은 글, 색 없이, 설명 창 없이, 터미널 커서는 찾기 줄에) ---
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
PK_ESC=$'\e'
# 그 글이 든 화면 줄에 글자색(SGR 30~37·38·90~97)이 있나 (글 줄은 꾸밈 없는 화면에서 찾는다)
pk_colored() { row_colored "$1"; }
SPK="$("$BIN" new --cwd "$SANDBOX")"
ui "$SPK" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
# 첫 턴: 가짜 claude가 initialize에 답해 코어가 슬래시 명령 목록을 갖는다 (이 장면만 돌려도)
text "i안녕"; keys Enter; wait_for "$TE" || fail "첫 턴"
wait_for "입력 · NORMAL" || fail "보내면 NORMAL"
keys Space; wait_for "q  *→ +나가기" || fail "Space를 누르고 잠깐 있으면 which-key 창 (pickers 플러그인)"
pk_colored "q  *→ +나가기" || fail "pickers 플러그인의 which-key 창: 키는 테마 색 (WhichKey)"
keys Escape; sleep 0.2
has "q  *→ +나가기" && fail "Esc로 which-key 창을 닫는다"
text "i/comp"; wait_for "/compact .*Free up context" || fail "슬래시 명령 메뉴 (pickers 플러그인)"
pk_colored "/compact .*Free up" || fail "자동완성 메뉴의 맞은 글자는 테마 색 (PmenuMatch)"
wait_for "┌ /compact ─" || fail "고른 줄에 잠깐 머물면 설명 창 (pickers 플러그인)"
keys Escape; sleep 0.2; keys Escape; text "cc"; keys Escape
wait_for "입력 · NORMAL" || fail "Esc로 NORMAL"
keys C-k; text "/zz"; wait_for "^/zz" || fail "/로 찾기 줄 (statusline 플러그인, 머리줄 자리)"
wait_for "\[없음\]" || fail "치는 동안 찾은 결과 (없음)"
pk_colored "^/zz" || fail "statusline 플러그인의 찾기 줄: 머리표·[없음]은 테마 색"
[ "$(cur_y)" = "$(( $(line_of "^/zz") - 1 ))" ] || fail "터미널 커서가 찾기 줄에 (한글 조합 글자가 여기에 그려진다, 커서 줄 $(cur_y))"
keys Escape; sleep 0.2
has "^/zz" && fail "Esc로 찾기 줄을 닫는다"
wait_header || fail "찾기 줄을 닫으면 머리줄"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\ndisable = ["porchr-code.pickers", "porchr-code.statusline"]\n' > "$PORCHR_CONFIG"
ui "$SPK" --plugin "'$NVIM'"
wait_for "┌ 입력 " || fail "porchr-nvim이 켜져야 한다 (statusline을 끄면 엔진 최소 입력창 제목)"
keys Space; sleep 0.8
has "q  *→ +나가기" && fail "pickers를 끄면 which-key 창이 없다"
keys Escape; sleep 0.2
text "i/comp"; wait_for "/compact .*Free up context" || fail "pickers를 끄면 엔진 최소판 메뉴 (같은 글)"
pk_colored "/compact .*Free up" && fail "최소판 메뉴는 색이 없다"
sleep 0.5
has "┌ /compact ─" && fail "최소판에는 설명 창이 없다"
keys Enter; wait_for "│/compact <optional" || fail "최소판 메뉴에서도 Enter는 /이름 까지 넣고 인자 힌트를 흐리게 (보내지 않는다)"
keys Escape; text "cc"; keys Escape; sleep 0.2
keys C-k; text "/zz"; wait_for "^/zz" || fail "statusline을 끄면 엔진 최소판 찾기 줄 (머리줄 자리)"
wait_for "\[없음\]" || fail "최소판 찾기 줄의 찾은 결과"
pk_colored "^/zz" && fail "최소판 찾기 줄은 색이 없다"
[ "$(cur_y)" = "$(( $(line_of "^/zz") - 1 ))" ] || fail "최소판도 터미널 커서가 찾기 줄에 (커서 줄 $(cur_y))"
keys Escape; sleep 0.2
has "^/zz" && fail "Esc로 최소판 찾기 줄을 닫는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null
pass "which-key·자동완성·찾기 줄: porchr-code pickers·statusline 플러그인(테마 색, 설명 창), 끄면 which-key 없음·메뉴와 찾기 줄은 엔진 최소판(색 없이, 커서는 찾기 줄)"

# --- 목록 창은 화면 플러그인: 목록 창(키맵 목록·창 도움말·지난 알림·테마 고르기·흐름 보기·세션 정보·구독 사용량)은
#     화면 묶음 porchr-code의 pickers 플러그인이 porchr.ui.select 위에 그린다 (위 장면들이 글을
#     본다: 글 그대로). pickers를 끄면 목록 창은 없고 그 키는 등록한 플러그인이 없다고 알린다. porchr.ui.select는 뒤에 읽은 플러그인이 덮을 수
#     있고(fixtures/plugins/ui_select), porchr.ui.input은 글 받는 창 (기본 글, 한글, Enter는 그 글, Esc는 nil) ---
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
LS_ESC=$'\e'
# 그 글이 든 화면 줄에 글자색(SGR 30~37·38·90~97)이 있나
ls_colored() { row_colored "$1"; }
SUISEL="$UI_ROOT/fixtures/plugins/ui_select"
SLS="$("$BIN" new --cwd "$SANDBOX")"
ui "$SLS" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys Space; text "sk"; wait_for "키맵 (" || fail "Space sk 키맵 목록 (pickers 플러그인)"
ls_colored "❯ " || fail "pickers 플러그인의 목록 창: 커서 줄 표시는 테마 색 (PickerCursor)"
keys Escape; sleep 0.2
has "키맵 (" && fail "Esc로 목록 창을 닫는다"
keys Space; text "uC"; wait_for "테마 고르기 (3개)" || fail "Space uC 테마 고르기 (pickers 플러그인)"
keys Escape; sleep 0.2
has "테마 고르기 (3개)" && fail "Esc로 테마 고르기를 닫는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# pickers를 끄면 목록 창이 없고 그 키는 알리기만
printf "$KO"'[ui]\ndisable = ["porchr-code.pickers"]\n' > "$PORCHR_CONFIG"
ui "$SLS" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (pickers만 끔)"
keys Space; text "sk"; wait_for "keymap.list을(를) 등록한" || fail "pickers를 끄면 Space sk는 등록한 플러그인이 없다고 알린다 (알림 창에서 감긴다)"
has "키맵 (" && fail "pickers를 끄면 키맵 목록 창이 없다"
keys Space; text "uC"; wait_for "theme.pick을(를) 등록한" || fail "pickers를 끄면 Space uC도 알리기만"
has "테마 고르기 (" && fail "pickers를 끄면 테마 고르기 창이 없다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# 뒤에 읽은 플러그인이 porchr.ui.select를 덮으면 목록 창들이 그것을 부른다. porchr.ui.input은 pickers 것
printf "$KO" > "$PORCHR_CONFIG"
ui "$SLS" --plugin "'$NVIM'" --plugin "'$SUISEL'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (시험 플러그인 ui_select)"
keys Space; text "uC"; wait_for "남의 고르기: 테마 고르기 (3개) · 3줄" || fail "덮은 porchr.ui.select를 테마 고르기가 부른다"
has "┌ 테마 고르기" && fail "덮었으면 pickers의 목록 창이 뜨지 않는다"
keys Space; text "xi"; wait_for "이름: 기본" || fail "porchr.ui.input 글 받는 창 (기본 글)"
text "한글"; keys Enter; wait_for "받은 글: 기본한글" || fail "Enter는 친 글로 (한글 그대로)"
has "이름: 기본" && fail "Enter로 글 받는 창을 닫는다"
keys Space; text "xi"; wait_for "이름: 기본" || fail "다시 porchr.ui.input"
keys Escape; wait_for "받은 글: nil" || fail "Esc는 nil로"
has "이름: 기본" && fail "Esc로 글 받는 창을 닫는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
pass "목록 창: porchr-code pickers가 porchr.ui.select 위에 (테마 색), 끄면 알리기만, 뒤에 읽은 플러그인이 select를 덮는다, porchr.ui.input"

# --- 세션 고르기·세션 찾기·이름 바꾸기는 화면 플러그인: 세션 고르기(Space Space, 내장 Ctrl+O)·세션 찾기(Space sg·sw)·
#     이름 바꾸기 창(Space bR, 트리 r)은 화면 묶음 porchr-code의 pickers 플러그인이 그린다 (위 장면들이 글을 본다: 글 그대로). 세션 찾기는
#     엔진 읽기 porchr.fetch("search")로 찾는다. pickers를 끄면 그 창들은 없고 그 키는 등록한 플러그인이 없다고 알린다 ---
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
LS_ESC=$'\e'
ls_colored() { row_colored "$1"; }
SGS="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$SGS" "고르기 장면의 하마" --wait > /dev/null
for _ in $(seq 1 50); do grep -q "하마" <<<"$("$BIN" search 하마 2>/dev/null)" && break; sleep 0.1; done
ui "$SGS" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (고르기 창)"
keys Space; text " "; wait_for "┌ 세션 고르기 (" || fail "Space Space 세션 고르기 (pickers 플러그인)"
ls_colored "❯ " || fail "pickers 플러그인의 세션 고르기: 커서 줄 표시는 테마 색 (PickerCursor)"
keys Escape; sleep 0.2
has "┌ 세션 고르기 (" && fail "Esc로 세션 고르기를 닫는다"
keys Space; text "sg"; wait_for "┌ 세션 찾기 · 모든 세션" || fail "Space sg 세션 찾기 (pickers 플러그인)"
text "하마"; wait_for "질문 *고르기 장면의 하마" || fail "치고 멈추면 porchr.fetch(\"search\")로 찾는다"
ls_colored "하마" || fail "결과 줄의 찾은 말은 칠한다 (Search)"
keys Escape; sleep 0.2
keys Space; text "bR"; wait_for "┌ 세션 이름 바꾸기 ${SGS:0:8}" || fail "Space bR 이름 바꾸기 (pickers 플러그인)"
keys Escape; sleep 0.2
has "┌ 세션 이름 바꾸기" && fail "Esc로 이름 바꾸기 창을 닫는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# pickers를 끄면 고르기 창들이 없고 그 키는 알리기만
printf "$KO"'[ui]\ndisable = ["porchr-code.pickers"]\n' > "$PORCHR_CONFIG"
ui "$SGS" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (pickers만 끔, 고르기 창)"
keys Space; text " "; wait_for "session.pick을(를) 등록한" || fail "pickers를 끄면 Space Space는 등록한 플러그인이 없다고 알린다"
has "┌ 세션 고르기 (" && fail "pickers를 끄면 세션 고르기 창이 없다"
keys Space; text "sg"; wait_for "search.sessions을(를) 등록한" || fail "pickers를 끄면 Space sg도 알리기만"
has "┌ 세션 찾기" && fail "pickers를 끄면 세션 찾기 창이 없다"
keys Space; text "bR"; wait_for "session.rename을(를) 등록한" || fail "pickers를 끄면 Space bR도 알리기만"
has "┌ 세션 이름 바꾸기" && fail "pickers를 끄면 이름 바꾸기 창이 없다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null
pass "세션 고르기·세션 찾기·이름 바꾸기: porchr-code pickers가 그린다 (테마 색, 찾은 말 칠하기), 끄면 알리기만"

# --- 폴더 고르기·이어받기·처음 실행 창은 화면 플러그인: 폴더 골라 새 세션(Space fN, 트리 A)·에이전트 세션 이어받기
#     (Space fa)·처음 실행 창(켤 때, Space ap)은 화면 묶음 porchr-code의 pickers 플러그인이 그린다 (위 장면들이 글을 본다: 글 그대로). 폴더는
#     엔진 읽기 porchr.fs로, 이어받기 목록은 porchr.fetch("agent_sessions")로 읽는다. pickers를 끄면 폴더 고르기·이어받기 창은 없고 그 키는
#     등록한 플러그인이 없다고 알린다. 처음 실행 창은 엔진 최소판 (같은 글·키, 색 없이: 화면 플러그인이 없어도 권한 모드를 고를 수 있다) ---
export PORCHR_STATE_DIR="$TMP/state-up6c2"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
FP_ESC=$'\e'
fp_colored() { row_colored "$1"; }
SFP="$("$BIN" new --cwd "$SANDBOX")"
ui "$SFP" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (폴더 고르기·이어받기·처음 실행)"
keys Space; text "fN"; wait_for "┌ 새 세션 · 폴더 고르기" || fail "Space fN 폴더 고르기 (pickers 플러그인)"
fp_colored "┌ 새 세션 · 폴더 고르기" || fail "pickers 플러그인의 폴더 고르기: 테두리는 테마 색"
keys Escape; sleep 0.2
has "┌ 새 세션 · 폴더 고르기" && fail "Esc로 폴더 고르기를 닫는다"
keys Space; text "fa"; wait_for "에이전트 세션 이어받기 · Claude Code" || fail "Space fa 이어받기 (pickers 플러그인)"
fp_colored "에이전트 세션 이어받기 · Claude Code" || fail "pickers 플러그인의 이어받기 창: 테두리는 테마 색"
keys Escape; sleep 0.2
has "에이전트 세션 이어받기" && fail "Esc로 이어받기 창을 닫는다"
keys Space; text "ap"; wait_for "$FIRST" || fail "Space ap 처음 실행 창 (pickers 플러그인)"
fp_colored "처음 실행 · 권한 모드" || fail "pickers 플러그인의 처음 실행 창: 테두리는 테마 색"
fp_colored "sandboxed container/VM" || fail "pickers 플러그인의 처음 실행 창: bypass 경고는 테마 색"
keys Escape; sleep 0.3
has "$FIRST" && fail "Esc로 처음 실행 창을 닫는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# pickers를 끄면 폴더 고르기·이어받기는 알리기만, 처음 실행 창은 엔진 최소판
printf "$KO"'[ui]\ndisable = ["porchr-code.pickers"]\n' > "$PORCHR_CONFIG"
ui "$SFP" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (pickers만 끔, 폴더 고르기·이어받기·처음 실행)"
keys Space; text "fN"; wait_for "session.new_folder을(를) 등록한" || fail "pickers를 끄면 Space fN은 등록한 플러그인이 없다고 알린다"
has "┌ 새 세션 · 폴더 고르기" && fail "pickers를 끄면 폴더 고르기 창이 없다"
keys Space; text "fa"; wait_for "session.adopt을(를) 등록한" || fail "pickers를 끄면 Space fa도 알리기만"
has "에이전트 세션 이어받기" && fail "pickers를 끄면 이어받기 창이 없다"
# 알림 창(색 테두리)이 처음 실행 창 옆으로 삐져나와 같은 줄에 보이지 않게, 알림이 사라진 뒤에 연다
for _ in $(seq 1 150); do has "session.adopt을(를) 등록한" || break; sleep 0.1; done
keys Space; text "ap"; wait_for "$FIRST" || fail "pickers를 끄면 처음 실행 창은 엔진 최소판"
has "sandboxed container/VM" || fail "최소판도 같은 글 (bypass 경고)"
fp_colored "처음 실행 · 권한 모드" && fail "최소판 처음 실행 창은 색이 없다 (테두리·제목)"
fp_colored "sandboxed container/VM" && fail "최소판 처음 실행 창은 bypass 경고도 색 없이"
keys 1; wait_for "❯ 1\. manual" || fail "최소판에서도 숫자로 고른다"
keys Enter; sleep 0.3
has "$FIRST" && fail "최소판에서도 Enter로 정하면 닫힌다"
grep -q '"manual"' "$PORCHR_STATE_DIR/setup.json" || fail "최소판의 답도 state 폴더에"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null
pass "폴더 고르기·이어받기·처음 실행: porchr-code pickers가 그린다 (테마 색), 끄면 폴더 고르기·이어받기는 알리기만, 처음 실행 창은 엔진 최소판(색 없이 같은 글·키)"

# --- normal 조작: 화면 묶음 porchr-code의 조작 플러그인 keymap(style = "normal")을 읽으면 Claude Code처럼 모드 없이
#     바로 입력하고 Claude Code 키를 쓴다: Enter 보내기, 턴 중 Esc 멈추기(진행 줄 "Esc to stop"), Shift+Tab 다음 권한 모드, 빈 입력창의 ? 키 목록,
#     Ctrl+C 쓰던 글 지우기 → 두 번이면 나가기, Ctrl+D 빈 입력창 두 번 나가기, Ctrl+O 대화 창(↑↓ j k 블록, Esc로 입력창). porchr 기능은 Ctrl+T 트리·
#     Ctrl+X 묶음(Ctrl+X s 세션 고르기). 화면 플러그인(트리)은 porchr.style() = "normal"이면 normal 모양의 창 안 키를 묶는다
#     (한글 상태 자모도 같은 자리 영문 키로). 설정 파일 [ui] plugins에 porchr-code.keymap(화면 묶음 안 조작 플러그인)을 적어 고른다 ---
# 따로 쓰는 상태 폴더는 그것으로 뜬 코어가 읽는다: 앞 장면의 코어를 끈다
"$BIN" stop > /dev/null
export PORCHR_STATE_DIR="$TMP/state-up7"; answered
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
nm_tree() { has "┌ 세션 [0-9]*개" || has "┌ .* 아래 [0-9]*/[0-9]* " || has "┌ 모든 세션 [0-9]*개"; }
SNM="$("$BIN" new --cwd "$SANDBOX")"
ui "$SNM"
wait_for "┌ 입력 ─" || fail "normal 조작: 입력창 제목에 모드가 없다 (모드 없는 입력)"
has "NORMAL" && fail "normal 조작에는 NORMAL·INSERT가 없다"
# 빈 대화 창 (첫 질문 전): Ctrl+O로 가면 안내 줄 앞에 ▌ (블록 단위 조작의 포커스 표시, 글자 커서는 없다). Esc로 입력창
keys C-o; wait_for "▌ 질문을 입력하고 Enter" || fail "normal 조작: 빈 대화 창으로 가면 안내 줄 앞에 ▌ (포커스가 보인다)"
keys Escape; wait_for "Enter 보내기" || fail "빈 대화 창에서 Esc로 입력창"
has "▌ 질문을 입력하고 Enter" && fail "입력창으로 돌아오면 ▌가 없다"
pass "빈 대화 창 (normal 조작): Ctrl+O로 가면 안내 줄 앞에 ▌, Esc로 입력창"
text "노멀 조작 첫 질문"; keys Enter
wait_for "$TE" || fail "normal 조작: 바로 친 글을 Enter로 보낸다 (i 없이)"
has "❯ 노멀 조작 첫 질문" || fail "보낸 글이 대화에"
wait_hdr "⏸ manual · ${SNM:0:8}" || fail "머리줄 권한 모드 (처음 실행 답 manual): $(header_line)"
keys BTab; wait_hdr "⏵⏵ acceptEdits · ${SNM:0:8}" || fail "normal 조작: 입력창 Shift+Tab은 다음 권한 모드 (Claude Code와 같다): $(header_line)"
text "?"; wait_for "키맵 (" || fail "빈 입력창의 ?는 키 목록 (Claude Code의 ? for shortcuts)"
keys Escape; sleep 0.2
has "키맵 (" && fail "Esc로 키 목록을 닫는다"
text "a?b"; wait_for "│a?b" || fail "글이 있으면 ?는 글자 그대로"
keys C-c; sleep 0.2
has "│a?b" && fail "Ctrl+C는 쓰던 글을 지운다"
has "한 번 더 누르면 나간다" && fail "글을 지운 Ctrl+C는 나가기를 묻지 않는다"
keys C-o; wait_for "▌ $TE" || fail "Ctrl+O로 대화 창 (마지막 블록)"
keys k; keys k; wait_for "▌ ❯ 노멀 조작 첫 질문" || fail "대화 창 k로 앞 블록 (Claude Code 대화 보기의 k)"
keys j; sleep 0.2; has "▌ ❯ 노멀 조작 첫 질문" && fail "j로 다음 블록"
keys Escape; wait_for "Enter 보내기" || fail "Esc로 입력창 (바닥 안내 줄)"
keys C-t; for _ in $(seq 1 50); do nm_tree && break; sleep 0.1; done
nm_tree || fail "Ctrl+T 세션 트리 (normal 모양)"
keys q; sleep 0.3
nm_tree && fail "트리 q로 닫는다"
keys C-t; for _ in $(seq 1 50); do nm_tree && break; sleep 0.1; done
text "ㅂ"; sleep 0.3
nm_tree && fail "한글 상태 ㅂ도 트리의 q (모드 없는 입력이어도 입력창 밖이면 자모를 영문 자리로)"
keys C-x; text "s"; wait_for "┌ 세션 고르기 (" || fail "Ctrl+X s 세션 고르기"
keys Escape; sleep 0.2
has "┌ 세션 고르기 (" && fail "Esc로 세션 고르기를 닫는다"
keys C-c; wait_for "한 번 더 누르면 나간다" || fail "빈 입력창·쉬는 턴의 Ctrl+C는 한 번 더 누르면 나간다고 알린다"
keys C-c; wait_for "\[ui 끝남\]" || fail "Ctrl+C 두 번으로 나간다"
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/interrupt.jsonl" PORCHR_FAKE_DELAY=0.05
SNM2="$("$BIN" new --cwd "$SANDBOX")"
ui "$SNM2"
wait_for "┌ 입력 ─" || fail "normal 조작 (멈추기)"
text "1부터 400까지 숫자를 한 줄에 하나씩 써줘."; keys Enter
wait_for "$SPIN" || fail "턴이 돌아야 한다 (normal 조작)"
wait_for "Esc to stop" || fail "진행 줄의 멈추기 키는 Esc (Claude Code의 esc to interrupt)"
# 글이 나온 뒤에 멈춘다 (빈 입력창에서 생각만 나온 턴을 멈추면 그 턴을 되감아 글을 입력창에 돌린다: 아래 "멈춘 턴의 글을 입력창으로")
wait_for "Writing…" || fail "normal 조작: 글이 나온다"
keys Escape
wait_for "✻ Interrupted after [0-9]*s" || fail "normal 조작: 턴 중 Esc로 멈춘다"
keys C-d; wait_for "한 번 더 누르면 나간다" || fail "빈 입력창의 Ctrl+D도 한 번 더 누르면 나간다고 알린다"
keys C-d; wait_for "\[ui 끝남\]" || fail "Ctrl+D 두 번으로 나간다"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null
pass "normal 조작: 모드 없이 바로 입력·Enter, Shift+Tab 권한 모드, ? 키 목록, Ctrl+C 지우기·두 번 나가기, Ctrl+O 대화 창 j k, Ctrl+T 트리(q, 한글 ㅂ), Ctrl+X s, 턴 중 Esc 멈추기, Ctrl+D 두 번"

# --- 처음 실행 창에서 조작 고르기: 처음 실행(권한 모드 답도 설정 파일 값도 없다)이고 조작 플러그인을 적지 않았으면
#     처음 실행 창이 먼저 깔린 조작 플러그인(설치한 porchr-nvim, 화면 묶음의 porchr-code.keymap)을 묻는다 (이름 차례, 처음엔 고른 줄 없음).
#     고르면 코어가 state 폴더에 남기고(setup.json의 keymap, 설정 파일은 고치지 않는다) porchr-ui가 플러그인을 다시 읽고 권한 모드를 묻는다.
#     Esc는 기억하지 않고 권한 모드로. 다음에 켤 때는 고른 조작 플러그인으로 뜬다. 설정 파일 [ui] plugins에 적은 조작 플러그인이 이긴다.
#     Ctrl+X k(normal)·Space ak(nvim)로 다시 고르면 바로 다시 읽는다. pickers를 끄면 엔진 최소판 (같은 글·키, 색 없이) ---
# 따로 쓰는 상태 폴더는 그것으로 뜬 코어가 읽는다: 앞 장면의 코어를 끈다
"$BIN" stop > /dev/null
export PORCHR_STATE_DIR="$TMP/state-up7-first"
# 깔린 조작 플러그인 둘: 설치한 porchr-nvim(앞 장면 "사용자 init.lua"가 데이터 폴더에서 지웠다)과 화면 묶음의 porchr-code.keymap
mkdir -p "$PORCHR_DATA_DIR/plugins/porchr-nvim"
cp "$NVIM/porchr-plugin.toml" "$NVIM/init.lua" "$PORCHR_DATA_DIR/plugins/porchr-nvim/"
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
KFIRST="porchr-ui를 어떤 조작으로 쓸까"
UK_ESC=$'\e'
uk_colored() { row_colored "$1"; }
ui --cwd "'$SANDBOX'"
wait_for "$KFIRST" || fail "처음 실행이면 조작 플러그인부터 묻는다"
has "$FIRST" && fail "권한 모드는 조작을 고른 뒤에"
for w in "1\. porchr-code.keymap" "2\. porchr-nvim" "Claude Code처럼" "nvim처럼"; do has "$w" || fail "조작 고르기에 $w"; done
has "❯" && fail "처음에는 고른 줄이 없다 (추천 표시 없음)"
uk_colored "처음 실행 · 조작" || fail "pickers 플러그인의 조작 고르기: 테두리는 테마 색"
# Esc 안내는 Esc가 하는 일대로: 조작은 처음 실행에만 물으니 켤 때의 조작 쪽 Esc는 이번만 건너뛴다 (권한 모드에 답하면 다시 묻지 않는다)
has "Esc 이번에는 건너뛰기 (porchr-nvim 그대로)" || fail "켤 때의 조작 쪽 Esc 안내는 이번에는 건너뛰기 (지금 조작 이름)"
has "다음에 다시" && fail "조작 쪽 Esc 안내는 다음에 다시가 아니다"
has "porchr setup --keymap" || fail "조작 쪽 나중에 바꾸기 줄에 porchr setup --keymap"
keys Enter; sleep 0.3
has "$KFIRST" || fail "고르지 않은 Enter는 아무것도 하지 않는다"
keys Escape; wait_for "$FIRST" || fail "Esc는 기억하지 않고 권한 모드를 묻는다"
has "Esc 다음에 다시" || fail "권한 모드 답이 없으면 Esc 안내는 다음에 다시"
keys Escape; sleep 0.3
has "$FIRST" && fail "Esc로 권한 모드 창도 닫는다"
[ -e "$PORCHR_STATE_DIR/setup.json" ] && fail "Esc 둘은 아무것도 기억하지 않는다"
text "n"; wait_for "입력 · NORMAL" || fail "고르지 않으면 porchr-nvim 그대로 (시작 화면 n: 새 세션)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
ui --cwd "'$SANDBOX'"
wait_for "$KFIRST" || fail "Esc로 닫았으면 다음에 켤 때 다시 묻는다"
keys 1; wait_for "❯ 1\. porchr-code.keymap" || fail "1로 고른다"
keys Enter; wait_for "$FIRST" || fail "조작을 정하면 권한 모드를 묻는다"
# 이어 여는 권한 모드 쪽은 보인 뒤 0.3초 답을 받지 않는다 (다시 읽는 동안 친 키가 보지 못한 쪽을 정하지 않게)
sleep 0.4
grep -q '"porchr-code.keymap"' "$PORCHR_STATE_DIR/setup.json" || fail "조작 답은 state 폴더에"
keys 2; keys Enter; sleep 0.3
has "$FIRST" && fail "권한 모드를 정하면 닫힌다"
text "n"; wait_for "┌ 입력 ─" || fail "고른 조작 플러그인(normal)으로 다시 읽었다: 입력창에 모드가 없다 (시작 화면 n: 새 세션)"
grep -q '"auto"' "$PORCHR_STATE_DIR/setup.json" || fail "권한 모드 답도 state 폴더에"
grep -q 'keymap' "$PORCHR_CONFIG" && fail "설정 파일은 고치지 않는다"
text "다시 읽은 뒤 질문"; keys Enter
wait_for "$TE" || fail "다시 읽은 뒤 바로 입력해 보낸다"
keys C-c; keys C-c; wait_for "\[ui 끝남\]" || fail "normal: Ctrl+C 두 번으로 나간다"
ui --cwd "'$SANDBOX'"
wait_for "Restore" || fail "시작 화면 (normal)"
text "n"; wait_for "┌ 입력 ─" || fail "다음에 켤 때 고른 조작 플러그인으로 뜬다"
sleep 0.3; has "$KFIRST" && fail "답했으면 다시 묻지 않는다"
keys C-x; text "k"; wait_for "$KFIRST" || fail "Ctrl+X k 조작 다시 고르기"
has "1\. porchr-code.keymap.*지금" || fail "다시 열면 지금 답을 보인다"
has "Esc 바꾸지 않고 닫기" || fail "동작으로 연 조작 쪽 Esc 안내는 바꾸지 않고 닫기"
has "❯" && fail "다시 열어도 고른 줄은 없다"
keys 2; keys Enter; wait_for "입력 · NORMAL" || fail "porchr-nvim을 고르면 바로 다시 읽는다"
has "$FIRST" && fail "다시 고를 때는 권한 모드를 묻지 않는다"
grep -q '"porchr-nvim"' "$PORCHR_STATE_DIR/setup.json" || fail "다시 고른 답"
keys Space; text "ak"; wait_for "$KFIRST" || fail "porchr-nvim Space ak 조작 다시 고르기"
has "2\. porchr-nvim.*지금" || fail "지금 답 porchr-nvim"
keys Escape; sleep 0.2
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
ui --cwd "'$SANDBOX'"
wait_for "Restore" || fail "시작 화면 ([ui] plugins)"
text "n"; wait_for "┌ 입력 ─" || fail "[ui] plugins에 적은 조작 플러그인이 답(porchr-nvim)보다 먼저"
keys C-x; text "k"; wait_for "설정 파일 \[ui\] plugins가 이긴다" || fail "적힌 것이 이기면 조작 고르기 창에 알린다"
keys Escape; sleep 0.2
keys C-x; keys C-c; wait_for "\[ui 끝남\]" || fail "Ctrl+X Ctrl+C로 나간다"
"$BIN" stop > /dev/null
export PORCHR_STATE_DIR="$TMP/state-up7-min"
printf "$KO"'[ui]\ndisable = ["porchr-code.pickers"]\n' > "$PORCHR_CONFIG"
ui --cwd "'$SANDBOX'"
wait_for "$KFIRST" || fail "pickers를 끄면 조작 고르기는 엔진 최소판"
has "Claude Code처럼" || fail "최소판도 같은 글"
has "Esc 이번에는 건너뛰기 (porchr-nvim 그대로)" || fail "최소판도 같은 Esc 안내"
uk_colored "처음 실행 · 조작" && fail "최소판 조작 고르기는 색이 없다"
keys 1; wait_for "❯ 1\. porchr-code.keymap" || fail "최소판에서도 숫자로 고른다"
keys Enter; wait_for "$FIRST" || fail "최소판에서도 정하면 권한 모드"
sleep 0.4
keys 1; keys Enter; sleep 0.3
has "$FIRST" && fail "최소판 권한 모드도 정하면 닫힌다"
text "n"; wait_for "┌ 입력 ─" || fail "최소판에서 고른 조작 플러그인으로 다시 읽었다 (시작 화면 n: 새 세션)"
grep -q '"porchr-code.keymap"' "$PORCHR_STATE_DIR/setup.json" || fail "최소판의 조작 답도 state 폴더에"
keys C-c; keys C-c; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null
pass "처음 실행 창: 조작 고르기가 먼저(이름 차례, 고른 줄 없음), 고르면 다시 읽고 권한 모드, Esc는 기억하지 않음(안내는 하는 일대로), 다음엔 고른 것으로, Ctrl+X k·Space ak 다시 고르기, [ui] plugins가 이긴다, pickers를 끄면 최소판"

# --- 세션 지우기를 뒤에서 (porchr#25): 트리에서 세션 30개를 한꺼번에 지우는 동안 키가 먹는다. 지우는 중인 줄은 빨간 지우기 아이콘(✗)·흐린 이름,
#     그 줄로 바꾸기는 알림만, 세션 고르기 창에도 아이콘, 다 지우면 줄이 사라지고 휴지통 알림 하나 (가짜 claude는 입력이 닫힌 뒤 2초 있다가 끝난다) ---
"$BIN" stop > /dev/null
STATE_BEFORE_DEL="$PORCHR_STATE_DIR"
export PORCHR_SOCKET="$TMP/core-del.sock" PORCHR_STATE_DIR="$TMP/state-del"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002 PORCHR_FAKE_EXIT_DELAY=2
mkdir -p "$SANDBOX/del" "$SANDBOX/keep"
KEEP="$("$BIN" new --cwd "$SANDBOX/keep")"
"$BIN" prompt "$KEEP" "남길 세션" --wait > /dev/null
: > "$TMP/del-ids.txt"
for _ in $(seq 1 30); do "$BIN" new --cwd "$SANDBOX/del" >> "$TMP/del-ids.txt"; done
xargs -P 6 -I{} "$BIN" prompt {} "지울 세션" --wait < "$TMP/del-ids.txt" > /dev/null || fail "지울 세션 30개의 첫 턴"
[ "$("$BIN" ls | grep -c .)" = 31 ] || fail "세션 31개: $("$BIN" ls | grep -c .)"
ui "$KEEP" --cwd "'$SANDBOX'" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
keys Space; text "e"; wait_for "┌ 세션 31개" || fail "트리"
text "gg"; text "j"; text "V"; text "29j"; wait_for "┌ 고르기 30개" || fail "V 29j로 del 폴더의 30개를 고른다"
text "d"; wait_for "세션 30개 지우기" || fail "지우기 확인 창"
ms() { python3 -c 'import time; print(int(time.time() * 1000))'; }
t0="$(ms)"; text "y"
for _ in $(seq 1 15); do [ "$(count "✗")" -ge 20 ] && break; sleep 0.1; done
[ "$(count "✗")" -ge 20 ] || fail "지우는 중인 줄은 바로 지우기 아이콘 (1.5초 안에): $(count "✗")줄"
# 터미널 테마의 red·dark-gray는 256색 번호로 나온다 (38;5;1·38;5;8)
del_red() { sgr | grep -qE $'\e''\[([0-9]+;)*(31|91|38;5;1|38;5;9)(;[0-9]+)*m✗'; }
del_red || fail "지우기 아이콘은 빨강 (TreeDeleting, terminal 테마)"
sgr | grep "✗" | head -1 | grep -qE $'✗.*\e''\[([0-9]+;)*(90|38;5;8)(;[0-9]+)*m' || fail "지우는 중인 세션 이름은 흐리게 (Dim)"
on_header "$KEEP" || fail "보던 세션은 그대로"
t1="$(ms)"; text "?"; wait_for " 트리 키 " || fail "지우는 동안에도 ? 트리 도움말"
t_help=$(( $(ms) - t1 ))
keys Escape; sleep 0.2
[ "$(count "✗")" -ge 1 ] || fail "도움말을 여닫는 동안에도 아직 지우는 중이어야 한다 (시험이 지우는 동안을 봤나)"
keys Enter; wait_for "지우는 중" || fail "지우는 중인 줄로 바꾸기는 알림만"
on_header "$KEEP" || fail "지우는 중인 세션으로 바꾸지 않는다"
keys Space; text " "; wait_for "세션 고르기" || fail "Space Space로 세션 고르기 창"
has "  ✗  지울 세션" || fail "세션 고르기 창에도 지우기 아이콘: $(screen | grep -m3 '지울 세션')"
keys Escape; sleep 0.2
for _ in $(seq 1 400); do has "세션 30개를 휴지통으로 옮겼다" && break; sleep 0.1; done
has "세션 30개를 휴지통으로 옮겼다" || fail "다 지우면 휴지통 알림 하나"
t_all=$(( $(ms) - t0 ))
wait_for "┌ 세션 1개" || fail "다 지우면 줄이 사라진다"
[ "$(count "✗")" = 0 ] || fail "지우기 아이콘도 사라진다"
[ "$("$BIN" ls | grep -c .)" = 1 ] || fail "코어 목록에 하나만: $("$BIN" ls)"
echo "      세션 30개 지우기: ? ${t_help}ms, 다 지우기 ${t_all}ms"
[ "$t_help" -lt 1500 ] || fail "지우는 동안 키가 늦다 (${t_help}ms)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_EXIT_DELAY
export PORCHR_SOCKET="$TMP/core.sock" PORCHR_STATE_DIR="$STATE_BEFORE_DEL"
pass "세션 지우기를 뒤에서: 30개를 지우는 동안 키가 먹고, 빨간 지우기 아이콘·흐린 이름, 그 줄로 바꾸기는 알림만, 고르기 창에도, 다 지우면 줄이 사라진다"

# --- 보낸 글 불러오기 (porchr#26): porchr-nvim 입력창 NORMAL·INSERT Ctrl+P = 앞 보낸 글, Ctrl+N = 뒤 보낸 글 (이 세션 다음 같은 폴더의 다른 세션,
#     다른 폴더는 빼고). 쓰던 글(과 커서 자리)은 기록에 들지 않고 Ctrl+N으로 가장 새 글을 지나면 돌아온다 (한 번 더 눌러도 그대로). 불러온 글을
#     고친 것은 쓰던 글로 돌아올 때까지 남고 기록은 그대로. 슬래시 글을 불러와도 슬래시 메뉴가 다음 Ctrl+P를 가로채지 않는다. 자동완성 창이 열려
#     있으면 Ctrl+N/P는 후보, Ctrl+N은 자동완성을 열지 않는다. 보낸 글은 바로 맨 앞. 보낸 글 찾기 창(<leader>si): 기본 모든 세션, Ctrl+T로 범위,
#     찾는 말로 거르기, 고르면 입력창에 넣고 보내지 않는다 ---
"$BIN" stop > /dev/null
STATE_BEFORE_HIST="$PORCHR_STATE_DIR"
export PORCHR_SOCKET="$TMP/core-hist.sock" PORCHR_STATE_DIR="$TMP/state-hist"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
mkdir -p "$SANDBOX/hist" "$SANDBOX/hist-other"
HA="$("$BIN" new --cwd "$SANDBOX/hist")"
HB="$("$BIN" new --cwd "$SANDBOX/hist")"
HC="$("$BIN" new --cwd "$SANDBOX/hist-other")"
"$BIN" prompt "$HB" "옆 세션 글" --wait > /dev/null
"$BIN" prompt "$HC" "다른 폴더 글" --wait > /dev/null
"$BIN" prompt "$HA" "/effort low" --wait > /dev/null
"$BIN" prompt "$HA" "첫째 글" --wait > /dev/null
"$BIN" prompt "$HA" "둘째 글" --wait > /dev/null
ui "$HA" --cwd "'$SANDBOX'" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다"
text "i"; text "쓰던 글"; wait_for "│쓰던 글" || fail "쓰던 글"
keys Left Left
keys C-p; wait_for "│둘째 글" || fail "INSERT Ctrl+P는 이 세션의 가장 새 보낸 글"
has "│쓰던 글" && fail "쓰던 글 자리에 불러온 글"
keys C-p; wait_for "│첫째 글" || fail "Ctrl+P 두 번: 그 앞 글"
keys C-p; wait_for "│/effort low" || fail "슬래시 명령도 보낸 글"
keys C-p; wait_for "│옆 세션 글" || fail "슬래시 글을 불러와도 다음 Ctrl+P는 보낸 글 (슬래시 메뉴가 가로채지 않는다), 이 세션 다음 같은 폴더의 다른 세션"
keys C-p; sleep 0.3
has "│옆 세션 글" || fail "더 앞 글이 없으면 그대로 (다른 폴더의 글은 넣지 않는다)"
has "│다른 폴더 글" && fail "다른 폴더의 글은 불러오지 않는다"
keys C-n; wait_for "│/effort low" || fail "Ctrl+N은 뒤 글"
keys C-n C-n; wait_for "│둘째 글" || fail "Ctrl+N 둘로 가장 새 글"
keys C-n; wait_for "│쓰던 글" || fail "가장 새 글을 지나면 쓰던 글로 돌아온다"
keys C-n; sleep 0.3
has "│쓰던 글" || fail "쓰던 글에서 Ctrl+N을 한 번 더 눌러도 그대로"
text "X"; wait_for "│쓰던X 글" || fail "쓰던 글의 커서 자리도 돌아온다: $(screen | grep -m1 '│쓰')"
keys C-p; wait_for "│둘째 글" || fail "다시 Ctrl+P"
text " 고침"; wait_for "│둘째 글 고침" || fail "불러온 글을 고친다"
keys C-p; wait_for "│첫째 글" || fail "고친 뒤 Ctrl+P"
keys C-n; wait_for "│둘째 글 고침" || fail "고친 것은 쓰던 글로 돌아올 때까지 그 자리에 남는다"
keys C-n; wait_for "│쓰던X 글" || fail "쓰던 글로"
keys C-p; wait_for "│둘째 글" || fail "쓰던 글로 돌아온 뒤에는 고친 것이 없고 기록은 그대로"
has "│둘째 글 고침" && fail "기록은 고친 글로 바뀌지 않는다"
keys C-n; wait_for "│쓰던X 글" || fail "쓰던 글로 (자동완성 앞)"
keys Escape; text "cc"; text "ef"; keys C-Space; wait_for "effort *기록" || fail "Ctrl+Space로 낱말 창 (보낸 글의 낱말)"
keys C-n; wait_for "│effort" || fail "자동완성 창이 열려 있으면 Ctrl+N은 다음 후보 (고른 글을 미리 넣는다)"
has "effort *기록" || fail "후보를 옮겨도 창은 열려 있다"
keys C-Space; sleep 0.2
has "effort *기록" && fail "Ctrl+Space로 닫는다"
keys C-n; sleep 0.3
has "effort *기록" && fail "Ctrl+N은 자동완성 창을 열지 않는다"
has "│effort" || fail "닫힌 메뉴의 Ctrl+N은 (불러오는 중이 아니면) 아무것도 하지 않는다"
keys Escape; wait_for "입력 · NORMAL" || fail "NORMAL"
keys C-p; wait_for "│둘째 글" || fail "NORMAL Ctrl+P도 앞 보낸 글"
keys C-n; wait_for "│effort" || fail "NORMAL Ctrl+N으로 쓰던 글로"
keys C-k; keys C-p; sleep 0.3
has "│둘째 글" && fail "대화 창의 Ctrl+P는 보낸 글이 아니다"
keys C-j
text "cc"; text "새로 보낸 글"; keys Enter
wait_for "❯ 새로 보낸 글" || fail "새 글을 보낸다"
for _ in $(seq 1 100); do grep "$HA" <<<"$("$BIN" ls)" | grep -q " idle " && break; sleep 0.1; done
wait_for "입력 · NORMAL" || fail "보낸 뒤 NORMAL"
keys C-p; wait_for "│새로 보낸 글" || fail "보낸 글은 바로 맨 앞"
keys C-n; sleep 0.2
keys Space; text "si"; wait_for "보낸 글 찾기 · 모든 세션 (6)" || fail "<leader>si 보낸 글 찾기 창 (기본 모든 세션, 제목에 수): $(screen | grep -m1 '보낸 글 찾기')"
has "다른 폴더 글" && has "옆 세션 글" || fail "모든 세션: 다른 폴더·옆 세션 글도"
keys C-t; wait_for "보낸 글 찾기 · 이 폴더 (5)" || fail "Ctrl+T 이 폴더 (이 세션 넷 + 옆 세션 하나)"
has "다른 폴더 글" && fail "이 폴더: 다른 폴더의 글은 빠진다"
has "옆 세션 글" || fail "이 폴더: 옆 세션 글"
keys C-t; wait_for "보낸 글 찾기 · 이 세션 (4)" || fail "Ctrl+T 이 세션"
has "옆 세션 글" && fail "이 세션: 옆 세션 글은 빠진다"
keys C-t; wait_for "보낸 글 찾기 · 모든 세션 (6)" || fail "Ctrl+T 다시 모든 세션"
text "옆"; wait_for "보낸 글 찾기 · 모든 세션 (1)" || fail "찾는 말로 거른다"
has "다른 폴더 글" && fail "찾는 말에 맞지 않는 글은 빠진다"
has "옆 세션 글" || fail "찾는 말에 맞는 글"
prompts_of() { "$BIN" events "$1" | grep -c '"kind":"user_message_chunk"' || true; }
SENT_N="$(prompts_of "$HA")"
keys Enter; wait_for "│옆 세션 글" || fail "고르면 입력창에 넣는다"
has "보낸 글 찾기" && fail "고르면 창이 닫힌다"
sleep 0.5
[ "$(prompts_of "$HA")" = "$SENT_N" ] || fail "고르기만 하고 보내지 않는다 (보낸 글 $SENT_N → $(prompts_of "$HA"))"
grep "$HA" <<<"$("$BIN" ls)" | grep -q " idle " || fail "보내지 않았으니 턴이 없다: $("$BIN" ls | grep "$HA")"
pass "보낸 글 불러오기: Ctrl+P/N 이 세션 → 같은 폴더, 쓰던 글·커서로 돌아오기, 고친 글은 남고 기록은 그대로, 자동완성 창의 Ctrl+N, 보낸 글은 바로, <leader>si 찾기 창의 범위·거르기·넣기"
keys Space; text "qq"; wait_for "\[ui 끝남\]"

# --- 보낸 글 불러오기 normal 조작 (porchr#26, 이어서): porchr-code keymap은 Claude Code처럼 입력창 첫 줄의 ↑ = 앞 보낸 글, 마지막 줄의 ↓ = 뒤
#     보낸 글 (여러 줄 글의 가운데에서는 줄 이동), Ctrl+R = 보낸 글 찾기 창 ---
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
ui "$HA"
wait_for "┌ 입력 ─" || fail "normal 조작"
text "위 줄"; keys C-j; text "아래 줄"; wait_for "│아래 줄" || fail "두 줄 쓰던 글"
keys Up; sleep 0.3
has "│새로 보낸 글" && fail "둘째 줄의 ↑는 윗줄로 (보낸 글이 아니다)"
keys Up; wait_for "│새로 보낸 글" || fail "첫 줄의 ↑는 앞 보낸 글"
has "│아래 줄" && fail "쓰던 글 자리에 불러온 글"
keys Up; wait_for "│둘째 글" || fail "↑ 다시: 그 앞 글"
keys Down; wait_for "│새로 보낸 글" || fail "↓는 뒤 글"
keys Down; wait_for "│아래 줄" || fail "가장 새 글을 지나면 쓰던 글 (두 줄)"
has "│위 줄" || fail "쓰던 글의 첫 줄도"
keys Down; sleep 0.3
has "│새로 보낸 글" && fail "쓰던 글의 ↓는 보낸 글이 아니다"
keys C-r; wait_for "보낸 글 찾기 · 모든 세션" || fail "Ctrl+R 보낸 글 찾기 창"
wait_for "다른 폴더 글" || fail "Ctrl+R 창의 목록"
keys Escape; sleep 0.3
has "보낸 글 찾기" && fail "Esc로 닫는다"
has "│아래 줄" || fail "닫으면 쓰던 글 그대로"
keys C-c; sleep 0.2; keys C-c; wait_for "한 번 더 누르면 나간다" || fail "빈 입력창 Ctrl+C"
keys C-c; wait_for "\[ui 끝남\]" || fail "나가기"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null
export PORCHR_SOCKET="$TMP/core.sock" PORCHR_STATE_DIR="$STATE_BEFORE_HIST"
pass "보낸 글 불러오기 normal 조작: 첫 줄 ↑·마지막 줄 ↓, 가운데 줄은 줄 이동, Ctrl+R 찾기 창"

# --- 멈춘 턴의 글을 입력창으로 (porchr#27): 빈 입력창에서 생각만 나온 턴을 멈추면(normal 조작 Esc) 그 턴(사용자 글·생각·멈춤 줄)이 대화 창에서
#     빠지고 글이 입력창에 돌아온다 (보내지 않는다). 다시 그려도·세션을 바꿔 다시 읽어도 대화 창에 없고 입력창의 글은 그 세션에 남는다. UI를 다시
#     띄우면 대화 창에 없고 입력창은 빈다 (기록에서 다시 넣지 않는다). 글이 나온 뒤 멈추거나 입력창에 글이 있을 때 멈추면 지금 그대로.
#     porchr-nvim <leader>ac도 같다 ---
"$BIN" stop > /dev/null
STATE_BEFORE_RW="$PORCHR_STATE_DIR"
export PORCHR_SOCKET="$TMP/core-rw.sock" PORCHR_STATE_DIR="$TMP/state-rw"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/rewind.jsonl" PORCHR_FAKE_DELAY=0.05
mkdir -p "$SANDBOX/rw"
RA="$("$BIN" new --cwd "$SANDBOX/rw")"
RB="$("$BIN" new --cwd "$SANDBOX/rw")"
"$BIN" rename "$RA" "되감기 세션" > /dev/null
"$BIN" rename "$RB" "옆 세션 rw" > /dev/null
user_msgs() { "$BIN" events "$1" | grep -c '"kind":"user_message_chunk"' || true; }
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
ui "$RA"
wait_for "┌ 입력 ─" || fail "normal 조작 (되감기)"
text "되돌릴 질문"; keys Enter
wait_for "❯ 되돌릴 질문" || fail "보낸 글이 대화 창에"
wait_for "생각 (" || fail "생각이 나온다"
has "답 1의 줄" && fail "아직 글이 없어야 시험이 뜻이 있다"
keys Escape
wait_for "│되돌릴 질문" || fail "생각만 나온 턴을 빈 입력창에서 멈추면 글이 입력창에 돌아온다"
has "❯ 되돌릴 질문" && fail "되감은 턴의 사용자 글은 대화 창에서 빠진다"
has "생각 (" && fail "되감은 턴의 생각도 빠진다"
has "Interrupted" && fail "되감은 턴의 멈춤 줄도 빠진다"
sleep 0.5
[ "$(user_msgs "$RA")" = 1 ] || fail "입력창에 넣기만 하고 보내지 않는다 ($(user_msgs "$RA"))"
"${TM[@]}" resize-window -t ui -x 90 -y 36; sleep 0.3
has "❯ 되돌릴 질문" && fail "다시 그려도 되감은 턴은 대화 창에 없다"
has "│되돌릴 질문" || fail "다시 그려도 입력창에 되돌린 글"
"${TM[@]}" resize-window -t ui -x 100 -y 36; sleep 0.2
keys C-x; text "s"; wait_for "┌ 세션 고르기 (" || fail "Ctrl+X s 세션 고르기 (되감기)"
text "옆 세션"; sleep 0.3; keys Enter
wait_session "$RB" || fail "옆 세션으로 바꾼다"
keys C-x; text "s"; wait_for "┌ 세션 고르기 (" || fail "세션 고르기 다시"
text "되감기 세션"; sleep 0.3; keys Enter
wait_session "$RA" || fail "되감은 세션으로 돌아온다"
wait_for "│되돌릴 질문" || fail "세션을 바꿔도 입력창의 글은 그 세션에 남는다"
has "❯ 되돌릴 질문" && fail "세션을 바꿔 다시 읽어도 되감은 턴은 대화 창에 없다"
has "생각 (" && fail "세션을 바꿔 다시 읽어도 생각은 없다"
keys C-c; sleep 0.2; keys C-c; sleep 0.2; keys C-c; wait_for "\[ui 끝남\]" || fail "나가기 (되감기)"
ui "$RA"
wait_for "┌ 입력 ─" || fail "다시 띄운 UI"
sleep 0.5
has "❯ 되돌릴 질문" && fail "UI를 다시 띄워도 되감은 턴은 대화 창에 없다"
has "│되돌릴 질문" && fail "다시 띄운 UI는 기록에서 입력창에 다시 넣지 않는다"
pass "멈춘 턴 되돌리기: 생각만 나온 턴을 빈 입력창에서 Esc로 멈추면 그 턴이 대화 창에서 빠지고 글이 입력창에 (보내지 않는다), 다시 그리기·세션 바꾸기·UI 다시 띄우기"
# 글이 나온 뒤 멈춤 → 그대로
text "글이 나온 뒤"; keys Enter
wait_for "답 2의 줄 3" || fail "글이 나온다"
keys Escape
wait_for "✻ Interrupted after" || fail "글이 나온 뒤 멈추면 멈춤 줄"
sleep 0.5
has "❯ 글이 나온 뒤" || fail "글이 나온 뒤 멈추면 사용자 글이 남는다"
has "답 2의 줄 3" || fail "글이 나온 뒤 멈추면 글이 남는다"
has "│글이 나온 뒤" && fail "글이 나온 뒤 멈추면 입력창은 빈다"
# 입력창에 글이 있을 때 멈춤 → 그대로
text "셋째 질문"; keys Enter
wait_for "❯ 셋째 질문" || fail "셋째 질문"
wait_count "생각 (" 2 || fail "셋째 질문의 생각"
text "쓰던 글"
keys Escape
wait_count "✻ Interrupted after" 2 || fail "입력창에 글이 있을 때 멈춘다"
sleep 0.5
has "❯ 셋째 질문" || fail "입력창에 글이 있으면 되감지 않는다 (사용자 글이 남는다)"
has "│쓰던 글" || fail "입력창의 쓰던 글은 그대로"
has "│셋째 질문" && fail "입력창에 글이 있으면 되돌린 글을 넣지 않는다"
has "쓰던 글셋째" && fail "입력창의 글에 되돌린 글을 붙이지 않는다"
pass "멈춘 턴 되돌리기: 글이 나온 뒤 멈추거나 입력창에 글이 있으면 그대로"
keys C-c; sleep 0.2; keys C-c; sleep 0.2; keys C-c; wait_for "\[ui 끝남\]" || fail "나가기 (되감기 둘)"
# porchr-nvim <leader>ac
printf "$KO" > "$PORCHR_CONFIG"
ui "$RB"
wait_for "입력 · NORMAL" || fail "porchr-nvim (되감기)"
text "i"; text "nvim에서 되돌릴 글"; keys Enter
wait_for "❯ nvim에서 되돌릴 글" || fail "porchr-nvim: 보낸 글"
wait_for "생각 (" || fail "porchr-nvim: 생각이 나온다"
wait_for "입력 · NORMAL" || fail "porchr-nvim: 보낸 뒤 NORMAL"
keys Space; text "ac"
wait_for "│nvim에서 되돌릴 글" || fail "porchr-nvim <leader>ac도 빈 입력창이면 글을 입력창에"
has "❯ nvim에서 되돌릴 글" && fail "porchr-nvim: 되감은 턴은 대화 창에서 빠진다"
pass "멈춘 턴 되돌리기: porchr-nvim <leader>ac"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
export PORCHR_SOCKET="$TMP/core.sock" PORCHR_STATE_DIR="$STATE_BEFORE_RW"
unset PORCHR_FAKE_DELAY

# --- 세션 고르기 창을 폴더로 묶기 (porchr-code#1): 두 폴더의 세션 다섯. 폴더마다 머리 줄(경로, 트리 폴더 줄 색) 한 번·묶음 사이 빈 줄, 줄 끝의
#     폴더 꼬리는 없다(id 8자는 남는다). sub는 main의 폴더 묶음에. 묶음 안은 지금 차례(답 대기 → 도는 중 → 최근 활동), 묶음끼리는 각 묶음 첫
#     줄의 차례. 커서는 머리 줄·빈 줄을 건너뛴다. 거르기 중에도 묶음 그대로 (맞는 줄이 없는 묶음은 빠진다, 폴더 글로도 거른다) ---
"$BIN" stop > /dev/null
STATE_BEFORE_GRP="$PORCHR_STATE_DIR"
export PORCHR_SOCKET="$TMP/core-grp.sock" PORCHR_STATE_DIR="$TMP/state-grp"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl"
mkdir -p "$SANDBOX/grp-alpha/deep" "$SANDBOX/grp-beta"
# 활동 차례(오래된 것부터): 비 하나(그 턴의 몫을 주지 않는 옛 CLI 판) → 에이 둘 → 에이 하나(두 턴) → 에이 sub → 비 둘. 이름은 가짜 claude가 첫 글로 짓는다
export PORCHR_FAKE_NO_TURN_USAGE=1
GB1="$("$BIN" new --cwd "$SANDBOX/grp-beta")"
"$BIN" prompt "$GB1" "비 하나" --wait > /dev/null || fail "묶기: 비 하나"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_NO_TURN_USAGE
GA2="$("$BIN" new --cwd "$SANDBOX/grp-alpha")"
"$BIN" prompt "$GA2" "에이 둘" --wait > /dev/null || fail "묶기: 에이 둘"
GA1="$("$BIN" new --cwd "$SANDBOX/grp-alpha")"
"$BIN" prompt "$GA1" "에이 하나" --wait > /dev/null || fail "묶기: 에이 하나"
"$BIN" prompt "$GA1" "에이 하나의 둘째 턴" --wait > /dev/null || fail "묶기: 에이 하나 둘째 턴"
GAS="$("$BIN" new --cwd "$SANDBOX/grp-alpha/deep" --parent "$GA1")"
"$BIN" prompt "$GAS" "에이 sub" --wait > /dev/null || fail "묶기: 에이 sub"
GB2="$("$BIN" new --cwd "$SANDBOX/grp-beta")"
"$BIN" prompt "$GB2" "비 둘" --wait > /dev/null || fail "묶기: 비 둘"
# 고르기 창 안의 줄만 (제목·거르는 줄 다음부터 안내 줄 앞까지, 테두리 │ 안쪽)
pick_rows() { screen | awk '/세션 고르기 \(/{on=1; getline; next} /↑↓ 고르기/{on=0} on' | sed -E 's/^ *│//; s/│ *$//'; }
# 그 글이 든 고르기 창 줄의 번호 (0부터, 없으면 -1)
row_of() { pick_rows | awk -v w="$1" 'index($0, w) {print NR - 1; f=1; exit} END {if (!f) print -1}'; }
ui "$GA1" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (묶기)"
keys Space; text " "; wait_for "세션 고르기 (5개)" || fail "Space Space로 세션 고르기 창 (다섯)"
sleep 0.2
[ "$(pick_rows | grep -c 'grp-beta')" = 1 ] || fail "grp-beta 머리 줄은 한 번: $(pick_rows)"
[ "$(pick_rows | grep -c 'grp-alpha')" = 1 ] || fail "grp-alpha 머리 줄은 한 번 (sub는 main의 묶음, 줄에 폴더 꼬리 없음): $(pick_rows)"
pick_rows | grep -q 'grp-alpha/deep' && fail "sub의 폴더로 묶음을 따로 만들지 않는다"
HB="$(row_of 'grp-beta')"; B2="$(row_of '비 둘')"; B1="$(row_of '비 하나')"; HA="$(row_of 'grp-alpha')"
AS="$(row_of '에이 sub')"; A1="$(row_of '에이 하나')"; A2="$(row_of '에이 둘')"
[ "$HB" = 0 ] && [ "$B2" = 1 ] && [ "$B1" = 2 ] && [ "$HA" = 4 ] && [ "$AS" = 5 ] && [ "$A1" = 6 ] && [ "$A2" = 7 ] \
  || fail "차례: 묶음끼리는 첫 줄(최근 활동)의 차례, 묶음 안은 지금 차례 ($HB $B2 $B1 $HA $AS $A1 $A2): $(pick_rows)"
[ -z "$(pick_rows | sed -n '4p' | tr -d ' ')" ] || fail "묶음 사이 빈 줄: $(pick_rows | sed -n '4p')"
pick_rows | grep '비 둘' | grep -q "${GB2:0:8}" || fail "세션 줄에 id 8자는 남는다"
pick_rows | grep -E '(비|에이) ' | grep -qE '· (/|~)' && fail "세션 줄 끝의 폴더 꼬리(· 경로)는 뺀다: $(pick_rows)"
# 머리 줄은 트리 폴더 줄 색 (TreeFolder, terminal 테마는 파랑: 256색 번호로도 나온다)
"${TM[@]}" capture-pane -t ui -p -e | python3 -I -c 'import re, sys; sys.exit(0 if re.search(r"\x1b\[(?:\d+;)*(?:34|94|38;5;4|38;5;12)(?:;\d+)*m[^\x1b]*grp-beta", sys.stdin.read()) else 1)' \
  || fail "머리 줄은 TreeFolder 색: $("${TM[@]}" capture-pane -t ui -p -e | grep 'grp-beta' | head -1 | cat -v | cut -c1-80)"
pick_rows | sed -n '2p' | grep -q '❯' || fail "커서는 첫 세션 줄에 (머리 줄이 아니라): $(pick_rows)"
keys Down; sleep 0.2
pick_rows | grep '❯' | grep -q '비 하나' || fail "↓: 다음 세션 줄"
keys Down; sleep 0.2
pick_rows | grep '❯' | grep -q '에이 sub' || fail "↓: 빈 줄·머리 줄을 건너뛰어 다음 묶음 첫 세션: $(pick_rows)"
keys Up; sleep 0.2
pick_rows | grep '❯' | grep -q '비 하나' || fail "↑: 머리 줄·빈 줄을 건너뛰어 앞 묶음 끝 세션"
pass "세션 고르기 묶기: 폴더마다 머리 줄 한 번·빈 줄·폴더 꼬리 없음, sub는 main 묶음, 묶음 차례는 첫 줄, 커서는 머리 줄·빈 줄을 건너뛴다"
text "에이"; sleep 0.3
[ "$(pick_rows | grep -c 'grp-beta')" = 0 ] || fail "거르기: 맞는 줄이 없는 묶음은 빠진다: $(pick_rows)"
[ "$(row_of 'grp-alpha')" = 0 ] && [ "$(row_of '에이 sub')" = 1 ] && [ "$(row_of '에이 둘')" = 3 ] || fail "거르기: 묶음 그대로: $(pick_rows)"
pick_rows | sed -n '2p' | grep -q '❯' || fail "거르기: 커서는 첫 세션 줄"
keys C-c; text "beta"; sleep 0.3
[ "$(row_of 'grp-beta')" = 0 ] && [ "$(row_of '비 둘')" = 1 ] && [ "$(row_of '비 하나')" = 2 ] || fail "거르기: 폴더 글로도: $(pick_rows)"
[ "$(pick_rows | grep -c 'grp-alpha')" = 0 ] || fail "거르기: 폴더 글로 걸러도 다른 묶음은 빠진다"
keys C-c; text "에이 하"; sleep 0.3; keys Enter
wait_session "$GA1" || fail "거른 줄로 바꾼다"
pass "세션 고르기 묶기: 거르기 중에도 묶음 그대로, 맞는 줄이 없는 묶음은 빠진다, 폴더 글로도 거른다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"

# --- 세션 트리 지금 세션 줄 바탕 (porchr-code#2, 이어서): 지금 연 세션 줄은 트리 포커스와 상관없이 줄 끝까지 TreeCurrentLine 바탕. 커서 줄 바탕
#     (TreeCursorLine)은 포커스일 때만, 커서가 지금 세션 줄 위면 커서 줄 바탕이 이긴다. 테마 둘 모두 커서 줄과 다른 색 (catppuccin-mocha는 peach를
#     base에 섞은 #3f343b, terminal은 256색 236) ---
# 화면 줄 하나의 칸마다 바탕 (capture-pane -e를 칸으로 푼다): cell_bgs <그 줄의 첫 칸~끝 칸에 든 글> <첫 칸> <끝 칸> → 바탕을 빈칸으로
# (없으면 -, 256색 5;n, 24비트 2;r;g;b). 글은 그 칸 안에서만 찾는다 (옆 대화 창의 같은 글을 잡지 않게)
cell_bgs() {
  "${TM[@]}" capture-pane -t ui -p -e | python3 -I -c '
import re, sys, unicodedata
want, a, b = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
for raw in sys.stdin.read().split("\n"):
    cells, chars, bg = [], [], "-"
    for tok in re.split(r"(\x1b\[[0-9;]*m)", raw):
        if tok.startswith("\x1b["):
            ps = tok[2:-1].split(";") if tok[2:-1] else ["0"]
            i = 0
            while i < len(ps):
                p = ps[i]
                if p in ("", "0", "49"):
                    bg = "-"
                elif p in ("38", "48"):
                    n = 3 if ps[i + 1] == "5" else 5
                    if p == "48":
                        bg = ";".join(ps[i + 1:i + n])
                    i += n - 1
                elif 40 <= int(p) <= 47 or 100 <= int(p) <= 107:
                    bg = p
                i += 1
            continue
        for ch in tok:
            n = 2 if unicodedata.east_asian_width(ch) in "WF" else 1
            cells.extend([bg] * n)
            chars.extend([ch] + [""] * (n - 1))
    if want not in "".join(chars[a:b + 1]):
        continue
    print(" ".join(cells[a:b + 1]))
    break
' "$1" "$2" "$3"
}
# 트리 안쪽 칸(테두리 안, 트리 폭 32)이 모두 그 바탕인가
row_bg_is() { [ "$(cell_bgs "$1" 2 29 | tr ' ' '\n' | sort -u)" = "$2" ]; }
CUR_MOCHA="2;63;52;59"; CURSOR_MOCHA="2;49;50;68"
printf "$KO"'[ui]\ntheme = "catppuccin-mocha"\n' > "$PORCHR_CONFIG"
ui "$GA1" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (트리 바탕)"
keys Space; text "e"; wait_for "┌ 세션 5개" || fail "트리 (바탕)"
sleep 0.2
row_bg_is "에이 하나" "$CURSOR_MOCHA" || fail "커서가 지금 세션 줄 위면 커서 줄 바탕이 이긴다: $(cell_bgs "에이 하나" 2 29)"
text "j"; sleep 0.2
row_bg_is "에이 하나" "$CUR_MOCHA" || fail "트리 포커스: 지금 세션 줄은 줄 끝까지 TreeCurrentLine: $(cell_bgs "에이 하나" 2 29)"
screen | grep "❯" | grep -q "에이 sub" || fail "j: 커서는 지금 세션 아래 sub 줄"
row_bg_is "에이 sub" "$CURSOR_MOCHA" || fail "트리 포커스: 커서 줄은 TreeCursorLine: $(cell_bgs "에이 sub" 2 29)"
cell_bgs "에이 둘" 2 29 | grep -qE "$CUR_MOCHA|$CURSOR_MOCHA" && fail "다른 줄은 칠하지 않는다: $(cell_bgs "에이 둘" 2 29)"
keys C-l; sleep 0.1; keys C-j; sleep 0.2; text "i"; text "x"; wait_for "│x" || fail "입력창으로 (바탕)"
keys Escape; sleep 0.2
row_bg_is "에이 하나" "$CUR_MOCHA" || fail "입력창 포커스: 지금 세션 줄 바탕은 그대로: $(cell_bgs "에이 하나" 2 29)"
cell_bgs "에이 sub" 2 29 | grep -q "$CURSOR_MOCHA" && fail "입력창 포커스: 커서 줄 바탕은 칠하지 않는다"
pass "트리 지금 세션 줄 바탕: 포커스와 상관없이 줄 끝까지 TreeCurrentLine, 커서 줄은 포커스일 때만이고 지금 세션 줄 위면 이긴다 (catppuccin-mocha)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
ui "$GA1" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (트리 바탕 terminal)"
keys Space; text "e"; wait_for "┌ 세션 5개" || fail "트리 (바탕 terminal)"
keys C-l; sleep 0.2
row_bg_is "에이 하나" "5;236" || fail "terminal 테마: 지금 세션 줄은 256색 236: $(cell_bgs "에이 하나" 2 29)"
pass "트리 지금 세션 줄 바탕: terminal 테마는 256색 236"
keys Space; text "qq"; wait_for "\[ui 끝남\]"

# --- 세션 정보 창의 토큰 (porchr#28, 이어서): porchr에서 돈 턴의 토큰을 모델마다 (입력·출력·캐시 읽기·캐시 쓰기, 정가 어림 비용은 Claude Code /usage
#     모양), main이면 sub 합 한 줄. 그 턴의 몫을 주지 않는 옛 CLI 판으로 센 세션은 서브에이전트 빠짐·비용 없음 ---
ui "$GA1" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (토큰)"
keys Space; text "bc"; wait_for "세션 정보 · " || fail "<leader>bc 세션 정보 (토큰)"
sleep 0.2
has "토큰 .*턴 2 · 어림 \$0.1807 (정가 기준)" || fail "토큰 머리 줄: 턴 수와 어림 비용 합"
has "claude-opus-5-5 .*입력 4, 출력 41, 캐시 읽기 28.6k, 캐시 쓰기 21.8k (\$0.1807)" || fail "모델마다 토큰 (두 턴 합, Claude Code /usage 모양)"
has "sub 1개 합 .*입력 2, 출력 4, 캐시 읽기 13.4k, 캐시 쓰기 10.6k (\$0.0877)" || fail "main이면 sub 합 한 줄"
has "서브에이전트 빠짐" && fail "그 턴의 몫을 받은 세션은 서브에이전트 빠짐이 없다"
keys q; sleep 0.2
keys Space; text " "; wait_for "세션 고르기 (5개)" || fail "세션 고르기 (토큰)"
text "비 하나"; sleep 0.3; keys Enter
wait_session "$GB1" || fail "옛 판 세션으로"
keys Space; text "bc"; wait_for "세션 정보 · " || fail "세션 정보 (옛 판)"
sleep 0.2
has "토큰 .*턴 1 · 서브에이전트 빠짐" || fail "옛 판으로 센 세션은 서브에이전트 빠짐 (비용 없음)"
has "claude-opus-5-5 .*입력 2, 출력 4, 캐시 읽기 13.4k, 캐시 쓰기 10.6k" || fail "옛 판은 본 고리의 usage"
has "캐시 쓰기 10.6k (\$" && fail "옛 판은 비용을 모른다"
has "sub .*개 합" && fail "sub가 없는 세션은 sub 합 줄이 없다"
pass "세션 정보 토큰: 모델마다 입력·출력·캐시 읽기·캐시 쓰기와 어림 비용, main이면 sub 합, 옛 판은 서브에이전트 빠짐·비용 없음"
keys q; sleep 0.2
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"$BIN" stop > /dev/null
export PORCHR_SOCKET="$TMP/core.sock" PORCHR_STATE_DIR="$STATE_BEFORE_GRP"

# --- 그림 기본 요소 (porchr#24): 시험 플러그인(fixtures/plugins/image)이 porchr.image.load로 PNG를 읽고 porchr.image.place로 떠 있는 창 안에
#     놓는다. tmux 안에서는 유니코드 자리 글자(U+10EEEE + 줄·칸 결합 문자, 글자색 = 그림 번호)로 그린다 (`[ui] images = "always"`: 시험 tmux에는
#     바깥 터미널이 없어 묻지 않고 켠다). 위에 뜬 창이 덮은 칸은 자리 글자가 없다, 치우면 빈 칸, images = "never"면 빈 상자 ---
IMG="$UI_ROOT/fixtures/plugins/image"
# 화면의 자리 글자 칸: "개수 bad=<자리와 줄·칸 결합 문자가 어긋난 칸> rows=<첫>-<끝> cols=<첫>-<끝>". 그림 창 안 첫 칸이 화면 4줄 61칸 (0부터)
ph_cells() {
  "${TM[@]}" capture-pane -t ui -p 2>/dev/null | python3 -I -c 'import sys, unicodedata as u
D = [0x305, 0x30D, 0x30E, 0x310, 0x312, 0x33D, 0x33E, 0x33F, 0x346, 0x34A, 0x34B, 0x34C, 0x350, 0x351, 0x352, 0x357]
n = bad = 0; rows = []; cols = []
for y, line in enumerate(sys.stdin.read().split("\n")):
    x, i = 0, 0
    while i < len(line):
        c = line[i]
        if ord(c) == 0x10EEEE:
            marks = []
            j = i + 1
            while j < len(line) and u.combining(line[j]):
                marks.append(ord(line[j])); j += 1
            r = D.index(marks[0]) if len(marks) > 0 and marks[0] in D else -1
            k = D.index(marks[1]) if len(marks) > 1 and marks[1] in D else -1
            n += 1; rows.append(r); cols.append(k)
            if (r, k) != (y - 4, x - 61):
                bad += 1
            x += 1; i = j
            continue
        if not u.combining(c):
            x += 2 if u.east_asian_width(c) in "WF" else 1
        i += 1
print(n, "bad=%d" % bad, "rows=%s-%s" % (min(rows, default="x"), max(rows, default="x")), "cols=%s-%s" % (min(cols, default="x"), max(cols, default="x")))'
}
wait_ph() { for _ in $(seq 1 50); do [ "$(ph_cells)" = "$1" ] && return 0; sleep 0.1; done; return 1; }
printf "$KO"'[ui]\nimages = "always"\n' > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SIM="$("$BIN" new --cwd "$SANDBOX")"
ui "$SIM" --plugin "'$NVIM'" --plugin "'$IMG'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (그림)"
wait_for "그림 tmux 16x8" || fail "시험 플러그인이 PNG를 읽고 창 제목에 그리는 길(tmux 안 = tmux)과 그림 크기를 보인다"
wait_ph "72 bad=0 rows=0-5 cols=0-11" || fail "창 안 12x6칸이 자리 글자, 칸마다 줄·칸 결합 문자가 그 자리: $(ph_cells)"
[ "$("${TM[@]}" capture-pane -t ui -p -e | grep -c "$(printf '\033')\[[0-9;]*38;5;[0-9]*m$(printf '\364\216\273\256')")" -gt 0 ] || fail "자리 글자의 글자색은 256색 번호 (그림 번호)"
pass "그림 기본 요소: tmux 안 그림은 자리 글자 12x6칸 (줄·칸 결합 문자, 글자색 = 그림 번호)"
keys C-x; wait_for "덮개" || fail "Ctrl+X로 덮는 창"
# 떠 있는 창은 양옆 한 칸도 지운다 (밑의 넓은 글자가 반쯤 걸리지 않게): 덮개 6칸 + 오른쪽 한 칸
wait_ph "30 bad=0 rows=0-5 cols=7-11" || fail "위에 뜬 창이 덮은 왼쪽(그 옆 한 칸까지)은 자리 글자가 없다: $(ph_cells)"
keys C-x; sleep 0.2
wait_ph "72 bad=0 rows=0-5 cols=0-11" || fail "덮는 창을 닫으면 다시 다 보인다: $(ph_cells)"
keys C-b; wait_ph "0 bad=0 rows=x-x cols=x-x" || fail "porchr.image.remove로 치우면 자리 글자가 없다: $(ph_cells)"
has "그림 tmux 16x8" || fail "그림을 치워도 창은 그대로"
keys C-b; wait_ph "72 bad=0 rows=0-5 cols=0-11" || fail "다시 놓기: $(ph_cells)"
pass "그림 기본 요소: 덮은 칸은 그리지 않는다, 치우기·다시 놓기"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\nimages = "never"\n' > "$PORCHR_CONFIG"
ui "$SIM" --plugin "'$NVIM'" --plugin "'$IMG'"
wait_for "그림 none 16x8" || fail "images = never면 그리는 길이 none"
sleep 0.3
[ "$(ph_cells)" = "0 bad=0 rows=x-x cols=x-x" ] || fail "못 그리면 자리 글자가 없다 (빈 상자): $(ph_cells)"
pass "그림 기본 요소: images = never면 빈 상자"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 그림 상자·소리 (porchr#24): 시험 플러그인(fixtures/plugins/imagebox)이 porchr.image.place(float)로 대화 창 안에 그림 상자(10x4칸)를 놓는다.
#     대화 글은 상자를 비켜 감긴다 (가려진 낱말이 없다), 상자는 대화 끝(anchor = "end")·처음("start"), 오른쪽·왼쪽. tmux 안에서는 자리 글자로
#     그린다 ([ui] images = "always"), never면 그리지 않고 자리만 둔다. porchr.sound.play는 PATH의 afplay(macOS)·paplay(Linux)를 뒤에서 부른다
#     (시험은 PATH 앞의 가짜 명령이 받은 인자를 적는다: 진짜 소리를 내지 않는다) ---
BOXP="$UI_ROOT/fixtures/plugins/imagebox"
SNDBIN="$TMP/sound-bin"; mkdir -p "$SNDBIN"; : > "$TMP/sound.log"
for p in afplay paplay aplay; do printf '#!/bin/sh\necho "%s $*" >> "%s"\n' "$p" "$TMP/sound.log" > "$SNDBIN/$p"; chmod +x "$SNDBIN/$p"; done
# 줄 번호: line_of는 1부터, 아래 칸 시험(box_cells·cells_of)은 0부터 센다. 대화 창은 화면 폭 100칸 전부 (블록 여백 2칸 뒤 글 98칸)
# 화면의 자리 글자 칸: "개수 bad=<상자 왼쪽 위에서 센 줄·칸과 결합 문자가 어긋난 칸> x=<첫>-<끝> y=<첫>-<끝>" (0부터, 끝 칸 포함)
box_cells() {
  "${TM[@]}" capture-pane -t ui -p 2>/dev/null | python3 -I -c 'import sys, unicodedata as u
D = [0x305, 0x30D, 0x30E, 0x310, 0x312, 0x33D, 0x33E, 0x33F, 0x346, 0x34A, 0x34B, 0x34C, 0x350, 0x351, 0x352, 0x357]
cells = []
for y, line in enumerate(sys.stdin.read().split("\n")):
    x, i = 0, 0
    while i < len(line):
        c = line[i]
        if ord(c) == 0x10EEEE:
            marks = []
            j = i + 1
            while j < len(line) and u.combining(line[j]):
                marks.append(ord(line[j])); j += 1
            r = D.index(marks[0]) if len(marks) > 0 and marks[0] in D else -1
            k = D.index(marks[1]) if len(marks) > 1 and marks[1] in D else -1
            cells.append((x, y, r, k)); x += 1; i = j
            continue
        if not u.combining(c):
            x += 2 if u.east_asian_width(c) in "WF" else 1
        i += 1
if not cells:
    print("0 bad=0 x=x-x y=x-x"); sys.exit()
x0 = min(c[0] for c in cells); y0 = min(c[1] for c in cells)
bad = sum(1 for (x, y, r, k) in cells if (r, k) != (y - y0, x - x0))
print(len(cells), "bad=%d" % bad, "x=%d-%d" % (x0, max(c[0] for c in cells)), "y=%d-%d" % (y0, max(c[1] for c in cells)))'
}
wait_box() { for _ in $(seq 1 50); do [ "$(box_cells)" = "$1" ] && return 0; sleep 0.1; done; return 1; }
# 보낸 낱말 w001~w120이 대화 창(턴 끝 줄까지)에 모두 한 번씩 보이나 (상자가 가린 글이 없다): "ok" 또는 빠지거나 겹친 낱말.
# 머리줄의 세션 이름(첫 질문 글)은 세지 않는다
words() {
  screen | python3 -I -c 'import sys, re
text = sys.stdin.read().split("Worked for")[0]
seen = re.findall(r"w\d{3}", text)
bad = [w for w in ("w%03d" % i for i in range(1, 121)) if seen.count(w) != 1]
print("ok" if not bad else "bad " + " ".join(bad[:8]))'
}
# 그 화면 줄(0부터)의 [a, b) 칸 글 (넓은 글자는 두 칸)
cells_of() {
  screen | python3 -I -c 'import sys, unicodedata as u
y, a, b = int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3])
lines = sys.stdin.read().split("\n")
out, x = "", 0
for c in (lines[y] if y < len(lines) else ""):
    if u.combining(c):
        continue
    if a <= x < b:
        out += c
    x += 2 if u.east_asian_width(c) in "WF" else 1
print(out)' "$@"
}
PROMPT="$(python3 -I -c 'print(" ".join("w%03d" % i for i in range(1, 121)))')"
printf "$KO"'[ui]\nimages = "always"\n' > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
BOXS="$("$BIN" new --cwd "$SANDBOX")"
PATH_KEEP="$PATH"; export PATH="$SNDBIN:$PATH"
ui "$BOXS" --plugin "'$NVIM'" --plugin "'$BOXP'"
export PATH="$PATH_KEEP"
wait_for "입력 · NORMAL" || fail "porchr-nvim (그림 상자)"
keys i; text "$PROMPT"; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다 (그림 상자)"
keys Escape; sleep 0.3
wait_box "40 bad=0 x=90-99 y=$(( $(line_of "$TE") - 4 ))-$(( $(line_of "$TE") - 1 ))" || fail "상자는 대화 끝 네 줄 오른쪽 끝 10칸 (자리 글자): $(box_cells), 턴 끝 줄 $(line_of "$TE")"
[ "$(words)" = "ok" ] || fail "가려진 낱말이 없다: $(words)"
pass "그림 상자: 대화 끝(anchor = end)의 오른쪽 10x4칸, 가려진 글이 없다"
keys C-b
wait_box "40 bad=0 x=90-99 y=$(( $(line_of "w001") - 1 ))-$(( $(line_of "w001") + 2 ))" || fail "anchor = start면 상자가 대화 첫 줄부터: $(box_cells), 첫 줄 $(line_of "w001")"
[ "$(words)" = "ok" ] || fail "상자 옆 사용자 글은 좁게 다시 감긴다 (가려진 낱말이 없다): $(words)"
Y0=$(( $(line_of "w001") - 1 ))
for dy in 0 1 2 3; do
  [ -z "$(cells_of $((Y0 + dy)) 89 90 | tr -d ' ')" ] || fail "상자 옆 줄은 상자 앞 한 칸을 비운다 ($((Y0 + dy))줄: '$(cells_of $((Y0 + dy)) 0 100)')"
done
[ -n "$(cells_of $((Y0 + 4)) 90 99 | tr -d ' ')" ] || fail "상자 아래 줄은 다시 넓게 감긴다: '$(cells_of $((Y0 + 4)) 0 100)'"
pass "그림 상자: 대화 처음(anchor = start), 상자 옆 줄은 좁게 다시 감긴다, 아래는 다시 넓게"
keys C-x
wait_box "40 bad=0 x=2-11 y=$(( $(line_of "w001") - 1 ))-$(( $(line_of "w001") + 2 ))" || fail "float = left면 상자가 블록 여백 뒤 왼쪽: $(box_cells)"
[ "$(words)" = "ok" ] || fail "왼쪽 상자 옆 글은 상자 뒤에서 시작한다 (가려진 낱말이 없다): $(words)"
[ -z "$(cells_of $(( $(line_of "w001") - 1 )) 12 13 | tr -d ' ')" ] || fail "왼쪽 상자 뒤 한 칸은 비운다: '$(cells_of $(( $(line_of "w001") - 1 )) 0 100)'"
pass "그림 상자: 왼쪽 (float = left), 글은 상자 뒤 한 칸 띄우고"
keys C-g; wait_for "소리 \(afplay\|paplay\|aplay\)" || fail "porchr.sound.play가 소리 명령을 띄운다 (알림)"
for _ in $(seq 1 30); do [ -s "$TMP/sound.log" ] && break; sleep 0.1; done
case "$(uname)" in
  Darwin) grep -c "^afplay -v 0.5 .*/imagebox/beep.wav$" "$TMP/sound.log" > /dev/null || fail "macOS는 afplay -v 0.5 <절대 경로>: $(cat "$TMP/sound.log")" ;;
  *) grep -c "^paplay --volume=32768 .*/imagebox/beep.wav$" "$TMP/sound.log" > /dev/null || fail "Linux는 paplay --volume=32768 <절대 경로>: $(cat "$TMP/sound.log")" ;;
esac
pass "소리: porchr.sound.play(소리, { volume = 0.5 })가 뒤에서 소리 명령을 부른다 (상대 경로는 플러그인 폴더에서)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\nimages = "never"\n' > "$PORCHR_CONFIG"
ui "$BOXS" --plugin "'$NVIM'" --plugin "'$BOXP'"
wait_for "$TE" || fail "다시 띄운 대화 (never)"
keys C-b; sleep 0.5
[ "$(box_cells)" = "0 bad=0 x=x-x y=x-x" ] || fail "never면 자리 글자가 없다: $(box_cells)"
[ "$(words)" = "ok" ] || fail "never여도 글은 상자 자리를 비켜 감긴다: $(words)"
Y0=$(( $(line_of "w001") - 1 ))
[ -z "$(cells_of "$Y0" 89 100 | tr -d ' ')" ] || fail "never면 상자 자리는 빈 칸: '$(cells_of "$Y0" 0 100)'"
pass "그림 상자: images = never면 그리지 않고 자리만 (글 배치는 같다)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 입력창 그림 (porchr#30): 그림 파일 경로를 붙여 넣으면(터미널에 파일을 끌어 놓아도 경로 붙여 넣기) 입력창에 [Image #N] 자리 글,
#     클립보드 그림은 porchr-nvim INSERT Alt+V·normal 조작(porchr-code keymap) Ctrl+V (macOS osascript, Linux wl-paste·xclip: 시험은 PATH 앞
#     가짜 명령이 정해 둔 답을 낸다). 보내면 코어가 그림을 세션 폴더 images/에 두고 claude에는 글 뒤 base64 그림 블록 (원본 in 줄), 대화 창은
#     사용자 글 밑에 그림마다 한 줄(`[Image #1] 16×16 png`)과 porchr-code transcript의 그림 상자 (tmux 안 자리 글자, 사용자 블록 오른쪽).
#     그림이 아닌 경로는 글로 붙고, 자리 글을 지운 그림은 보내지 않는다 ---
mkpng() {
  python3 -I - "$@" <<'PY'
import struct, sys, zlib
path, w, h, r, g, b = sys.argv[1], *map(int, sys.argv[2:7])
raw = b"".join(b"\x00" + bytes((r, g, b)) * w for _ in range(h))
def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
PY
}
IMGD="$TMP/img dir"; mkdir -p "$IMGD"
mkpng "$IMGD/red 1.png" 16 16 255 0 0
mkpng "$TMP/blue.png" 8 4 0 0 255
printf 'not an image\n' > "$TMP/notes.txt"
# 가짜 클립보드: osascript(macOS)는 받은 인자를 적고 clip.out을 그대로 낸다 (진짜는 그림이면 «data PNGf<16진수>», 파일이면 스크립트가 낸 "file:<경로>"),
# wl-paste·xclip(Linux)은 clip.png 바이트
CLIPBIN="$TMP/clip-bin"; mkdir -p "$CLIPBIN"; : > "$TMP/osascript.log"
printf '#!/bin/sh\necho "$*" >> "%s"\ncat "%s"\n' "$TMP/osascript.log" "$TMP/clip.out" > "$CLIPBIN/osascript"
for p in wl-paste xclip; do printf '#!/bin/sh\ncat "%s"\n' "$TMP/clip.png" > "$CLIPBIN/$p"; done
chmod +x "$CLIPBIN"/*
clip_png() { cp "$1" "$TMP/clip.png"; python3 -I -c 'import sys; print("«data PNGf" + open(sys.argv[1], "rb").read().hex().upper() + "»")' "$1" > "$TMP/clip.out"; }
clip_file() { : > "$TMP/clip.png"; printf 'file:%s\n' "$1" > "$TMP/clip.out"; }
clip_none() { : > "$TMP/clip.png"; : > "$TMP/clip.out"; }
# 화면의 자리 글자 칸: "개수 x=<첫>-<끝> y=<첫>-<끝>" (0부터)
img_cells() {
  "${TM[@]}" capture-pane -t ui -p 2>/dev/null | python3 -I -c 'import sys, unicodedata as u
xs, ys = [], []
for y, line in enumerate(sys.stdin.read().split("\n")):
    x = 0
    for c in line:
        if ord(c) == 0x10EEEE:
            xs.append(x); ys.append(y); x += 1
        elif not u.combining(c):
            x += 2 if u.east_asian_width(c) in "WF" else 1
print(len(xs), "x=%s-%s" % (min(xs, default="x"), max(xs, default="x")), "y=%s-%s" % (min(ys, default="x"), max(ys, default="x")))'
}
wait_img() { for _ in $(seq 1 50); do [ "$(img_cells)" = "$1" ] && return 0; sleep 0.1; done; return 1; }
# 세션의 원본에서 마지막 user 입력 줄의 내용: 글이면 "text <글>", 조각이면 "blocks <종류,…> | <글 조각> | <그림 base64가 그 파일과 같나: 파일 이름…>"
sent_blocks() {
  python3 -I - "$PORCHR_STATE_DIR/sessions/$1/raw.jsonl" "${@:2}" <<'PY'
import base64, json, sys
last = None
for line in open(sys.argv[1], encoding="utf-8"):
    r = json.loads(line)
    if r.get("dir") == "in" and r.get("msg", {}).get("type") == "user":
        last = r["msg"]["message"]["content"]
if isinstance(last, str):
    print("text", last); sys.exit()
files = [base64.b64encode(open(p, "rb").read()).decode() for p in sys.argv[2:]]
kinds = ",".join(b["type"] + ("/" + b["source"]["media_type"] if b["type"] == "image" else "") for b in last)
texts = " ".join(b["text"] for b in last if b["type"] == "text")
imgs = [b["source"]["data"] for b in last if b["type"] == "image"]
same = "same" if imgs == files else "differ"
print("blocks", kinds, "|", texts, "|", same)
PY
}
printf "$KO"'[ui]\nimages = "always"\n' > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
IMS="$("$BIN" new --cwd "$SANDBOX")"
# 세션을 바꿨다 돌아오는 데 쓰는 다른 세션 (만든 순서로 IMS 바로 뒤라 ]b)
IMO="$("$BIN" new --cwd "$SANDBOX")"
clip_png "$TMP/blue.png"
PATH_KEEP="$PATH"; export PATH="$CLIPBIN:$PATH"
ui "$IMS" --plugin "'$NVIM'"
export PATH="$PATH_KEEP"
wait_for "입력 · NORMAL" || fail "porchr-nvim (입력창 그림)"
keys i; text "무슨 색? "
# 끌어 놓기처럼 빈칸을 \로 막은 경로 (Ghostty가 끌어 놓은 파일을 이렇게 붙인다)
"${TM[@]}" set-buffer "$(printf '%s' "$IMGD/red 1.png" | sed 's/ /\\ /g')"; "${TM[@]}" paste-buffer -p -t ui
wait_for "무슨 색? \[Image #1\]" || fail "그림 파일 경로를 붙여 넣으면 [Image #1] 자리 글"
has "red 1.png" && fail "그림 경로 글은 입력창에 들어가지 않는다"
pass "입력창 그림: 그림 파일 경로(끌어 놓기 모양 \\ 막음)를 붙여 넣으면 [Image #1]"
text " 그리고 "; keys M-v
wait_for "\[Image #1\] 그리고 \[Image #2\]" || fail "INSERT Alt+V는 클립보드 그림을 [Image #2]로"
grep -c 'PNGf' "$TMP/osascript.log" > /dev/null || [ "$(uname)" != Darwin ] || fail "macOS는 osascript로 클립보드 그림(PNGf)을 읽는다: $(cat "$TMP/osascript.log")"
"${TM[@]}" set-buffer " $TMP/notes.txt"; "${TM[@]}" paste-buffer -p -t ui
wait_flat "\[Image #2\] $TMP/notes.txt" || fail "그림이 아닌 파일 경로는 글로 붙는다"
pass "입력창 그림: INSERT Alt+V 클립보드 그림 [Image #2], 그림이 아닌 경로는 글"
keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다 (입력창 그림)"
keys Escape; sleep 0.3
[ "$(sent_blocks "$IMS" "$IMGD/red 1.png" "$TMP/blue.png")" = "blocks text,image/image/png,image/image/png | 무슨 색? [Image #1] 그리고 [Image #2] $TMP/notes.txt | same" ] \
  || fail "claude에는 글 뒤 그림 블록 둘 (base64는 파일 그대로): $(sent_blocks "$IMS" "$IMGD/red 1.png" "$TMP/blue.png")"
cmp -s "$PORCHR_STATE_DIR/sessions/$IMS/images/1.png" "$IMGD/red 1.png" && cmp -s "$PORCHR_STATE_DIR/sessions/$IMS/images/2.png" "$TMP/blue.png" \
  || fail "코어가 그림을 세션 폴더 images/1.png·2.png에 그대로 둔다: $(ls "$PORCHR_STATE_DIR/sessions/$IMS/images" 2>&1)"
[ "$(grep -c '"isReplay":true' "$PORCHR_STATE_DIR/sessions/$IMS/events.jsonl" || true)" = 0 ] || fail "보낸 글의 되돌림은 대화에 새지 않는다"
pass "입력창 그림: 보내면 claude에 글 + base64 그림 블록, 세션 폴더 images/에 그대로"
has "\[Image #1\] 16×16 png" || fail "대화 창: 사용자 글 밑 그림 한 줄 [Image #1] 16×16 png"
has "\[Image #2\] 8×4 png" || fail "대화 창: [Image #2] 8×4 png"
UY=$(( $(line_of "❯ 무슨 색?") - 1 ))
# 그림 상자 (porchr-code transcript): 그 질문의 첫 그림 하나만 (porchr#35). 높이 4칸, 폭은 그림 비율대로 (칸 크기를 모르면 칸 높이 = 폭 두 배),
# 대화 창 폭의 1/3까지. 사용자 블록 첫 줄부터 오른쪽: 16×16 → 8x4칸
wait_img "32 x=92-99 y=$UY-$((UY + 3))" || fail "대화 창 그림 상자는 첫 그림 하나 (사용자 블록 첫 줄부터 오른쪽, 8x4칸): $(img_cells), 사용자 줄 $UY"
# 질문 블록이 상자 아래 끝까지 차지한다: 답(ok)은 상자 밑과 질문의 마지막 줄(그림 줄) 중 아래 것에서 한 줄 뒤
OKY=$(( $(line_of "^  ok *$") - 1 ))
ILY=$(( $(line_of "\[Image #2\] 8×4 png") - 1 ))
BOT=$(( ILY > UY + 3 ? ILY : UY + 3 ))
[ "$OKY" = $((BOT + 2)) ] || fail "답은 질문 그림 상자·질문 끝 밑 한 줄 뒤에서 (답 줄 $OKY, 사용자 줄 $UY, 그림 줄 $ILY)"
pass "입력창 그림: 대화 창은 그림마다 한 줄과 첫 그림 상자 (사용자 블록 오른쪽, 답은 상자 밑)"
# 세션을 바꿨다 돌아와도 그림을 그린다 (porchr-ui#20: 새 세션 상태가 그림 출력 상태를 넘겨받지 않으면 상자 자리만 남고 그림이 없다)
keys Space; text " "; text "${IMO:0:8}"; wait_for "❯ .*${IMO:0:8}" || fail "IMO 고르기"; keys Enter; wait_session "$IMO" || fail "세션 고르기 창으로 다른 세션 (입력창 그림)"
keys Space; text "bb"; wait_session "$IMS" || fail "Space bb로 그림 세션에 돌아온다"
# 머리줄이 먼저 바뀌고 대화는 다시 받은 이벤트로 그 뒤에 그린다: 그림 줄이 보인 뒤에 사용자 줄을 센다
wait_for "\[Image #2\] 8×4 png" || fail "돌아온 세션의 대화 (입력창 그림)"
UY=$(( $(line_of "❯ 무슨 색?") - 1 ))
wait_img "32 x=92-99 y=$UY-$((UY + 3))" || fail "세션을 바꿨다 돌아와도 첫 그림 상자: $(img_cells), 사용자 줄 $UY"
pass "입력창 그림: 세션을 바꿨다 돌아와도 그림 상자"
# 보낸 글 불러오기에 그림도 (porchr#33): Ctrl+P로 그림 든 질문을 불러오면 같은 번호로 그림이 붙고, 다시 보내면 같은 그림이 간다.
# 세션 폴더 images/를 지우면 불러올 때 알리고 자리 글만 남는다 (코어는 기록의 그림 조각을 그대로 준다)
keys i; keys C-p
wait_for "무슨 색? \[Image #1\] 그리고 \[Image #2\]" || fail "Ctrl+P 앞 보낸 글 (그림 든 질문)"
keys Enter
wait_count "$TE" 2 || fail "불러온 글을 다시 보낸 턴"
keys Escape; sleep 0.3
[ "$(sent_blocks "$IMS" "$IMGD/red 1.png" "$TMP/blue.png")" = "blocks text,image/image/png,image/image/png | 무슨 색? [Image #1] 그리고 [Image #2] $TMP/notes.txt | same" ] \
  || fail "불러온 글을 다시 보내면 같은 그림 둘 (base64는 처음 붙인 파일 그대로): $(sent_blocks "$IMS" "$IMGD/red 1.png" "$TMP/blue.png")"
pass "보낸 글 불러오기: 그림 든 질문을 Ctrl+P로 불러와 다시 보내면 같은 그림이 간다"
rm -rf "$PORCHR_STATE_DIR/sessions/$IMS/images"
keys i; keys C-p
wait_for "Image #1을(를) 다시 붙이지 못했다" || fail "그림 파일이 없으면 불러올 때 알린다"
has "무슨 색? \[Image #1\]" || fail "글(자리 글)은 그대로 불러온다"
pass "보낸 글 불러오기: 그림 파일이 없으면 알리고 글만"
keys Escape; keys Escape
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# normal 조작: Ctrl+V. 클립보드가 그림 파일이면 그 파일, 그림이 없으면 알림. 자리 글을 지우고 보내면 글만
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\nimages = "always"\n' > "$PORCHR_CONFIG"
IMN="$("$BIN" new --cwd "$SANDBOX")"
clip_file "$IMGD/red 1.png"
PATH_KEEP="$PATH"; export PATH="$CLIPBIN:$PATH"
ui "$IMN"
export PATH="$PATH_KEEP"
wait_for "┌ 입력 ─" || fail "normal 조작 (입력창 그림)"
keys C-v; wait_for "\[Image #1\]" || fail "normal 조작 Ctrl+V: 클립보드의 그림 파일을 [Image #1]로"
# Finder에서 여러 파일을 복사했으면 파일마다 (osascript가 줄마다 file:<경로>)
printf 'file:%s\nfile:%s\n' "$TMP/blue.png" "$IMGD/red 1.png" > "$TMP/clip.out"
keys C-v; wait_for "\[Image #1\]\[Image #2\] \[Image #3\]" || fail "여러 그림 파일은 파일마다 [Image #N]"
clip_none
keys C-v; wait_for "클립보드에 그림이 없다" || fail "클립보드에 그림이 없으면 알림"
has "\[Image #4\]" && fail "그림이 없으면 자리 글을 넣지 않는다"
keys C-u; text "글만 보낸다"; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다 (자리 글을 지운 질문)"
[ "$(sent_blocks "$IMN")" = "text 글만 보낸다" ] || fail "자리 글을 지운 그림은 보내지 않는다: $(sent_blocks "$IMN")"
[ -e "$PORCHR_STATE_DIR/sessions/$IMN/images" ] && fail "그림 없는 질문은 images/를 만들지 않는다"
pass "입력창 그림: normal 조작 Ctrl+V (클립보드의 그림 파일, 여러 파일은 파일마다), 그림이 없으면 알림, 자리 글을 지우면 글만"
keys C-c; keys C-c; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 질문 그림 갤러리 (porchr#35, 이어서): 그림이 여럿인 질문도 대화 창 상자는 첫 그림 하나, 질문 밑 그림 줄을 누르거나 그 줄에서 Enter면
#     porchr-code transcript의 갤러리 창(그 질문의 그림을 크게, 제목 `[Image #N] 크기 종류 · n/전체`)이 그 그림부터 뜬다 (상자를 누르면 첫 그림부터). 넘기기 ←/→ (porchr-nvim은
#     h/l도, 끝에서는 그대로), 닫기는 다른 떠 있는 창처럼 Esc·q. 질문 글 줄의 Enter는 열지 않는다. normal 조작은 대화 창에서 고른 질문 블록의
#     Enter가 첫 그림부터 (h/l은 넘기지 않는다). 그림을 그리지 않는 곳(images = never)이면 갤러리 대신 그림 파일 경로를 알린다 ---
mkpng "$TMP/green.png" 4 8 0 255 0
printf "$KO"'[ui]\nimages = "always"\n' > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
GAL="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$GAL" "세 그림" --image "$IMGD/red 1.png" --image "$TMP/blue.png" --image "$TMP/green.png" --wait > /dev/null
# 화면 글 $1(그대로 맞대기)이 처음 보이는 칸 GX GY (SGR 1006: 1부터, 넓은 글자는 두 칸), 왼쪽 단추 누르고 떼기
g_at() {
  local row
  row="$(screen | grep -nF -- "$1" | head -1 | cut -d: -f1)"
  [ -n "$row" ] || fail "누를 글이 없다: $1"
  GY="$row"
  GX="$(screen | sed -n "${row}p" | python3 -I -c 'import sys, unicodedata
l = sys.stdin.read(); i = l.index(sys.argv[1])
print(1 + sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in l[:i]))' "$1")"
}
g_click() { keys -l $'\e[<0;'"$1;$2M"; keys -l $'\e[<0;'"$1;$2m"; }
# 갤러리가 닫힐 때까지 (제목의 `· n/3`이 없어질 때까지)
g_closed() { for _ in $(seq 1 50); do has "· [0-9]/3 " || return 0; sleep 0.1; done; return 1; }
g_cells() { set -- $(img_cells); echo "$1"; }
ui "$GAL" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (갤러리)"
wait_for "\[Image #3\] 4×8 png" || fail "질문 밑 그림 줄 셋"
UY=$(( $(line_of "❯ 세 그림") - 1 ))
wait_img "32 x=92-99 y=$UY-$((UY + 3))" || fail "그림이 셋이어도 대화 창 상자는 첫 그림 하나 (8x4칸): $(img_cells), 사용자 줄 $UY"
pass "갤러리: 그림이 여럿인 질문도 대화 창 상자는 첫 그림 하나"
# 대화 창의 그림 상자(위 8x4칸, img_cells는 0부터라 SGR은 +1)를 눌러도 그 질문의 첫 그림부터
g_click 97 $((UY + 2))
wait_for "\[Image #1\] 16×16 png · 1/3 " || fail "대화 창 그림 상자를 누르면 갤러리가 첫 그림부터"
keys Escape; g_closed || fail "Esc로 갤러리를 닫는다 (상자)"
pass "갤러리: 대화 창 그림 상자를 눌러도 첫 그림부터"
g_at "[Image #2] 8×4 png"; g_click "$GX" "$GY"
wait_for "\[Image #2\] 8×4 png · 2/3 " || fail "그림 줄을 누르면 갤러리가 그 그림부터 (제목 [Image #2] 8×4 png · 2/3)"
for _ in $(seq 1 50); do [ "$(g_cells)" -gt 200 ] && break; sleep 0.1; done
[ "$(g_cells)" -gt 200 ] || fail "갤러리 창 안에 그림을 크게 그린다 (자리 글자 칸 $(img_cells))"
ONE="$(img_cells)"
text "l"; wait_for "\[Image #3\] 4×8 png · 3/3 " || fail "l은 다음 그림"
for _ in $(seq 1 50); do [ "$(img_cells)" != "$ONE" ] && break; sleep 0.1; done
[ "$(img_cells)" != "$ONE" ] || fail "넘기면 그 그림을 그린다 (자리 글자 칸이 그대로: $ONE)"
# 끝에서 넘기면 그대로: 뒤이은 반대 키가 이웃 그림으로 가는지로 본다 (돌아 첫·끝 그림으로 갔으면 거기서 머문다)
text "l"; keys Left; wait_for "\[Image #2\] 8×4 png · 2/3 " || fail "마지막 그림에서 l은 그대로, ←는 앞 그림"
text "h"; wait_for "\[Image #1\] 16×16 png · 1/3 " || fail "h는 앞 그림"
text "h"; keys Right; wait_for "\[Image #2\] 8×4 png · 2/3 " || fail "첫 그림에서 h는 그대로, →는 다음 그림"
pass "갤러리: 그림 줄을 누르면 그 그림부터 크게, ←/→·h/l로 넘긴다 (끝에서는 그대로)"
keys Escape; g_closed || fail "Esc로 갤러리를 닫는다"
# 닫으면 대화 창으로 돌아오고 글자 커서는 누른 그림 줄에 있다: j로 다음 그림 줄, Enter면 그 그림부터
text "j"; keys Enter
wait_for "\[Image #3\] 4×8 png · 3/3 " || fail "그림 줄에서 Enter면 갤러리가 그 그림부터"
text "q"; g_closed || fail "q로 갤러리를 닫는다"
text "kkk"; keys Enter; sleep 0.4
has "· [0-9]/3 " && fail "질문 글 줄의 Enter는 갤러리를 열지 않는다"
# 늦게 뜬 갤러리도 잡게: 이어서 jjj Enter면 셋째 그림부터 (앞 Enter가 갤러리를 열었으면 jjj·Enter는 그 창이 먹는다)
text "jjj"; keys Enter
wait_for "\[Image #3\] 4×8 png · 3/3 " || fail "질문 글 줄의 Enter는 갤러리를 열지 않는다 (뒤이은 jjj Enter가 셋째 그림을 열지 못했다)"
text "q"; g_closed || fail "q로 갤러리를 닫는다 (둘째)"
g_at "❯ 세 그림"; g_click "$GX" "$GY"; sleep 0.4
has "· [0-9]/3 " && fail "질문 글 줄을 눌러도 갤러리를 열지 않는다"
text "jj"; keys Enter
wait_for "\[Image #2\] 8×4 png · 2/3 " || fail "질문 글 줄을 눌러도 갤러리를 열지 않는다 (뒤이은 jj Enter가 둘째 그림을 열지 못했다)"
text "q"; g_closed || fail "q로 갤러리를 닫는다 (셋째)"
pass "갤러리: 그림 줄에서 Enter면 그 그림부터, Esc·q로 닫는다, 질문 글 줄은 열지 않는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\nimages = "never"\n' > "$PORCHR_CONFIG"
ui "$GAL" --plugin "'$NVIM'"
wait_for "\[Image #3\] 4×8 png" || fail "그림 줄 (images = never)"
g_at "[Image #1] 16×16 png"; g_click "$GX" "$GY"
# porchr-code가 그 질문의 그림 경로를 모두 알린다: 같은 폴더(세션 폴더 images/)면 폴더 한 번과 파일 이름 (엔진 대신 알림은 누른 그림 하나: `[Image #1] 경로`)
wait_for "그림 파일:" || fail "그림을 그리지 않는 곳이면 갤러리 대신 그림 파일 경로를 알린다"
has "· [0-9]/3 " && fail "그림을 그리지 않는 곳이면 갤러리를 열지 않는다"
# 글 전부는 지난 알림에서 본다 (알림 창은 긴 경로를 자른다. 그 창이 지난 알림을 가리지 않게 사라진 뒤에)
wait_for_gone "그림 파일:" || fail "알림 창은 잠시 뒤 사라진다 (갤러리)"
keys Escape; keys Space; text "n"; wait_for "지난 알림 (" || fail "Space n 지난 알림 (갤러리)"
wait_flat "/images/" && has_flat "\[Image #1\] 1.png · \[Image #2\] 2.png · \[Image #3\] 3.png" || fail "그 질문의 그림 경로 모두 (폴더 images/와 파일 이름 셋)"
keys Escape; wait_for_gone "지난 알림 (" || fail "Esc로 지난 알림 닫기"
pass "갤러리: 그림을 그리지 않는 곳(images = never)이면 갤러리 대신 그림 파일 경로를 알린다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\nimages = "always"\n' > "$PORCHR_CONFIG"
ui "$GAL"
wait_for "┌ 입력 ─" || fail "normal 조작 (갤러리)"
wait_for "\[Image #3\] 4×8 png" || fail "그림 줄 (normal 조작)"
keys C-o; text "g"; keys Enter
wait_for "\[Image #1\] 16×16 png · 1/3 " || fail "normal 조작: 대화 창에서 고른 질문 블록의 Enter면 갤러리가 첫 그림부터"
keys Right; wait_for "\[Image #2\] 8×4 png · 2/3 " || fail "normal 조작: →는 다음 그림"
# l이 넘겼으면 뒤이은 ←는 둘째로 간다 (첫 그림이 다시 보이지 않는다)
text "l"; keys Left; wait_for "\[Image #1\] 16×16 png · 1/3 " || fail "normal 조작에서 l은 넘기지 않는다, ←는 앞 그림"
keys Escape; g_closed || fail "normal 조작: Esc로 갤러리를 닫는다"
pass "갤러리: normal 조작은 고른 질문 블록의 Enter가 첫 그림부터, ←/→로 넘기고 Esc로 닫는다"
# 갤러리를 닫으면 대화 창: Esc로 입력창에 가서 Ctrl+C 두 번
keys Escape; keys C-c; keys C-c; wait_for "\[ui 끝남\]" || fail "normal 조작 나가기 (갤러리)"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 마우스 (porchr-ui#11): 클릭 한 번은 그 자리로 커서(대화 창·입력창), 끌어 고르기는 누른 창 안에서만 (porchr-nvim은 VISUAL로 남고 y로 복사,
#     normal 조작은 놓을 때 복사하고 알림), 두 번은 낱말·세 번은 줄, 바퀴는 마우스 밑 창으로 포커스가 옮고 세 줄씩 굴린다(normal 조작의 블록 단위
#     대화 창도), 떠 있는 고르기 창 밖을 누르면 닫힌다, 플러그인 창의 on_click은 단추·누른 수·끌기·떼기를(오른쪽도), 엔진 창의 on_click은 엔진이
#     쓰지 않는 단추를 (오른쪽·가운데는 넘기기만: 포커스 그대로), 트리 줄을 두 번 누르면 그 세션을 연다 (시험 플러그인 fixtures/plugins/mouse가 받은 것을 화면에 적는다) ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/markdown.jsonl" PORCHR_FAKE_DELAY=0.002
MS2="$("$BIN" new --cwd "$SANDBOX")"
MSE="$("$BIN" new --cwd "$SANDBOX")"
MPLUG="$UI_ROOT/fixtures/plugins/mouse"
ui "$MSE" --plugin "'$NVIM'" --plugin "'$MPLUG'"
wait_for "focus=input mode=normal" || fail "시험 플러그인 mouse의 창"
text "iMarkdown으로만 답해."; keys Enter
wait_for "$TE" || fail "턴이 끝나야 한다 (마우스)"
keys Escape; sleep 0.3
at "마크다운 렌더링"; click "$MX" "$MY"
wait_for "focus=transcript mode=normal" || fail "대화 창을 누르면 그 창으로 (모드 그대로)"
[ "$(cur_x)" = $((MX - 1)) ] && [ "$(cur_y)" = $((MY - 1)) ] || fail "누른 글자에 글자 커서 (누른 칸 $MX,$MY 커서 $(cur_x),$(cur_y))"
# 끌어 고르기: 누른 글자부터 뗀 글자까지 VISUAL로 남는다. y로 복사해 입력창에 P로 붙여 본다
at "이 문서는"; X0=$MX; Y0=$MY
at "마크다운 렌더링" 3
m_send 0 "$X0" "$Y0" M; m_send 32 $((X0 + 4)) "$Y0" M; m_send 32 "$MX" "$MY" M; m_send 0 "$MX" "$MY" m
wait_for "입력 · VISUAL" || fail "끌어 고르면 VISUAL로 남는다"
text "y"; wait_for "입력 · NORMAL" || fail "y로 복사하면 NORMAL"
at "┌ 입력"; click $((MX + 2)) $((MY + 1))
wait_for "focus=input mode=normal" || fail "입력창을 누르면 입력창으로"
text "P"; wait_for "│이 문서는 마크다운 *│" || fail "끌어 고른 글(누른 글자부터 뗀 글자까지)을 y로 복사"
pass "마우스: 대화 창 클릭은 그 글자로 글자 커서, 끌어 고르면 VISUAL로 남고 y로 복사"
text "ggdG"; text "ihello world"; keys Escape; sleep 0.3
at "hello world" 6; click "$MX" "$MY"
text "x"; wait_for "│hello orld *│" || fail "입력창을 누르면 그 글자로 커서 (x가 w를 지운다)"
sleep 0.6
at "hello orld" 1; click "$MX" "$MY"; click "$MX" "$MY"
wait_for "입력 · VISUAL" || fail "두 번 누르면 낱말을 고른다 (VISUAL)"
text "d"; wait_for "│ orld *│" || fail "두 번 누른 낱말 hello를 d로 지운다"
sleep 0.6
at " orld" 2; click "$MX" "$MY"; click "$MX" "$MY"; click "$MX" "$MY"
wait_for "입력 · V-LINE" || fail "세 번 누르면 줄을 고른다 (V-LINE)"
keys Escape; wait_for "입력 · NORMAL" || fail "V-LINE에서 Esc"
pass "마우스: 입력창 클릭은 그 글자로 커서, 두 번은 낱말(VISUAL), 세 번은 줄(V-LINE)"
# 바퀴: 마우스 밑 창으로 포커스가 옮고 한 칸에 세 줄 (낮은 창, 대화 창 맨 위에서)
"${TM[@]}" resize-window -t ui -x 100 -y 20 >/dev/null 2>&1; sleep 0.4
keys C-k; text "gg"; sleep 0.3; keys C-j
wait_for "focus=input" || fail "입력창으로 (바퀴 앞)"
at "이 문서는"; Y0=$MY
m_send 65 10 3 M
wait_for "focus=transcript" || fail "바퀴를 굴리면 마우스 밑 창으로 포커스가 옮는다"
for _ in $(seq 1 30); do at "이 문서는"; [ "$MY" = $((Y0 - 3)) ] && break; sleep 0.1; done
[ "$MY" = $((Y0 - 3)) ] || fail "바퀴 한 칸에 세 줄 (이 문서는 줄 $Y0 → $MY)"
m_send 64 10 3 M
for _ in $(seq 1 30); do at "이 문서는"; [ "$MY" = "$Y0" ] && break; sleep 0.1; done
[ "$MY" = "$Y0" ] || fail "바퀴 위로 세 줄 (이 문서는 줄 $MY, 처음 $Y0)"
pass "마우스: 바퀴는 마우스 밑 창으로 포커스가 옮고 한 칸에 세 줄"
"${TM[@]}" resize-window -t ui -x 100 -y 36 >/dev/null 2>&1; sleep 0.4
# 플러그인 창의 on_click: 오른쪽 단추, 두 번 누르기(누른 수), 끌기·떼기. 엔진 창(대화 창)의 on_click은 엔진이 쓰지 않는 단추만
at "item two"; m_send 2 "$MX" "$MY" M; m_send 2 "$MX" "$MY" m
wait_for "ev=right/press/1@1" || fail "플러그인 창 on_click: 오른쪽 단추 (줄은 0부터)"
has "focus=transcript" || fail "오른쪽 단추는 넘기기만 (포커스 그대로)"
at "item three"; click "$MX" "$MY"; click "$MX" "$MY"
wait_for "ev=left/press/2@2 up=release@2" || fail "플러그인 창 on_click: 두 번 누르기는 clicks = 2, 떼기도"
has "focus=mlist" || fail "포커스를 받는 플러그인 창을 누르면 그 창으로"
m_send 1 10 5 M; m_send 1 10 5 m
wait_for "tev=middle@" || fail "대화 창의 on_click: 가운데 단추는 플러그인에"
has "focus=mlist" || fail "가운데 단추는 넘기기만 (포커스 그대로)"
pass "마우스: 플러그인 창 on_click은 단추·누른 수·떼기, 엔진 창 on_click은 엔진이 쓰지 않는 단추"
# 떠 있는 고르기 창 밖을 누르면 닫히고 누른 창으로
keys Space; text " "; wait_for "세션 고르기 (" || fail "Space Space 세션 고르기 창 (마우스)"
click 5 3
for _ in $(seq 1 30); do has "세션 고르기 (" || break; sleep 0.1; done
has "세션 고르기 (" && fail "고르기 창 밖을 누르면 닫힌다"
wait_for "focus=transcript" || fail "고르기 창 밖을 누르면 누른 창으로"
# 트리 줄: 한 번은 그 줄로 커서, 두 번은 열기 (Enter와 같다)
keys Space; text "e"; wait_for "┌ 세션 [0-9]*개" || fail "Space e 트리 (마우스)"
at "${MS2:0:8}"; click "$MX" "$MY"; sleep 0.6
on_header "$MSE" || fail "트리 줄을 한 번 누르면 커서만 (세션은 그대로)"
click "$MX" "$MY"; click "$MX" "$MY"
wait_session "$MS2" || fail "트리 줄을 두 번 누르면 그 세션을 연다"
pass "마우스: 고르기 창 밖을 누르면 닫힌다, 트리 줄 두 번은 열기"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# normal 조작: 끌어 고른 글은 놓을 때 복사하고 알린다 (고르기는 남지 않는다), 대화 창 클릭은 그 블록, 블록 단위 대화 창도 바퀴는 세 줄
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
ui "$MSE" --plugin "'$MPLUG'"
wait_for "focus=input mode=chat" || fail "normal 조작 (마우스)"
wait_for "이 문서는" || fail "앞 대화 (normal 조작)"
at "이 문서는"; X0=$MX; Y0=$MY
at "마크다운 렌더링" 3
m_send 0 "$X0" "$Y0" M; m_send 32 "$MX" "$MY" M; m_send 0 "$MX" "$MY" m
wait_for "고른 글을 복사했다 (10자)" || fail "normal 조작: 끌어 고른 글은 놓을 때 복사하고 알린다"
has "focus=transcript mode=chat" || fail "normal 조작: 모드는 그대로, 누른 창으로 포커스"
wait_for "▌ 이 문서는" || fail "normal 조작: 대화 창을 누르면 그 블록을 고른다"
"${TM[@]}" resize-window -t ui -x 100 -y 20 >/dev/null 2>&1; sleep 0.4
text "g"; sleep 0.3; keys C-o; wait_for "focus=input" || fail "입력창으로 (normal 조작 바퀴 앞)"
at "이 문서는"; Y0=$MY
m_send 65 10 3 M
wait_for "focus=transcript" || fail "normal 조작: 바퀴로 포커스"
for _ in $(seq 1 30); do at "이 문서는"; [ "$MY" = $((Y0 - 3)) ] && break; sleep 0.1; done
[ "$MY" = $((Y0 - 3)) ] || fail "normal 조작: 블록 단위 대화 창도 바퀴 한 칸에 세 줄 (이 문서는 줄 $Y0 → $MY)"
pass "마우스 (normal 조작): 끌어 고른 글은 놓을 때 복사·알림, 클릭은 그 블록, 바퀴는 세 줄"
# 대화 창의 Ctrl+C는 입력창으로, 입력창을 비우고 Ctrl+C 두 번
keys C-c; wait_for "focus=input" || fail "Ctrl+C로 입력창 (마우스)"
keys C-l; keys C-c; keys C-c; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- tmux 안 글 아래 그림 (porchr-ui#21): 시험 플러그인(fixtures/plugins/imagebg)이 떠 있는 창 글 아래(z = -1)에 그림을 놓는다. tmux 안에서는
#     화면의 빈 칸 하나에 닻(1x1 투명 그림의 자리 글자: 줄·칸 0, 글자색 = 닻 번호)을 쓰고, 그림은 바깥 터미널에서 닻의 상대 놓기로 그린다 (시험
#     tmux에는 바깥 터미널이 없어 화면의 닻과 창 글만 본다). 창 글은 그대로, 닻은 오른쪽 아래부터 고른 빈 칸, 떠 있는 창의 글이 닻 칸을 덮으면
#     다른 빈 칸으로 옮는다, 그림을 치우면 닻도 없다, images = "never"면 그리지 않는다. 닻은 상대 놓기를 보낸 뒤에만 쓰니(못 보내는 동안 옮은
#     닻은 바깥 터미널이 옛 거리로 그린다) porchr-ui를 띄운 뒤 시험 서버에 allow-passthrough all (붙은 클라이언트가 없어도 보낼 수 있다고 본다.
#     ui가 하나뿐인 세션을 지우면 서버가 내려가 기본값으로 다시 뜨니 띄운 뒤에 켠다: porchr-ui는 못 보내면 1초 뒤 다시 본다) ---
BGP="$UI_ROOT/fixtures/plugins/imagebg"
# 화면의 자리 글자 칸: "<개수> rc=<줄>,<칸> at=<x>,<y>" (마지막 칸의 줄·칸 결합 문자 번호와 화면 자리, 0부터)
anchor_cells() {
  "${TM[@]}" capture-pane -t ui -p 2>/dev/null | python3 -I -c 'import sys, unicodedata as u
D = [0x305, 0x30D, 0x30E, 0x310, 0x312, 0x33D, 0x33E, 0x33F, 0x346, 0x34A, 0x34B, 0x34C, 0x350, 0x351, 0x352, 0x357]
n = 0; last = ("x", "x", "x", "x")
for y, line in enumerate(sys.stdin.read().split("\n")):
    x, i = 0, 0
    while i < len(line):
        c = line[i]
        if ord(c) == 0x10EEEE:
            marks = []
            j = i + 1
            while j < len(line) and u.combining(line[j]):
                marks.append(ord(line[j])); j += 1
            r = D.index(marks[0]) if len(marks) > 0 and marks[0] in D else -1
            k = D.index(marks[1]) if len(marks) > 1 and marks[1] in D else -1
            n += 1; last = (r, k, x, y)
            x += 1; i = j
            continue
        if not u.combining(c):
            x += 2 if u.east_asian_width(c) in "WF" else 1
        i += 1
print(n, "rc=%s,%s" % last[:2], "at=%s,%s" % last[2:])'
}
wait_anchor() { for _ in $(seq 1 50); do [[ "$(anchor_cells)" == "$1"* ]] && return 0; sleep 0.1; done; return 1; }
anchor_at() { AX=""; AY=""; IFS=, read -r AX AY <<<"$(anchor_cells | sed 's/.* at=//')"; }
printf "$KO"'[ui]\nimages = "always"\n' > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
BGS="$("$BIN" new --cwd "$SANDBOX")"
ui "$BGS" --plugin "'$NVIM'" --plugin "'$BGP'"
"${TM[@]}" set -g allow-passthrough all
wait_for "입력 · NORMAL" || fail "porchr-nvim (글 아래 그림)"
wait_for "배경 tmux under=true" || fail "tmux 안(images = always)에서도 글 아래 그림을 그린다 (support().under_text)"
wait_anchor "1 rc=0,0 " || fail "닻 하나: 줄·칸 결합 문자가 0,0인 자리 글자 한 칸: $(anchor_cells)"
has "│배경 위 글 하나" && has "│배경 위 글 둘" || fail "글 아래 그림이 놓인 창의 글은 그대로"
[ "$("${TM[@]}" capture-pane -t ui -p -e | grep -c "$(printf '\033')\[[0-9;]*38;5;[0-9]*m$(printf '\364\216\273\256')")" -gt 0 ] || fail "닻의 글자색은 256색 번호 (닻 번호)"
anchor_at
[ "$AX" -ge 66 ] && [ "$AY" -ge 28 ] || fail "닻은 오른쪽 아래부터 고른 빈 칸 (at=$AX,$AY)"
pass "tmux 안 글 아래 그림: 빈 칸 하나에 닻(자리 글자 줄·칸 0, 256색 글자색), 창 글은 그대로"
keys C-x; wait_for "구석####" || fail "Ctrl+X로 오른쪽 아래 구석을 글로 채워 덮는 창"
for _ in $(seq 1 50); do anchor_at; { [ "$AX" -lt 66 ] || [ "$AY" -lt 28 ]; } && break; sleep 0.1; done
wait_anchor "1 rc=0,0 " || fail "덮여도 닻은 하나: $(anchor_cells)"
{ [ "$AX" -lt 66 ] || [ "$AY" -lt 28 ]; } || fail "떠 있는 창의 글이 닻 칸을 덮으면 닻이 덮이지 않은 빈 칸으로 옮는다 (at=$AX,$AY)"
keys C-x; sleep 0.3
wait_anchor "1 rc=0,0 " || fail "덮개를 닫아도 닻은 하나: $(anchor_cells)"
pass "tmux 안 글 아래 그림: 떠 있는 창의 글이 닻 칸을 덮으면 닻이 다른 빈 칸으로"
keys C-b; wait_anchor "0 " || fail "porchr.image.remove로 치우면 닻도 없다: $(anchor_cells)"
has "│배경 위 글 하나" || fail "그림을 치워도 창 글은 그대로"
keys C-b; wait_anchor "1 rc=0,0 " || fail "다시 놓으면 닻이 다시: $(anchor_cells)"
pass "tmux 안 글 아래 그림: 치우면 닻도 없다, 다시 놓기"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO"'[ui]\nimages = "never"\n' > "$PORCHR_CONFIG"
ui "$BGS" --plugin "'$NVIM'" --plugin "'$BGP'"
wait_for "배경 none under=false" || fail "images = never면 글 아래 그림도 그리지 않는다"
sleep 0.3
wait_anchor "0 " || fail "못 그리면 닻이 없다: $(anchor_cells)"
has "│배경 위 글 하나" || fail "못 그려도 창 글은 그대로"
pass "tmux 안 글 아래 그림: images = never면 그리지 않는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"${TM[@]}" set -gu allow-passthrough
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 화면 배경 (porchr#36, 이어서: 닻 읽기는 앞 장면 것): 시험 플러그인(fixtures/plugins/screenbg)이 porchr.image.background("screen", 그림)으로 화면 배경을 놓는다.
#     화면 배경은 글 아래 그림이라 tmux 안에서는 빈 칸 하나의 닻에서 상대 놓기로 그린다 (시험 tmux에는 바깥 터미널이 없어 닻과 창 글만 본다:
#     어느 칸을 덮나는 단위 시험이 본다). 창 글은 그대로, 치우면(nil) 닻도 없다. 설정 파일 [ui.background]가 플러그인을 이긴다
#     (screen = "none"이면 플러그인이 놓아도 없다), 설정만으로도 놓인다, 모르는 값은 알리고 그 키만 뺀다. ui가 하나뿐인 세션을 지우면 시험
#     tmux 서버가 내려가 기본값으로 다시 뜨니 allow-passthrough는 띄울 때마다 켠다 ---
SBP="$UI_ROOT/fixtures/plugins/screenbg"
printf "$KO"'[ui]\nimages = "always"\n' > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SBS="$("$BIN" new --cwd "$SANDBOX")"
ui "$SBS" --plugin "'$NVIM'" --plugin "'$SBP'"
"${TM[@]}" set -g allow-passthrough all
wait_for "입력 · NORMAL" || fail "porchr-nvim (화면 배경)"
wait_for "화면 배경 tmux under=true" || fail "시험 플러그인이 화면 배경을 놓고 창 제목에 그리는 길을 보인다"
wait_anchor "1 rc=0,0 " || fail "화면 배경도 닻 하나에서: $(anchor_cells)"
has "│화면 배경 위 창" || fail "떠 있는 창 글은 그대로"
pass "화면 배경: 플러그인이 놓은 화면 배경은 tmux 안에서 닻 하나 (창 글은 그대로)"
keys C-b; wait_anchor "0 " || fail "porchr.image.background(\"screen\", nil)로 치우면 닻도 없다: $(anchor_cells)"
keys C-b; wait_anchor "1 rc=0,0 " || fail "다시 놓으면 닻이 다시: $(anchor_cells)"
pass "화면 배경: 치우면(nil) 없다, 다시 놓기"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# 설정 파일이 플러그인을 이긴다: screen = "none"
printf "$KO"'[ui]\nimages = "always"\n[ui.background]\nscreen = "none"\n' > "$PORCHR_CONFIG"
ui "$SBS" --plugin "'$NVIM'" --plugin "'$SBP'"
"${TM[@]}" set -g allow-passthrough all
wait_for "화면 배경 tmux under=true" || fail "시험 플러그인 (설정 screen = none)"
sleep 0.5
wait_anchor "0 " || fail "설정 [ui.background] screen = \"none\"이면 플러그인이 놓아도 화면 배경이 없다: $(anchor_cells)"
pass "화면 배경: 설정 파일 [ui.background] screen = \"none\"이 플러그인을 이긴다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# 설정만으로: 플러그인 없이 그림 경로 (~/는 HOME), 모르는 값은 알리고 그 키만 뺀다
mkdir -p "$HOME/pics"; cp "$SBP/pic.png" "$HOME/pics/bg.png"
printf "$KO"'[ui]\nimages = "always"\n[ui.background]\nscreen = "~/pics/bg.png"\ntree = 3\n' > "$PORCHR_CONFIG"
ui "$SBS" --plugin "'$NVIM'"
"${TM[@]}" set -g allow-passthrough all
wait_for "입력 · NORMAL" || fail "porchr-nvim (설정만으로 화면 배경)"
wait_anchor "1 rc=0,0 " || fail "설정 [ui.background] screen = 그림 경로면 플러그인 없이도 화면 배경: $(anchor_cells)"
wait_for "ui.background.*tree" || fail "모르는 값(tree = 3)은 알린다"
pass "화면 배경: 설정 파일만으로도 놓인다 (~/ 경로), 모르는 값은 알리고 그 키만 뺀다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
"${TM[@]}" set -gu allow-passthrough
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- Cmd+V 붙여넣기 이벤트 (porchr-ui#22, kitty clipboard protocol OSC 5522): 바깥 터미널(Ghostty 1.4.0)은 mode 5522가 켜져 있으면
#     Cmd+V 때 글 대신 클립보드의 MIME 목록과 일회 암호를 보내고, porchr-ui가 그 암호로 읽기를 보내면 그 형식의 바이트를 4096바이트
#     조각(base64)으로 보낸다. 시험 tmux에는 바깥 터미널이 없어 터미널이 보낼 바이트를 send-keys -H로 패인에 넣는다 (진짜 tmux 안에서도
#     tmux가 바깥 터미널의 이 바이트를 키로 읽어 패인에 키로 다시 보낸다: M-] 5 5 2 2 …). 읽기 요청은 키 기록(PORCHR_UI_KEYLOG)으로 본다.
#     그림만 있으면(화면 갈무리) [Image #N], 글이면 글 그대로, 복사한 파일(text/uri-list)이면 파일마다 [Image #N], 그림 파일이 아니면 글
#     (text/plain: 셸 이스케이프한 경로), 입력창이 아닌 곳의 그림은 읽지 않고 알린다 ---
CVD="$TMP/cmdv dir"; mkdir -p "$CVD"
python3 -I - "$CVD" <<'PY'
import struct, sys, zlib
def png(path, w, h, rgb):
    raw = b"".join(b"\x00" + bytes(rgb) * w for _ in range(h))
    def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
png(sys.argv[1] + "/shot.png", 12, 6, (0, 160, 0))
png(sys.argv[1] + "/red 1.png", 16, 16, (255, 0, 0))
png(sys.argv[1] + "/blue.png", 8, 4, (0, 0, 255))
open(sys.argv[1] + "/notes.txt", "w").write("x\n")
PY
# 터미널이 보낼 바이트(16진수, send-keys -H 인자): `event <암호> <MIME>…` = 붙여넣기 이벤트 (OK·목록·DONE),
# `read <id> <MIME>=<file:경로|text:글>…` = 읽기 답 (OK, MIME마다 4096바이트 조각, DONE). Ghostty 1.4.0의 모양 그대로 (조각마다 따로 base64)
cat > "$TMP/osc5522.py" <<'PY'
import base64, sys
b64 = lambda b: base64.b64encode(b).decode()
pk = lambda meta, payload=None: "\x1b]5522;" + meta + ("" if payload is None else ";" + payload) + "\x1b\\"
kind, key, rest = sys.argv[1], sys.argv[2], sys.argv[3:]
if kind == "event":
    pw = ":pw=" + b64(key.encode())
    out = pk("type=read:status=OK" + pw) + pk("type=read:status=DATA:mime=" + b64(b".") + pw, b64((" ".join(rest) + "\n").encode())) + pk("type=read:status=DONE" + pw)
else:
    out = pk("type=read:status=OK:id=" + key)
    for item in rest:
        mime, val = item.split("=", 1)
        data = open(val[5:], "rb").read() if val.startswith("file:") else val[5:].encode()
        for i in range(0, len(data), 4096):
            out += pk("type=read:status=DATA:id=" + key + ":mime=" + b64(mime.encode()), b64(data[i:i + 4096]))
    out += pk("type=read:status=DONE:id=" + key)
print(" ".join("%02x" % ord(c) for c in out))
PY
term_send() { "${TM[@]}" send-keys -t ui -H $(python3 -I "$TMP/osc5522.py" "$@"); }
CVLOG="$TMP/cmdv-keys.log"; : > "$CVLOG"
wait_log() { for _ in $(seq 1 50); do grep -q -- "$1" "$CVLOG" && return 0; sleep 0.1; done; return 1; }
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
CVS="$("$BIN" new --cwd "$SANDBOX")"
UI_ENV="PORCHR_UI_KEYLOG='$CVLOG'"
ui "$CVS" --plugin "'$NVIM'"
UI_ENV=""
wait_for "입력 · NORMAL" || fail "porchr-nvim (Cmd+V 붙여넣기 이벤트)"
keys i; text "보기: "
term_send event pw-one image/png image/tiff
wait_log "paste-event mimes=image/png,image/tiff" || fail "붙여넣기 이벤트의 MIME 목록을 받는다: $(cat "$CVLOG" | grep -v Key | tail -3)"
wait_log "clip-read id=porchr1 mimes=image/png" || fail "그림만 있으면 image/png를 읽는다 (tiff보다 png): $(grep clip "$CVLOG")"
has "5522" && fail "붙여넣기 이벤트 바이트는 입력창에 글자로 들어가지 않는다"
term_send read porchr1 "image/png=file:$CVD/shot.png"
wait_for "보기: \[Image #1\]" || fail "읽은 그림은 [Image #1]"
grep -q "clip-data id=porchr1 image/png=$(wc -c < "$CVD/shot.png" | tr -d ' ')" "$CVLOG" || fail "받은 바이트 수는 파일 그대로: $(grep clip-data "$CVLOG")"
pass "Cmd+V 붙여넣기 이벤트: 그림만 있으면(화면 갈무리) image/png를 읽어 [Image #1]"
term_send event pw-two text/plain
wait_log "clip-read id=porchr2 mimes=text/plain" || fail "글이면 text/plain을 읽는다: $(grep clip "$CVLOG")"
term_send read porchr2 "text/plain=text: 붙인 글"
wait_for "보기: \[Image #1\] 붙인 글" || fail "읽은 글은 입력창에 그대로"
pass "Cmd+V 붙여넣기 이벤트: 글이면 text/plain을 읽어 그대로 붙인다"
# Finder에서 복사한 파일: Ghostty는 text/plain(셸 이스케이프한 경로)·text/uri-list(파일 URL)와 아이콘 그림(tiff)을 늘어놓는다
term_send event pw-three text/plain text/uri-list image/tiff
wait_log "clip-read id=porchr3 mimes=text/uri-list,text/plain" || fail "복사한 파일이면 text/uri-list와 text/plain을 읽는다 (아이콘 그림은 읽지 않는다): $(grep clip "$CVLOG")"
term_send read porchr3 "text/uri-list=text:file://$(printf '%s' "$CVD/red 1.png" | sed 's/ /%20/g')"$'\r\n'"file://$(printf '%s' "$CVD/blue.png" | sed 's/ /%20/g')"$'\r\n' "text/plain=text:x"
wait_for "붙인 글\[Image #2\] \[Image #3\]" || fail "복사한 그림 파일마다 [Image #N] (복사한 차례)"
pass "Cmd+V 붙여넣기 이벤트: 복사한 그림 파일들(text/uri-list)은 파일마다 [Image #N]"
term_send event pw-four text/plain text/uri-list
wait_log "clip-read id=porchr4 mimes=text/uri-list,text/plain" || fail "파일 붙이기 둘째"
term_send read porchr4 "text/uri-list=text:file://$CVD/notes.txt"$'\r\n' "text/plain=text: $(printf '%s' "$CVD/notes.txt" | sed 's/ /\\ /g')"
wait_flat "\[Image #3\] /.*/cmdv\\\\dir/notes.txt" || fail "그림 파일이 아니면 text/plain(셸 이스케이프한 경로)을 글로"
has "\[Image #4\]" && fail "그림 파일이 아닌 파일은 그림으로 붙이지 않는다"
pass "Cmd+V 붙여넣기 이벤트: 그림 파일이 아니면 지금처럼 경로 글"
# 입력창이 아닌 곳(대화 창)에서 그림만 있는 클립보드: 읽지 않고 알린다
keys Escape; keys C-k; sleep 0.3
term_send event pw-five image/png
wait_for "그림은 입력창에 붙인다" || fail "입력창이 아닌 곳의 그림은 알린다"
sleep 0.3
grep -q "clip-read id=porchr5" "$CVLOG" && fail "입력창이 아니면 그림을 읽지 않는다"
pass "Cmd+V 붙여넣기 이벤트: 입력창이 아닌 곳의 그림은 읽지 않고 알린다"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
grep -q "$(printf pw-one | base64)" "$CVLOG" && fail "키 기록에 일회 암호를 남기지 않는다"
"$BIN" stop > /dev/null

# --- Claude Code 로그인 (porchr#6): porchr-nvim Space al·normal 조작 Ctrl+X L은 $EDITOR처럼 화면과 키를 넘겨 `porchr login`(Claude Code의
#     `claude auth login`)을 돌리고, 끝나면 Enter를 기다렸다가(claude가 쓴 글을 읽게) porchr-ui로 돌아온다. 0이 아니면 알린다. 입력창 글은 그대로.
#     가짜 claude는 auth login이면 받은 인자를 쓰고 한 줄을 읽어 fail이면 1로 끝난다 ---
LG_ARGV="$TMP/argv-login.log"; : > "$LG_ARGV"
# 화면을 넘긴 동안의 화면(대체 화면 밖)에는 앞 로그인의 글이 남는다: 가짜 claude의 첫 줄·돌아가기 안내가 맨 끝 줄인지로 본다
last_is() { for _ in $(seq 1 100); do screen | grep -v '^ *$' | tail -1 | grep -q -- "$1" && return 0; sleep 0.1; done; return 1; }
back_prompt() { last_is "Enter를 누르면 porchr-ui로 돌아간다"; }
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
LGS="$("$BIN" new --cwd "$SANDBOX")"
UI_ENV="PORCHR_FAKE_ARGV_LOG='$LG_ARGV'"
# 키 밖(플러그인 타이머)에서 부른 agent.login도 화면을 넘긴다: 사용자 init.lua의 Q가 타이머로 부른다
printf 'porchr.keymap.set("normal", "Q", function() porchr.timer.start(50, function() porchr.action("agent.login") end) end)\n' > "$TMP/init.lua"
ui "$LGS" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (로그인)"
keys i; text "쓰던 글"; keys Escape; sleep 0.2
keys Space; text "al"
last_is "FAKE-LOGIN \[\]" || fail "Space al로 화면을 넘겨 porchr login (claude auth login, 더한 인자 없음)"
has "입력 · NORMAL" && fail "로그인이 도는 동안은 porchr-ui 화면이 아니다"
text "ok"; keys Enter
wait_for "Login successful\." || fail "claude가 쓴 글이 그대로 보인다"
back_prompt || fail "끝나면 Enter를 기다린다 (claude가 쓴 글을 읽게)"
sleep 0.3; has "입력 · NORMAL" && fail "Enter 전에는 돌아가지 않는다"
keys Enter
wait_for "입력 · NORMAL" || fail "Enter로 porchr-ui에 돌아온다"
has "│쓰던 글" || fail "입력창 글은 그대로"
[ "$(tail -1 "$LG_ARGV")" = '["auth", "login"]' ] || fail "claude에 auth login만: $(tail -1 "$LG_ARGV")"
text "A!"; keys Escape
wait_for "│쓰던 글!" || fail "돌아오면 키는 다시 porchr-ui로"
keys Space; text "al"
last_is "FAKE-LOGIN \[\]" || fail "다시 Space al"
text "fail"; keys Enter
back_prompt || fail "실패해도 Enter를 기다린다"
has "Login failed\." || fail "claude의 표준 에러도 그대로"
keys Enter
wait_for "porchr login이 1(으)로 끝났다" || fail "0이 아니면 알린다"
# 로그인이 터미널을 raw 모드로 두고 끝나면(끊긴 전체 화면 프롬프트처럼) Enter가 \r로 와 안내가 줄을 못 읽는다: 넘길 때의 모드로 되돌린다
keys Space; text "al"
last_is "FAKE-LOGIN \[\]" || fail "raw 볼 Space al"
text "raw"; keys Enter
back_prompt || fail "raw 모드로 두고 끝나도 Enter를 기다린다"
keys Enter
wait_for "입력 · NORMAL" || fail "로그인이 raw 모드로 두고 끝나도 넘길 때의 모드로 되돌려 Enter로 돌아온다"
pass "로그인 (porchr-nvim): Space al로 화면·키를 넘겨 porchr login, claude 글 그대로, Enter로 돌아온다, 입력창 글 그대로, 0이 아니면 알림, raw 모드로 끝나도 되돌린다"
# Ctrl+C: 화면을 넘긴 터미널은 cooked 모드라 SIGINT가 프로세스 그룹 전부에 간다. 로그인(가짜 claude, python)만 끝나고 porchr-ui는 남는다.
# Enter를 기다리는 동안의 Ctrl+C도 porchr-ui를 끄지 않는다
keys Space; text "al"
last_is "FAKE-LOGIN \[\]" || fail "Ctrl+C 볼 Space al"
keys C-c
back_prompt || fail "Ctrl+C는 로그인만 끝낸다 (porchr-ui는 남아 Enter를 기다린다)"
has "KeyboardInterrupt" || fail "Ctrl+C는 로그인(가짜 claude)에 간다"
keys C-c; sleep 0.5
has "\[ui 끝남\]" && fail "Enter를 기다리는 동안의 Ctrl+C도 porchr-ui를 끄지 않는다"
back_prompt || fail "Ctrl+C 뒤에도 Enter를 기다린다"
keys Enter
wait_for "porchr login이 신호로 끝났다" || fail "신호로 끝나면 알린다"
has "│쓰던 글" || fail "Ctrl+C 뒤에도 입력창 글은 그대로"
pass "로그인 (porchr-nvim): Ctrl+C는 로그인만 끝내고(porchr-ui는 SIGINT를 무시) 신호로 끝났다고 알린다, Enter 기다리는 동안의 Ctrl+C도"
keys Q
last_is "FAKE-LOGIN \[\]" || fail "플러그인 타이머에서 부른 agent.login도 화면을 넘긴다"
text "ok"; keys Enter
back_prompt || fail "타이머에서 부른 로그인도 Enter를 기다린다"
keys Enter
wait_for "입력 · NORMAL" || fail "타이머에서 부른 로그인에서도 돌아온다"
rm "$TMP/init.lua"
pass "로그인: 키 밖(플러그인 타이머)에서 부른 agent.login도 화면을 넘긴다"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "로그인에서 돌아온 뒤 Space qq로 나간다"
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
ui "$LGS"
UI_ENV=""
wait_for "┌ 입력 ─" || fail "normal 조작 (로그인)"
keys C-x; text "L"
last_is "FAKE-LOGIN \[\]" || fail "normal 조작 Ctrl+X L로 porchr login"
text "ok"; keys Enter
back_prompt || fail "normal 조작: 끝나면 Enter를 기다린다"
keys Enter
wait_for "┌ 입력 ─" || fail "normal 조작: Enter로 돌아온다"
has "porchr login이" && fail "0으로 끝나면 알리지 않는다"
pass "로그인 (normal 조작): Ctrl+X L로 porchr login, Enter로 돌아온다, 0이면 알림 없음"
keys C-x; keys C-c; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 모델·effort·권한 모드 (porchr#39): porchr-nvim Space bm·입력창 /model·/effort는 화면 묶음 porchr-code pickers의 창(session.spec)을 연다.
#     /model·/effort 글은 claude에 보내지 않고 입력창에서 지운다 (값을 붙이면 그 모델에 커서, effort는 그 값을 고른 채). 줄은 에이전트가 알린 모델
#     목록(porchr.models(): 표시 이름과 설명): Claude 머리 줄 아래 별칭은 늘, 판(값 = 모델 id)은 감추고 수만 (porchr-nvim H로 보이기). porchr-nvim
#     조작은 거르기 줄 없이 열고 Ctrl+F로 켠다, 치면 거르고 목록에 똑같은 값이 없으면 친 글 줄. 권한 줄은 머리줄과 같은 글리프 (default는 manual).
#     Enter는 바꾼 칸만 코어 session.spec.set으로: 쉬는 에이전트에는 바로 가고 대화 창에 접힌 spec 블록 `▸ spec: 모델 → Sonnet 5.5 (사용자)`,
#     Claude Code의 /model 기록 줄은 그 블록 안 (za로 펴면 보인다), 머리줄은 spec 값. claude가 거절하면 그 글이 spec 블록에. 가짜 claude는 녹화된
#     initialize 모델 목록과 set_model·apply_flag_settings·get_settings를 진짜처럼 한다. pickers를 끄면 Space bm·/model은 등록한 플러그인이 없다고
#     알리기만 (그래도 claude에 보내지 않는다). normal 조작도 /model로 같은 창 (치면 거른다). 대화 전(claude를 띄우기 전)에도 머리줄은 설정 파일의
#     spec과 처음 띄울 때 넘길 권한 모드 ---
"$BIN" stop > /dev/null
export PORCHR_SOCKET="$TMP/core-spec.sock" PORCHR_STATE_DIR="$TMP/state-spec"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SPS="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$SPS" "첫 글" --wait > /dev/null
ui "$SPS" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (모델 창)"
wait_for "\[Opus 5.5\]" || fail "머리줄은 에이전트가 알린 모델 (정한 spec이 없다)"
keys Space; text "bm"; wait_for "┌ 모델·effort" || fail "Space bm 모델 창 (pickers 플러그인)"
has "지금  " && fail "지금 값 줄은 없다 (머리줄이 보인다)"
has "거르기 › " && fail "porchr-nvim 조작은 거르기 줄 없이 연다"
has "│ Claude " || fail "에이전트 이름 머리 줄"
has "Sonnet 5.5 *Most efficient for simpler tasks" || fail "줄마다 에이전트가 알린 모델 이름과 설명"
has "Haiku 4.5" && fail "판(값 = 모델 id)은 감춘다"
has "+ 판 8개 더 (H)" || fail "감춘 판 수"
has "권한    ⏸ manual" || fail "권한 줄은 머리줄과 같은 글리프·이름 (default는 manual)"
text "H"; wait_for "Haiku 4.5" || fail "H로 판을 보인다 (effort를 받지 않는 모델도)"
text "H"; wait_for "+ 판 8개 더 (H)" || fail "H로 다시 감춘다"
keys C-f; wait_for "거르기 › " || fail "Ctrl+F로 거르기 줄"
text "sonnet"; wait_for "거르기 › sonnet" || fail "치면 거르는 줄에"
has "Opus 5.5 *For complex" && fail "거르면 맞지 않는 모델은 빠진다"
has "(입력한 값)" && fail "목록에 똑같은 값(sonnet)이 있으면 친 글 줄은 없다"
keys Enter
wait_for "▸ spec: 모델 → Sonnet 5.5 (사용자)" || fail "쉬는 에이전트에 바로: 대화 창에 접힌 spec 블록 (표시 이름, 누가)"
has "┌ 모델·effort" && fail "코어가 받으면 창을 닫는다"
wait_for "\[Sonnet 5.5\]" || fail "머리줄 모델이 spec 값으로 바뀐다"
sleep 0.5; has "Set model to" && fail "Claude Code의 /model 기록 줄은 접힌 spec 블록 안 (따로 한 블록이 아니다)"
keys C-k; text "G"; text "za"
wait_for "▾ spec: 모델 → Sonnet 5.5 (사용자)" || fail "za로 spec 블록을 편다"
wait_for "user/text  <local-command-stdout>Set model to \`sonnet" || fail "펴면 첫 턴 뒤 모델을 바꿀 때 Claude Code가 낸 /model 기록 줄이 그대로"
has "(claude-sonnet-5-5)\`</local-command-stdout>" || fail "기록 줄은 받은 글 그대로 (감겨도)"
text "za"; wait_for "▸ spec: 모델 → Sonnet 5.5 (사용자)" || fail "za로 다시 접는다"
keys C-j
pass "모델 창 (porchr-nvim Space bm): Claude 머리 줄·별칭, 판 H, Ctrl+F 거르기, Enter로 쉬는 에이전트에 바로, 접힌 spec 블록 안의 /model 기록 줄, 머리줄"
keys i; text "/model claude-haiku-4-5-20251001"; keys Enter
wait_for "┌ 모델·effort" || fail "입력창 /model 값 + Enter는 모델 창을 연다"
has "❯ Haiku 4.5" || fail "/model 판 값: 감춰 두어도 그 줄에 커서"
has "이 모델은 effort를 받지 않는다" || fail "/model 값: 그 모델에 커서 (effort를 받지 않는 모델)"
has "│/model" && fail "/model 글은 입력창에서 지운다"
keys Escape; sleep 0.3
has "┌ 모델·effort" && fail "Esc로 모델 창을 닫는다"
has "Set model to claude-haiku" && fail "/model은 claude에 보내지 않는다 (가짜 claude가 /model 글을 받으면 Set model to <푼 id>)"
keys Escape; keys i; text "/effort max"; keys Enter
wait_for "┌ 모델·effort" || fail "입력창 /effort 값 + Enter도 모델 창"
has "\[max\]" || fail "/effort 값은 그 effort를 고른 채로 연다"
keys Enter
wait_for "▸ spec: effort → max (사용자)" || fail "effort만 바꾸면 effort만 간다 (모델은 그대로)"
has "spec: 모델 → Sonnet 5.5 · effort" && fail "바꾸지 않은 모델은 다시 보내지 않는다"
pass "입력창 /model·/effort: claude에 보내지 않고 모델 창 (판 값에도 커서·그 effort), 입력창에서 지움, effort만 바꾸면 effort만"
keys Escape; keys Space; text "bm"; wait_for "┌ 모델·effort" || fail "Space bm (권한 모드)"
wait_for "effort  low · medium · high · xhigh · \[max\]" || fail "effort 줄은 spec 값을 고른 채"
keys Tab; wait_for "권한    ⏸ manual → ⏵⏵ acceptEdits" || fail "Tab은 권한 모드를 다음으로 (Claude Code Shift+Tab 차례: manual 다음 acceptEdits)"
keys Enter
wait_for "spec: 권한 → acceptEdits" || fail "Enter로 권한 모드를 바꾼다 (spec 블록)"
wait_for "⏵⏵ acceptEdits · " || fail "머리줄 권한 모드"
has "┌ 모델·effort" && fail "권한 모드를 바꾸면 창을 닫는다"
pass "모델 창: Tab으로 권한 모드 (머리줄과 같은 글리프), Enter로 바꾼다"
keys Escape; keys Space; text "bm"; wait_for "┌ 모델·effort" || fail "다시 Space bm"
keys C-f; text "nosuch-model"; wait_for "❯ nosuch-model (입력한 값)" || fail "맞는 모델이 없는 글은 친 글 줄 하나 (커서)"
keys Enter
wait_for "바꾸지 못했다: .*Model 'nosuch-model' not found" || fail "claude가 거절하면 창이 남아 그 글을 보인다"
has "┌ 모델·effort" || fail "거절되면 창은 닫지 않는다 (다시 고를 수 있게)"
keys Escape; sleep 0.3
has "┌ 모델·effort" && fail "Esc로 닫는다 (거절 뒤)"
wait_for "▸ spec: 모델 → nosuch-model (사용자) · Claude Code가 거절해 앞 값으로" || fail "claude가 거절하면 대화 창 spec 블록에도 (주의 색)"
has "Model 'nosuch-model' not found" || fail "거절 글은 claude의 글 그대로"
has "\[Sonnet 5.5\]" || fail "거절되면 머리줄은 앞 모델"
pass "모델 창: 목록에 없는 이름은 친 글 줄로 넘기고, claude가 거절하면 창이 남아 그 글을, 대화 창 spec 블록에도 그대로 (앞 값으로)"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
# pickers를 끄면 Space bm은 알리기만. porchr가 맡는 슬래시 명령의 표도 pickers가 알려서 /model은 claude에 그대로 간다
printf "$KO"'[ui]\ndisable = ["porchr-code.pickers"]\n' > "$PORCHR_CONFIG"
ui "$SPS" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (pickers만 끔, 모델 창)"
keys Space; text "bm"; wait_for "session.spec을(를) 등록한" || fail "pickers를 끄면 Space bm은 등록한 플러그인이 없다고 알린다"
for _ in $(seq 1 150); do has "session.spec을(를) 등록한" || break; sleep 0.1; done
keys i; text "/model sonnet"; keys Enter
wait_for "Set model to" || fail "pickers를 끄면 porchr가 맡는 명령의 표가 없어 /model은 claude에 그대로 간다"
has "┌ 모델·effort" && fail "pickers를 끄면 모델 창은 없다"
keys Escape; keys Space; text "qq"; wait_for "\[ui 끝남\]"
pass "모델 창: pickers를 끄면 Space bm은 등록한 플러그인이 없다고 알리고, /model은 표가 없어 claude에 그대로"
# normal 조작: Claude Code처럼 /model로 연다 (치면 거른다)
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
ui "$SPS"
wait_for "┌ 입력 ─" || fail "normal 조작 (모델 창)"
text "/model opus"; keys Enter
wait_for "┌ 모델·effort" || fail "normal 조작도 /model 값 + Enter로 모델 창"
has "거르기 › " || fail "normal 조작은 거르기 줄이 있다"
has "+ 판 8개 더 (글자로 찾기)" || fail "normal 조작: 판은 글자로 찾는다"
keys Enter
wait_for "▸ spec: 모델 → Opus 5.5 (사용자)" || fail "normal 조작: Enter로 정한다"
wait_for "\[Opus 5.5\]" || fail "normal 조작: 머리줄 모델"
pass "모델 창 (normal 조작): /model로 열고 Enter로 정한다"
# porchr가 맡는 슬래시 명령 (화면 묶음 pickers의 표): 메뉴에 (porchr), 보내면 claude가 아니라 porchr 동작
text "/stat"; wait_for "/status .*세션 정보.*(porchr)" || fail "슬래시 메뉴: porchr가 맡는 명령은 설명 끝에 (porchr)"
keys Enter; wait_for "│/status " || fail "normal 조작: 메뉴의 Enter는 명령 이름을 넣는다"
keys Enter; wait_for "┌ 세션 정보 · " || fail "/status는 claude에 보내지 않고 세션 정보 창"
has "Unknown command" && fail "/status를 claude에 보내지 않는다"
keys Escape; sleep 0.2
text "/resume 1a2b"; keys Enter
wait_for "에이전트 세션 이어받기" || fail "/resume은 이어받기 창"
has "거르기 › 1a2b" || fail "/resume 뒤 글은 처음 거르는 글"
keys Escape; sleep 0.2
pass "porchr가 맡는 슬래시 명령: 메뉴에 (porchr), /status 세션 정보 창, /resume <글> 그 글로 거른 이어받기 창 (claude에 보내지 않는다)"
keys C-x; keys C-c; wait_for "\[ui 끝남\]"
# 대화 전: 설정 파일의 spec·권한 모드가 claude를 띄우기 전에도 머리줄에 (모델 이름은 지난번에 받은 목록에서)
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n[claude]\ndefault_model = "sonnet"\ndefault_effort = "low"\ndefault_permission_mode = "plan"\n' > "$PORCHR_CONFIG"
SPN="$("$BIN" new --cwd "$SANDBOX")"
ui "$SPN"
wait_for "┌ 입력 ─" || fail "normal 조작 (대화 전 머리줄)"
wait_for "\[Sonnet 5.5\]" || fail "대화 전에도 머리줄 모델은 설정 파일의 spec"
has "eff low" || fail "대화 전에도 머리줄 effort는 설정 파일의 spec"
wait_for "⏸ plan · " || fail "대화 전에도 머리줄 권한 모드는 처음 띄울 때 넘길 모드 (설정 파일)"
pass "머리줄 (대화 전): 설정 파일의 모델·effort·권한 모드"
keys C-x; keys C-c; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 모델 창 Pinned 영역 (porchr#64): 설정 파일 [[pinned]]의 이름 붙인 spec이 모델 창 맨 위 Pinned 머리 줄 아래에 적은 차례로 (왼쪽 이름, 오른쪽
#     `모델 이름·effort·권한 모드`: 모델 이름은 그 CLI가 알린 표시 이름). 지금 세션의 에이전트가 아닌 항목은 흐리고 커서가 서지 않는다. 처음 커서는
#     vendor 영역(Claude)의 지금 모델, Pinned 줄에 서면 effort·권한 줄이 그 항목의 값 (h l Tab으로 바뀌지 않는다). Enter는 지금과 다른 칸만
#     session.spec.set (대화 창 spec 블록, 머리줄), 다 같으면 닫기만. 모델 id 판 줄은 `+ 판 N개 더 (H)` ---
"$BIN" stop > /dev/null
export PORCHR_SOCKET="$TMP/core-pinned.sock" PORCHR_STATE_DIR="$TMP/state-pinned"; answered
printf "$KO"'[[pinned]]\nname = "코딩용"\nagent = "claude"\nmodel = "opus"\neffort = "xhigh"\npermission_mode = "auto"\n[[pinned]]\nname = "남의도구"\nagent = "codex"\nmodel = "gpt-9"\neffort = "high"\n[[pinned]]\nname = "간단한질문"\nagent = "claude"\nmodel = "haiku"\n' > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SPP="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$SPP" "첫 글" --wait > /dev/null
# 그 글이 시작하는 칸의 글자색과 흐림 (capture-pane -e의 SGR을 칸마다 푼다)
fg_at() { "${TM[@]}" capture-pane -t ui -p -e 2>/dev/null | python3 -I -c 'import re, sys
w = sys.argv[1]
for line in sys.stdin.read().split("\n"):
    fg, dim, cells = "39", False, []
    for m in re.finditer(r"\x1b\[([0-9;:]*)m|([^\x1b]+)", line):
        if m.group(2) is not None:
            cells += [(fg, dim)] * len(m.group(2))
            continue
        p = m.group(1).replace(":", ";").split(";")
        k = 0
        while k < len(p):
            c = p[k]
            if c in ("", "0"):
                fg, dim = "39", False
            elif c == "2":
                dim = True
            elif c == "22":
                dim = False
            elif c in ("38", "48", "58"):
                n = 4 if k + 1 < len(p) and p[k + 1] == "2" else 2
                if c == "38":
                    fg = ";".join(p[k + 1:k + 1 + n])
                k += n
            elif c == "39" or re.fullmatch(r"3[0-7]|9[0-7]", c):
                fg = c
            k += 1
    plain = re.sub(r"\x1b\[[0-9;:]*m", "", line)
    i = plain.find(w)
    if i >= 0:
        print(cells[i][0], cells[i][1])
        break' "$1"; }
ui "$SPP" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim이 켜져야 한다 (Pinned)"
wait_for "\[Opus 5.5\]" || fail "머리줄 (Pinned)"
keys Space; text "bm"; wait_for "┌ 모델·effort" || fail "Space bm 모델 창 (Pinned)"
wait_for "│ Pinned " || fail "맨 위 Pinned 머리 줄 (vendor 머리 줄과 같은 층)"
has "코딩용 *Opus 5.5·xhigh·auto" || fail "Pinned 줄: 왼쪽 이름, 오른쪽 모델 표시 이름·effort·권한 모드"
has "간단한질문 *Haiku 5.5 " || fail "Pinned 줄: 적은 칸만"
has "남의도구 *gpt-9·high" || fail "다른 에이전트 항목도 보인다 (값 그대로)"
P_HEAD="$(line_of "│ Pinned ")"; P_A="$(line_of "코딩용")"; P_B="$(line_of "남의도구")"; P_C="$(line_of "간단한질문")"; P_V="$(line_of "│ Claude ")"
[ "$P_HEAD" -lt "$P_A" ] && [ "$P_A" -lt "$P_B" ] && [ "$P_B" -lt "$P_C" ] && [ "$P_C" -lt "$P_V" ] || fail "차례: Pinned 머리 줄, 적은 차례의 항목, 그 아래 Claude 영역 ($P_HEAD $P_A $P_B $P_C $P_V)"
has "❯ Default (recommended)" || fail "처음 커서는 vendor 영역의 지금 모델"
has "+ 판 8개 더 (H)" || fail "모델 id 판 줄은 판 N개 더"
[ "$(fg_at "남의도구")" = "$(fg_at "Most efficient")" ] || fail "다른 에이전트 항목은 흐리다 (설명 글과 같은 색: $(fg_at "남의도구") / $(fg_at "Most efficient"))"
[ "$(fg_at "코딩용")" != "$(fg_at "남의도구")" ] || fail "고를 수 있는 항목은 흐리지 않다"
text "k"; wait_for "❯ 간단한질문" || fail "k: Pinned 줄로"
text "k"; wait_for "❯ 코딩용" || fail "k: 다른 에이전트 항목은 커서가 건너뛴다"
has "❯ 남의도구" && fail "다른 에이전트 항목에는 커서가 서지 않는다"
has "effort  low · medium · high · \[xhigh\] · max" || fail "Pinned 줄: effort 줄은 그 항목의 값"
has "권한    ⏸ manual → ⏵⏵ auto" || fail "Pinned 줄: 권한 줄은 그 항목의 값"
text "l"; keys Tab; sleep 0.3
has "\[max\]" && fail "Pinned 줄에서 l은 effort를 바꾸지 않는다"
has "권한    ⏸ manual → ⏵⏵ auto" || fail "Pinned 줄에서 Tab은 권한을 바꾸지 않는다"
keys Enter
wait_for "▸ spec: 모델 → Opus 5.5 · effort xhigh" || fail "Enter: 그 항목의 칸 가운데 지금과 다른 칸을 보낸다 (spec 블록)"
wait_for "⏵⏵ auto · " || fail "Pinned 권한 모드가 머리줄에"
has "┌ 모델·effort" && fail "코어가 받으면 창을 닫는다 (Pinned)"
keys Space; text "bm"; wait_for "┌ 모델·effort" || fail "다시 Space bm (Pinned)"
text "gg"; wait_for "❯ 코딩용" || fail "gg는 Pinned 첫 줄"
keys Enter; sleep 0.5
has "┌ 모델·effort" && fail "다 같으면 보내지 않고 닫는다"
[ "$(count "spec: 모델 → Opus 5.5")" = 1 ] || fail "다 같으면 다시 보내지 않는다"
pass "모델 창 Pinned: 맨 위 머리 줄과 적은 차례의 항목 (이름, 모델 표시 이름·effort·권한), 다른 에이전트 항목은 흐리고 건너뛴다, 그 항목의 값을 보이고 Enter는 다른 칸만"
keys Space; text "qq"; wait_for "\[ui 끝남\]"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 링크 칸 클릭 (porchr#37): 대화 창 링크 칸(링크 글·보이는 (주소)·표 안 링크 글·두 줄로 나뉜 링크)을 끌지 않고 한 번 누르면 두 번 누르기
#     시간 뒤에 porchr-ui가 연다 (PATH 앞의 가짜 open·xdg-open이 받은 주소를 적는다). 이 tmux에는 붙은 클라이언트가 없어 바깥 터미널을 모르니
#     Ctrl·Alt가 실린 클릭만 연다 (그냥 클릭은 열지 않는다). 두 번 누르기·끌기는 열지 않는다, 떠 있는 창이 덮은 칸은 열지 않는다, 플러그인 창
#     조각의 link는 click이 없을 때만 (시험 플러그인 fixtures/plugins/linkfloat). gx는 링크 글 위에서도 그 주소 (porchr#38) ---
"$BIN" stop > /dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
export PORCHR_FAKE_SCRIPT_DIR="$TMP/uq-script"; mkdir -p "$PORCHR_FAKE_SCRIPT_DIR" "$SANDBOX/uqlinks" "$TMP/uq-bin"
python3 -I - "$PORCHR_FAKE_SCRIPT_DIR" <<'PY'
import json, os, sys
reply = ("덮인 곳 https://example.com/covered/" + "a" * 50 + "\n\n"
         "문서는 [설치 안내](https://example.com/install) 보기.\n\n"
         "주소만: https://example.com/a_b?c=1&d=2 끝.\n\n"
         "아주 긴 [링크 글 하나가 여기서 줄을 넘어 다음 줄까지 가는 아주 길고 긴 글입니다 정말로](https://example.com/long) 뒤\n\n"
         "| 이름 | 곳 |\n|---|---|\n| 표 | [표 링크](https://example.com/table) |")
json.dump({"reply": reply}, open(os.path.join(sys.argv[1], "uqlinks.0.json"), "w"), ensure_ascii=False)
PY
# 가짜 open·xdg-open: 받은 주소를 한 줄씩 적는다 (porchr-ui가 PATH에서 찾는다)
UQ_LOG="$TMP/uq-opened.log"; : > "$UQ_LOG"
printf '#!/bin/sh\nprintf "%%s\\n" "$1" >> "%s"\n' "$UQ_LOG" > "$TMP/uq-bin/open"
cp "$TMP/uq-bin/open" "$TMP/uq-bin/xdg-open"; chmod +x "$TMP/uq-bin/open" "$TMP/uq-bin/xdg-open"
uq_n() { wc -l < "$UQ_LOG" | tr -d ' '; }
# 연 주소가 앞 수 $1에서 하나 늘었고 그것이 $2인가
uq_opened() { for _ in $(seq 1 30); do [ "$(uq_n)" -gt "$1" ] && break; sleep 0.1; done; [ "$(uq_n)" = $(($1 + 1)) ] && [ "$(tail -1 "$UQ_LOG")" = "$2" ]; }
# 두 번 누르기 시간(0.5초)이 지나도 열지 않았나 (연 수가 $1 그대로)
uq_none() { sleep 1; [ "$(uq_n)" = "$1" ]; }
# Ctrl+클릭 (단추 번호 +16)
cclick() { m_send 16 "$1" "$2" M; m_send 16 "$1" "$2" m; }
UQ="$("$BIN" new --cwd "$SANDBOX/uqlinks")"
"$BIN" prompt "$UQ" "링크 보여 줘" --wait > /dev/null
LPLUG="$UI_ROOT/fixtures/plugins/linkfloat"
UI_ENV="PATH='$TMP/uq-bin:$PATH'" ui "$UQ" --plugin "'$NVIM'" --plugin "'$LPLUG'"
wait_for "문서는 설치 안내 (https://example.com/install) 보기" || fail "링크 글 (링크 칸 클릭)"
wait_for "clicked=0" || fail "시험 플러그인 linkfloat의 창"
keys Escape; sleep 0.3
at "설치 안내" 1; click "$MX" "$MY"
uq_none 0 || fail "바깥 터미널을 모르면 그냥 클릭은 열지 않는다: $(cat "$UQ_LOG")"
cclick "$MX" "$MY"
uq_opened 0 "https://example.com/install" || fail "Ctrl+클릭은 링크 글의 주소를 연다: $(cat "$UQ_LOG")"
pass "링크 칸 클릭: 바깥 터미널을 모르면 그냥 클릭은 열지 않고, Ctrl+클릭은 두 번 누르기 시간 뒤에 연다"
sleep 0.6
at "(https://example.com/install)" 3; cclick "$MX" "$MY"
uq_opened 1 "https://example.com/install" || fail "보이는 (주소) 칸: $(tail -1 "$UQ_LOG")"
sleep 0.6
at "표 링크" 1; cclick "$MX" "$MY"
uq_opened 2 "https://example.com/table" || fail "표 안 링크 글 (주소는 보이지 않는다): $(tail -1 "$UQ_LOG")"
Y1="$(line_of "아주 긴 링크 글")"
[ -n "$Y1" ] || fail "긴 링크 줄이 없다"
screen | sed -n "${Y1}p" | grep -q "example.com/long" && fail "긴 링크는 두 줄로 나뉘어야 한다"
sleep 0.6
cclick 3 $((Y1 + 1))
uq_opened 3 "https://example.com/long" || fail "두 줄로 나뉜 링크의 둘째 줄: $(tail -1 "$UQ_LOG")"
pass "링크 칸 클릭: 보이는 (주소)·표 안 링크 글·두 줄로 나뉜 링크의 둘째 줄"
sleep 0.6
at "example.com/a_b" 4; cclick "$MX" "$MY"; cclick "$MX" "$MY"
wait_for "입력 · VISUAL" || fail "Ctrl+두 번 누르기는 낱말을 고른다"
uq_none 4 || fail "두 번 누르면 열지 않는다: $(tail -1 "$UQ_LOG")"
keys Escape; sleep 0.6
at "설치 안내"; m_send 16 "$MX" "$MY" M; m_send 48 $((MX + 2)) "$MY" M; m_send 16 $((MX + 2)) "$MY" m
uq_none 4 || fail "끌면 열지 않는다: $(tail -1 "$UQ_LOG")"
keys Escape
pass "링크 칸 클릭: 두 번 누르기(낱말 고르기)·끌어 고르기는 열지 않는다"
YC="$(line_of "덮인 곳 https")"
[ -n "$YC" ] && [ "$YC" -ge 3 ] && [ "$YC" -le 19 ] || fail "덮인 링크 줄이 떠 있는 창 줄 안에 있어야 한다 ($YC)"
screen | sed -n "${YC}p" | grep -q "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" && fail "링크 줄 가운데를 떠 있는 창이 덮어야 한다"
sleep 0.6
cclick 71 "$YC"
uq_none 4 || fail "떠 있는 창이 덮은 링크 칸은 열지 않는다: $(tail -1 "$UQ_LOG")"
at "https://example.com/covered" 4; cclick "$MX" "$MY"
uq_opened 4 "https://example.com/covered/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" || fail "덮이지 않은 칸은 연다: $(tail -1 "$UQ_LOG")"
sleep 0.6
at "[plain]" 1; cclick "$MX" "$MY"
uq_opened 5 "https://example.com/plugin-plain" || fail "플러그인 창 조각의 link: $(tail -1 "$UQ_LOG")"
sleep 0.6
at "[both]" 1; cclick "$MX" "$MY"
wait_for "clicked=1" || fail "click이 있는 조각은 click을 부른다"
uq_none 6 || fail "click이 있는 조각은 링크를 열지 않는다: $(tail -1 "$UQ_LOG")"
pass "링크 칸 클릭: 떠 있는 창이 덮은 칸은 열지 않는다, 플러그인 창 조각의 link도 연다 (click이 있으면 click만)"
sleep 0.6
at "표 링크" 0; click "$MX" "$MY"; sleep 0.3
text "gx"
uq_opened 6 "https://example.com/table" || fail "gx: 표 안 링크 글 위: $(tail -1 "$UQ_LOG")"
at "┌ 입력"; click $((MX + 2)) $((MY + 1)); sleep 0.6
text "i"; text "보기 [입력 링크](https://example.com/input) 끝"; keys Escape
wait_for "│보기 \[입력 링크\](https://example.com/input) 끝" || fail "입력창에 Markdown 링크"
text "0wlgx"
uq_opened 7 "https://example.com/input" || fail "gx: 입력창 [글](주소)의 글 위: $(tail -1 "$UQ_LOG")"
pass "gx: 대화 창 표 안 링크 글·입력창 [글](주소)의 글 위에서도 그 주소 (porchr#38)"
text "ggdG"; keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (링크 칸 클릭)"
"$BIN" stop > /dev/null


# --- 에이전트 CLI 상태 (porchr#43): 코어가 뜰 때 뒤에서 claude 판·로그인을 보고, 로그인했으면 세션 없이 모델 목록을 받아 둔다. 가짜 claude는
#     PORCHR_FAKE_LOGGED_OUT_FILE이 있으면 로그인 안 됨이고 auth login이 성공하면 그 파일을 지운다. 로그인 안 됨이면 붙을 때 오른쪽 위 주의 알림,
#     모델 창은 창 전체가 로그인 안내이고 Enter로 porchr login (성공하면 porchr login이 코어에 다시 보게 해 목록이 온다). claude를 찾지 못하면
#     주의 알림·모델 창 안내, 세션을 띄우지 못한 글도 같은 뜻 ---
ag_last_is() { for _ in $(seq 1 100); do screen | grep -v '^ *$' | tail -1 | grep -q -- "$1" && return 0; sleep 0.1; done; return 1; }
printf "$KO" > "$PORCHR_CONFIG"
# 코어를 이 장면의 환경(로그아웃)으로 새로 띄운다 (앞 장면의 코어가 떠 있으면 그 코어의 확인 결과다)
"$BIN" stop > /dev/null 2>&1 || true
AG_OUT="$TMP/fake-logged-out"; : > "$AG_OUT"
rm -f "$PORCHR_STATE_DIR/models.json"
export PORCHR_FAKE_LOGGED_OUT_FILE="$AG_OUT" PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
AGS="$("$BIN" new --cwd "$SANDBOX")"
ui "$AGS" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (에이전트 상태)"
wait_for "Claude Code에 로그인하지 않았다" || fail "로그인 안 됨이면 붙을 때 주의 알림"
keys Space; text "bm"
wait_for "Enter  로그인 (" || fail "모델 창은 창 전체가 로그인 안내"
has "셸에서: porchr login" || fail "셸에서 로그인하는 명령"
has "거르기 › " && fail "로그인 안내에는 거르기 줄이 없다"
has "Opus" && fail "로그인 안내에는 목록이 없다"
pass "에이전트 상태: 로그인 안 됨이면 붙을 때 주의 알림, 모델 창은 로그인 안내 (로그인 키·porchr login)"
keys Enter
ag_last_is "FAKE-LOGIN \[\]" || fail "모델 창 Enter로 porchr login"
text "ok"; keys Enter
ag_last_is "Enter를 누르면 porchr-ui로 돌아간다" || fail "로그인이 끝나면 Enter를 기다린다"
keys Enter
wait_for "입력 · NORMAL" || fail "로그인에서 돌아온다"
[ -e "$AG_OUT" ] && fail "가짜 claude 로그인이 로그아웃 파일을 지워야 한다"
for _ in $(seq 1 50); do [ -s "$PORCHR_STATE_DIR/models.json" ] && break; sleep 0.1; done
keys Space; text "bm"
wait_for "│ Claude " || fail "로그인하면 porchr login이 코어에 다시 보게 해 세션 없이 받은 목록이 모델 창에"
has "Enter  로그인 (" && fail "로그인했으면 안내가 아니다"
grep -q '"login": *true' "$PORCHR_STATE_DIR/models.json" || fail "models.json에 로그인: $(cat "$PORCHR_STATE_DIR/models.json")"
pass "에이전트 상태: Enter로 porchr login, 성공하면 코어가 로그인을 다시 보고 세션 없이 받은 목록이 모델 창에"
keys q; sleep 0.2
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (에이전트 상태)"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_LOGGED_OUT_FILE
# claude를 찾지 못함: 코어가 띄우는 claude가 PATH에 없다 (코어를 그 환경으로 띄운다)
AGM="$(PORCHR_CLAUDE_BIN=no-such-claude "$BIN" new --cwd "$SANDBOX")"
ui "$AGM" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (claude 없음)"
wait_for "no-such-claude)를 찾지 못했다" || fail "claude를 찾지 못하면 붙을 때 주의 알림"
keys Space; text "bm"
wait_for "설치했는지, 코어의 PATH에 있는지 확인" || fail "모델 창은 창 전체가 claude 없음 안내"
has "Enter  로그인" && fail "찾지 못함은 로그인 안내가 아니다"
keys q; sleep 0.2
keys i; text "안녕"; keys Enter
wait_for "no-such-claude.*를 찾지 못했다" || fail "세션을 띄우지 못한 글도 claude를 찾지 못했다고"
pass "에이전트 상태: claude를 찾지 못하면 붙을 때 주의 알림, 모델 창 안내, 세션을 띄우지 못한 글도 같은 뜻"
keys Escape; keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (claude 없음)"
"$BIN" stop > /dev/null

# --- 창 나누기·canvas buffer·buffer 목록 (porchr#46): porchr-nvim Space ff는 화면 묶음의 canvas 고르기 창 (캔버스만: main 세션 폴더의
#     .porchr/canvas/ 아래 .md와 하위 폴더, 세션 폴더의 다른 .md는 없다, porchr#47). Enter는 대화를 보이는 window면 오른쪽에 나눠서 canvas buffer (읽기 전용
#     Markdown, 파일이 바뀌면 다시 그린다), 포커스는 새 window. buffer가 둘 이상이면 맨 위 buffer 줄. Ctrl+h/l로 window 사이, H L 앞·뒤 buffer,
#     Space bd 목록에서 빼기 (세션은 지우지 않는다: 나눈 window는 바로 전 buffer인 대화로 남는다), <C-w>o 지금 window만, Space , 이 탭 buffer 고르기,
#     Space Space 세션 고르기. 다른 세션으로 가면 대화를 보이던 window가 그 세션으로 바뀌고 포커스가 그리 간다. normal 조작은 Ctrl+X e·Tab·q ---
"$BIN" stop > /dev/null
export PORCHR_SOCKET="$TMP/core-win.sock" PORCHR_STATE_DIR="$TMP/state-win"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
WD="$TMP/win-dir"; mkdir -p "$WD/.porchr/canvas/sub" "$WD/docs"
printf '# 작업 계획\n\n- 첫째 할 일\n- 둘째 할 일\n' > "$WD/.porchr/canvas/plan.md"
printf '# 하위 캔버스\n' > "$WD/.porchr/canvas/sub/deep.md"
printf '# 읽어 보기\n\n문서 글\n' > "$WD/.porchr/canvas/memo.md"
printf '# 캔버스 밖\n' > "$WD/docs/notes.md"
# buffer 줄(맨 위)과 입력창 사이 (세션 이름이 buffer 줄·입력창 제목에도 보여서 window 글만 본다)
win_has() { screen | sed -n '2,/┌ 입력/p' | grep -v '┌ 입력' | grep -q -- "$1"; }
WS1="$("$BIN" new --cwd "$WD")"
"$BIN" prompt "$WS1" "창 나누기 첫 글" --wait > /dev/null
WS2="$("$BIN" new --cwd "$WD")"
"$BIN" prompt "$WS2" "둘째 세션 글" --wait > /dev/null
ui "$WS1" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (창 나누기)"
wait_for "창 나누기 첫 글" || fail "첫 세션 대화"
has "plan.md" && fail "buffer가 하나면 buffer 줄이 없다"
keys Space; text "ff"; wait_for "캔버스 열기" || fail "Space ff canvas 고르기 창"
has "plan.md" || fail "고르기 창에 .porchr/canvas의 캔버스"
has "sub/deep.md" || fail "캔버스 하위 폴더까지"
has "memo.md" || fail "캔버스 폴더 바로 아래 것도"
has "notes.md" && fail "세션 폴더의 다른 .md는 고르기 창에 없다 (캔버스만)"
text "plan"; sleep 0.3; keys Enter
wait_for "작업 계획" || fail "Enter로 canvas buffer를 연다"
has "창 나누기 첫 글" || fail "대화 window에서 열면 오른쪽에 나눠서 (대화는 남는다)"
at "작업 계획"; [ "$MX" -gt 40 ] || fail "canvas는 오른쪽 window (칸 $MX)"
has "^ *# 작업 계획" && fail "Markdown으로 그린다 (# 없이 머리)"
has "첫째 할 일" || fail "canvas 글"
[ "$(line_of 'plan.md')" = 1 ] || fail "buffer가 둘이면 맨 위 buffer 줄"
TOP="$(screen | sed -n 1p)"; grep -qF "$(label_of "$WS1" | cut -c1-6)" <<<"$TOP" || fail "buffer 줄에 세션 이름: $TOP"
pass "창 나누기: Space ff canvas 고르기 창(캔버스만·하위 폴더), Enter는 대화 옆 오른쪽 window, buffer 줄"
printf '# 작업 계획\n\n- 첫째 할 일\n- 고친 할 일\n' > "$WD/.porchr/canvas/plan.md"
wait_for "고친 할 일" || fail "파일이 바뀌면 다시 그린다"
has "둘째 할 일" && fail "옛 글은 사라진다"
keys C-h; sleep 0.2; text "H"; sleep 0.3
wait_for "작업 계획" || fail "대화 window에서 H: 앞 buffer는 canvas인데 이미 보이는 canvas도 이 window에 (canvas는 여러 window에 보일 수 있다)"
keys C-l; sleep 0.2
pass "canvas: 파일이 바뀌면 다시 그린다, Ctrl+h/l window 사이, H 앞 buffer"
keys Space; text "bd"; sleep 0.3
wait_for "창 나누기 첫 글" || fail "Space bd: 목록에서 빼고 그 window는 그 window의 바로 전 buffer로"
"$BIN" ls | grep -q "^${WS1:0:8}" || fail "Space bd는 세션을 지우지 않는다"
# window들에 그 글이 몇 번 보이나 (buffer 줄·입력창 제목의 세션 이름은 빼고)
win_seen() { for _ in $(seq 1 100); do [ "$(screen | sed -n '2,/┌ 입력/p' | grep -v '┌ 입력' | grep -o -- "$1" | wc -l | tr -d ' ')" -ge "$2" ] && return 0; sleep 0.1; done; return 1; }
win_seen "창 나누기 첫 글" 2 || fail "Space bd: 나눈 window는 바로 전 buffer(나눈 window의 대화)로 남는다"
keys Space; text "ff"; wait_for "캔버스 열기" || fail "대화 window에서 Space ff canvas 고르기 창"
text "memo"; sleep 0.3; keys Enter
wait_for "읽어 보기" || fail "고른 canvas를 오른쪽에 나눠서"
at "읽어 보기"; [ "$MX" -gt 40 ] || fail "오른쪽 window (칸 $MX)"
keys C-w; text "o"; sleep 0.3
win_has "창 나누기 첫 글" && fail "<C-w>o: 지금 window(canvas)만 남는다"
screen | grep -q "┌ 입력 → " || fail "대화를 보이는 window가 없으면 입력창 제목에 보내는 세션 이름"
has "읽어 보기" || fail "<C-w>o 뒤에도 지금 window"
at "읽어 보기"; [ "$MX" -lt 10 ] || fail "남은 window가 가운데 칸 전체 (칸 $MX)"
pass "Space bd 목록에서 빼기 (세션은 남는다, 나눈 window는 대화로 남는다), 대화 window에서 Space ff는 오른쪽에, <C-w>o"
keys Space; text " "; wait_for "세션 고르기\|세션 바꾸기" || fail "Space Space 세션 고르기 창"
text "둘째"; sleep 0.3; keys Enter
wait_for "둘째 세션 글" || fail "세션 고르기 창으로 다른 세션: 대화를 보이는 window가 없으면 지금 window가 그 세션을 보인다"
wait_session "$WS2" || fail "머리줄이 둘째 세션"
keys Space; text ","; wait_for "buffer 고르기" || fail "Space , 이 탭 buffer 고르기 창"
has "memo.md" || fail "buffer 고르기 창에 canvas"
has "$(label_of "$WS1" | cut -c1-6)" || fail "buffer 고르기 창에 앞 세션"
keys Escape; sleep 0.2
pass "Space Space 세션 고르기로 다른 세션, Space , buffer 고르기 창"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (창 나누기)"
# normal 조작 (porchr-code keymap): Ctrl+X e canvas 고르기 창, Ctrl+X Tab 다음 window, Ctrl+X q window 닫기
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
ui "$WS1"
wait_for "창 나누기 첫 글" || fail "normal 조작 (창 나누기)"
keys C-x; text "e"; wait_for "캔버스 열기" || fail "normal Ctrl+X e canvas 고르기 창"
text "plan"; sleep 0.3; keys Enter
wait_for "고친 할 일" || fail "normal: 고른 canvas를 오른쪽에"
keys C-x; keys Tab; sleep 0.3
keys C-x; text "q"; sleep 0.3
has "고친 할 일" || fail "Ctrl+X Tab으로 대화 window에 가서 Ctrl+X q로 닫으면 canvas가 남는다"
win_has "창 나누기 첫 글" && fail "Ctrl+X q로 닫은 대화 window"
pass "normal 조작: Ctrl+X e canvas 고르기 창, Ctrl+X Tab 다음 window, Ctrl+X q window 닫기"
keys C-x; keys C-c; wait_for "\[ui 끝남\]" || fail "나가기 (normal 창 나누기)"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- welcome·글 속 경로 (porchr#46): 세션이 없는 window는 새 세션을 만들지 않고 welcome (화면 묶음의 사용 안내: 조작 플러그인에 맞는 키, 머리줄
#     welcome). 첫 글을 보내면 띄운 폴더(--cwd)에 새 세션을 만들고 그 window가 그 세션이 된다. gf는 대화 글의 파일 경로를 canvas buffer로
#     (대화 window면 오른쪽에 나눠서), canvas 안 상대 링크는 그 파일의 폴더에서 (canvas window면 그 window에), <C-w>f는 아래로 나눠서, 캔버스가
#     아니면(캔버스 폴더 밖의 .md도) 읽지 않고 알리기만 (porchr#47). 목록의 마지막 세션을 빼면(Space bd) 보일 것이 없는 window는 welcome (세션은 남는다), 마지막 window를 닫으면(<C-w>c)
#     welcome. normal 조작의 welcome 글은 그 조작의 키 ---
export PORCHR_SOCKET="$TMP/core-wel.sock" PORCHR_STATE_DIR="$TMP/state-wel"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
WL="$TMP/wel-dir"; mkdir -p "$WL/docs" "$WL/.porchr/canvas"
printf '# 안내 문서\n\n[다음 문서](next.md) 로 간다\n' > "$WL/.porchr/canvas/guide.md"
printf '# 다음 문서\n\n이어지는 글\n' > "$WL/.porchr/canvas/next.md"
printf '# 캔버스 밖 문서\n' > "$WL/docs/data.md"
nsess() { "$BIN" ls | grep -cE '^[0-9a-f]{8}-' || true; }
win_has() { screen | sed -n '2,/┌ 입력/p' | grep -v '┌ 입력' | grep -q -- "$1"; }
ui --cwd "'$WL'" --plugin "'$NVIM'"
wait_for "Restore" || fail "세션 없이 켜면 시작 화면"
to_welcome || fail "시작 화면을 나눈 새 window는 welcome 글"
wait_for "입력 · NORMAL" || fail "porchr-nvim (welcome)"
has "세션 고르기 *Space Space" || fail "welcome 글에 조작 플러그인의 키 (세션 고르기)"
has "canvas 열기 *Space ff" || fail "welcome 글에 canvas 열기 키"
has "나가기 *Space qq" || fail "welcome 글에 나가기 키"
has "welcome" || fail "머리줄에 welcome"
[ "$(nsess)" = 0 ] || fail "세션 없이 켜면 새 세션을 만들지 않는다: $("$BIN" ls)"
pass "welcome: 새 세션을 만들지 않고 화면 묶음의 사용 안내 (조작 플러그인의 키)"
keys i; text ".porchr/canvas/guide.md 와 docs/data.md 를 본다"; keys Enter
wait_for "$TE" || fail "첫 글을 보내면 새 세션에서 턴"
has "❯ .porchr/canvas/guide.md 와 docs/data.md 를 본다" || fail "그 window가 새 세션의 대화"
has_flat "세션을 연다" && fail "welcome 글이 사라진다"
[ "$(nsess)" = 1 ] || fail "새 세션 하나: $("$BIN" ls)"
"$BIN" ls | grep -q "wel-dir" || fail "새 세션은 띄운 폴더에: $("$BIN" ls)"
WN="$("$BIN" ls | grep -oE '^[0-9a-f-]{36}' | head -1)"
wait_session "$WN" || fail "머리줄이 새 세션"
pass "welcome: 첫 글을 보내면 띄운 폴더에 새 세션을 만들고 그 window가 그 세션"
keys Escape; keys C-k; sleep 0.2
text "/data"; keys Enter; sleep 0.2; text "gf"
wait_for "캔버스가 아니라" || fail "캔버스 폴더 밖의 .md면 gf는 알리기만"
has "캔버스 밖 문서" && fail "캔버스가 아니면 읽지 않는다"
text "/guide"; keys Enter; sleep 0.2; text "gf"
wait_for "안내 문서" || fail "gf: 대화 글의 경로를 canvas buffer로"
at "안내 문서"; [ "$MX" -gt 40 ] || fail "대화 window에서 gf는 오른쪽에 나눠서 (칸 $MX)"
has "❯ .porchr/canvas/guide.md" || fail "대화는 남는다"
pass "gf: 대화 글의 캔버스 경로를 오른쪽 canvas로, 캔버스 폴더 밖이면 알리기만"
text "/다음"; keys Enter; sleep 0.2; text "gf"
wait_for "이어지는 글" || fail "canvas 안 상대 링크: 그 파일의 폴더에서 (.porchr/canvas/next.md)"
win_has "안내 문서" && fail "canvas window에서 gf는 그 window에"
at "이어지는 글"; [ "$MX" -gt 40 ] || fail "그 window 그대로 (칸 $MX)"
keys C-h; sleep 0.2
text "/guide"; keys Enter; sleep 0.2; keys C-w; text "f"
wait_for "안내 문서" || fail "<C-w>f: 아래로 나눠서"
at "안내 문서"; [ "$MX" -lt 40 ] || fail "대화 window 아래 (칸 $MX)"
[ "$MY" -gt "$(line_of '❯ .porchr/canvas/guide.md')" ] || fail "대화 아래 (줄 $MY)"
pass "gf: canvas 안 상대 링크는 그 파일의 폴더에서 그 window에, <C-w>f는 아래로 나눠서"
keys C-k; sleep 0.2
keys C-w; text "o"; sleep 0.3
win_has "안내 문서" && fail "<C-w>o: 대화 window만"
keys Space; text "bd"; sleep 0.3
wait_flat "세션을 연다" || fail "목록의 마지막 세션을 빼면 보일 것이 없는 window는 welcome"
has "welcome" || fail "머리줄 welcome (세션 없는 탭)"
[ "$(nsess)" = 1 ] || fail "Space bd는 세션을 지우지 않는다"
keys Space; text " "; wait_for "세션 고르기\|세션 바꾸기" || fail "welcome에서 Space Space 세션 고르기 창"
keys Enter; wait_for "❯ .porchr/canvas/guide.md" || fail "고른 세션이 welcome window에"
has_flat "세션을 연다" && fail "세션을 열면 welcome이 사라진다"
keys C-w; text "c"; sleep 0.3
wait_flat "세션을 연다" || fail "마지막 window를 닫으면 welcome"
win_has "❯ .porchr/canvas/guide.md" && fail "닫은 window의 대화는 사라진다"
[ "$(line_of 'guide.md')" = 1 ] && fail "마지막 window를 닫으면 buffer 목록도 비운다 (buffer 줄 없음)"
pass "목록의 마지막 세션 빼기·마지막 window 닫기는 welcome (세션은 남는다), welcome에서 세션 고르기"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (welcome)"
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
ui --cwd "'$WL'"
wait_for "Restore" || fail "normal 조작도 시작 화면"
keys C-x; text "+"; wait_flat "세션을 연다" || fail "normal 조작의 새 탭도 welcome"
has "canvas 열기 *Ctrl+x e" || fail "normal 조작의 welcome 글은 그 조작의 키"
[ "$(nsess)" = 1 ] || fail "normal 조작도 켤 때 새 세션을 만들지 않는다"
pass "welcome: normal 조작의 키"
keys C-c; keys C-c; wait_for "\[ui 끝남\]" || fail "나가기 (normal welcome)"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 탭 (porchr#46): 새 탭은 welcome(Space Tab Tab), 탭마다 지금 세션·buffer 목록·세션 트리(열림), gt gT·Space Tab ] [, buffer 줄
#     오른쪽 탭 번호와 그 아래 구분선, 트리 t·canvas 고르기 창 Ctrl+T·<C-w>gf는 새 탭(맨 끝), 마지막 window를 닫으면 그 탭을 닫고 오른쪽
#     탭으로 (마지막 탭이면 왼쪽), Space Tab o 다른 탭 닫기, normal 조작 Ctrl+X + { } 1~9 x ---
export PORCHR_SOCKET="$TMP/core-tab.sock" PORCHR_STATE_DIR="$TMP/state-tab"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
TB="$TMP/tab-dir"; mkdir -p "$TB/.porchr/canvas"
printf '# 탭 문서\n\n탭에서 보는 글\n' > "$TB/.porchr/canvas/tabdoc.md"
# buffer 줄(맨 위 줄) 오른쪽 끝의 탭 번호
tabs_are() { screen | sed -n 1p | grep -qE -- "$1 *\$"; }
wait_tabs() { for _ in $(seq 1 50); do tabs_are "$1" && return 0; sleep 0.1; done; return 1; }
in_win() { screen | sed -n '2,/┌ 입력/p' | grep -v '┌ 입력' | grep -q -- "$1"; }
gone_for() { for _ in $(seq 1 100); do has "$1" || return 0; sleep 0.1; done; return 1; }
gone_flat() { for _ in $(seq 1 100); do has_flat "$1" || return 0; sleep 0.1; done; return 1; }
ui --cwd "'$TB'" --plugin "'$NVIM'"
wait_for "Restore" || fail "시작 화면 (탭)"
to_welcome || fail "welcome (탭)"
wait_for "입력 · NORMAL" || fail "porchr-nvim (탭)"
has "새 탭 *Space Tab Tab" || fail "welcome 글에 새 탭 키"
keys i; text "첫 탭의 글 .porchr/canvas/tabdoc.md"; keys Enter
wait_for "$TE" || fail "첫 탭에 새 세션"
keys Escape; sleep 0.2
tabs_are " 1  2" && fail "탭이 하나면 탭 번호가 없다"
keys Space; keys Tab; keys Tab
wait_flat "세션을 연다" || fail "Space Tab Tab: 새 탭은 welcome"
wait_tabs " 1  2" || fail "탭이 둘이면 buffer 줄 오른쪽에 탭 번호"
in_win "첫 탭의 글" && fail "새 탭에는 앞 탭의 대화가 없다"
has "welcome *$" || fail "새 탭에도 머리줄 (탭 아래 부품은 모든 탭에)"
screen | sed -n 2p | grep -qE "^(▔){20,}" || fail "buffer 줄 아래 구분선은 칸 맨 위 줄 ▔: $(screen | sed -n 2p)"
keys i; text "둘째 탭의 글"; keys Enter
wait_for "❯ 둘째 탭의 글" || fail "둘째 탭의 첫 글은 그 탭의 새 세션"
wait_for "$TE" || fail "둘째 탭의 턴"
keys Escape; sleep 0.2
[ "$("$BIN" ls | grep -cE '^[0-9a-f]{8}-')" = 2 ] || fail "세션 둘: $("$BIN" ls)"
text "gt"; wait_for "❯ 첫 탭의 글" || fail "gt: 다음 탭 (돌아서 첫 탭)"
in_win "둘째 탭의 글" && fail "첫 탭은 그 탭의 세션"
[ -n "$(header_line)" ] || fail "탭을 바꿔도 머리줄 (그 탭의 세션)"
text "gT"; wait_for "❯ 둘째 탭의 글" || fail "gT: 앞 탭"
keys Space; keys Tab; text "["; wait_for "❯ 첫 탭의 글" || fail "Space Tab [: 앞 탭"
keys Space; keys Tab; text "]"; wait_for "❯ 둘째 탭의 글" || fail "Space Tab ]: 다음 탭"
pass "탭: 새 탭은 welcome, 첫 글은 그 탭의 새 세션, 탭마다 지금 세션, gt gT·Space Tab ] [, buffer 줄 오른쪽 탭 번호"
# 세션 트리는 탭마다 (열림): 둘째 탭에서 연 트리는 첫 탭에 없다
keys Space; text "e"; wait_for "세션 2개" || fail "세션 트리 (둘째 탭)"
text "gt"; wait_for "❯ 첫 탭의 글" || fail "gt (트리)"
has "세션 2개" && fail "트리는 연 탭에만 (첫 탭에는 없다)"
text "gT"; wait_for "세션 2개" || fail "둘째 탭으로 오면 그 탭의 트리"
# 트리 t: 커서 줄 세션을 새 탭에 (그 탭의 트리는 닫혀 있다)
keys C-h; sleep 0.2; text "t"
wait_tabs " 1  2  3" || fail "트리 t: 새 탭"
has "세션 2개" && fail "새 탭의 트리는 닫혀 있다"
in_win "❯ 둘째 탭의 글" || fail "트리 t: 커서 줄 세션을 새 탭에"
pass "세션 트리는 탭마다 (연 탭에만), 트리 t는 커서 줄 세션을 새 탭에"
# <C-w>gf: 글 속 경로를 새 탭에 (맨 끝). 탭의 마지막 window를 닫으면 그 탭을 닫고 오른쪽 탭으로 (마지막 탭이면 왼쪽)
text "1gt"; wait_for "❯ 첫 탭의 글" || fail "1gt: 첫 탭"
keys C-k; sleep 0.2; text "/tabdoc"; keys Enter; sleep 0.2; keys C-w; text "gf"
wait_for "탭에서 보는 글" || fail "<C-w>gf: 글 속 경로를 새 탭에"
wait_tabs " 1  2  3  4" || fail "<C-w>gf: 탭이 넷"
in_win "첫 탭의 글" && fail "새 탭은 canvas만 (대화는 앞 탭에)"
text "gT"; wait_for "❯ 둘째 탭의 글" || fail "새 탭은 맨 끝: 그 앞은 트리 t로 연 셋째 탭"
has "세션 2개" && fail "셋째 탭에는 트리가 없다"
text "2gt"; wait_for "세션 2개" || fail "2gt: 트리를 연 둘째 탭"
keys C-w; text "c"
gone_for "세션 2개" || fail "가운데 탭의 마지막 window를 닫으면 그 탭을 닫고 오른쪽 탭(트리가 없는 탭)으로"
in_win "❯ 둘째 탭의 글" || fail "오른쪽 탭은 트리 t로 연 탭"
wait_tabs " 1  2  3" || fail "탭이 셋으로"
text "3gt"; wait_for "탭에서 보는 글" || fail "3gt: canvas 탭 (맨 끝)"
keys C-w; text "c"
wait_for "❯ 둘째 탭의 글" || fail "마지막 탭의 마지막 window를 닫으면 그 탭을 닫고 왼쪽 탭으로"
wait_tabs " 1  2" || fail "탭이 둘로"
pass "<C-w>gf는 맨 끝 새 탭에, 탭의 마지막 window를 닫으면 그 탭을 닫고 오른쪽 탭으로 (마지막 탭이면 왼쪽)"
# canvas 고르기 창 Ctrl+T: 새 탭에. Space Tab o: 다른 탭 모두 닫기 (세션은 남는다)
keys Space; text "ff"; wait_for "캔버스 열기" || fail "canvas 고르기 창 (탭)"
text "tabdoc"; sleep 0.3; keys C-t
wait_for "탭에서 보는 글" || fail "canvas 고르기 창 Ctrl+T: 새 탭에"
wait_tabs " 1  2  3" || fail "Ctrl+T: 탭이 셋"
keys Space; keys Tab; text "o"; sleep 0.3
tabs_are " 1  2" && fail "Space Tab o: 탭 하나"
has "탭에서 보는 글" || fail "Space Tab o: 지금 탭은 남는다"
has "세션 2개" && fail "닫은 탭의 트리도 닫힌다"
[ "$("$BIN" ls | grep -cE '^[0-9a-f]{8}-')" = 2 ] || fail "탭을 닫아도 세션은 남는다"
pass "canvas 고르기 창 Ctrl+T는 새 탭에, Space Tab o는 다른 탭 모두 닫기 (세션은 남는다)"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (탭)"
# normal 조작 (porchr-code keymap): Ctrl+X + 새 탭, { } 앞·다음 탭, 1~9 그 번호의 탭, x 탭 닫기
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
TA="$("$BIN" ls | grep -oE '^[0-9a-f-]{36}' | head -1)"
ui --cwd "'$TB'" "$TA"
wait_for "탭의 글" || fail "normal 조작 (탭)"
keys C-x; text "+"; wait_flat "세션을 연다" || fail "normal Ctrl+X +: 새 탭은 welcome"
wait_tabs " 1  2" || fail "normal: 탭 번호"
keys C-x; text "{"; gone_flat "세션을 연다" || fail "normal Ctrl+X {: 앞 탭"
keys C-x; text "}"; wait_flat "세션을 연다" || fail "normal Ctrl+X }: 다음 탭"
keys C-x; text "1"; gone_flat "세션을 연다" || fail "normal Ctrl+X 1: 첫 탭"
keys C-x; text "2"; wait_flat "세션을 연다" || fail "normal Ctrl+X 2: 둘째 탭"
keys C-x; text "x"; gone_flat "세션을 연다" || fail "normal Ctrl+X x: 탭 닫기 (마지막 탭이라 왼쪽 탭으로)"
tabs_are " 1  2" && fail "normal Ctrl+X x: 탭 하나"
pass "normal 조작: Ctrl+X + 새 탭, { } 앞·다음 탭, 1~9 그 번호의 탭, x 탭 닫기"
keys C-x; keys C-c; wait_for "\[ui 끝남\]" || fail "나가기 (normal 탭)"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 한 탭에서 같은 세션을 여러 window에 (porchr#51): 대화 window를 나누면(<C-w>v) 새 window도 그 세션 (canvas 고르기 창을 띄우지 않는다),
#     window마다 스크롤·글자 커서가 따로, 입력창은 하나라 보낸 글은 세션을 보이는 window 모두에. 나눈 window에서 canvas를 빼도 window는
#     남아 지금 세션을 보인다. 다른 세션으로 가면 지금 window만 그 세션으로 (porchr#52). 목록에서 뺀 세션도 Space bb가 다시 연다 ---
export PORCHR_SOCKET="$TMP/core-same.sock" PORCHR_STATE_DIR="$TMP/state-same"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
export PORCHR_FAKE_SCRIPT_DIR="$TMP/same-script"; mkdir -p "$PORCHR_FAKE_SCRIPT_DIR"
SD="$TMP/same-dir"; mkdir -p "$SD/.porchr/canvas" "$SD/b"
printf '# 같이 볼 문서\n\n문서 글\n' > "$SD/.porchr/canvas/same.md"
# 첫 세션의 긴 답 (window보다 길다: 맨 위 "긴 답 01"과 맨 아래 "긴 답 40"이 한 화면에 다 들지 않는다)
LONG="$(for i in $(seq -w 1 40); do printf '긴 답 %s\\n\\n' "$i"; done)"
printf '{"reply":"%s"}' "$LONG" > "$PORCHR_FAKE_SCRIPT_DIR/same-dir.0.json"
printf '%s' '{"reply":"보낸 글의 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/same-dir.1.json"
printf '%s' '{"reply":"둘째 세션의 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/b.0.json"
# 화면 줄들에 그 글이 몇 번 보이나 (window마다 한 번)
seen_n() { screen | grep -o -- "$1" | wc -l | tr -d ' '; }
wait_seen() { for _ in $(seq 1 100); do [ "$(seen_n "$1")" -ge "$2" ] && return 0; sleep 0.1; done; return 1; }
SA="$("$BIN" new --cwd "$SD")"
"$BIN" prompt "$SA" "긴 답을 줘" --wait > /dev/null
SB="$("$BIN" new --cwd "$SD/b")"
"$BIN" prompt "$SB" "둘째 세션 글" --wait > /dev/null
ui "$SA" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (같은 세션 window)"
wait_for "긴 답 40" || fail "대화는 맨 아래를 보인다"
has "긴 답 01" && fail "대화가 window보다 길어야 한다"
has "┌ 입력 → " && fail "window 하나에 그 세션이면 입력창 제목에 보내는 세션 이름이 없다"
keys C-k; sleep 0.2
keys C-w; text "v"; sleep 0.4
has "캔버스 열기" && fail "<C-w>v: 대화 window를 나누면 canvas 고르기 창을 띄우지 않는다"
wait_seen "긴 답 40" 2 || fail "<C-w>v: 새 window도 그 세션 (두 window가 같은 자리)"
screen | grep "┌ 입력 → " | grep -qF "$(label_of "$SA" | cut -c1-6)" || fail "같은 세션이어도 window가 둘이면 입력창 제목에 보내는 세션 이름"
text "gg"; wait_for "긴 답 01" || fail "gg: 포커스 window만 맨 위로"
at "긴 답 01"; [ "$MX" -gt 50 ] || fail "포커스는 새 window (오른쪽, 칸 $MX)"
[ "$(seen_n "긴 답 01")" = 1 ] || fail "다른 window는 그 자리 그대로 (window마다 스크롤)"
has "긴 답 40" || fail "왼쪽 window는 맨 아래 그대로"
text "G"; wait_seen "긴 답 40" 2 || fail "G: 오른쪽 window도 맨 아래로"
pass "같은 세션 window: <C-w>v는 새 window도 그 세션, window마다 스크롤"
keys C-j; sleep 0.2; keys i; text "둘 다 보이는 글"; keys Enter
wait_seen "❯ 둘 다 보이는 글" 2 || fail "입력창은 하나: 보낸 글이 두 window에"
wait_seen "보낸 글의 답" 2 || fail "답도 두 window에 (맨 아래를 따라간다)"
keys Escape; keys C-k; sleep 0.2
keys Space; text "ff"; wait_for "캔버스 열기" || fail "Space ff canvas 고르기 창 (같은 세션 window)"
text "same"; sleep 0.3; keys Enter
wait_for "같이 볼 문서" || fail "대화 window에서 연 canvas는 오른쪽에 나눠서"
keys Space; text "bd"; sleep 0.4
has "같이 볼 문서" && fail "Space bd: canvas를 목록에서 뺀다"
wait_seen "보낸 글의 답" 3 || fail "나눈 window에서 빼도 window는 남아 지금 세션을 보인다 (세 window)"
pass "같은 세션 window: 입력창의 글은 두 window에, 나눈 window에서 빼도 window가 남는다"
keys Space; text " "; wait_for "세션 고르기\|세션 바꾸기" || fail "Space Space 세션 고르기 창 (같은 세션 window)"
text "둘째"; sleep 0.3; keys Enter
wait_seen "둘째 세션의 답" 1 || fail "다른 세션으로 가면 지금 window가 그 세션"
wait_session "$SB" || fail "머리줄이 둘째 세션"
[ "$(seen_n "둘째 세션의 답")" = 1 ] || fail "지금 window만 그 세션 (window마다 buffer, porchr#52)"
[ "$(seen_n "보낸 글의 답")" = 2 ] || fail "다른 window는 앞 세션 그대로"
screen | grep "┌ 입력 → " | grep -qF "$(label_of "$SB" | cut -c1-6)" || fail "다른 세션도 보이면 입력창 제목에 보내는 세션 이름"
keys Space; text "bd"; sleep 0.4
wait_seen "보낸 글의 답" 3 || fail "Space bd: 지금 세션을 빼면 그 window는 바로 전 buffer(앞 세션)"
wait_session "$SA" || fail "머리줄이 앞 세션"
screen | grep "┌ 입력 → " | grep -qF "$(label_of "$SA" | cut -c1-6)" || fail "window가 셋이면 모두 앞 세션이어도 입력창 제목에 보내는 세션 이름"
keys Space; text "bb"
wait_seen "둘째 세션의 답" 1 || fail "Space bb: 목록에서 뺀 세션도 바로 전 buffer로 다시 연다"
wait_session "$SB" || fail "Space bb: 다시 연 세션에 붙는다"
[ "$(seen_n "보낸 글의 답")" = 2 ] || fail "Space bb: 그 window만"
TOP="$(screen | sed -n 1p)"; grep -qF "$(label_of "$SB" | cut -c1-6)" <<<"$TOP" || fail "다시 연 세션은 목록에 다시 든다: $TOP"
pass "같은 세션 window: 다른 세션으로 가면 지금 window만, Space bb는 목록에서 뺀 세션도 다시 연다"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (같은 세션 window)"
unset PORCHR_FAKE_SCRIPT_DIR
"$BIN" stop > /dev/null

# --- window마다 buffer 따로 (porchr#52): 나눈 window에서 다른 세션으로 가면(Space Space) 그 window만, 머리줄·입력창은 지금 window(마지막
#     포커스)의 세션. 포커스가 없는 window의 세션도 실시간 (밖에서 보낸 글의 답이 흘러 들어온다), 포커스를 옮기면 쓰던 글도 그 세션의 것,
#     H L은 그 window만, 다른 세션을 보이는 window를 닫으면 남은 window의 세션으로 ---
export PORCHR_SOCKET="$TMP/core-own.sock" PORCHR_STATE_DIR="$TMP/state-own"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
export PORCHR_FAKE_SCRIPT_DIR="$TMP/own-script"; mkdir -p "$PORCHR_FAKE_SCRIPT_DIR"
OA="$TMP/own-a"; OB="$TMP/own-b"; mkdir -p "$OA" "$OB"
printf '%s' '{"reply":"에이 첫 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/own-a.0.json"
printf '%s' '{"reply":"에이 둘째 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/own-a.1.json"
printf '%s' '{"reply":"비비 첫 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/own-b.0.json"
printf '%s' '{"reply":"비비 밖에서 온 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/own-b.1.json"
printf '%s' '{"reply":"비비 입력창 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/own-b.2.json"
# 화면 줄들에 그 글이 몇 번 보이나 (window마다 한 번, 앞 장면과 같다: 이 장면만 돌려도 되게)
seen_n() { screen | grep -o -- "$1" | wc -l | tr -d ' '; }
wait_seen() { for _ in $(seq 1 100); do [ "$(seen_n "$1")" -ge "$2" ] && return 0; sleep 0.1; done; return 1; }
SA="$("$BIN" new --cwd "$OA")"
"$BIN" prompt "$SA" "에이 세션 글" --wait > /dev/null
SB="$("$BIN" new --cwd "$OB")"
"$BIN" prompt "$SB" "비비 세션 글" --wait > /dev/null
ui "$SA" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (window마다 buffer)"
wait_for "에이 첫 답" || fail "첫 세션의 대화"
keys C-k; sleep 0.2
keys C-w; text "v"; sleep 0.4
wait_seen "에이 첫 답" 2 || fail "<C-w>v: 새 window도 그 세션"
keys Space; text " "; wait_for "세션 고르기\|세션 바꾸기" || fail "Space Space 세션 고르기 창 (window마다 buffer)"
text "비비"; sleep 0.3; keys Enter
wait_for "비비 첫 답" || fail "세션 고르기: 지금 window(오른쪽)가 그 세션"
wait_session "$SB" || fail "머리줄은 지금 window의 세션"
at "비비 첫 답"; [ "$MX" -gt 50 ] || fail "다른 세션은 지금 window(오른쪽, 칸 $MX)에"
at "에이 첫 답"; [ "$MX" -lt 50 ] || fail "왼쪽 window는 앞 세션 그대로 (칸 $MX)"
[ "$(seen_n "에이 첫 답")" = 1 ] || fail "앞 세션은 왼쪽 window에만"
pass "window마다 buffer: 나눈 window에서 다른 세션으로 가면 그 window만, 머리줄은 그 세션"
keys C-k; sleep 0.2; on_header "$SB" || fail "입력창에서 위로 가면 지금 window(오른쪽)"
keys C-h; wait_session "$SA" || fail "<C-h>: 포커스가 앞 세션의 window로 가면 머리줄이 그 세션"
has "비비 첫 답" || fail "다른 window는 그 세션 그대로"
"$BIN" prompt "$SB" "밖에서 보낸 글" --wait > /dev/null
wait_for "비비 밖에서 온 답" || fail "포커스가 없는 window의 세션도 실시간"
at "비비 밖에서 온 답"; [ "$MX" -gt 50 ] || fail "밖에서 온 답은 오른쪽 window에 (칸 $MX)"
on_header "$SA" || fail "포커스가 없는 window의 글로 지금 세션이 바뀌지 않는다"
pass "window마다 buffer: 포커스로 지금 세션이 바뀌고, 포커스가 없는 window도 실시간"
keys C-j; sleep 0.2; keys i; text "에이에게 보낸 글"; keys Enter
wait_for "에이 둘째 답" || fail "입력창은 지금 window(왼쪽)의 세션으로"
at "에이 둘째 답"; [ "$MX" -lt 50 ] || fail "보낸 글의 답은 왼쪽 window에 (칸 $MX)"
[ "$(seen_n "❯ 에이에게 보낸 글")" = 1 ] || fail "보낸 글은 그 세션의 window에만"
keys i; text "에이 쓰던 글"; wait_for "에이 쓰던 글" || fail "입력창에 쓰던 글"
keys Escape; sleep 0.2
keys C-k; sleep 0.2; keys C-l; wait_session "$SB" || fail "<C-l>: 오른쪽 window로 가면 머리줄이 그 세션"
has "에이 쓰던 글" && fail "쓰던 글은 세션마다: 다른 세션의 window로 가면 그 세션의 쓰던 글 (빈 입력창)"
keys C-h; wait_session "$SA" || fail "<C-h>: 다시 앞 세션"
wait_for "에이 쓰던 글" || fail "앞 세션으로 돌아오면 그 세션의 쓰던 글"
keys C-l; wait_session "$SB" || fail "<C-l>: 다시 오른쪽"
keys C-j; sleep 0.2; keys i; text "비비에게 보낸 글"; keys Enter
wait_for "비비 입력창 답" || fail "입력창은 지금 window(오른쪽)의 세션으로"
at "비비 입력창 답"; [ "$MX" -gt 50 ] || fail "그 답은 오른쪽 window에 (칸 $MX)"
pass "window마다 buffer: 입력창은 지금 window의 세션으로, 쓰던 글은 세션마다"
keys Escape; keys C-k; sleep 0.2
on_header "$SB" || fail "입력창에서 위로 가면 지금 window(오른쪽)"
text "L"; wait_seen "에이 첫 답" 2 || fail "L: 그 window만 다음 buffer (두 window가 앞 세션)"
wait_session "$SA" || fail "L: 지금 window의 세션이 머리줄에"
has "비비 첫 답" && fail "L: 둘째 세션은 어느 window에도 보이지 않는다"
text "H"; wait_for "비비 첫 답" || fail "H: 그 window만 앞 buffer"
wait_session "$SB" || fail "H: 머리줄이 둘째 세션"
[ "$(seen_n "에이 첫 답")" = 1 ] || fail "H: 왼쪽 window는 그대로"
keys C-w; text "c"; sleep 0.4
wait_session "$SA" || fail "<C-w>c: 다른 세션의 window를 닫으면 남은 window의 세션"
has "비비 첫 답" && fail "<C-w>c: 닫은 window의 세션은 보이지 않는다"
has "┌ 입력 → " && fail "<C-w>c: window 하나만 남으면 입력창 제목에 세션 이름이 없다"
pass "window마다 buffer: H L은 그 window만, 닫으면 남은 window의 세션"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (window마다 buffer)"
unset PORCHR_FAKE_SCRIPT_DIR
"$BIN" stop > /dev/null

# --- 캔버스 알림 (porchr#47): 에이전트가 캔버스(세션 main 폴더 .porchr/canvas/ 아래 .md)를 Write·Edit로 쓰면 그 세션을 보는 porchr-ui가
#     porchr.opt.canvas_open대로 한다. notify(기본)면 알리기만 (여는 키 Space fc와 같이, Space fc는 대화 옆에 연다), split이면
#     canvas_split 쪽에 나눠서 (포커스는 입력창 그대로, 다시 쓰면 그 window만 다시 그린다), tab이면 맨 끝 새 탭에 두고 알린다 (지금 탭은
#     그대로). 캔버스 밖의 .md를 써도 아무것도 없다 ---
export PORCHR_SOCKET="$TMP/core-cvw.sock" PORCHR_STATE_DIR="$TMP/state-cvw"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
export PORCHR_FAKE_SCRIPT_DIR="$TMP/cvw-script"; mkdir -p "$PORCHR_FAKE_SCRIPT_DIR"
CVN="$TMP/cvw-n"; CVS="$TMP/cvw-s"; CVT="$TMP/cvw-t"; mkdir -p "$CVN" "$CVS" "$CVT"
# 각본: <폴더 이름>.<턴>.json. 첫 턴은 캔버스 밖 .md와 캔버스를 쓰고, 둘째 턴은 같은 캔버스를 고친다
python3 -I - "$PORCHR_FAKE_SCRIPT_DIR" "$CVN" "$CVS" "$CVT" <<'PY'
import json, os, sys
out = sys.argv[1]
for d in sys.argv[2:]:
    name = os.path.basename(d)
    plan = os.path.join(d, ".porchr/canvas/f-1/계획.md")
    first = {"calls": [{"tool": "Write", "input": {"file_path": os.path.join(d, "notes.md"), "content": "# 밖의 문서\n"}},
                       {"tool": "Write", "input": {"file_path": plan, "content": "# 계획\n\n- 첫 할 일\n"}}], "reply": "계획을 썼다"}
    second = {"calls": [{"tool": "Edit", "input": {"file_path": plan, "old_string": "- 첫 할 일", "new_string": "- 첫 할 일\n- 고친 할 일"}}], "reply": "계획을 고쳤다"}
    json.dump(first, open(os.path.join(out, name + ".0.json"), "w"), ensure_ascii=False)
    json.dump(second, open(os.path.join(out, name + ".1.json"), "w"), ensure_ascii=False)
PY
in_win() { screen | sed -n '2,/┌ 입력/p' | grep -v '┌ 입력' | grep -q -- "$1"; }
CWN="$("$BIN" new --cwd "$CVN")"
ui "$CWN" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (캔버스 알림)"
keys i; text "계획을 캔버스에 써 줘"; keys Enter
wait_for "에이전트가 캔버스를 썼다: f-1/계획 (<leader>fc 열기)" || fail "notify: 알린다 (여는 키와 같이, 엔진 안내 글은 leader를 <leader>로 적는다)"
wait_for "계획을 썼다" || fail "그 턴이 끝난다"
in_win "첫 할 일" && fail "notify: 캔버스를 띄우지 않는다"
has "밖의 문서" && fail "캔버스 밖의 .md는 알리지도 띄우지도 않는다"
[ "$(count "에이전트가 캔버스를 썼다")" = 1 ] || fail "캔버스 밖의 .md는 알리지 않는다 (알림 하나)"
keys Escape; keys Space; text "fc"; wait_for "첫 할 일" || fail "Space fc: 에이전트가 쓴 캔버스를 연다"
at "첫 할 일"; [ "$MX" -gt 40 ] || fail "Space fc는 대화 옆 오른쪽에 (칸 $MX)"
keys C-h; sleep 0.2; keys C-j; sleep 0.2; keys i; text "계획을 고쳐 줘"; keys Enter
wait_for "고친 할 일" || fail "보이는 캔버스는 다시 그린다"
wait_for "계획을 고쳤다" || fail "둘째 턴이 끝난다"
[ "$(count "에이전트가 캔버스를 썼다")" -le 1 ] || fail "이미 보이는 캔버스는 다시 알리지 않는다"
pass "캔버스 알림 notify: 알리기만 (Space fc), 캔버스 밖 .md는 없음, Space fc는 대화 옆, 보이면 다시 그리기만"
keys Escape; keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (캔버스 notify)"
# split, 아래: 포커스는 입력창 그대로, 다시 써도 그 window만
printf 'porchr.opt.canvas_open = "split"\nporchr.opt.canvas_split = "below"\n' > "$TMP/init.lua"
CWS="$("$BIN" new --cwd "$CVS")"
ui "$CWS" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (캔버스 split)"
keys i; text "계획을 캔버스에 써 줘"; keys Enter
wait_for "첫 할 일" || fail "split: 에이전트가 쓴 캔버스를 나눠서 띄운다"
wait_for "┌ 입력 → " || fail "split: 세션 하나 + canvas로 나눠도 입력창 제목에 보내는 세션 이름"
wait_for "계획을 썼다" || fail "그 턴이 끝난다 (split)"
at "첫 할 일"; [ "$MY" -gt "$(line_of '❯ 계획을 캔버스에')" ] || fail "canvas_split = below: 대화 아래 (줄 $MY)"
has "에이전트가 캔버스를 썼다" && fail "split: 띄우면 알리지 않는다"
keys i; text "계획을 고쳐 줘"; wait_for "│계획을 고쳐 줘" || fail "split: 포커스는 입력창 그대로 (i로 친 글이 입력창에)"
keys Enter
wait_for "고친 할 일" || fail "split: 보이는 캔버스는 다시 그린다"
wait_for "계획을 고쳤다" || fail "둘째 턴이 끝난다 (split)"
[ "$(count "고친 할 일")" = 1 ] || fail "split: 다시 써도 window 하나"
pass "캔버스 알림 split (below): 나눠서 띄우고 포커스는 입력창, 다시 쓰면 그 window만"
keys Escape; keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (캔버스 split)"
# tab: 맨 끝 새 탭에 두고 알린다, 지금 탭은 그대로
printf 'porchr.opt.canvas_open = "tab"\n' > "$TMP/init.lua"
CWT="$("$BIN" new --cwd "$CVT")"
ui "$CWT" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (캔버스 tab)"
keys i; text "계획을 캔버스에 써 줘"; keys Enter
wait_for "에이전트가 쓴 캔버스를 2번 탭에 열었다: f-1/계획" || fail "tab: 새 탭에 두고 알린다"
screen | sed -n 1p | grep -qE " 1  2 *$" || fail "tab: 탭이 둘 (buffer 줄 오른쪽 탭 번호): $(screen | sed -n 1p)"
in_win "첫 할 일" && fail "tab: 지금 탭은 그대로 (그 탭으로 가지 않는다)"
keys i; text "탭 확인"; wait_for "│탭 확인" || fail "tab: 포커스는 입력창 그대로 (i로 친 글이 입력창에)"
keys Escape; text "gt"; wait_for "첫 할 일" || fail "gt로 그 탭에 가면 캔버스"
pass "캔버스 알림 tab: 맨 끝 새 탭에 두고 알린다, 지금 탭은 그대로"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (캔버스 tab)"
rm "$TMP/init.lua"
unset PORCHR_FAKE_SCRIPT_DIR
"$BIN" stop > /dev/null

# --- 에이전트가 화면을 다룬다 (porchr#53): 에이전트가 MCP 도구 ui_open으로 캔버스를 오른쪽에, 다른 세션을 아래에·새 탭에 열고 ui_view로 화면을
#     읽는다. 포커스·지금 탭·입력창이 보내는 세션은 그대로다 (쓰던 글이 다른 세션으로 가지 않게). 이미 보이면 다시 열지 않는다 ---
export PORCHR_SOCKET="$TMP/core-aui.sock" PORCHR_STATE_DIR="$TMP/state-aui"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
export PORCHR_FAKE_SCRIPT_DIR="$TMP/aui-script" PORCHR_FAKE_MCP_LOG="$TMP/aui-mcp.log"; mkdir -p "$PORCHR_FAKE_SCRIPT_DIR"; : > "$TMP/aui-mcp.log"
AUD="$TMP/aui-d"; AUO="$TMP/aui-o"; mkdir -p "$AUD/.porchr/canvas/f-1" "$AUO"
printf '# 계획\n\n- 첫 할 일\n' > "$AUD/.porchr/canvas/f-1/계획.md"
printf '{"reply":"옆 세션의 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/aui-o.0.json"
printf '{"reply":"탭 세션의 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/aui-o.g1.0.json"
in_win() { screen | sed -n '2,/┌ 입력/p' | grep -v '┌ 입력' | grep -q -- "$1"; }
AUB="$("$BIN" new --cwd "$AUO")"; "$BIN" prompt "$AUB" "옆 세션의 질문" --wait > /dev/null
AUT="$("$BIN" new --cwd "$AUO")"; "$BIN" prompt "$AUT" "탭 세션의 질문" --wait > /dev/null
AUM="$("$BIN" new --cwd "$AUD")"
python3 -I - "$PORCHR_FAKE_SCRIPT_DIR" "$AUB" "$AUT" <<'PY'
import json, os, sys
out, beside, tab = sys.argv[1:4]
o = lambda **a: {"name": "ui_open", "arguments": a}
first = {"calls": [o(canvas="f-1/계획", where="right"), o(session_id=beside[:8], where="below"), {"name": "ui_view", "arguments": {}}], "reply": "둘을 띄웠다"}
second = {"calls": [o(session_id=tab, where="tab"), o(canvas="f-1/계획", where="left"), o(session_id=tab, window=1), {"name": "ui_view", "arguments": {}}], "reply": "탭에도 열었다"}
json.dump(first, open(os.path.join(out, "aui-d.0.json"), "w"), ensure_ascii=False)
json.dump(second, open(os.path.join(out, "aui-d.1.json"), "w"), ensure_ascii=False)
PY
aui_log() { python3 -I -c 'import json,sys; rows=[json.loads(l) for l in open(sys.argv[1])]; rows=[r for r in rows if r.get("name")==sys.argv[2]]; print(json.dumps(rows[int(sys.argv[3])], ensure_ascii=False))' "$TMP/aui-mcp.log" "$1" "$2"; }
ui "$AUM" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (화면 도구)"
keys i; text "계획과 옆 세션을 띄워 줘"; keys Enter
wait_for "첫 할 일" || fail "ui_open: 캔버스를 연다: $(cat "$TMP/aui-mcp.log")"
wait_for "옆 세션의 답" || fail "ui_open: 다른 세션의 대화를 연다 (그 세션을 구독해 글이 온다)"
wait_for "둘을 띄웠다" || fail "그 턴이 끝난다 (화면 도구)"
at "첫 할 일"; [ "$MX" -gt 40 ] || fail "where = right: 대화 오른쪽에 (칸 $MX)"
at "옆 세션의 답"; [ "$MX" -lt 40 ] && [ "$MY" -gt "$(line_of '❯ 계획과 옆 세션을')" ] || fail "where = below: 부른 세션의 window 아래 (칸 $MX 줄 $MY)"
aui_log ui_view 0 | grep -q '(1 / 3) | 2' || fail "ui_view: window의 배치: $(aui_log ui_view 0)"
aui_log ui_view 0 | grep -q "window 1: session $AUM .*(the user's current window)" || fail "ui_view: 지금 window는 그대로: $(aui_log ui_view 0)"
# 포커스는 입력창, 보내는 곳은 부른 세션 그대로
keys i; text "탭에도 열어 줘"; wait_for "│탭에도 열어 줘" || fail "포커스는 입력창 그대로 (i로 친 글이 입력창에)"
keys Enter
wait_for "에이전트가 2번 탭에 열었다" || fail "where = tab: 보이지 않는 곳에 열면 알린다: $(cat "$TMP/aui-mcp.log")"
wait_for "탭에도 열었다" || fail "보낸 글은 부른 세션으로 간다"
[ "$(aui_log ui_view 1 | grep -o 'canvas f-1/계획' | wc -l | tr -d ' ')" = 1 ] || fail "이미 보이는 캔버스는 다시 열지 않는다: $(aui_log ui_view 1)"
aui_log ui_open 3 | grep -q 'Already open' || fail "이미 보이면 그 window를 답한다: $(aui_log ui_open 3)"
aui_log ui_open 4 | grep -q "Not opened: that window is the user's current window" || fail "지금 window는 바꾸지 않는다 (도구 오류): $(aui_log ui_open 4)"
screen | sed -n 1p | grep -qE " 1  2 *$" || fail "탭이 둘: $(screen | sed -n 1p)"
in_win "탭 세션의 답" && fail "그 탭으로 가지 않는다"
pass "화면 도구: 에이전트가 캔버스를 오른쪽에·다른 세션을 아래에·새 탭에 연다, 포커스·지금 탭·보내는 세션은 그대로, 이미 보이면 다시 열지 않는다"
keys Escape; text "gt"; wait_for "탭 세션의 답" || fail "gt로 그 탭에 가면 그 세션"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (화면 도구)"
unset PORCHR_FAKE_SCRIPT_DIR PORCHR_FAKE_MCP_LOG
"$BIN" stop > /dev/null

# --- 긴 세션을 지정해 띄우기 (porchr-ui#28): 이벤트가 1024개 넘는 세션을 지정해 띄워도 뜬다. 전에는 켤 때 구독한 세션의 지난 이벤트가
#     알림 채널(1024칸)을 채워 그 뒤에 온 세션 목록 답을 읽지 못하고 빈 화면으로 멈췄다 ---
export PORCHR_SOCKET="$TMP/core-long.sock" PORCHR_STATE_DIR="$TMP/state-long"; answered
printf "$KO" > "$PORCHR_CONFIG"
# 녹화의 첫 글 조각을 1300개로 (조각마다 이벤트 하나)
python3 -I - "$CORE/fixtures/claude/multiturn.jsonl" "$TMP/long.jsonl" <<'PY'
import json, sys
out, done = [], False
for line in open(sys.argv[1], encoding="utf-8"):
    m = json.loads(line).get("msg", {})
    if not done and m.get("type") == "stream_event" and m["event"].get("delta", {}).get("type") == "text_delta":
        for i in range(1, 1301):
            c = json.loads(line)
            c["msg"]["event"]["delta"]["text"] = f"조각 {i}\n\n" if i < 1300 else "마지막 조각"
            out.append(json.dumps(c, ensure_ascii=False))
        done = True
        continue
    out.append(line.rstrip("\n"))
open(sys.argv[2], "w", encoding="utf-8").write("\n".join(out) + "\n")
PY
export PORCHR_FAKE_FIXTURE="$TMP/long.jsonl" PORCHR_FAKE_DELAY=0
LONG="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$LONG" "길게 답해" --wait > /dev/null
LONGN="$("$BIN" events "$LONG" | wc -l | tr -d ' ')"
[ "$LONGN" -gt 1100 ] || fail "긴 세션의 이벤트가 1100개 넘게 ($LONGN)"
ui "$LONG" --plugin "'$NVIM'"
wait_for "마지막 조각" || fail "이벤트가 1024개 넘는 세션(${LONGN}개)을 지정해 띄워도 대화가 뜬다"
wait_for "입력 · NORMAL" || fail "porchr-nvim (긴 세션)"
pass "이벤트가 1024개 넘는 세션을 지정해 띄우기 (${LONGN}개)"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (긴 세션)"
"$BIN" stop > /dev/null

# --- 닫을 때 코어 (porchr#58): porchr-ui가 띄운 코어에서 마지막 porchr-ui를 닫으면 코어 설정 [core] on_ui_quit대로. stop은 도는 턴이 있으면
#     묻고(아니오면 그대로, 예면 코어도 끈다) 없으면 묻지 않고 끈다, drain(기본)은 하던 일을 마치면 코어가 꺼지고 답을 기다리는 턴은 기다리지
#     않는다, keep은 남기고 "코어가 아직 돈다" 줄. 다른 porchr-ui가 붙어 있거나 CLI가 띄운 코어면 전처럼 ---
export PORCHR_SOCKET="$TMP/core-quit.sock" PORCHR_STATE_DIR="$TMP/state-quit"; answered
quit_conf() { printf 'lang = "ko"\n[core]\non_ui_quit = "%s"\n' "$1" > "$PORCHR_CONFIG"; }
core_up() { [ -S "$PORCHR_SOCKET" ]; }
# 코어가 꺼질 때까지 (0.1초 × $1)
core_gone() { for _ in $(seq 1 "${1:-100}"); do core_up || return 0; sleep 0.1; done; return 1; }
# 같은 tmux 세션의 창 1에 둘째 porchr-ui (세션 없이: 시작 화면, 폴더 $1)
screen1() { "${TM[@]}" capture-pane -t ui:1 -p 2>/dev/null; }
ui1() {
  "${TM[@]}" new-window -d -t ui:1 \
    "env PATH='$PATH' PORCHR_UI_CLIPBOARD=off PORCHR_SOCKET='$PORCHR_SOCKET' PORCHR_STATE_DIR='$PORCHR_STATE_DIR' PORCHR_CONFIG='$PORCHR_CONFIG' PORCHR_DATA_DIR='$PORCHR_DATA_DIR' '$UI' --no-keymap --cwd '$1'; echo '[ui 끝남]'; sleep 60"
  for _ in $(seq 1 100); do screen1 | grep -q "welcome" && return 0; sleep 0.1; done
  fail "둘째 porchr-ui가 떠야 한다"
}
wait1() { for _ in $(seq 1 100); do screen1 | grep -q -- "$1" && return 0; sleep 0.1; done; return 1; }
export PORCHR_FAKE_SCRIPT_DIR="$TMP/quit-script"; mkdir -p "$PORCHR_FAKE_SCRIPT_DIR" "$SANDBOX/quitstop" "$SANDBOX/quitdrain" "$SANDBOX/quitwait"
printf '%s' '{"sleep":60,"reply":"멈출 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/quitstop.0.json"
printf '%s' '{"sleep":4,"reply":"drain이 기다린 답"}' > "$PORCHR_FAKE_SCRIPT_DIR/quitdrain.0.json"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/permission_stdio.jsonl" PORCHR_FAKE_DELAY=0.002
quit_conf stop
# 코어가 없다: porchr-ui가 띄운다 (porchr-ui가 띄운 코어)
ui --no-keymap --cwd "'$SANDBOX/quitstop'"
core_up || fail "porchr-ui가 코어를 띄운다"
text "n"; wait_for "┌ 입력" || fail "시작 화면 n: 새 세션"
text "길게 일해"; keys Enter
wait_for "$SPIN" || fail "닫을 때 코어: 턴이 돈다"
keys C-q
wait_for "porchr-ui 닫기: 코어도 끈다" || fail "stop이고 도는 턴이 있으면 닫기 전에 묻는다"
has "코어도 같이 꺼져 하던 일이 멈춘다: 도는 턴 1개" || fail "확인 창에 도는 턴 수"
has "y·Enter 닫기 · n·Esc 그만두기" || fail "확인 창 안내 줄"
sleep 0.4; keys n; sleep 0.3
has "\[ui 끝남\]" && fail "아니오면 닫지 않는다"
has "porchr-ui 닫기: 코어도 끈다" && fail "아니오면 확인 창이 닫힌다"
core_up || fail "아니오면 코어도 그대로"
keys C-q; wait_for "porchr-ui 닫기: 코어도 끈다" || fail "다시 묻는다"
# 창을 띄워 둔 사이 다른 porchr-ui가 붙었다: 예를 골라도 다시 물어 코어는 끄지 않는다
ui1 "$SANDBOX/quitstop"
sleep 0.4; keys y
wait_for "\[ui 끝남\]" || fail "예면 닫는다 (다른 porchr-ui가 붙었다)"
has "porchr-ui와 코어를 닫았다" && fail "창을 띄운 사이 다른 porchr-ui가 붙었으면 예여도 코어를 끄지 않는다"
sleep 1; core_up || fail "다른 porchr-ui가 붙어 있으면 코어는 그대로"
# 마지막 porchr-ui: 묻고 예면 코어도 끈다
"${TM[@]}" send-keys -t ui:1 C-q
wait1 "porchr-ui 닫기: 코어도 끈다" || fail "마지막 porchr-ui를 닫으면 묻는다: $(screen1 | tail -5)"
sleep 0.4; "${TM[@]}" send-keys -t ui:1 y
wait1 "\[ui 끝남\]" || fail "예면 닫는다"
screen1 | grep -q "porchr-ui와 코어를 닫았다" || fail "닫은 뒤 줄: 코어도 닫았다: $(screen1 | tail -5)"
core_gone 30 || fail "예면 코어도 꺼진다"
pass "stop: 도는 턴이 있으면 묻는다 (아니오면 그대로, 예면 다시 묻고 porchr-ui와 코어를 같이 닫는다, 그사이 다른 porchr-ui가 붙었으면 끄지 않는다)"
ui --no-keymap --cwd "'$SANDBOX/quitstop'"
keys C-q; wait_for "\[ui 끝남\]" || fail "stop: 턴이 없으면 바로 닫는다"
has "porchr-ui 닫기: 코어도 끈다" && fail "턴이 없으면 묻지 않는다"
has "porchr-ui와 코어를 닫았다" || fail "닫은 뒤 줄 (welcome)"
core_gone 30 || fail "stop: 턴이 없어도 코어를 끈다"
pass "stop: 도는 턴이 없으면 묻지 않고 코어도 끈다"
quit_conf drain
ui --no-keymap --cwd "'$SANDBOX/quitwait'"
text "n"; wait_for "┌ 입력" || fail "시작 화면 n: 새 세션"
text "target.txt 파일의 내용을 정확히 allowed 한 단어로 바꿔줘."; keys Enter
wait_for "❯ 1. 허용" || fail "drain: 답을 기다리는 턴"
keys C-q; wait_for "\[ui 끝남\]" || fail "drain: 바로 닫는다 (묻지 않는다)"
has "답을 기다리던 턴 1개는 코어와 같이 멈춘다" || fail "drain: 답을 기다리는 턴만 있으면 코어가 꺼지며 멈춘다고 알린다"
has "코어가 아직 돈다" && fail "drain: 기다릴 일이 없으면 코어가 아직 돈다는 줄은 없다"
core_gone 100 || fail "drain: 답을 기다리는 턴은 기다리지 않고 코어가 꺼진다"
pass "drain: 답을 기다리는 턴은 기다리지 않고 코어가 꺼진다 (그 턴이 멈춘다고 알린다)"
ui --no-keymap --cwd "'$SANDBOX/quitdrain'"
text "n"; wait_for "┌ 입력" || fail "시작 화면 n: 새 세션"
text "조금 일해"; keys Enter
wait_for "$SPIN" || fail "drain: 턴이 돈다"
keys C-q; wait_for "\[ui 끝남\]" || fail "drain: 도는 턴이 있어도 묻지 않고 닫는다"
has "코어가 아직 돈다 (도는 턴 1개): 하던 일을 마치면 스스로 꺼진다. 지금 끄려면: porchr stop" || fail "drain: 코어가 아직 돈다는 줄"
has "porchr-ui를 닫았다 (다시 보기: porchr ui [0-9a-f]\{8\})" || fail "drain: 세션 줄은 다시 보는 명령만"
core_up || fail "drain: 턴이 도는 동안은 코어가 남는다"
core_gone 200 || fail "drain: 턴이 끝나면 코어가 스스로 꺼진다"
grep -rq "drain이 기다린 답" "$PORCHR_STATE_DIR/sessions" || fail "drain: 턴을 끝까지 마쳤다"
pass "drain: 도는 턴은 끝까지 마치고 코어가 스스로 꺼진다 (닫은 뒤 줄)"
# 다른 porchr-ui가 붙어 있으면 코어와 상관없다: 마지막 것을 닫을 때 설정대로 (keep)
quit_conf keep
ui --no-keymap --cwd "'$SANDBOX/quitdrain'"
ui1 "$SANDBOX/quitdrain"
keys C-q; wait_for "\[ui 끝남\]" || fail "keep: 첫 porchr-ui 닫기"
has "코어가 아직 돈다" && fail "다른 porchr-ui가 붙어 있으면 코어 줄이 없다"
sleep 3; core_up || fail "다른 porchr-ui가 붙어 있으면 코어는 그대로"
"${TM[@]}" send-keys -t ui:1 C-q
wait1 "\[ui 끝남\]"
screen1 | grep -q "코어가 아직 돈다. 지금 끄려면: porchr stop" || fail "keep: 마지막 porchr-ui를 닫으면 코어가 아직 돈다는 줄: $(screen1 | tail -5)"
sleep 3; core_up || fail "keep: 코어를 남긴다"
pass "keep: 마지막 porchr-ui를 닫아도 코어를 남기고 알린다, 다른 porchr-ui가 붙어 있으면 줄이 없다"
"$BIN" stop > /dev/null
# CLI가 띄운 코어는 설정과 상관없이 전처럼 (drain이어도 꺼지지 않는다)
quit_conf drain
SQ="$("$BIN" new --cwd "$SANDBOX/quitwait")"
ui "$SQ" --no-keymap
keys C-q; wait_for "\[ui 끝남\]" || fail "CLI가 띄운 코어: 닫기"
has "에이전트는 코어에서 계속 돈다" || fail "CLI가 띄운 코어: 전처럼 세션 줄"
has "코어가 아직 돈다" && fail "CLI가 띄운 코어: 코어 줄은 없다"
sleep 4; core_up || fail "CLI가 띄운 코어는 drain이어도 꺼지지 않는다"
"$BIN" stop > /dev/null
unset PORCHR_FAKE_SCRIPT_DIR
printf "$KO" > "$PORCHR_CONFIG"
pass "CLI가 띄운 코어: 닫아도 전처럼 남는다"

# --- 코어를 띄울 때 (porchr#58): --started-by를 모르는 옛 porchr면 인자 없이 다시 띄워 켜진다 (그 코어는 사용자가 띄운 코어처럼 drain이어도
#     남는다). 코어를 띄우는 데 1초 넘게 걸리면 화면을 그리기 전에 터미널에 한 줄, 다시 붙기(Ctrl+R)는 기다리기 전에 알림 ---
export PORCHR_SOCKET="$TMP/core-start.sock" PORCHR_STATE_DIR="$TMP/state-start"; answered
printf 'lang = "ko"\n[core]\non_ui_quit = "drain"\n' > "$PORCHR_CONFIG"
mkdir -p "$TMP/oldbin" "$TMP/slowbin" "$SANDBOX/corestart"
# 옛 porchr: --started-by를 모른다 (사용법 오류 2). 받은 인자를 적는다
cat > "$TMP/oldbin/porchr" <<SH
#!/bin/bash
echo "\$*" >> "$TMP/oldbin/calls"
for a in "\$@"; do [ "\$a" = "--started-by" ] && { echo "error: unexpected argument '--started-by' found" >&2; exit 2; }; done
exec "$BIN" "\$@"
SH
# 늦게 뜨는 코어: daemon이면 2초 뒤에
cat > "$TMP/slowbin/porchr" <<SH
#!/bin/bash
[ "\$1" = daemon ] && sleep 2
exec "$BIN" "\$@"
SH
chmod +x "$TMP/oldbin/porchr" "$TMP/slowbin/porchr"
UI_ENV="PORCHR_BIN='$TMP/oldbin/porchr'"
ui --no-keymap --cwd "'$SANDBOX/corestart'"
[ -S "$PORCHR_SOCKET" ] || fail "옛 porchr여도 코어가 뜬다"
grep -qx -- "daemon --started-by porchr-ui" "$TMP/oldbin/calls" || fail "먼저 --started-by로 띄운다: $(cat "$TMP/oldbin/calls")"
grep -qx -- "daemon" "$TMP/oldbin/calls" || fail "옛 porchr면 인자 없이 다시 띄운다: $(cat "$TMP/oldbin/calls")"
keys C-q; wait_for "\[ui 끝남\]" || fail "옛 porchr: 닫기"
has "코어가 아직 돈다" && fail "인자 없이 띄운 코어는 porchr-ui가 띄운 코어가 아니다: 코어 줄이 없다"
sleep 4; [ -S "$PORCHR_SOCKET" ] || fail "인자 없이 띄운 코어는 drain이어도 남는다"
"$BIN" stop > /dev/null
pass "--started-by를 모르는 옛 porchr면 인자 없이 다시 띄워 켜진다 (사용자가 띄운 코어처럼 남는다)"
UI_ENV="PORCHR_BIN='$TMP/slowbin/porchr'"
ui --no-keymap --cwd "'$SANDBOX/corestart'"
[ -S "$PORCHR_SOCKET" ] || fail "늦게 뜨는 코어"
"$BIN" stop > /dev/null
wait_for "코어와 연결이 끊겼다" || fail "코어를 끄면 끊겼다고"
text "n"; wait_for "연결이 끊겨 하지 못했다" || fail "끊겨 있을 때 시작 화면 n은 알리기만"
has "┌ 입력" && fail "끊겨 있을 때 n: 시작 화면에 남는다 (입력창이 없다)"
keys C-r
wait_for "코어에 다시 붙는 중" || fail "다시 붙기(코어를 띄운다)는 기다리기 전에 알림"
wait_for "코어에 다시 붙었다" || fail "늦게 뜬 코어에 다시 붙는다"
keys C-q; wait_for "\[ui 끝남\]" || fail "늦게 뜨는 코어: 닫기"
has "porchr-ui: 코어를 띄우는 중" || fail "코어를 띄우는 데 1초 넘게 걸리면 화면을 그리기 전에 터미널에 한 줄"
UI_ENV=""
for _ in $(seq 1 50); do [ -S "$PORCHR_SOCKET" ] || break; sleep 0.1; done
"$BIN" stop > /dev/null 2>&1 || true
pass "코어를 띄우는 데 오래 걸리면: 켤 때 터미널에 한 줄, 다시 붙기(Ctrl+R)는 기다리기 전에 알림. 끊겨 있을 때 시작 화면 n은 알리기만"

# --- flash식 찾기 (porchr-ui#33): porchr-nvim의 s는 친 글이 맞는 보이는 곳마다 그 뒤 글자 칸에 이름표를 덮어 그리고, 이름표 키로 그리로 간다
#     (터미널 키가 그 길을 지난다). f는 찾는 글자를 이름표 색(terminal 테마: 분홍 바탕)으로 칠했다가 다른 키로 커서가 움직이면 끈다 ---
export PORCHR_SOCKET="$TMP/core-flash.sock" PORCHR_STATE_DIR="$TMP/state-flash"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
FL="$("$BIN" new --cwd "$SANDBOX")"
ui "$FL" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "porchr-nvim (flash)"
keys i; text "abc abc"; keys Escape; text "0"
text "sb"
wait_for "│aba abs *│" || fail "s b: 맞는 b 뒤 글자 칸에 이름표 a s (b 뒤 c는 이름표가 아니다)"
text "s"
wait_for "│abc abc *│" || fail "이름표를 치면 이름표가 사라진다"
text "x"
wait_for "│abc ac *│" || fail "이름표 s로 둘째 b에 갔다 (x가 그 글자를 지운다)"
pass "flash s: 이름표가 그 글자 칸에 보이고 이름표 키로 그리로 간다 (입력창)"
# 입력창 "│<글>" 줄의 그 글 글자마다 바탕이 분홍(이름표 색)이면 M, 아니면 .
flash_bgs() {
  "${TM[@]}" capture-pane -t ui -p -e | python3 -I -c '
import re, sys
want = sys.argv[1]
for raw in sys.stdin.read().split("\n"):
    chars, bg = [], "-"
    for tok in re.split(r"(\x1b\[[0-9;]*m)", raw):
        if tok.startswith("\x1b["):
            ps = tok[2:-1].split(";") if tok[2:-1] else ["0"]
            i = 0
            while i < len(ps):
                p = ps[i]
                if p in ("", "0", "49"):
                    bg = "-"
                elif p in ("38", "48"):
                    n = 3 if ps[i + 1] == "5" else 5
                    if p == "48":
                        bg = ";".join(ps[i + 1:i + n])
                    i += n - 1
                elif p.isdigit() and (40 <= int(p) <= 47 or 100 <= int(p) <= 107):
                    bg = p
                i += 1
            continue
        chars.extend((c, bg) for c in tok)
    text = "".join(c for c, _ in chars)
    at = text.find("│" + want)
    if at >= 0:
        print("".join("M" if b in ("45", "5;5") else "." for _, b in chars[at + 1:at + 1 + len(want)]))
        break
' "$1"
}
text "0"; sleep 0.3
[ "$(flash_bgs "abc ac")" = "......" ] || fail "찾기 전에는 칠하지 않는다: $(flash_bgs "abc ac")"
text "fc"
for _ in $(seq 1 30); do [ "$(flash_bgs "abc ac")" = "..M..M" ] && break; sleep 0.1; done
[ "$(flash_bgs "abc ac")" = "..M..M" ] || fail "f c: 찾는 글자 c 둘을 이름표 색으로: $(flash_bgs "abc ac")"
text "l"
for _ in $(seq 1 30); do [ "$(flash_bgs "abc ac")" = "......" ] && break; sleep 0.1; done
[ "$(flash_bgs "abc ac")" = "......" ] || fail "다른 키로 커서가 움직이면 칠을 끈다: $(flash_bgs "abc ac")"
pass "flash f: 찾는 글자를 이름표 색으로 칠했다가 다른 키로 움직이면 끈다"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (flash)"
"$BIN" stop > /dev/null

# --- 시작 화면·되살리기 (porchr#79): 세션 없이 켜면 입력창 없는 시작 화면 (제목과 메뉴, 조작 방식과 상관없이 같은 한 글자 키 f c s r n / e q).
#     n은 띄운 폴더에 새 세션(porchr#104), 남긴 화면이 없으면 s는 알리기만. 닫을 때 띄운 폴더마다 ui-snapshot(탭·window 나눔·window마다 buffer·buffer 목록·
#     트리 열림·지금 탭과 window)을 상태 폴더에 남기고, 다음에 켠 시작 화면의 s가 묻지 않고 되살린다 (지운 세션은 건너뛴다). e는 세션 트리, 트리에서
#     연 세션이 시작 화면 자리에 (입력창이 뜬다), r은 최근 활동 순 고르기 창, f는 세션 고르기 창, /는 세션 찾기 창, c는 캔버스 고르기 창, q는 나가기.
#     normal 조작도 같은 키 ---
export PORCHR_SOCKET="$TMP/core-startscr.sock" PORCHR_STATE_DIR="$TMP/state-startscr"; answered
printf "$KO" > "$PORCHR_CONFIG"
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
SD="$TMP/start-dir"; mkdir -p "$SD/.porchr/canvas"
printf '# 시작 문서\n\n되살릴 캔버스\n' > "$SD/.porchr/canvas/startdoc.md"
st_tabs() { screen | sed -n 1p | grep -qE -- "$1 *\$"; }
wait_st_tabs() { for _ in $(seq 1 50); do st_tabs "$1" && return 0; sleep 0.1; done; return 1; }
st_snap() { ls "$PORCHR_STATE_DIR"/ui-snapshots/*.json 2>/dev/null | head -1; }
ui --cwd "'$SD'" --plugin "'$NVIM'"
wait_for "Restore" || fail "세션 없이 켜면 시작 화면 (메뉴 Restore)"
for w in "세션 찾기 *f" "캔버스 찾기 *c" "Restore *s" "최근 세션 *r" "새 세션 *n" "세션 글 찾기 */" "세션 트리 *e" "나가기 *q"; do
  has "$w" || fail "시작 화면 메뉴: $w"
done
has "porchr" || fail "시작 화면 제목 porchr"
has "┌ 입력" && fail "시작 화면에는 입력창이 없다"
has_flat "세션을 연다" && fail "시작 화면은 welcome이 아니다"
text "s"; wait_for "되살릴 화면이 없다" || fail "남긴 화면이 없으면 s는 알리기만"
has "Restore" || fail "s가 알리기만 하면 시작 화면 그대로"
pass "시작 화면: 제목과 한 글자 키 메뉴, 입력창 없음, 남긴 화면이 없으면 s는 알리기만"
[ "$("$BIN" ls | grep -cE '^[0-9a-f]{8}-' || true)" = 0 ] || fail "시작 화면만으로는 세션이 없다: $("$BIN" ls)"
text "n"; wait_for "┌ 입력" || fail "n: 새 세션이 시작 화면 자리에 (입력창)"
has "Restore" && fail "n: 시작 화면은 닫힌다"
has_flat "세션을 연다" && fail "n은 welcome을 거치지 않는다"
[ "$("$BIN" ls | grep -cE '^[0-9a-f]{8}-' || true)" = 1 ] || fail "n: 글을 보내기 전에 세션 하나: $("$BIN" ls)"
"$BIN" ls | grep -q "$(basename "$SD")" || fail "n: 새 세션은 띄운 폴더에: $("$BIN" ls)"
keys i; text "첫 세션 .porchr/canvas/startdoc.md"; keys Enter
wait_for "$TE" || fail "n으로 연 세션에 첫 글"
keys Escape; keys C-k; sleep 0.2
text "/startdoc"; keys Enter; sleep 0.2; text "gf"
wait_for "되살릴 캔버스" || fail "gf: 캔버스를 오른쪽 window에"
keys C-h; sleep 0.2
keys Space; keys Tab; keys Tab; wait_flat "세션을 연다" || fail "새 탭 (welcome)"
keys i; text "둘째 세션"; keys Enter
wait_for "❯ 둘째 세션" || fail "둘째 탭의 새 세션"
wait_for "$TE" || fail "둘째 탭의 턴"
keys Escape; sleep 0.2
keys Space; text "e"; wait_for "세션 2개" || fail "둘째 탭의 세션 트리"
keys C-l; sleep 0.2
pass "n: 글을 보내기 전에 띄운 폴더에 새 세션 (그 뒤는 평소대로: 캔버스 나눔·새 탭·트리)"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (처음 화면)"
[ -n "$(st_snap)" ] || fail "닫으면 띄운 폴더의 ui-snapshot을 상태 폴더에 남긴다"
grep -q '"version": *1' "$(st_snap)" || fail "ui-snapshot에 판 번호: $(cat "$(st_snap)")"
grep -q "start-dir" "$(st_snap)" || fail "ui-snapshot에 띄운 폴더"
pass "닫으면 띄운 폴더의 ui-snapshot (판 번호·폴더)"
ui --cwd "'$SD'" --plugin "'$NVIM'"
wait_for "Restore" || fail "다시 켜면 시작 화면"
text "s"
wait_for "❯ 둘째 세션" || fail "s: 닫을 때의 지금 탭(둘째)과 그 세션"
wait_for "세션 2개" || fail "s: 둘째 탭의 세션 트리 열림"
wait_st_tabs " 1  2" || fail "s: 탭 둘"
has "Restore" && fail "되살리면 시작 화면은 닫힌다"
has "┌ 입력" || fail "되살린 뒤에는 입력창"
text "gt"; wait_for "❯ 첫 세션" || fail "s: 첫 탭의 세션"
wait_for "되살릴 캔버스" || fail "s: 첫 탭의 canvas window (나눔)"
at "되살릴 캔버스"; [ "$MX" -gt 40 ] || fail "canvas window는 오른쪽 그대로 (칸 $MX)"
has "세션 2개" && fail "트리는 연 탭에만"
pass "s: 탭·window 나눔·window마다 buffer·트리 열림·지금 탭을 묻지 않고 되살린다"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (되살린 뒤)"
# 닫을 때 지금 탭이던 첫 탭을 빼고, 둘째 탭의 세션을 지운다
ST2="$(python3 -I - "$(st_snap)" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
other = [t for i, t in enumerate(d["tabs"]) if i != d["current"]]
print([w["buffer"]["session"] for w in other[0]["windows"] if "session" in w["buffer"]][0])
PY
)"
"$BIN" rm "$ST2" > /dev/null || fail "둘째 탭의 세션 지우기"
ui --cwd "'$SD'" --plugin "'$NVIM'"
wait_for "Restore" || fail "시작 화면 (지운 뒤)"
text "s"
wait_for "❯ 첫 세션" || fail "s: 남은 탭"
wait_for "되살릴 캔버스" || fail "s: 남은 탭의 canvas window"
st_tabs " 1  2" && fail "지운 세션만 있던 탭은 건너뛴다"
has "둘째 세션" && fail "지운 세션은 되살리지 않는다"
pass "s: 지운 세션은 건너뛴다 (그 세션만 있던 탭도)"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (지운 뒤)"
ui --cwd "'$SD'" --plugin "'$NVIM'"
wait_for "Restore" || fail "시작 화면 (고르기 창)"
text "f"; wait_for "세션 고르기" || fail "f: 세션 고르기 창"
keys Escape; sleep 0.2; has "Restore" || fail "고르기 창을 닫으면 시작 화면 그대로"
text "/"; wait_for "세션 찾기 ·" || fail "/: 세션 찾기 창"
keys Escape; sleep 0.2
text "c"; wait_for "캔버스 열기" || fail "c: 캔버스 고르기 창"
has "startdoc" || fail "캔버스 고르기 창에 띄운 폴더의 캔버스"
keys Escape; sleep 0.2
text "r"; wait_for "최근 세션 (" || fail "r: 최근 세션 고르기 창"
keys Enter; wait_for "❯ 첫 세션" || fail "r: 고른 세션이 시작 화면 자리에"
wait_for "┌ 입력" || fail "세션을 열면 입력창"
has "Restore" && fail "세션을 열면 시작 화면은 닫힌다"
pass "f 세션 고르기·/ 세션 찾기·c 캔버스 고르기·r 최근 세션 (고른 세션이 시작 화면 자리에, 입력창)"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (고르기 창)"
ui --cwd "'$SD'" --plugin "'$NVIM'"
wait_for "Restore" || fail "시작 화면 (트리)"
text "e"; wait_for "세션 1개" || fail "e: 세션 트리"
text "G"; keys Enter
wait_for "❯ 첫 세션" || fail "트리에서 연 세션이 시작 화면 자리에"
wait_for "┌ 입력" || fail "트리에서 세션을 열면 입력창"
has "Restore" && fail "트리에서 세션을 열면 시작 화면은 닫힌다"
pass "e 세션 트리, 트리에서 연 세션이 시작 화면 자리에 (입력창)"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (트리)"
ui --cwd "'$SD'" --plugin "'$NVIM'"
wait_for "Restore" || fail "시작 화면 (q)"
text "q"; wait_for "\[ui 끝남\]" || fail "q: 나가기"
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
ui --cwd "'$SD'"
wait_for "Restore" || fail "normal 조작도 시작 화면"
for w in "세션 찾기 *f" "Restore *s" "최근 세션 *r" "새 세션 *n" "세션 트리 *e" "나가기 *q"; do
  has "$w" || fail "normal 조작 시작 화면 메뉴: $w"
done
has "┌ 입력" && fail "normal 조작 시작 화면에도 입력창이 없다"
text "s"; wait_for "❯ 첫 세션" || fail "normal s: 되살리기"
wait_for "┌ 입력" || fail "normal 되살린 뒤 입력창"
pass "normal 조작: 같은 시작 화면 키 (s 되살리기)"
keys C-c; keys C-c; wait_for "\[ui 끝남\]" || fail "나가기 (normal 되살린 뒤)"
ui --cwd "'$SD'"
wait_for "Restore" || fail "normal 시작 화면 (n)"
text "n"; wait_for "┌ 입력" || fail "normal n: 새 세션, 입력창"
has_flat "세션을 연다" && fail "normal n도 welcome을 거치지 않는다"
text "q"; sleep 0.3; has "\[ui 끝남\]" && fail "n 뒤 입력창에서 q는 글자다"
pass "normal 조작: n은 새 세션 (입력창에 바로 쓴다)"
keys C-c; keys C-c; keys C-c; wait_for "\[ui 끝남\]" || fail "나가기 (normal n)"
printf "$KO" > "$PORCHR_CONFIG"
"$BIN" stop > /dev/null

# --- 다른 에이전트 (porchr#87): <leader>fA로 에이전트를 골라 새 세션을 연다 (<leader>fn은 기본 에이전트로 바로). 그 에이전트의 권한 모드를 아직
#     고르지 않았으면 처음 실행 창이 그때 뜬다 (켤 때는 기본 에이전트만 묻는다). 권한 요청은 "이번만 허용"이 맨 앞이고, 거절에 글을 실을 수 없는
#     에이전트면 쓴 말은 그 턴 뒤 다음 글로 한 번만 보인다. Shift+Tab은 프로세스를 닫고 다음 글이 고른 모드로 이어 띄운다. 모델 창의 이름·권한 모드도 그
#     에이전트의 것이다. sub는 그 main과 같은 에이전트 ---
"${TM[@]}" kill-server > /dev/null 2>&1 || true
"$BIN" stop > /dev/null 2>&1 || true
export PORCHR_SOCKET="$TMP/core-agents.sock" PORCHR_STATE_DIR="$TMP/state-agents" PORCHR_GROK_BIN="$CORE/tests/fake_grok.py" FAKE_GROK_DIR="$TMP/fake-grok"
printf "$KO" > "$PORCHR_CONFIG"
AGD="$TMP/agents-work"; mkdir -p "$AGD" "$FAKE_GROK_DIR"; answered
SG="$("$BIN" new --cwd "$AGD")"
"${TM[@]}" new-session -d -s ui -x 120 -y 36 "exec bash --noprofile --norc"
ui "$SG" --plugin "'$NVIM'"
wait_for "┌ 입력" || fail "켜기"
sleep 0.5; has "처음 실행" && fail "켤 때 다른 에이전트의 권한 모드는 묻지 않는다"
keys Escape; keys Space; text "fA"
wait_for "새 세션 · 에이전트 고르기" || fail "에이전트 고르기 창"
wait_for "Claude Code .*기본" || fail "기본 에이전트"
wait_for "❯ Grok .*1.0.116" || fail "커서는 기본이 아닌 첫 줄, 판"
keys Enter
wait_for "grok을 어떤 권한 모드로 띄울까" || fail "그 에이전트의 처음 실행 창"
has "Always approve grants all permissions" || fail "그 에이전트의 경고"
text "1"; keys Enter; wait_for_gone "처음 실행" || fail "답하면 닫힌다"
[ "$(python3 -I -c 'import json,sys; a=json.load(open(sys.argv[1]))["agents"]; print(a["grok"]["permissionMode"], "claude" in a)' "$PORCHR_STATE_DIR/setup.json")" = "manual True" ] || fail "답은 에이전트마다: $(cat "$PORCHR_STATE_DIR/setup.json")"
"$BIN" ls | grep -c grok > /dev/null || fail "grok 세션: $("$BIN" ls)"
text "i"; text "tool"; keys Enter
wait_for "❯ 1. allow once" || fail "이번만 허용이 맨 앞"
has "2. always allow" || fail "그다음이 늘 허용"
has "Grok 4.7" && has "manual" || fail "머리줄의 모델·권한 모드"
sleep 0.6; text "4"; wait_for "거절 이유" || fail "거절하고 할 말 쓰기"
text "다른 길로"; keys Enter
wait_for "→ 거절 (porchr-ui)" || fail "거절"
wait_for "쓴 말은 이 턴이 끝나면 Grok에 다음 글로 간다" || fail "거절에 쓴 말이 언제 가는지"
wait_for "❯ 다른 길로" || fail "거절한 턴이 끝나면 다음 글로 보낸다"
[ "$("${TM[@]}" capture-pane -p -t ui | grep -c "다른 길로")" = 1 ] || fail "쓴 말은 보낸 글로 한 번만 보인다"
pass "에이전트 골라 새 세션: 그 에이전트의 처음 실행 창, 권한 요청의 차례, 거절하며 쓴 말은 다음 글로"
wait_for "· idle" || fail "턴이 끝났다"
keys Escape; keys BTab; wait_for "⏵⏵ auto" || fail "Shift+Tab: auto"
text "i"; text "tool"; keys Enter; wait_for "했다" || fail "auto로 이어 띄운다"
keys Escape; wait_for "· idle" || fail "auto 턴이 끝났다"
keys Space; text "bm"; wait_for "┌ 모델·effort" || fail "모델 창"
has "│ Grok " && has "Grok 4.6" || fail "그 에이전트의 이름과 모델"
keys Tab; wait_for "→ ⏵⏵ bypass" || fail "그 에이전트의 권한 모드 (auto 다음은 bypass)"
keys Tab; wait_for "→ ⏸ manual" || fail "한 바퀴"
keys Escape; wait_for_gone "┌ 모델·effort" || { text "q"; wait_for_gone "┌ 모델·effort" || fail "모델 창 닫기"; }
pass "Shift+Tab으로 바꾼 모드로 이어 띄우기, 모델 창의 이름·모델·권한 모드"
N_GROK="$("$BIN" ls | grep -c grok)"
keys Space; text "fs"; sleep 0.8
[ "$("$BIN" ls | grep -c grok)" = "$((N_GROK + 1))" ] || fail "sub는 그 main과 같은 에이전트: $("$BIN" ls)"
keys Space; text "fn"; sleep 0.8
[ "$("$BIN" ls | grep -c grok)" = "$((N_GROK + 1))" ] || fail "새 세션은 기본 에이전트로: $("$BIN" ls)"
pass "sub는 그 main의 에이전트, <leader>fn은 기본 에이전트"
# 다른 곳에서 만든 세션을 열어도 묻는다 (권한 모드 없이 그 CLI 자기 설정대로 뜨지 않게). Esc로 닫으면 세션을 옮길 때마다 다시 묻지는 않는다
"$BIN" stop > /dev/null; python3 -I - "$PORCHR_STATE_DIR/setup.json" <<'PY'
import json, sys
p = sys.argv[1]; v = json.load(open(p)); del v["agents"]["grok"]; json.dump(v, open(p, "w"))
PY
"${TM[@]}" kill-server > /dev/null 2>&1 || true
SG2="$("$BIN" new --cwd "$AGD" --agent grok)"; "$BIN" rename "$SG2" 밖에서만든것 > /dev/null
"${TM[@]}" new-session -d -s ui -x 120 -y 36 "exec bash --noprofile --norc"
ui "$SG" --plugin "'$NVIM'"
wait_for "┌ 입력" || fail "다시 켜기"
sleep 0.5; has "처음 실행" && fail "기본 에이전트의 세션으로 켜면 묻지 않는다"
pick_outside() { keys Escape; keys Space Space; wait_for "세션 고르기" || fail "세션 고르기"; text "밖에서"; sleep 0.3; keys Enter; }
pick_outside; wait_for "grok을 어떤 권한 모드로 띄울까" || fail "밖에서 만든 세션을 열 때 묻는다"
keys Escape; wait_for_gone "처음 실행" || fail "Esc"
keys Space; text "fn"; sleep 0.8; pick_outside; wait_for "$(cut -c1-8 <<<"$SG2")" || fail "다시 그 세션으로"
sleep 0.5; has "처음 실행" && fail "Esc 뒤에는 옮길 때마다 묻지 않는다"
pass "밖에서 만든 다른 에이전트의 세션을 열 때도 권한 모드를 묻는다 (Esc면 한 번만)"
# 켤 때 다른 창(기본 에이전트의 처음 실행 창)이 먼저 떠서 묻지 못했으면 글을 보내기 전에 묻는다. 글은 입력창에 남고 보내지 않았다
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (다른 에이전트)"
"$BIN" stop > /dev/null; mv "$PORCHR_STATE_DIR/setup.json" "$TMP/setup-keep.json"
ui "$SG2" --plugin "'$NVIM'"
wait_for "claude를 어떤 권한 모드로 띄울까" || fail "기본 에이전트의 창이 먼저"
sleep 0.4; keys Escape; wait_for_gone "처음 실행" || fail "Esc (기본 에이전트)"
keys Escape; text "i"; text "say 아직안된다"; keys Enter
wait_for "grok을 어떤 권한 모드로 띄울까" || fail "보내기 전에 묻는다"
grep -q "아직안된다" "$FAKE_GROK_DIR/requests.jsonl" && fail "묻기 전에 보냈다"
sleep 0.4; text "1"; keys Enter; wait_for_gone "처음 실행" || fail "답"
has "say 아직안된다" || fail "글은 입력창에 남는다"
keys Enter
for _ in $(seq 1 60); do grep -q "아직안된다" "$FAKE_GROK_DIR/requests.jsonl" && break; sleep 0.1; done
grep -q "아직안된다" "$FAKE_GROK_DIR/requests.jsonl" || fail "답한 뒤 다시 보낸 글이 간다"
pass "권한 모드를 아직 묻지 못한 세션이면 글을 보내기 전에 묻고, 글은 입력창에 남는다"
"$BIN" stop > /dev/null
export PORCHR_GROK_BIN=/no-such-dir/grok

# --- Antigravity (porchr#88): 처음 실행 창과 그 CLI의 경고, 자기 이름의 모드(accept-edits)도 머리줄과 모델 창에 색과 글리프로, 턴 중의 모드
#     바꾸기는 거절 글이 뜨고 머리줄은 그대로 ---
"${TM[@]}" kill-server > /dev/null 2>&1 || true
export PORCHR_SOCKET="$TMP/core-agy.sock" PORCHR_STATE_DIR="$TMP/state-agy" PORCHR_ANTIGRAVITY_BIN="$CORE/tests/fake_agy.py" FAKE_AGY_DIR="$TMP/fake-agy"
printf "$KO" > "$PORCHR_CONFIG"
AYD="$TMP/agy-work"; mkdir -p "$AYD" "$FAKE_AGY_DIR"; answered
SA="$("$BIN" new --cwd "$AYD")"
"${TM[@]}" new-session -d -s ui -x 120 -y 36 "exec bash --noprofile --norc"
ui "$SA" --plugin "'$NVIM'"
wait_for "┌ 입력" || fail "켜기 (Antigravity)"
# 고르기 창은 열 때의 상태를 보인다: 코어의 확인이 끝난 뒤에 연다
for _ in $(seq 1 100); do grep -q "antigravity 확인: 모델" "$PORCHR_STATE_DIR/logs/core.log" && break; sleep 0.1; done; sleep 0.2
keys Escape; keys Space; text "fA"
wait_for "새 세션 · 에이전트 고르기" || fail "에이전트 고르기 창"
wait_for "Antigravity .*1.6.4" || fail "이름과 판"
has "❯ Antigravity" || fail "커서는 찾은 첫 에이전트"
keys Enter
wait_for "antigravity를 어떤 권한 모드로 띄울까" || fail "그 에이전트의 처음 실행 창"
has "Auto-approve all tool permission requests" && has "Only do this in a sandboxed" || fail "그 에이전트의 경고"
has "--permission-mode" && fail "agy에는 없는 인자다"
text "1"; keys Enter; wait_for_gone "처음 실행" || fail "답하면 닫힌다"
text "i"; text "twice"; keys Enter; wait_for "sleep 1" || fail "도는 턴"
keys Escape; keys BTab; wait_for "턴이 끝난 뒤에 바꾸거나" || fail "턴 중의 모드 바꾸기는 거절한다"
has "⏸ manual" || fail "머리줄은 그대로다"
wait_for "❯ 1. Allow" || fail "그 턴은 묻는 모드로 끝까지"
sleep 0.6; text "1"; wait_for "둘째도 했다" || fail "허용"
wait_for "· idle" || fail "턴이 끝났다"
keys Escape; keys BTab; wait_for "⏵⏵ accept-edits" || fail "턴 사이에는 바꾼다"
keys Space; text "bm"; wait_for "┌ 모델·effort" || fail "모델 창"
has "│ Antigravity " && has "Gemini Hydrogen" || fail "그 에이전트의 이름과 모델"
has "⏵⏵ accept-edits" || fail "모델 창의 지금 모드"
keys Escape; wait_for_gone "┌ 모델·effort" || { text "q"; wait_for_gone "┌ 모델·effort" || fail "모델 창 닫기"; }
pass "Antigravity: 처음 실행 창, 자기 이름의 모드, 턴 중의 모드 바꾸기는 거절"
"$BIN" stop > /dev/null
export PORCHR_ANTIGRAVITY_BIN=/no-such-dir/agy

# --- Codex (porchr#89): 처음 실행 창, 질문 창의 이름, 턴이 끝난 뒤 묻는 하위 에이전트, 모드를 바꾸면 이어 띄우기 (뒤에서 도는 일이 있으면 거절),
#     모드를 고르지 않은 세션은 Codex의 설정 그대로, 이어받기는 못 한다고 ---
"${TM[@]}" kill-server > /dev/null 2>&1 || true
export PORCHR_SOCKET="$TMP/core-codex.sock" PORCHR_STATE_DIR="$TMP/state-codex" PORCHR_CODEX_BIN="$CORE/tests/fake_codex.py" FAKE_CODEX_DIR="$TMP/fake-codex" CODEX_HOME="$TMP/codex-home"
printf "$KO" > "$PORCHR_CONFIG"
CXD="$TMP/codex-work"; mkdir -p "$CXD" "$FAKE_CODEX_DIR" "$CODEX_HOME"; answered
SX="$("$BIN" new --cwd "$CXD")"
"${TM[@]}" new-session -d -s ui -x 120 -y 36 "exec bash --noprofile --norc"
ui "$SX" --plugin "'$NVIM'"
wait_for "┌ 입력" || fail "켜기 (Codex)"
for _ in $(seq 1 100); do grep -q "codex 확인: 판" "$PORCHR_STATE_DIR/logs/core.log" && break; sleep 0.1; done; sleep 0.2
keys Escape; keys Space; text "fA"
wait_for "❯ Codex .*0.180.0" || fail "에이전트 고르기 창: 이름과 판"
keys Enter
wait_for "codex를 어떤 권한 모드로 띄울까" || fail "그 에이전트의 처음 실행 창"
has "Codex can edit files outside this workspace" || fail "그 에이전트의 경고"
has "--permission-mode" && fail "codex에는 없는 인자다"
sleep 0.4; text "2"; keys Enter; wait_for_gone "처음 실행" || fail "답하면 닫힌다"
text "i"; text "ask"; keys Enter
wait_for "┌ Codex의 질문 " || fail "질문 창은 묻는 에이전트의 이름"
sleep 0.6; text "1"; wait_for "· idle" || fail "질문에 답했다"
text "i"; text "agent"; keys Enter
wait_for "⚑ 권한 요청 · touch /outside/kid" || fail "턴이 끝난 뒤 하위 에이전트가 묻는다"
has "↻ 백그라운드 1 · subagent" || fail "도는 하위 에이전트는 백그라운드 작업"
sleep 0.6; text "3"; wait_for "→ 거절 (porchr-ui)" || fail "거절"
wait_for "· idle" || fail "턴이 끝났다"
text "i"; text "bg 30"; keys Enter; wait_for "↻ 백그라운드 1 · command" || fail "턴이 끝나도 도는 명령"
wait_for "· idle" || fail "턴이 끝났다 (도는 명령)"
keys Escape; keys BTab; wait_for "뒤에서 도는 일 1개가 끊긴다" || fail "뒤에서 도는 일이 있으면 모드를 바꾸지 않는다"
has "⏵⏵ auto" || fail "머리줄은 그대로다"
"$BIN" close "$("$BIN" ls | grep "  codex  " | cut -d' ' -f1)" > /dev/null || fail "프로세스 닫기"
wait_for "· exited" || fail "닫혔다"
keys Space; text "bm"; wait_for "┌ 모델·effort" || fail "모델 창"
has "│ Codex " && has "GPT-Big" && has "effort .*xhigh" || fail "그 에이전트의 이름과 모델, effort"
keys Tab; wait_for "→ ⏵⏵ bypass" || fail "auto 다음은 bypass"; keys Tab; wait_for "→ ⏸ manual" || fail "한 바퀴"
keys Enter; wait_for "⏸ manual" || fail "manual로"
text "i"; text "in"; keys Enter; wait_for "❯ 1. 허용" || fail "manual로 이어 띄워 묻는다"
sleep 0.6; text "1"; wait_for "· idle" || fail "허용"
text "i"; text "remove"; keys Enter; wait_for "│ 지우는 파일: 있던것.txt" || fail "지우는 파일이 있으면 그것부터"
has "│ 옮길것.txt → /outside/옮긴것.txt, 새것.txt, 있던것.txt" || fail "제목에 옮길 곳까지"
has "│ 바꿀 것 (외 1곳): 앞⏎옛⏎뒤⏎ → 앞⏎새⏎뒤⏎" || fail "내용은 제목의 첫 파일 것"
sleep 0.6; text "3"; wait_for "· idle" || fail "거절 (지우기)"
text "i"; text "/resume"; keys Enter; keys Enter
wait_for "Codex의 대화는 이어받지 못한다" || fail "이어받기는 못 한다고"
has "길이 없다" || fail "그 까닭까지 다 보인다"
has "치고 Enter" && fail "되지 않는 것을 권한다"
keys Escape; wait_for_gone "이어받기 · Codex" || fail "이어받기 창 닫기"
pass "Codex: 처음 실행 창, 질문 창의 이름, 뒤에 남은 일과 모드 바꾸기, 이어받기는 못 한다고"
keys Escape; keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (Codex)"
"$BIN" stop > /dev/null; python3 -I - "$PORCHR_STATE_DIR/setup.json" <<'PY'
import json, sys
p = sys.argv[1]; v = json.load(open(p)); del v["agents"]["codex"]; json.dump(v, open(p, "w"))
PY
printf 'approval_policy = "on-request"\nsandbox_mode = "danger-full-access"\n' > "$CODEX_HOME/config.toml"
SX2="$("$BIN" new --cwd "$CXD" --agent codex)"; "$BIN" prompt "$SX2" "say 하나" --wait > /dev/null
ui "$SX2" --plugin "'$NVIM'"
wait_for "⏵⏵ on-request/danger-full-access/user" || fail "모드를 고르지 않은 세션은 Codex의 설정 그대로"
sgr | grep -qF "$(printf '\033[1m\033[38;5;1m⏵⏵ on-request')" || fail "묻지 않는 설정은 bypass의 색: $(sgr | grep -F "on-request" | cat -v)"
pass "모드를 고르지 않은 Codex 세션: 그 CLI의 설정 이름, 묻지 않는 것은 위험한 모드의 색"
keys Escape; keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (Codex 둘째)"
"$BIN" stop > /dev/null; touch "$FAKE_CODEX_DIR/logged-out"
ui "$SX2" --plugin "'$NVIM'"
wait_flat "Codex에 로그인하지 않았다. 셸에서: porchr login --agent codex" || fail "그 에이전트의 로그인 명령"
pass "로그인하지 않은 Codex: 알림의 명령은 그 에이전트의 것"
"${TM[@]}" kill-server > /dev/null 2>&1 || true
"$BIN" stop > /dev/null
unset CODEX_HOME; export PORCHR_CODEX_BIN=/no-such-dir/codex

# --- 휴지통 창 (porchr#66): porchr-nvim Space ft·normal 조작 Ctrl+X z. 지운 세션 줄(지운 때·크기·폴더·이름)과 전체 크기, Ctrl+E는 확인 창을
#     거쳐 하나를 영구히 지운다(n이면 그대로), Ctrl+R 되살리기만, Enter 되살려 그 세션으로, 맨 아래 줄은 모두 비우기 ---
"${TM[@]}" kill-server > /dev/null 2>&1 || true
export PORCHR_SOCKET="$TMP/core-trash.sock" PORCHR_STATE_DIR="$TMP/state-trash"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.002
printf "$KO" > "$PORCHR_CONFIG"
TRD="$TMP/trash-work"; mkdir -p "$TRD"
TR0="$("$BIN" new --cwd "$TRD")"; "$BIN" prompt "$TR0" "남은 세션" --wait > /dev/null
TRI=()
for w in 하나 둘 셋 넷; do id="$("$BIN" new --cwd "$TRD")"; "$BIN" prompt "$id" "지운 세션 $w" --wait > /dev/null; TRI+=("$id"); done
for id in "${TRI[@]}"; do "$BIN" rm "$id" > /dev/null; done
in_trash() { [ -d "$PORCHR_STATE_DIR/trash/$1" ]; }
in_trash "${TRI[0]}" && in_trash "${TRI[3]}" || fail "휴지통에 넷: $(ls "$PORCHR_STATE_DIR/trash")"
ui "$TR0" --plugin "'$NVIM'"
wait_for "입력 · NORMAL" || fail "켜기 (휴지통)"
keys Space; text "ft"
wait_for "┌ 휴지통 (4개, [0-9]* KB) " || fail "Space ft로 휴지통 창: 수와 전체 크기"
has "❯ [0-9-]* [0-9:]*  [0-9]* KB  .*trash-work  지운 세션 넷" || fail "줄: 지운 때·크기·폴더·이름, 가장 늦게 지운 것이 위: $(screen | grep -m1 '❯')"
has "휴지통 비우기 (모두 영구히 지우기)" || fail "맨 아래 비우기 줄"
pass "휴지통 창: Space ft, 지운 세션마다 지운 때·크기·폴더·이름, 제목에 수와 전체 크기"
keys C-e; wait_for "┌ 영구히 지우기 " || fail "Ctrl+E는 확인 창"
has "· 지운 세션 넷 (" && has "되돌릴 수 없다" || fail "확인 창에 이름과 되돌릴 수 없다는 글"
text "n"; wait_for_gone "┌ 영구히 지우기 " || fail "n이면 확인 창이 닫힌다"
has "┌ 휴지통 (4개" && in_trash "${TRI[3]}" || fail "n이면 아무것도 지우지 않는다"
keys C-e; wait_for "┌ 영구히 지우기 " || fail "다시 Ctrl+E"; text "y"
wait_for "┌ 휴지통 (3개" || fail "y면 지우고 목록을 다시 읽는다"
has "영구히 지웠다: 지운 세션 넷" || fail "알림"
in_trash "${TRI[3]}" && fail "휴지통에서 지웠다"
[ ! -e "$PORCHR_STATE_DIR/sessions/${TRI[3]}" ] || fail "되살린 것이 아니다"
pass "휴지통 창: Ctrl+E는 확인 창을 거쳐 하나를 영구히 지운다 (n이면 그대로)"
text "하나"; wait_for "❯ .*지운 세션 하나" || fail "글자로 거른다"
keys C-r; wait_for "┌ 휴지통 (2개" || fail "Ctrl+R 되살리기만: 창은 그대로"
grep -q "${TRI[0]}" <<<"$("$BIN" ls)" || fail "되살린 세션이 코어 목록에"
on_header "$TR0" || fail "Ctrl+R은 보던 세션 그대로"
keys C-c; wait_for "❯ .*지운 세션 셋" || fail "거르는 글 지우기"
keys Enter; wait_session "${TRI[2]}" || fail "Enter는 되살려 그 세션으로"
has "┌ 휴지통" && fail "창이 닫힌다"
wait_for "❯ 지운 세션 셋" || fail "되살린 세션의 대화가 보인다"
pass "휴지통 창: Ctrl+R 되살리기만, Enter 되살려 그 세션으로"
keys Space; text "ft"; wait_for "┌ 휴지통 (1개" || fail "다시 열면 하나"
keys End; wait_for "❯ .*휴지통 비우기" || fail "End로 맨 아래 비우기 줄"
keys Enter; wait_for "┌ 휴지통 비우기 " || fail "비우기도 확인 창"
has "· 휴지통의 세션 1개 모두 (" || fail "확인 창에 수와 크기"
# 휴지통을 새로 읽고 뜬 확인 창이라 보인 뒤 0.3초 동안 예를 받지 않는다
sleep 0.5; text "y"; wait_for "휴지통이 비어 있다" || fail "비우면 빈 창"
[ -z "$(ls -A "$PORCHR_STATE_DIR/trash")" ] || fail "휴지통을 비웠다: $(ls "$PORCHR_STATE_DIR/trash")"
keys Escape; wait_for_gone "┌ 휴지통" || fail "Esc로 닫는다"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (휴지통)"
printf "$KO"'[ui]\nplugins = ["porchr-code.keymap"]\n' > "$PORCHR_CONFIG"
"$BIN" rm "${TRI[2]}" > /dev/null
ui "$TR0"
wait_for "┌ 입력 ─" || fail "normal 조작"
keys C-x; text "z"; wait_for "┌ 휴지통 (1개" || fail "normal Ctrl+X z로 휴지통 창"
keys Escape; wait_for_gone "┌ 휴지통" || fail "Esc로 닫는다 (normal)"
pass "휴지통 창: 맨 아래 줄은 모두 비우기, normal 조작 Ctrl+X z"
"$BIN" stop > /dev/null
printf "$KO" > "$PORCHR_CONFIG"

# --- 스크롤바 (porchr-ui#38): 스크롤하는 동안만 대화 창 맨 오른쪽 글 칸에 겹쳐 뜨고 잠시 뒤 사라진다 (덮었던 글이 돌아온다). 새 글을 따라 내려가는
#     동안에는 뜨지 않는다. porchr.opt.scrollbar = false면 없다 ---
"${TM[@]}" kill-server > /dev/null 2>&1 || true
export PORCHR_SOCKET="$TMP/core-sbar.sock" PORCHR_STATE_DIR="$TMP/state-sbar"; answered
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/markdown.jsonl" PORCHR_FAKE_DELAY=0.002
printf "$KO" > "$PORCHR_CONFIG"
SBS="$("$BIN" new --cwd "$SANDBOX")"
ui "$SBS" --plugin "'$NVIM'"
"${TM[@]}" resize-window -t ui -x 100 -y 20 >/dev/null 2>&1; sleep 0.4
wait_for "입력 · NORMAL" || fail "켜기 (스크롤바)"
bar_lines() { { screen | grep -n "▐$" || true; } | cut -d: -f1 | tr '\n' ' '; }
text "iMarkdown으로만 답해."; keys Enter
for _ in $(seq 1 60); do [ -z "$(bar_lines)" ] || fail "새 글을 따라 내려가는 동안에는 뜨지 않는다: $(bar_lines)"; has "$TE" && break; sleep 0.05; done
wait_for "$TE" || fail "턴이 끝나야 한다 (스크롤바)"
keys Escape; sleep 0.3
keys C-k; text "gg"
for _ in $(seq 1 20); do BL="$(bar_lines)"; [ -n "$BL" ] && break; sleep 0.05; done
[ -n "$BL" ] || fail "맨 위로 가면 맨 오른쪽 칸에 스크롤바"
[ "${BL%% *}" -le 3 ] || fail "맨 위면 막대도 맨 위: $BL"
for _ in $(seq 1 40); do [ -z "$(bar_lines)" ] && break; sleep 0.1; done
[ -z "$(bar_lines)" ] || fail "잠시 뒤 사라진다: $(bar_lines)"
text "G"; for _ in $(seq 1 20); do BG="$(bar_lines)"; [ -n "$BG" ] && break; sleep 0.05; done
[ -n "$BG" ] && [ "${BG%% *}" -gt "${BL%% *}" ] || fail "맨 아래로 가면 막대도 아래: $BL → $BG"
keys Space; text "qq"; wait_for "\[ui 끝남\]" || fail "나가기 (스크롤바)"
printf 'porchr.opt.scrollbar = false\n' > "$TMP/init.lua"
ui "$SBS" --plugin "'$NVIM'"
"${TM[@]}" resize-window -t ui -x 100 -y 20 >/dev/null 2>&1; sleep 0.4
wait_for "$TE" || fail "다시 켜기 (스크롤바 끔)"
keys Escape; keys C-k; text "gg"; wait_for "❯ Markdown으로만 답해" || fail "맨 위로 (스크롤바 끔)"
for _ in $(seq 1 10); do [ -z "$(bar_lines)" ] || fail "porchr.opt.scrollbar = false면 없다: $(bar_lines)"; sleep 0.05; done
rm "$TMP/init.lua"
pass "스크롤바: 스크롤하는 동안만 맨 오른쪽 칸에 겹쳐 뜨고 사라진다, 새 글을 따라갈 때는 없다, porchr.opt.scrollbar = false"
"$BIN" stop > /dev/null

UI_TMUX_PASSED=1
echo "PASS"
