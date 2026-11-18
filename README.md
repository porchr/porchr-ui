# porchr-ui

English · [한국어](README.ko.md)

porchr-ui is the terminal UI of [porchr](https://github.com/porchr/porchr). It attaches to the porchr core, which runs coding agent CLIs without their own UI, and draws every agent's conversation in one shape. In 0.1.0 the only agent is Claude Code.

Start it with `porchr ui`. [Installing porchr](https://github.com/porchr/porchr#install) installs porchr-ui and its default plugin [porchr-nvim](https://github.com/porchr/porchr-nvim), turned on, so the default controls are nvim/LazyVim-style. porchr-ui has the features; plugins decide the keys and modes, the way Neovim and LazyVim split the work ([ADR-0016]).

The design records (ADR) linked below are in the porchr repository and are written in Korean.

## What it does

- **One renderer for every agent:** events arrive in porchr's common shape (based on ACP `session/update`, [ADR-0014]) and each kind becomes one block: messages as streaming Markdown, thoughts as folded blocks, tool calls with their status and a diff summary, plans, permission requests and questions. porchr-ui doesn't edit what the agent CLI outputs; it changes only how it is shown ([PHILOSOPHY] 1)
- **Everything by keyboard:** move between panes, move through the conversation by block, `/` search, turn jumps, marks, and a vim editing engine for the input box and the read-only conversation pane
- **Many sessions:** a session picker, a session tree grouped by folder, a jump to the session waiting for an answer, and terminal notifications
- **Search sessions:** search the records of all sessions (prompts, answers, thoughts, tool titles, question dialogs, boards, agent output) and go to that message
- **Context board:** decisions, open questions, to-dos and notes in a pane on the right. Claude writes them with porchr's MCP tools and you edit them too. Choosing an item goes to the message it came from
- **Completion:** slash commands, `@` file paths, words from the input box, the text you sent and the conversation, and the next prompt Claude suggests
- **Plugins:** Lua 5.4 plugins bind keys and define modes. The default plugin is porchr-nvim
- **Themes, icons, two languages:** color themes, plain or Nerd Font icons, English and Korean text

## Running it

```sh
porchr ui [SESSION] [OPTIONS]
```

`porchr ui` runs `porchr-ui` and passes the arguments through (`porchr-ui --help` lists them).

| Argument | What it does |
|---|---|
| `SESSION`, `--session <id>` | Session id to attach to (the first 4+ characters if unique). Without it, a new session is created in `--cwd` |
| `--cwd <folder>` | Working folder of the new session (default `.`). It is also the launch folder the session tree shows by default |
| `--permission-mode <mode>` | Permission mode of the new session. Without it: the config file, then the first-run answer, then Claude Code's own settings ([ADR-0009], [ADR-0024]) |
| `--seq <n>` | Open at the message block of this seq. Needs a session. It pairs with `id:seq` from `porchr search` |
| `--input show\|hide` | Show the input box or not. Without it, `[ui] input` in the config file, then `show` |
| `--plugin <folder\|file.lua>` | Load this Lua plugin (may be repeated). The default plugin is then not turned on. `[ui] plugins`, if set, loads before it |
| `--no-plugins` | Load no plugins and no `init.lua`: built-in keymap only |

- If the core isn't running, porchr-ui starts it. Closing porchr-ui doesn't stop agents: the core owns them
- If the connection to the core drops, the header line shows `[Disconnected from the core]` and porchr-ui attaches again when the core is back (it doesn't restart a core you stopped). `core.reconnect` (built-in Ctrl+R) starts the core if needed. Either way it continues after the last event it received ([ADR-0012])
- **Versions:** each time it attaches, porchr-ui sends `core.hello`. If the protocol differs, it says so in the header line and a notification and keeps running. If the installed porchr (`porchr --version` next to the executable or on PATH) differs from the running core, it shows one notification and the agent line `porchr 0.1.1 installed · core 0.1.0 running · porchr stop when no turn is running` (also when idle; always English, see "Agent line" below). Upgrading doesn't touch a running core ([ADR-0029]); stopping it is up to you. Plugins get it as `core_gap` in the state table
- **Config file:** `~/.config/porchr/config.toml` (`PORCHR_CONFIG`). porchr-ui reads `lang` at the top and the `[ui]` table; the core reads the rest. porchr-ui never writes to `~/.config`. All keys: [config reference][config]

## Screen layout

From left to right: the session tree, the middle column, the context board. The tree and the board run from the top of the screen to the bottom and are closed at first (with `porchr.opt.tree_open = true`·`porchr.opt.board_open = true` they are open at launch, without moving the focus there). The middle column, from top to bottom: conversation pane (the agent line is its last line) → answer pane (only while something waits for an answer) → input box → background tasks line (only while tasks run) → running subs line (only while subs of the current main run) → header line → hint line (unless a plugin turns it off; porchr-nvim does).

- **Header line:** the left shows agent values in the shape of a Claude Code status line, `[Opus 5.5] | porchr-ui | main* | ctx 34% | ses 5% (4h32m) | wk 7% (4d23h) | eff high` (model display name · session folder name · git branch (`*` when there are changes) · context · 5-hour window · 7-day window · effort); the right shows porchr's own, `Permission acceptEdits · idle · sub of <first 8 of the main> · ② Analysis · session name` (permission mode · state · its main for a sub · flow step · the session name in the room left, or the first 8 of the session id when it has no name). A lost connection, a protocol difference and search results come first on the right. When the line is too narrow it drops folder → branch → effort → the limits' time-left parentheses → sub·flow → limits in that order (the name keeps 8 cells). The full session id and the login are in the session info window (`session.info`). The `/` search line opens in its place. The input box and the header line take at most half the screen height; the input box scrolls keeping 4 lines above and below the cursor
  - Only values the agent reported: the model display name is the one Claude Code gave in its `initialize` answer, context comes from `usage_update`, effort from `applied.effort` of `get_settings`. Unknown parts are left out
  - **The limits (`ses`, `wk`) are the latest values the core collects from every session** (not just the current one; `usage.get`, `usage.changed`). The parentheses hold the time left until the window resets, colored by within 1 hour (`ResetSoon`, green) / within 12 hours (`ResetMid`, yellow) / later (`ResetFar`, dim). A window in warning uses `UsageHigh`, a blocked one `HeaderAlert`. A window whose reset time has passed is stale and left out, and values over 100% show as 100% (as in the Claude Code status line). Effort colors: low dim · medium plain · high yellow · above green
  - **Branch:** porchr-ui only reads it in the session folder with `git --no-optional-locks` (agent CLIs don't report the branch): at start, on switching sessions, when the current session's turn ends, and every minute. Not a git repository, no part
- **Agent line (progress line):** the last line of the conversation pane, with one blank line between it and the conversation (left out when the pane is very low) and a blank line before the panes below when there is room. It follows the Claude Code terminal's progress line and **is always English, whatever the `lang` setting** ([ADR-0028], addition of 2026-11-18): during a turn `✻ Thinking… (12s · ↓ 1.2k tokens) · (running tool) · <leader>ac to stop` (the status words are `Thinking`·`Writing`·`Running a tool`; Claude Code's list of verbs isn't copied. The tokens are this turn's response length `turnChars` from the core ÷ 4, counted the way Claude Code counts, and grow about every 0.5 s), while waiting for an answer `◆ Waiting for permission (1)`, then other sessions waiting for an answer `1 other session waiting · Ctrl+G to go` and MCP servers still connecting `Connecting MCP servers (1)` (during a turn only: after the turn the value is stale). The running tool's title is as the agent sent it. Hidden when idle. The keys shown come from the current keymap. The elapsed time is measured from the core's event times, so it is right after attaching again. Plugins change the text with `porchr.agentline(fn)` (that text is the plugin's). While the input box is hidden, the mode shows at the start of this line. Colors: highlight groups `AgentVerb` (glyph and status word), `AgentDetail` (parentheses, tool, key hints), `AgentWaiting`
- **Input box:** `[ui] input = "show" | "hide"`, `porchr ui --input hide`, actions `input.toggle` (turning it on moves to it) and `input.open` (open it and go to the first mode that takes text). While the answer pane is open, the input box is hidden unless you are in it
- **Side panes:** the session tree is 32 columns (`porchr.opt.tree_width`) and floats over the left when the screen is narrower than 100 columns. The context board is 36 columns (`porchr.opt.board_width`) and floats over the right when tree + board + 60 columns of conversation don't fit. A floating pane closes when you leave it
- **Top padding:** `porchr.opt.transcript_padding_top` (default `1`, 0–3, `0` for none) puts that many blank lines above the conversation pane only; the tree and the board still reach the top of the screen. The padding shrinks when the conversation pane would get lower than 3 lines. The notices at the top right of the conversation move down with it
- **Moving between windows:** actions `window.left/down/up/right`. From the top: conversation pane → answer pane → input box. `window.left` goes to the open tree and `window.right` to the open board; leaving them returns to the window you came from. At an edge it runs `tmux select-pane -L/-D/-U/-R` (inside tmux only, like vim-tmux-navigator). Plugins bind these in normal-like modes only (Ctrl+h in INSERT deletes). For vim-tmux-navigator configs see "In tmux"
- One porchr-ui shows one session at a time. To see several at once, run several porchr-ui (for example in tmux panes)

## Built-in keys

The built-in keymap is the minimal, modeless one porchr-ui uses when no plugin is loaded or a plugin is broken. porchr-nvim (the default) binds different keys: see the [porchr-nvim README](https://github.com/porchr/porchr-nvim). The built-in keymap avoids, as global keys, the keys that tmux setups often take without a prefix (Ctrl+h/j/k/l, Ctrl+\\, Ctrl+Shift+h/l/c).

| Where | Key | Action |
|---|---|---|
| Anywhere | Ctrl+Q | Quit (`quit`) |
| | Ctrl+X | Stop turn (`agent.cancel`) |
| | Ctrl+C | Clear input (`input.clear`; it doesn't stop the turn) |
| | Ctrl+N | New session in the current session's folder (`session.new`) |
| | Ctrl+O | Pick a session (`session.pick`) |
| | Ctrl+T | Session tree (`tree.toggle`) |
| | Ctrl+P | Context board (`board.toggle`) |
| | Ctrl+F | Search sessions (`search.sessions`) |
| | Ctrl+G | Go to a session waiting for an answer (`session.next_waiting`) |
| | Ctrl+R | Reconnect to the core (`core.reconnect`) |
| | Tab / Shift+Tab | Next / previous pane: input box → answer pane → conversation pane → session tree → context board (those shown). With ghost text, Tab accepts it |
| Input box | Enter | Send (`prompt.submit`) |
| | Alt+Enter, Shift+Enter, Ctrl+J | New line |
| | BS, Ctrl+H / Alt+BS, Ctrl+W / Del | Delete back / delete word / delete next char |
| | ← → ↑ ↓, Home·Ctrl+A, End·Ctrl+E | Move |
| | Alt+← · Alt+B / Alt+→ · Alt+F | Word start / after word end (like the shell and macOS Option+← →) |
| Completion menu open | ↑ ↓ / Enter / Esc | Choose / insert the chosen row (with none chosen, send) / close |
| Conversation pane | ↑ ↓ / Home End / PgUp PgDn | Previous·next block / first·last block / 5 blocks |
| | Enter, Space / → / ← | Toggle fold / open fully / close one level |
| | Esc | To the input box |
| Session tree | ↑ ↓ / Home End / PgUp PgDn | Move / first·last / half page |
| | ← / → / H / M | Close / open (folder or main) / all sessions ↔ under the launch folder / current main only ↔ back |
| | Enter / Del / Esc | Go to the session or toggle the folder / delete / to the input box |
| Context board | ↑ ↓ / Home End / PgUp PgDn | Move / first·last / half page |
| | Enter / Del / Esc | Go to the original message / delete / to the input box |

The answer pane, the search window, the folder picker, the adopt window, the first-run window, the board's add·edit window, the rename window, confirm windows and list windows take their own keys first (see each section). Selecting several sessions in the tree and adding·editing on the board need a plugin keymap.

## Features

### Conversation pane

- Each event kind is one block: your messages (Claude Code's look `❯ text`, with the background to the end of the line; more lines are indented by the mark's width; the painted cells aren't copied), agent text, thoughts (folded), tool calls (title, status, diff summary, first line of the result), plans (a status per item), permission requests and questions, the turn-end line (Claude Code's look `✻ Worked for 30s · done 3:10 AM`, always English; the duration is from the turn's start to its end in event times, so past sessions look the same, and a date goes before the time when it isn't today. An interrupted turn `✻ Interrupted after 12s · …`, an exited process, a restarted core and an error get other words and colors; with error text it adds ` · errors 2`, and the text opens from it), errors, and other agent output (a dim line; its label is the original kind as is in both languages (`system/task_notification`), and only labels porchr adds (standard error, non-JSON output) are translated; opening it shows all the text and the original JSON, [ADR-0023]). What a subagent does shows inside its parent tool block. Event kinds porchr-ui doesn't know (from a newer core) are skipped. The full table is at the top of `src/model.rs`
- **Markdown:** agent text, thoughts and plan text are drawn as Markdown (headings, lists, code blocks, tables, quotes, links). HTML is drawn dimmed as is, except `<br>`·`<br/>`·`<br />`, which break the line (inside table cells too, as on GitHub). `pulldown-cmark` parses, `src/markdown.rs` draws; while streaming, the whole message is redrawn. Next to Hangul, `*` emphasis, `__` bold and `~~` strikethrough are accepted more leniently than CommonMark (`**굵게(설명)**을` is bold too, `cjk_friendly`). A single `_` or `~` stays as it is, so a Korean tilde (`네~?`) or an identifier doesn't pair up. Bold, italic and inline code inside table cells are drawn too
- **Folding:** `block.toggle` switches closed ↔ open (tools: the first 30 lines), `block.full` opens fully (tools: the command, the full input, the full result and the inside of subagents), `block.close` closes one level (full → 30 lines → closed). A turn-end line with agent output or error text folds the same way. Block actions work only while you are in the conversation pane
- **Hiding tool blocks:** `transcript.toggle_tools` (porchr-nvim `<leader>ut`) hides finished tool blocks (Bash and subagent blocks too) and leaves one dim placeholder line `⋯ 3 tools hidden` for each run of hidden blocks (nothing is removed: you always see that something is hidden, and pressing it again brings them back). Running and failed tools (including a tool that started a background task still running), permission requests and questions always show. Moving between blocks counts the placeholder as one block; `block.toggle` or opening on the placeholder shows those blocks. When `/` search matches inside a hidden block, that block opens. It applies to the whole porchr-ui (switching sessions keeps it) and starts off every time; to start with it on, set `porchr.opt.hide_tools = true`. It only means something on screen, so the core doesn't change
- Board tool calls (`mcp__porchr__board_*`) are one line without a result line while closed (`✓ Board + Decisions: …`)
- **Adopted and forked sessions:** see "Adopting and forking agent sessions" below. The adopted line and the earlier-conversation block (folded at first) at the top of an adopted session, and the line linking two sessions joined by a fork (Enter goes to that session, like the `/clear` link line)
- **Read-only buffer and copy:** in plugin modes that don't take text, the conversation pane has a character cursor. You can move, select and copy (`y`) but not edit. The text is what you see on screen without the decorations at line starts (block markers, quote and code bars, the indent of wrapped lines) and with lines wrapped by the screen width joined again, so `yy` on a paragraph copies one line (list markers stay). `j` `k` move by screen line
- The cursor is remembered as (block, position in the block), so it stays on the same character through streaming, folding and resizing; on the bottom line it follows new text. Entering the pane puts it on the bottom line. `block.next/prev` go to the start of a block; `block.yank` copies the block's raw text (Markdown for agent text, the full command and result for tools). The copied area is highlighted for 300 ms. The built-in keymap moves by block instead. Code: `src/body.rs`, `src/wrap.rs` (`ScreenRow`)
- **Search, turn jumps, marks:** `search.*` (`/` `?` `n` `N` `*` `#`) searches the text of the current window literally. The search line opens in the header line's place, follows as you type and highlights the matches; in the conversation pane it also searches inside closed blocks and opens them. Options `porchr.opt.ignorecase`, `smartcase`, `hlsearch`, `incsearch`, `wrapscan`. `turn.next/prev` go to the next·previous user question block. `mark.*` take one more character: `a`–`z` and `'` (the position before the last jump), remembered as (block, position), per session. Code: `src/search.rs`, `src/jump.rs`

### Input box and vim editing

- The vim editing engine is in porchr-ui (Rust); plugins bind its keys ([ADR-0016]). It works in plugin modes that don't take text (normal, visual). The built-in keymap is modeless and binds no vim actions. The keys are in the porchr-nvim README
- **Input box:** motions `motion.*`, operators (`op.delete/change/yank` and more) with motions and text objects (operator-pending, counts multiply), paste, undo, visual by character, line and block, `.` repeat, registers, line moving (`edit.move_line_down`·`edit.move_line_up`: the current line, or the selected lines in visual, down·up by the count, like LazyVim's `<A-j>` `<A-k>`; works in INSERT too). Code: `src/edit.rs` (pure functions), `src/input.rs`
- **nvim default actions:** compared with nvim's `:h index`, what makes sense in the input box and the conversation pane: screen scrolling (`src/screen.rs`), the jump list, the change list and input box marks (`src/inmarks.rs`), search follow-ups (`gn`, `d/text`), folds in the conversation pane (`zo` `zR` …), replace mode (`replace = true` in `porchr.mode.define`), INSERT `Ctrl+o`, `U`, `.` for a visual change, grapheme clusters (NFD Hangul, combining marks and ZWJ emoji are one character, unicode-segmentation), `gx` (opens with macOS `open`)
- **Block visual** (`src/block.rs`, ported from Neovim's `ops.c` `block_prep` and block operations): `visual = "block"` in `porchr.mode.define`; a block register keeps its width (`Register.block`); in the conversation pane the block is screen rows × screen columns. `Ctrl+v` after an operator (`op.force_block`). In visual the cursor can stand one column past the end of a line (as in nvim), and tabs count up to the next tabstop
- **Checked against nvim:** the same text and keys are fed to `nvim --headless --clean` and the results compared (see "Tests")
- **System clipboard:** with `porchr.opt.clipboard = "unnamedplus"`, `y` `d` `c` `x` also go to the system clipboard and `p` takes from it. On the same computer it uses `pbcopy`·`pbpaste` (macOS); over SSH or without `pbcopy`, OSC 52 (write only, so `p` then pastes porchr's own register). Code: `src/clipboard.rs`
- **Per session:** registers and system clipboard reading stay the same when you switch sessions. What you were writing (input box text, cursor, undo, input box marks) is kept per session and comes back when you return, until porchr-ui closes. Switching in INSERT finishes INSERT on the session you leave and starts it again on the one you enter
- **Word keys:** in the input box Alt+← / Alt+B go to the word start (`motion.word_prev`) and Alt+→ / Alt+F after the word end (`motion.word_end_after`, like the shell and macOS Option+→; word classes as in nvim; in modes that don't take text and in the conversation pane, use `e`). Ghostty sends Option+← → as Alt+B·Alt+F with its default keys (`alt+arrow_left=esc:b`); Option+B·F arrive as Alt only with `macos-option-as-alt`. These keys stay even when a plugin turns off the built-in global keys
- `porchr.opt.normal_after_submit` (default false): after you send from a mode that takes text (INSERT) and the core accepts it, go to normal (if it couldn't send because a turn is running, stay). `porchr.opt.autoindent`, `porchr.opt.shiftwidth`: indentation like nvim's autoindent·smarttab
- **`$EDITOR`:** `editor.open` edits the input box text in `$VISUAL`·`$EDITOR` (otherwise nvim, then vi). porchr-ui hands over the screen and key reading and keeps receiving the core's events meanwhile. If the editor exits with 0, the input box text changes (one undo; it isn't sent). Code: `src/editor.rs`, `external_editor` in `src/main.rs`

### Answer pane

- Answers permission requests, the agent's questions (`AskUserQuestion`) and plan approval (`ExitPlanMode`). ↑↓·Ctrl+N/P choose, a digit answers right away, Enter confirms, Esc leaves (the request keeps waiting). For questions ←→ move between questions and Space checks an item in multi-select; for plans PgUp/PgDn scroll the plan text
- Letter keys are not answers. With the Korean input source on, a typed jamo arrives only when you press the confirming key, so the Enter right after a letter is ignored once (so ㅜ+Enter doesn't become an answer). A pane that just opened doesn't take a confirmation for 0.3 s (so an Enter meant for the input box doesn't answer a new request)
- The answer pane's keys come before the plugin keymap. Use it with the English input source: a bare `ㅜ` is neither an answer nor Ctrl+N. Ctrl+N/P with the Korean input source on works inside tmux when the two lines in "In tmux" are set. Code: `src/ask.rs`

### Sessions and the session tree

- **Session picker** (`session.pick`, built-in Ctrl+O): sessions waiting for an answer → running → recent; type to filter by name, folder and id. `session.next_waiting` (built-in Ctrl+G) goes to a session waiting for an answer; the agent line shows `n other sessions waiting`. `session.prev`·`session.next` (creation order, wrapping at the ends), `session.other` (the session you were on before). Code: `src/sessions.rs`
- **Session tree:** on the left, from the top of the screen to the bottom. Path > main > sub ([ADR-0035] decision 1). Mains are grouped by their folder (cwd), and folders fold. The core keeps the order, so every UI shows the same one: folders in the core's folder order (`folder.order`; folders never moved go after, in path order), and inside a folder mains and inside a main subs by the core's order value (`order`: at first the creation time, so the newest is first; moving rows swaps the values). `tree.move_down`·`tree.move_up` swap the cursor row with the next·previous row of the same group on screen (folders, mains in a folder, subs in a main; `session.reorder`·`folder.reorder`). A sub (a session with a parent session) sits right under its main, indented one more step; if its folder differs from the main's, the path relative to the main's folder is shown dimmed. A main with subs is a block that folds (`▾`·`▸`; folded, it shows the number of subs and the waiting count of the whole block). If messages wait in the session mailbox to be delivered, the row shows `✉2`. A flow step session has `② Analysis` after its name (the step name is shortened when narrow). The cursor follows the session, not the row number (it doesn't jump when the list changes; when a row is deleted, the row below moves up). While you are in the tree, the cursor row is painted to its end (`TreeCursorLine`; in themes with a background color, the default `terminal` theme doesn't paint it), and the current session's name is bold in a color apart from folders and the cursor (`TreeCurrent`)
- **Scope:** by default the tree shows the sessions in the launch folder (the folder porchr-ui was started in, `--cwd`) and the folders under it; the current session is always shown. `tree.scope` switches to all sessions and back, until that porchr-ui closes. The starting scope is `porchr.opt.tree_scope = "under"` (default) `| "all"` (for example in `~/.config/porchr/init.lua`). With hidden sessions the title is `Under ~/path 3/12`, with all sessions `All sessions (12)`. If any sub is in scope, its main and all its subs are shown. `tree.scope_main` (built-in `M`) shows only the current session's main and its subs, and pressing it again goes back (title `Current main only 3/12`; `tree.scope` turns it off). The count of sessions waiting for an answer and `session.next_waiting` always cover all sessions
- **Actions:** `tree.toggle` (opening moves to the tree; if open, closes it), `tree.down/up/first/last`, `tree.half_down/half_up`, `tree.prev_folder/next_folder`, `tree.open` (a session: go there with focus on the conversation side; a folder: fold or unfold), `tree.collapse` (an open folder or main row: close it; a row inside one, or one already closed: go up to that folder or main and close it), `tree.expand` (a closed folder or main: open it; open: go to its first row), `tree.fold` (toggle the cursor row's folder or main), `tree.new` (new session in the cursor's folder), `tree.new_sub` (a sub under the cursor row's main; on a sub row, its main), `session.new_sub` (under the current session if it is a main, or under its main if it is a sub, in the current session's folder), `tree.scope_main`, `tree.yank` (copy the cursor session's full id, or the path on a folder row, to the register and with `clipboard = "unnamedplus"` to the system clipboard), `tree.delete`, `tree.select`·`tree.cancel`, `tree.rename` (rename the cursor session), `tree.toggle_width` (widen to the longest row, up to 60% of the screen ↔ back to `tree_width`), `tree.move_down`·`tree.move_up`, `tree.fork` (fork the cursor session, see "Adopting and forking agent sessions" below), `session.delete` (the current session), `keymap.window` (help for this window's keys only)
- **Names:** the core keeps a session's name and where it came from (`titleSource`: the agent's title or you). The agent's title is the session title claude makes once the first prompt is sent (without an answer, again at that turn's end or the next prompt; with no title (`null`), again with the next prompt's text; up to 3 times in all; `generate_session_title` in the core README). A session without a title shows its id, and the first prompt never becomes the name. `session.rename`·`tree.rename` open a one-line window with the current name; Enter renames (`session.rename` RPC; claude is told too), an empty Enter goes back to the automatic name. A name you set always wins. `session.info` shows the current session's name and source, porchr session id, agent (claude) session id, folder, main·sub, the session it was forked from (for a fork), flow step, created time, state, model·effort, permission mode, login and session folder; `Enter` copies that row's value, `y` the session id, `r` renames. `session.yank` copies the current session id. Code: `src/session_edit.rs`
- **Selecting several:** `tree.select` starts a range and the cursor extends it. `tree.open` selects or unselects the range (or the cursor row) and closes the range. `tree.delete` deletes the selected sessions and the range
- **Deleting:** after a confirm window (`y`·Enter yes, `n`·Esc·`q` no; Korean ㅛ·ㅜ too), the core's `session.delete` stops the agent and moves the records to `trash/<id>/` in the state folder. For a main with subs there are two choices: `y`·Enter deletes the subs too, and `m` (Korean ㅡ) deletes only the main and makes its subs mains (the window shows how many subs it has). A running turn is stopped first. If the session you are viewing is deleted (also by another UI or `porchr rm`), porchr-ui goes to the previous session → the most recent session → a new session in the same folder
- The tree is one file, `src/tree.rs`: it takes the session list and returns action results and rows to draw
- **`/clear`:** Claude opens a new conversation, and the core splits it into a new session in the same folder ([ADR-0033]). porchr-ui follows from the session it was showing to the new one (the text you were typing comes along) and says so in a notification. The end of the old session and the top of the new one each have a line pointing at the other (`── /clear: the new conversation continues in session 5cc15978 (Enter) ──`); Enter on it goes there, and yanking it copies that session's id. The new session shows up in the tree as one more session in the same folder. `session.other` goes back

### Search sessions

- A window in the middle that searches the core's index across sessions (`search.query`). An input line at the top (`Search › `), result rows below: `time  session name  kind  …context…`, newest first, with the matches highlighted and rows inside a subagent marked `↳`. On a narrow screen the time goes first. The context is a summary the core trims (exception 3 in [ADR-0023])
- Matching is the same as in the core: literal text (inside words too), case-insensitive, space-separated words must all appear, `"…"` is one phrase. It searches when you stop typing for 0.15 s. Text of a running turn can be found once that turn ends (search the current session with `/`)
- In the window (porchr-ui takes these keys, not the keymap): ↑↓·Ctrl+N/P move, Ctrl+D·Ctrl+U half a list (every list window: this one, keymaps, session picker, folder pick, adopt, themes, notification history, board copy, flow view, session info, subscription usage), Enter go, Esc close, Ctrl+T only under this folder ↔ all sessions (the title shows the scope; it starts at all sessions), Ctrl+W delete word, Ctrl+C clear. Closing it or switching sessions keeps the words, results and cursor (reopening shows them without searching again)
- **Enter:** switches to that session (if it is another one, after receiving its records) and puts the cursor on the match in that message block. It opens what has to be opened; inside a subagent it opens the parent Agent block fully. If the words appear several times in the block, it picks the place whose context matches the result. The match (the first highlight in the result row) becomes the `/` search text, so `n` `N` continue. The position before the jump is mark `'` (marks are per session; if you came from another session, `session.other` goes back). A board item without an original message puts the cursor on that item in the board
- **By session id:** if the words are the first 4 or more characters of a session id (or the full id; one word, case-insensitive), that session's row (`time  session name  Session  id  folder`, the time is the last activity) is at the top. It is the same rule as `porchr ui <id prefix>`; several matches are all shown, the most recently active first. Enter goes to that session (if it is the current one, the window just closes). It follows the Ctrl+T scope. It matches against porchr-ui's session list, so it shows as you type, and the record search still runs (messages and boards that contain the id show below)
- Actions: `search.sessions` (open), `search.sessions_word` (open with the word under the cursor in the conversation pane or the input box, or with the visual selection; a selection with spaces is wrapped in `"…"`)
- `porchr ui <id> --seq <n>` opens at that message block; it pairs with `id:seq` from `porchr search`. Code: `src/search_all.rs` (window, where to go), `src/jump.rs` (`goto_hit`)

### Context board

- On the right, from the top of the screen to the bottom (36 columns, `porchr.opt.board_width`; it floats when it doesn't fit, see "Screen layout"). The content is the core's per-session `board.md`; when Claude (porchr's MCP tools), another UI or an editor changes it, it updates right away (`board.changed`). The cursor follows the item
- **Rows:** the four sections are always shown (`▾ Decisions 3`; To do shows `2/5`, done/all). An item is a marker (◆ decision, ? open question, ○ to do, ✓ done, · note) + text (wrapped) + `#turn` on the right (the turn of the original message), with the details dimmed below, up to 3 lines. Done items go dim to the bottom of their section
- **Actions:** `board.toggle` (opening moves to the board), `board.add_block` (an add window filled with the current conversation block, or with the visual selection; its original message is that block). In the board: `board.down/up/first/last/prev_section/next_section`, `board.half_down/half_up`, `board.open` (an item: go to the original message, that block in the conversation pane, with the position before the jump as mark `'`; a section title: fold), `board.preview` (moves only the conversation pane), `board.add` (in the cursor's section), `board.edit`, `board.done` (to do, open questions, user sections), `board.delete` (confirm window), `board.fold`
- **From the session before (before `/clear`, before a fork, the previous flow step):** `board.copy_prev` opens a list of the items on the board of the session this one was cleared from, else the session it was forked from, else the previous step's session in its flow. The window title says which (`(before /clear)`, `(before the fork)`, `(previous step 1 "…")`). Tab picks (several), Enter copies (the cursor row if nothing is picked); copies keep the section, text, details, done mark, and original message, and items already here are skipped. A copied item's original message is in the old session: `board.open` switches there and goes to that message, `board.preview` only tells you, `board.info` names the session. The built-in keymap has no key for it (porchr-nvim: `P` in the board)
- **User sections:** after the four built-in sections come config sections (`[board] sections` in the config file, all sessions) and session sections (headings in board.md, this session only). `board.section_add` opens an add window (the name on the first line, Alt+Enter for a description). On a session section title `board.edit` changes the name and description and `board.delete` deletes it (its items move to Notes); on built-in and config sections they only explain. `board.info` shows the source and description (for an item, its original message). User section items have the marker ▪ (nerd: a tag) and can be marked done. Tab in the add window cycles through the user sections too
- **Writing while looking at the board:** if the conversation pane was showing something other than the bottom (after Enter·`p` in the board, or after moving up in the conversation pane), it keeps that place when you go to the input box (like an nvim window). A block previewed with `p` keeps its bar (▌) while you are in the input box, and entering the conversation pane puts the cursor on it. After you send, it follows the bottom (the new answer) again
- **Add·edit window** (top middle): the first line is the text, Alt·Shift+Enter starts the details on the next line, Tab·Shift+Tab change the section, Enter saves, Esc cancels. porchr-ui takes these keys, not the keymap
- From the conversation side `window.right` goes to the board and from the board `window.left` returns. Above, below and to the right of the board are tmux panes. While the board is docked, notifications appear to its left. Code: `src/board.rs` (pane), `src/board_state.rs`, drawing in `src/view.rs`

### Completion

- A slash command window opens at `/` (the list the core sends: description, argument hint, aliases; the first row is preselected; a docs window). In the middle of text, `/` offers skills only. Choosing a command inserts `/name ` and shows its argument hint dimmed (it doesn't send). Before a session's first prompt, the list is the one the core remembered for that agent and folder
- A file path window opens at `@` (at the start of the text or after a space). The core gives the candidates (`session.file_suggestions`: the ones Claude Code gives, the same as its terminal's `@` list, up to 15; before claude has started, the core looks in the session folder and follows `.gitignore`). It asks when you pause typing, and until the answer comes it filters the previous answer by what you typed. The first row is preselected. Choosing one inserts `@path ` (it doesn't send; Claude Code expands the file). A folder inserts `@folder/` and asks again inside it. A path with a space becomes `@"path"`. The candidates and the `@path` you insert are relative to Claude Code's current folder (where the agent last `cd`'d inside the working folder), which can differ from the session folder; when it does, the window title shows it (e.g. `@ · ./docs`)
- Words (input box > text sent in this session > conversation): the rest of the first candidate shows dimmed. In an empty input box, the next prompt Claude suggests (`prompt_suggestion`) shows dimmed. `completion.accept_ghost` (porchr-nvim and built-in `Tab`) accepts it. The word window opens only when you open it. Prompt suggestions are on by default; `[claude] prompt_suggestions = false` in the config file turns them off
- The engine is `src/complete.rs`; plugins bind the keys (`completion.*`, `{ win = "completion" }`; the API is in the top comment of `src/plugin.rs`, in Korean). The behavior follows blink.cmp

### First-run window

- On launch, if the core (`setup.get`) has neither an answer nor a config file value, a window opens in the middle: which permission mode new sessions start in, manual → auto → bypass (under bypass, Claude Code's warning text as it is). porchr passes the answer to Claude Code as `--permission-mode` and doesn't change Claude Code's settings files ([ADR-0024])
- No row is chosen at first (there is no recommendation): choose with ↑↓·Ctrl+N/P·1–3, then Enter. Esc closes it without remembering anything (it asks again at the next launch; until then Claude Code uses its own settings). The window takes all keys first
- The core keeps the answer in the state folder (`setup.set`). A session created at launch also uses the answer at its first prompt. If you answer somewhere else, the window that opened at launch closes
- Open it again with `setup.permission` (porchr-nvim `<leader>ap`; no built-in key; in the shell `porchr setup`). The current answer is marked `(current)`; if the config file has a value, the top line says that value wins. Code: `src/setup.rs`, drawing in `draw_setup` in `src/view.rs`

### Subscription usage

- Action `usage.view` (porchr-nvim `<leader>au`, no built-in key): a floating window with the latest subscription usage the core collected, per agent. For Claude Code: per window (5-hour, 7-day, and others depending on the account) the used share · time left and reset time · state, extra usage (its state and why it is off), when it was received, and which session reported it. Window names and state words are exactly what Claude Code gave. New values redraw it while it is open. Esc or Enter closes it
- The source is the `rate_limit_event` Claude Code emits when the limit values in an API response change (at 1% granularity; not on every response). So it is empty until some session has called the API. porchr does not call the provider's API itself. Claude Code's `get_usage` control request is marked "experimental, may change", so it isn't used
- It survives a core restart (`usage.json` in the core's state folder). With an old core (no `usage.get`) only the current session's value shows
- **Continuing after a usage limit:** when the core continues a turn that stopped at a usage limit once the limit resets ([ADR-0037], the core's `auto_continue`), the conversation shows one line each time (a line still waiting in the warning color, a continued line in the info color, finished ones dimmed): while waiting `⏸ Usage limit reached · resets 15:40 · continuing automatically at 15:41 (1/3) · <leader>ac to cancel` (the cancel key is the stop-turn key, only on a line still waiting), when it continues `▶ Usage limit reset · continuing automatically (1/3)` (the start of that turn, so `[[` stops there), when it stops `■ Not continuing automatically: reason`. The message porchr sent isn't drawn like your message (`porchr events <session>`, `Y` on the continued line copies it)

### Changing the permission mode in a session

- The `permission_mode.next` action (porchr-nvim `Shift+Tab` in the input box, NORMAL·INSERT; no built-in key) moves the current session to the next permission mode in the same order as Shift+Tab in the Claude Code terminal: default → acceptEdits → plan → bypassPermissions (only in a session started that way) → auto (only when your account has it) → default. Modes Claude Code refuses are skipped (the skipped ones go to the log). The new mode shows in a notification and the header. If claude hasn't started yet, the core starts it and then changes the mode (`session.permission_mode.set` RPC)
- Which mode new sessions start in is the first-run window above. A mode changed in a session stays when claude is started again to resume (the core passes the mode claude last reported, as Claude Code's own `--resume` does); a new conversation starts in the session's own mode. A sub gets its main's current mode when it is made (also one changed in the main before its first prompt; except plan mode, where it gets the mode set for the main: a sub in plan mode couldn't do any work)

### New session in a picked folder

- Action `session.new_folder`. `session.new` (built-in Ctrl+N) creates a session in the current session's folder and `tree.new` in the cursor's folder; this window picks another folder. A window in the middle: an input line at the top (`Folder › `) and folder rows below, `~/path  Sessions: n` (the current session's folder shows `Current session folder`)
- At first: the folders sessions were opened in, the most recently active first (only folders that exist). Typing filters them (case-insensitive)
- Text starting with `/` `~` `.` is a path. If it ends with `/` or its last part is `~` `.` `..`: that folder itself (at the top) and the folders under it; otherwise the folders starting with the last part (by name, up to 200, an exact name at the top). Names are compared in NFC (NFD Hangul folders made by Finder match too). If the OS opens the typed path as a folder (a case-insensitive volume etc.), it is at the top even if the name differs. Hidden folders show only when the typed name starts with `.`. Relative paths (`.` `..` `./…`) start from the current session's folder; `~` is the home folder (`~user` and an empty `HOME` are not expanded)
- In the window (porchr-ui takes these keys): ↑↓·Ctrl+N/P move, Ctrl+D·Ctrl+U half a list. Tab completes the path like a shell: up to the common prefix, a single match becomes that folder + `/`, and with nothing more to complete it enters the cursor row's folder + `/` (keeping the form you typed, such as `../`). Enter creates a new session in the cursor row's folder (resolved to the real path), Esc closes, Ctrl+W·Ctrl+C delete. Pasted text becomes one line (a trailing newline is dropped)
- **Folders that don't exist are not created:** porchr-ui says so and the window stays. It reads folders only when the typed text changes
- Not bound in the built-in keymap (`porchr ui --cwd <folder>` does the same). Code: `src/folder_pick.rs`, drawing in `src/view.rs`

### Adopting and forking agent sessions

Continue a Claude Code session made outside porchr (in a terminal), or the conversation of a deleted porchr session, in a new porchr session ([ADR-0038]). One agent session goes with one porchr session only (sessions in the trash don't count), and a conversation open somewhere else is not continued here too (two processes would append to the same record and mix the conversations). What porchr reads: the porchr README, "Claude Code files porchr reads"

- **Adopt window** (action `session.adopt`, no built-in key, porchr-nvim `<leader>fa`): on opening, it asks the core for the sessions in that CLI's records (RPC `agent_session.list`). Latest modified first, **those started in the current session's folder or below it first**, then other folders. Each row: the name (the one that CLI shows, or else the first prompt) · folder (`.`·`./below`·`~/path`) · modified time; `porchr <name>` if a porchr session has that conversation (or "being removed"), `open · pid …` if it is open outside porchr. Under the list, details of the cursor row (id·branch, folder·started·modified, first prompt, what Enter does)
- The list includes sessions porchr made (the ones Claude Code's own `claude --resume` picker doesn't show: the way to bring back the conversation of a deleted porchr session)
- In the window (porchr-ui takes the keys): typing filters (name·first prompt·folder·branch·id·owning porchr session), ↑↓·Ctrl+N/P·Ctrl+D/U, Esc closes, pasted text becomes one line. **Enter:** if a porchr session has that conversation, go there (no adopting); otherwise adopt it into a new porchr session (`session.adopt`). **With no matching row, Enter adopts what you typed as a session id or name**: the list only reads the records and can miss some; the id or name always works (Claude Code's `/status` shows both). If the records can't be read, the list is empty and a typed id is adopted with the current session's folder as the folder it started in
- Adopting takes until the core has started claude and received the earlier conversation (usually under a second, up to 30 s): meanwhile `Adopting …` shows under the window and Enter is ignored. Then it goes to the new session (if you closed the window or started another adoption meanwhile, it leaves the screen as it is and only tells you). At the top: `Adopted: Claude Code session <name> (<id, 8 chars>) · <folder>` (just the id if it has no name) and the **earlier-conversation block** `▸ Earlier conversation exported by Claude Code · only after the last compaction · N lines` (folded at first; `block.toggle` opens it as that CLI exported it: the same text as Claude Code's `/export`, only the conversation after the last compaction, tools as one folded line, no thinking). The name is that CLI's name; the permission mode is decided like for a new session
- **Conflict window** (`open outside porchr`): if a process outside porchr has the conversation open, it shows that process (pid·kind·folder) and lets you choose. `y`·Enter try again after closing it (porchr doesn't stop other processes: close it in the terminal, then press), `f` fork (leave the original as it is and continue in a new conversation that carries it; the top line says `Adopted as a fork`), `n`·Esc cancel (nothing was made). Korean ㅛ·ㄹ·ㅜ work too
- **When resuming or sending is blocked:** if you send a prompt to any session (not only an adopted one) whose conversation is open outside porchr, the same conflict window shows the core's message as is (also while porchr's claude for that session is running: Claude Code doesn't stop a terminal from resuming it, so the core checks before every send): `y`·Enter send again after closing it, `f` fork this session and send the text to the new one, `n`·Esc cancel (the text stays in the input box). If turns were added outside while porchr's claude for that session was running, the core restarts that claude before sending so it picks them up (nothing to do here), except while that claude runs background tasks: then the send fails with the core's message (the text stays in the input box) and you can end it with `porchr close <session>` and send again. If that CLI deleted the old record so there is nothing to continue (Claude Code `cleanupPeriodDays`, 30 days by default), or another porchr session has the conversation, it shows the core's message as is (the session gets the same error block)
- **Forking a session** (action `session.fork` for the current session, tree `tree.fork` for the cursor session, no built-in key, porchr-nvim `<leader>bf`·`c` in the tree): makes a new porchr session in the same folder and goes there. Its conversation starts at its first prompt as a new conversation carrying the old one (Claude: `--resume <old> --fork-session --session-id <new session id>`); the old session stays usable. The new session starts with `fork: forked from session <old> (Enter)`, the old one ends with `fork: forked to session <new> (Enter)`. Name and permission mode come from the old session (the title is asked again at the first prompt, so even a name you gave the old session is replaced once the new conversation's title comes). Text you were typing stays in the old session (unlike following a `/clear`: the old session goes on being used). Not during a turn, nor before the session has a conversation (it tells you)
- A forked session's board starts empty: `board.copy_prev` in the board pane (porchr-nvim `P`) copies items from the old session's board (window title `(before the fork)`). The session info window (`session.info`) has a `Forked from` row
- Code: `src/adopt.rs` (window, conflict window), drawing in `src/view.rs`, core calls in `src/app.rs`

### Background tasks line and effort

- **Background tasks line:** one line under the input box, above the header line. Like Claude Code's background tasks, it lists the subagents and background commands running now: `↻ 2 background · general-purpose Review the diff (3 tools · 41.8k tokens) · local_bash Build the core · <leader>ab go`. It stays after the turn ends while they run. The kind is the name as received (`subagent_type` for a subagent, otherwise `task_type`), the description is the text as received, and a task started by a subagent is marked `↳`
- When the line is narrow, the task part is shortened with `…` (progress counts only when they fit whole) and the key hint stays. With no running tasks there is no line; when the agent process ends, it is cleared
- Action `tasks.jump`: go to the tool block that started a task, the next task on each press (no built-in key; porchr-nvim `<leader>ab`). The core turns Claude Code's `background_tasks_changed`, `task_started` and `task_progress` into the session state `backgroundTasks`
- **effort:** `eff xhigh` at the left end of the header line. It shows only `applied.effort` (the value the next message will use), which the core asks Claude Code for with `get_settings` at launch and after `/effort` and `/model` turns. A model that doesn't report effort shows none. porchr doesn't guess it from settings files

### Session mailbox (messages between sessions)

With the core's session mailbox ([ADR-0035]), messages other porchr sessions send and the end reports of sub sessions show in the conversation. The coordination tools agents call (`session_spawn`·`session_send`·`session_wait`·`session_list`) and `porchr send` are in the core README, "What the core does", coordination between sessions

- **Message lines:** at the start of the turn a message opened, one block per message. One head line `✉ Message from session 1a2b3c4d "name" (Enter)` and the whole text under it (Markdown, not shortened). A sub's end report is `↩ End report from sub 1a2b3c4d "name" (Enter)` with the sub's last message as is. If the report's turn did not end normally (`end_turn`), the reason is added (`· cancelled`) in the error color. The name and whether it is a sub come from the current session list (a deleted session shows only its id, without `(Enter)`; Enter only says so). Enter goes to the session that sent it (like the `/clear` link line). Copying (`block.yank`) gives the text as is. A message the user sent with `porchr send` is a normal prompt block
- **Messages from Claude Code sessions:** a message received through Claude Code's own messages between its sessions (`SendMessage`, outside the porchr inbox) shows at the start of the turn it opened too (the core's `agent_output` `peer_message`). One head line `✉ Message from Claude Code session <name>` and the whole message under it (Markdown). The name is the Claude Code session name the sender gave (its address if none); it isn't a porchr session, so there is nowhere to go: Enter (`za`) expands it, showing what the agent received as is (with the frame Claude Code added) and the raw JSON. This line opens a turn too (`[[ ]]`; a message arriving mid-turn, or right after another, doesn't split the turn). A message from a background subagent inside the same session reads `✉ Message from Claude Code subagent <name>`, and its final report `↩ Final report from Claude Code subagent <name>`. Copying gives the message as is
- A turn opened by messages is a turn: turn jumps (`[[` `]]`) and turn numbers start at its first message (queued messages come together in one turn)
- **Coordination tool blocks:** a `session_spawn` block shows the sub it started, `session_send` the receiving session, `session_wait` one line per session it waits for: `⇢ sub 1a2b3c4d "name" · running · inbox 1`. The state (waiting for you n·running·idle·exited·inbox n) comes from the session list when drawn. Folded, a spawn block shows it instead of the first result line, while send and wait blocks keep the first result line too (delivered·queued·held, timed out). Opened (`block.open`), the block shows the result text the porchr MCP server returned as is; if the tool failed, the first error line as before. With one session that is in the list, the line ends in `(Enter)` and `block.toggle` (Enter) goes to that session (with several, or on failure, it folds and opens)
- **Running subs line:** one line under the background tasks line: `⇉ 2 running subs · name running · name waiting for you 1 · <leader>as go`. The subs of the current session's main that are in a turn or have messages to deliver (what the core counts for its limit on subs running together), in the order they were made. A sub shows its main's subs too, with the current one in the current color. When narrow, the end is cut with `…` and the key hint stays
- Action `subs.jump`: from the main, the first running sub; from a running sub, the next one, after the last the main; from an idle sub, the first running sub (no built-in key, porchr-nvim `<leader>as`)
- **Held messages:** a message the core held because the receiving session runs in bypass mode opens the answer pane `Held message`: the title the core gave (the sender) and the whole text (long text scrolls like a plan approval), with only the two answers the core gives (`Deliver`·`Drop`; there is no "reject with a message", since text written when dropping would go nowhere). The conversation keeps a `✉ Held message · …` block with the answer and the whole text. The terminal notification reads `Held message: …` (the same notification as a permission request). Messages arriving and subs finishing are not notified on their own (the turn-end notification covers them)

### Flows (handing off steps)

In the core's flows ([ADR-0036]) one step is one main session. Handing off, report files, the template and `porchr handoff` are in the core README, "What the core does", flows

- **Your gate:** when a step main's agent hands off with `flow_handoff`, the answer pane `Flow handoff` opens: the title the core gave (`Flow handoff: step 1 "…" → step 2 "…"`), the whole report (Markdown; long text scrolls with PgUp/PgDn), and where the report file is. If the report file was edited after the request, it shows that text (what approving hands off) and says so. The answers are the three the core gives (`Approve`·`Edit the report, then approve`·`Reject`) plus `Reject and write a message…` (the reason goes to the agent's tool result). **Edit the report, then approve** opens the report file in `$EDITOR` and approves when the editor exits with 0 (with `:cq` the gate keeps waiting; the core reads the report file again when approving). The conversation keeps a `⇥ Flow handoff: …` block with the chosen answer's name. The terminal notification is the same as for a permission request
- **Following:** when the step you are viewing moves on (the approved turn ended and the next step's session was made), porchr-ui moves to the next step's session and says so in a notification. What you were typing stays with the previous step's session (each session keeps its own draft). It does not move while replaying past events
- **Link lines:** at the end of the previous step's session `── Flow: the next step (2 "…") continues in session 5cc15978 (Enter) ──`, at the top of the next step's session `── Flow: step 2 "…" · the previous step (1 "…") is in session 1a2b3c4d (Enter) ──`. Enter goes to that session; copying gives its id (like the `/clear` link lines). If that session was deleted, there is no `(Enter)` and Enter only says so (the `/clear` link lines too)
- **Previous step's report:** the next step's first message is `⇤ Report of step 1 "…" (written by the agent | edited by the user | handed off by the user) · session 1a2b3c4d "name" (Enter)` with the report as is under it. The frame porchr adds for the agent (in English) is not shown (it is in the raw log and the core README)
- **Flow view** (`flow.view`, no built-in key, porchr-nvim `<leader>af`): a floating window for the flow the current session (for a sub, its main) is in. One row per step: `●` for the session you are viewing, `① …`, the state (`handed off`·`edited`·`by the user` / `awaiting approval` / `approved, hands off when the turn ends` / `in progress`), the session name (`deleted` if gone). The report file of the cursor row's step is previewed under the list. Enter goes to that step's session, Ctrl+G opens that report file in `$EDITOR` (edits made while the gate waits are what goes over). Typing filters. It redraws when the flow changes
- **Handing off yourself** (`flow.handoff`, no built-in key, porchr-nvim `<leader>ah`): the input text is the report. If the input is empty, the agent's last message of the last finished turn (like `porchr handoff --last`). While a turn runs, only the input text (so a message still streaming in does not become the report). Press `y` in the confirm window (what goes as the report, which step ends, and if a turn is running, that it waits for it). Your own handoff is not asked again. A session not in a flow starts a new flow as step 1. The input is cleared after handing off. A sub, a step already handed off, a step with a handoff pending, and the old session of a step split by `/clear` are told why, without the confirm window
- The flow list is read with `flow.list` when attaching and kept up to date with `flows.changed`·`flows.removed`

### Notifications

- **Notification window:** top right (left of the board while it is docked). The border color depends on the level (`Notify` info · `NotifyWarn` warning · `NotifyError` error); warnings and errors also get a title on the border. The text uses `NormalFloat`. Info and warnings stay 5 s, errors 8 s
- Things you can already see on screen (you switched sessions, plugins loaded) don't pop up; they go only to the notification history (`notify.history`, with a level column, the last 200). Plugins call `porchr.notify(msg, level)` (`"info"` default · `"warn"` · `"error"` · `"debug"` history only)
- **Terminal notifications** (`[ui] notify`: `"bell"` default · `"osc9"` · `"osc777"` · `"off"`): for new permission requests, questions and plan approvals, and when a turn ends. In tmux the bell marks the window in the window list; `osc9` and `osc777` are desktop notifications (inside tmux they need passthrough, see "In tmux"). Requests that were already waiting when porchr-ui attached aren't notified
- **Turn ends:** for the session you are viewing, the turn-end event tells finished, ended with an error, or the agent ended during the turn; a stopped turn isn't notified. For other sessions (`[ui] notify_scope = "all"`), when the state goes from in a turn to idle. `[ui] notify_turn_end = false` turns turn ends off (on by default). `[ui] notify_scope = "this"` (default) `| "all"`
- Ghostty removes a desktop notification by itself after 3 s while its window has focus (Ghostty source `SurfaceView_AppKit.swift` `showUserNotification`)

### Themes and icons

- Every place that uses color has a **highlight group** (like nvim's). The 13 base groups (`Normal` `NormalFloat` `Dim` `Accent` `Attention` `Ok` `Warn` `Error` `Info` `Visual` `Search` `CurSearch` `Yank`) are the base colors; component groups (`TreeFolder`, `MdCode`, `AgentBusy`, `BoardSection` …) follow a base group by default. The list and the theme file format are in the top comment of `src/theme.rs` (in Korean)
- **Themes:** built in are `terminal` (default; the terminal's 16 ANSI colors, so it follows the terminal theme. The groups that follow Claude Code for the progress line, the turn-end line and your messages, `AgentVerb` `AgentDetail` `TurnEnd` `UserPrompt` `UserPromptMark` `UserPromptBg`, use Claude Code's dark-theme 256 colors 174·246·246·231·246·237, so on a light terminal choose `catppuccin-latte`), `catppuccin-mocha` and `catppuccin-latte` (24-bit color; they paint the whole screen with the `Normal` background). Theme files (TOML) are read from `~/.config/porchr/themes/*.toml` (next to the config file, read only) and from `themes/*.toml` in plugin folders. With the same name, user beats plugin beats built-in. Example: `themes/catppuccin-mocha.toml`
- **Choosing:** `[ui] theme` > the plugin's `porchr.opt.theme` > `terminal`. The `theme.pick` action (porchr-nvim `<leader>uC`) switches the whole screen to the theme under the cursor (preview); Enter chooses, Esc reverts. The choice lasts until this porchr-ui closes (porchr doesn't write to `~/.config`)
- **Transparent:** with `[ui] transparent = true` (default false) the theme's background (`Normal`'s bg) isn't painted (the same idea as catppuccin.nvim `transparent_background`). Other backgrounds (floating windows, the selected line, search highlights, your message lines `UserPromptBg`) stay. **The window opacity is the terminal's** (Ghostty `background-opacity`): a terminal doesn't make painted cells transparent, so a theme that paints its background (catppuccin) hides it; this setting leaves those cells unpainted. The `terminal` theme never paints it. Another way: Ghostty `background-opacity-cells = true` (it also applies to nvim and other programs)
- **Icons:** `[ui] icons = "plain"` (default, glyphs every font has) `| "nerd"` (Nerd Font glyphs: session state, tree folders, tool state and kind, block markers, agent line) > `porchr.opt.icons`. The terminal decides the font. The spinning icon (turn progress on the agent line, running sessions in the tree and pickers) is the same `· ✢ ✳ ✶ ✻ ✽` animation as Claude Code in both sets (120 ms), redrawn on the next frame while visible. Code: `src/icons.rs`

### Text language

- With `lang = "ko"` at the top of the config file the text is Korean; without it, English. The shell locale is not used ([ADR-0028], [ADR-0032]). porchr-ui reads it once at launch (restart it after a change). It covers `--help`, screen text, notifications, the first-run window and terminal notifications. What the agent produced (the conversation, Claude Code's warning text) stays as it is
- Translations are in `locales/<module>.yml` (one key holds `en` and `ko`). Plugins choose their own text with `porchr.lang()` (`"en"` | `"ko"`)

## Terminals

### In tmux

porchr-ui doesn't change your tmux config. With tmux's defaults (checked with tmux 3.5a and no config), Hangul, Esc (escape-time 10 ms), Alt+Enter·Ctrl+J for a new line, bell notifications (`[ui] notify = "bell"`, the default) and resizing work as they are. For the rest, add the lines below to your tmux config (the last scene of `tests/ui_tmux.sh` pins the default behavior).

- **Shift+Enter, and Ctrl keys with the Korean input source on (Ctrl+ㅜ = Ctrl+N etc.):**
  ```
  set -s extended-keys on
  set -as terminal-features ',xterm*:extkeys'
  ```
  Without these two lines (the default is `extended-keys off`), tmux sends Shift+Enter as plain Enter, so **the text is sent**, and sends Ctrl+ㅜ with the Korean input source on as `ㅜ` without Ctrl, so it is typed as a letter. Then use Alt+Enter·Ctrl+J for a new line, and type Ctrl keys with the English input source, or use ↓·↑ in the answer pane and lists
- **`[ui] notify = "osc9"`·`"osc777"`, and copying (OSC 52) when connected over SSH:** these have to pass through tmux, so `set -g allow-passthrough on` is needed (the default is off and they vanish silently). Copying on the same computer uses `pbcopy`, so tmux doesn't matter
- **If Esc is slow:** before tmux 3.5 the default escape-time is 500 ms. `set -s escape-time 10`
- **Ctrl+h/j/k/l window movement:** with a vim-tmux-navigator style config, add `porchr-ui` to the `is_vim` regex so Ctrl+h/j/k/l reach porchr-ui
- **Ctrl+i:** inside tmux porchr-ui asks for modifyOtherKeys 1 (see "Keyboard extensions"), and Ctrl+i arrives as Tab (`\t`). So porchr-nvim's `Ctrl+i` (jump forward) becomes Tab (accept ghost text). To tell them apart inside tmux too, send Ctrl+i in the kitty form to porchr-ui panes only (tmux tells Ctrl+i from Tab only with `extended-keys on`):
  ```
  bind -n C-i if -F '#{==:#{pane_current_command},porchr-ui}' 'send-keys -H 1b 5b 31 30 35 3b 35 75' 'send-keys C-i'
  ```
  Other panes get what tmux sends for their app. It goes by the pane's command name, so it doesn't apply to porchr-ui over SSH (named `ssh`) or while `$EDITOR` runs from porchr-ui

### Keyboard extensions

- If the terminal supports the kitty keyboard protocol, porchr-ui uses it; otherwise (inside tmux, terminals without kitty) it asks for xterm modifyOtherKeys 1. It turns them off on exit, before `$EDITOR` and on a panic
- tmux with `extended-keys on` then sends Ctrl+letter (n [ h …), Alt+key, Tab and Esc as before, and the other modified keys (Ctrl+ㅜ with the Korean input source on, Shift+Enter, Ctrl+Enter, Ctrl+Tab, Ctrl+digit·symbol, Shift+Tab) as `CSI 27;modifier;code~`. So they become the same keys as outside tmux (kitty). Only Shift+Space and Shift+BS are still turned into Space and BS (Space is the leader)
- The original crossterm drops that form, so porchr-ui uses a patched copy (`vendor/crossterm/PORCHR.md`)
- **Hangul jamo typed with Ctrl become the English key at the same place on the Dubeolsik layout**, before any key handling (Ctrl+ㅜ → Ctrl+n, Ctrl+ㅃ → Ctrl+Shift+q). Jamo without Ctrl stay text (a bare `ㅜ` in the answer pane is not an answer). But with `porchr.opt.hangul_keys = true` (default false; porchr-nvim turns it on), the keymaps of modes that don't take text read jamo without Ctrl as the English key at the same place too (`ㅇㅇ` = `dd`). Code: `src/termkeys.rs`
- **Shift letters (`A` `I` `V` …) with the Korean input source on can't be told apart:** the terminal drops Shift and sends only the jamo. To use NORMAL and the answer pane in English, switch the macOS input source with the plugin API `porchr.on_ui` (called when the mode or focus changes). porchr doesn't switch input sources; an example with macism is in the [porchr-nvim README](https://github.com/porchr/porchr-nvim), "CJK input methods"

### Decomposed (NFD) Hangul

- Hangul decomposed into jamo, like file names Finder creates, is composed into syllables only when drawn, because tmux 3.5a counts decomposed medial and final jamo as one column each and pushes the following characters (the width is the same 2 columns). The input box text, sent text, copies and records keep the original text; old Hangul with no composed form is drawn as it is (`view::compose_hangul`)

### Key log

- With `PORCHR_UI_KEYLOG=<file>`, porchr-ui appends each terminal event it receives, with the focus at that moment, as one line to that file (the first line has `enhanced`, `keys` (kitty·modifyOtherKeys1), `TERM` and `TMUX`). Use it to see in what shape keys arrive through the terminal, the input method and tmux. It records the keys before the jamo conversion. What you type is written as it is, so turn it on only for diagnosis. Code: `src/keylog.rs`

## Plugins

porchr-ui embeds Lua 5.4. Plugins use only porchr-ui's API and don't connect to the core directly. porchr-ui has the actions; plugins bind keys to them ([ADR-0016]).

### How plugins are found

1. `--no-plugins`: none (built-in keymap only)
2. `[ui] plugins = [...]` in the config file: that list. An entry is an installed plugin's name or a path (a plugin folder or a `.lua` file). `[ui] plugins = []` means the built-in keymap only
3. Without that key (also without a config file): the installed default plugin `porchr-nvim`, if it is installed. Not when `--plugin` is given
4. `--plugin <folder|.lua>` is added after that
5. `init.lua` next to the config file (below) is always read last

- Installed plugins are looked up by name in `~/.local/share/porchr/plugins/<name>` (the install script, `PORCHR_DATA_DIR`), then in `../share/porchr/plugins/<name>` next to the executable (where Homebrew installs it with porchr-ui; both the called path and the resolved link). With the same name in both, the first readable one wins (if the first has an old API or a broken manifest, porchr-ui says so and uses the next one, [ADR-0029])
- Manifest `porchr-plugin.toml`: `name`, `version`, `api` (plugin API version), `entry` (start file, default `init.lua`). If `api` isn't 2, porchr-ui says so and skips that plugin. The same start file is read only once
- porchr-ui doesn't write to `~/.config`, which is why the default plugin turns on without any config

### User init.lua

- If there is an `init.lua` next to the config file (default `~/.config/porchr/init.lua`), porchr-ui always reads it after the plugins ([ADR-0027]), so you don't have to write out `[ui] plugins` just to change one key. It isn't read with `--no-plugins`. If it is broken, porchr-ui says so and runs without just that file. porchr doesn't create this file
- Example: `porchr.keymap.set("normal", "Q", "agent.cancel", "Stop turn")`

### Plugin API

- The current API is plugin API 2, described in the top comment of `src/plugin.rs` (in Korean). It may change until it is declared stable
- Main parts: options `porchr.opt.*` (`leader`, `builtin_keys`, `hangul_keys`, `timeoutlen`, `hintline`, `clipboard`, `tree_width`, `tree_open`, `tree_scope`, `board_width`, `board_open`, `transcript_padding_top`, `hide_tools`, …), modes `porchr.mode.define`·`porchr.mode.set`, keymaps `porchr.keymap.set(mode, keys, target, opts)` (target is an action name, `"mode.<name>"` or a Lua function; `opts.win` makes a window-only keymap, `opts.hidden` hides it from which-key and window help), `porchr.keymap.group`, `porchr.agentline`, `porchr.on(kind, fn)` (core events as they are), `porchr.on_ui("mode" | "focus", fn)`, `porchr.action`, `porchr.notify`, `porchr.state`, `porchr.sessions`, `porchr.board`, `porchr.commands`, `porchr.lang`
- `porchr.opt.builtin_keys = false` turns off the built-in global keys (Ctrl+Q etc., Tab) and the default keys of the conversation pane, session tree and context board; the input box text editing keys stay. Keys a plugin doesn't bind fall through to the built-in keymap (with `builtin_keys = false`, only to those input box editing keys)
- **which-key window:** press the first key of a multi-key binding (such as Space) and after `timeoutlen` (default 300 ms) the next keys and their descriptions appear at the bottom right. Group names come from `porchr.keymap.group`; Esc cancels, BS goes back one key. **Keymap list** (`keymap.list`): mode, key and description, filtered by typing. Key hints in the UI ("Ctrl+X stop") are looked up in the current keymap. Keys bound under the leader are written like LazyVim's docs (`<leader>ac`), and the keymap list title says what the leader is (`<leader> = Space`, `porchr.opt.leader`)
- **Counts** (`3j`, `2}`, `5G`): the key handler counts them in modes that don't take text
- **Action names:** `Action::name` in `src/keymap.rs`; the top comment of `src/plugin.rs` lists them by feature (in Korean)

## Building from source

porchr-ui talks to the core over JSON-RPC with the core's crates `porchr-proto` and `porchr-client` ([ADR-0012]). They are path dependencies (`../porchr/crates/porchr-proto`, `../porchr/crates/porchr-client`), so clone porchr next to porchr-ui. The tests also read the default plugin from `../porchr-nvim`. Rust 1.85 or later.

```sh
git clone https://github.com/porchr/porchr
git clone https://github.com/porchr/porchr-ui
git clone https://github.com/porchr/porchr-nvim
cd porchr-ui
cargo build && cargo test
```

### Tests

- `cargo test`: unit tests. They pin the text language to Korean; English is covered by the English scenes of the screen test. They also check that every key in `locales/` has both languages. The temporary folders the tests use (`$TMPDIR/porchr-<name>-<pid>-<n>`) are deleted when a test passes and kept when it fails
- `bash tests/ui_tmux.sh`: screen test. It runs porchr-ui inside a separate tmux server (`-L`, no config file) with a fake claude (no usage), using the core binary from `../porchr` (run `cargo build` there first) and porchr-nvim from `../porchr-nvim`. It doesn't touch your tmux server or clipboard. When everything passes it deletes its temporary folder (`$TMPDIR/porchr-uitest.*`); on a failure it keeps it (the path is printed first). A test core and tmux servers left by an earlier run that was cut off (SIGKILL) are stopped first by the next run (`tests/test_tmp.sh` in the core repository)
- **nvim parity:** `tests/vim/cases.txt` (keys and text) and `tests/vim/screen.txt` (screen scrolling, window height 10) are fed to the input box with porchr-nvim's keymap and compared with what `nvim --headless --clean` does with them (`tests/vim/nvim.jsonl`, `tests/vim/screen.jsonl`). `cargo test` reads those files without nvim. After changing the cases, regenerate them with `sh tests/vim_expect.sh` and commit them too. Code: `src/vim_parity.rs`
- `bash tests/make_event_fixtures.sh`: regenerates the recorded events the tests use (`fixtures/events/*.jsonl`) with the fake claude (build `../porchr` first)

## What it doesn't do

- Own agent processes: the core does, so closing porchr-ui doesn't stop agents
- Call LLM APIs or handle login tokens
- Edit what the agent CLI outputs (it changes only how it is shown)
- Write to `~/.config`, or change your tmux or terminal config
- Switch input sources, or create folders

## Not yet (planned after 0.1.0)

- Agents other than Claude Code (Codex, Grok, …)
- native-mode sessions: an agent's own TUI shown in a terminal widget
- Agent faces: animals (cat, dog, bird) showing the agent's state with kitty graphics animation
- Terminal panes for TUIs such as lazygit
- A panel API for plugins (the session tree and the context board are built into porchr-ui for now)
- Plugin registration, install commands and a marketplace
- Syntax highlighting in code blocks

## Credits

- [Toad](https://github.com/batrachianai/toad) (AGPL-3.0): its block-list structure and streaming Markdown approach were used as design references only. No code is taken from it
- [Neovim](https://neovim.io): the vim actions follow its behavior and are tested against it. Block visual (`src/block.rs`) is translated from its `ops.c` and the character class table in `src/edit.rs` is taken from its `mbyte.c`, under the Vim license: see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)
- Built with [ratatui](https://ratatui.rs), [crossterm](https://github.com/crossterm-rs/crossterm) (0.28.1 vendored with one patch, `vendor/crossterm/PORCHR.md`, MIT), [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark) and [mlua](https://github.com/mlua-rs/mlua) (Lua 5.4)
- Key behavior follows [blink.cmp](https://github.com/Saghen/blink.cmp) (completion), [which-key.nvim](https://github.com/folke/which-key.nvim), [neo-tree.nvim](https://github.com/nvim-neo-tree/neo-tree.nvim) (tree) and [vim-tmux-navigator](https://github.com/christoomey/vim-tmux-navigator) (window movement)
- TUI UX principles: lazygit [VISION.md](https://github.com/jesseduffield/lazygit/blob/master/VISION.md), [clig.dev](https://clig.dev)

## License

Apache-2.0. See [LICENSE](LICENSE). Code taken from Neovim·Vim and crossterm: [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

[PHILOSOPHY]: https://github.com/porchr/porchr/blob/main/PHILOSOPHY.md
[config]: https://github.com/porchr/porchr/blob/main/docs/config.md
[ADR-0009]: https://github.com/porchr/porchr/blob/main/docs/adr/0009-permission-mode-option.md
[ADR-0012]: https://github.com/porchr/porchr/blob/main/docs/adr/0012-core-ui-protocol.md
[ADR-0014]: https://github.com/porchr/porchr/blob/main/docs/adr/0014-normalized-events-acp.md
[ADR-0016]: https://github.com/porchr/porchr/blob/main/docs/adr/0016-ui-plugin-boundary.md
[ADR-0023]: https://github.com/porchr/porchr/blob/main/docs/adr/0023-agent-io-as-is.md
[ADR-0024]: https://github.com/porchr/porchr/blob/main/docs/adr/0024-first-run-permission-mode.md
[ADR-0027]: https://github.com/porchr/porchr/blob/main/docs/adr/0027-user-lua-and-options.md
[ADR-0028]: https://github.com/porchr/porchr/blob/main/docs/adr/0028-i18n.md
[ADR-0029]: https://github.com/porchr/porchr/blob/main/docs/adr/0029-install-and-release.md
[ADR-0032]: https://github.com/porchr/porchr/blob/main/docs/adr/0032-i18n-no-locale.md
[ADR-0033]: https://github.com/porchr/porchr/blob/main/docs/adr/0033-clear-new-session.md
[ADR-0035]: https://github.com/porchr/porchr/blob/main/docs/adr/0035-session-orchestration.md
[ADR-0036]: https://github.com/porchr/porchr/blob/main/docs/adr/0036-flow-handoff.md
[ADR-0037]: https://github.com/porchr/porchr/blob/main/docs/adr/0037-usage-limit-auto-continue.md
[ADR-0038]: https://github.com/porchr/porchr/blob/main/docs/adr/0038-agent-session-adopt-fork.md
