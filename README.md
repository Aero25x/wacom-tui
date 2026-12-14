<div align="center">

# wacom-tui

**Your graphics tablet, finally useful on Hyprland.**
Map the ExpressKeys and the touch ring, per app. Point the pen at the monitor you are working on.
All from a fast terminal UI, with a tiny background daemon.

`Rust` · `~1.4 MB binary` · `no drivers` · `MIT` · `fully open source`

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/rust-1.80%2B-orange)
![Hyprland](https://img.shields.io/badge/Hyprland-Wayland-58E1FF)
![Platform](https://img.shields.io/badge/platform-Linux-lightgrey)

</div>

---

## Why

Linux has no official Wacom control panel. The kernel driver and libinput already deliver your tablet's
buttons and ring, but Hyprland does not let you bind them. **wacom-tui closes that gap** without kernel
modules, X11 tools or a heavy GUI.

## What you get

- **A drawn tablet in your terminal.** Your keys, the ring and the pen surface. Press a key on the tablet and it lights up.
- **HotKey Palette.** Ready-made key sets for Krita, GIMP, Inkscape, Blender, browsers and video editing, installed with one click.
- **Keys and ring to anything.** A shortcut (`ctrl+shift+z`) or a shell command (`!notify-send hi`).
- **Per-app profiles.** Krita gets its own keys, your browser gets scrolling. A profile only overrides what it sets.
- **Ring speed in the UI**, per profile: from 6 to 72 presses per turn.
- **Area mapping you can see.** Choose the monitor, keep its aspect ratio (circles stay round), shrink the area for precision, left-handed mode, mouse mode.
- **Active monitor mode.** The tablet always controls the monitor that has focus and follows it when focus moves.
- **Fast and light.** The daemon sleeps until you press something. It talks to Hyprland's socket directly: no `hyprctl` process per press. Focus changes are applied in about 25 ms.
- **Safe by design.** The pad is only read, never grabbed. A broken config never overwrites your file. Builds run in a locked-down container.

```
┌ wacom-tui ──────────────────────────────────────────────────────────────┐
│ 1 Tablet | 2 Devices | 3 HotKey Palette | 4 Help                        │
└─────────────────────────────────────────────────────────────────────────┘
┌ Wacom Intuos Pro M  224 x 148 mm ──────────┐┌ Keys · profile default ────┐
│ ┌────────┐  ┌──────────────────────────┐   ││ ▶ Key 1  ctrl+z            │
│ │ ctrl+z │  │░░░░░░░░░░░░░░░░░░░░░░░░░░│   ││   Key 2  ctrl+shift+z      │
│ ├────────┤  │░░ MAPPED TO HDMI-A-1 ░░░░│   ││   ...                      │
│ │   b    │  │░░ 224 x 126 mm ░░░░░░░░░░│   ││   Ring CW   Down           │
│ ├────────┤  │░░░░░░░░░░░░░░░░░░░░░░░░░░│   ││   Ring CCW  Up             │
│ │  (◯)   │  └──────────────────────────┘   ││   Ring speed  36 per turn  │
│ └────────┘   ring in the middle             │├ Area mapping ──────────────┤
└─────────────────────────────────────────────┘│ Output  ‹ active monitor › │
                                               └────────────────────────────┘
```
*An illustration, not a real screenshot.*

## Screens

| Screen | What it is |
|---|---|
| **1 Tablet** | your tablet drawn in the terminal: keys, ring, pen area. Everything is edited here |
| **2 Devices** | detected tablets, permissions, Hyprland and daemon status |
| **3 HotKey Palette** | ready-made key sets, installed with one click (see below) |
| **4 Help** | the cheat sheet, and who made this |

## Install

**Arch Linux (AUR)**, once published:

```bash
yay -S wacom-tui-git      # or wacom-tui-bin for the prebuilt binary
```

**Prebuilt binary:** download the tarball from [Releases](https://github.com/Aero25x/wacom-tui/releases),
check it against the `.sha256` file, then `install -Dm755 wacom-tui ~/.local/bin/wacom-tui`.

**From source.** You need Docker (the build runs inside a container, never on your host toolchain) and Hyprland.

```bash
git clone https://github.com/Aero25x/wacom-tui.git && cd wacom-tui
scripts/dev.sh fetch                      # download dependencies (network on)
scripts/dev.sh build                      # build offline in a hardened container
install -Dm755 target/release/wacom-tui ~/.local/bin/wacom-tui
```

Prefer your own toolchain? `cargo build --release --locked` works too (Rust 1.80+).

Your user must be in the `input` group to read the pad (log in again after adding it).
Check everything with `wacom-tui doctor`.

Start the daemon at login, in your Hyprland config:

```ini
exec-once = wacom-tui daemon
```

Or press **`D`** inside the TUI to start it right now.

## Works with

Any tablet the kernel `wacom` driver and libinput support (Intuos, Intuos Pro, Cintiq, One by Wacom and similar).
Needs Hyprland (it uses Hyprland's IPC socket for focus and monitors). Tested on Arch Linux / Omarchy.
Other Wayland compositors are not supported yet. Issues and PRs with your tablet model are welcome.

## Quick start

1. Run `wacom-tui`. Press a key on the tablet: the matching row lights up.
2. Press **`L`** once and press your keys from top to bottom, so the drawing matches your tablet
   (ring center button first, `Enter` if there is none).
3. Select a key, press **`Enter`**, type `ctrl+z`, `Enter`. Or press **`p`** for a ready-made key set.
4. Press **`n`** to add a profile for an app that is open now (for example `brave-browser`), then set its ring to `Down` and `Up` for scrolling.
5. Pick an **Output** in *Area mapping*, then press **`a`** to apply.
6. Short on time? Open **3 HotKey Palette**, click a set for your app, click **Install**. Done.

## Ready-made key sets: the HotKey Palette

```
┌ HotKey Palette: pick a set ─────────┐┌ Krita ───────────────────────────────────┐
│ ▶ Krita  [~] 6/10                   ││ brush and eraser together, mirror canvas │
│   Drawing basics  [ ]               ││ Goes to: profile krita                   │
│   GIMP  [x] installed               ││ Key 1   ctrl+z          already set      │
│   Inkscape  [ ]                     ││ Key 2   ctrl+shift+z                     │
│   Blender  [ ]                      ││ Key 3   b               yours: e, kept   │
│   Browser: read and scroll  [ ]     ││ ...                                      │
│   Video editing (J K L)  [ ]        ││ ┌──────────────────────────────────────┐ │
│                                     ││ │    Install to profile krita          │ │
└─────────────────────────────────────┘│ └──────────────────────────────────────┘ │
                                       └──────────────────────────────────────────┘
```
*An illustration, not a real screenshot.*

Open screen **3, HotKey Palette** (or press **`p`**). Click a set (or move with `↑↓`) to see every key it sets,
then click **Install** (or press `Enter`). Each set shows whether it is already installed.
It fills only the **empty** inputs of the profile (an app profile is created for you), so nothing you set is
overwritten, and where you already have something different the preview says `yours: ..., kept`.
Keys are listed top to bottom and follow your taught layout. Mouse clicks need a terminal that reports the mouse
(most do); everything also works from the keyboard.

| Set | Keys 1-8 | Ring |
|---|---|---|
| Drawing basics (any app) | undo, redo, brush `b`, eraser `e`, hand `space`, zoom out, zoom in, fit | brush size `[` `]` |
| Krita | undo, redo, `b`, `e`, mirror `m`, reset rotation `5`, zoom out, save | brush size |
| GIMP | undo, redo, paintbrush `p`, eraser `shift+e`, swap colors `x`, fit image, zoom out, zoom in | brush size |
| Inkscape | undo, redo, select `s`, node `n`, pen `b`, fit page `5`, duplicate, save | zoom |
| Blender | undo, redo, `Tab`, grab `g`, rotate `r`, scale `s`, delete `x`, frame selected | zoom |
| Browser | back, forward, new tab, close tab, reopen tab, reload, previous tab, next tab | fast scroll |
| Video editing | undo, redo, `j`, `k`, `l`, play, mark in `i`, mark out `o` | frame by frame |

These are starting points, not a verdict on what everybody uses. They follow the common advice for tablet
shortcuts (group related tools such as brush and eraser, keep undo and redo close, put brush size or zoom on the
ring) and each program's default shortcuts. Check them against your own keymap and change what you like.

## Keys in the TUI

| Key | Does |
|---|---|
| `↑ ↓` / `j k` | move between keys, ring and settings |
| `Enter` | edit the key; on a setting, change it |
| `← →` / `h l` | on a key: switch profile. On a setting: change the value. On *Ring speed*: slower / faster |
| `d` | clear the key (reset ring speed) |
| `n` / `x` | new app profile (from open windows) / remove the current one |
| `p` or `3` | open the HotKey Palette: ready-made key sets, one click to install (only fills empty keys) |
| `L` | teach where your physical keys are |
| `D` | start the daemon now |
| `a` | apply the area settings to the tablet and keep them applied |
| `E` / `R` | export a `hyprland.conf` snippet / reset the tablet settings |
| `r` | reload the config from disk |
| `Tab`, `1 2 3 4` | switch screens |
| `q` | quit |

## Actions

| You type | It does |
|---|---|
| `ctrl+z`, `ctrl+shift+z`, `alt+Left` | a shortcut sent to the focused window |
| `bracketleft`, `Down`, `Next`, `F5` | one key, xkb names (`[` `]` `-` `=` are understood too) |
| `!notify-send hi` | a shell command (anything after `!`) |
| `!hyprctl dispatch focusmonitor +1` | jump to the next monitor from a pad key |

Modifiers: `ctrl` `shift` `alt` `super`. Shortcuts go to the focused window through Hyprland's `sendshortcut`.

## Commands

```
wacom-tui              the TUI
wacom-tui daemon [-v]  background service (-v logs every press and action)
wacom-tui doctor       check devices, permissions, Hyprland, daemon, config
wacom-tui devices      list detected tablet devices
wacom-tui path         print the config file path
```

## Config

`~/.config/wacom-tui/config.toml`. The TUI writes it for you; edit by hand if you like.
The daemon reloads it within 2 seconds.

```toml
[buttons]                  # the default profile, used everywhere
BTN_0 = "ctrl+z"
BTN_1 = "ctrl+shift+z"
RING_CW = "bracketright"
RING_CCW = "bracketleft"

[apps.brave-browser]       # lowercase window class (see `hyprctl clients`)
RING_CW = "Down"
RING_CCW = "Up"

[tablet]                   # applied by the daemon only when manage = true
manage = true
output = "@active"         # "", a monitor name like "DP-2", or "@active" (follows focus)
keep_aspect = true
area_percent = 100
left_handed = false
relative = false

[ring]
step = 6                   # ring positions per press (72 per turn): lower = faster
[ring.apps]
brave-browser = 2

[layout]                   # taught with L
slots = ["BTN_0", "BTN_1", "BTN_2", "BTN_3", "BTN_4", "BTN_5", "BTN_6", "BTN_7"]
center = "BTN_8"
```

## How it works

```
 pad (evdev, read only) ──► daemon ──► Hyprland socket: sendshortcut → focused window
                              ▲   ▲
        config.toml ──────────┘   └── Hyprland events: focus, window, reload, monitors
                              │
 TUI (edits config, draws the tablet, applies area settings)
```

Modules: `presets` holds the ready-made key sets, `device` finds tablets in `/proc/bus/input/devices`, `evdev` reads the pad, `ring` turns the touch ring
into steps, `action` parses shortcuts, `config` is the TOML file, `hypr` talks to Hyprland, `tablet` and `area`
compute the mapping, `daemon` ties it together, `app` and `ui` are the TUI.

## Troubleshooting

| Problem | Fix |
|---|---|
| `cannot read /dev/input/eventN` | add your user to the `input` group, log in again |
| Keys do nothing | the daemon is not running: press `D` or add the `exec-once` line. `wacom-tui daemon -v` shows every press |
| Profile does not apply | the class does not match. `-v` prints the class it saw; use `hyprctl clients` |
| Drawing does not match your keys | press `L` and teach the layout |
| Ring direction is reversed | swap the two ring actions |
| Area looks wrong after Hyprland reload | the daemon re-applies it; check `wacom-tui doctor` |

## Limits (honest list)

- Hyprland only: shortcuts and tablet settings go through its IPC.
- Developed and tested on a **Wacom Intuos Pro M**. Other Wacom, Huion, XP-Pen pads are detected and should work, but are untested.
- Pen side buttons are handled by Hyprland and your apps, not by this tool.
- Real mouse-wheel scrolling is not possible through `sendshortcut`; the ring sends arrow or page keys instead.
- The default key layout follows libwacom's map for Intuos Pro. Other models: use `L`.

## Development

Everything runs in a digest-pinned, non-root, read-only, capability-free container; tests and builds run offline after `fetch`.

```bash
scripts/dev.sh test       # unit tests and UI smoke tests
scripts/dev.sh build      # release binary
```

Dependencies are kept to four well-known crates: `ratatui`, `serde`, `serde_json`, `toml`.
`Cargo.lock` is committed; review its diffs.

## Open source

This project is **fully open source** under the [MIT license](LICENSE). Read it, fork it, change it however you
need, ship your own version. Pull requests and ideas are welcome.

## About the author

Made by **Aero25x**, an indie maker building apps and SaaS.

- Site: https://just-aero.com
- X: https://x.com/aero25x
- YouTube: https://www.youtube.com/@aero25x
- GitHub: https://github.com/Aero25x
- Telegram: https://t.me/just_aero_official
