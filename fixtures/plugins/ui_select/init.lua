-- porchr.ui.select를 덮는다: 창을 띄우지 않고 무엇을 받았는지 알리고 그만둔다 (on_choice(nil))
porchr.ui.select = function(items, opts, on_choice)
  opts = opts or {}
  local title = tostring(opts.prompt):match("^%s*(.-)%s*$")
  porchr.notify("남의 고르기: " .. title .. " · " .. #items .. "줄")
  on_choice(nil, nil)
end

-- 덮지 않은 porchr.ui.input (화면 묶음 pickers의 것)
porchr.keymap.set("normal", "<leader>xi", function()
  porchr.ui.input({ prompt = "이름: ", default = "기본" }, function(text)
    porchr.notify("받은 글: " .. tostring(text))
  end)
end, { desc = "시험: porchr.ui.input" })
