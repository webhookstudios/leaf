# Leaf

*Part of the Sedge family of webhookstudios apps.*

Simple sticky notes for your desktop, on Windows, Mac and Linux. Each note is its own window you can drag, resize, recolor and keep on top. Everything saves as you type.

![Leaf notes](docs/screenshot.png)

## Features

- Unlimited notes, each in its own borderless window
- Name your notes with a title, and double-click the header to roll a note up to just its title bar
- Format just the words you select: bold, underline, and bigger or smaller text, from a pop-up with cut, copy and paste
- A grab bar that appears when you hover the left edge and only moves the note
- Snaps to screen edges and corners (no accidental full-screen tiling)
- 7 pastel colors, adjustable text size, and any font on your computer for each note
- "Keep on top" pin
- Saves text, title, place, size, color, pin and rolled-up state as you go, and right away on logout or shutdown
- One copy at a time: opening Leaf again brings your notes forward
- Starts at login (switch it off in any note's menu)
- A theme for Leaf's menus and windows, shared with the other Sedge apps

## Download

| System | File |
| --- | --- |
| Windows 10 and 11 | `Leaf-<version>-windows-x64-setup.exe` |
| Mac (Apple silicon and Intel, macOS 11+) | `Leaf-<version>-mac-universal.dmg` |
| Linux (Ubuntu 22.04 or newer, and similar) | `leaf_<version>_amd64.deb` |

Get them from the [latest release](https://github.com/webhookstudios/leaf/releases/latest).

On Linux:

```bash
sudo apt install ./leaf_2.0.0_amd64.deb
```

The Mac app isn't notarized yet: the first time, right-click Leaf in Applications and choose Open. On Windows, SmartScreen may ask you to confirm ("More info", then "Run anyway").

## Use

| Action | How |
| --- | --- |
| New note | `+` button, `Ctrl+N` (`Cmd+N` on Mac), or `leaf --new` |
| Move | Drag the grab bar on the left edge or the header; notes snap to screen edges and corners |
| Format words | Select text; a pop-up offers cut, copy, paste, **B**, <u>U</u>, A− and A+. Also `Ctrl+B` and `Ctrl+U` |
| Name a note | Click "Title" in the header (or right-click the header), type, press Enter |
| Roll up / unroll | Double-click the header |
| Resize | Drag the bottom-right corner |
| Color, font, text size, theme, start at login | ☰ menu |
| Delete note | ✕ button or `Ctrl+W` (asks first if it has text) |

## Where notes are kept

| System | Folder |
| --- | --- |
| Linux | `~/.local/share/leaf/notes.json` |
| Windows | `%APPDATA%\Leaf\notes.json` |
| Mac | `~/Library/Application Support/Leaf/notes.json` |

Leaf 2 reads and writes the same `notes.json` as Leaf 1.x, so moving up keeps every note, title and bit of formatting. Removing Leaf leaves your notes in place.

## Notes on Linux

Wayland doesn't let programs place their own windows, so Leaf's notes go through XWayland when it's there. That's what lets notes come back where you left them.

## Building

Needs Rust (stable).

```bash
cargo run -p leaf             # run it
cargo test -p leaf            # tests
./build-deb.sh                # Linux package in dist/
```

The Windows installer and Mac disk image are made by `.github/workflows/release.yml`.

Test mode: `LEAF_DATA_DIR` and `LEAF_CONFIG_DIR` point Leaf at other folders, and `LEAF_TEST` runs a script of steps (see `app/src/test.rs`).

## License

MIT. The Public Sans and Young Serif fonts built into Leaf are under the SIL Open Font License; `tools/make-fonts.py` makes Leaf's copies of Public Sans.
