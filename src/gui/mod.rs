//! The desktop application: menus, tab bar, status bar, dialogs, shortcuts, session.
//! Every action goes through [`App`](crate::core::app::App), so the GUI is a thin shell
//! over the tested core.

pub mod cli;
pub mod fonts;
pub mod view;

use crate::core::app::{
    App, CloseOutcome, Effect, OpenError, OpenOutcome, SaveOutcome, APP_VERSION,
};
use crate::core::config::{self, FontSettings, Session, CW_USEDEFAULT, MAX_TABS};
use crate::core::editor::{Editor, FindOptions};
use crate::core::fileio::{self, FileMode, LoadError};
use crate::core::theme::ThemeId;
use crate::core::vim::{ScrollTo, VimMode};
use egui::{
    Color32, FontFamily, FontId, Key, KeyboardShortcut, Modifiers, RichText, ViewportCommand,
};
use fonts::{FontLibrary, EDITOR_FAMILY};
use std::path::{Path, PathBuf};
use view::{c32, EditorView, ViewOpts};

/// The 26 filters of the original Open/Save dialog.
const FILTERS: &[(&str, &[&str])] = &[
    (
        "All Supported Files",
        &[
            "txt", "md", "json", "xml", "html", "htm", "css", "js", "ts", "py", "c", "cpp", "h",
            "hpp", "java", "go", "rs", "sql", "yaml", "yml", "sh", "bat", "ps1", "php", "rb",
            "log", "ini", "cfg", "conf", "csv", "tsv",
        ],
    ),
    ("Text Files (*.txt)", &["txt"]),
    ("CSV/TSV Data (*.csv, *.tsv)", &["csv", "tsv"]),
    ("Markdown (*.md)", &["md"]),
    ("JSON (*.json)", &["json"]),
    ("XML (*.xml)", &["xml"]),
    ("HTML (*.html, *.htm)", &["html", "htm"]),
    ("CSS (*.css)", &["css"]),
    ("JavaScript (*.js)", &["js"]),
    ("TypeScript (*.ts)", &["ts"]),
    ("Python (*.py)", &["py"]),
    ("C/C++ (*.c, *.cpp, *.h, *.hpp)", &["c", "cpp", "h", "hpp"]),
    ("Java (*.java)", &["java"]),
    ("Go (*.go)", &["go"]),
    ("Rust (*.rs)", &["rs"]),
    ("SQL (*.sql)", &["sql"]),
    ("YAML (*.yaml, *.yml)", &["yaml", "yml"]),
    ("Shell Script (*.sh)", &["sh"]),
    ("Batch (*.bat, *.cmd)", &["bat", "cmd"]),
    ("PowerShell (*.ps1)", &["ps1"]),
    ("PHP (*.php)", &["php"]),
    ("Ruby (*.rb)", &["rb"]),
    ("Log Files (*.log)", &["log"]),
    (
        "Config Files (*.ini, *.cfg, *.conf)",
        &["ini", "cfg", "conf"],
    ),
    ("All Files (*.*)", &["*"]),
];

/// The Help dialog, same sections as the original IDD_HELP.
pub const HELP_SECTIONS: &[(&str, &[(&str, &str)])] = &[
    (
        "FILE OPERATIONS",
        &[
            ("Ctrl+N", "New document"),
            ("Ctrl+T", "New tab"),
            ("Ctrl+O", "Open file"),
            ("Ctrl+S", "Save file"),
            ("Ctrl+Shift+S", "Save As"),
            ("Ctrl+W", "Close tab"),
        ],
    ),
    (
        "TAB NAVIGATION",
        &[
            ("Ctrl+Tab", "Next tab"),
            ("Ctrl+Shift+Tab", "Previous tab"),
            ("Ctrl+1-9", "Go to tab 1-9"),
        ],
    ),
    (
        "EDIT OPERATIONS",
        &[
            ("Ctrl+Z", "Undo"),
            ("Ctrl+Y", "Redo"),
            ("Ctrl+X", "Cut"),
            ("Ctrl+C", "Copy"),
            ("Ctrl+V", "Paste"),
            ("Ctrl+A", "Select all"),
            ("Ctrl+D", "Duplicate line / select next occurrence"),
            ("Ctrl+Shift+K", "Delete line"),
            ("Alt+Up/Down", "Move line"),
            ("Ctrl+/", "Toggle comment"),
            ("Alt+Click", "Add cursor"),
            ("Alt+Shift+Drag", "Column select"),
        ],
    ),
    (
        "FIND & NAVIGATION",
        &[
            ("Ctrl+F", "Find"),
            ("Ctrl+H", "Find and Replace"),
            ("F3 / Shift+F3", "Find next / previous"),
            ("Ctrl+G", "Go to line or line:column"),
        ],
    ),
    (
        "VIEW OPTIONS",
        &[
            ("Ctrl+L", "Line numbers"),
            ("Ctrl++", "Zoom in"),
            ("Ctrl+-", "Zoom out"),
            ("Ctrl+0", "Reset zoom"),
            ("Alt+Z", "Word wrap"),
            ("Ctrl+Shift+V", "Vim mode"),
            ("Ctrl+Shift+J", "Format JSON"),
            ("F5", "Load more (partial files)"),
        ],
    ),
    (
        "VIM MODE KEYS",
        &[
            ("h/j/k/l", "Move cursor"),
            ("w/b/e", "Word motion"),
            ("0/$", "Line start/end"),
            ("gg/G", "First/last line"),
            ("i/a/o", "Insert mode"),
            ("v/V", "Visual mode"),
            ("d/y/p", "Delete/yank/paste"),
            ("Esc", "Normal mode"),
            (":w :q :wq", "Save / quit"),
        ],
    ),
];

pub const HELP_TIPS: &[&str] = &[
    "C, C++, Java, JavaScript, TypeScript, Python, Go, Rust, HTML, CSS, JSON, XML, YAML, SQL, PHP, Ruby, Shell, Batch, PowerShell, Markdown, and more...",
    "- Use Vim mode for efficient keyboard-only editing",
    "- Ctrl+Tab cycles through open tabs quickly",
    "- Alt+Up/Down moves entire lines without cut/paste",
    "- Ctrl+D duplicates current line instantly",
    "- Ctrl+G jumps to a line or a line:column position",
];

const FONT_SIZES: &[i32] = &[8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];

fn goto_location(editor: &mut Editor, text: &str) -> bool {
    let text = text.trim();
    let (line, col) = text.split_once(':').unwrap_or((text, "1"));
    let (Ok(line), Ok(col)) = (line.parse::<usize>(), col.parse::<usize>()) else {
        return false;
    };
    if !(1..=editor.line_count()).contains(&line) || col == 0 {
        return false;
    }
    editor.set_cursor(editor.pos_at(line - 1, col - 1));
    true
}

/// Menu items and shortcuts.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cmd {
    New,
    NewTab,
    Open,
    OpenRecent(usize),
    Save,
    SaveAs,
    CloseTab,
    CloseAll,
    CloseOthers,
    NextTab,
    PrevTab,
    GotoTab(usize),
    Exit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    FindNext,
    FindPrev,
    Replace,
    GotoLine,
    DuplicateOrNext,
    DuplicateLine,
    SelectNext,
    DeleteLine,
    MoveLineUp,
    MoveLineDown,
    Indent,
    Unindent,
    ToggleComment,
    LoadMore,
    WordWrap,
    Font,
    FormatJson,
    MinifyJson,
    AutoFormatJson,
    LineNumbers,
    RelativeNumbers,
    Syntax,
    Theme(ThemeId),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    VimMode,
    Help,
    About,
}

/// What happens after every "Save changes?" question of a flow was answered.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pending {
    CloseTab(u64),
    FileNew(u64),
    CloseAll,
    CloseOthers(u64),
    Exit,
}

struct Flow {
    pending: Pending,
    /// Ids of modified documents still to ask about.
    queue: Vec<u64>,
}

