-- 시험 플러그인 "broken": 등록하던 것(키·모드 옵션·창·이벤트)은 오류와 같이 되돌려지고, 앞뒤 플러그인은 그대로 돈다
porchr.opt.hintline = true
porchr.keymap.set("normal", "Q", function() porchr.notify("고장 난 플러그인의 키") end)
porchr.keymap.set("normal", "j", function() porchr.notify("고장 난 플러그인이 덮은 j") end)
porchr.win.open(porchr.buf.create(), { name = "broken", border = "single", title = " 고장 " })
porchr.on_ui("focus", function() porchr.notify("고장 난 플러그인의 이벤트") end)
error("일부러 낸 오류")
