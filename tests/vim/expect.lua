-- nvim 맞대기 시험의 기대값 만들기.
-- cases.txt의 글·커서·키를 nvim에 넣고 결과(글, 커서, 모드, 이름 없는 레지스터)를 nvim.jsonl에 한 줄씩 쓴다.
-- 돌리기: tests/vim_expect.sh (nvim --headless --clean -l 이 파일 cases.txt nvim.jsonl)
-- porchr-ui 쪽은 src/vim_parity.rs 시험이 같은 키를 porchr-nvim 키맵으로 넣고 이 결과와 맞댄다.
--
-- 옵션: nvim --clean 기본값에 LazyVim의 들여쓰기(shiftwidth=2, expandtab)와 porchr-nvim의 찾기(ignorecase, smartcase)만 더한다.
-- 키가 INSERT에서 끝나면 nvim이 Esc로 끝낸다 (feedkeys "x"). porchr-ui 쪽도 끝에 Esc를 누른다.

local cases_path, out_path, rows = arg[1], arg[2], tonumber(arg[3])

vim.o.shiftwidth = 2
vim.o.expandtab = true
vim.o.ignorecase = true
vim.o.smartcase = true
-- LazyVim의 j k: 숫자가 없으면 화면 줄(gj gk), 숫자를 주면 글 줄 (normal·visual. 연산자 뒤는 그대로 글 줄)
for _, k in ipairs({ { "j", "gj" }, { "<Down>", "gj" }, { "k", "gk" }, { "<Up>", "gk" } }) do
  local plain = k[2]:sub(2)
  vim.keymap.set({ "n", "x" }, k[1], "v:count == 0 ? '" .. k[2] .. "' : '" .. plain .. "'", { expr = true, silent = true })
end
-- 화면 줄 이동(gj gk g0 g$ gm)을 맞대려고 창 폭을 40칸으로 (headless는 columns를 바꿔도 창이 80칸이라 세로로 나눈다).
-- porchr-ui 쪽도 같은 폭으로 감는다 (src/vim_parity.rs WIDTH)
vim.cmd("vsplit")
vim.api.nvim_win_set_width(0, 40)
-- 화면 갈래 (screen.txt, 셋째 인자 = 창 높이): 창 높이를 정하고 scrolloff 4 (LazyVim, porchr-ui 입력창·본문과 같다).
-- 줄 모양은 `키<Tab>맨 위 줄<Tab>글`이고 결과에 맨 위 줄(`top`, 1부터)을 더한다. 글이 `*N`이면 아래 `standard` 30줄, 커서는 N째 줄 처음
if rows then
  vim.cmd("split")
  vim.api.nvim_win_set_height(0, rows)
  vim.o.scrolloff = 4
end
local function standard()
  local t = {}
  for n = 1, 30 do
    table.insert(t, (n % 3 == 0 and "  " or "") .. "line " .. n)
  end
  return table.concat(t, "\n")
end

local function unescape(s)
  local out, i, cursor = {}, 1, nil
  while i <= #s do
    local c = s:sub(i, i)
    if c == "\\" then
      local n = s:sub(i + 1, i + 1)
      if n == "n" then
        table.insert(out, "\n")
      elseif n == "t" then
        table.insert(out, "\t")
      else
        table.insert(out, n)
      end
      i = i + 2
    elseif c == "|" and cursor == nil then
      cursor = #table.concat(out)
      i = i + 1
    else
      table.insert(out, c)
      i = i + 1
    end
  end
  return table.concat(out), cursor or 0
end

-- 열쇠 차례를 늘 같게 (vim.json.encode는 돌릴 때마다 차례가 바뀌어 다시 만들면 모든 줄이 바뀌었다)
local order = { "keys", "text", "out", "line", "col", "mode", "reg", "regtype", "top" }
local function encode(t)
  local parts = {}
  for _, k in ipairs(order) do
    if t[k] ~= nil then
      table.insert(parts, vim.json.encode(k) .. ":" .. vim.json.encode(t[k]))
    end
  end
  return "{" .. table.concat(parts, ",") .. "}"
