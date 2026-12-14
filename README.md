# XNote (Rust)

A Rust port of [dwirx/xnote](https://github.com/dwirx/xnote), the lightweight Win32 text
editor, built Windows-first. It keeps the original's features, shortcuts, file formats,
session and settings files, and adds safe saving, Unicode-correct session files and
UTF-16 support.

## Features

- **Tabs**: up to 32. Drag a tab title to reorder, or right-click and choose **Move Left** or
  **Move Right**. Hold the drag near an edge to scroll the tab bar, or press Esc to cancel.
  The order of saved files is restored with the session. Ctrl+Tab and Ctrl+Shift+Tab cycle,
  Ctrl+1..9 jump, and middle-click closes a tab.
- **Syntax highlighting** for 20 languages, with the same keyword tables and tokenizer as
  the C version (checked against it by the differential test).
- **Line numbers**: absolute or relative (Ctrl+L).
- **Editing**: word wrap (Alt+Z), zoom 50–300% (Ctrl +/-/0, Ctrl+wheel), and a font
  dialog (Consolas 11 by default).
- **12 themes**: Light, Dark, Tokyo Night / Storm / Light, Monokai, Dracula, One Dark, Nord,
  Gruvbox Dark, Everforest Dark / Light.
- **Vim mode** (Ctrl+Shift+V):
  - Modes: Normal, Insert, Visual, V-LINE, Command and Search.
  - Counts, operators `d c y > <`, and text objects (`iw aw i" a( …`).
  - Motions: `f t ; , % * #`.
  - Ex commands: `:w :q :wq :e :tabnew :set nu/rnu/wrap`.
- **Find / Replace** with match case, whole word, and an option to stop at the document edge
  instead of wrapping around (Ctrl+F, Ctrl+H, F3, Shift+F3). **Go to
  line or column** with Ctrl+G. Enter `42` for the start of line 42 or `42:7` for its seventh
  character position (columns start at 1 and stop at the end of the line).
- **Multi-cursor**:
  - Alt+Click adds a cursor.
  - Alt+Shift+drag makes a column selection.
  - Ctrl+D with a selection selects the next occurrence.
- **JSON**: Format (Ctrl+Shift+J, 4 spaces) and Minify. Auto-format on save is optional.
- **Line operations**: duplicate (Ctrl+D), delete (Ctrl+Shift+K), move (Alt+Up/Down),
  toggle comment (Ctrl+/), indent and unindent.
- **Large files**:
  - Under 2 MB: opens normally.
  - 2–10 MB: partial load (512 KB, then F5 loads +1 MB).
  - 10–50 MB: read-only preview.
  - Over 50 MB: read-only preview.
- **Files**:
  - Drag & drop.
  - Recent files.
  - Excel and binary files ask before opening.
  - The line ending (CRLF / LF / CR) and encoding (UTF-8, UTF-8 BOM, UTF-16 LE/BE, ANSI)
    are detected and preserved.
- **Session**: open tabs, cursor, scroll and view options are saved every 5 s and on exit,
  then restored on start.

Press F1 in the app for the full shortcut list.

## Files

| What | Windows | Linux / macOS |
| --- | --- | --- |
| Settings | `%APPDATA%\XNote\xnote_settings.json` | `~/.config/XNote/` (macOS: `~/Library/Application Support/XNote/`) |
| Session | `%LOCALAPPDATA%\XNote\xnote_session.json` | `~/.local/share/XNote/` |

Set `XNOTE_HOME` to keep both files in one folder (portable mode). The JSON keys are the
same as the C version's, so existing session and settings files carry over.

## Download

Prebuilt binaries are on the [Releases](https://github.com/podsni/xnote-rs/releases) page:

| Platform | File |
| --- | --- |
| Windows 10/11 x64 | `xnote-windows-x64-msvc-<version>.zip` |
| Linux x64 | `xnote-linux-x64-<version>.tar.gz` |

- **Windows**:
  1. Download the `.zip` and, optionally, check it with `Get-FileHash`.
  2. Extract it.
  3. Double-click `xnote.exe`, or run `xnote.exe file.txt` from a terminal.
  4. Settings go to `%APPDATA%\XNote`, and the session goes to `%LOCALAPPDATA%\XNote`.
- **Linux**: extract the archive and run `./xnote`. You need X11 or Wayland with OpenGL.

## Build

```
cargo build --release                 # target/release/xnote(.exe)
cargo test                            # unit, integration, E2E, differential
```

To cross-compile the Windows executable from Linux:

```
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
# target/x86_64-pc-windows-gnu/release/xnote.exe  (GUI subsystem, icon and version info embedded)
```

Release builds on Windows use the GUI subsystem (no console window), like the original
`-mwindows` build. Command line: `xnote [--no-session] [FILE]...`, `--help`, `--version`.

## Layout

- `src/core/`: all editor logic, with no GUI dependency and fully unit-tested:
  - `editor`: rope buffer, selections, undo, multi-cursor, find/replace, line ops.
  - `vim`, `syntax`, `json`, `fileio`, `config` (session/settings), `theme`, `layout`.
  - `app`: tabs, documents, status bar and window title.
- `src/gui/`: the eframe/egui front end:
  - `view`: the editor widget.
  - `mod`: menus, tab bar, dialogs, shortcuts and session autosave.
  - `fonts`: system font discovery.
  - `cli`: command-line parsing.
- `tests/`:
  - `app_e2e.rs`: the end-to-end application model.
  - `vim.rs`.
  - `cli.rs`: runs the real binary.
  - `differential.rs`: compiles the original C `json_format.c` and `syntax.c` and
    compares output byte for byte.
- `rust/`: migration notes. `ANALYSIS.md` is the rust-anything report, `MAP.md` maps C to
  Rust, and `DECISIONS.md` covers deviations and design choices.

## License

MIT, like the original XNote. See `LICENSE`.
