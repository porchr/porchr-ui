-- 시험 플러그인 "image" (플러그인 API 3 그림). 화면 시험 "그림 기본 요소"와 단위 시험이 쓴다.
-- pic.png(16x8 픽셀)를 읽어 화면 오른쪽 위 떠 있는 창 pic(테두리 안 18x6칸)의 왼쪽 12x6칸에 놓는다.
-- 창 제목에 그리는 길과 그림 크기를 보인다 (시험이 화면에서 읽는다).
-- NORMAL Ctrl+X: 그림 왼쪽 반을 덮는 떠 있는 창 cover를 열고 닫는다. Ctrl+B: 그림을 치우고 다시 놓는다.
local P = porchr

local img = assert(P.image.load("pic.png"))
local info = P.image.info(img)
local s = P.image.support()

local buf = P.buf.create()
P.win.open(buf, {
  name = "pic",
  float = { relative = "screen", row = 3, col = 60, width = 20, height = 8, zindex = 40 },
  border = "single",
  title = { { string.format(" 그림 %s %dx%d ", s.mode, info.width, info.height) } },
  focusable = false,
})

local function place()
  return P.image.place(img, { win = "pic", row = 0, col = 0, width = 12, height = 6, fit = "fill" })
end
local id = place()

local cover = P.buf.create()
P.buf.set_lines(cover, { "덮개", "덮개", "덮개", "덮개", "덮개", "덮개" })
P.keymap.set("normal", "<C-x>", function()
  if P.win.get("cover") then
    P.win.close("cover")
  else
    P.win.open(cover, { name = "cover", float = { relative = "screen", row = 4, col = 61, width = 6, height = 6, zindex = 45 }, focusable = false })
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
