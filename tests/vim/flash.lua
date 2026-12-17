-- flash.nvim 맞대기 시험의 기대값 만들기 (`f` `F` `t` `T` `;` `,` 글자 찾기와 `s` 이름표 뛰기, LazyVim 기본 설정).
-- flash.txt의 글·맨 위 줄·키를 flash.nvim을 얹은 nvim에 넣고 결과(글, 커서, 모드, 레지스터, 맨 위 줄, 칠한 모양, 이름표)를
-- flash.jsonl에 한 줄씩 쓴다. porchr-ui 쪽은 src/vim_parity.rs 시험이 같은 키를 porchr-nvim 키맵으로 넣고 맞댄다.
-- 돌리기: tests/vim_expect.sh (nvim --headless --clean -l 이 파일 flash.txt flash.jsonl <flash.nvim 폴더>)
--
-- expect.lua와 달리 키를 미리 한꺼번에 넣지 않고 자식 nvim(--embed)에 하나씩 넣는다: flash는 커서가 다른 까닭으로 움직이면 칠한 것을
-- 끄고(CursorMoved), 그 판단을 vim.schedule로 미룬다. 사람이 키를 칠 때처럼 키마다 이벤트 루프를 돌려야 같은 답이 나온다.
--
-- 옵션: expect.lua와 같다 (nvim --clean, shiftwidth=2 expandtab ignorecase smartcase, LazyVim j k, 창 폭 40) + 창 높이 10, scrolloff 4,
-- flash.nvim 기본 설정과 LazyVim의 `s` 키 (n x o). LazyVim의 `S`(treesitter)·`r` `R`(원격)은 porchr에 없어 묶지 않는다.
--
-- 칠한 모양(`paint`): 보이는 줄마다 글자 하나에 한 글자. `.` 없음, `b` 흐리게(FlashBackdrop), `m` 맞는 곳(FlashMatch),
-- `c` 다음 맞는 곳(FlashCurrent), `l` 이름표 색(FlashLabel). 겹치면 flash의 우선순위대로 (이름표 > 맞는 곳 > 흐리게).
-- 이름표(`labels`): 글자 위에 덮어 그리는 이름표 "줄:글자 열=이름표" (줄은 1부터, 열은 글자 수로 0부터)

local cases_path, out_path, flash_dir = arg[1], arg[2], arg[3]
local ROWS, COLS = 10, 40
assert(flash_dir and vim.uv.fs_stat(flash_dir .. "/lua/flash/init.lua"), "flash.nvim 폴더를 셋째 인자로: " .. tostring(flash_dir))

local init = vim.fn.tempname() .. ".lua"
vim.fn.writefile({
  "vim.o.shiftwidth = 2",
  "vim.o.expandtab = true",
  "vim.o.ignorecase = true",
  "vim.o.smartcase = true",
  "vim.o.scrolloff = 4",
  "vim.opt.rtp:append(" .. vim.inspect(flash_dir) .. ")",
  'require("flash").setup({})',
  'vim.keymap.set({ "n", "x", "o" }, "s", function() require("flash").jump() end)',
  "for _, k in ipairs({ { 'j', 'gj' }, { '<Down>', 'gj' }, { 'k', 'gk' }, { '<Up>', 'gk' } }) do",
  "  vim.keymap.set({ 'n', 'x' }, k[1], \"v:count == 0 ? '\" .. k[2] .. \"' : '\" .. k[2]:sub(2) .. \"'\", { expr = true, silent = true })",
  "end",
  "vim.cmd('vsplit')",
  "vim.api.nvim_win_set_width(0, " .. COLS .. ")",
  "vim.cmd('split')",
  "vim.api.nvim_win_set_height(0, " .. ROWS .. ")",
}, init)

local ch = vim.fn.jobstart({ "nvim", "--embed", "--headless", "--clean", "-u", init }, { rpc = true })
local function rq(...)
  return vim.rpcrequest(ch, ...)
end
-- 키 하나를 넣고 이벤트 루프를 몇 번 돌린다 (vim.schedule로 미룬 일이 다음 키 전에 돈다). 명령 가운데서 키를 기다리는 동안
-- (숫자 접두, 연산자 뒤, `<C-v>` 등)은 nvim이 다른 요청을 받지 않아 건너뛴다: nvim_get_mode만 그때도 답한다.
-- flash가 글자를 기다리는 getcharstr()는 요청을 받는다
local function poke()
  for _ = 1, 3 do
    if rq("nvim_get_mode").blocking then
      return
    end
    rq("nvim_eval", "1")
  end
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
      table.insert(out, n == "n" and "\n" or n == "t" and "\t" or n)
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

-- 키 글을 키 하나씩: <...>는 한 키, 나머지는 UTF-8 글자 하나
local function tokens(keys)
  local out, i = {}, 1
  while i <= #keys do
    local c = keys:sub(i, i)
    local close = c == "<" and keys:find(">", i + 1, true)
    if close and close > i + 1 then
      table.insert(out, keys:sub(i, close))
      i = close + 1
    else
      local n = c:byte() >= 0xF0 and 4 or c:byte() >= 0xE0 and 3 or c:byte() >= 0xC0 and 2 or 1
      local k = keys:sub(i, i + n - 1)
      table.insert(out, k == "<" and "<lt>" or k)
      i = i + n
    end
  end
  return out
end

