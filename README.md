# porchr-ui

English · [한국어](README.ko.md)

porchr-ui is the terminal UI of [porchr](https://github.com/porchr/porchr). It attaches to the porchr core, which runs coding agent CLIs without their own UI, and draws every agent's conversation in one shape. The agents are Claude Code, Grok, Antigravity and, as a trial, Codex.

**porchr-ui is the engine:** it draws the conversation and the input text. The screen around them (layout, session tree, status lines, answer pane, pop-up windows, theme) comes from the screen bundle [porchr-code](https://github.com/porchr/porchr-code), and the keys from one control plugin: nvim-style [porchr-nvim](https://github.com/porchr/porchr-nvim) (the default) or porchr-code's normal controls (Claude Code-like, without modes).

## Install

[Installing porchr](https://github.com/porchr/porchr#install) installs porchr-ui, porchr-nvim and porchr-code, turned on.

To build from source, clone the four repositories side by side (porchr-ui uses the core's crates from `../porchr`; its tests read `../porchr-nvim` and `../porchr-code`). Rust 1.85 or later.

```sh
git clone https://github.com/porchr/porchr
git clone https://github.com/porchr/porchr-ui
git clone https://github.com/porchr/porchr-nvim
git clone https://github.com/porchr/porchr-code
cd porchr-ui
cargo build && cargo test
```

## Running it

```sh
porchr ui [SESSION] [OPTIONS]
```

`porchr ui` runs `porchr-ui` and passes the arguments through (`porchr-ui --help` lists them). If the core isn't running, porchr-ui starts it.

| Argument | What it does |
|---|---|
| `SESSION` | Session id to attach to (the first 4+ characters if unique) |
| `--cwd <folder>` | Working folder of a new session started from the welcome screen (default `.`) |
| `--plugin <folder\|file.lua>` | Load this Lua plugin (may be repeated) |
| `--no-keymap` | Don't load the control plugin: built-in keymap |

Without a session, porchr-ui opens the start screen: `f` find sessions, `c` find canvases, `s` Restore (the tabs and windows left when porchr-ui last closed in this folder), `r` recent sessions, `n` new session (type the first message), `/` search session text, `e` session tree, `q` quit.

The keys come from your control plugin: see [porchr-nvim](https://github.com/porchr/porchr-nvim) and [porchr-code](https://github.com/porchr/porchr-code) (normal controls).

## Settings

- `~/.config/porchr/config.toml`: porchr-ui reads `lang` at the top and the `[ui]` table. All keys: [config reference](https://github.com/porchr/porchr/blob/main/docs/config.md)
- `~/.config/porchr/init.lua`: read after the plugins, so it wins. Example: `porchr.keymap.set("normal", "Q", "agent.cancel", "Stop turn")`

Inside tmux, add these lines for images, desktop notifications, Cmd+V screenshots and links the terminal opens (the last line is for Ghostty; for another terminal use its `TERM`). porchr runs without them. All lines for tmux and Ghostty: [Recommended settings at a glance](docs/guide.md#recommended-settings-at-a-glance).

```
set -g allow-passthrough on
set -g focus-events on
set -as terminal-features ',xterm-ghostty:hyperlinks'
```

## More

- [Full guide](docs/guide.md): screen layout, built-in keys, every feature, terminals and tmux, how plugins are found
- [Plugin API](docs/plugin-api.md) (plugin API 3; it may change until it is declared stable)
- [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md)

## License

Apache-2.0. See [LICENSE](LICENSE). Code taken from Neovim·Vim: [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
