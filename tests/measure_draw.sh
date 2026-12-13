#!/usr/bin/env bash
# 긴 세션 그리기 비용 재기: 시험 코어에 세션 사본을 넣고 porchr-ui를 190×50 tmux에서 띄워 CPU 시간을 잰다.
#
#   TMPDIR=… bash tests/measure_draw.sh <porchr-ui 바이너리> <세션 폴더> [<세션 폴더> …]
#
# - 세션 폴더: 상태 폴더의 sessions/<id> (events.jsonl·session.json). 사본만 쓴다 (원래 폴더는 읽기만)
# - 조작 플러그인 porchr-nvim, 화면 묶음 porchr-code (옆 저장소). 코어는 옆 저장소의 debug porchr
# - 사용자 코어·tmux와 따로: 소켓·상태 폴더·tmux 서버 모두 임시 폴더에. 끝나면 지운다
# - 잰 것: 가만히 20초의 CPU 비율, 입력창에 글자 200개를 친 동안·대화 창 스크롤 100번 동안 늘어난 CPU 시간을 키 수로 나눈 값, RSS.
#   release 바이너리로 잰다 (debug는 몇 배 느리다). 가만히 있을 때는 효율 코어에서 돌아 한 번 그리기가 더 오래 걸린다
set -euo pipefail
[ $# -ge 2 ] || { echo "쓰기: $0 <porchr-ui 바이너리> <세션 폴더> [<세션 폴더> …]" >&2; exit 2; }
UI="$1"; shift
UI_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CORE="$(cd "$UI_ROOT/../porchr" && pwd)"
BIN="$CORE/target/debug/porchr"
T="$(mktemp -d "${TMPDIR:-/tmp}/porchr-measure.XXXXXX")"
export PORCHR_SOCKET="$T/core.sock" PORCHR_STATE_DIR="$T/state" PORCHR_CONFIG="$T/config.toml" PORCHR_DATA_DIR="$T/data"
mkdir -p "$PORCHR_STATE_DIR/sessions"
printf 'lang = "ko"\n' > "$PORCHR_CONFIG"
"$BIN" setup --permission-mode manual > /dev/null
TM=(tmux -u -L "porchr-measure-$$" -f /dev/null)
cleanup() { "${TM[@]}" kill-server 2>/dev/null || true; "$BIN" stop > /dev/null 2>&1 || true; rm -rf "$T"; }
trap cleanup EXIT
# ps의 CPU 시간 (m:ss.cc 또는 h:mm:ss.cc) → ms
cpu() { ps -o time= -p "$1" | awk -F'[:.]' '{ if (NF==3) print ($1*60+$2)*1000+$3*10; else print (($1*60+$2)*60+$3)*1000+$4*10 }'; }
for dir in "$@"; do
  id="$(basename "$dir")"
  rm -rf "$PORCHR_STATE_DIR/sessions/$id"
  cp -R "$dir" "$PORCHR_STATE_DIR/sessions/$id"
  "$BIN" stop > /dev/null 2>&1 || true
  n="$(wc -l < "$dir/events.jsonl" | tr -d ' ')"
  "${TM[@]}" kill-session -t m 2>/dev/null || true
  "${TM[@]}" new-session -d -s m -x 190 -y 50 \
    "env PORCHR_SOCKET='$PORCHR_SOCKET' PORCHR_STATE_DIR='$PORCHR_STATE_DIR' PORCHR_CONFIG='$PORCHR_CONFIG' PORCHR_DATA_DIR='$PORCHR_DATA_DIR' PORCHR_BIN='$BIN' '$UI' --plugin '$UI_ROOT/../porchr-nvim' --screen '$UI_ROOT/../porchr-code' $id; sleep 600"
  pid=""
  for _ in $(seq 1 100); do pid="$(pgrep -f "^$UI .*$id" | head -1 || true)"; [ -n "$pid" ] && break; sleep 0.1; done
  [ -n "$pid" ] || { echo "porchr-ui가 뜨지 않았다" >&2; exit 1; }
  sleep 6
  a="$(cpu "$pid")"; sleep 20; b="$(cpu "$pid")"
  idle="$(awk -v d=$((b - a)) 'BEGIN { printf "%.1f", d / 20000 * 100 }')"
  # 입력창에 글자 200개 (i로 입력 모드)
  "${TM[@]}" send-keys -t m i; sleep 0.5
  a="$(cpu "$pid")"
  for _ in $(seq 1 200); do "${TM[@]}" send-keys -t m -l a; done
  sleep 2; b="$(cpu "$pid")"
  key="$(awk -v d=$((b - a)) 'BEGIN { printf "%.1f", d / 200 }')"
  # 대화 창으로 (porchr-nvim: Esc, Ctrl+K) 가서 k 100번
  "${TM[@]}" send-keys -t m Escape; sleep 0.3; "${TM[@]}" send-keys -t m C-k; sleep 0.5
  a="$(cpu "$pid")"
  for _ in $(seq 1 100); do "${TM[@]}" send-keys -t m k; done
  sleep 2; b="$(cpu "$pid")"
  scroll="$(awk -v d=$((b - a)) 'BEGIN { printf "%.1f", d / 100 }')"
  rss="$(ps -o rss= -p "$pid" | awk '{ printf "%d", $1 / 1024 }')"
  echo "이벤트 ${n}개: 가만히 20초 ${idle}%, 글자 하나 ${key}ms, 스크롤 한 번 ${scroll}ms, RSS ${rss}MB"
done
