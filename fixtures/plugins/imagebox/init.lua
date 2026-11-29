-- 시험 플러그인 "imagebox" (플러그인 API 3 그림 상자·소리). 화면 시험 "그림 상자·소리"와 단위 시험(image_view_tests.rs)이 쓴다.
-- pic.png(16x8 픽셀)를 대화 창 안 그림 상자(10x4칸, 대화 글이 비켜 흐른다)로 놓는다: 처음에는 오른쪽, 대화 끝에 붙는다.
-- NORMAL Ctrl+X: 상자를 왼쪽·오른쪽으로. Ctrl+B: 상자를 대화 처음·끝에. Ctrl+G: beep.wav를 소리 0.5로 내고 알림에 결과를 보인다.
local P = porchr

local img = assert(P.image.load("pic.png"))
local snd = assert(P.sound.load("beep.wav"))
local side, anchor = "right", "end"

local id = P.image.place(img, { win = "transcript", float = side, anchor = anchor, width = 10, height = 4, fit = "fill" })

P.keymap.set("normal", "<C-x>", function()
  side = side == "right" and "left" or "right"
  P.image.set(id, { float = side })
end)
P.keymap.set("normal", "<C-b>", function()
  anchor = anchor == "end" and "start" or "end"
  P.image.set(id, { anchor = anchor })
end)
P.keymap.set("normal", "<C-g>", function()
  local n, why = P.sound.play(snd, { volume = 0.5 })
  if n then
    P.notify("소리 " .. tostring(P.sound.support().player))
  else
    P.notify("소리 없음 " .. tostring(why))
  end
end)
