//! The headless application model (`main.c`'s AppState plus the command handlers):
//! tabs, file commands, view options, JSON tools, status bar text and session handling.
//! The GUI is a thin layer over this, so every feature can be tested without a window.

use super::config::{self, FontSettings, Session, SessionTab, Settings, WindowState, MAX_TABS};
use super::editor::{Editor, Selection, UNDO_LIMIT_LARGE_FILE};
use super::fileio::{self, Encoding, FileMode, LineEnding, LoadError};
use super::json;
use super::syntax::{self, Language};
use super::theme::ThemeId;
use super::vim::{ScrollTo, Vim, VimCommand};
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "XNote";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ZOOM_MIN: i32 = 50;
pub const ZOOM_MAX: i32 = 300;
pub const ZOOM_STEP: i32 = 10;

/// One tab.
pub struct Document {
    pub editor: Editor,
    pub path: Option<PathBuf>,
    pub language: Language,
    pub line_ending: LineEnding,
    pub encoding: Encoding,
    pub file_mode: FileMode,
    pub total_size: u64,
    pub loaded_bytes: u64,
    /// First visible line (kept for the session file).
    pub scroll_line: usize,
    /// False when the file is too large for highlighting (256 KB / 5000 lines / non-normal mode).
    pub syntax_allowed: bool,
    saved_revision: u64,
    pub id: u64,
}

impl Document {
    pub fn untitled(id: u64) -> Self {
        let editor = Editor::new("");
        let rev = editor.revision();
        Document {
            editor,
            path: None,
            language: Language::None,
            line_ending: LineEnding::platform_default(),
            encoding: Encoding::Utf8Bom,
            file_mode: FileMode::Normal,
            total_size: 0,
            loaded_bytes: 0,
            scroll_line: 0,
            syntax_allowed: true,
            saved_revision: rev,
            id,
        }
    }

    pub fn is_modified(&self) -> bool {
        self.editor.revision() != self.saved_revision
    }
    pub fn is_untitled(&self) -> bool {
        self.path.is_none()
    }
    pub fn mark_saved(&mut self) {
        self.saved_revision = self.editor.revision();
    }
    /// Marks the document changed without editing it (session restore of a modified flag).
    pub fn mark_modified(&mut self) {
        self.saved_revision = self.editor.revision().wrapping_sub(1);
    }
    pub fn name(&self) -> String {
        match &self.path {
            Some(p) => fileio::display_name(p),
            None => "Untitled".into(),
        }
    }
    /// `UpdateTabTitle`: "name" or "name *".
    pub fn tab_title(&self) -> String {
        format!(
            "{}{}",
            self.name(),
            if self.is_modified() { " *" } else { "" }
        )
    }
    pub fn path_string(&self) -> String {
        self.path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
    pub fn can_load_more(&self) -> bool {
        self.file_mode == FileMode::Partial && self.loaded_bytes < self.total_size
    }
    fn is_blank_untitled(&self) -> bool {
        self.is_untitled() && !self.is_modified() && self.editor.is_empty()
    }
}

/// Status bar parts, in the original's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusBar {
    pub file_type: String,
    pub length: String,
    pub lines: String,
    pub position: String,
    pub line_ending: String,
    pub encoding: String,
    pub insert_mode: String,
    pub mode: String,
}

impl StatusBar {
    pub fn parts(&self) -> [&str; 8] {
        [
            &self.file_type,
            &self.length,
            &self.lines,
            &self.position,
            &self.line_ending,
            &self.encoding,
            &self.insert_mode,
            &self.mode,
        ]
    }
}