enum Ask {
    SaveChanges(u64),
    OpenAnyway { path: PathBuf, excel: bool },
    Info { title: String, text: String },
}

#[derive(Default)]
struct FindDialog {
    open: bool,
    replace: bool,
    find: String,
    replace_with: String,
    match_case: bool,
    whole_word: bool,
    stop_at_edge: bool,
    up: bool,
    focus: bool,
}

struct DraggedTab(u64);

#[derive(Default)]
struct GotoDialog {
    open: bool,
    text: String,
    error: String,
    focus: bool,
}

#[derive(Default)]
struct FontDialog {
    open: bool,
    font: FontSettings,
}

pub struct XNoteGui {
    app: App,
    view: EditorView,
    fonts: FontLibrary,
    font_names: Vec<String>,
    applied_font: Option<FontSettings>,
    applied_theme: Option<ThemeId>,
    find: FindDialog,
    goto: GotoDialog,
    font_dlg: FontDialog,
    about: bool,
    help: bool,
    asks: Vec<Ask>,
    flow: Option<Flow>,
    allow_close: bool,
    flash: Option<(String, f64)>,
    title: String,
    last_autosave: f64,
    fingerprint: u64,
    zoom_acc: f32,
}

/// Starts the GUI (blocking until the window closes).
pub fn run(files: Vec<PathBuf>, restore_session: bool) -> eframe::Result<()> {
    let mut app = App::new();
    app.apply_settings(config::load_settings());
    let session: Session = config::load_session();
    let mut errors = Vec::new();
    if restore_session {
        errors = app.restore_session(&session);
    } else {
        // Options (theme, font, window) still apply; tabs are not reopened.
        let mut s = session.clone();
        s.tabs.clear();
        app.restore_session(&s);
    }
    let w = app.window.clone();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Untitled - XNote")
        .with_app_id("xnote")
        .with_inner_size([w.width.max(320) as f32, w.height.max(240) as f32])
        .with_min_inner_size([320.0, 240.0])
        .with_maximized(w.maximized)
        .with_drag_and_drop(true);
    if w.x != CW_USEDEFAULT && w.y != CW_USEDEFAULT {
        viewport = viewport.with_position([w.x as f32, w.y as f32]);
    }
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: w.x == CW_USEDEFAULT,
        ..Default::default()
    };
    eframe::run_native(
        "XNote",
        options,
        Box::new(move |cc| {
            let mut gui = XNoteGui::new(app);
            cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
            // Fonts must be bound before the first frame uses the editor family.
            gui.apply_appearance(&cc.egui_ctx);
            for f in files {
                gui.open_file(&f);
            }
            if !errors.is_empty() {
                gui.error(format!(
                    "Some files from the last session could not be opened:\n\n{}",
                    errors.join("\n")
                ));
            }
            Ok(Box::new(gui))
        }),
    )
}

/// The original icon (embedded from the C project's resources).
fn window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../../assets/xnote.png");
    eframe::icon_data::from_png_bytes(bytes).ok()
}

fn fnv(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(0x100000001b3);
}

impl XNoteGui {
    pub fn new(app: App) -> Self {
        let fonts = FontLibrary::discover();
        let font_names = fonts.names();
        XNoteGui {
            app,
            view: EditorView::default(),
            fonts,
            font_names,
            applied_font: None,
            applied_theme: None,
            find: FindDialog::default(),
            goto: GotoDialog::default(),
            font_dlg: FontDialog::default(),
            about: false,
            help: false,
            asks: Vec::new(),
            flow: None,
            allow_close: false,
            flash: None,
            title: String::new(),
            last_autosave: 0.0,
            fingerprint: 0,
            zoom_acc: 1.0,
        }
    }

    // ----- messages ---------------------------------------------------------------

    fn flash(&mut self, msg: impl Into<String>) {
        self.flash = Some((msg.into(), f64::NAN));
    }
    fn error(&mut self, msg: impl Into<String>) {
        self.asks.push(Ask::Info {
            title: "Error".into(),
            text: msg.into(),
        });
    }
    fn info(&mut self, title: &str, msg: impl Into<String>) {
        self.asks.push(Ask::Info {
            title: title.into(),
            text: msg.into(),
        });
    }

    fn large_file_info(&mut self, mode: FileMode, size: u64) {
        let text = format!(
            "File Besar Terdeteksi ({:.2} MB)\n\nMode: {}\n\n{}",
            size as f64 / (1024.0 * 1024.0),
            mode.name(),
            mode.details()
        );
        self.info("Large File Mode", text);
    }

    fn handle_effects(&mut self, fx: Vec<Effect>) {
        for e in fx {
            match e {
                Effect::OpenDialog => self.open_dialog(),
                Effect::SaveAsDialog => {
                    self.save_as_dialog(self.app.current);
                }
                Effect::ConfirmClose(i) => {
                    if let Some(d) = self.app.tabs.get(i) {
                        self.start_flow(Pending::CloseTab(d.id));
                    }
                }
                Effect::Message(m) => self.flash(m),
                Effect::Error(m) => self.error(m),
                Effect::Scroll(s) => {
                    let id = self.app.doc().id;
                    self.view.scroll_to(id, s);
                }
                Effect::LargeFileInfo { mode, size } => self.large_file_info(mode, size),
            }
        }
    }

    // ----- files ------------------------------------------------------------------

    fn file_dialog(&self) -> rfd::FileDialog {
        let mut d = rfd::FileDialog::new();
        for (name, exts) in FILTERS {
            d = d.add_filter(*name, exts);
        }
        if let Some(dir) = self.app.doc().path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        d
    }

    fn open_dialog(&mut self) {
        if let Some(files) = self.file_dialog().set_title("Open").pick_files() {
            for f in files {
                self.open_file(&f);
            }
        }
    }

    pub fn open_file(&mut self, path: &Path) {
        self.open_file_with(path, false);
    }

    fn open_file_with(&mut self, path: &Path, allow_binary: bool) {
        match self.app.open_path(path, allow_binary) {
            Ok(OpenOutcome::Opened { mode, .. }) => {
                if mode != FileMode::Normal {
                    let size = self.app.doc().total_size;
                    self.large_file_info(mode, size);
                }
                self.view.request_focus = true;
            }
            Ok(OpenOutcome::AlreadyOpen(_)) => self.view.request_focus = true,
            Err(OpenError::Load(LoadError::Excel)) => self.asks.push(Ask::OpenAnyway {
                path: path.to_path_buf(),
                excel: true,
            }),
            Err(OpenError::Load(LoadError::Binary)) => self.asks.push(Ask::OpenAnyway {
                path: path.to_path_buf(),
                excel: false,
            }),
            Err(e) => self.error(format!("Failed to open file:\n{}\n\n{}", path.display(), e)),
        }
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.app.tabs.iter().position(|d| d.id == id)
    }

    /// Ctrl+S. Returns true when the document was written.
    fn save(&mut self, i: usize) -> bool {
        match self.app.save(i) {
            Ok(SaveOutcome::Saved) => {
                self.flash(format!("Saved {}", self.app.tabs[i].name()));
                true
            }
            Ok(SaveOutcome::NeedsPath) => self.save_as_dialog(i),
            Err(e) => {
                self.error(format!("Failed to save file.\n\n{}", e));
                false
            }
        }
    }

    fn save_as_dialog(&mut self, i: usize) -> bool {
        let name = self.app.tabs[i]
            .path
            .as_deref()
            .map(fileio::display_name)
            .unwrap_or_else(|| "Untitled.txt".into());
        let Some(path) = self
            .file_dialog()
            .set_title("Save As")
            .set_file_name(name)
            .save_file()
        else {
            return false;
        };
        match self.app.save_as(i, &path) {
            Ok(()) => {
                self.flash(format!("Saved {}", self.app.tabs[i].name()));
                true
            }
            Err(e) => {
                self.error(format!("Failed to save file.\n\n{}", e));
                false
            }
        }
    }

