# Decisions

The port follows the C original wherever behaviour is observable. This file lists the
places where it does not, and the reasons.

## Architecture

- **Full rewrite, not an FFI bridge.**
  - rust-anything `analyze` suggested a C-ABI bridge, unit by unit (see ANALYSIS.md).
  - Most of the C code is Win32 UI glue: RichEdit messages, window procedures, GDI.
    That code cannot be bridged usefully.
  - The pure-logic units (json_format.c, syntax.c, the edit operations) are small enough
    to port whole.
  - Their behaviour is pinned by `tests/differential.rs`. It compiles the original C files
    and compares results byte for byte (1676 JSON and 1680 highlighting comparisons).
- **GUI: eframe/egui (glow) with a custom editor widget** instead of a RichEdit control.
  - It is pure Rust, builds for `x86_64-pc-windows-gnu` and MSVC, handles per-monitor DPI,
    and can be tested on Linux CI.
  - All behaviour lives in `core::app::App`, so the GUI is a thin layer and the logic is
    covered by unit and E2E tests.
- **Text model**:
  - The buffer is a `ropey` rope with char indices.
  - Line breaks are `\n` internally. The detected ending (CRLF default, LF, CR) is restored
    on save.
  - "length" counts a line break as one character. RichEdit counted `\r` as one, so
    numbers match for CRLF files.
- `#![forbid(unsafe_code)]` applies to the whole crate.

## Deviations from the original (intentional)

- **Ctrl+D**:
  - The C accelerator always duplicated the line, which made the multi-cursor "select
    next occurrence" code unreachable.
  - Now Ctrl+D duplicates the line when nothing is selected and selects the next
    occurrence when there is a selection. Both are also in the Edit menu.
- **Toggle comment**: works over every selected line. CSS and HTML/XML also get the closing
  `*/` or `-->`; the original left the comment unclosed.
- **Zoom**: scales the chosen font. The original's zoom reset the font to Consolas 16px.
  Zoom is stored in the session as an extra `zoom` key, which the C version ignores.
- **Session file**: proper UTF-8 JSON. The original dropped non-ASCII characters in paths.
- **Encodings**: UTF-16 LE/BE (with BOM) are detected and preserved. UTF-8 files without a
  BOM are saved without one; the original always wrote a BOM. New files still get a BOM,
  like the original. Bytes that are not valid UTF-8 are read as Windows-1252 (ANSI).
- **Safe save**: the file is written to a temp file in the same folder and then renamed;
  permissions are kept.
  - A read-only preview can't be saved.
  - A partially loaded file can't be saved until F5 has loaded all of it. This prevents
    truncating the file on disk; the original would have saved the truncated text.
- **Binary files**:
  - The original's `IsBinaryFile` and `IsKnownBinaryExtension` existed but were never
    called.
  - The port asks before opening binary content, as it already did for Excel files (same
    Indonesian warning text).
- **Mmap mode** (over 50 MB) is a read-only 512 KB preview, like the 10–50 MB mode. The
  original's memory-mapped view was also read-only.
- **Vim**:
  - In Normal and Visual mode, with the editor focused, Ctrl+D/U/R go to Vim (half page,
    redo). Ctrl+F stays Find.
  - `:q` on the last tab leaves an Untitled tab (parity: the original never closed the
    window from vim).
  - Mode labels are the same as `GetVimModeName`.
- **Ctrl+Shift+V (Vim toggle)**:
  - egui-winit turns any Ctrl+V chord into a Paste event and sends no key event. The
    toggle is therefore recognised from that Paste event while Ctrl+Shift are held, and
    the paste is dropped.
  - If the clipboard holds no text, winit sends nothing, and only View > Vim Mode works.
- **Fonts**:
  - On Windows, fonts are loaded from `%WINDIR%\Fonts` and the per-user font folder:
    Consolas, Cascadia Mono/Code, Courier New, Lucida Console. The UI uses Segoe UI, with
    Segoe UI Symbol and Microsoft YaHei as fallbacks.
  - The Font dialog lists the monospace fonts that are found, plus the built-in Hack font.
- **Tab indent** inserts a real tab character, like `EditIndent`. Unindent removes a tab
  or up to 4 spaces.
- **Command line** accepts several files plus `--no-session`, `--help` and `--version`.

## Bugs found while porting

- The first keyword tables were generated with a script that cut multi-line C arrays
  short. The differential test caught it (SQL `NULL` was not highlighted), and the tables
  were regenerated from the full arrays.
- In Vim, `f`/`t` were cancelled straight away by the generic "no motion" path. The
  vim tests caught this, and it is fixed.
