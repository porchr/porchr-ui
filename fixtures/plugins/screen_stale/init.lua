-- 시험 플러그인 "screen_stale" (플러그인 API 3, 로드맵 UP-6a2). 화면 시험 "확인 창·알림 창 플러그인 오류"와 단위 시험이 쓴다.
-- 고장 난 확인 창·알림 창 플러그인 흉내:
-- - 확인 창 이름(confirm)의 Lua 창에 옛 글을 띄워 두고, 확인 창이 떠도 맡지 않는다(porchr.confirm.claim을 부르지 않는다). 엔진은 지금 확인 창을
--   맡아 보이는 창이 없으니 최소판 확인 창을 띄우고 이 창은 그리지 않아야 한다 (옛 글이 지금 확인 창처럼 보이지 않게)
-- - 알림을 받는 함수(on_ui("notify"))는 늘 오류다. 엔진은 맡지 않은 알림을 맨 아래 줄 끝에 보여야 한다 (이 오류 알림도)
local P = porchr

local b = P.buf.create()
P.buf.set_lines(b, { "STALE 옛 확인 창 (시험 플러그인)" })
P.win.open(b, { name = "confirm", float = { relative = "screen", anchor = "upper", width = 50, height = "content", zindex = 60 }, border = "single", focusable = false })

P.on_ui("confirm", function()
  -- 확인 창을 읽기만 하고 맡지 않는다
  local c = P.confirm.get()
  P.buf.set_lines(b, { "STALE 옛 확인 창 (시험 플러그인) · " .. (c and "떠 있음" or "없음") })
end)

P.on_ui("notify", function()
  error("일부러 알림 창 오류")
end)
