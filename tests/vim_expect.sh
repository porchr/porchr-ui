#!/bin/sh
# nvim 맞대기 시험의 기대값(tests/vim/nvim.jsonl)을 다시 만든다 (로드맵 T-2).
# cases.txt를 고치면 이것을 돌리고 nvim.jsonl도 같이 커밋한다. cargo test는 nvim 없이 nvim.jsonl만 읽는다 (src/vim_parity.rs)
set -eu
cd "$(dirname "$0")/vim"
command -v nvim >/dev/null || { echo "nvim이 없다" >&2; exit 1; }
# headless nvim은 모드 알림(-- INSERT --)을 stderr에 쓴다. 실패했을 때만 보인다
if ! err=$(nvim --headless --clean -l expect.lua cases.txt nvim.jsonl 2>&1 >/dev/null); then
  printf '%s\n' "$err" | tail -c 2000 >&2
  exit 1
fi
# 화면 갈래: 창 높이 10 (scrolloff 4, 맨 위 줄도 맞댄다)
if ! err=$(nvim --headless --clean -l expect.lua screen.txt screen.jsonl 10 2>&1 >/dev/null); then
  printf '%s\n' "$err" | tail -c 2000 >&2
  exit 1
fi
echo "nvim.jsonl: $(($(wc -l < nvim.jsonl) - 1))개, screen.jsonl: $(($(wc -l < screen.jsonl) - 1))개 ($(nvim --version | head -1))"