    // ----- close flows ("Do you want to save changes?") ------------------------------

    fn start_flow(&mut self, pending: Pending) {
        if self.flow.is_some() {
            return;
        }
        let modified = |d: &crate::core::app::Document| d.is_modified();
        let queue: Vec<u64> = match pending {
            Pending::CloseTab(id) | Pending::FileNew(id) => self
                .app
                .tabs
                .iter()
                .filter(|d| d.id == id && modified(d))
                .map(|d| d.id)
                .collect(),
            Pending::CloseAll | Pending::Exit => self
                .app
                .tabs
                .iter()
                .filter(|d| modified(d))
                .map(|d| d.id)
                .collect(),
            Pending::CloseOthers(keep) => self
                .app
                .tabs
                .iter()
                .filter(|d| d.id != keep && modified(d))
                .map(|d| d.id)
                .collect(),
        };
        self.flow = Some(Flow { pending, queue });
        self.advance_flow();
    }

    fn advance_flow(&mut self) {
        let Some(flow) = self.flow.as_mut() else {
            return;
        };
        // Skip documents closed or saved meanwhile.
        let tabs = &self.app.tabs;
        flow.queue
            .retain(|id| tabs.iter().any(|d| d.id == *id && d.is_modified()));
        if let Some(&id) = flow.queue.first() {
            if let Some(i) = self.index_of(id) {
                self.app.switch_to(i);
            }
            self.asks.push(Ask::SaveChanges(id));
            return;
        }
        let pending = flow.pending;
        self.flow = None;
        match pending {
            Pending::CloseTab(id) => {
                if let Some(i) = self.index_of(id) {
                    self.app.close_tab(i, true);
                }
            }
            Pending::FileNew(id) => {
                if let Some(i) = self.index_of(id) {
                    self.app.switch_to(i);
                    self.app.file_new(true);
                }
            }
            Pending::CloseAll => {
                self.app.close_all(true);
            }
            Pending::CloseOthers(keep) => {
                if let Some(i) = self.index_of(keep) {
                    self.app.close_others(i, true);
                }
            }
            Pending::Exit => self.allow_close = true,
        }
        self.after_tabs_changed();
    }

    fn answer_save_changes(&mut self, id: u64, answer: Option<bool>) {
        match answer {
            None => self.flow = None,
            Some(save) => {
                if save {
                    let Some(i) = self.index_of(id) else {
                        return self.advance_flow();
                    };
                    if !self.save(i) {
                        self.flow = None;
                        return;
                    }
                }
                if let Some(f) = self.flow.as_mut() {
                    f.queue.retain(|x| *x != id);
                }
                self.advance_flow();
            }
        }
    }

    fn after_tabs_changed(&mut self) {
        let ids: Vec<u64> = self.app.tabs.iter().map(|d| d.id).collect();
        self.view.retain(&ids);
        self.view.request_focus = true;
    }

    fn close_tab(&mut self, i: usize) {
        if self.app.close_tab(i, false) == CloseOutcome::NeedsConfirm {
            let id = self.app.tabs[i].id;
            self.start_flow(Pending::CloseTab(id));
        } else {
            self.after_tabs_changed();
        }
    }

    // ----- commands ---------------------------------------------------------------

    fn find_opts(&self, forward: bool) -> FindOptions {
        FindOptions {
            match_case: self.find.match_case,
            whole_word: self.find.whole_word,
            forward,
            wrap: !self.find.stop_at_edge,
        }
    }

    fn find_next(&mut self, forward: bool) {
        if self.find.find.is_empty() {
            self.find.open = true;
            self.find.focus = true;
            return;
        }
        let opts = self.find_opts(forward);
        let pat = self.find.find.clone();
        let d = self.app.doc_mut();
        if d.editor.find_next(&pat, opts) {
            let id = d.id;
            self.view.follow_caret(id);
        } else {
            self.info("Find", "Text not found.");
        }
    }

    fn replace_one(&mut self) {
        if self.find.find.is_empty() {
            return;
        }
        let opts = self.find_opts(!self.find.up);
        let (pat, rep) = (self.find.find.clone(), self.find.replace_with.clone());
        let d = self.app.doc_mut();
        if d.editor.read_only {
            return self.flash("This document is read-only.");
        }
        let (replaced, found) = d.editor.replace_and_find(&pat, &rep, opts);
        let id = d.id;
        self.view.follow_caret(id);
        if !replaced && !found {
            self.info("Replace", "No more occurrences found.");
        }
    }

    fn replace_all(&mut self) {
        if self.find.find.is_empty() {
            return;
        }
        let opts = self.find_opts(true);
        let (pat, rep) = (self.find.find.clone(), self.find.replace_with.clone());
        let d = self.app.doc_mut();
        if d.editor.read_only {
            return self.flash("This document is read-only.");
        }
        let n = d.editor.replace_all(&pat, &rep, opts);
        self.info("Replace", format!("Replaced {} occurrence(s).", n));
    }

    fn goto_line(&mut self) {
        let d = self.app.doc_mut();
        if goto_location(&mut d.editor, &self.goto.text) {
            self.view.scroll_to(d.id, ScrollTo::Center);
            self.view.follow_caret(d.id);
            self.goto.open = false;
            self.view.request_focus = true;
        } else {
            self.goto.error = format!(
                "Enter a line (1–{}) or line:column. Column starts at 1.",
                d.editor.line_count()
            );
        }
    }

