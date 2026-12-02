-- 시험 플러그인 "screenbg" (화면 배경). 화면 시험 "화면 배경"과 단위 시험이 쓴다.
-- pic.png(16x8 픽셀)를 화면 배경(porchr.image.background("screen", …))으로 놓는다: 모든 창·테두리·창 사이 빈 줄 글 아래.
-- 떠 있는 창 sbg(테두리 안 30x2칸)의 제목에 그리는 길과 글 아래 그림을 그리나(support().under_text)를 보인다 (시험이 화면에서 읽는다).
-- 떠 있는 창 자리는 화면 배경에서 빠진다.
-- NORMAL Ctrl+B: 화면 배경을 치우고(nil) 다시 놓는다
local P = porchr

local img = assert(P.image.load("pic.png"))
local s = P.image.support()

local buf = P.buf.create()
P.buf.set_lines(buf, { "화면 배경 위 창" })
P.win.open(buf, {
  name = "sbg",
  float = { relative = "screen", row = 2, col = 50, width = 32, height = 4, zindex = 40 },
  border = "single",
  title = { { string.format(" 화면 배경 %s under=%s ", s.mode, tostring(s.under_text)) } },
  focusable = false,
})

local on = true
P.image.background("screen", img)
P.keymap.set("normal", "<C-b>", function()
  on = not on
  P.image.background("screen", on and img or nil)
end)
