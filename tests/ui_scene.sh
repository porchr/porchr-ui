#!/bin/bash
# 화면 시험(tests/ui_tmux.sh)의 장면을 골라 돌린다. 장면은 `# --- 제목 ---` 줄 하나에서 다음 그런 줄 앞까지다 (지금 89개).
# 고른 장면 앞에는 늘 앞머리(장면 1 앞의 준비)와 장면 1(처음 실행 창: 뒤 장면이 기대는 처음 실행 답을 남긴다)을 붙인다.
#
#   bash tests/ui_scene.sh --list              장면 번호와 제목
#   bash tests/ui_scene.sh 12 15-17 "세션 트리"  번호·범위·제목 조각 (조각은 그 글이 든 장면 모두)
#   bash tests/ui_scene.sh --all               전체 (ui_tmux.sh와 같다)
#   PORCHR_UI_BIN=<바이너리> bash tests/ui_scene.sh …   다른 자리에 빌드한 porchr-ui로
#
# 도는 동안 저장소의 파일·바이너리를 고쳐도 되게, 고른 장면으로 만든 스크립트와 porchr-ui 바이너리를 임시 폴더에 베껴 그것으로 돌린다
# (bash는 돌면서 스크립트 파일을 이어 읽는다). 다 지나면 임시 폴더를 지우고, 실패하면 남긴다.
# 앞 장면이 만든 세션·변수에 기대는 장면이 있다: 제목에 "이어서"가 있으면 바로 앞 장면을 저절로 붙인다. 그 밖에 앞 장면 상태로
# 실패하면 그 장면 번호도 같이 준다. 검토 전·합치기 전에는 --all로 전체를 돌린다.
set -euo pipefail
UI_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$UI_ROOT/tests/ui_tmux.sh"
HEADS=($(grep -n '^# --- ' "$SRC" | cut -d: -f1))  # macOS bash 3.2: mapfile·declare -A가 없다
END="$(grep -n '^UI_TMUX_PASSED=1' "$SRC" | cut -d: -f1)"
N=${#HEADS[@]}
title() { sed -n "${HEADS[$(($1 - 1))]}p" "$SRC" | sed 's/^# --- //; s/ ---$//' | cut -c1-110; }

if [ "${1:-}" = "--list" ]; then
  for i in $(seq 1 "$N"); do printf '%3d  %s\n' "$i" "$(title "$i")"; done
  exit 0
fi
[ $# -gt 0 ] || { sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }

PICK=()
for a in "$@"; do
  if [ "$a" = "--all" ]; then
    for i in $(seq 1 "$N"); do PICK[$i]=1; done
  elif [[ "$a" =~ ^[0-9]+$ ]]; then
    PICK[$a]=1
  elif [[ "$a" =~ ^([0-9]+)-([0-9]+)$ ]]; then
    for i in $(seq "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}"); do PICK[$i]=1; done
  else
    hit=0
    for i in $(seq 1 "$N"); do
      if title "$i" | grep -qF -- "$a"; then PICK[$i]=1; hit=1; fi
    done
    [ "$hit" = 1 ] || { echo "\"$a\"가 든 장면이 없다 (--list)"; exit 2; }
  fi
done
# "이어서" 장면은 바로 앞 장면을 같이 (그 앞도 이어서면 또 앞을)
for i in $(seq "$N" -1 2); do
  if [ -n "${PICK[$i]:-}" ] && title "$i" | grep -q "이어서"; then PICK[$((i - 1))]=1; fi
done
PICK[1]=1

for i in "${!PICK[@]}"; do
  [ "$i" -ge 1 ] && [ "$i" -le "$N" ] || { echo "장면 번호는 1~$N: $i"; exit 2; }
done

WORK="$(mktemp -d "${TMPDIR:-/tmp}/porchr-ui-scene.XXXXXX")"
mkdir -p "$WORK/bin"
# 다른 자리에 빌드했으면 (CARGO_TARGET_DIR) PORCHR_UI_BIN으로 그 바이너리를 준다
cp "${PORCHR_UI_BIN:-$UI_ROOT/target/debug/porchr-ui}" "$WORK/bin/porchr-ui"
OUT="$WORK/ui_tmux.sh"
sed -n "1,$((HEADS[0] - 1))p" "$SRC" > "$OUT"
for i in $(seq 1 "$N"); do
  [ -n "${PICK[$i]:-}" ] || continue
  from=${HEADS[$((i - 1))]}
  if [ "$i" -lt "$N" ]; then to=$((HEADS[i] - 1)); else to=$((END - 1)); fi
  sed -n "${from},${to}p" "$SRC" >> "$OUT"
  echo "장면 $i: $(title "$i")"
done
sed -n "${END},\$p" "$SRC" >> "$OUT"

set +e
PORCHR_UI_ROOT="$UI_ROOT" PORCHR_UI_BIN="$WORK/bin/porchr-ui" bash "$OUT"
code=$?
set -e
if [ "$code" = 0 ]; then
  rm -rf "$WORK"
else
  echo "실패: 만든 스크립트와 바이너리는 $WORK"
fi
exit "$code"
