# C → Rust map

| Original (C) | Rust | Notes |
| --- | --- | --- |
| `main.c` (WinMain, WndProc, menus, accelerators, tabs, timers) | `src/main.rs`, `src/gui/mod.rs`, `src/core/app.rs` | Commands → `Cmd`; tab/document state → `App`/`Document`; 5 s autosave |
| `edit_ops.c` | `src/core/editor.rs` | Duplicate/delete/move line, comment, indent, go to line, word count; undo-aware |
| `multi_cursor.c/.h` | `src/core/editor.rs`, `src/gui/view.rs` | Alt+Click, Alt+Shift column, Ctrl+D; MAX_CURSORS = 100 |
| `vim_mode.c/.h` | `src/core/vim.rs` | Mode labels identical; more motions/operators |
| `syntax.c/.h` | `src/core/syntax.rs`, `src/core/keywords.rs` | Language ids identical (stored in session); verified by differential test |
| `json_format.c/.h` | `src/core/json.rs` | Parser, error texts, number formatting verified by differential test |
| `theme.c/.h` | `src/core/theme.rs`, `src/core/theme_table.rs` | 12 themes × 21 colours, all 252 values checked equal |
| `line_numbers.c` | `src/core/layout.rs`, `src/gui/view.rs` | Relative mode shows the absolute number on the caret line |
| `file_ops.c` | `src/core/fileio.rs`, `src/core/app.rs` | Encodings, large-file thresholds, Excel warning (Indonesian texts verbatim) |
| `dragdrop.c` | `src/core/fileio.rs` (`is_droppable`), `src/gui/mod.rs` | Same 39 extensions |
| `session.c/.h` | `src/core/config.rs`, `App::to_session/restore_session` | Same camelCase keys, version 2 |
| `settings.c` | `src/core/config.rs` (`Settings`) | Same keys; recent files capped at 10 |
| `statusbar.c` | `App::status`, `src/gui/mod.rs` | Same 8 parts and strings |
| `dialogs.c`, `notepad.rc` | `src/gui/mod.rs` | Find/Replace, Go To, Font, Help, About; same 26 file filters |
| `src/icons/xnote.ico`, version resource | `assets/`, `build.rs` (winresource) | |
| `installer/` (NSIS) | not ported | Ship the exe directly |
