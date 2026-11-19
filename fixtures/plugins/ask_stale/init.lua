-- 시험 플러그인 "ask_stale" (플러그인 API 3, 로드맵 UP-6a). 화면 시험 "답 창 플러그인 오류"와 단위 시험이 쓴다.
-- 고장 난 답 창 플러그인 흉내: 답 창 이름(permission)의 Lua 창에 옛 글을 띄워 두고, 요청이 와도 맡지 않는다(porchr.ask.claim을 부르지 않는다).
-- 엔진은 맨 앞 요청을 맡아 보이는 창이 없으니 최소판 답 고르기를 이 창 위에 띄워야 한다 (옛 글이 답할 요청처럼 보이지 않게)
local P = porchr

local b = P.buf.create()
P.buf.set_lines(b, { "STALE 옛 답 창 (시험 플러그인)" })
P.win.open(b, { name = "permission", border = "single", title = " 옛 답 창 " })

P.on_ui("asks", function()
  -- 요청을 읽기만 하고 맡지 않는다
  local asks = P.asks() or {}
  P.buf.set_lines(b, { "STALE 옛 답 창 (시험 플러그인) · 요청 " .. #asks })
end)
