-- 시험 플러그인 "imagebg" (글 아래 그림). 화면 시험 "tmux 안 글 아래 그림"과 단위 시험이 쓴다.
-- 떠 있는 창 bg(테두리 안 30x4칸, 글 두 줄)의 글 아래(z = -1)에 pic.png(16x8 픽셀)를 창 글 칸을 채우게(fill) 놓는다.
-- 창 제목에 그리는 길과 글 아래 그림을 그리나(support().under_text)를 보인다 (시험이 화면에서 읽는다).
-- NORMAL Ctrl+B: 배경을 치우고 다시 놓는다. Ctrl+X: 화면 오른쪽 아래 구석(아래 8줄, 오른쪽 34칸)을 글 "구석#…"로 채워 덮는 떠 있는 창
-- corner를 열고 닫는다 (닻은 빈 칸에만 둔다: 떠 있는 창이라도 빈 칸이면 그대로 쓴다)
local P = porchr

local img = assert(P.image.load("pic.png"))
local s = P.image.support()

local buf = P.buf.create()
P.buf.set_lines(buf, { "배경 위 글 하나", "배경 위 글 둘" })
P.win.open(buf, {
  name = "bg",
  float = { relative = "screen", row = 12, col = 4, width = 32, height = 6, zindex = 40 },
  border = "single",
  title = { { string.format(" 배경 %s under=%s ", s.mode, tostring(s.under_text)) } },
  focusable = false,
})

local function place()
  return P.image.place(img, { win = "bg", z = -1, fit = "fill" })
end
local id = place()

local size = { width = 100, height = 36 }
P.on_ui("resize", function(ev)
  size = { width = ev.width, height = ev.height }
end)
local corner = P.buf.create()
local fill = {}
for i = 1, 8 do
  fill[i] = (i == 1 and "구석" or "####") .. string.rep("#", 30)
end
P.buf.set_lines(corner, fill)
P.keymap.set("normal", "<C-x>", function()
  if P.win.get("corner") then
    P.win.close("corner")
  else
    P.win.open(corner, { name = "corner", float = { relative = "screen", row = size.height - 8, col = size.width - 34, width = 34, height = 8, zindex = 45 }, focusable = false })
  end
end)
P.keymap.set("normal", "<C-b>", function()
  if id then
    P.image.remove(id)
    id = nil
  else
    id = place()
  end
end)
