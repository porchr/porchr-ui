-- 시험 플러그인 "panel" (플러그인 API 3). 화면 시험 "Lua 패널"과 단위 시험이 쓴다.
-- 왼쪽에 붙은 창 panel (좁으면 떠 있는 창), 그 안 `o`로 여는 떠 있는 고르기 창 picker (글 받는 줄, modal).
-- panel 아래쪽 줄은 이 플러그인이 받은 UI 이벤트를 그대로 보인다 (시험이 화면에서 읽는다).
local P = porchr

local items = { "사과 apple", "바나나 banana", "체리 cherry", "참외 melon 2", "포도 grape 22" }
local st = { focus = "-", row = 0, width = 0, height = 0, picked = "-", resize = "-", session = "-" }

local panel = P.buf.create()

local function render()
  local lines = {}
  for i, it in ipairs(items) do
    lines[i] = { { i - 1 == st.row and "❯ " or "  ", "Accent" }, { it }, data = { index = i } }
  end
  lines[#lines + 1] = "focus=" .. st.focus
  lines[#lines + 1] = string.format("size=%dx%d", st.width, st.height)
  lines[#lines + 1] = "picked=" .. st.picked
  lines[#lines + 1] = "resize=" .. st.resize
  lines[#lines + 1] = "session=" .. st.session
  -- 창 폭에 맞춰 자른다 (한글은 두 칸)
  lines[#lines + 1] = P.str.truncate("긴 줄은 창 폭에 맞춰 자른다 long line here", math.max(st.width, 1), "…")
  P.buf.set_lines(panel, lines)
end
render()

P.win.open(panel, { name = "panel", border = "single", title = { { " 패널 " } }, cursor = "engine", tab = 6 })

-- 지금 화면 그대로에 왼쪽 panel 칸을 더한 배치 (엔진의 내장 기본 배치와 같은 규칙)
P.layout.set(function(screen)
  local o = P.opt
  -- 보드는 트리 + 보드 + 대화 60칸이 안 들어가면 떠 있는 창 (세션 트리·보드는 화면 묶음 porchr-code의 tree·board 플러그인 창, 옵션도 그 플러그인 것)
  local tree_width = o.tree_width or 32
  local tree_w = (P.win.get("tree") and screen.width >= 100) and tree_width or 0
  return { dir = "row",
    { win = "panel", size = 24, min = 16, float_if = screen.width < 90 },
    { win = "tree", size = tree_width, min = 16, float_if = screen.width < 100 },
    { dir = "col", min = 40,
      { dir = "col", min = 3, pad_top = o.transcript_padding_top,
        { win = "transcript", min = 3 },
        { gap = 1, when_min = 3, when_shown = "progress" },
        { win = "progress", size = 1 },
      },
      { gap = 1, when_min = 6, when_shown = { "permission", "input" } },
      { win = "permission", size = "content", max = { "60%", 8 } },
      { dir = "col", size = "content", max = "50%",
        { win = "input", size = "content", min = 3 },
        { win = "tasks", size = "content" },
        { win = "header", size = 1 },
      },
      { win = "footer", size = 1 },
    },
    { win = "board", size = o.board_width or 36, min = 20, float_if = screen.width < tree_w + (o.board_width or 36) + 60 },
  }
end)

P.on_ui("win", function(ev)
  if ev.name == "panel" then
    st.width, st.height = ev.width, ev.height
    render()
  end
end)
P.on_ui("cursor", function(ev)
  if ev.win == "panel" then
    st.row = ev.row
    render()
  end
end)
P.on_ui("focus", function(ev)
  st.focus = ev.to
  render()
end)
P.on_ui("resize", function(ev)
  st.resize = ev.width .. "x" .. ev.height
  render()
end)
P.on_ui("session", function(ev)
  st.session = string.sub(ev.to, 1, 8)
  render()
end)

P.keymap.set("normal", "j", "win.cursor_down", { win = "panel" })
P.keymap.set("normal", "k", "win.cursor_up", { win = "panel" })

-- 고르기 창: 위 줄은 글 받는 줄, 아래는 거른 목록. 숫자·Space·한글은 거르는 글로 간다
local picker = P.buf.create()
local hits = items
local function filter(q)
  hits = P.fuzzy.filter(items, q)
  P.buf.set_lines(picker, #hits > 0 and hits or { "(없음)" })
  P.win.set_cursor("picker", 0)
end
local function open_picker()
  hits = items
  P.buf.set_lines(picker, items)
  P.win.open(picker, {
    name = "picker",
    float = { relative = "screen", width = 40, height = 9, anchor = "center" },
    border = "rounded",
    title = " 고르기 ",
    enter = true,
    modal = true,
    cursor = "engine",
    prompt = {
      text = "",
      prefix = { { "> ", "Accent" } },
      on_change = filter,
      on_submit = function()
        st.picked = hits[P.win.get_cursor("picker") + 1] or "-"
        P.win.close("picker")
        render()
      end,
    },
  })
end
P.keymap.set("normal", "o", open_picker, { win = "panel" })
P.keymap.set("normal", "<C-n>", "win.cursor_down", { win = "picker" })
P.keymap.set("normal", "<C-p>", "win.cursor_up", { win = "picker" })
P.keymap.set("normal", "<Esc>", function() P.win.close("picker") end, { win = "picker" })
