-- 시험 플러그인 mouse (화면 시험 "마우스" 장면): 오른쪽 가운데 떠 있는 창에 (알림 창 자리 밑) 지금 포커스·모드와 그 왼쪽 목록 창이 받은 마지막 마우스 이벤트를 적는다.
-- 목록 창(줄 다섯, 포커스를 받는다, 엔진 커서)의 on_click(ev)는 누르기를 단추·종류·누른 수·줄로 `ev=left/press/2@1`처럼, 끌기·떼기는
-- `up=release@1`처럼 남긴다. 대화 창의 on_click(엔진 창 틀 설정)은 엔진이 쓰지 않는 단추(오른쪽·가운데)를 `tev=right@<줄>`로 남긴다
local P = porchr
local info = P.buf.create()
local list = P.buf.create()
local last, up, tlast = "none", "none", "none"

local function render()
  local st = P.state() or {}
  P.buf.set_lines(info, {
    "focus=" .. tostring(st.focus) .. " mode=" .. tostring(st.mode),
    "ev=" .. last .. " up=" .. up,
    "tev=" .. tlast,
  })
end

P.buf.set_lines(list, { "item one", "item two", "item three", "item four", "item five" })
P.win.open(info, {
  name = "mstate",
  float = { relative = "screen", row = 12, col = 62, width = 36, height = 5, zindex = 60 },
  border = "single",
  focusable = false,
})
P.win.open(list, {
  name = "mlist",
  float = { relative = "screen", row = 12, col = 40, width = 20, height = 7, zindex = 60 },
  border = "single",
  cursor = "engine",
  on_click = function(ev)
    if ev.kind == "press" then
      last = string.format("%s/%s/%s@%s", ev.button, ev.kind, tostring(ev.clicks), tostring(ev.row))
    else
      up = string.format("%s@%s", ev.kind, tostring(ev.row))
    end
    render()
  end,
})
-- 엔진 창의 on_click을 모르는 판이면 tev=unsupported (나머지는 그대로 돈다)
local ok = pcall(P.win.set_config, "transcript", {
  on_click = function(ev)
    tlast = string.format("%s@%s", ev.button, tostring(ev.row))
    render()
  end,
})
if not ok then tlast = "unsupported" end
P.on_ui("focus", render)
P.on_ui("mode", render)
render()