-- 자식 nvim 안에서: 글을 파일로 읽고(바꾼 곳·마크 없이) 커서·맨 위 줄을 두고, 지난 찾기를 잊는다
local SETUP = [[
local tmp, text, line, col, top = ...
local f = assert(io.open(tmp, "wb"))
f:write(text .. "\n")
f:close()
vim.cmd("enew!")
if vim.fn.bufnr(tmp) > 0 then
  vim.cmd("bwipeout! " .. vim.fn.bufnr(tmp))
end
vim.cmd("noautocmd silent edit " .. vim.fn.fnameescape(tmp))
vim.cmd("clearjumps")
local C = require("flash.plugins.char")
if C.state then C.state:hide() end
C.state, C.char, C.motion = nil, nil, "f"
vim.fn.setcharsearch({ char = "", forward = 1, ["until"] = 0 })
vim.api.nvim_win_set_cursor(0, { line, col })
vim.fn.winrestview({ topline = top })
vim.fn.setreg('"', "")
vim.fn.setreg("/", "")
vim.cmd("nohlsearch")
]]

-- 자식 nvim 안에서: 결과와 flash가 칠한 것
local RESULT = [[
local ns = vim.api.nvim_create_namespace("flash")
local top, bot = vim.fn.line("w0"), vim.fn.line("w$")
local lines = vim.api.nvim_buf_get_lines(0, 0, -1, false)
local prio = { FlashBackdrop = 1, FlashMatch = 2, FlashCurrent = 2, FlashLabel = 3 }
local code = { FlashBackdrop = "b", FlashMatch = "m", FlashCurrent = "c", FlashLabel = "l" }
-- 줄마다 바이트 열 → (우선순위, 글자)
local cells = {}
local labels = {}
local function cover(r, c0, c1, hl)
  cells[r] = cells[r] or {}
  for c = c0, c1 - 1 do
    local old = cells[r][c]
    if not old or prio[hl] >= old[1] then
      cells[r][c] = { prio[hl], code[hl] }
    end
  end
end
local function charcol(r, b)
  local l = lines[r + 1] or ""
  return vim.fn.strchars(l:sub(1, b))
end
for _, m in ipairs(vim.api.nvim_buf_get_extmarks(0, ns, 0, -1, { details = true })) do
  local r, c, d = m[2], m[3], m[4]
  if d.virt_text then
    for _, vt in ipairs(d.virt_text) do
      table.insert(labels, string.format("%d:%d=%s", r + 1, charcol(r, c), vt[1]))
    end
  elseif d.hl_group and prio[d.hl_group] then
    local er, ec = d.end_row or r, d.end_col or c
    for row = r, er do
      local len = #(lines[row + 1] or "")
      local from = row == r and c or 0
      local to = row == er and ec or len
      if row ~= er and d.hl_eol then to = len end
      cover(row, from, math.min(to, len), d.hl_group)
    end
  end
end
local paint = {}
local any = false
for row = top - 1, bot - 1 do
  local l = lines[row + 1] or ""
  local s, b = {}, 0
  for _, chr in ipairs(vim.fn.split(l, "\\zs")) do
    local cell = cells[row] and cells[row][b]
    table.insert(s, cell and cell[2] or ".")
    if cell then any = true end
    b = b + #chr
  end
  table.insert(paint, table.concat(s))
end
table.sort(labels)
local pos = vim.api.nvim_win_get_cursor(0)
return {
  out = table.concat(lines, "\n"),
  line = pos[1],
  col = pos[2],
  mode = vim.api.nvim_get_mode().mode,
  reg = vim.fn.getreg('"'),
  regtype = vim.fn.getregtype('"'),
  top = top,
  paint = any and table.concat(paint, "/") or "",
  labels = table.concat(labels, " "),
}
]]

local order = { "keys", "text", "out", "line", "col", "mode", "reg", "regtype", "top", "paint", "labels" }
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
      local keys, top, raw = line:match("^([^\t]+)\t(%d+)\t(.*)$")
      assert(keys, "줄 모양이 틀렸다 (키<Tab>맨 위 줄<Tab>글): " .. line)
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
      local before = text:sub(1, cur)
      local _, nl = before:gsub("\n", "")
      local col = #before - ((before:match(".*\n()") or 1) - 1)
      rq("nvim_exec_lua", SETUP, { tmp, text, nl + 1, col, tonumber(top) })
      poke()
      for _, k in ipairs(tokens(keys)) do
        rq("nvim_input", k)
        poke()
      end
      -- INSERT에서 끝나면 Esc로 끝낸다 (expect.lua와 같다. porchr-ui 쪽도 끝에 Esc를 누른다)
      if rq("nvim_get_mode").mode:match("^[iR]") then
        rq("nvim_input", "<Esc>")
        poke()
      end
      local r = rq("nvim_exec_lua", RESULT, {})
      r.keys, r.text = keys, raw
      table.insert(results, encode(r))
      -- 다음 줄을 위해 normal로 (visual·연산자·이름표 기다림이 남아 있을 수 있다)
      rq("nvim_input", "<Esc><Esc>")
      poke()
    end
  end
end)
vim.fn.jobstop(ch)
if not ok then
  io.stderr:write("flash.lua: " .. tostring(err) .. "\n")
  os.exit(1)
end
local commit = vim.fn.systemlist({ "git", "-C", flash_dir, "rev-parse", "--short", "HEAD" })[1] or "?"
local header = "{\"nvim\":" .. vim.json.encode(tostring(vim.version())) .. ",\"flash\":" .. vim.json.encode(commit) .. ",\"options\":" .. vim.json.encode("--clean, shiftwidth=2 expandtab ignorecase smartcase, LazyVim j k s, flash.nvim 기본, 창 폭 " .. COLS .. " 높이 " .. ROWS .. " scrolloff 4") .. "}"
table.insert(results, 1, header)
vim.fn.writefile(results, out_path)
