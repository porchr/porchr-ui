-- 시험 플러그인 "frames" (플러그인 API 3, 로드맵 UP-5c). 화면 시험 "엔진 창 틀·턴 끝 알림"과 단위 시험이 쓴다.
-- 엔진 창 input·transcript의 틀(테두리·제목·바닥 글·여백)을 정한다: 글은 엔진이 채운다.
-- 보는 세션의 턴이 끝나면(지난 이벤트를 다시 받는 것은 빼고) porchr.desktop_notify로 알린다
local P = porchr

P.win.set_config("input", { border = "rounded", title = { { " 글 쓰는 곳 ", "WinTitle" } }, footer = " 틀 아래 ", padding = { 0, 1 } })
P.win.set_config("transcript", { border = "single", title = " 대화 틀 " })

P.on("turn_ended", function(ev)
  if ev.seq <= (P.state().replay_seq or 0) then return end
  P.desktop_notify("porchr · frames", "턴 끝 (frames 시험 플러그인)")
end)
