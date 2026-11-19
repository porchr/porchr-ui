-- 시험 플러그인 clock (로드맵 UP-2b): 1초마다 바뀌는 떠 있는 창, 누르면 동작을 부르는 버튼 둘(등록한 동작 이름, Lua 함수),
-- porchr.system으로 받은 글, 이름표 default, porchr.style()
porchr.hl.set("ClockButton", { fg = "#ff0000", bold = true })
porchr.hl.set("ClockButton", { fg = "#00ff00" }, { default = true }) -- 이미 정했으니 건드리지 않는다
porchr.hl.set("ClockTick", { link = "Warn" })

local b = porchr.buf.create()
local ticks, presses, calls, out = 0, 0, 0, "…"

local render
render = function()
  porchr.buf.set_lines(b, {
    { { "tick " .. ticks, "ClockTick" } },
    { { "[press]", "ClockButton", click = "clock.press" }, " ", { "[fn]", "ClockButton", click = function() calls = calls + 1; render() end } },
    "presses=" .. presses .. " calls=" .. calls,
    "sys=" .. out,
    "style=" .. tostring(porchr.style()),
  })
end

porchr.action.register("clock.press", function(ctx)
  presses = presses + 1
  render()
end, { desc = "시계 버튼" })

porchr.win.open(b, {
  name = "clock",
  float = { relative = "screen", row = 2, col = 50, width = 30, height = 7, zindex = 60 },
  border = "single",
  title = " 시계 ",
  focusable = false,
})

porchr.timer.start(1000, function()
  ticks = ticks + 1
  render()
end, { rep = true })

porchr.system({ "sh", "-c", "printf hello" }, {}, function(res)
  out = res.stdout .. ":" .. res.code
  render()
end)

render()