end

local tmp = vim.fn.tempname()
local results = {}
local ok, err = pcall(function()
  for line in io.lines(cases_path) do
    if line ~= "" and line:sub(1, 1) ~= "#" then
      local keys, raw, top
      if rows then
        keys, top, raw = line:match("^([^\t]+)\t(%d+)\t(.*)$")
      else
        keys, raw = line:match("^([^\t]+)\t(.*)$")
      end
      assert(keys, "줄 모양이 틀렸다 (키<Tab>글): " .. line)
      local text, cur
      if raw:sub(1, 1) == "*" then
        text = standard()
        local n = tonumber(raw:sub(2))
        cur = 0
        for _ = 2, n do
          cur = text:find("\n", cur + 1, true)
        end
        cur = n == 1 and 0 or cur
      else
        text, cur = unescape(raw)
      end
      -- 글은 파일로 읽는다 (nvim_buf_set_lines는 바꾼 곳 목록·'. 마크에 1째 줄을 남긴다). 앞 줄의 버퍼는 지운다 (마크·바꾼 곳 목록).
      -- 뛰기 목록은 창마다라 따로 비운다
      local f = assert(io.open(tmp, "wb"))
      f:write(text .. "\n")
      f:close()
      vim.cmd("enew!")
      if vim.fn.bufnr(tmp) > 0 then
        vim.cmd("bwipeout! " .. vim.fn.bufnr(tmp))
      end
      -- noautocmd: 파일 종류를 알아보지 않는다 (# 로 시작하면 conf가 되어 J가 # 를 지운다)
      vim.cmd("noautocmd silent edit " .. vim.fn.fnameescape(tmp))
      vim.cmd("clearjumps")
      -- 바이트 위치 → (줄, 줄 안 바이트)
      local before = text:sub(1, cur)
      local _, nl = before:gsub("\n", "")
      local col = #before - ((before:match(".*\n()") or 1) - 1)
      vim.api.nvim_win_set_cursor(0, { nl + 1, col })
      if top then
        -- Ctrl+d의 숫자가 남긴 scroll 옵션을 앞 줄에서 넘겨받지 않게 (반 화면)
        vim.wo.scroll = math.floor(rows / 2)
        vim.fn.winrestview({ topline = tonumber(top) })
      end
      vim.fn.setreg('"', "")
      vim.fn.setreg("/", "")
      vim.cmd("nohlsearch")
      -- <lt>도 < 로 (do_lt. 전에는 글자 넷으로 넣었다: porchr 쪽은 < 하나다)
      local k = vim.api.nvim_replace_termcodes(keys, true, true, true)
      vim.api.nvim_feedkeys(k, "xt", false)
      local pos = vim.api.nvim_win_get_cursor(0)
      table.insert(results, encode({
        keys = keys,
        text = raw,
        out = table.concat(vim.api.nvim_buf_get_lines(0, 0, -1, false), "\n"),
        line = pos[1],
        col = pos[2],
        mode = vim.api.nvim_get_mode().mode,
        reg = vim.fn.getreg('"'),
        -- v, V, 블록이면 Ctrl+v와 폭 ("\0225")
        regtype = vim.fn.getregtype('"'),
        top = rows and vim.fn.line("w0") or nil,
      }))
      -- 다음 줄을 위해 normal로 (visual이 남아 있을 수 있다)
      vim.api.nvim_feedkeys(vim.api.nvim_replace_termcodes("<Esc><Esc>", true, false, true), "xt", false)
    end
  end
end)
if not ok then
  io.stderr:write("expect.lua: " .. tostring(err) .. "\n")
  os.exit(1)
end
local header = "{\"nvim\":" .. vim.json.encode(tostring(vim.version())) .. ",\"options\":" .. vim.json.encode("--clean, shiftwidth=2 expandtab ignorecase smartcase, 창 폭 40" .. (rows and (", 창 높이 " .. rows .. " scrolloff 4") or "")) .. "}"
table.insert(results, 1, header)
vim.fn.writefile(results, out_path)