/// Results that need the user or the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Show the Open dialog.
    OpenDialog,
    /// Show Save As for the current tab (untitled document).
    SaveAsDialog,
    /// Ask "Save changes?" for this tab before closing it.
    ConfirmClose(usize),
    Message(String),
    Error(String),
    Scroll(ScrollTo),
    /// Large file opened: explain the mode.
    LargeFileInfo {
        mode: FileMode,
        size: u64,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum OpenOutcome {
    Opened { index: usize, mode: FileMode },
    AlreadyOpen(usize),
}

#[derive(Debug)]
pub enum OpenError {
    Load(LoadError),
    TooManyTabs,
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Load(e) => write!(f, "{}", e),
            OpenError::TooManyTabs => write!(f, "Maximum number of tabs ({}) reached.", MAX_TABS),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    /// Untitled: the caller must ask for a path and call `save_as`.
    NeedsPath,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CloseOutcome {
    Closed,
    /// The tab has unsaved changes.
    NeedsConfirm,
}

pub struct App {
    pub tabs: Vec<Document>,
    pub current: usize,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    pub relative_line_numbers: bool,
    pub syntax_highlight: bool,
    pub auto_format_json: bool,
    pub theme: ThemeId,
    pub font: FontSettings,
    pub zoom: i32,
    pub vim: Vim,
    pub settings: Settings,
    pub window: WindowState,
    session_dirty: bool,
    next_id: u64,
}

impl Default for App {
    fn default() -> Self {
        App::new()
    }
}

impl App {
    pub fn new() -> Self {
        App {
            tabs: vec![Document::untitled(1)],
            current: 0,
            word_wrap: false,
            show_line_numbers: false,
            relative_line_numbers: false,
            syntax_highlight: true,
            auto_format_json: false,
            theme: ThemeId::default(),
            font: FontSettings::default(),
            zoom: 100,
            vim: Vim::new(),
            settings: Settings::default(),
            window: WindowState::default(),
            session_dirty: false,
            next_id: 2,
        }
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn doc(&self) -> &Document {
        &self.tabs[self.current]
    }
    pub fn doc_mut(&mut self) -> &mut Document {
        &mut self.tabs[self.current]
    }
    pub fn mark_session_dirty(&mut self) {
        self.session_dirty = true;
    }
    pub fn take_session_dirty(&mut self) -> bool {
        std::mem::take(&mut self.session_dirty)
    }

    // ----- tabs ------------------------------------------------------------------------

    /// Ctrl+T / `AddNewTab`.
    pub fn new_tab(&mut self) -> Result<usize, OpenError> {
        if self.tabs.len() >= MAX_TABS {
            return Err(OpenError::TooManyTabs);
        }
        let id = self.id();
        let mut d = Document::untitled(id);
        if self.vim.enabled() {
            d.editor.overwrite = false;
        }
        self.tabs.push(d);
        self.current = self.tabs.len() - 1;
        self.session_dirty = true;
        Ok(self.current)
    }

    /// Ctrl+N / `FileNew`: clears the current tab. Returns NeedsConfirm when it has changes.
    pub fn file_new(&mut self, force: bool) -> CloseOutcome {
        if !force && self.doc().is_modified() {
            return CloseOutcome::NeedsConfirm;
        }
        let id = self.id();
        self.tabs[self.current] = Document::untitled(id);
        self.session_dirty = true;
        CloseOutcome::Closed
    }

    pub fn switch_to(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.current = i;
            self.session_dirty = true;
        }
    }
    pub fn next_tab(&mut self) {
        let n = self.tabs.len();
        self.switch_to((self.current + 1) % n);
    }
    pub fn prev_tab(&mut self) {
        let n = self.tabs.len();
        self.switch_to((self.current + n - 1) % n);
    }
    /// Ctrl+1..9: 0-based index; ignored when out of range.
    pub fn goto_tab(&mut self, i: usize) {
        self.switch_to(i);
    }

    /// Inserts a tab at its final index without changing the active document.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        let active = self.doc().id;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.current = self.tabs.iter().position(|d| d.id == active).unwrap();
        self.session_dirty = true;
    }

    /// Ctrl+W / `CloseTab`.
    pub fn close_tab(&mut self, i: usize, force: bool) -> CloseOutcome {
        if i >= self.tabs.len() {
            return CloseOutcome::Closed;
        }
        if !force && self.tabs[i].is_modified() {
            return CloseOutcome::NeedsConfirm;
        }
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            let id = self.id();
            self.tabs.push(Document::untitled(id));
            self.current = 0;
        } else if self.current > i || self.current >= self.tabs.len() {
            self.current = self.current.saturating_sub(1).min(self.tabs.len() - 1);
        }
        self.session_dirty = true;
        CloseOutcome::Closed
    }

    /// Indices of modified tabs (what Close All / Exit must ask about).
    pub fn modified_tabs(&self) -> Vec<usize> {
        (0..self.tabs.len())
            .filter(|&i| self.tabs[i].is_modified())
            .collect()
    }

    /// Close All Tabs. Without `force` it refuses while any tab is modified.
    pub fn close_all(&mut self, force: bool) -> CloseOutcome {
        if !force && !self.modified_tabs().is_empty() {
            return CloseOutcome::NeedsConfirm;
        }
        let id = self.id();
        self.tabs = vec![Document::untitled(id)];
        self.current = 0;
        self.session_dirty = true;
        CloseOutcome::Closed
    }

    /// Close Other Tabs.
    pub fn close_others(&mut self, keep: usize, force: bool) -> CloseOutcome {
        if keep >= self.tabs.len() {
            return CloseOutcome::Closed;
        }
        if !force && (0..self.tabs.len()).any(|i| i != keep && self.tabs[i].is_modified()) {
            return CloseOutcome::NeedsConfirm;
        }
        let kept = self.tabs.remove(keep);
        self.tabs = vec![kept];
        self.current = 0;
        self.session_dirty = true;
        CloseOutcome::Closed
    }

    /// Finds an open tab for `path` (`DragDrop_FindOpenFile`; case-insensitive on Windows).
    pub fn find_open(&self, path: &Path) -> Option<usize> {
        let want = normalize_path(path);
        self.tabs
            .iter()
            .position(|d| d.path.as_deref().map(normalize_path).as_deref() == Some(want.as_str()))
    }

    // ----- files -----------------------------------------------------------------------

    /// Opens a file: switches to it when already open, reuses a blank Untitled tab,
    /// otherwise opens a new tab. Excel and binary files fail with
    /// `LoadError::Excel`/`LoadError::Binary` unless `allow_binary`.
    pub fn open_path(&mut self, path: &Path, allow_binary: bool) -> Result<OpenOutcome, OpenError> {
        let path = absolute(path);
        if let Some(i) = self.find_open(&path) {
            self.switch_to(i);
            return Ok(OpenOutcome::AlreadyOpen(i));
        }
        let reuse = self.doc().is_blank_untitled();
        if !reuse && self.tabs.len() >= MAX_TABS {
            return Err(OpenError::TooManyTabs);
        }
        let loaded = fileio::load(&path, allow_binary).map_err(OpenError::Load)?;
        let id = self.id();
        let mut doc = Document::untitled(id);
        doc.editor.reset_text(&loaded.text);
        doc.language = syntax::detect_language(&path.to_string_lossy());
        doc.line_ending = loaded.line_ending;
        doc.encoding = loaded.encoding;
        doc.file_mode = loaded.mode;
        doc.total_size = loaded.total_size;
        doc.loaded_bytes = loaded.loaded_bytes;
        doc.editor.read_only = loaded.mode.is_read_only();
        if loaded.mode != FileMode::Normal {
            doc.editor.set_undo_limit(UNDO_LIMIT_LARGE_FILE);
        }
        doc.syntax_allowed = loaded.total_size < fileio::THRESHOLD_SYNTAX_OFF
            && doc.editor.line_count() < fileio::THRESHOLD_LINE_SYNTAX
            && loaded.mode == FileMode::Normal;
        doc.path = Some(path.clone());
        doc.mark_saved();
        let index = if reuse {
            self.tabs[self.current] = doc;
            self.current
        } else {
            self.tabs.push(doc);
            self.tabs.len() - 1
        };
        self.current = index;
        self.settings.add_recent(&path.to_string_lossy());
        self.session_dirty = true;
        Ok(OpenOutcome::Opened {
            index,
            mode: loaded.mode,
        })
    }

    /// Ctrl+S.
    pub fn save(&mut self, i: usize) -> std::io::Result<SaveOutcome> {
        let Some(path) = self.tabs[i].path.clone() else {
            return Ok(SaveOutcome::NeedsPath);
        };
        self.write_doc(i, &path)?;
        Ok(SaveOutcome::Saved)
    }

    pub fn save_current(&mut self) -> std::io::Result<SaveOutcome> {
        self.save(self.current)
    }

    /// Ctrl+Shift+S.
    pub fn save_as(&mut self, i: usize, path: &Path) -> std::io::Result<()> {
        let path = absolute(path);
        self.write_doc(i, &path)?;
        let d = &mut self.tabs[i];
        d.path = Some(path.clone());
        d.language = syntax::detect_language(&path.to_string_lossy());
        self.settings.add_recent(&path.to_string_lossy());
        self.session_dirty = true;
        Ok(())
    }

    fn write_doc(&mut self, i: usize, path: &Path) -> std::io::Result<()> {
        let auto_json = self.auto_format_json && fileio::is_json_file(path);
        let d = &mut self.tabs[i];
        if d.file_mode.is_read_only() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "This file is open in read-only preview mode and cannot be saved.",
            ));
        }
        if d.file_mode == FileMode::Partial && d.can_load_more() {
            return Err(std::io::Error::other(
                "Only part of this file is loaded. Press F5 until the whole file is loaded before saving.",
            ));
        }
        if auto_json {
            // Auto-format JSON on save; invalid JSON is saved as-is.
            if let Ok(pretty) = json::pretty_print(&d.editor.text(), json::EDITOR_INDENT, "\n") {
                if pretty != d.editor.text() {
                    let n = d.editor.len_chars();
                    let c = d.editor.cursor();
                    d.editor.replace_range(0..n, &pretty);
                    d.editor.set_cursor(c);
                }
            }
        }
        fileio::save(path, &d.editor.text(), d.line_ending, d.encoding)?;
        d.mark_saved();
        Ok(())
    }

    /// F5 "Load More".
    pub fn load_more(&mut self) -> Result<(), String> {
        let d = self.doc_mut();
        if d.file_mode != FileMode::Partial {
            return Err("Load More is only available for partially loaded files.".into());
        }
        if !d.can_load_more() {
            return Err("Entire file is already loaded.".into());
        }
        let path = d.path.clone().ok_or("No file")?;
        let (text, offset) =
            fileio::load_more(&path, d.loaded_bytes, fileio::LOAD_MORE_CHUNK, d.encoding)
                .map_err(|e| e.to_string())?;
        let was_modified = d.is_modified();
        d.editor.append_unrecorded(&text);
        d.loaded_bytes = offset;
        if !was_modified {
            d.mark_saved();
        }
        Ok(())
    }

    // ----- view options ------------------------------------------------------------

    pub fn toggle_word_wrap(&mut self) {
        self.word_wrap = !self.word_wrap;
        self.session_dirty = true;
    }
    pub fn toggle_line_numbers(&mut self) {
        self.show_line_numbers = !self.show_line_numbers;
        self.session_dirty = true;
    }
    /// Relative numbers imply line numbers, like the original.
    pub fn toggle_relative_numbers(&mut self) {
        self.relative_line_numbers = !self.relative_line_numbers;
        if self.relative_line_numbers {
            self.show_line_numbers = true;
        }
        self.session_dirty = true;
    }
    pub fn toggle_syntax(&mut self) {
        self.syntax_highlight = !self.syntax_highlight;
        self.session_dirty = true;
    }
    pub fn toggle_auto_format_json(&mut self) {
        self.auto_format_json = !self.auto_format_json;
        self.settings.auto_format_json = self.auto_format_json;
        self.session_dirty = true;
    }
    pub fn toggle_vim(&mut self) {
        let on = !self.vim.enabled();
        let ed = &mut self.tabs[self.current].editor;
        self.vim.set_enabled(on, Some(ed));
        self.session_dirty = true;
    }
    pub fn set_theme(&mut self, t: ThemeId) {
        self.theme = t;
        self.session_dirty = true;
    }
    pub fn set_zoom(&mut self, z: i32) {
        self.zoom = z.clamp(ZOOM_MIN, ZOOM_MAX);
        self.session_dirty = true;
    }
    pub fn zoom_in(&mut self) {
        self.set_zoom(self.zoom + ZOOM_STEP);
    }
    pub fn zoom_out(&mut self) {
        self.set_zoom(self.zoom - ZOOM_STEP);
    }
    pub fn zoom_reset(&mut self) {
        self.set_zoom(100);
    }
    pub fn set_font(&mut self, f: FontSettings) {
        self.font = FontSettings {
            size: f.size.clamp(6, 72),
            ..f
        };
        self.session_dirty = true;
    }
    /// Effective font size in points (font size x zoom).
    pub fn effective_font_points(&self) -> f32 {
        self.font.size as f32 * self.zoom as f32 / 100.0
    }

    /// Whether the current document is highlighted.
    pub fn highlighting_active(&self) -> bool {
        let d = self.doc();
        self.syntax_highlight && d.language != Language::None && d.syntax_allowed
    }

    // ----- JSON ----------------------------------------------------------------------

    /// Format → Format JSON (Ctrl+Shift+J), 4-space indent.
    pub fn format_json(&mut self) -> Result<(), String> {
        self.json_transform(|t| json::pretty_print(t, json::EDITOR_INDENT, "\n"))
    }

    /// Format → Minify JSON.
    pub fn minify_json(&mut self) -> Result<(), String> {
        self.json_transform(json::minify)
    }

    fn json_transform(
        &mut self,
        f: impl Fn(&str) -> Result<String, json::JsonError>,
    ) -> Result<(), String> {
        let d = self.doc_mut();
        if d.editor.read_only {
            return Err("This document is read-only.".into());
        }
        let text = d.editor.text();
        if text.is_empty() {
            return Err("Document is empty".into());
        }
        let out = f(&text).map_err(|e| e.message)?;
        let n = d.editor.len_chars();
        d.editor.replace_range(0..n, &out);
        d.editor.set_cursor(0);
        Ok(())
    }

    // ----- status --------------------------------------------------------------------

    /// `UpdateStatusBar`.
    pub fn status(&self) -> StatusBar {
        let d = self.doc();
        let file_type = if d.file_mode == FileMode::Partial && d.loaded_bytes < d.total_size {
            format!(
                "Loaded {:.1}/{:.1} MB - F5 to load more",
                d.loaded_bytes as f64 / (1024.0 * 1024.0),
                d.total_size as f64 / (1024.0 * 1024.0)
            )
        } else if d.file_mode.is_read_only() {
            format!(
                "READ-ONLY ({:.1} MB)",
                d.total_size as f64 / (1024.0 * 1024.0)
            )
        } else if d.language != Language::None && self.syntax_highlight {
            d.language.name().to_string()
        } else {
            syntax::file_type_string(&d.path_string()).to_string()
        };
        let ed = &d.editor;
        let start = ed.primary().start();
        let line = ed.line_of(start);
        let col = start - ed.line_start(line) + 1;
        let mode = if ed.cursor_count() > 1 {
            format!("{} cursors", ed.cursor_count())
        } else {
            self.vim.status_text()
        };
        StatusBar {
            file_type,
            length: format!("length: {}", ed.len_chars()),
            lines: format!("lines: {}", ed.line_count()),
            position: format!("Ln: {}  Col: {}  Pos: {}", line + 1, col, start),
            line_ending: d.line_ending.label().into(),
            encoding: d.encoding.label().into(),
            insert_mode: if ed.overwrite {
                "OVR".into()
            } else {
                "INS".into()
            },
            mode,
        }
    }

    /// `UpdateWindowTitle`.
    pub fn window_title(&self) -> String {
        let d = self.doc();
        if d.is_untitled() {
            format!("Untitled - {}", APP_NAME)
        } else {
            format!("{}{} - {}", d.name(), d.file_mode.title_suffix(), APP_NAME)
        }
    }

    // ----- vim glue ------------------------------------------------------------------

    /// Carries out the application-level part of vim commands.
    pub fn apply_vim(&mut self, cmds: Vec<VimCommand>) -> Vec<Effect> {
        let mut fx = Vec::new();
        for c in cmds {
            match c {
                VimCommand::Save => {
                    self.vim_save(&mut fx);
                }
                VimCommand::Quit { force } => {
                    if self.close_tab(self.current, force) == CloseOutcome::NeedsConfirm {
                        fx.push(Effect::Message(
                            "E37: No write since last change (add ! to override)".into(),
                        ));
                    }
                }
                VimCommand::SaveQuit => {
                    if self.vim_save(&mut fx) {
                        self.close_tab(self.current, true);
                    }
                }
                VimCommand::QuitAll { force } => {
                    if self.close_all(force) == CloseOutcome::NeedsConfirm {
                        fx.push(Effect::Message(
                            "E37: No write since last change (add ! to override)".into(),
                        ));
                    }
                }
                VimCommand::Open => fx.push(Effect::OpenDialog),
                VimCommand::OpenPath(p) => match self.open_path(Path::new(&p), false) {
                    Ok(OpenOutcome::Opened { mode, .. }) if mode != FileMode::Normal => {
                        fx.push(Effect::LargeFileInfo {
                            mode,
                            size: self.doc().total_size,
                        })
                    }
                    Ok(_) => {}
                    Err(e) => fx.push(Effect::Error(format!("Failed to open {}: {}", p, e))),
                },
                VimCommand::NewTab => {
                    if let Err(e) = self.new_tab() {
                        fx.push(Effect::Error(e.to_string()));
                    }
                }
                VimCommand::NextTab => self.next_tab(),
                VimCommand::PrevTab => self.prev_tab(),
                VimCommand::GotoTab(n) => self.goto_tab(n.saturating_sub(1)),
                VimCommand::FirstTab => self.goto_tab(0),
                VimCommand::LastTab => self.goto_tab(self.tabs.len() - 1),
                VimCommand::SetLineNumbers(on) => {
                    self.show_line_numbers = on;
                    if !on {
                        self.relative_line_numbers = false;
                    }
                    self.session_dirty = true;
                }
                VimCommand::SetRelativeNumbers(on) => {
                    self.relative_line_numbers = on;
                    if on {
                        self.show_line_numbers = true;
                    }
                    self.session_dirty = true;
                }
                VimCommand::SetWrap(on) => {
                    self.word_wrap = on;
                    self.session_dirty = true;
                }
                VimCommand::Scroll(s) => fx.push(Effect::Scroll(s)),
                VimCommand::Message(m) => fx.push(Effect::Message(m)),
            }
        }
        fx
    }

    fn vim_save(&mut self, fx: &mut Vec<Effect>) -> bool {
        match self.save_current() {
            Ok(SaveOutcome::Saved) => {
                let d = self.doc();
                fx.push(Effect::Message(format!("\"{}\" written", d.name())));
                true
            }
            Ok(SaveOutcome::NeedsPath) => {
                fx.push(Effect::SaveAsDialog);
                false
            }
            Err(e) => {
                fx.push(Effect::Error(format!("Failed to save: {}", e)));
                false
            }
        }
    }

    // ----- session ---------------------------------------------------------------------

    /// `SaveSession`: saved tabs only (untitled documents are not restorable).
    pub fn to_session(&self) -> Session {
        let mut tabs = Vec::new();
        let mut active = 0;
        for (i, d) in self.tabs.iter().enumerate() {
            let Some(p) = &d.path else { continue };
            if i == self.current {
                active = tabs.len();
            }
            let s = d.editor.primary();
            tabs.push(SessionTab {
                file_path: p.to_string_lossy().into_owned(),
                cursor_pos: s.head as i64,
                scroll_pos: d.scroll_line as i64,
                sel_start: s.start() as i64,
                sel_end: s.end() as i64,
                modified: d.is_modified(),
                language: d.language.id(),
            });
        }
        Session {
            version: config::SESSION_VERSION,
            active_tab: active as i32,
            word_wrap: self.word_wrap,
            show_line_numbers: self.show_line_numbers,
            relative_line_numbers: self.relative_line_numbers,
            vim_mode: self.vim.enabled(),
            syntax_highlight: self.syntax_highlight,
            theme: self.theme.0 as i32,
            window: self.window.clone(),
            font: self.font.clone(),
            tabs,
            zoom: self.zoom,
        }
    }

    /// Applies the settings file (loaded before the session, like the original).
    pub fn apply_settings(&mut self, s: Settings) {
        self.word_wrap = s.word_wrap;
        self.show_line_numbers = s.show_line_numbers;
        self.relative_line_numbers = s.relative_line_numbers;
        self.syntax_highlight = s.syntax_highlight;
        self.auto_format_json = s.auto_format_json;
        let ed = &mut self.tabs[self.current].editor;
        self.vim.set_enabled(s.vim_mode, Some(ed));
        self.window = WindowState {
            x: s.window_x,
            y: s.window_y,
            width: s.window_width,
            height: s.window_height,
            maximized: s.window_maximized,
        };
        self.settings = s;
    }

    /// Refreshes the settings file contents from the current state.
    pub fn to_settings(&self) -> Settings {
        let mut s = self.settings.clone();
        s.word_wrap = self.word_wrap;
        s.show_line_numbers = self.show_line_numbers;
        s.relative_line_numbers = self.relative_line_numbers;
        s.syntax_highlight = self.syntax_highlight;
        s.vim_mode = self.vim.enabled();
        s.window_x = self.window.x;
        s.window_y = self.window.y;
        s.window_width = self.window.width;
        s.window_height = self.window.height;
        s.window_maximized = self.window.maximized;
        s.session_files = self
            .tabs
            .iter()
            .filter_map(|d| d.path.as_ref().map(|p| p.to_string_lossy().into_owned()))
            .collect();
        s.session_active_tab = self.current as i32;
        s.auto_format_json = self.auto_format_json;
        s
    }

    /// `LoadSession`: options always apply; tabs only for a restorable session. Files that
    /// no longer exist are skipped. Returns error messages for files that failed to open.
    pub fn restore_session(&mut self, s: &Session) -> Vec<String> {
        self.word_wrap = s.word_wrap;
        self.show_line_numbers = s.show_line_numbers;
        self.relative_line_numbers = s.relative_line_numbers;
        self.syntax_highlight = s.syntax_highlight;
        self.theme = ThemeId::from_index(s.theme as i64);
        self.font = s.font.clone();
        if self.font.name.trim().is_empty() || self.font.size <= 0 {
            self.font = FontSettings::default();
        }
        self.zoom = if s.zoom == 0 {
            100
        } else {
            s.zoom.clamp(ZOOM_MIN, ZOOM_MAX)
        };
        self.window = s.window.clone();
        let mut errors = Vec::new();
        if s.is_restorable() {
            let mut active = None;
            for (i, t) in s.tabs.iter().enumerate().take(MAX_TABS) {
                let path = PathBuf::from(&t.file_path);
                if t.file_path.is_empty() || !path.is_file() {
                    continue;
                }
                match self.open_path(&path, true) {
                    Ok(OpenOutcome::Opened { index, .. }) | Ok(OpenOutcome::AlreadyOpen(index)) => {
                        let d = &mut self.tabs[index];
                        let n = d.editor.len_chars();
                        let clamp = |v: i64| (v.max(0) as usize).min(n);
                        let (a, b, c) = (clamp(t.sel_start), clamp(t.sel_end), clamp(t.cursor_pos));
                        if a != b {
                            let (anchor, head) = if c == a { (b, a) } else { (a, b) };
                            d.editor
                                .set_selections(vec![Selection::new(anchor, head)], 0);
                        } else {
                            d.editor.set_cursor(c);
                        }
                        d.scroll_line = (t.scroll_pos.max(0) as usize)
                            .min(d.editor.line_count().saturating_sub(1));
                        if i as i32 == s.active_tab {
                            active = Some(index);
                        }
                    }
                    Err(e) => errors.push(format!("{}: {}", t.file_path, e)),
                }
            }
            if let Some(a) = active {
                self.current = a;
            }
        }
        let ed = &mut self.tabs[self.current].editor;
        self.vim.set_enabled(s.vim_mode, Some(ed));
        self.session_dirty = false;
        errors
    }
}

fn absolute(p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|d| d.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    }
}

/// Path comparison key: Windows paths compare case-insensitively with either slash.
pub fn normalize_path(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    if cfg!(windows) {
        s.replace('/', "\\").to_lowercase()
    } else {
        s
    }
}
