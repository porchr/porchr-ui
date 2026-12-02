-- 시험 플러그인 linkfloat (화면 시험 "링크 칸 클릭" 장면, porchr#37): 대화 창 오른쪽(화면 60~79칸, 위에서 20줄)을 덮는 떠 있는 창.
-- 조각 링크 둘: click이 없는 "[plain]"은 엔진이 링크를 열고, click도 있는 "[both]"는 click만 (누르면 창에 clicked=N)
local P = porchr
local b = P.buf.create()
local n = 0

local function render()
  P.buf.set_lines(b, {
    { { "[plain]", link = "https://example.com/plugin-plain" } },
    { { "[both]", link = "https://example.com/plugin-both", click = function() n = n + 1; render() end } },
    "clicked=" .. n,
  })
end

render()
P.win.open(b, {
  name = "linkfloat",
  float = { relative = "screen", row = 1, col = 60, width = 18, height = 18 },
  border = "single",
  focusable = false,
})