    fn run(&mut self, ctx: &egui::Context, cmd: Cmd) {
        let mut edited = true;
        match cmd {
            Cmd::New => {
                if self.app.file_new(false) == CloseOutcome::NeedsConfirm {
                    let id = self.app.doc().id;
                    self.start_flow(Pending::FileNew(id));
                }
                self.after_tabs_changed();
            }
            Cmd::NewTab => {
                if let Err(e) = self.app.new_tab() {
                    self.error(e.to_string());
                }
                self.after_tabs_changed();
            }
            Cmd::Open => self.open_dialog(),
            Cmd::OpenRecent(i) => {
                if let Some(p) = self.app.settings.recent_files.get(i).cloned() {
                    let path = PathBuf::from(&p);
                    if path.is_file() {
                        self.open_file(&path);
                    } else {
                        self.app.settings.recent_files.retain(|x| *x != p);
                        self.error(format!("File not found:\n{}", p));
                    }
                }
            }
            Cmd::Save => {
                self.save(self.app.current);
            }
            Cmd::SaveAs => {
                self.save_as_dialog(self.app.current);
            }
            Cmd::CloseTab => self.close_tab(self.app.current),
            Cmd::CloseAll => {
                if self.app.close_all(false) == CloseOutcome::NeedsConfirm {
                    self.start_flow(Pending::CloseAll);
                }
                self.after_tabs_changed();
            }
            Cmd::CloseOthers => {
                let keep = self.app.current;
                if self.app.close_others(keep, false) == CloseOutcome::NeedsConfirm {
                    let id = self.app.tabs[keep].id;
                    self.start_flow(Pending::CloseOthers(id));
                }
                self.after_tabs_changed();
            }
            Cmd::NextTab => self.app.next_tab(),
            Cmd::PrevTab => self.app.prev_tab(),
            Cmd::GotoTab(i) => self.app.goto_tab(i),
            Cmd::Exit => ctx.send_viewport_cmd(ViewportCommand::Close),
            Cmd::Undo => {
                self.app.doc_mut().editor.undo();
            }
            Cmd::Redo => {
                self.app.doc_mut().editor.redo();
            }
            Cmd::Cut => {
                let t = self.app.doc_mut().editor.cut();
                if !t.is_empty() {
                    ctx.copy_text(t);
                }
            }
            Cmd::Copy => {
                let t = self.app.doc().editor.selected_text();
                if !t.is_empty() {
                    ctx.copy_text(t);
                }
                edited = false;
            }
            Cmd::Paste => {
                self.view.request_focus = true;
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
                edited = false;
            }
            Cmd::SelectAll => self.app.doc_mut().editor.select_all(),
            Cmd::Find | Cmd::Replace => {
                let sel = self.app.doc().editor.selected_text();
                if !sel.is_empty() && !sel.contains('\n') {
                    self.find.find = sel;
                }
                self.find.open = true;
                self.find.replace = cmd == Cmd::Replace;
                self.find.focus = true;
                edited = false;
            }
            Cmd::FindNext => self.find_next(true),
            Cmd::FindPrev => self.find_next(false),
            Cmd::GotoLine => {
                let d = self.app.doc();
                self.goto.text = (d.editor.line_of(d.editor.cursor()) + 1).to_string();
                self.goto.error.clear();
                self.goto.open = true;
                self.goto.focus = true;
                edited = false;
            }
            Cmd::DuplicateOrNext => {
                if self.app.doc().editor.has_selection() {
                    self.app.doc_mut().editor.select_next_occurrence();
                } else {
                    self.app.doc_mut().editor.duplicate_line();
                }
            }
            Cmd::DuplicateLine => {
                self.app.doc_mut().editor.duplicate_line();
            }
            Cmd::SelectNext => {
                self.app.doc_mut().editor.select_next_occurrence();
            }
            Cmd::DeleteLine => {
                self.app.doc_mut().editor.delete_line();
            }
            Cmd::MoveLineUp => {
                self.app.doc_mut().editor.move_line_up();
            }
            Cmd::MoveLineDown => {
                self.app.doc_mut().editor.move_line_down();
            }
            Cmd::Indent => {
                self.app.doc_mut().editor.indent_lines();
            }
            Cmd::Unindent => {
                self.app.doc_mut().editor.unindent_lines();
            }
            Cmd::ToggleComment => {
                let (pre, suf) = self.app.doc().language.toggle_comment_tokens();
                self.app.doc_mut().editor.toggle_comment(pre, suf);
            }
            Cmd::LoadMore => match self.app.load_more() {
                Ok(()) => {
                    let d = self.app.doc();
                    let msg = format!(
                        "Loaded {:.1} / {:.1} MB",
                        d.loaded_bytes as f64 / 1048576.0,
                        d.total_size as f64 / 1048576.0
                    );
                    self.flash(msg);
                }
                Err(e) => self.info("Load More", e),
            },
            Cmd::WordWrap => self.app.toggle_word_wrap(),
            Cmd::Font => {
                self.font_dlg.font = self.app.font.clone();
                self.font_dlg.open = true;
                edited = false;
            }
            Cmd::FormatJson => {
                if let Err(e) = self.app.format_json() {
                    self.error(format!("JSON Format Error:\n\n{}", e));
                }
            }
            Cmd::MinifyJson => {
                if let Err(e) = self.app.minify_json() {
                    self.error(format!("JSON Minify Error:\n\n{}", e));
                }
            }
            Cmd::AutoFormatJson => self.app.toggle_auto_format_json(),
            Cmd::LineNumbers => self.app.toggle_line_numbers(),
            Cmd::RelativeNumbers => self.app.toggle_relative_numbers(),
            Cmd::Syntax => self.app.toggle_syntax(),
            Cmd::Theme(t) => self.app.set_theme(t),
            Cmd::ZoomIn => self.app.zoom_in(),
            Cmd::ZoomOut => self.app.zoom_out(),
            Cmd::ZoomReset => self.app.zoom_reset(),
            Cmd::VimMode => {
                self.app.toggle_vim();
                self.flash(if self.app.vim.enabled() {
                    "Vim mode enabled"
                } else {
                    "Vim mode disabled"
                });
            }
            Cmd::Help => {
                self.help = true;
                edited = false;
            }
            Cmd::About => {
                self.about = true;
                edited = false;
            }
        }
        if edited {
            let id = self.app.doc().id;
            self.view.follow_caret(id);
        }
    }

