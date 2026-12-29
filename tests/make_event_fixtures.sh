#!/bin/bash
# UI 시험용 공통 이벤트 녹화(fixtures/events/*.jsonl)를 만든다. 가짜 claude를 써서 사용량이 들지 않는다.
# 코어 저장소(../porchr)의 claude 녹화 → 코어 정규화 → `porchr events`가 내는 줄(통신과 같은 모양)을 그대로 적는다.
# 세션 id는 녹화마다 고정값으로 바꾼다 (다시 만들어도 차이가 적게).
# 실행: bash tests/make_event_fixtures.sh   (먼저 ../porchr에서 cargo build)
set -euo pipefail
UI_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CORE="$(cd "$UI_ROOT/../porchr" && pwd)"
BIN="$CORE/target/debug/porchr"
[ -x "$BIN" ] || { echo "코어 바이너리가 없다: $BIN (../porchr에서 cargo build)"; exit 1; }
TMP="$(mktemp -d "${TMPDIR:-/tmp}/porchr-evfx.XXXXXX")"
SANDBOX="$TMP/sandbox"; mkdir -p "$SANDBOX"
OUT="$UI_ROOT/fixtures/events"
mkdir -p "$OUT"
export PORCHR_SOCKET="$TMP/core.sock" PORCHR_STATE_DIR="$TMP/state" PORCHR_DATA_DIR="$TMP/data" PORCHR_CONFIG="$TMP/config.toml"
export PORCHR_CLAUDE_BIN="$CORE/tests/fake_claude.py"
# 코어가 뜰 때의 확인이 사용자의 grok·agy·codex를 띄우지 않게 (코어의 e2e_grok.sh·e2e_antigravity.sh·e2e_codex.sh가 본다)
export PORCHR_GROK_BIN=/no-such-dir/grok PORCHR_ANTIGRAVITY_BIN=/no-such-dir/agy PORCHR_CODEX_BIN=/no-such-dir/codex
trap '"$BIN" stop >/dev/null 2>&1 || true' EXIT

answer() {  # 권한 요청이 올 때까지 기다렸다가 답한다
  local what="$1" sid="$2"; shift 2
  for _ in $(seq 1 100); do "$BIN" "$what" "$sid" "$@" >/dev/null 2>&1 && return 0; sleep 0.05; done
  return 1
}
# 세션 이벤트를 통신 모양 그대로 적고, 세션 id만 고정값으로 바꾼다
copy() {
  local sid="$1" name="$2" fixed="$3"
  "$BIN" events "$sid" | python3 -I -c '
import json, sys
fixed, tmp, core = sys.argv[1:4]
for line in sys.stdin:
    # 임시 폴더·코어 경로는 고정값으로 (agent_launch의 MCP 명령·소켓 등. 다시 만들어도 차이가 적게, 경로를 남기지 않게)
    line = line.replace(tmp, "/tmp/porchr-evfx").replace(core, "/work/porchr")
    ev = json.loads(line)
    ev["sessionId"] = fixed
    print(json.dumps(ev, ensure_ascii=False, separators=(",", ":")))
' "$fixed" "$TMP" "$CORE" > "$OUT/$name.jsonl"
  echo "  $name.jsonl ($(wc -l < "$OUT/$name.jsonl" | tr -d ' ')줄)"
}

export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/multiturn.jsonl" PORCHR_FAKE_DELAY=0.001
S="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$S" "암호는 '바나나'야. 'ok'라고만 답해." --wait >/dev/null
"$BIN" prompt "$S" "암호가 뭐였지? 단어 하나로만 답해." --wait >/dev/null
copy "$S" multiturn 00000000-0000-4000-8000-000000000001

"$BIN" stop >/dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/permission_stdio.jsonl"
S="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$S" "target.txt 파일의 내용을 정확히 allowed 한 단어로 바꿔줘. 다른 파일은 건드리지 마." --wait >/dev/null &
answer allow "$S"; wait
"$BIN" prompt "$S" "이번엔 target.txt 내용을 denied 한 단어로 바꿔줘." --wait >/dev/null &
answer deny "$S" --message "그건 안 돼"; wait
copy "$S" permission 00000000-0000-4000-8000-000000000002

"$BIN" stop >/dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/interrupt.jsonl" PORCHR_FAKE_DELAY=0.05
S="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$S" "1부터 400까지 숫자를 한 줄에 하나씩 써줘. 다른 말은 하지 마." --wait >/dev/null &
sleep 0.7; "$BIN" cancel "$S" >/dev/null; wait
"$BIN" prompt "$S" "'ok'라고만 답해." --wait >/dev/null
copy "$S" interrupt 00000000-0000-4000-8000-000000000003

"$BIN" stop >/dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/ask_user_question.jsonl" PORCHR_FAKE_DELAY=0.001
S="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$S" "AskUserQuestion 도구로 나에게 좋아하는 색을 하나 물어봐." --wait >/dev/null &
for _ in $(seq 1 100); do "$BIN" answer "$S" 빨강 >/dev/null 2>&1 && break; sleep 0.05; done; wait
copy "$S" question 00000000-0000-4000-8000-000000000004

"$BIN" stop >/dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/exit_plan_mode.jsonl"
S="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$S" "hello.txt를 만드는 계획을 세우고 ExitPlanMode로 승인을 받아." --wait >/dev/null &
answer allow "$S" --for-session; answer allow "$S"; wait
copy "$S" plan 00000000-0000-4000-8000-000000000005

"$BIN" stop >/dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/markdown.jsonl" PORCHR_FAKE_DELAY=0.001
S="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$S" "Markdown으로만 답해." --wait >/dev/null
copy "$S" markdown 00000000-0000-4000-8000-000000000006

# 서브에이전트(Agent Explore, 비동기) + 그림 결과 + 작업 알림 (Claude Code 2.1.318 녹화)
"$BIN" stop >/dev/null
export PORCHR_FAKE_FIXTURE="$CORE/fixtures/claude/subagent_image.jsonl" PORCHR_FAKE_DELAY=0.001
S="$("$BIN" new --cwd "$SANDBOX")"
"$BIN" prompt "$S" "서브에이전트와 그림" --wait >/dev/null
copy "$S" subagent 00000000-0000-4000-8000-000000000007
