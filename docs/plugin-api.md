# porchr-ui plugin API 3

English · [한국어](plugin-api.ko.md)

porchr-ui is the drawing engine of porchr. The screens (layout, session tree, status lines, answer pane, confirm and notification windows, pickers, which-key window, completion menu, search line, theme) are Lua plugins, and the keys come from one keymap plugin. This page is the reference for people who write those plugins.

**The API may change until it is declared stable.** porchr-ui loads only plugins whose manifest says `api = 3`. A stability promise, plugin registration and install commands come later.

The default plugins are good examples: the screen bundle [porchr-code](https://github.com/porchr/porchr-code) (every screen above, and the normal keymap `porchr-code.keymap`) and [porchr-nvim](https://github.com/porchr/porchr-nvim) (the nvim keymap).

## Contents

1. [Basics](#basics)
2. [Plugins and loading](#plugins-and-loading)
3. [Options `porchr.opt`](#options-porchropt)
4. [Modes `porchr.mode`](#modes-porchrmode)
5. [Keymaps `porchr.keymap`](#keymaps-porchrkeymap)
6. [Actions `porchr.action`](#actions-porchraction)
7. [Buffers, lines and chunks](#buffers-lines-and-chunks)
8. [Windows `porchr.win`](#windows-porchrwin)
9. [Layout `porchr.layout`](#layout-porchrlayout)
10. [Highlight groups, themes, icon sets](#highlight-groups-themes-icon-sets)
11. [Mouse](#mouse)
12. [Timers and jobs](#timers-and-jobs)
13. [Images and sounds](#images-and-sounds)
14. [Events `porchr.on`, `porchr.on_ui`](#events-porchron-porchron_ui)
15. [Reading](#reading)
16. [Claims and what porchr-ui guards](#claims-and-what-porchr-ui-guards)
17. [Conversation decoration hooks](#conversation-decoration-hooks)
18. [Pickers `porchr.ui`](#pickers-porchrui)
19. [Reloading `porchr.reload()`](#reloading-porchrreload)
20. [Utilities](#utilities)

## Basics

- Everything is in the global table `porchr`. Plugins use only this API; they don't connect to the core.
- **Lua runs on events, keys, timers and jobs, not on every frame.** porchr-ui draws. The only Lua called while drawing is the decoration hooks (section 17), and their results are cached.
- **Most functions queue work.** Actions, focus changes, notifications and answers are done after the calling Lua function returns. Buffers and windows (`porchr.buf`, `porchr.win`) change at once, so you can read back what you just wrote.
- **Reading functions return a snapshot** made before porchr-ui called your function (`porchr.state()`, `porchr.sessions()` …). Don't change those tables. Large ones are rebuilt only when they change, so the same table may come back.
- Table fields are Lua-style `snake_case`. A JSON `null` is `nil`.
- Rows and columns are 0-based unless a field says otherwise (`porchr.completion()` uses 1-based rows; flow step `index` starts at 1).
- A window is named by its name (`"tree"`) or by the number `porchr.win.open` returned. The engine's own windows are `"input"` (input box) and `"transcript"` (conversation pane). The layout's conversation slot is the buffer area, which the engine splits into windows ([Window splits and the buffer list](#window-splits-and-the-buffer-list)): the window showing a session's conversation is `"transcript"`, a window showing a canvas is `"canvas.<n>"`. `"permission"` (answer pane), `"confirm"`, `"setup"`, `"tree"`, `"header"`, `"progress"`, `"tasks"`, `"footer"` are names porchr-ui knows but a plugin's Lua window fills.
- Text porchr-ui shows in its own language follows the `lang` setting. Plugins pick their own text with `porchr.lang()`.

### Changes from API 2

porchr-ui loads only plugins whose manifest says `api = 3` (it never loads 2 and 3 together). What moved or went away:

- The screens moved into plugins: the session tree, status lines, answer pane, confirm and notification windows, pickers, which-key window, completion menu and search line are drawn by the screen bundle (porchr-code). porchr-ui keeps the data, the actions and the guards (section 16).
- Gone: `porchr.agentline` (a Lua function called every frame for the progress line: the progress line is now a plugin window drawn from `porchr.status()` and `on_ui("status")`) and `porchr.statusline`.
- Options that moved to porchr-code's plugins (same names, defaults and meaning): `tree_width`, `tree_open`, `tree_scope` (tree), `hintline` (statusline).
- `side.toggle` is `tree.toggle`. The `tree_open` / `tree_selected` fields of `porchr.state()` are gone: use `porchr.win.get("tree")`.
- Themes and the `nerd` icon set are not built in: they come from plugin folders (`themes/*.toml`, `porchr.icons.set`).

### Removed in API 3 with the context board

The core has no context board any more (agents write canvases instead: files under `.porchr/canvas/`). Gone without a replacement: `porchr.board()`, `porchr.board_sections()`, `porchr.fetch("board")`, `on_ui("board")`, the `board_count`·`board_error` fields of `porchr.state()`, the engine actions `board.item.*`·`board.section.*`·`board.copy`, the window name `"board"` and the screen plugin action names `board.*` (porchr-ui's built-in Ctrl+P), the confirm kinds `"board_item"`·`"board_section"`, the search result kind `board` and field `board_item_id`, the `board` field of the `tool_summary` hook, the highlight group `BoardTool`. `porchr.transcript.jump`·`peek`·`current_block` stay.

## Plugins and loading

### Manifest `porchr-plugin.toml`

A plugin is a folder with `porchr-plugin.toml`, or a single `.lua` file.

| Field | Meaning |
|---|---|
| `name` | Plugin name. Inside a screen bundle the plugin is called `<bundle>.<folder>` (`porchr-code.tree`) |
| `version` | Shown in notices |
| `api` | Plugin API version. Must be `3`, otherwise porchr-ui skips the plugin with a notice |
| `entry` | Start file inside the folder (default `init.lua`). An absolute path or `..` is refused |
| `kind` | `"keymap"` (a keymap plugin) · `"screen"` · `"theme"`, or no `kind`. Any other value is refused |
| `style` | Only for `kind = "keymap"`: the control style name, like `"nvim"` or `"normal"`. Plugins read it with `porchr.style()` |
| `description` | A line, or `{ en = "…", ko = "…" }`. Shown when the first-run window asks which keymap plugin to use |

Unknown fields are ignored. porchr-code's screen plugins write `styles = ["nvim", "normal"]` (the control styles they have default keys for); that field is for people reading the manifest, and porchr-ui doesn't read it (a screen plugin picks its keys at load time with `porchr.style()`). A plugin folder's `lua/` is put in front of `package.path`, so `require("porchr_code.tree")` loads `lua/porchr_code/tree.lua` or `lua/porchr_code/tree/init.lua`. Themes are read from a plugin folder's `themes/*.toml`.

### Screen bundle `porchr-bundle.toml`

A screen bundle is a folder with `porchr-bundle.toml` at its top and plugin folders inside: `name`, `version`, `api` (must be `3`, otherwise porchr-ui skips the whole bundle with a notice), `plugins` (folders to load, in this order), `keymaps` (keymap plugin folders in the bundle; loaded only when chosen). The default bundle is porchr-code.

### Which plugins load

1. `--no-plugins`: none. No screen bundle and no `init.lua` either: the minimal look without colors and the built-in keymap.
2. `[ui] plugins = [...]` in the config file: that list. An entry is an installed plugin's name, a bundle keymap (`porchr-code.keymap`) or a path (a plugin folder or a `.lua` file).
3. Without that key: the installed `porchr-nvim`, unless `--plugin` is given.
4. `--plugin <folder|file.lua>` is added after that (may be repeated).
5. **One keymap plugin only.** With two, the later one loads and the earlier one is skipped with a notice. `--no-keymap` loads none (the built-in keymap); the screen bundle, other plugins and `init.lua` still load. Which keymap plugin: if `--plugin` or `[ui] plugins` is given, the keymap plugin in it (none there: the built-in keymap) > the one picked in the first-run window (kept by the core in the state folder) > `porchr-nvim`. A picked plugin that isn't installed, or is turned off with `[ui] disable`, gives a notice and the default.
6. **The screen bundle** is found separately: `--screen <folder>` > `PORCHR_SCREEN_DIR` > `porchr-code` in the install places. `--plugin` and `[ui] plugins` don't turn it off. `[ui] disable = ["porchr-code.theme"]` turns off one plugin of the bundle, `["porchr-code"]` the whole bundle.
7. **The user file** `init.lua` next to the config file (default `~/.config/porchr/init.lua`). Always last; not with `--no-plugins`. porchr doesn't create it.

Load order: keymap plugin → screen bundle (its `plugins` order) → other chosen plugins → user `init.lua`. Later plugins win where two set the same thing (a key, an option, the layout function, a highlight group, a decoration hook, `porchr.ui.select`; a highlight group set with `{ default = true }` never overrides one already set), so the user `init.lua` wins over the default plugins.

Install places, first one first: `~/.local/share/porchr/plugins/<name>` (the install script; `PORCHR_DATA_DIR` moves it), then `<prefix>/share/porchr/plugins/<name>` next to the executable (Homebrew). If the first copy can't be read (old API, broken manifest), porchr-ui says so and uses the next one.

### Errors

- All plugins share one Lua state. **If a plugin raises an error while loading, porchr-ui undoes only what that plugin registered** (keymaps and keys it replaced, modes, groups, event handlers, actions, `porchr.opt` changes, windows, buffers, the layout function, highlight groups, icon sets, decoration hooks, timers, jobs), shows a notice with the first error line (`folder/file:line`), and loads the next plugin. If the user `init.lua` fails, only it is dropped.
- An error in a handler, a key function or a callback later shows a notification; the UI keeps running.
- With no keymap plugin loaded, porchr-ui runs its built-in keymap (modeless, minimal).

### While loading

While a plugin file runs there is no screen yet:

- `porchr.mode.set` picks the first mode (the last call wins; without one, the first defined mode).
- Focus changes (`enter = true`, `porchr.win.focus`), `porchr.win.hide("input", …)`, `porchr.fetch` and actions that have a callback are done at start, after all plugins loaded.
- Other actions and notifications queued while loading are dropped.
- `porchr.theme.list()` is empty until all plugins have loaded.

## Options `porchr.opt`

`porchr.opt` is a plain table that every plugin shares. **porchr-ui reads its own fields once, after all plugins have loaded.** Changing them later has no effect (except through `porchr.reload()`). Options are set only in Lua (a plugin or the user `init.lua`): the config file has no fields for them (`[ui] theme` and `[ui] icons` are its own keys, which win over `theme` and `icons` below). Screen plugins keep their own options in the same table (porchr-code: `tree_width`, `tree_open`, `tree_scope`, `hintline`, `header_buttons`, `input_title` …; see its guide).

| Option | Default | Meaning |
|---|---|---|
| `leader` | `" "` | The key `<leader>` stands for |
| `timeoutlen` | `300` | ms after a leading key before the which-key window data appears (`porchr.keys.pending()`) |
| `builtin_keys` | `true` | `false` turns off the built-in global keys (Ctrl+Q …, Tab) and the conversation pane's default keys. Input box text keys (Enter, BS, arrows, Ctrl+W/A/E, Alt+Enter) stay |
| `hangul_keys` | `false` | Read Hangul jamo as the English key at the same place on the Dubeolsik layout: in modes that don't take text, and in modes that do when the focus is outside the input box or a multi-key mapping waits for its next key |
| `mouse` | `true` | Take mouse events (section 11) |
| `mousescroll` | `3` | Lines one wheel notch scrolls (0–100, 0 = the wheel doesn't scroll) |
| `tmux_pane_is_vim` | `false` | Inside tmux, porchr-ui marks its pane with `@pane-is-vim` (0 when it quits and while the screen is handed to `$EDITOR`; the smart-splits.nvim convention). A keymap plugin that uses Ctrl+h/j/k/l for window movement turns it on (porchr-nvim). The user's tmux config checks the mark to pass those keys to the pane (guide "In tmux") |
| `mouselinks` | `true` | Clicking a link cell (a link in the conversation pane, a chunk's `link`) opens it in porchr-ui (chapter 11). Separate from `[ui] hyperlinks` (OSC 8) |
| `clipboard` | `""` | `"unnamedplus"`: `y` `d` `c` `x` also go to the system clipboard and `p` takes from it |
| `autoindent` | `false` | New lines follow the indent above, like nvim `autoindent` and `smarttab` |
| `shiftwidth` | `2` | Indent width for `>` `<`, `edit.indent`, smarttab BS (1–16, always spaces) |
| `normal_after_submit` | `false` | After sending from a mode that takes text and the core accepts it, go to the first mode that takes no text and isn't visual |
| `transcript_padding_top` | `1` | Blank lines above the conversation pane in the built-in layout (0–3) |
| `scrollbar` | `true` | While the conversation or a canvas is being scrolled, draw a thin scrollbar over the rightmost text column of that window; it goes away one second after the last scroll. The text keeps its width. `false` turns it off |
| `hide_work` | `false` | Start with Work hidden (`transcript.toggle_work`). Read once, at the first start |
| `buffer_follow` | `"replace"` | A new session continued by `/clear` or a flow handoff takes the old session's place in the buffer list. `"append"` keeps the old session and puts the new one at the end ([Window splits and the buffer list](#window-splits-and-the-buffer-list)) |
| `buffer_subs` | `false` | `true` puts a sub session an agent starts at the end of the buffer list of a tab whose list has its parent (not shown). `false`: it joins when you look at it |
| `canvas_open` | `"notify"` | When the agent writes a canvas in a session the current tab shows (the core's `canvas.written`): `"notify"` only tells you, with the key of `canvas.open_last`; `"split"` splits the current window toward `canvas_split` (while the window porchr split this way is still in the tab and shows the canvas porchr put there, the next canvas goes into that window instead of another split; windows you opened yourself, or opened something else in, are left alone); `"window"` shows it in the current window; `"tab"` puts it in a new tab at the end and tells you (the tab doesn't change). A canvas already shown in the current tab is only reread. The focus doesn't move ([Window splits and the buffer list](#window-splits-and-the-buffer-list)) |
| `canvas_split` | `"right"` | Where `canvas_open = "split"` and `canvas.open_last` (from a conversation window) put the canvas: `"right"`, `"left"`, `"below"`, `"above"` |
| `ignorecase`, `smartcase` | `false` | Search, like nvim |
| `hlsearch`, `incsearch`, `wrapscan` | `true` | Search, like nvim |
| `completion` | `{ ghost = true, auto_show = false, min_length = 2, docs = true }` | Ghost text for the first word candidate, open the word menu while typing, minimum length (1–10), slash command docs window |
| `theme` | none | The plugin's default theme. `[ui] theme` in the config file wins |
| `icons` | `"plain"` | The plugin's default icon set. `[ui] icons` wins |

**Your plugin's own options.** A plugin outside the screen bundle keeps its options in one table named after it, `porchr.opt.<plugin name>` (for example `porchr.opt.mytheme = { … }`), so names don't clash.

- Let users replace each asset (an image, a sound) on its own, not only a whole folder: for example `porchr.opt.mytheme = { images = { background = "~/x.png" } }`. Fall back to your own asset, with a notice, when the file is missing.
- Read the options after the user's `init.lua`. It loads after all plugins, and there is no event for that yet, so read them at the first `porchr.on_ui("resize")` (it comes before the first frame).
- Where the config file has a key for the same thing, it wins: `[ui] theme` over `porchr.opt.theme`, `[ui] icons` over `porchr.opt.icons`, `[ui.background]` over `porchr.image.background`.

## Modes `porchr.mode`

### `porchr.mode.define(name, opts?)`

Defines a mode or replaces one with the same name. `opts`:

| Field | Meaning |
|---|---|
| `label` | Name shown for the mode (default: `name` in upper case). `""` means the mode has no shown name (`state().mode_label` is nil) |
| `input` | `true`: keys that aren't bound type text into the input box. In modes without `input`, letters never go into the input box |
| `focus` | Window to focus when entering the mode, if it exists |
| `cursor` | `"bar"` · `"block"` · `"underline"` |
| `visual` | `"char"` · `"line"` · `"block"`: entering starts a selection in the current window (input box or conversation pane), leaving ends it. Not with `input` |
| `replace` | `true`: typed characters replace the character under the cursor and BS brings it back (nvim Replace). Needs `input` |

The name `operator` is reserved (see keymaps).

### `porchr.mode.set(name)`

Switches to a defined mode. An unknown name is an error. Going from a mode without text into a mode with text starts one INSERT (one undo step; on leaving, the cursor moves one left, as in vim).

## Keymaps `porchr.keymap`

### `porchr.keymap.set(mode, keys, target, opts?)`

- `mode`: a mode name or a list of names (`{ "normal", "visual" }`). The special mode `"operator"` is searched first while an operator waits for its motion (nvim omap): bind text objects there.
- `keys`: vim notation. `<leader>`, `<lt>` (`<`), `<C-x>`, `<A-x>` or `<M-x>`, `<S-x>`, and `<CR>` (`<Enter>`, `<Return>`), `<Esc>`, `<Space>`, `<Tab>`, `<BS>`, `<Up>` `<Down>` `<Left>` `<Right>`, `<Home>` `<End>`, `<PageUp>` `<PageDown>`, `<Del>`, `<Insert>`. A plain space is `<Space>`. There are no function keys.
- `target`: an action name (resolved when the key is pressed, so a keymap plugin can bind actions a later screen plugin registers; an unknown name gives a notice then), `"mode.<name>"`, or a Lua function. A function bound with `win` that returns `false` declines the key (it goes on as if unbound).
- `opts`: a description string, or a table:

| Field | Meaning |
|---|---|
| `desc` | Shown in the which-key window and the keymap list. Default: the registered action's `desc`, the engine action's label, or the mode label |
| `win` | Window-only keymap: matches only while that window has the focus, and is searched before the mode's keymap. If a window-only binding starts with the pressed keys, the other bindings aren't looked at. `win = "canvas"` matches every canvas window (`canvas.<n>`). `win = "completion"` is special: the key works only while the completion menu is open, in a mode that takes text, one key only (blink.cmp keymap); if the action has nothing to do (accept with no row chosen …), the key works as if unbound |
| `hidden` | Not in the which-key window and window help (`keymap.list({ win })`); still in the full keymap list |
| `when` | `function() … end`, called when the key is pressed. Unless it returns `true`, the binding counts as unbound and the key goes on to porchr-ui's default handling. It should only read (`porchr.state()`); actions and notifications queued inside are dropped, an error gives a notice and counts as false. If the target is an action name, hints and `lookup` still show this key for that action |

Binding the same mode, keys, window and menu flag again replaces the old binding.

### Other keymap functions

| Function | Returns |
|---|---|
| `porchr.keymap.group(prefix, name)` | Sets the group name the which-key window shows for a prefix (`porchr.keymap.group("<leader>q", "quit")`) |
| `porchr.keymap.lookup(action)` | The shown name of a key bound to that action (`"Enter"`, `"Space aa"`): the first plugin binding, else (with `builtin_keys` on) the built-in key, else nil. Keys bound only in the start screen window (`win = "start"`) are left out. Use it in hint text |
| `porchr.keymap.hints()` | List of `"keys desc"` strings bound in the current mode for the focused window (window-only keys first). nil when no plugin binds keys (built-in keymap) |
| `porchr.keymap.list()` | `{ leader, items = { {place, keys, desc}, … } }`: the keymap list porchr-ui builds (rows with the same key, description and window merge their modes; hidden keys last; built-in rows when no plugin binds keys). Keys with Hangul jamo (`ㅗ`, `<C-ㅜ>`, bound separately for the Korean input state) are left out here, in window help and in the bottom hints; they still work |
| `porchr.keymap.list({ win = name })` | `{ label, items = { {keys, desc}, … } }`: keys bound only for that window in the current mode, without hidden ones, in definition order. `label` is the window's shown name |
| `porchr.keymap.normalize(keys)` | The notation porchr-ui stores (`"<enter>"` → `"<CR>"`), to compare two spellings |

### How a key is handled

1. A confirm window, the first-run window and the search line take every key first (section 16). The answer pane's minimal picker takes keys while it is shown.
2. If the focused Lua window is `modal`, has a text line (`prompt`) or `keys_first`: that window's keymap (any mode, current mode first) → its text line (letters and Hangul as typed, BS, Del, Ctrl+W, Ctrl+U, ←→, Home, End, Ctrl+A, Ctrl+E; Alt/Shift+Enter or Ctrl+J for a new line when `multiline`; Enter calls `on_submit`; paste) → a `modal` window swallows the rest (an unbound Esc moves the focus back to the window before it, the window stays). A `keys_first` window doesn't swallow: unbound keys go on.
3. Otherwise: a character for a waiting char action (`m`, `f`, `r` …) → completion menu keys → counts (in modes without text) → the focused window's keymap → the mode's keymap → the built-in keymap. In modes without text, unbound arrows, Home, End move, Del is `x` and BS is `h`.

Counts (`3j`) are counted in modes that don't take text, unless the digit is bound. Actions that count use them; a Lua function gets it as `porchr.state().count`. Esc drops a count or a waiting operator. While a leading key waits, Esc cancels and BS goes back one key.

## Actions `porchr.action`

### `porchr.action(name, args?, callback?)`

Runs an action.

- If a plugin registered `name`, it is called right away with `ctx = { args }` (`ctx.count` is nil). `callback(true, return value)`, or `callback(false, error text)` on an error; without a callback the error is raised.
- Otherwise it is queued and runs after your function returns. `callback(ok, value)` is called after the work is done; `ok` means it was done. Most engine actions show a core refusal only as a notification. Actions marked "core answer" below call the callback with the core's answer (`ok = false` and the shown text when the core refuses).
- `args` is a table, only for the engine actions in the table below. A missing or wrongly shaped argument is a Lua error. An unknown name is a Lua error.
- A **screen plugin action name** (below) that no plugin registered is not an error: a notice like for a key, `callback(false, text)`.

### `porchr.action.register(name, fn, opts?)`

Registers an action. `fn(ctx)` gets `ctx = { count, args }`. `opts`: `desc` (shown in hints), `count` (default `true`; `false` keeps `ctx.count` nil). A later registration of the same name wins. Engine action names can't be registered (error), including the engine actions that take arguments (`canvas.open`, `session.switch`, … below), nor names starting with `mode.`. Keys, buttons and `porchr.action` look up registered actions first.

### Engine actions that take arguments

| Action | Arguments | Notes |
|---|---|---|
| `session.switch` | `id` | A session being deleted (`deleting`) is not opened: porchr-ui only shows a notice. The current window (the session window the focus was in last; without one, the current window) switches to it (other windows stay), and the focus moves there if it was in a canvas window (from the conversation pane, the input box or the tree, or with controls that have no character cursor, it goes to the input box). For the current session with no window showing it, the current window shows it |
| `session.new` | `cwd?`, `agent?`, `model?`, `effort?`, `permission_mode?` | New session in that folder (without args: the current session's folder). `agent` is a name from `porchr.agents()`, otherwise the default agent. `model`·`effort`·`permission_mode` become the values picked for that session (names the agent CLI takes; for the model, the `value` in `models` of `porchr.agents()`). Fields not given follow the settings |
| `agent.login` | `agent?` | Log in to that agent's CLI (otherwise the current session's agent) |
| `session.new_sub` | `parent`, `cwd?` | A sub under that main (a sub's id means its main); folder defaults to the main's |
| `session.delete` | `ids` (list) | Opens porchr-ui's confirm window. The callback comes after the answer: `ok` = deleting started, value `"all"` or `"main_only"`. The core deletes in the background: the sessions stay in `porchr.sessions()` with `deleting = true` until they are gone (porchr-ui shows one notice when all are done or some failed). If the current session is among them, porchr-ui moves to another session first. Not called if another confirm window replaced it or the session changed |
| `session.close_agent` | `id` | Closes only that session's agent process (core `session.close`, same as the CLI `porchr close`): the conversation stays, and the next message starts the agent again. During a turn (`running`·`awaiting_permission`, and an `unknown` state this version doesn't know) or with background tasks left (`background_task_count` > 0; closing ends them too) it opens porchr-ui's confirm window (`kind = "close_agent"`); an idle session is closed at once. An exited session (no process) or one being deleted only gets a notice. porchr-ui shows the result. A turn that ended because of the close has `closed = true` in `on_ui("sessions")`'s ended |
| `trash.restore` | `entry` | Puts a deleted session back in the session list (`entry` from `porchr.fetch("trash")`). The callback gets `{ session_id, promoted_from }` (`promoted_from`: its parent before, when it came back as a main because the parent is not in the list). Moving to the session is the plugin's job |
| `trash.empty` | `entry` or `all = true` | Deletes one trash item, or all of them, forever. It always opens porchr-ui's confirm window (`kind = "trash"`). The callback comes when it is done, with `{ removed, bytes, failed = { {entry, message} } }`; `ok = false` when cancelled or when something could not be deleted. For `all = true` porchr-ui reads the trash again first and deletes only the sessions the confirm window counted. Neither or both arguments: an error, nothing is deleted. porchr-ui shows the results of both actions |
| `session.fork` | `id` | |
| `session.order.move` | `id`, `with` | Swap the tree order of two sessions |
| `folder.order.move` | `cwd`, `with` | Swap two folders |
| `session.title.set` | `id`, `title?` | Rename; without `title`, back to the automatic name |
| `session.adopt_id` | `key`, `label?`, `agent?`, `fork?`, `cwd?` | Adopt an agent session (core answer `{status, session_id, agent_session_id, open}`, status `adopted`·`forked`·`taken`·`open_elsewhere`). Moving to the session is the plugin's job |
| `session.adopt_conflict` | `key`, `agent_session_id`, `label?`, `agent?`, `cwd?`, `open?` | porchr-ui's conflict confirm window (`y` again after closing · `f` fork · `n` cancel). The callback gets the answer of the retried adoption; `ok = false` when cancelled or another confirm window is open |
| `search.go` | `hit` | Go to a result of `porchr.fetch("search")` (switching session first if needed) |
| `flow.edit_report` | `flow_id`, `index` | Open that step's report file in `$EDITOR` |
| `flow.end` | `flow_id`, `reopen` (boolean, may be left out) | End the flow (the core's `flow.end`: its agents no longer hand off; the user still can, which reopens it), or reopen it with `reopen = true`. The changed flow comes back through `on_ui("flows")` |
| `input.set` | `text`, `images?` | Replace the input box text with that text (a message picked in the sent message search). With `images` (the `images` of a `prompt_history` item: `{ { name = "Image #N", uri, mime_type? }, … }`) it attaches those images again with the same numbers (an image is sent only when `text` has its placeholder `[Image #N]`. An unreadable file or a name not of the form `Image #N` is reported and only the placeholder stays). With `images` (an empty list too) the images attached to the input box are replaced by these as a whole (an empty list removes them; the same text with different images is a change of its own); without it the attached images stay and only the text changes. It does not send. One undo brings back the text before and its images (when browsing sent messages, it first returns to the draft). It turns the input box on and moves the focus to it (like text edited with `editor.open`) |
| `canvas.open` | `path`, `where?` | Open a canvas as a canvas buffer (`~/`, an absolute path, or relative to the current session's folder). Only a canvas opens: a `.md` file under `.porchr/canvas/` in the main folder of a session porchr knows (see [Window splits and the buffer list](#window-splits-and-the-buffer-list)); anything else is not read and the action returns an error (the callback gets `false` and the reason). `where`: `"auto"` (default: in the current window if it shows a canvas or the welcome, split to the right if it shows the conversation) · `"here"` · `"right"` · `"below"` · `"left"` · `"above"` · `"tab"` (in a new tab at the end; that tab has no session). A split or a new tab moves the focus to that canvas window |
| `buffer.select` | `index` | Show this tab's buffer number `index` (from 1) in the current window (`porchr.tabs()`) |
| `buffer.close` | `index?` | Take this tab's buffer number `index` (from 1) out of the list (a buffer line's close button). Sessions are not deleted; windows that showed it go back to their previous buffer, as with `buffer.close` without arguments, which takes the current window's buffer |
| `tab.new` | `session?` | A new tab (at the end) showing that session (session tree `t`, session picker `Ctrl+T`). Without `session`, the welcome (the same as `tab.new` without arguments). An unknown session is an error, a session being deleted only gives a notice |
| `tab.select` | `index` | Go to tab number `index` (from 1, the order of `porchr.tabs()`). No such tab: a notice only |
| `session.spec.set` | `id?`, `model?`, `effort?`, `permission_mode?` | Change the model, effort and permission mode of a session (default: the viewed session). Only the given fields change. Values are the names the agent CLI takes (the model is a `value` from `porchr.models()`). The core's answer `{ spec, delivery, reported, permission_mode, failed }`: `spec` is the changed `porchr.status().spec` shape (without `model_name`); `delivery` is when the model and effort reach the agent (`"now"` sent to the idle agent at once, `"turn_end"` when the running turn ends, before the next prompt, `"next_launch"` the agent is not running, so they go as launch arguments next time; nil when model and effort did not change); `reported` is what the agent reported when sent at once `{ model, effort, permission_mode }`; `permission_mode` is the changed permission mode; `failed` is set only when some of the given fields changed and others did not: the fields that did not `{ {field, error}, … }` (`field` is `model`·`effort`·`permission_mode`, `error` the agent CLI's text or porchr's), and porchr-ui shows one warning with the changed fields and their values and the unchanged ones with their reasons (the callback still gets `ok = true`; the header shows the actual values). It can name a field you didn't give: given only `model`, the core sends the spec's effort again with it, and if that is refused `failed` is `{ { field = "effort", … } }`. On a refusal (an effort the model does not take, a value the idle agent refused: that CLI's text, no answer from the agent, an agent or old core that cannot change it), porchr-ui shows an error and calls back with `ok = false` and that text. A refusal by the agent also stays as the spec line in the transcript. With `"turn_end"` the answer only says the core took it: the result sent at the turn end (a refusal too) shows up only as the spec line in the transcript |

Several of these also run without arguments as plain engine actions on the current session (`session.new`, `session.new_sub`, `session.delete`, `session.close_agent`, `session.fork`).

### Screen plugin action names

porchr-ui knows these names but doesn't implement them; a screen plugin registers them, and keymap plugins, `init.lua` and the built-in keymap bind them:

- `tree.*` (session tree)
- `keymap.list`, `keymap.window`, `notify.history`, `theme.pick`, `flow.view`, `session.info`, `usage.view`, `trash.view` (list windows)
- `session.pick`, `session.rename`, `search.sessions`, `session.new_folder`, `session.new_agent`, `session.adopt`, `search.history`, `session.spec`, `session.recent` (pickers; `session.new_agent` opens a new session with a picked agent, `search.history` is the sent message search, `session.spec` the model·effort·permission mode window, `session.recent` the recent sessions picker of the start screen: most recent activity first, the session used last on top)
- `image.view` (the prompt image gallery, below)
- `canvas.pick` (canvas picker: opens the chosen file with `canvas.open`), `buffer.pick` (this tab's buffer picker: `buffer.select`). porchr-code's two pickers and its session picker open the choice in a new tab with `Ctrl+T` (`canvas.open{ where = "tab" }`, `tab.new{ session }`)

porchr-ui itself calls two of them (and `tree.close` for window splits and `tree.show` for a restored tab, below): `search.sessions{ text? }` from the engine action `search.sessions_word` (the word under the cursor or the selection), and `image.view{ seq, session, index, images }` when you click an image line under a prompt in the conversation pane (`[Image #2] 8×4 png`, see "Conversation" below) or a prompt image box once without dragging (on release) or press `block.toggle` (Enter) on it. For `image.view` the Enter counts when the character cursor is on that image line; in a block-unit conversation pane without a character cursor (a keymap without modes), pick the prompt block that has images and press Enter (first image). Arguments: `seq`·`session` are the first seq of that prompt block and its session, `index` is the clicked image (from 1; 1 for a box), `images` lists all of that prompt's images as `{ name, uri, path, mime, width, height, missing }` (`path` is the path when the address is `file://`, `width`·`height` are pixels or nil when unknown, `missing` means the file was gone when received). Showing the images large is the plugin's job (the gallery window of porchr-code's `transcript`). Without a plugin that registers one of these, porchr-ui only says so, like other screen plugin actions; for `image.view` it shows that image's file path. Calls caused by your key or mouse run inside that input, so a window they open gets the focus.

### `porchr.slash.register(name, opts)`·`porchr.slash.list()`

Slash commands porchr handles itself. When the text submitted from the input box is `/name` (or one of its aliases), porchr-ui doesn't send it to the agent: it clears the input box and calls `opts.action` the way `porchr.action` does (a registered plugin action first, then an engine action that takes arguments, then a plain engine action, then a screen plugin action name; an unknown one is only reported). This happens during a turn too. The name must match exactly (`/models` is not `/model`). The slash menu shows these commands with `porchr = true` (porchr-ui's minimal menu ends their description with `(porchr)`) and hides an agent command whose name is the name or an alias of one of these; they show only at the start of the text, not in the middle. Commands not in the table go to the agent as before (an agent CLI that doesn't know one answers with its own text). The default screen bundle porchr-code registers the table (its guide lists it).

| `opts` | |
|---|---|
| `action` | The action to call (required) |
| `args` | A table always passed as the action's arguments |
| `arg` | The argument field that gets the text after the command (trimmed). With `arg` the action always gets a table, empty when nothing follows. Without `arg`, text after the command means it isn't handled: the whole text goes to the agent |
| `aliases` | Other names (without `/`) |
| `desc`, `hint` | The menu's description and argument hint (`[model]`) |

`name` and aliases may start with `/` (it is dropped) and can't be empty or contain spaces or `/` (a Lua error). A later registration of the same name wins. If a plugin fails while loading, its commands are removed and the ones it replaced come back. `porchr.slash.list()` returns `{ {name, aliases, action, args, arg, desc, hint}, … }` in registration order.

### Engine action names

The authoritative list is `Action::name` in `src/keymap.rs` and the `name()` functions in `src/edit.rs` and `src/complete.rs`. Editing actions work only in the input box (motions, text objects, `op.yank` and visual also in the conversation pane's read-only buffer).

- **Input box text** (modes that take text): `prompt.submit`, `input.newline`, `input.clear`, `input.backspace`, `input.delete_word`, `input.delete`, `input.left`, `input.right`, `input.home`, `input.end`, `input.up`, `input.down`, `input.history_prev`, `input.history_next` (previous and next sent message: messages sent in this session, then the other sessions in the same folder, newest first, 100 of them. The first step back asks the core for the list and keeps the draft and its cursor aside; stepping forward from the newest message brings the draft back. Edits to a recalled message stay in its slot until the draft comes back or the text is sent; the history itself does not change. A recalled message does not open the completion menu. Text that was never sent is not in the history), `input.paste_image` (attach the clipboard image; below)
- **Images in the input box:** pasting text that is only image file paths (PNG, JPEG, GIF, WebP; absolute, `~/`, `file://` or relative to the session folder; shell escapes `\ ` and quotes are undone, as when a file is dropped on the terminal; several paths are separated by spaces) attaches those files instead of pasting the text. `input.paste_image` attaches the clipboard image: on macOS `osascript` reads copied files first (file URLs on `NSPasteboard`: one image per file when several were copied in Finder; if any of them isn't an image, nothing is attached and a notice says why), then image data (`«class PNGf»`, e.g. a screenshot); on Linux `wl-paste` (Wayland) or `xclip`. It runs in the background and only reads the clipboard; over SSH it doesn't read. When the terminal has paste events (the kitty clipboard protocol, OSC 5522), Cmd+V attaches too: the engine learns which types the clipboard holds and reads them through the terminal. Text takes the same way as terminal paste text (the focused window's prompt line, its `on_paste` too); files copied in Finder are attached one per file when all of them are images; an image with no text (a screenshot) is attached to the input box (guide "Images in a prompt"). Each attached image puts the placeholder `[Image #N]` at the cursor (N from 1 in that input; it starts again after sending). Sending sends the text as typed (placeholders included) and, after it, the images whose placeholder is still in the text, in the order they first appear: deleting a placeholder drops its image, undoing brings it back. The bytes go as read (not resized or re-encoded), at most 32 MiB per image. A pasted path that can't be attached (unreadable, too large, not an image) is pasted as text with a notice
- **Windows and buffers** ([Window splits and the buffer list](#window-splits-and-the-buffer-list)): `buffer.next`, `buffer.prev` (the next and previous buffer of this tab's list in the current window), `buffer.other` (this window's previous buffer; one removed from the list goes back to its old place in the list, like nvim's `:e #`), `buffer.move_next`, `buffer.move_prev` (the current buffer's place in the list), `buffer.close` (remove from the list: the session is not deleted), `buffer.close_others`, `buffer.close_left`, `buffer.close_right`, `window.split` (below), `window.vsplit` (right), `window.close`, `window.only` (only the current window; also calls the screen plugin action `tree.close`), `window.next`, `window.prev`, `window.wider`, `window.narrower`, `window.taller`, `window.shorter` (the count is cells), `window.equal`, `window.maximize` (maximize ↔ restore), `open.file` (the file under the cursor as a canvas, where `canvas.open`'s `"auto"` puts it; nvim `gf`), `open.file_split` (in a split below; nvim `<C-w>f`), `open.file_tab` (in a new tab; nvim `<C-w>gf`)
- **Tabs** (the tabs of [Window splits and the buffer list](#window-splits-and-the-buffer-list)): `tab.new` (a new tab: the welcome, at the end), `tab.next` (the next tab, wrapping; with a count, that tab: vim `{count}gt`), `tab.prev` (the previous tab; with a count, that many back: `{count}gT`), `tab.first`, `tab.last`, `tab.close` (close the current tab: go to the tab on the right, or on the left if it was the last; with one tab, the welcome), `tab.only` (close all other tabs; no session is deleted)
- **Start screen** ([Start screen and Restore](#start-screen-and-restore)): `start.new` (start a new session in the launch folder and show it in the start screen's place, like `session.new`; elsewhere only a notice), `snapshot.restore` (restore the ui-snapshot read at startup, without asking: tabs, splits and their sizes, each window's buffer, buffer lists, the session tree, the current tab and window; without one, only a notice)
- **Windows:** `focus.next`, `focus.prev`, `focus.input`, `window.left`, `window.down`, `window.up`, `window.right` (by screen position: windows, the session tree, the input box; at an edge: tmux `select-pane`), `input.toggle`, `input.open`, `win.cursor_down`, `win.cursor_up`, `win.cursor_first`, `win.cursor_last`, `win.cursor_half_down`, `win.cursor_half_up` (the engine cursor of the focused Lua window, with counts)
- **Conversation pane:** `block.next`, `block.prev`, `block.first`, `block.last`, `block.page_up`, `block.page_down`, `block.toggle`, `block.full`, `block.close`, `block.open`, `block.close_all`, `block.toggle_all`, `block.open_every`, `block.close_every`, `block.next_fold`, `block.prev_fold`, `block.fold_start`, `block.fold_end`, `block.reveal`, `block.yank` (raw text of the block; on a folded Work line, the raw text of its blocks), `transcript.toggle_work` (turn hiding Work on·off), `turn.next`, `turn.prev`, `link.next`, `link.prev` (start of the next·previous link text: the text of a Markdown link, not the address shown after it, a link text in a table, a bare URL. Also in canvas windows. A count goes that many links or as far as there are) Work (guide "Work"): on a block that is already closed or can't fold, `block.close` folds the Work holding it; `block.close_all` folds the Work too; `block.close_every`·`block.open_every` fold and open every Work too. On a folded Work line, `block.toggle`·`block.open`·`block.full`·`block.toggle_all`·`block.reveal` open the Work
- **Answers:** `ask.focus`, `ask.leave` (back to the window before the answer pane), `permission.allow`, `permission.deny`
- **Sessions and agents:** `agent.cancel`, `session.new`, `session.new_sub`, `session.fork`, `session.delete`, `session.close_agent`, `session.yank`, `session.next_waiting`, `session.prev`, `session.next`, `session.other`, `tasks.jump`, `subs.jump`, `flow.handoff`, `permission_mode.next`, `usage.refresh`
- **App:** `core.reconnect`, `quit` (closes porchr-ui. It first asks the core what it does when this porchr-ui closes, the core setting `[core] on_ui_quit`: with `stop` it stops the core too, and if a turn or a background task is running it opens the confirm window `kind = "quit"` and closes only on yes, asking the core again first), `setup.permission`, `setup.keymap`, `editor.open` (edits the input box text in `$VISUAL`, then `$EDITOR`, then `nvim`, then `vi`; a 0 exit replaces the input box text, as one undo step, without sending), `agent.login` (the current session's agent CLI login: hands the screen to `porchr login --agent <agent>`, waits for Enter when it ends, then comes back; a non-zero exit is reported)
- **Search:** `search.forward`, `search.backward`, `search.next`, `search.prev`, `search.word_forward`, `search.word_backward`, `search.part_forward`, `search.part_backward`, `search.declaration`, `search.clear`, `search.sessions_word`
- **Marks and jumps:** `mark.set`, `mark.jump`, `mark.jump_line`, `mark.next`, `mark.prev`, `mark.next_line`, `mark.prev_line`, `jump.older`, `jump.newer`, `change.older`, `change.newer`
- **Info:** `info.char` (ga), `info.bytes` (g8), `info.position` (g Ctrl+g), `open.cursor` (gx)
- **Take one more character:** `motion.find_forward`, `motion.find_backward`, `motion.till_forward`, `motion.till_backward` (f F t T, also after an operator. Like flash.nvim (LazyVim) they search across lines to the end·start of the text and follow `ignorecase`·`smartcase`. While searching, the text in the search direction is dimmed and the visible matching characters get the label color; while that highlight stays, the same find key (`f`·`F` or `t`·`T`) goes on without asking for a character: lowercase in the first direction, uppercase the other way. Moving the cursor, changing the text or mode some other way, or Esc turns the highlight off), `edit.replace_char` (r), `edit.insert_literal` (INSERT Ctrl+v), `edit.insert_register` (INSERT Ctrl+r: `"`, `+`, `*`), `mark.set`, `mark.jump`, `mark.jump_line`
- **flash jump:** `flash.jump` (flash.nvim's `s`, in the input box, the conversation pane and canvas windows): every visible match of the typed text (smartcase) gets a label on the character after it (`asdfghjklqwertyuiopzxcvbnm` and the uppercase ones, nearest to the cursor first; characters that follow a visible match are not used as labels: flash.nvim also leaves out those following matches outside the view), and typing a label jumps to the start of that match. Other characters extend the text (lowercase labels stay where they were). Enter goes to the next match, BS deletes a character, Esc or a character with no match stops. After an operator it goes up to and including that character; in visual it extends the selection. Other keymaps rest while it takes keys
- **Motions:** `motion.left`, `motion.right`, `motion.up`, `motion.down`, `motion.display_down`, `motion.display_up` (a screen line `gj` `gk` without a count, a text line with a count or after an operator: LazyVim's `j` `k`. Screen lines in the input box are the drawn rows: a tab wraps and counts as one column (a text-line move with a count counts up to the tabstop, as in nvim). Always a screen line in the conversation pane. ↑ ↓ in the input box's normal and visual do this too), `motion.word_next`, `motion.word_prev`, `motion.word_end`, `motion.WORD_next`, `motion.WORD_prev`, `motion.WORD_end`, `motion.word_end_prev`, `motion.WORD_end_prev`, `motion.word_end_after` (after the word end, like Option+→), `motion.line_start`, `motion.first_char`, `motion.line_end`, `motion.first_line`, `motion.last_line`, `motion.paragraph_prev`, `motion.paragraph_next`, `motion.sentence_prev`, `motion.sentence_next`, `motion.match_pair`, `motion.next_line_first`, `motion.prev_line_first`, `motion.line_first_down`, `motion.last_nonblank`, `motion.column`, `motion.byte`, `motion.screen_down`, `motion.screen_up`, `motion.screen_line_start`, `motion.screen_first_char`, `motion.screen_line_end`, `motion.screen_middle`, `motion.line_middle`, `motion.buffer_start`, `motion.buffer_end`, `motion.left_wrap`, `motion.repeat_find`, `motion.repeat_find_back`, `motion.window_top`, `motion.window_middle`, `motion.window_bottom`, `motion.unmatched_paren_prev`, `motion.unmatched_brace_prev`, `motion.unmatched_paren_next`, `motion.unmatched_brace_next`
- **Text objects:** `textobj.inner_<x>` and `textobj.a_<x>` for `word`, `WORD`, `dquote`, `squote`, `backtick`, `paren`, `bracket`, `brace`, `angle`, `paragraph`, `sentence`, `tag`; `textobj.next_match`, `textobj.prev_match` (gn gN)
- **Operators** (wait for a motion; the same operator again works on lines; counts multiply): `op.delete`, `op.change`, `op.yank`, `op.lower`, `op.upper`, `op.toggle_case`, `op.rot13`, `op.shift_right`, `op.shift_left`; after an operator `op.force_char`, `op.force_line`, `op.force_block` (v V Ctrl+v)
- **Edit:** `edit.insert`, `edit.append`, `edit.append_end`, `edit.insert_start`, `edit.insert_col1`, `edit.insert_last`, `edit.open_below`, `edit.open_above`, `edit.delete_char`, `edit.delete_char_back`, `edit.delete_to_end`, `edit.change_to_end`, `edit.substitute`, `edit.substitute_line`, `edit.yank_to_end`, `edit.yank_trim`, `edit.paste_after`, `edit.paste_before`, `edit.paste_after_move`, `edit.paste_before_move`, `edit.paste_after_indent`, `edit.paste_before_indent`, `edit.paste_after_inner`, `edit.paste_before_inner`, `edit.join`, `edit.join_nospace`, `edit.toggle_case_char`, `edit.increment`, `edit.decrement`, `edit.increment_seq`, `edit.decrement_seq`, `edit.repeat`, `edit.undo`, `edit.redo`, `edit.undo_older`, `edit.undo_newer`, `edit.undo_line`, `edit.replace_mode`, `edit.normal_once`, `edit.delete_word_back`, `edit.delete_line_back`, `edit.indent`, `edit.dedent`, `edit.char_above`, `edit.move_line_down`, `edit.move_line_up`, `visual.swap`, `visual.swap_corner`, `visual.reselect`
- **Scroll:** `scroll.half_down`, `scroll.half_up`, `scroll.line_down`, `scroll.line_up`, `scroll.page_down`, `scroll.page_up`, `scroll.cursor_top`, `scroll.cursor_top_first`, `scroll.cursor_middle`, `scroll.cursor_middle_first`, `scroll.cursor_bottom`, `scroll.cursor_bottom_first`, `scroll.below_window`, `scroll.above_window`
- **Completion:** `completion.show`, `completion.hide`, `completion.next`, `completion.prev`, `completion.accept`, `completion.select_and_accept`, `completion.docs`, `completion.docs_down`, `completion.docs_up`, `completion.accept_ghost`

The behavior of the vim actions follows nvim and is checked against it (`tests/vim/cases.txt`).

## Buffers, lines and chunks

### `porchr.buf`

| Function | Meaning |
|---|---|
| `create()` | New empty buffer → its number |
| `set_lines(b, lines, { start = 0, stop = -1 }?)` | Replace lines `[start, stop)` (nvim ranges, 0-based; negative counts from the end, -1 = after the last line). Out of range is an error |
| `get_lines(b, start?, stop?)` | Plain text of those lines |
| `line_count(b)` | Number of lines |
| `get_data(b, row)` | The line's `data`, or nil |
| `delete(b)` | Remove the buffer → whether it existed |

Buffers and windows survive session switches.

### Lines and chunks

A line is a string or a list of chunks plus an optional `data` field (any Lua value porchr-ui only keeps for you) and an optional `line_hl` (a highlight group name painted to the end of the line, under the chunks' own styles; an empty string is the same as none):

```lua
{ { "▾ ", "TreeFolder" }, { "~/x", { fg = "#89b4fa", bold = true } }, data = { kind = "folder" } }
{ { "  " }, { "my session", "TreeCurrent" }, line_hl = "TreeCurrentLine" }
```

`line_hl` shows whether or not the window has focus. The window's cursor line (`cursorline`) is drawn over it: where the `CursorLine` group sets a background, the cursor line's background wins; where it sets none (the terminal theme), the `line_hl` background stays.

A chunk is a string or `{ text, style }`, where `style` is a highlight group name (resolved with the theme when drawn; an unknown name draws plain) or a style table: `fg`, `bg` (colors: `#rrggbb`, ANSI names, 0–255, `none`), `bold`, `italic`, `underline`, `strikethrough`, `reverse`, `dim`. Chunks in buffer lines can also carry:

- `click = "action name"` or `click = function(ev) … end`: a button (section 11)
- `anim = { frames = { … }, ms = 120 }`: text that cycles through the frames (16–60000 ms). porchr-ui wakes up for it only while it is on screen
- `link = "https://…"`: a link (only `http://` and `https://`). It carries an OSC 8 hyperlink for the terminal to open, and a click opens it in porchr-ui too (a chunk with `click` runs only `click`, chapter 11)

Window titles, footers and text line prefixes take chunks too, but not `click`, `anim` or `link`.

## Windows `porchr.win`

### `porchr.win.open(buf, opts)` → number

Opens a window showing a buffer. `name` is required and unique; `"input"` and `"transcript"` are taken. Without `float` it is a docked window and the layout decides where it goes (a docked window that the layout doesn't place isn't shown).

| Field | Meaning |
|---|---|
| `name` | Window name |
| `float` | Floating window: `{ relative = "screen"·"cursor"·"win", win, row, col, width, height, max_height, anchor, zindex }`. `win` for `relative = "win"` (default `"transcript"`); `"cursor"` stays where the terminal cursor was when first placed. `width`/`height`: cells, `"60%"`, or (height only) `"content"`. Defaults: width `50%`, height `"content"`, `zindex = 50`. `anchor`: `"NW"` (default) · `"NE"` · `"SW"` · `"SE"` · `"center"` · `"upper"` (centered, a third from the top) |
| `border` | `"none"` (default) · `"single"` · `"rounded"` · `"thick"` · a list of eight characters |
| `title`, `footer` | Chunks, drawn on the border. `title_pos`, `footer_pos`: `"left"` · `"center"` · `"right"` |
| `padding` | A number, `{ vertical, horizontal }` or `{ top, right, bottom, left }` |
| `winhl` | `{ Normal = "NormalFloat", … }`: highlight groups replaced inside this window |
| `cursor` | `"engine"` (default: porchr-ui keeps a line cursor; `win.cursor_*` move it) · `"plugin"` (you set it) · `"none"` |
| `cursorline` | Paint the cursor line (`CursorLine`) to the end of the line |
| `wrap` | Wrap long lines |
| `scrolloff` | Lines kept around the cursor |
| `focusable` | Default `true` |
| `enter` | Focus it on open |
| `modal` | Keys go to this window first and unbound ones are swallowed (section 5) |
| `keys_first` | Its keymap comes before counts and operators, but unbound keys go on |
| `tab` | Its place in the Tab order (the input box is 1, the answer pane 2, the conversation pane 3). `false` removes it |
| `content_height` | Lines `"content"` counts (default: buffer lines). `false` clears it |
| `tab_local` | `true`: the window belongs to the tab it was opened in, like the session tree that each tab opens and closes on its own (tabs in "Window splits and the buffer list" below). Default `false`: it shows in every tab (parts under a tab such as the header line or the answer pane follow that tab's current session) |
| `prompt` | A text line: `{ text, prefix, row, multiline, wrap, body_hl, ellipsis, on_change, on_submit, on_paste }` (below) |
| `on_click` | `function(ev)` for mouse events in the window that no chunk `click` took (section 11) |

Text line fields: `text` (start text), `prefix` (chunks before it), `row` (`0` above the buffer, `-1` below it, `n ≥ 1` after the first n buffer lines), `multiline` (wraps at the window width, new lines with Alt/Shift+Enter or Ctrl+J, ↑↓ move between lines, height = wrapped lines), `wrap` (wraps but takes no new line keys), `body_hl` (group for lines after the first), `ellipsis` (a one-line text that overflows shows `…` where its start was cut), `on_change(text)`, `on_submit(text)` (Enter), `on_paste(text) → text | nil` (reshape pasted text before it is inserted; nil keeps it; a one-line text line still turns new lines into spaces). While a window with a text line has the focus, the terminal cursor is a bar.

Floating windows stack by `zindex`, then by opening order. `zindex` 200 and above is the top layer (notification windows): above other floating windows, below confirm and first-run windows, and not drawn while it overlaps a shown answer pane. porchr-ui's guarded windows and minimal versions are drawn above plugin windows.

### Other window functions

| Function | Meaning |
|---|---|
| `set_config(w, opts)` | Change only the given fields (same fields as `open`, `on_click = false` removes it). A `prompt` table without `text` keeps the typed text and cursor |
| `set_config("input"·"transcript", opts)` | Frame of an engine window: only `border`, `title`, `title_pos`, `footer`, `footer_pos`, `padding`, `winhl`, and `on_click` (the mouse buttons the engine doesn't use, section 11; other fields are errors). porchr-ui fills the text, cursor, ghost text and completion anchor inside the frame. Default: the input box has a single border and the title ` Input `, the conversation pane has no frame. `winhl` changes the frame (`Normal`, `WinBorder`, `WinBorderNC`) and the input box's `Visual`, `Search`, `CurSearch`, `ComplHint`, not the groups inside the conversation text |
| `close(w)` | Close it. If it had the focus, the focus goes back to the window before it |
| `get(name)` | Its number, or nil |
| `set_cursor(w, row)`, `get_cursor(w)` | The window's cursor line (0-based) |
| `reveal(w, first, last?)` | Scroll so those lines show |
| `get_view(w)` | `{ width, height, top, floating, placed, rect, inner }`: text area size and top line from the last layout, whether it floated, whether it had room (nil before the first layout), `rect` (with the frame) and `inner` (inside it) as `{ row, col, width, height }` in screen cells. Engine windows `"input"`·`"transcript"` give `width`, `height`, `floating = false`, `placed`, `rect`, `inner` (no `top`). Before the first draw sizes are 0: use `on_ui("win")` |
| `focus(w)` | Move the focus there. Takes engine names too (`"input"`, `"transcript"`, `"permission"`; a missing one goes to the conversation pane). A window with `focusable = false` is an error. It doesn't take the focus away from an answer pane that waits for an answer, unless it runs inside your key |
| `hide(w, hide?)` | Hide (`true`, default) or show. `hide("input", …)` turns the input box on and off like `input.toggle`; `"transcript"` can't be hidden (leave it out of the layout) |
| `set_term_cursor(w, row?, col?)` | Where the terminal cursor goes inside the text area while the window has the focus (nil row clears it). The search line's window keeps it even without focus |
| `get_prompt(w)`, `set_prompt(w, text)` | Read or replace the text line's text |

While a floating `modal` window (a list or input window) has the focus, porchr-ui keeps drawing the window it was opened from as focused, and `on_ui("focus")` says so (`to_modal`, `from_modal`), so that window's plugin doesn't treat it as "left". The terminal cursor and keys follow the real focus.

## Layout `porchr.layout`

### `porchr.layout.set(fn)`

`fn(screen)` gets `{ width, height }` and returns a layout tree. The last call wins. porchr-ui calls it when the screen size changes, when a Lua window opens, closes, hides or changes config, and after `refresh()`; the tree is solved to sizes on every loop. If it raises an error, porchr-ui shows a notice and uses its built-in layout until the next call. Without a layout function porchr-ui uses its built-in layout: the windows `transcript`, `progress`, `permission`, `input`, `tasks`, `header`, `footer` in one column (no tree).

Nodes:

- `{ win = "name" }`: a window
- `{ dir = "row" | "col", node, node, … }`: split side by side or top to bottom
- `{ gap = n, when_min = m, when_shown = name | { names } }`: n blank cells, only if more than `when_min` cells are left, and only while one of those windows shows

Node fields: `size` (cells, `"N%"`, `"content"`: what the window wants, such as the input box's lines), `min`, `max` (one value or a list: the largest of them; only for `"content"`), `grow` (share of the rest), `float_if` (`true`: taken out of the flow and floating at the parent's edge, shown only while it has the focus: a narrow screen's tree), `pad_top`. Nodes with a size are placed first from the end (bottom, right), then gaps, then the rest; so the input box and header take their room first and the conversation gets what is left.

### `porchr.layout.refresh()`

Calls the layout function again on the next loop.

### Window splits and the buffer list

The layout's `{ win = "transcript" }` slot is the **buffer area**. The engine solves it into the tab's window splits (the layout function stays as it is). With one window it is as before.

- **Buffer:** something to look at, kept in a list. A **session buffer** (one porchr session: its conversation) and a **canvas buffer** (one canvas, read-only, redrawn when the file changes) are handled the same in the list, moving and removing. The list is **per tab**, in the order opened (change it with `buffer.move_*`). What was shown or opened in that tab goes in (a sub session an agent started goes in when you look at it: option `buffer_subs`). A new session that continues one (`/clear`, a flow handoff) takes its place in the list (option `buffer_follow`)
- **Window:** shows one buffer. Windows have no kind (the buffer has it). The name follows the buffer shown: `"canvas.<n>"` for a canvas buffer (the number belongs to the window and stays when it shows another canvas); of the windows showing a session buffer (**session windows**) the one the focus was in last is `"transcript"` and the others are `"transcript.<n>"`. So when a window changes between the conversation and a canvas, or the focus moves to another session window, names change (the focus follows: the focused session window is always `"transcript"`, so `win = "transcript"` keymaps and `porchr.state().focus` stay as they were). Lua windows can't use the `canvas.<n>` and `transcript.<n>` names
- **Each window has its own buffer** (like nvim): splitting a window (`window.split`, `window.vsplit`) shows the split window's buffer in the new one, and after that buffer actions (`buffer.*`) change only their window. A tab can show different sessions side by side, or one session in several windows: scroll, character cursor and the selected block (`block.*`) are per window (the new window starts where the split one was). The conversation itself (blocks, folds, images) is one per session. Switching from outside a window (the session picker, the tree, a new session) changes only the current window (the session window the focus was in last; without one, the current window). A new session that continues one (`/clear`, a flow handoff) is followed by every window of that tab that showed the old one. When a window comes to show another session, only that window's view starts afresh
- **The tab's current session:** the session the current window (the session window the focus was in last) shows. The input box sends to it (`porchr.state().session_id`), and the answer pane, the header line and the session tree's current mark follow it. Moving the focus to a window of another session changes the current session (`on_ui("session")`; the session isn't fetched again, and drafts are per session). With no window showing a conversation, it is the session buffer last shown in that tab (while it is in the list): the input box sends to it even when it isn't shown. Without one, the tab is in the **welcome state**
- **Every shown session is live:** porchr-ui receives the core events of each session a window of the tab shows (an agent's text streams into a window without focus too). A session no window shows any more is not received (when shown again it is fetched from the start). `porchr.on` passes only the current session's events; functions registered with `{ shown = true }` also get those of sessions other windows show ([Events](#events-porchron-porchron_ui)). Permission requests and questions of other sessions are known as before through notices and the tree (`waits` of `on_ui("sessions")`); the answer pane is the current session's
- **Welcome:** a tab with no current session: a new tab, when the last session is removed from the list, when the last window of the last tab is closed, and when the viewed session is deleted and the tab's list has no other session. A window with nothing to show shows the **welcome buffer** (not in the list, kind name `welcome`): it is the conversation slot, so its name is `"transcript"`, and its text comes from the decoration hook `welcome` (below in "Conversation decoration hooks"; porchr-ui's default text without one). Opening a session turns the welcome window into that session; opening a canvas (`"auto"`) puts it there. The input box stays, and the first message sent starts a new session in the folder porchr-ui was started in (`launch_cwd`) and goes there (the text and images you were typing come along). In the welcome state `porchr.state()`'s and `porchr.status()`'s `session_id`, `porchr.tabs()`'s `session_id` and `on_ui("session")`'s `to` are nil, and `cwd` is the launch folder. Actions on the current session (`session.delete`, `session.fork`, `agent.cancel`, `permission_mode.next`, `flow.handoff` …) only show a notice
- **Canvases only:** a canvas buffer is a `.md` file under `.porchr/canvas/` in the main folder of a session porchr knows (any project's; a sub's main folder is its parent session's folder, or its own when the parent isn't in the list). Paths are compared as real paths (a canvas folder reached through a symlink counts; a link inside it pointing outside doesn't). Other files are never read as a buffer: `canvas.open` (also from a plugin: an error), `open.file*` and the pickers only give a notice. The canvas buffer is a read-only viewer: no editing, nothing that reaches the agent
- **When the agent writes a canvas** (the core's notification `canvas.written`, to every connection), porchr-ui acts if the current tab shows that session (it is the tab's current session or a window shows it): by option `canvas_open` (`"notify"` · `"split"` toward `canvas_split` · `"window"` · `"tab"`, a new tab at the end without switching). A canvas the current tab already shows is reread at once and nothing else happens (for `"tab"`, one shown in any tab; one hidden behind a maximized window is reread and, with `"notify"`, told). The focus stays where it was. The notification can arrive before the tool block that wrote the file. The engine action `canvas.open_last` opens the last canvas written in a session this porchr-ui shows: the window that shows it in this tab, else split toward `canvas_split` from a conversation window, else the current window; with none yet, a notice
- **Canvas windows** are drawn the same way as the conversation pane (Markdown; the body buffer's character cursor, `/` search, selection, copy, links, `gx`, the mouse). Cursor and scroll are per window. `gx` resolves relative paths from the file's folder. Marks and the jump list belong to the session's conversation, so a canvas has none. Block actions (`block.*`, folds, `turn.*`) only work in the conversation pane. No frame, one cell of left margin
- One cell between windows (`│`, `─`, highlight `WinBorderNC`). Where lines meet the cell is a joint (`├` `┤` `┬` `┴` `┼`), and a vertical line that starts at the top of the buffer area goes up through the empty padding above it (the layout's `pad_top`) and joins the horizontal line right above (the rule under the buffer line): a mid-cell line `─` `┴` becomes `┬` `┼`, a top-of-cell line `▔` becomes `│` (its top end meets the `▔`). The cells touching the current window (the window that last had the focus, where the input box sends) and the joints at its corners use the focused input box's border color `WinBorder`, also while the focus is in the input box, the session tree or a list window (like nvim's current window). With two or more windows, each window keeps its rightmost column empty (its text is one cell narrower, in every window so that moving the focus doesn't rewrap), and in the current window the top 3 cells of that column are filled with the `WinBorder` color: the rightmost window has no split line on its right, so the mark sits inside the window. Maximize (`window.maximize`) shows only the current window in the whole buffer area (it ends when another window's buffer changes)
- A window whose buffer was removed shows that window's previous buffer (one in the list), else the current session (even if another window shows it: the window stays, like LazyVim's `<leader>bd`), else the window closes (the welcome if it is the last window). A new window from a split has the split window's buffer as its previous buffer (like `#` after nvim's `:vsplit file`). The removed buffer stays that window's previous buffer, so `buffer.other` opens it again (like `#` after nvim's `:bdelete`). A deleted session or a file gone since it was removed is dropped from the previous buffers too (`buffer.other` then only gives a notice). Removing the current session makes the current window show its previous buffer (a session there becomes the current session), else the session shown before it; with no session left in the list, the tab goes to the welcome state. Closing the tab's last window (`window.close`) closes the tab if there are other tabs, and in the last tab turns the tab into the welcome (the buffer list is emptied too, like a new tab). Quitting porchr-ui is `quit`
- When the viewed session is deleted (also by another UI or `porchr rm`), porchr-ui goes to the session last shown in this tab's list, then to any other session in the list (a sub added by `buffer_subs`), else to the welcome
- Paths in the text (`open.file`, `open.file_split`, `open.file_tab`): the path under the cursor (a link's target, `file://` too; a trailing `:line`, `:line:col` or `#fragment` is dropped) → the file the tool block under the cursor (the selected one without a character cursor) wrote (Write·Edit's `file_path`, the path of a diff) → like nvim's `gf`, an existing file further along the same line. Relative paths are resolved from the session's folder, or from the file's folder in a canvas window (a canvas draws a relative link as `text (path)`, so this works on the link text too). A file that is not a canvas (not `.md`, or outside the canvas folders), a missing file, or no path only gives a notice (the file is not read)
- Actions that jump into the conversation (a session search result, `tasks.jump`, `porchr.transcript.jump`) show the conversation in the current window when no window shows it
- Splitting a window (`window.split`, `window.vsplit`) shows the same buffer in the new window (below or right) and moves the focus there: the session for the conversation window, the same canvas for a canvas window, the welcome for the welcome window and for the start screen (there is only one start screen)
- **Sizes work like nvim's `equalalways`:** closing a window evens out the sizes along the direction of the group it was in (the side its windows are lined up on): only that group when the current window after closing is directly in it, all windows along that direction when the group shrank to one window and went away or the closed window was in another group. Splitting halves the split window, and evens out that direction when another window of the same group (one not split further) is larger than the half. Evening out and `window.equal` give every window the same cells, so a group split further gets as much as its number of windows. Cells are rounded from the first window on like nvim (three windows in 121 columns are 40, 40, 39)
- **Tabs:** each tab has its own splits and their arrangement, buffer list, current session and focus. A new tab (`tab.new`) shows the welcome and goes at the end; closing a tab (`tab.close`) goes to the tab on the right, or on the left if it was the last (as in vim). Closing a tab's last window (`window.close`) closes the tab if there are other tabs, and gives the welcome as above in the last tab; `tab.close` in the last tab also gives the welcome. Closing a tab never deletes a session
- Going to a tab that shows another session makes porchr-ui attach to that session (`on_ui("session")`); a tab with no current session is in the welcome state. The focus goes to the window it was in in that tab (or that tab's current window if it is gone). While disconnected from the core, porchr-ui doesn't go to a tab of another session and shows a notice
- **A Lua window opened with `tab_local = true` belongs to the tab it was opened in** (porchr-code's session tree): while another tab is current it is put away as if it didn't exist (not found by name or number, not drawn), and it comes back with the same number in its tab. Closing a tab drops its windows. So each tab can open its own window of the same name (porchr-code's session tree keeps open state, cursor, folds and scope per tab). A screen plugin looks at the current tab in `on_ui("tabs")` (`porchr.tabs()`'s `current`, its `id`) and keeps its own state per tab. Other Lua windows (header line, progress line, answer pane, buffer line, floating windows …) stay in every tab
- Window numbers are counted across the tabs (`canvas.<n>` never repeats between tabs). A canvas window in another tab keeps its cursor and scroll, and its file is reread when it changes
- A deleted session leaves the list of every tab (if it was a tab's current session, that tab goes to another session or the welcome by the rules above). `buffer_subs` adds a sub to every tab whose list has the parent session

### Start screen and Restore

- **Start screen:** porchr-ui started without a session shows the start screen in the first tab's only window (kind `start`, not in the buffer list, window name `"start"`, `porchr.state().focus` is `"start"`). It has a title and a menu and no input box (the input box comes back once the current window shows something else). Its keys are the start screen window's keymaps (`win = "start"`): one letter each, the same for every keymap plugin (`f` `session.pick` · `c` `canvas.pick` · `s` `snapshot.restore` · `r` `session.recent` · `n` `start.new` · `/` `search.sessions` · `e` `tree.toggle` · `q` `quit`; porchr-ui's built-in keymap binds them too). The menu shows the keys bound there, with short names, through the decoration hooks `start` and `start_title`. Opening a session (session tree, pickers, search) shows it in the start screen's place, like the welcome; a canvas opens there too. Splitting the start screen gives a welcome window. Started with a session id, porchr-ui opens that session without the start screen
- **ui-snapshot:** when porchr-ui closes (and every few seconds, in case it ends suddenly, when something changed) it leaves the tabs, each tab's splits and sizes, each window's buffer (session or canvas), buffer list, session tree (open or not) and focus, and the current tab, one per launch folder (`--cwd`) in the state folder (`ui-snapshots/`, with a format version; an unknown version is not read and only gives a notice). Nothing is left when there is nothing to restore (no session or canvas), so closing from the start screen keeps the previous one. With several porchr-ui in one folder, the one closed last stays
- **Restore** (`snapshot.restore`, `s`): rebuilds the ui-snapshot read when this porchr-ui started, without asking. Deleted sessions and files that can no longer open as a canvas are skipped (their windows are left out, a tab with nothing left is dropped). A tab whose session tree was open calls the screen plugin's `tree.show` the first time it becomes the current tab (no notice if no plugin registered it)
- The arrangement is gone when porchr-ui closes

Read it with `porchr.tabs()`; `on_ui("tabs")` tells when it changes (when the tab changes, it comes before `on_ui("session")` and `on_ui("focus")` of the same loop).

## Highlight groups, themes, icon sets

### `porchr.hl`

| Function | Meaning |
|---|---|
| `set(name, spec, { default = true }?)` | Define a highlight group. `name` matches `[A-Z][A-Za-z0-9]*` (engine group names or your own). `spec`: `fg`, `bg`, `sp` (underline color), `bold`, `italic`, `underline`, `undercurl` (drawn as underline), `strikethrough`, `reverse`, `dim`, `link` (follow another group), `default` (only if nothing defined it yet) |
| `get(name)` | The resolved style table (with `link` if the winning definition is a link), or `{}` for an unknown name |
| `list()` | All group names |

Which definition wins: `porchr.hl.set` > the theme file > the engine default (no colors: bold, reverse, dim, and links) > `set(…, { default = true })`. So a user `init.lua` keeps its colors when the theme changes, and a component plugin can set defaults without overriding themes.

The engine's groups (`Hl` in `src/theme.rs`): `Normal` `NormalFloat` `Dim` `Accent` `Attention` `Ok` `Warn` `Error` `Info` `Visual` `Search` `CurSearch` `Yank` (base) and `FlashBackdrop` `FlashMatch` `FlashCurrent` `FlashLabel` (named as in flash.nvim: dimmed text, match, next match, labels and the searched characters) `StateIdle` `StateRunning` `StateWaiting` `StateExited` `AgentBusy` `UserPrompt` `UserPromptMark` `UserPromptBg` `Thinking` `ToolRunning` `ToolDone` `ToolFailed` `ToolTitle` `ToolOutput` `DiffAdd` `DiffDelete` `Asking` `Allowed` `Denied` `PlanDone` `PlanActive` `TurnEnd` `TurnCancelled` `TurnError` `ErrorMsg` `BlockBar` `ScrollBar` `MdH1` `MdH2` `MdH3` `MdCode` `MdCodeBlock` `MdQuote` `MdDeco` `MdLink` `WinBorder` `WinBorderNC` `CursorLine` `AskBorder` `AskSelected` `AskHint` `TreeCursorLine` `TreeFolder` `TreeCurrent` `FloatBorder` `FloatHint` `ConfirmBorder` `Notify` `NotifyWarn` `NotifyError` `WhichKey` `WhichKeyGroup` `WhichKeyDesc` `PickerCursor` `PickerPrompt` `CmdlinePrompt` `NotFound` `Pmenu` `PmenuSel` `PmenuMatch` `PmenuExtra` `PmenuBorder` `ComplHint`. Screen plugins define their own (porchr-code: `AgentVerb`, `PermissionAuto`, `TreeCursor` …).

### `porchr.theme`

| Function | Meaning |
|---|---|
| `list()` | `{ {name, background, desc, source}, … }` (empty while loading). `source` is a shown label |
| `set(name)` | While loading: sets the default theme (`porchr.opt.theme`). After: switch to that theme until this porchr-ui closes (an unknown name is an error) |

### Theme files

porchr-ui has no themes inside. A theme is a TOML file that sets highlight groups. porchr-ui reads every `themes/*.toml` in the folders of loaded plugins (a folder with a manifest; the default set `terminal`, `catppuccin-mocha`, `catppuccin-latte` is in porchr-code's `theme` plugin), then `~/.config/porchr/themes/*.toml` next to the config file (read only). With the same name, the later one wins, so yours wins. Which theme is used: `[ui] theme` > `porchr.opt.theme` > no theme (the engine default without colors). `porchr.theme.set` and the `theme.pick` window switch only until this porchr-ui closes.

```toml
name = "catppuccin-mocha"        # default: the file name
background = "dark"              # "dark" | "light" (shown in the theme picker)
desc = { en = "…", ko = "…" }    # optional description, or one string
[palette]                        # optional: color names to use in [hl]
base = "#1e1e2e"
text = "#cdd6f4"
[hl]                             # highlight group name = definition
Normal = { fg = "text", bg = "base" }
CurSearch = { fg = "base", bg = "red", bold = true }
TreeFolder = { link = "Info" }               # follow another group
AgentBusy = { link = "Warn", bold = false }  # follow it and change a little
```

- `[hl]` keys are highlight group names: the engine's (above) and those of screen plugins (porchr-code's `AgentVerb`, `TreeCursor` …). A definition takes the same fields as `porchr.hl.set`: `fg`, `bg`, `sp`, `bold`, `italic`, `underline`, `undercurl` (drawn as underline), `strikethrough`, `reverse`, `dim`, `link`. A style set to `false` removes it from the group it links to.
- Colors: `#rrggbb`, ANSI names (`red`, `bright-red`, `dark-gray` …), 0–255, palette names, `none` (the terminal's default color).
- A group the theme writes replaces that group's engine default completely (like nvim `nvim_set_hl`); groups it doesn't write keep their defaults. `porchr.hl.set` from a plugin or `init.lua` still wins over the theme.
- A name that isn't a group name, or an unknown color, skips only that entry, with a notice.
- If `Normal` has a background, porchr-ui paints the whole screen with it (floating windows use `NormalFloat`). `[ui] transparent = true` leaves `Normal`'s background (and groups with the same background) unpainted, and `[ui] transparent = "all"` also leaves `NormalFloat`'s background (and groups with the same background) unpainted.

### `porchr.icons`

| Function | Meaning |
|---|---|
| `set(name, { IconName = "glyph", … })` | Define an icon set, or add to it. A glyph is one cell or empty. Names: the engine's icons, or your own names in the highlight group form |
| `get(name, default?)` | The glyph in the current set. Not in the set: an engine icon gives its `plain` glyph (the `ToolKind*` icons have none: `default` or `""`), your own name gives `default` (or `""`). `"SessionRunning"` gives the current frame of the spinner (the braille spinner `⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏` in every set, 80 ms) |

The current set: `[ui] icons` > `porchr.opt.icons` > `plain` (an unknown set gives a notice and `plain`). Engine icon names: `SessionIdle` `SessionWaiting` `SessionExited` `ToolRunning` `ToolDone` `ToolFailed` `ToolUnknown` `Plan` `Permission` `Question` `Error` `Mail` `MailReport` `FlowGate` `FlowReport` `Forked` `Adopted` `AutoWaiting` `AutoContinued` `AutoStopped` `NotifyWarn` `NotifyError`, and the tool kind icons `ToolKindRead` `ToolKindEdit` `ToolKindDelete` `ToolKindMove` `ToolKindSearch` `ToolKindExecute` `ToolKindThink` `ToolKindFetch` `ToolKindSwitchMode` `ToolKindOther` (shown after the state icon only if the set defines them).

## Mouse

On by default (`porchr.opt.mouse`, `false` turns it off). Selecting text in the terminal is then Shift+drag. It works like Neovim's `mouse=a`:

- A left press drops keys being pressed (an operator, a count, the which-key window) and focuses the window under it (the topmost one) if it takes the focus; it also ends a visual selection. In a mode that takes text (INSERT), moving to another window this way (not the input box, the answer pane or a floating list window; the conversation pane always) goes to the first mode that takes no text and isn't visual (like Esc), if the keymap plugin has one. A floating list or picker window that loses the focus is closed by its plugin (porchr-code's pickers treat it like Esc); pressing outside it where nothing takes the focus gives the focus back to the window it was opened from. The right and middle buttons are only passed to plugins (below): they don't move the focus, change the mode or drop keys.
- **The conversation pane and the input box** (engine windows), left button: one click puts the cursor on that character (in a block-unit conversation pane, a keymap without modes, it picks that block), two clicks select the word, three the line. Dragging selects from the pressed character, only inside the pressed window: past its edge the selection stops there, and above or below it the window scrolls that way and the selection grows (it keeps scrolling while the pointer rests there until you release the button, faster the farther the pointer is from the window). If the keymap plugin defines a visual mode of that kind (`visual = "char"`, three clicks `"line"`), porchr-ui enters it and the selection stays (porchr-nvim: VISUAL, then `y`). Otherwise the selection is copied to the clipboard when you release the button, with a notice, and doesn't stay. Clicks count as one series on the same cell with the same button within 0.5 s (Neovim's `mousetime`); a fourth starts over. The right and middle buttons go to the window's `on_click(ev)` (`porchr.win.set_config("transcript", { on_click = fn })`) with `ev = { win, row, col, button, kind = "press", clicks }` (`row` is the screen line of that window's text from its top, `col` the cell in the text area); porchr-ui does nothing else with them. Clicking the text of an image line under a prompt in the conversation pane once with the left button, without dragging, calls the screen plugin action `image.view` on release (that line is decoration, so it doesn't wait for a double click; the blank cells after the text don't count. The further clicks of a double or triple click on that cell are ignored, so they don't close the window it opened or select a word, [actions](#screen-plugin-action-names)). Clicking the picture in a prompt image box the same way does the same, from the prompt's first image (a box that sits on the conversation lines, a `float`, whose `anchor` is the seq of a prompt with images in this session; the empty part of a box larger than its picture doesn't count).
- **Link cells** (in the conversation pane a link's text, the visible ` (address)`, link text in a table, a bare address, a link wrapped onto two lines; a Lua window chunk's `link`): after a left press and release without dragging, porchr-ui opens the address (macOS `open`, elsewhere `xdg-open`) unless the same cell is pressed again within the double-click time. A press elsewhere opens it at once, and a press held longer than 0.5 s opens it on release. Whatever else the press does (putting the cursor, picking a block, `on_click`) still happens. Which clicks open depends on the outer terminal: in Ghostty and Warp on macOS a plain click (Cmd isn't sent in mouse reports, so Cmd+click arrives as a plain click), elsewhere only a click with Ctrl or Alt, and never in a terminal that opens links itself even while an app takes the mouse (VS Code). Inside tmux, `client_termname` and `client_termtype` of the tmux client are checked at the click. Cells covered by a floating window don't open. A chunk with `click` runs only `click`. `porchr.opt.mouselinks = false` turns it off.
- **Lua windows:** a left press on a buffer chunk with `click` runs that action (`click = "name"`) or calls the function (`click = fn(ev)`). Everything else goes to the window's `on_click(ev)`: presses of every button, and the drag and release of a left press made in that window (they come to the pressed window even outside it, with the nearest line). Without `on_click`, a left click in a window with the engine cursor moves the cursor to that line. After the wheel scrolled the window it also gets `kind = "wheel"` with `button = "up" | "down"` and `lines` (a window that draws only its visible lines moves its own cursor: porchr-code's pickers). `ev = { win, row, col, button = "left" | "right" | "middle" | "up" | "down", kind = "press" | "drag" | "release" | "wheel", clicks, lines, data }` (`row` is the buffer line, `col` the cell inside the window, `clicks` 1–3 as above, `data` the line's `data`). Earlier porchr-ui versions sent only left presses: check `ev.kind` and `ev.button` before acting.
- The wheel moves the focus to the window under it and scrolls that window by `porchr.opt.mousescroll` lines (3). Over a window that takes no focus (the header line, notification windows) it does nothing but drop keys being pressed (a floating window stays open); the horizontal wheel is ignored. An engine cursor stays inside the visible lines (like Ctrl+e/Ctrl+y), and scrolling down to the end puts it on the last line; in the block-unit conversation pane the picked block follows into the view. Scrolled up, the conversation stays where it is when new text arrives; back at the bottom it follows again (without pushing out a block you clicked). Use `on_ui("scroll")` to follow it with a plugin cursor.
- Dragging a window's border to resize it is not supported.
- While a confirm window, the first-run window or the search line is open the mouse is ignored.

## Timers and jobs

| Function | Meaning |
|---|---|
| `porchr.timer.start(ms, fn, { rep = true }?)` | Call `fn()` after `ms` (at least 1), or every `ms` with `rep` → timer id |
| `porchr.timer.stop(id)` | Stop it → whether it existed |
| `porchr.system(argv, opts?, fn?)` | Run a command in the background (shaped like nvim `vim.system`) → `{ id, pid, kill }` (`job:kill()`) |

`porchr.system` opts: `cwd`, `env` (added to porchr-ui's environment; a value `false` removes that variable, like `GIT_DIR`), `stdin` (text), `timeout` (ms). `fn(res)` gets `{ code, signal, stdout, stderr, timed_out, truncated }` (each output stops at 1 MiB). The job runs in its own process group: it can't read the terminal, and a timeout, `kill()` or porchr-ui quitting stops the whole group. The callback comes after the output pipes close (if the command leaves a child process that keeps them open, at the timeout). A command that can't start is a Lua error. Timers and jobs of a plugin that fails while loading are removed.

## Images and sounds

### Images `porchr.image`

Pictures in windows, drawn with the kitty graphics protocol. porchr-ui sends the image to the terminal and places it in the window's text area; plugins only say where.

| Function | Meaning |
|---|---|
| `porchr.image.load(path)` | Read a PNG, GIF, JPEG or WebP → image id, or `nil, reason`. A relative path is taken from the folder of the plugin's start file (`entry`) while the plugin loads (afterwards give an absolute path: `info(img).path`). A GIF's frames are kept, and the terminal plays them in a loop. JPEG and WebP are decoded and sent as one PNG (an animated WebP shows its first frame). Limits: 64 MiB per file, 8192 pixels per side, 500 GIF frames. It reads the file, checks only the header (size, frame count) and the limits, and returns at once: porchr-ui decodes the frames of a GIF, JPEG or WebP in the background, and the image's cells stay blank until then (it is drawn when done). An image whose header is fine but whose data is broken gets an id; porchr-ui reports the error and never draws it: its placements take no cells and no room in the conversation pane. While the file stays the same, the next `load` of it returns `nil, reason` at once (a PNG is decoded by the terminal, as before) |
| `porchr.image.info(img)` | `{ width, height, frames, path }` (pixels), or nil. All known before the frames are decoded |
| `porchr.image.unload(img)` | Forget it and its placements → whether it existed |
| `porchr.image.place(img, opts)` | Place it → placement id |
| `porchr.image.set(id, opts)` | Change only the given fields → whether it existed |
| `porchr.image.remove(id)` | Take it away → whether it existed |
| `porchr.image.support()` | `{ mode, under_text, cell }`: how images are drawn here (below), whether `z < 0` is drawn, the cell size in pixels `{ width, height }` (nil when the terminal doesn't say) |
| `porchr.image.background(at, value, opts?)` | Set the screen background (`at = "screen"`) or a window's background ([Backgrounds](#backgrounds)) |

`place` options:

| Field | Meaning |
|---|---|
| `win` | Required. A window name or number, or the engine windows `"input"`·`"transcript"`. The image shows while that window is drawn |
| `row`, `col` | Where the box starts inside the window's text area (inside the frame), 0-based. Negative values start above or left of it (that part is cut) |
| `width`, `height` | Box size: cells or `"50%"` of the text area (at most 297 cells each way). Default: from `row`/`col` to the end of the text area |
| `fit` | `"contain"` (default: the whole image, aspect kept, centered), `"fill"` (stretched to the box), `"cover"` (fills the box, aspect kept, the middle is kept) |
| `z` | Integer, default 0. `0` and above: over the text (the cells under it are blank). Below 0: under the text. Below -1073741824: also under cells that have their own background color |
| `float` | Only with `win = "transcript"`: `"left"` or `"right"` makes the image a box the conversation text flows around (below). In `set`, `false` makes it a plain placement again |
| `anchor` | With `float`: where the box sits in the conversation. `"end"` (default: the box's bottom is the conversation's last line), `"start"` (its first line), or an event `seq` (the first line of the block that holds that event, like `porchr.transcript.current_block().seq`) |
| `session` | With a `seq` anchor: show the box only while that session is viewed (a seq belongs to one session). Without it, in any viewed session that has that seq |
| `clear` | With a `seq` or `"start"` anchor: `true` makes the block take up the space down to the box's bottom. The next block starts one line below the box (blank lines in between), and if it's the last block, the conversation grows down to the box's bottom. Default `false`: the next block's text also flows around the box |

`support().mode`:

- `"kitty"`: outside tmux, in a terminal that answered the kitty graphics query (Ghostty, kitty, …). Images are placed directly; `z < 0` works.
- `"tmux"`: inside tmux. The image is sent through tmux (`allow-passthrough` must be `on` or `all`) and the box is filled with Unicode placeholder characters (U+10EEEE), which tmux keeps and moves like text (scrolling, switching windows). The outer terminal must draw placeholders: Ghostty 1.4.0+ or kitty 0.28.0+. Images under the text (`z < 0`) can't be placeholders (a placeholder cell holds no text), and an image placed straight through tmux would stay behind or move wrong when you switch windows, scroll in copy mode, or attach another client. So the engine writes one placeholder cell of a 1x1 transparent image, the anchor, in an empty cell of the finished screen (from the bottom right; it keeps the cell while it stays empty, and moves it when text covers it) and places each visible part of the image relative to that cell. The outer terminal draws them only while the anchor is on screen, so they come and go with it as tmux redraws. This needs an outer terminal that knows relative placements: Ghostty 1.4.0+ or kitty 0.31.0+ (`under_text = false` for kitty 0.28–0.30). The image isn't clipped to the pane, a tmux popup over the anchor hides it, and tmux's `choose-tree` preview copies the anchor (porchr-ui guide, "In tmux").
- `"none"`: images aren't drawn. An image over the text leaves a blank box; one under the text isn't drawn.

Inside tmux (`"tmux"`, `auto`) it can change with the attached terminals: while a terminal that can't draw placeholders (an unknown terminal, Ghostty before 1.4.0, kitty before 0.28.0) is attached too, it is `"none"` (porchr-ui looks every 2 seconds and on focus and resize; with no terminal attached it stays `"tmux"`). With only kitty 0.28–0.30 attached, `under_text = false`. Plugins aren't told when it changes: calls after the change see the new value.

`[ui] images = "auto"` (default) `| "always" | "never"` in the config file picks this. `auto` asks the terminal at start outside tmux; inside tmux it doesn't ask (the answer would arrive as keys, maybe in another pane) and reads `allow-passthrough` and the outer terminal's name (`client_termtype`) from tmux instead. `always` skips the check (and draws under the text too).

- An image shows only in the cells its window still has after everything is drawn: a floating window over it hides that part (floating windows also clear one cell on each side).
- Inside tmux, tmux drops what a hidden pane (another window, or another pane zoomed) sends with `allow-passthrough on`, and what a pane in copy mode or choose-tree sends with `on` or `all`. porchr-ui sends image data and deletions when its pane can send them (it checks again every second), and sends the data again once the pane shows if the pane was hidden or entered copy mode while data was being sent. When another terminal attaches (porchr-ui looks at the attached clients every 2 seconds while it shows images, and on focus and resize), it sends the images again. A plain resize only places them again (each image keeps a virtual placement, which survives the screen clear).
- When the output waiting for a client grows past a limit (width × height × 8 bytes), tmux throws the whole buffer away and blocks for a moment (in 100 ms steps). It redraws the text afterwards but never sends image data again. So porchr-ui sends a frame's image commands before its text (tmux doesn't throw output away while passthrough data is still waiting), and after sending image commands it reads how much the clients attached to its session have dropped (`#{client_discarded}`): if that grew, it sends all images again once it stops growing (or after 3 s if it keeps growing; up to three times in a row). Images larger than their box in pixels are scaled down to fit the box before sending, `contain` too, keeping their ratio.
- A client attached to the same tmux session from a terminal that doesn't draw placeholders sees them as odd characters.
- Images go away when you leave for `$EDITOR` and when porchr-ui quits, and come back after `$EDITOR`.
- Images and placements of a plugin that fails while loading are removed. `porchr.reload()` starts with none.

**Image boxes in the conversation (`float`).** A box is part of the conversation: it scrolls with the text. The lines beside it are as wide as the pane minus the box and one cell, so the text wraps around the box and goes back to the full width below it; lines that are next to no box are drawn as before. No character is dropped: copying, search and the cursor see the same text as without the box. A left box sits after the 2-cell block gutter, and the lines beside it start after the box.

- `row` and `col` aren't used. `width` defaults to `"25%"` of the pane, `height` to what the image needs at that width (`fit` still applies inside the box).
- Boxes on one side that would overlap are stacked (the later one goes below), and so are boxes on both sides when less than 10 cells of text would stay between them. A box that would leave less than 10 cells of text isn't shown.
- An `"end"` box can't move: there is one per side, a second one that would leave less than 10 cells of text between the two isn't shown, and another box that would reach into an `"end"` box on its side, or leave less than 10 cells of text beside one on the other side, isn't shown.
- Beside an `"end"` box the text is narrowed from the box's top line to the end. When that text doesn't fill exactly the box's height, a few lines above the box are narrow too (more when the box is wide for the pane).
- A `seq` in a block of folded or hidden Work (`block.close`·`transcript.toggle_work`) puts the box at the next line shown; when nothing is shown after it, there is no box.
- A box that reaches past the last line, or is pushed below it by a box above, is drawn in the empty rows under the conversation and cut at the bottom of the pane (the scroll range doesn't grow). Before the conversation has a line there is no box.
- Boxes are drawn like other images (placeholders inside tmux, so they work there). With `mode = "none"` the box space stays empty.

### Backgrounds

One image under the whole screen, and one per window: `porchr.image.background(at, value, opts?)`.

| Argument | Meaning |
|---|---|
| `at` | `"screen"` (the screen background) or a window name: an engine window (`"transcript"`, `"input"`), a screen plugin's window (porchr-code: `"tree"`, `"header"` …) or any plugin's window, also one that isn't open yet |
| `value` | An image id (from `load`); `"screen"`: that window shows the screen background (windows only); `"none"`: no background there; `nil`: take your setting away (the default applies again) |
| `opts` | With an image only. `fit`: `"cover"` (default), `"contain"`, `"fill"` (as in `place`). `border` (window backgrounds only): `true` (default) covers the window's border too; `false` covers only inside the frame, and the screen background shows on the border |

- **A window background covers its window, and the screen background fills the rest:** the windows that show it, the borders, and the blank rows between windows. There are no modes: one image for the whole screen is a screen background alone; "the tree on its own" is a screen background plus a `tree` background. The same rule fits windows other plugins add.
- **One per place.** Setting a place again replaces it, whichever plugin set it. Backgrounds are apart from `place`, so two plugins can't stack two images in one window.
- **Defaults:** no screen background. Windows show it, except the input box and floating windows (pickers, notifications, which-key, the completion menu …): their places are cut out of the screen background, so text typed or shown there stays readable. Give them `"screen"` or an image to change that. A screen narrower than the layout's breakpoint can turn a docked window into a floating one (porchr-code's tree); it then follows the floating default.
- **The config file wins.** `[ui.background]` in the config file (keys `screen` and window names; values an image path, `"none"`, `"screen"`) overrides what plugins set for the keys it lists; the other keys are up to plugins. So a user can change a background even where no plugin offers an option for it.
- Backgrounds are drawn the way images under the text are (`support().under_text`: placed directly outside tmux, relative to the anchor inside tmux). porchr-ui picks the `z` from the background the place is painted with (`Normal`; `NormalFloat` inside a floating window): when the theme paints it, every cell has a background color, so the image goes over the cell colors and under the text (-1073741824); otherwise it goes under the cells that have their own background color (-2000000000), so the selection and search highlights show over it. Images that plugins place under the text with a higher `z` are drawn over backgrounds. There is no 297-cell limit (that is for placeholders).
- A floating window's own background, or the screen background through it with `"screen"`, is drawn after the window; floating windows drawn over it later cut it out. A floating window also clears one cell on each side: with a background (`"screen"` or an image) the screen background shows there, without one that column stays clear too. `border = false` works as for docked windows: the screen background shows on the border.
- Backgrounds a plugin set are removed when it fails while loading, `unload(img)` removes the backgrounds that use that image, and `porchr.reload()` starts with none (the config file's are read again).

```lua
-- A theme plugin offering "the whole screen" or "the tree on its own"
local bg = assert(porchr.image.load("assets/background.png"))
porchr.image.background("screen", bg)
if tree_apart then
  porchr.image.background("tree", assert(porchr.image.load("assets/tree.png")))
end
```

### Sounds `porchr.sound`

porchr-ui plays sound files in the background with the operating system's player: `afplay` on macOS, `paplay` on Linux (PulseAudio, PipeWire), or `aplay` (ALSA: WAV only, no volume) when there is no `paplay`. The player is looked up in `PATH` when porchr-ui starts. Sounds don't go through the terminal, so tmux doesn't matter; over ssh they play on the machine porchr-ui runs on.

| Function | Meaning |
|---|---|
| `porchr.sound.load(path)` | Check a sound file → sound id, or `nil, reason`. Only that it is a file of at most 64 MiB (the player reads the format). A relative path is taken from the folder of the plugin's start file while the plugin loads, so load a plugin's own sounds then and play them later |
| `porchr.sound.play(sound, opts?)` | Play a sound id or a path (absolute or `~/`; relative only while loading) → play id, or `nil, reason` (no player, too many playing, the player couldn't start). `opts.volume`: 0 to 1, default 1 |
| `porchr.sound.stop(id)` | Stop it → whether it was playing |
| `porchr.sound.support()` | `{ player }`: `"afplay"`, `"paplay"`, `"aplay"`, or nil when there is none |

- At most 8 sounds play at once.
- The player runs in its own process group (it can't read the terminal). Sounds still playing stop when porchr-ui quits (not when it is killed) and on `porchr.reload()`.
- Sounds a plugin loaded are forgotten when it fails while loading.
- porchr-ui plays no sound by itself: plugins decide which events make a sound (porchr-code's `notify` plays the files you give it).

## Events `porchr.on`, `porchr.on_ui`

### `porchr.on(kind | "*", fn(event))`

Core events, exactly as the core sent them: `{ seq, sessionId, ts, kind, payload }` (camelCase, the core's protocol). Kinds porchr-ui doesn't know are passed too. When a session opens, its past events are passed again from the start; `porchr.state().replay_seq` is the last replayed seq. This happens every time a session is shown again after it was hidden (a buffer or tab switch unsubscribes from sessions no window shows): a handler that notifies or acts once per event should skip `ev.seq <= porchr.state().replay_seq`. To notify when a turn ends, `on_ui("sessions")`'s ended is simpler: it never replays.

`porchr.on(kind, fn, { shown = true })`: besides the current session's events, also those of sessions other windows of the tab show (windows can show different sessions; tell them apart by `ev.sessionId`). When such a session is first shown, its past events are passed from the start too (`porchr.state().replay_seq` can't tell whether such an event is a past one: it is the current session's). Without it (the default), only the current session's: when the focus changes the current session, that session's past events are not passed again.

### `porchr.on_ui(kind, fn(ev))`

UI changes. An unknown kind is an error. Each loop, right before drawing: the layout function → window sizes → `on_ui` → draw. What handlers change is reported in the same loop (up to four rounds). Every event has `ev.kind`.

| Kind | When | Fields |
|---|---|---|
| `resize` | First time and when the screen size changes | `width`, `height` |
| `session` | First time and when the viewed session (the tab's current session) changes, also when the focus moves to a window of another session | `from` (nil the first time and when coming from the welcome state), `to` (nil when the tab goes to the welcome state) |
| `win` | A Lua window opens or its text area size changes; an engine window's (`input`, `transcript`, `permission`) place size changes | `name`, `width`, `height`, `engine` (engine windows: size with the frame, 0 when hidden) |
| `mode` | The mode or its shown label changes | `from`, `to`, `input`, `label`, `once` (INSERT Ctrl+o) |
| `focus` | The focus moves | `from`, `to`, `to_modal`, `from_modal`, `tab_changed` (it moved because the tab changed: `from` is a window of the previous tab, put away now if it was a `tab_local` window of that tab) |
| `keys` | The keys being pressed (showcmd) or the which-key data change, and once at first | `showcmd` (`"d2"` or nil), `pending` (= `porchr.keys.pending()`) |
| `cursor` | A Lua window's cursor line changes | `win`, `row` |
| `scroll` | A Lua window's top line changes (not on open) | `win`, `top` |
| `sessions` | The session list changes (also when only a background task count or a turn changes), a session ended a turn, or a new answer wait appeared | `ended = { {session_id, state = "idle"·"exited", opener, from_session_id, stop_reason, is_error, background_task_count, closed} }` (sessions that left a turn since the last call, the viewed one too; not those already idle when porchr-ui attached. After reconnecting to the core, or after reading the lists again because the core dropped this porchr-ui's list notifications (`changes.missed`: porchr-ui didn't read for a while), it also has the sessions that finished a turn meanwhile (in a turn at that point, and the core knows how that turn ended: not after a core restart; a session that was idle and then opened and finished a turn meanwhile isn't known). Each turn end comes once. The fields are the values when the turn ended: `porchr.sessions()` may already show the next turn. `opener`·`from_session_id`·`stop_reason`·`is_error` come from that turn's `turn` (see `porchr.sessions()` below), nil·false from an older core. `stop_reason` is nil when a message could not be sent and the session went back to idle without a turn. `closed` = the user closed the process with `session.close_agent` in this porchr-ui), `waits = { {session_id, request_id, kind = "permission"·"plan"·"held"·"question", text} }` (new waits since the last call. Not those already waiting when porchr-ui first attached; after reconnecting or reading the lists again, the ones that appeared meanwhile) |
| `status` | `porchr.status()` changes (during a turn every second) | |
| `usage` | `porchr.usage()` changes | |
| `agents` | `porchr.agents()` changes | |
| `pinned` | `porchr.pinned()` changes | |
| `search` | The last `/` search result changes (`state().search`) | |
| `flows` | `porchr.flows()` changes | |
| `tabs` | `porchr.tabs()` changes (the tabs, the buffer list, the current window, the splits). Comes before `session` and `focus` of the same loop (so a plugin switches to the tab's state first) | |
| `asks` | Waiting requests, the viewed session or a flow gate's report file change | |
| `completion` | The completion menu opens, closes or changes (also when its docs window is due) | |
| `cmdline` | The search line opens, closes or changes | |
| `setup` | The first-run window opens, closes or changes | |
| `confirm` | A confirm window opens, closes or is replaced | |
| `notify` | New notifications | `new = { {id, level, msg, ttl_ms, age_ms} }` (since the last call; the first call includes earlier ones) |

Order within a loop: resize, session, win, mode, focus, keys, cursor, scroll, sessions, status, usage, agents, flows, tabs, search, asks, completion, cmdline, setup, confirm, notify.

While past events are replayed (a session just opened), `mode`, `focus` and `asks` are not reported (once afterwards with the final state); the others are. `on_ui` isn't called while `$EDITOR` runs. A `notify` handler that raises an error is removed after one notice (porchr-ui then shows notifications itself).

## Reading

### `porchr.state()`

A snapshot of the UI:

| Field | Meaning |
|---|---|
| `mode`, `mode_label` | Current mode and its shown name (nil when the label is `""`) |
| `showcmd` | Keys being pressed (`"d2"`) or nil |
| `count` | The count, only inside a function a key called |
| `focus` | Focused window name |
| `visual` | `"char"` · `"line"` · `"block"` or nil |
| `operator` | Waiting operator (`"op.delete"`) or nil |
| `session_id`, `session_title`, `cwd`, `launch_cwd` | Viewed session (the tab's current session, even when no window shows its conversation; nil in the welcome state), its name, its folder (the launch folder in the welcome state), the folder porchr-ui was started in (`--cwd`) |
| `tab`, `tab_id`, `window` | The current tab's place (from 1), its tab number (`porchr.tabs()`'s `id`: doesn't change when tabs close or move), current window name (`"transcript"`, `"canvas.<n>"`: the last window the focus was in, also while the focus is in the input box or the tree) |
| `session_state`, `in_turn`, `connected` | Session state name, whether a turn runs, whether the core is connected |
| `model`, `login`, `agent_version`, `effort`, `context` | As reported (context 0–1) |
| `permission_mode` | The mode the agent reported, else the one porchr passes |
| `rate_limit` | `{ five_hour, seven_day }` (old shape; see `porchr.status()`) |
| `pending`, `ask_kind` | Waiting requests in this session, kind of the first (`"permission"` · `"plan"` · `"question"`) |
| `waiting_others` | Other sessions waiting for an answer |
| `mcp_pending` | MCP servers still connecting |
| `input`, `input_shown`, `input_visible` | Input box text, whether it is on, whether it shows now |
| `input_line`, `input_lines` | The text line of the input box cursor (0-based) and the number of text lines (split at line breaks, not screen rows) |
| `history` | `{ index, count }` while browsing sent messages (the position of the shown message from 1, the list size), otherwise nil |
| `turn_seconds`, `running_tool` | Turn time, running tool title |
| `theme`, `icons` | Current theme name (nil without one), icon set |
| `search` | Last search `{ pattern, backward, index, total, wrapped }` or nil when highlighting is off |
| `cmdline` | Whether the search line is open |
| `completion` | `{ kind = "slash"·"word"·"file", selected (1-based), total, item }` or nil |
| `ghost` | `{ kind = "hint"·"word"·"suggestion", text }` or nil |
| `compat` | Protocol mismatch message or nil |
| `core_gap` | `{ installed, running }` when the installed porchr and the running core differ |
| `replay_seq` | Events up to this seq are replayed past events |
| `screen` | `{ width, height }` of the last drawn screen |
| `ask_minimal` | porchr-ui's minimal answer picker is over the plugin's answer window and takes its keys |
| `clipboard` | Whether the register also goes to the system clipboard |
| `sessions_dir`, `usage_unsupported` | The core's session folder; the core doesn't know `usage.get` |
| `notify` | `{ method = "bell"·"osc9"·"osc777"·"off", scope = "this"·"all", wait, turn_end, message_turn_end, flow_turn_end }` from the config file: `[ui] notify`·`notify_scope` and a switch per kind (`notify_wait` answer waits, `notify_turn_end` end of a turn opened by a message from the user, `notify_message_turn_end` end of a turn opened by a message from another porchr session, `notify_flow_turn_end` end of a turn opened by a flow handoff). The screen plugin that sends notifications follows them |
| `background_tasks` | `{ {task_id, task_type, subagent_type, description, tool_uses, total_tokens} }` |

### `porchr.status()`

The viewed session's state, for status lines: `session_id`, `agent`, `cwd`, `state`, `in_turn`, `model`, `model_name` (the CLI's display name), `context` (0–1), `effort`, `permission_mode` (reported by the agent), `requested_mode` (passed by porchr; for a session that has not decided yet, the mode it will pass at the first launch: follows the session list), `rate_limit` (this session's limits `{ ts, windows, overage_status, overage_disabled_reason, using_overage }`), `turn` (`{ started, seconds, chars, doing = "thinking"·"writing"·"tool", tool }`, nil outside a turn), `asks` (`{ kind, count }`), `waiting_others`, `mcp_pending`, `background_tasks` (as above plus `parent_task_id`), `connected`, `compat` (`{ tag, message }`), `core_gap`, `spec` (the agent spec porchr passes `{ model, model_name, model_origin, effort, effort_origin, pending, model_differs, effort_differs }`, nil when nothing is chosen. `model_origin`·`effort_origin` are `"session"` (chosen in this session) or `"config"` (config file `[claude] default_model`·`default_effort`); `model_name` is the display name from `porchr.models()`; `pending` means something will be sent when the running turn ends; `model_differs`·`effort_differs` mean the agent accepted it but reports a different value (`model`·`effort`): porchr does not overwrite it again). Values are as reported; turning them into text and colors is the plugin's job.

### `porchr.usage()`

Agent name → the latest subscription usage the core collected from all sessions: `{ agent, ts (ms), windows = { {name, utilization, resets_at, status} }, overage_status, overage_disabled_reason, using_overage, session_id, source = "event"·"get_usage" }`. `windows` are in the order received.

### `porchr.agents()`

Agent name → the agent CLI's status: `{ agent, command, found, version, login, login_checked, display_name, permission_modes, models, default }`. The core checks it in the background when it starts (Claude Code: `claude --version`, `claude auth status`). `command` is the executable the core starts (a name or a path), `found = false` means it couldn't be found or run, `version` is the CLI version, `login = false` means not logged in (an API key, Bedrock or Vertex is never `false`), `login_checked` tells whether `login` was seen since this core started (false: the core just started and it is the value the previous core wrote down). `display_name` is the name shown to people, `permission_modes` the modes to choose from in that CLI's order, `models` the model list that CLI last reported (the shape of `porchr.models()`, also without a session of that agent; nil when none was received), `default` whether a new session opened without picking an agent uses it. Unknown fields are nil (before the check; an empty table with an older core). porchr-ui shows a warning at the top right once when the CLI of the default agent or of the current session's agent is missing or not logged in (as seen by this core). To check the login again: `porchr.fetch("agent_check")`

### `porchr.pinned()`

The named specs in the config file's `[[pinned]]`, in the order written: `{ {name, agent, model, effort, permission_mode}, … }`. `name` is the name the user gave it, `agent` the agent it belongs to (also an agent the core doesn't know), and `model`·`effort`·`permission_mode` are the values as written (nil when not written: that field is left as it is). It is one list for all agents: what choosing an entry does in the viewed session is the plugin's call (compare `agent` with `porchr.status().agent`): pass its fields to `session.spec.set` for the same agent, or to a new session (`session.new`) for another one. The core checks them then, like any other value. An empty list when the config file has none, can't be read, or the core is older. It follows the config file while porchr-ui runs (`on_ui("pinned")`)

### Sessions, commands, flows

| Function | Returns |
|---|---|
| `porchr.sessions()` | Sessions in creation order: `session_id`, `title`, `cwd`, `agent`, `state` (`idle`·`running`·`awaiting_permission`·`exited`·`unknown`), `waiting`, `created_ts`, `updated_ts`, `current`, `parent_session_id` (nil for a main), `order`, `folder_order` (0-based), `flow_step` (`{ flow_id, index, name }`), `queued_messages`, `title_source`, `agent_session_id`, `adopted_from` (`{ agent_session_id, fork, title }`), `forked_from`, `forked_to`, `cleared_from`, `cleared_to`, `permission_mode`, `spawned_by`, `started`, `deleting` (being deleted in the background: going to it only shows a notice, and it leaves the list when done), `turn` (the current turn, or the last turn opened in this core: `{ opener = "user"·"session"·"flow"·"agent"·"unknown", from_session_id, stop_reason, is_error }`. `opener` is what opened it: a message from the user (porchr-ui, `porchr prompt`, `porchr send`, messages queued during a turn), a message from another porchr session (`session_send`, the first message of `session_spawn`, a sub's final report; `from_session_id` is the sender), a flow handoff, the agent itself (for example after a background task finished; when the end of a sub's turn is reported to its main, `from_session_id` is that main, which gave it the work), or a value this version does not know. A turn porchr continued after a usage limit keeps the stopped turn's opener. `stop_reason`·`is_error` are the ended turn's `turn_ended` values (nil while running). nil when no turn ran since the core started, or from an older core), `background_task_count` (background tasks running now: they can outlive a turn; 0 when exited), `compactions` (how many times the conversation was compacted in this porchr session: `/compact` and auto-compact, not those of an adopted earlier conversation), `tokens` (tokens of the turns this session ran in porchr: `{ turns, main_loop_only, models = { { model, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cost_usd }, … } }`, models in first-used order; `cost_usd` is the agent CLI's list-price estimate, not a bill, nil when unknown; `main_loop_only` = some turns came from an agent CLI that only reported its main loop, so subagents and their cost are missing; nil before the first counted turn or from an older core) |
| `porchr.commands()` | Slash commands `{ name, description, hint, aliases, skill }` |
| `porchr.tabs()` | Tabs in order, each `{ index, id, current, session_id, session_shown, welcome_shown, buffers, buffer, window, windows, layout, zoom }` (`index` is the place, `id` the tab number: never reused within one porchr-ui, `current` marks the current tab, `session_id` is the tab's current session and nil in the welcome state, `welcome_shown` tells whether the welcome window shows; another tab's `window` and `buffer` are the window it was last in): `buffers` in list order `{ kind = "session", id, name }` · `{ kind = "canvas", path, name }` (`name` is the session name or file name), `buffer` is the number of the buffer the current window shows (from 1), `session_shown` tells whether a window shows the current session, `windows` in split order `{ name, kind, buffer, session, shown, current }` (`name` is `"transcript"`, `"transcript.<n>"`, `"canvas.<n>"` or `"start"`; `kind` is `session`, `canvas`, `welcome` or `start`; the welcome and start screen windows' `buffer` is nil; `session` is the session id the window shows (nil for a canvas, the welcome or the start screen); `shown`: not hidden by maximize), `layout` is the split tree `{ dir = "row" \| "col", children }` · `{ win }`, `zoom` is the maximized window's name or nil |
| `porchr.flows()` | `{ {flow_id, cwd, created_ts, ended_ts (when the user ended the flow, nil otherwise), steps = { {index, name, session_id, earlier_session_ids, started_ts, report_path, handoff = { state = "awaiting"·"approved"·"done"·"unknown", by = "agent"·"user"·"unknown", edited, next_step } } } } }` |
| `porchr.flow.report(flow_id, index)` | That step's report file text now; nil without a report file; nil and a reason when it can't be read |
| `porchr.models()` | The models the viewed session's agent CLI says can be chosen, in that CLI's order: `{ value, display_name, description, resolved_model, supports_effort, effort_levels }` (`value` is the name to pass as `model` to `session.spec.set`, `effort_levels` the efforts that model takes. Values as reported; an empty list until the agent reports them) |
| `porchr.lang()` | `"en"` or `"ko"` (the config file's `lang`; fixed while porchr-ui runs) |
| `porchr.style()` | The loaded keymap plugin's style (`"nvim"`, `"normal"`) or nil |

### The conversation

| Function | Meaning |
|---|---|
| `porchr.transcript.turn_of(seq)` | Turn number of that event (1-based; 0 before the first turn or for a seq not received yet) |
| `porchr.transcript.current_block()` | `{ seq, text, kind }` of the block under the cursor, or nil. `kind`: `user`, `agent`, `thought`, `tool`, `plan`, `permission`, `question`, `turn_end`, `error`, `output`, `cleared`, `message`, `flow`, `auto_continue`, `adopted`, `prior`, `forked`, `spec` (porchr changed the model, effort or permission mode: the values, by whom, when they reach the agent, the agent's result. A folded line; opened, it also shows the record line the agent CLI left for that model change) |
| `porchr.transcript.jump(seq, session?)` | Go to that message block (in another session: switch, then go) |
| `porchr.transcript.peek(seq)` | Preview it, keeping the input box focus |
| `porchr.register.set(text)` | Put text in the register (and the system clipboard with `unnamedplus`) |

Images attached to a prompt: the core keeps each in the session folder and records it right after the prompt's text as a `user_message_chunk` whose `content` is a `resource_link` (`uri` = the file's `file://` address, `name` = `Image #1`, `mimeType`). porchr-ui adds these to the user block (their seq gives that block, so `porchr.image.place` with `anchor = seq` puts a box there) and draws one line per image under the prompt: `[Image #1] 16×16 png` (or `· file not found`). The line is decoration (not searched or copied). Clicking that line or the image box placed on that prompt, or pressing Enter on the line, makes porchr-ui call the screen plugin action `image.view` ([actions](#screen-plugin-action-names)). Drawing the images is a screen plugin's choice (porchr-code's `transcript` places a box for the first image and opens a gallery on `image.view`)

When a stopped turn is rewound out of the agent's conversation (stopped from an empty input before any text or tool call came, event `turn_rewound`), that turn's blocks (the user prompt, thinking, the stop line, the turn end) leave the transcript (other agent CLI output that came in between stays). A seq in that turn points at the block before it (`turn_of` gives the turn before, `jump` goes to the block before). The engine puts the stopped prompt in the input only in the UI that sent the stop, and only while its input is still empty

### `porchr.fetch(name, args?, fn(ok, value))`

Asks the core in the background. The callback is required. When it can't ask, `ok = false` and `value` is the text to show.

| Name | Args | Value |
|---|---|---|
| `sessions` | | Same shape as `porchr.sessions()` |
| `search` | `{ query, cwd? }` | `{ hits = { {session_id, seq, kind, ts, cwd, title, parent_tool_call_id, snippet, matches = { {start, end} }} }, more, indexing }`. `kind`: `user`·`agent`·`thought`·`tool`·`ask`·`output`·`message`·`unknown`; `matches` are character offsets in `snippet` (0-based, end excluded); `cwd` limits it to that folder and below |
| `agent_sessions` | `{ agent? }` | `{ sessions = { {agent_session_id, cwd, title, first_prompt, git_branch, created_ts, modified_ts, porchr_session_id, open = {pid, kind, entrypoint, cwd, text}} }, skipped, unreadable, unsupported }`, newest first |
| `prompt_history` | `{ scope?, query?, limit? }` | Messages the user sent `{ items = { {session_id, seq, ts, text, cwd, title, images} }, more, indexing }` (`images` are the images sent with it, `{ {name = "Image #1", uri, mime_type}, … }`, nil when none): the viewed session's messages (newest first), then the other sessions' (newest first), each text once. `scope` is `"session"` (the viewed session only), `"folder"` (default: sessions in the same folder as the viewed one) or `"all"`; `query` means the same as in `search` (space-separated words must all appear); `limit` defaults to 100, at most 1000. `text` is the message as sent (line breaks too). Messages from other sessions or agents and the text porchr sends to continue after a usage limit are not in it |
| `agent_check` | `{ agent? }` (default: the viewed session's agent) | The agent's status after the core checked its login again (the same shape as one entry of `porchr.agents()`). If it is logged in, the core fetches the model list without a session (not waited for: a changed status comes as `on_ui("agents")`, a changed list as `available_models` in the sessions) |
| `trash` | | The deleted sessions, most recently deleted first `{ entries = { {entry, session_id, title, cwd, agent, parent_session_id, deleted_ts, bytes, size} }, total_bytes, total_size }` (`entry` is the name `trash.restore` and `trash.empty` take, `size` and `total_size` are readable texts; `title`, `cwd`, `agent`, `parent_session_id` and `deleted_ts` are nil when unknown). The core measures the folders, so it can take a moment |

## Claims and what porchr-ui guards

Some windows are drawn by plugins but answer things that matter (a permission, a deletion). porchr-ui decides what is shown and keeps the answer; the plugin draws it and **claims** it. A claim stays only if the function that made it ends without an error. **When no plugin window claims the current thing and shows it, porchr-ui draws a minimal version** (the same text and keys, no colors) so nothing waits unseen. Answers go to the core only through porchr-ui.

### Answer pane

Window name `permission`.

- `porchr.asks()` → waiting requests, first one first: `{ request_id, kind = "permission"·"plan"·"flow_gate"·"held"·"question" }`, and for permission kinds `title`, `detail` (porchr-ui's text, the same as the conversation block title), `text` (plan, report or held message), `options = { {option_id, name, kind = "allow_once"·"allow_always"·"reject_once"·"reject_always"·"other"} }`; flow gates also `report` (the report file text now), `report_changed`, `report_path`, `report_path_short`, `edit_option_id`; questions `message` and `fields = { {key, kind = "choice"·"string"·"number"·"multi"·"unknown", title, description, hint, required, allow_other, options = { {value, title, description} }, minimum, maximum, default} }`.
- `porchr.ask.claim(request_id)`: the `permission` window shows this request.
- `porchr.ask.respond(request_id, answer)` → `true` or `false, reason`. Permission: `{ option_id, message? }`; question: `{ action = "accept"·"decline", content = { key = text·number·list } }`.
- `porchr.ask.edit_report(request_id)` → `true` or `false, reason`: for a flow gate, open the report file in `$EDITOR`; exiting with 0 answers "edit the report, then approve".
- `porchr.ask.ready(request_id)` → `true` or `false, reason`: whether an answer would be taken now (show the reason in the window).

An answer is taken only when: it is for the first request, and the claiming window shows it now (with `cursor = "plugin"` the cursor row, the chosen answer, must be on screen); 0.3 s have passed since it started showing; if a key came in those 0.3 s (or before it showed), not the first confirm after that; not an Enter right after a letter key the pane didn't take (with the Korean input source, ㅛ+Enter); and only while handling a key or click you pressed (not from a timer or event). When a request comes and the input box is empty, porchr-ui moves the focus to the answer pane; `ask.leave` goes back. `permission.allow` and `permission.deny` follow the same 0.3 s rule. When the minimal picker is over the plugin window, `state().ask_minimal` is true and the plugin window's keys go to it.

### Confirm window

Window name `confirm`. Confirm windows are opened by engine actions (deleting sessions, flow handoff, adopt and send conflicts); porchr-ui keeps what yes does.

- `porchr.confirm.get()` → nil or `{ id, kind = "delete"·"flow_handoff"·"adopt_open"·"prompt_open"·"close_agent"·"trash"·"quit", title, lines, hint, alt = nil | { key = "m"·"f", keys } }`.
- `porchr.confirm.claim(id)`, `porchr.confirm.answer(id, "yes"·"alt"·"no")` → `true` or `false, reason`.

While a confirm window is open every key goes to it (its claiming window's keymap whatever has the focus; unbound keys are swallowed) and the mouse is ignored. Every answer must come from a key you press. Yes and the second choice are taken only for the confirm window whose text was fully shown in the last frame. A confirm window not opened by your key (a conflict that came with the core's answer, a timer) also takes no yes within 0.3 s of showing nor the first yes after a key in that time, and every non-answer key restarts that time. Without a claiming window that fully shows it, the minimal confirm window appears in the center.

### First-run window

Window name `setup`. porchr-ui opens it (at start, `setup.permission`, `setup.keymap`).

- `porchr.setup.get()` → nil or, for the permission mode page, `{ id, kind = "permission", agent, auto, esc, answer, config_value, errors, choices = { {choice, mode, description, current, warning = nil | {title, lines, url, source}} } }`; for the keymap page, `{ id, kind = "keymap", auto, esc, answer, loaded, forced = nil·"cli"·"config", choices = { {choice, style, description, current, loaded} } }` (texts as the core gave them).
- `esc` says what Esc leads to (for the window's hint): `"later"`, neither a permission mode answer nor a config file value yet, so it asks again at the next start · `"skip"`, the keymap page at start, which skips for now and goes on to the permission page keeping the controls loaded now (`loaded`); the controls are asked only on a first run, so once the permission mode is answered they are not asked again · `"keep"`, a permission page with an answer or a config file value, or a keymap page opened by an action, which closes without changing anything.
- `porchr.setup.claim(id)`, `porchr.setup.answer(id, choice)` → `true` or `false, reason`, `porchr.setup.close(id)` (Esc: remembers nothing).

While it is open every key goes to it and the mouse is ignored. An answer is taken only for the window fully shown in the last frame and only from your key. The first answer after a key the window didn't take, or a key before it fully showed, is refused (digits only pick and don't clear this; ↑↓ do). A window opened by a plugin or timer, and the permission page after picking the keymap, also wait 0.3 s. Answering the keymap page keeps the answer in the core. porchr-ui reloads the plugins (`porchr.reload()`) only when the picked plugin differs from the one loaded now and `--plugin` / `[ui] plugins` don't win (otherwise it only says so); then it shows the permission page on a first run.

### Notifications

porchr-ui keeps notifications (level, how long they stay, the last 200).

- `porchr.notify(msg, level?)`: `"info"` (default), `"warn"`, `"error"` show in the notification window; `"debug"` only goes to the history. An unknown level is an error.
- `porchr.notify.history()` → `{ {id, level, msg, ttl_ms, age_ms} }`, oldest first (`ttl_ms` is 0 for history-only ones). Desktop notifications sent with `porchr.desktop_notify` are in it as `debug` lines.
- `porchr.notify.claim(id)`: this plugin shows it. A live notification no plugin claims is shown by porchr-ui without a window (at the end of the minimal status line, or of the bottom row).

### Completion menu, search line, which-key window

- `porchr.completion()` → nil or `{ rev, kind = "slash"·"word"·"file", items = { {label, matched (1-based characters), source = "input"·"history"·"body", source_label, hint, desc, aliases, via_alias, skill, porchr (a command porchr handles: `porchr.slash.register`)} }, selected (1-based), top (1-based), max_rows, mid (skills only, in the middle of text), dir (base folder of the CLI's file candidates from an older core, when it isn't the session folder. Candidates from the current core have no `dir`: their `label` is relative to the session folder or the shape that was asked. A file candidate's `label` is what the list shows; picking it inserts the path the core gave, which is absolute when the shell is in another folder or a turn is running), docs = nil | { scroll }, keyword_width, anchor = nil | { row, col, first_row, input = {row, col, width, height} } }`. porchr-ui works out `anchor` (the terminal cursor cell in the input box) for this frame before drawing.
- `porchr.cmdline()` → nil or `{ rev, prompt = "/"·"?", text, cursor (byte), found = nil | {index, total, wrapped}, incsearch }`.
- `porchr.completion.claim(rev, win)`, `porchr.cmdline.claim(rev, win)`: that window shows the current `rev` (it grows whenever what is shown changes). If the window that claimed the current `rev` doesn't show, porchr-ui draws a minimal one (the menu: selected row reversed, matched letters bold, no docs window). A window that claimed an older menu isn't drawn. The terminal cursor set by the search line's window is used even without focus while the search line is open (where an input method composes).
- `porchr.keys.pending()` → nil or `{ prefix, items = { {key, desc, group} } }` after a leading key and `timeoutlen` (or the marks while waiting for a mark). There is no minimal which-key window: the keys work the same without one.

The keys of these three stay porchr-ui's (completion keys are `completion.*` actions). The search line takes keys itself, without keymaps: letters, BS and Ctrl+H (on an empty line they close it), Alt+BS and Ctrl+W, Ctrl+U, Del, ←→, Home and Ctrl+B, End and Ctrl+E, ↑↓ and Ctrl+P/N (earlier searches), Enter (search; an empty line repeats the last one), Esc and Ctrl+C (close and go back). It doesn't turn Hangul jamo into English keys.

### Windows without a minimal version

List windows, the session picker, session search, rename, folder picker and adopt windows have no minimal version: they open only from your key, do nothing by themselves, and what they do can be undone. Without a plugin their keys say no plugin registers them.

## Conversation decoration hooks

porchr-ui draws the conversation text (agent text, Markdown, tool results). Plugins change four decorations around it, the welcome text of a tab without a session and the start screen.

### `porchr.transcript.decorate(kind, fn)`

`fn(ctx)` returns chunks (or a list of lines for `tool_summary`, `welcome`, `start` and `start_title`), or nil for porchr-ui's default. `fn = nil` removes every hook of that kind. Later hooks of the same kind win; the same plugin setting one again replaces its own.

| Kind | Returns | ctx |
|---|---|---|
| `block_marker` | One line of chunks: the decoration at the start of a block's head line (wrapped lines are indented by its width; cut if over half the width) | `block` (`user`·`thought`·`tool`·`plan`·`permission`·`question`·`error`·`output`·`peer`·`message`·`prior`·`auto_continue`·`spec`) and the fields that block has: `open`, `nested`, `status`, `tool_name`, `tool_kind`, `variant`, `decided`, `state`, `live`, `failed`, `source` |
| `fold_summary` | One line: the text of a folded block's line (cut if too long) | `block = "thought"` (`chars`, `nested`) · `"output"` (`label`, `first`, `source`) · `"prior"` (`cli`, `lines`) · `"work"` (the whole folded Work line; empty text = default: `count` blocks, `tools`·`thoughts`·`messages` (messages in between)·`others` per kind, `running` the last Work of a running turn) |
| `tool_summary` | A list of lines under a folded tool block's head. A line is `"text"` or `{ chunk, …, cut = true? }`; with two or more chunks the first is a decoration (not searched or copied); `cut` cuts to one line instead of wrapping | `status`, `tool_name`, `tool_kind`, `title`, `first`, `image = {mime, bytes, width, height}`, `subagent = {name, tools, texts}`, `diff` |
| `turn_end` | One line: the turn-end line (wrapped if too long; error text stays porchr-ui's) | `stop_reason`, `is_error`, `errors` (count), `took_ms`, `at_ms`, `day` (today, `YYYY-MM-DD`) |
| `welcome` | The welcome window's lines (shaped like `tool_summary`, without `cut`). porchr-ui centers the block (horizontally, and a third of the way down), wrapping lines that don't fit; a first chunk of only spaces in a line of several chunks is kept as an indent (wrapping drops spaces at a line start), for example to center a title over the block. It is not a body buffer (no cursor, no search) | `launch_cwd` (where the first message starts a new session). Get key names with `porchr.keymap.lookup` inside the function |
| `start` | All lines of the start screen (title and menu, shaped like `welcome`), centered like `welcome` | `title` (the lines of the `start_title` hook, or `porchr`; text and highlight names only: a chunk's inline `style`, `anim` and `link` are not passed, so a theme colors its title with highlight names), `items` (the menu in order `{ key, label, action, available }`: the keys bound in the start screen window, `available` is false for Restore without a ui-snapshot), `launch_cwd`, `connected`, `restore` (a ui-snapshot can be restored), `default` (porchr-ui's lines) |
| `start_title` | The start screen's title lines (default `porchr`): a theme plugin changes only the title and the `start` hook gets it as `ctx.title` | `default` |

Every ctx has `default` (porchr-ui's look; returning it gives exactly the default line). Marker, folded-line and turn-end ctx also have `hl` (group name) and `icon` (icon name) when there is one.

- **The same ctx gives the same result.** A hook is called the first time a ctx is drawn and the result is cached (dropped after 64 frames unused). ctx doesn't depend on the screen width; wrapping and cutting are porchr-ui's. Setting or removing a hook clears the cache.
- An error shows a notice and removes that hook (the one set before it, or the default, takes over).
- Hooks run while drawing, so they only return text. Inside them `porchr.transcript.decorate` is an error, and queued actions and notifications are dropped (with one notice). Don't change windows or buffers or start timers or jobs there. `click` and `link` in returned chunks are ignored; `anim` draws its current frame.
- The raw view (`block.yank`) and the conversation text stay porchr-ui's.

## Pickers `porchr.ui`

porchr-ui leaves `porchr.ui` as an empty table. The default screen bundle sets `porchr.ui.select(items, opts, on_choice)` and `porchr.ui.input(opts, on_confirm)`, shaped like nvim `vim.ui` (its options are in the [porchr-code guide](https://github.com/porchr/porchr-code/blob/main/docs/guide.md), "Pickers"). A plugin loaded later can replace them, and every list window built on them changes with it. Without them they are nil: check before calling.

## Reloading `porchr.reload()`

After the calling function ends, porchr-ui finds the plugins again with the same arguments as at start (the first-run keymap answer is read again from the core) and loads them into a new Lua state. The old Lua state is dropped: windows, buffers, keymaps, modes, actions, timers, jobs, decoration hooks, plugin highlight groups and icon sets. The theme is chosen again as at start. What you were typing, the session, the conversation and porchr-ui's guarded windows (answer, confirm, first-run) stay, and their guards carry over. `porchr.reload()` called while loading does nothing.

## Utilities

### `porchr.str`

porchr-ui's text width rules (Hangul is two cells, a grapheme cluster is one unit):

| Function | Returns |
|---|---|
| `width(s)` | Width in cells |
| `truncate(s, w, tail = "…")` | Cut to `w` cells |
| `pad(s, w)` | Pad with spaces to `w` cells |
| `wrap(s, w)` | List of lines wrapped at `w` cells |
| `graphemes(s)` | List of grapheme clusters |
| `lower(s)`, `trim(s)` | Unicode lower case; trimmed (Lua's `string.lower` and `%s` are ASCII only) |
| `nfc(s)` | Unicode NFC (to compare decomposed Hangul folder names with typed text) |

### `porchr.fuzzy.filter(items, query, { key = "text" }?)`

porchr-ui's slash command filter: prefix matches, then substring, then scattered letters. `items` are strings or tables (matched on `key`); returns the matching items in that order. An empty query keeps all.

### `porchr.fs`

Read only (porchr never creates or changes your files). Paths are taken as given (expand `~` and relative paths yourself).

| Function | Returns |
|---|---|
| `realpath(path)` | The real absolute path, or nil |
| `is_dir(path)` | Whether it is a folder (follows links) |
| `dir(path)` | `{ {name, dir}, … }` by name (`name` as on disk, possibly NFD; `dir` follows links; no `.` `..`), or nil and a reason |

### `porchr.markdown.lines(text, width, base?)`

Draws Markdown the way the conversation pane does: a list of lines, each `{ {text, style table}, … }` with colors resolved by the current theme. `base` is a style table under everything.

### `porchr.desktop_notify(title, body?)`

Sends a terminal notification. The plugin decides when and what; porchr-ui decides how (`[ui] notify`: a bell, OSC 9, OSC 777, or off) and wraps it inside tmux. With the bell no text is written. Control characters are removed, `;` becomes `,`, and each text stops at 200 characters. porchr-ui itself sends none: turn-end and answer-wait notifications come from a screen plugin (porchr-code's `notify`), which reads `porchr.state().notify`. Each call also leaves one `title: body` line at the history level (`debug`: no notice window) in the notification history (`porchr.notify.history()`, list window `notify.history`), even with `[ui] notify = "off"` and twice if called twice: a missed desktop notification can be found again inside porchr.