    /// Global shortcuts (the original accelerator table). Ctrl+Shift variants come first
    /// because egui matches extra modifiers loosely.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if !self.asks.is_empty() {
            return;
        }
        let editor_id = egui::Id::new(("xnote-editor", self.app.doc().id));
        let editor_focused = ctx.memory(|m| m.has_focus(editor_id));
        let vim_keys =
            self.app.vim.enabled() && editor_focused && self.app.vim.mode() != VimMode::Insert;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let c = Modifiers::COMMAND;
        let a = Modifiers::ALT;
        let n = Modifiers::NONE;
        let s = Modifiers::SHIFT;
        let mut table: Vec<(Modifiers, Key, Cmd)> = vec![
            (cs, Key::S, Cmd::SaveAs),
            (cs, Key::Tab, Cmd::PrevTab),
            (cs, Key::K, Cmd::DeleteLine),
            (cs, Key::J, Cmd::FormatJson),
            (cs, Key::Z, Cmd::Redo),
            (c, Key::N, Cmd::New),
            (c, Key::T, Cmd::NewTab),
            (c, Key::O, Cmd::Open),
            (c, Key::S, Cmd::Save),
            (c, Key::W, Cmd::CloseTab),
            (c, Key::Tab, Cmd::NextTab),
            (c, Key::PageUp, Cmd::PrevTab),
            (c, Key::PageDown, Cmd::NextTab),
            (c, Key::F, Cmd::Find),
            (c, Key::H, Cmd::Replace),
            (c, Key::G, Cmd::GotoLine),
            (c, Key::L, Cmd::LineNumbers),
            (c, Key::Slash, Cmd::ToggleComment),
            (c, Key::Plus, Cmd::ZoomIn),
            (c, Key::Equals, Cmd::ZoomIn),
            (c, Key::Minus, Cmd::ZoomOut),
            (c, Key::Num0, Cmd::ZoomReset),
            (a, Key::Z, Cmd::WordWrap),
            (a, Key::ArrowUp, Cmd::MoveLineUp),
            (a, Key::ArrowDown, Cmd::MoveLineDown),
            (s, Key::F3, Cmd::FindPrev),
            (n, Key::F3, Cmd::FindNext),
            (n, Key::F5, Cmd::LoadMore),
            (n, Key::F1, Cmd::Help),
        ];
        if !vim_keys {
            // In vim Normal/Visual mode Ctrl+D/U/R belong to vim.
            table.push((c, Key::D, Cmd::DuplicateOrNext));
        }
        let digits = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        for (i, k) in digits.iter().enumerate() {
            table.push((c, *k, Cmd::GotoTab(i)));
        }
        let mut fired = Vec::new();
        ctx.input_mut(|i| {
            // egui-winit turns Ctrl+Shift+V into a Paste event (no key event), so the
            // vim toggle is recognised from that event and the paste is dropped.
            if i.modifiers.command && i.modifiers.shift {
                if let Some(pos) = i
                    .events
                    .iter()
                    .position(|e| matches!(e, egui::Event::Paste(_)))
                {
                    i.events.remove(pos);
                    fired.push(Cmd::VimMode);
                }
            }
            for (m, k, cmd) in &table {
                // Alt shortcuts must not swallow Alt+Shift (column selection keys).
                if *m == a && i.modifiers.shift {
                    continue;
                }
                if *m == n && (i.modifiers.ctrl || i.modifiers.alt || i.modifiers.shift) {
                    continue;
                }
                if i.consume_shortcut(&KeyboardShortcut::new(*m, *k)) {
                    fired.push(*cmd);
                }
            }
            let z = i.zoom_delta();
            if z != 1.0 {
                self.zoom_acc *= z;
            }
        });
        if self.zoom_acc > 1.08 {
            fired.push(Cmd::ZoomIn);
            self.zoom_acc = 1.0;
        } else if self.zoom_acc < 1.0 / 1.08 {
            fired.push(Cmd::ZoomOut);
            self.zoom_acc = 1.0;
        }
        for cmd in fired {
            self.run(ctx, cmd);
        }
    }

    // ----- appearance -------------------------------------------------------------

    fn apply_appearance(&mut self, ctx: &egui::Context) {
        if self.applied_font.as_ref() != Some(&self.app.font) {
            let defs = self.fonts.definitions(&self.app.font);
            ctx.set_fonts(defs);
            self.applied_font = Some(self.app.font.clone());
        }
        if self.applied_theme != Some(self.app.theme) {
            let t = self.app.theme;
            let c = t.colors();
            let mut v = if t.is_dark() {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            v.panel_fill = c32(c.tab_bg);
            v.window_fill = c32(c.line_number_bg);
            v.extreme_bg_color = c32(c.background);
            v.faint_bg_color = c32(c.current_line);
            v.selection.bg_fill = c32(c.selection);
            v.selection.stroke.color = c32(c.foreground);
            v.hyperlink_color = c32(c.keyword);
            v.widgets.noninteractive.fg_stroke.color = c32(c.foreground);
            v.widgets.inactive.fg_stroke.color = c32(c.foreground);
            ctx.set_visuals(v);
            self.applied_theme = Some(t);
        }
    }

    fn editor_font(&self) -> FontId {
        // Windows points -> logical pixels at 96 DPI.
        FontId::new(
            self.app.effective_font_points() * 96.0 / 72.0,
            FontFamily::Name(EDITOR_FAMILY.into()),
        )
    }

    // ----- panels -----------------------------------------------------------------

    fn menu_bar(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        let mut out = Vec::new();
        let item =
            |ui: &mut egui::Ui, label: &str, shortcut: &str, cmd: Cmd, out: &mut Vec<Cmd>| {
                if ui
                    .add(egui::Button::new(label).shortcut_text(shortcut))
                    .clicked()
                {
                    out.push(cmd);
                    ui.close_menu();
                }
            };
        let check = |ui: &mut egui::Ui,
                     label: &str,
                     shortcut: &str,
                     on: bool,
                     cmd: Cmd,
                     out: &mut Vec<Cmd>| {
            let text = if on {
                format!("\u{2714} {}", label)
            } else {
                format!("    {}", label)
            };
            if ui
                .add(egui::Button::new(text).shortcut_text(shortcut))
                .clicked()
            {
                out.push(cmd);
                ui.close_menu();
            }
        };
        egui::menu::bar(ui, |ui| {
            ui.menu_button("File", |ui| {
                item(ui, "New", "Ctrl+N", Cmd::New, &mut out);
                item(ui, "New Tab", "Ctrl+T", Cmd::NewTab, &mut out);
                item(ui, "Open...", "Ctrl+O", Cmd::Open, &mut out);
                let recent = self.app.settings.recent_files.clone();
                ui.add_enabled_ui(!recent.is_empty(), |ui| {
                    ui.menu_button("Recent Files", |ui| {
                        for (i, r) in recent.iter().enumerate() {
                            if ui.button(format!("{} {}", i + 1, r)).clicked() {
                                out.push(Cmd::OpenRecent(i));
                                ui.close_menu();
                            }
                        }
                    });
                });
                item(ui, "Save", "Ctrl+S", Cmd::Save, &mut out);
                item(ui, "Save As...", "Ctrl+Shift+S", Cmd::SaveAs, &mut out);
                ui.separator();
                item(ui, "Close Tab", "Ctrl+W", Cmd::CloseTab, &mut out);
                item(ui, "Close All Tabs", "", Cmd::CloseAll, &mut out);
                item(ui, "Close Other Tabs", "", Cmd::CloseOthers, &mut out);
                ui.separator();
                item(ui, "Next Tab", "Ctrl+Tab", Cmd::NextTab, &mut out);
                item(ui, "Previous Tab", "Ctrl+Shift+Tab", Cmd::PrevTab, &mut out);
                ui.separator();
                item(ui, "Exit", "Alt+F4", Cmd::Exit, &mut out);
            });
            ui.menu_button("Edit", |ui| {
                item(ui, "Undo", "Ctrl+Z", Cmd::Undo, &mut out);
                item(ui, "Redo", "Ctrl+Y", Cmd::Redo, &mut out);
                ui.separator();
                item(ui, "Cut", "Ctrl+X", Cmd::Cut, &mut out);
                item(ui, "Copy", "Ctrl+C", Cmd::Copy, &mut out);
                item(ui, "Paste", "Ctrl+V", Cmd::Paste, &mut out);
                ui.separator();
                item(ui, "Select All", "Ctrl+A", Cmd::SelectAll, &mut out);
                ui.separator();
                item(ui, "Find...", "Ctrl+F", Cmd::Find, &mut out);
                item(ui, "Find Next", "F3", Cmd::FindNext, &mut out);
                item(ui, "Find Previous", "Shift+F3", Cmd::FindPrev, &mut out);
                item(ui, "Replace...", "Ctrl+H", Cmd::Replace, &mut out);
                item(
                    ui,
                    "Go to Line / Column...",
                    "Ctrl+G",
                    Cmd::GotoLine,
                    &mut out,
                );
                ui.separator();
                item(ui, "Duplicate Line", "Ctrl+D", Cmd::DuplicateLine, &mut out);
                item(
                    ui,
                    "Select Next Occurrence",
                    "Ctrl+D",
                    Cmd::SelectNext,
                    &mut out,
                );
                item(ui, "Delete Line", "Ctrl+Shift+K", Cmd::DeleteLine, &mut out);
                item(ui, "Move Line Up", "Alt+Up", Cmd::MoveLineUp, &mut out);
                item(
                    ui,
                    "Move Line Down",
                    "Alt+Down",
                    Cmd::MoveLineDown,
                    &mut out,
                );
                ui.separator();
                item(ui, "Indent", "Tab", Cmd::Indent, &mut out);
                item(ui, "Unindent", "Shift+Tab", Cmd::Unindent, &mut out);
                item(ui, "Toggle Comment", "Ctrl+/", Cmd::ToggleComment, &mut out);
                ui.separator();
                let can = self.app.doc().can_load_more();
                ui.add_enabled_ui(can, |ui| {
                    item(ui, "Load More", "F5", Cmd::LoadMore, &mut out)
                });
            });
            ui.menu_button("Format", |ui| {
                check(
                    ui,
                    "Word Wrap",
                    "Alt+Z",
                    self.app.word_wrap,
                    Cmd::WordWrap,
                    &mut out,
                );
                item(ui, "Font...", "", Cmd::Font, &mut out);
                ui.separator();
                item(ui, "Format JSON", "Ctrl+Shift+J", Cmd::FormatJson, &mut out);
                item(ui, "Minify JSON", "", Cmd::MinifyJson, &mut out);
                ui.separator();
                check(
                    ui,
                    "Auto-Format JSON on Save",
                    "",
                    self.app.auto_format_json,
                    Cmd::AutoFormatJson,
                    &mut out,
                );
            });
            ui.menu_button("View", |ui| {
                check(
                    ui,
                    "Line Numbers",
                    "Ctrl+L",
                    self.app.show_line_numbers,
                    Cmd::LineNumbers,
                    &mut out,
                );
                check(
                    ui,
                    "Relative Line Numbers",
                    "",
                    self.app.relative_line_numbers,
                    Cmd::RelativeNumbers,
                    &mut out,
                );
                check(
                    ui,
                    "Syntax Highlighting",
                    "",
                    self.app.syntax_highlight,
                    Cmd::Syntax,
                    &mut out,
                );
                ui.separator();
                ui.menu_button("Theme", |ui| {
                    for (k, t) in ThemeId::all().enumerate() {
                        if matches!(k, 2 | 5 | 10) {
                            ui.separator();
                        }
                        check(
                            ui,
                            t.name(),
                            "",
                            self.app.theme == t,
                            Cmd::Theme(t),
                            &mut out,
                        );
                    }
                });
                ui.separator();
                item(ui, "Zoom In", "Ctrl++", Cmd::ZoomIn, &mut out);
                item(ui, "Zoom Out", "Ctrl+-", Cmd::ZoomOut, &mut out);
                item(ui, "Reset Zoom", "Ctrl+0", Cmd::ZoomReset, &mut out);
                ui.separator();
                check(
                    ui,
                    "Vim Mode",
                    "Ctrl+Shift+V",
                    self.app.vim.enabled(),
                    Cmd::VimMode,
                    &mut out,
                );
            });
            ui.menu_button("Help", |ui| {
                item(ui, "Help Contents", "F1", Cmd::Help, &mut out);
                ui.separator();
                item(ui, "About", "", Cmd::About, &mut out);
            });
        });
        out
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let c = self.app.theme.colors();
        let mut switch = None;
        let mut close = None;
        let mut close_others = None;
        let mut close_all = false;
        let mut new_tab = false;
        let mut move_tab = None;
        egui::ScrollArea::horizontal()
            .id_salt("tabs")
            .drag_to_scroll(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut rects = Vec::with_capacity(self.app.tabs.len());
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (i, d) in self.app.tabs.iter().enumerate() {
                        let active = i == self.app.current;
                        let fill = c32(if active { c.tab_active } else { c.tab_inactive });
                        let title = RichText::new(d.tab_title()).color(c32(c.tab_text));
                        let r = ui
                            .push_id(d.id, |ui| {
                                ui.add(
                                    egui::Button::new(title)
                                        .fill(fill)
                                        .sense(egui::Sense::click_and_drag())
                                        .min_size(egui::vec2(80.0, 24.0)),
                                )
                            })
                            .inner;
                        if r.drag_started_by(egui::PointerButton::Primary) {
                            egui::DragAndDrop::set_payload(ui.ctx(), DraggedTab(d.id));
                        }
                        let r = r.on_hover_text(
                            d.path
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| "Untitled".into()),
                        );
                        if r.clicked() {
                            switch = Some(i);
                        }
                        if r.middle_clicked() {
                            close = Some(i);
                        }
                        r.context_menu(|ui| {
                            for (label, to) in [
                                ("Move Left", i.checked_sub(1)),
                                ("Move Right", (i + 1 < self.app.tabs.len()).then_some(i + 1)),
                            ] {
                                if ui
                                    .add_enabled(to.is_some(), egui::Button::new(label))
                                    .clicked()
                                {
                                    move_tab = to.map(|to| (i, to));
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button("Close").clicked() {
                                close = Some(i);
                                ui.close_menu();
                            }
                            if ui.button("Close Others").clicked() {
                                close_others = Some(i);
                                ui.close_menu();
                            }
                            if ui.button("Close All").clicked() {
                                close_all = true;
                                ui.close_menu();
                            }
                        });
                        let x = ui.add(
                            egui::Button::new(RichText::new("\u{00d7}").color(c32(c.tab_text)))
                                .fill(fill)
                                .min_size(egui::vec2(22.0, 24.0)),
                        );
                        rects.push(r.rect.union(x.rect));
                        if x.on_hover_text("Close Tab (Ctrl+W)").clicked() {
                            close = Some(i);
                        }
                        ui.add_space(4.0);
                    }
                    if let Some(payload) = egui::DragAndDrop::payload::<DraggedTab>(ui.ctx()) {
                        let from = self.app.tabs.iter().position(|d| d.id == payload.0);
                        let pointer = ui.input(|i| i.pointer.interact_pos());
                        if let (Some(from), Some(pointer)) = (from, pointer) {
                            let strip = rects[0].union(rects[rects.len() - 1]);
                            let visible = strip.intersect(ui.clip_rect());
                            if visible.contains(pointer) {
                                let slot = rects.partition_point(|r| r.center().x < pointer.x);
                                let to = slot - usize::from(slot > from);
                                if to != from {
                                    let x = rects.get(slot).map_or(strip.max.x, |r| r.min.x);
                                    ui.painter().vline(
                                        x,
                                        strip.y_range(),
                                        egui::Stroke::new(2.0, c32(c.tab_text)),
                                    );
                                    if ui.input(|i| {
                                        i.pointer.button_released(egui::PointerButton::Primary)
                                    }) {
                                        move_tab = Some((from, to));
                                    }
                                }
                                let dx = if strip.min.x < visible.min.x
                                    && pointer.x < visible.min.x + 20.0
                                {
                                    10.0
                                } else if strip.max.x > visible.max.x
                                    && pointer.x > visible.max.x - 20.0
                                {
                                    -10.0
                                } else {
                                    0.0
                                };
                                if dx != 0.0 {
                                    ui.scroll_with_delta_animation(
                                        egui::vec2(dx, 0.0),
                                        egui::style::ScrollAnimation::none(),
                                    );
                                    ui.ctx().request_repaint();
                                }
                            }
                        }
                    }
                    if self.app.tabs.len() < MAX_TABS {
                        let b = ui.add(
                            egui::Button::new(RichText::new("+").color(c32(c.tab_text)))
                                .fill(c32(c.tab_inactive)),
                        );
                        if b.on_hover_text("New Tab (Ctrl+T)").clicked() {
                            new_tab = true;
                        }
                    }
                });
            });
        if let Some((from, to)) = move_tab {
            self.app.move_tab(from, to);
            self.view.request_focus = true;
            return;
        }
        if let Some(i) = switch {
            self.app.switch_to(i);
            self.view.request_focus = true;
        }
        if let Some(i) = close {
            self.close_tab(i);
        }
        if let Some(i) = close_others {
            self.app.switch_to(i);
            if self.app.close_others(i, false) == CloseOutcome::NeedsConfirm {
                let id = self.app.tabs[i].id;
                self.start_flow(Pending::CloseOthers(id));
            }
            self.after_tabs_changed();
        }
        if close_all {
            if self.app.close_all(false) == CloseOutcome::NeedsConfirm {
                self.start_flow(Pending::CloseAll);
            }
            self.after_tabs_changed();
        }
        if new_tab {
            if let Err(e) = self.app.new_tab() {
                self.error(e.to_string());
            }
            self.after_tabs_changed();
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui, now: f64) {
        let c = self.app.theme.colors();
        let st = self.app.status();
        let mut parts: Vec<String> = st.parts().iter().map(|s| s.to_string()).collect();
        if let Some((msg, t)) = &mut self.flash {
            if t.is_nan() {
                *t = now;
            }
            if now - *t < 4.0 {
                parts[0] = msg.clone();
            } else {
                self.flash = None;
            }
        }
        ui.horizontal(|ui| {
            for (i, p) in parts.iter().enumerate() {
                if p.is_empty() {
                    continue;
                }
                if i > 0 {
                    ui.separator();
                }
                ui.label(RichText::new(p).color(c32(c.status_text)).size(12.0));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{}%", self.app.zoom))
                        .color(c32(c.status_text))
                        .size(12.0),
                );
            });
        });
    }

    // ----- dialogs ----------------------------------------------------------------

    fn dialog(title: &str) -> egui::Window<'_> {
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        // Message boxes / questions (one at a time, modal).
        if let Some(ask) = self.asks.first() {
            let mut answer: Option<Option<bool>> = None;
            let (title, text, kind) = match ask {
                Ask::SaveChanges(id) => {
                    let name = self.index_of(*id).map(|i| self.app.tabs[i].name()).unwrap_or_default();
                    ("XNote".to_string(), format!("Do you want to save changes to {}?", name), 0)
                }
                Ask::OpenAnyway { path, excel: true } => (
                    "Format Tidak Didukung".to_string(),
                    format!(
                        "File Excel Terdeteksi\n\nFile '{}' adalah file Excel binary.\n\nXNote adalah text editor dan tidak dapat membaca format Excel dengan benar.\n\nUntuk membuka file Excel, gunakan:\n\u{2022} Microsoft Excel\n\u{2022} LibreOffice Calc\n\u{2022} Google Sheets\n\nApakah Anda tetap ingin membuka file ini sebagai raw text?",
                        fileio::display_name(path)
                    ),
                    1,
                ),
                Ask::OpenAnyway { path, excel: false } => (
                    "Binary File".to_string(),
                    format!("File '{}' looks like a binary file.\n\nOpen it as raw text anyway?", fileio::display_name(path)),
                    1,
                ),
                Ask::Info { title, text } => (title.clone(), text.clone(), 2),
            };
            // Dim the window behind the modal.
            let screen = ctx.screen_rect();
            egui::Area::new(egui::Id::new("xnote-modal-dim"))
                .order(egui::Order::Middle)
                .fixed_pos(screen.min)
                .show(ctx, |ui| {
                    ui.allocate_response(screen.size(), egui::Sense::click());
                    ui.painter()
                        .rect_filled(screen, 0.0, Color32::from_black_alpha(90));
                });
            Self::dialog(&title)
                .id(egui::Id::new("xnote-ask"))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(text);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| match kind {
                        0 => {
                            if ui.button("  Yes  ").clicked() {
                                answer = Some(Some(true));
                            }
                            if ui.button("  No  ").clicked() {
                                answer = Some(Some(false));
                            }
                            if ui.button("Cancel").clicked() {
                                answer = Some(None);
                            }
                        }
                        1 => {
                            if ui.button("  Yes  ").clicked() {
                                answer = Some(Some(true));
                            }
                            if ui.button("  No  ").clicked() {
                                answer = Some(Some(false));
                            }
                        }
                        _ => {
                            if ui.button("  OK  ").clicked() {
                                answer = Some(Some(true));
                            }
                        }
                    });
                });
            let (enter, esc) =
                ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            if answer.is_none() {
                if esc {
                    answer = Some(if kind == 1 { Some(false) } else { None });
                } else if enter {
                    answer = Some(Some(true));
                }
            }
            if let Some(a) = answer {
                let ask = self.asks.remove(0);
                match ask {
                    Ask::SaveChanges(id) => self.answer_save_changes(id, a),
                    Ask::OpenAnyway { path, .. } => {
                        if a == Some(true) {
                            self.open_file_with(&path, true);
                        }
                    }
                    Ask::Info { .. } => {}
                }
                self.view.request_focus = self.asks.is_empty();
            }
        }

        if self.find.open {
            let mut open = true;
            let mut action = None;
            let title = if self.find.replace { "Replace" } else { "Find" };
            egui::Window::new(title)
                .id(egui::Id::new("xnote-find"))
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    egui::Grid::new("find-grid").num_columns(2).show(ui, |ui| {
                        ui.label("Find what:");
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.find.find).desired_width(220.0),
                        );
                        if self.find.focus {
                            r.request_focus();
                            self.find.focus = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            action = Some(0);
                        }
                        ui.end_row();
                        if self.find.replace {
                            ui.label("Replace with:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.find.replace_with)
                                    .desired_width(220.0),
                            );
                            ui.end_row();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.find.match_case, "Match case");
                        ui.checkbox(&mut self.find.whole_word, "Whole word");
                        ui.checkbox(&mut self.find.up, "Up");
                    });
                    ui.checkbox(&mut self.find.stop_at_edge, "Stop at document edge");
                    ui.horizontal(|ui| {
                        if ui.button("Find Next").clicked() {
                            action = Some(0);
                        }
                        if self.find.replace {
                            if ui.button("Replace").clicked() {
                                action = Some(1);
                            }
                            if ui.button("Replace All").clicked() {
                                action = Some(2);
                            }
                        }
                    });
                    if ui.input(|i| i.key_pressed(Key::Escape)) {
                        action = Some(3);
                    }
                });
            match action {
                Some(0) => {
                    self.find_next(!self.find.up);
                }
                Some(1) => self.replace_one(),
                Some(2) => self.replace_all(),
                Some(3) => open = false,
                _ => {}
            }
            if !open {
                self.find.open = false;
                self.view.request_focus = true;
            }
        }

        if self.goto.open {
            let mut open = true;
            let mut go = false;
            let max = self.app.doc().editor.line_count();
            egui::Window::new("Go to Line / Column")
                .id(egui::Id::new("xnote-goto"))
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Line or line:column:");
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.goto.text).desired_width(100.0),
                        );
                        if self.goto.focus {
                            r.request_focus();
                            self.goto.focus = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            go = true;
                        }
                    });
                    ui.label(format!("Lines 1–{max}; column defaults to 1."));
                    if !self.goto.error.is_empty() {
                        ui.colored_label(Color32::from_rgb(220, 80, 80), &self.goto.error);
                    }
                    ui.horizontal(|ui| {
                        if ui.button("  OK  ").clicked() {
                            go = true;
                        }
                        if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape))
                        {
                            self.goto.open = false;
                        }
                    });
                });
            if go {
                self.goto_line();
            }
            if !open {
                self.goto.open = false;
            }
        }

        if self.font_dlg.open {
            let mut open = true;
            let mut apply = false;
            Self::dialog("Font")
                .id(egui::Id::new("xnote-font"))
                .open(&mut open)
                .show(ctx, |ui| {
                    egui::Grid::new("font-grid").num_columns(2).show(ui, |ui| {
                        ui.label("Font:");
                        egui::ComboBox::from_id_salt("font-name")
                            .width(200.0)
                            .selected_text(self.font_dlg.font.name.clone())
                            .show_ui(ui, |ui| {
                                for n in &self.font_names {
                                    ui.selectable_value(&mut self.font_dlg.font.name, n.clone(), n);
                                }
                            });
                        ui.end_row();
                        ui.label("Size:");
                        egui::ComboBox::from_id_salt("font-size")
                            .selected_text(self.font_dlg.font.size.to_string())
                            .show_ui(ui, |ui| {
                                for s in FONT_SIZES {
                                    ui.selectable_value(
                                        &mut self.font_dlg.font.size,
                                        *s,
                                        s.to_string(),
                                    );
                                }
                            });
                        ui.end_row();
                        ui.label("Style:");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.font_dlg.font.bold, "Bold");
                            ui.checkbox(&mut self.font_dlg.font.italic, "Italic");
                        });
                        ui.end_row();
                    });
                    if self.fonts.find(&self.font_dlg.font.name).is_none()
                        && self.font_dlg.font.name != fonts::BUILTIN_FONT
                    {
                        ui.label(format!(
                            "'{}' is not installed; Consolas or the built-in font is used.",
                            self.font_dlg.font.name
                        ));
                    }
                    ui.horizontal(|ui| {
                        if ui.button("  OK  ").clicked() {
                            apply = true;
                        }
                        if ui.button("Cancel").clicked() {
                            self.font_dlg.open = false;
                        }
                    });
                });
            if apply {
                self.app.set_font(self.font_dlg.font.clone());
                self.font_dlg.open = false;
            }
            if !open {
                self.font_dlg.open = false;
            }
        }

        if self.about {
            let mut open = true;
            Self::dialog("About")
                .id(egui::Id::new("xnote-about"))
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.heading("XNote");
                    ui.label(format!("Version {} (Rust)", APP_VERSION));
                    ui.label("A fast text editor.");
                    ui.label("Press F1 for shortcuts.");
                    ui.add_space(6.0);
                    ui.small("Rust port of dwirx/xnote. MIT License.");
                    if ui.button("  OK  ").clicked() {
                        self.about = false;
                    }
                });
            if !open {
                self.about = false;
            }
        }

        if self.help {
            let mut open = true;
            egui::Window::new("XNote - Keyboard Shortcuts")
                .id(egui::Id::new("xnote-help"))
                .collapsible(false)
                .default_size([560.0, 480.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.label(
                            RichText::new("XNote - Fast and Lightweight Text Editor").strong(),
                        );
                        ui.label(format!("Version {}", APP_VERSION));
                        for (title, rows) in HELP_SECTIONS {
                            ui.add_space(6.0);
                            ui.label(RichText::new(*title).strong());
                            egui::Grid::new(title).num_columns(2).show(ui, |ui| {
                                for (k, v) in *rows {
                                    ui.monospace(*k);
                                    ui.label(*v);
                                    ui.end_row();
                                }
                            });
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("SUPPORTED FILE TYPES / TIPS").strong());
                        for t in HELP_TIPS {
                            ui.label(*t);
                        }
                    });
                });
            if !open {
                self.help = false;
            }
        }
    }

    // ----- session ----------------------------------------------------------------

    fn save_state(&mut self) {
        let mut s = self.app.to_session();
        for (i, d) in self
            .app
            .tabs
            .iter()
            .filter(|d| d.path.is_some())
            .enumerate()
        {
            if let Some(t) = s.tabs.get_mut(i) {
                t.scroll_pos = d.scroll_line as i64;
            }
        }
        if let Err(e) = config::save_session(&s) {
            log_error(&format!("saving session failed: {e}"));
        }
        if let Err(e) = config::save_settings(&self.app.to_settings()) {
            log_error(&format!("saving settings failed: {e}"));
        }
    }

    fn track_window(&mut self, ctx: &egui::Context) {
        ctx.input(|i| {
            let vp = i.viewport();
            let maximized = vp.maximized.unwrap_or(false);
            self.app.window.maximized = maximized;
            if !maximized && vp.minimized != Some(true) {
                if let Some(r) = vp.outer_rect {
                    self.app.window.x = r.min.x.round() as i32;
                    self.app.window.y = r.min.y.round() as i32;
                }
                if let Some(r) = vp.inner_rect {
                    self.app.window.width = r.width().round() as i32;
                    self.app.window.height = r.height().round() as i32;
                }
            }
        });
    }

    fn fingerprint(&self) -> u64 {
        let mut h = 0xcbf29ce484222325u64;
        fnv(&mut h, self.app.current as u64);
        for d in &self.app.tabs {
            fnv(&mut h, d.id);
            fnv(&mut h, d.editor.revision());
            fnv(&mut h, d.editor.cursor() as u64);
            fnv(&mut h, d.scroll_line as u64);
        }
        let w = &self.app.window;
        for v in [w.x, w.y, w.width, w.height, w.maximized as i32] {
            fnv(&mut h, v as u64);
        }
        h
    }
}

fn log_error(msg: &str) {
    eprintln!("xnote: {msg}");
}

impl eframe::App for XNoteGui {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        self.apply_appearance(ctx);
        self.track_window(ctx);

        // Window close (title bar X, Alt+F4, File > Exit).
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.allow_close {
                self.save_state();
            } else {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                // The session is written before asking, like the original WM_CLOSE.
                self.save_state();
                if self.app.modified_tabs().is_empty() {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else {
                    self.start_flow(Pending::Exit);
                }
            }
        }
        if self.allow_close && self.flow.is_none() && !ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }

        // Drag & drop.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        for p in dropped {
            if p.is_dir() {
                continue;
            }
            if !fileio::is_droppable(&p) {
                self.flash(format!(
                    "Unsupported file type: {}",
                    fileio::display_name(&p)
                ));
            }
            self.open_file(&p);
        }

        self.shortcuts(ctx);

        let c = self.app.theme.colors();
        let menu_cmds = egui::TopBottomPanel::top("menu")
            .show(ctx, |ui| self.menu_bar(ui))
            .inner;
        egui::TopBottomPanel::top("tabs")
            .frame(
                egui::Frame::NONE
                    .fill(c32(c.tab_bg))
                    .inner_margin(egui::Margin::symmetric(4, 3)),
            )
            .show(ctx, |ui| self.tab_bar(ui));
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::NONE
                    .fill(c32(c.status_bg))
                    .inner_margin(egui::Margin::symmetric(8, 3)),
            )
            .show(ctx, |ui| self.status_bar(ui, now));

        let opts = ViewOpts {
            theme: c,
            font: self.editor_font(),
            word_wrap: self.app.word_wrap,
            line_numbers: self.app.show_line_numbers,
            relative_numbers: self.app.relative_line_numbers,
            highlight: self.app.highlighting_active(),
        };
        if self.asks.is_empty()
            && !self.find.open
            && !self.goto.open
            && !self.font_dlg.open
            && !self.help
            && !self.about
        {
            // Keep keyboard focus in the editor unless a dialog owns it.
            if ctx.memory(|m| m.focused().is_none()) {
                self.view.request_focus = true;
            }
        }
        let cur = self.app.current;
        let out = egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(c32(c.background)))
            .show(ctx, |ui| {
                let (tabs, vim) = (&mut self.app.tabs, &mut self.app.vim);
                let doc = &mut tabs[cur];
                if !self.view.has(doc.id) {
                    self.view.state(doc.id).restore_line = Some(doc.scroll_line);
                }
                self.view.ui(ui, doc, vim, &opts)
            })
            .inner;
        if !out.vim_commands.is_empty() {
            let fx = self.app.apply_vim(out.vim_commands);
            self.after_tabs_changed();
            self.handle_effects(fx);
        }
        for cmd in menu_cmds {
            self.run(ctx, cmd);
        }

        self.dialogs(ctx);

        let title = self.app.window_title();
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        // Autosave the session every 5 seconds when something changed.
        if now - self.last_autosave >= config::AUTOSAVE_INTERVAL_MS as f64 / 1000.0 {
            self.last_autosave = now;
            let fp = self.fingerprint();
            if self.app.take_session_dirty() || fp != self.fingerprint {
                self.fingerprint = fp;
                self.save_state();
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(
            config::AUTOSAVE_INTERVAL_MS,
        ));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_state();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_bar_drag_reorders_on_release_and_escape_cancels() {
        let mut app = App::new();
        app.new_tab().unwrap();
        app.new_tab().unwrap();
        let active = app.doc().id;
        let mut gui = XNoteGui::new(app);
        let ctx = egui::Context::default();
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 480.0),
                )),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| gui.tab_bar(ui));
            });
            gui.app.tabs.iter().map(|d| d.id).collect::<Vec<_>>()
        };
        let original = frame(vec![]);
        let left = egui::pos2(40.0, 20.0);
        let right = egui::pos2(310.0, 20.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(left)]);
        frame(vec![button(left, true)]);
        assert_eq!(frame(vec![egui::Event::PointerMoved(right)]), original);
        let moved = vec![original[1], original[2], original[0]];
        assert_eq!(frame(vec![button(right, false)]), moved);

        frame(vec![egui::Event::PointerMoved(left)]);
        frame(vec![button(left, true)]);
        frame(vec![egui::Event::PointerMoved(right)]);
        frame(vec![egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(frame(vec![button(right, false)]), moved);
        assert_eq!(gui.app.doc().id, active);
    }

    #[test]
    fn goto_line_and_column() {
        let mut editor = Editor::new("first\né😀z\n\nlast");
        assert!(goto_location(&mut editor, " 2:3 "));
        assert_eq!(editor.cursor(), 8);
        assert!(goto_location(&mut editor, "2"));
        assert_eq!(editor.cursor(), 6);
        assert!(goto_location(&mut editor, "2:100"));
        assert_eq!(editor.cursor(), 9);
        assert!(goto_location(&mut editor, "3:1"));
        assert_eq!(editor.cursor(), 10);
        for bad in ["", "0", "5:1", "2:0", "2:", "2:1:2", "2x"] {
            assert!(!goto_location(&mut editor, bad), "{bad}");
            assert_eq!(editor.cursor(), 10);
        }
    }
}
