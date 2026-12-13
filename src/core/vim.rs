//! Vim emulation (`vim_mode.c`): Normal, Insert, Visual, Visual Line, Command (`:`) and
//! Search (`/`, `?`) modes with counts, operators, motions, text objects and registers.
//!
//! The engine only manipulates an [`Editor`]; anything that needs the application (saving,
//! closing tabs, toggling options, scrolling) is returned as a [`VimCommand`].

use super::editor::{is_word_char, Editor, FindOptions};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VimMode {
    #[default]
    Normal,
    Insert,
    Visual,
    VisualLine,
    Command,
    Search,
}

impl VimMode {
    /// `GetVimModeString`.
    pub fn label(self) -> &'static str {
        match self {
            VimMode::Normal => "NORMAL",
            VimMode::Insert => "INSERT",
            VimMode::Visual => "VISUAL",
            VimMode::VisualLine => "V-LINE",
            VimMode::Command => "COMMAND",
            VimMode::Search => "SEARCH",
        }
    }
}

/// A key press as the engine sees it. Text input arrives as `Char`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Esc,
    Enter,
    Backspace,
    Delete,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollTo {
    Center,
    Top,
    Bottom,
}

/// Work for the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VimCommand {
    Save,
    Quit {
        force: bool,
    },
    SaveQuit,
    QuitAll {
        force: bool,
    },
    /// `:e` without a file name: show the Open dialog.
    Open,
    /// `:e path`.
    OpenPath(String),
    NewTab,
    NextTab,
    PrevTab,
    /// 1-based tab number (`{n}gt`).
    GotoTab(usize),
    FirstTab,
    LastTab,
    SetLineNumbers(bool),
    SetRelativeNumbers(bool),
    SetWrap(bool),
    Scroll(ScrollTo),
    Message(String),
}

/// What the view shows, for H/M/L and page motions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub first_line: usize,
    pub visible_lines: usize,
}

impl Default for Viewport {
    fn default() -> Self {
        Viewport {
            first_line: 0,
            visible_lines: 30,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// False when the key should go to the normal editor (Insert mode typing).
    pub handled: bool,
    pub commands: Vec<VimCommand>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    None,
    Op(char),
    G,
    OpG(char),
    Z,
    Find(char),
    OpFind(char, char),
    Replace,
    TextObj(char, bool),
}

#[derive(Debug, Clone, Copy)]
struct Motion {
    pos: usize,
    linewise: bool,
    inclusive: bool,
}

pub struct Vim {
    enabled: bool,
    mode: VimMode,
    count: Option<usize>,
    op_count: Option<usize>,
    pending: Pending,
    visual_anchor: usize,
    visual_cursor: usize,
    cmdline: String,
    search_pattern: String,
    search_forward: bool,
    search_origin: usize,
    register: String,
    register_linewise: bool,
    last_find: Option<(char, char)>,
}

impl Default for Vim {
    fn default() -> Self {
        Vim {
            enabled: false,
            mode: VimMode::Normal,
            count: None,
            op_count: None,
            pending: Pending::None,
            visual_anchor: 0,
            visual_cursor: 0,
            cmdline: String::new(),
            search_pattern: String::new(),
            search_forward: true,
            search_origin: 0,
            register: String::new(),
            register_linewise: false,
            last_find: None,
        }
    }
}

fn class(c: char, big: bool) -> u8 {
    if c.is_whitespace() {
        0
    } else if big || is_word_char(c) {
        1
    } else {
        2
    }
}

impl Vim {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn mode(&self) -> VimMode {
        self.mode
    }
    pub fn register(&self) -> (&str, bool) {
        (&self.register, self.register_linewise)
    }
    pub fn last_search(&self) -> &str {
        &self.search_pattern
    }

    /// `SetVimModeEnabled`: enabling starts in Normal mode.
    pub fn set_enabled(&mut self, on: bool, ed: Option<&mut Editor>) {
        self.enabled = on;
        self.reset_pending();
        self.mode = VimMode::Normal;
        if let Some(ed) = ed {
            if on {
                ed.clear_secondary();
                let c = ed.cursor();
                ed.set_cursor(c);
                clamp_normal(ed);
            }
            ed.overwrite = false;
        }
    }

    /// Text for the status bar's last part: the mode, or the command line being typed.
    pub fn status_text(&self) -> String {
        if !self.enabled {
            return String::new();
        }
        match self.mode {
            VimMode::Command => format!(":{}", self.cmdline),
            VimMode::Search => format!(
                "{}{}",
                if self.search_forward { '/' } else { '?' },
                self.cmdline
            ),
            m => m.label().to_string(),
        }
    }

    /// Whether the caret should be drawn as a block.
    pub fn block_cursor(&self) -> bool {
        self.enabled
            && matches!(
                self.mode,
                VimMode::Normal | VimMode::Visual | VimMode::VisualLine
            )
    }

    fn reset_pending(&mut self) {
        self.count = None;
        self.op_count = None;
        self.pending = Pending::None;
    }

    fn take_count(&mut self) -> usize {
        let c = self.count.unwrap_or(1) * self.op_count.unwrap_or(1);
        self.count = None;
        self.op_count = None;
        c.max(1)
    }

    fn raw_count(&self) -> Option<usize> {
        match (self.op_count, self.count) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(1) * b.unwrap_or(1)),
        }
    }

    /// Feeds one key. Returns whether it was consumed and any application commands.
    pub fn handle(&mut self, key: Key, ed: &mut Editor, vp: Viewport) -> Outcome {
        let mut out = Outcome {
            handled: true,
            commands: Vec::new(),
        };
        if !self.enabled {
            out.handled = false;
            return out;
        }
        match self.mode {
            VimMode::Insert => {
                if key == Key::Esc || key == Key::Ctrl('[') {
                    self.mode = VimMode::Normal;
                    let p = ed.cursor();
                    let ls = ed.line_start(ed.line_of(p));
                    ed.clear_secondary();
                    ed.set_cursor(if p > ls { p - 1 } else { p });
                    ed.break_undo_group();
                } else {
                    out.handled = false;
                }
            }
            VimMode::Command => self.command_key(key, ed, &mut out),
            VimMode::Search => self.search_key(key, ed, &mut out),
            VimMode::Normal | VimMode::Visual | VimMode::VisualLine => {
                self.normal_key(key, ed, vp, &mut out)
            }
        }
        out
    }

    // ----- command line ------------------------------------------------------------

    fn command_key(&mut self, key: Key, ed: &mut Editor, out: &mut Outcome) {
        match key {
            Key::Esc => {
                self.cmdline.clear();
                self.mode = VimMode::Normal;
            }
            Key::Enter => {
                let cmd = std::mem::take(&mut self.cmdline);
                self.mode = VimMode::Normal;
                self.execute(cmd.trim(), ed, out);
                clamp_normal(ed);
            }
            Key::Backspace => {
                if self.cmdline.pop().is_none() {
                    self.mode = VimMode::Normal;
                }
            }
            Key::Char(c) => self.cmdline.push(c),
            Key::Tab => self.cmdline.push('\t'),
            _ => {}
        }
    }

    /// `VimExecuteCommand`.
    pub fn execute(&mut self, cmd: &str, ed: &mut Editor, out: &mut Outcome) {
        let cmds = &mut out.commands;
        match cmd {
            "" => {}
            "w" => cmds.push(VimCommand::Save),
            "q" => cmds.push(VimCommand::Quit { force: false }),
            "q!" => cmds.push(VimCommand::Quit { force: true }),
            "wq" | "x" => cmds.push(VimCommand::SaveQuit),
            "qa" | "qall" => cmds.push(VimCommand::QuitAll { force: false }),
            "qa!" | "qall!" => cmds.push(VimCommand::QuitAll { force: true }),
            "e" | "edit" => cmds.push(VimCommand::Open),
            "new" | "tabnew" | "enew" => cmds.push(VimCommand::NewTab),
            "tabn" | "tabnext" => cmds.push(VimCommand::NextTab),
            "tabp" | "tabprevious" | "tabN" | "tabNext" => cmds.push(VimCommand::PrevTab),
            "tabfirst" | "tabr" | "tabrewind" => cmds.push(VimCommand::FirstTab),
            "tablast" => cmds.push(VimCommand::LastTab),
            "set nu" | "set number" => cmds.push(VimCommand::SetLineNumbers(true)),
            "set nonu" | "set nonumber" => cmds.push(VimCommand::SetLineNumbers(false)),
            "set rnu" | "set relativenumber" => cmds.push(VimCommand::SetRelativeNumbers(true)),
            "set nornu" | "set norelativenumber" => {
                cmds.push(VimCommand::SetRelativeNumbers(false))
            }
            "set wrap" => cmds.push(VimCommand::SetWrap(true)),
            "set nowrap" => cmds.push(VimCommand::SetWrap(false)),
            "$" => {
                let last = ed.line_count();
                ed.goto_line(last);
            }
            _ => {
                if let Ok(n) = cmd.parse::<usize>() {
                    ed.goto_line(n.max(1));
                    let l = ed.line_of(ed.cursor());
                    let p = ed.line_start(l) + ed.first_non_blank(l);
                    ed.set_cursor(p);
                } else if let Some(path) =
                    cmd.strip_prefix("e ").or_else(|| cmd.strip_prefix("edit "))
                {
                    cmds.push(VimCommand::OpenPath(path.trim().to_string()));
                } else if let Some(path) = cmd
                    .strip_prefix("tabe ")
                    .or_else(|| cmd.strip_prefix("tabedit "))
                {
                    cmds.push(VimCommand::OpenPath(path.trim().to_string()));
                } else {
                    cmds.push(VimCommand::Message(format!(
                        "Not an editor command: {}",
                        cmd
                    )));
                }
            }
        }
    }

    // ----- search ------------------------------------------------------------------

    fn search_opts(forward: bool) -> FindOptions {
        FindOptions {
            match_case: false,
            whole_word: false,
            forward,
            wrap: true,
        }
    }

    fn search_key(&mut self, key: Key, ed: &mut Editor, out: &mut Outcome) {
        match key {
            Key::Esc => {
                self.cmdline.clear();
                self.mode = VimMode::Normal;
                ed.set_cursor(self.search_origin);
            }
            Key::Enter => {
                let pat = std::mem::take(&mut self.cmdline);
                self.mode = VimMode::Normal;
                if pat.is_empty() {
                    ed.set_cursor(self.search_origin);
                    if !self.search_pattern.is_empty() {
                        self.search_next(ed, self.search_forward, out);
                    }
                    return;
                }
                self.search_pattern = pat.clone();
                match self.find_from_origin(ed, &pat) {
                    Some(p) => ed.set_cursor(p),
                    None => {
                        ed.set_cursor(self.search_origin);
                        out.commands
                            .push(VimCommand::Message(format!("Pattern not found: {}", pat)));
                    }
                }
            }
            Key::Backspace => {
                if self.cmdline.pop().is_none() {
                    self.mode = VimMode::Normal;
                    ed.set_cursor(self.search_origin);
                } else {
                    self.preview(ed);
                }
            }
            Key::Char(c) => {
                self.cmdline.push(c);
                self.preview(ed);
            }
            _ => {}
        }
    }

    fn find_from_origin(&self, ed: &Editor, pat: &str) -> Option<usize> {
        let from = if self.search_forward {
            self.search_origin + 1
        } else {
            self.search_origin
        };
        ed.find_from(pat, from, Self::search_opts(self.search_forward))
            .map(|r| r.start)
    }

    /// Realtime preview while typing a search: highlight the match, or stay at the origin.
    fn preview(&mut self, ed: &mut Editor) {
        if self.cmdline.is_empty() {
            ed.set_cursor(self.search_origin);
            return;
        }
        let from = if self.search_forward {
            self.search_origin + 1
        } else {
            self.search_origin
        };
        match ed.find_from(&self.cmdline, from, Self::search_opts(self.search_forward)) {
            Some(r) => ed.set_selection(r.start, r.end),
            None => ed.set_cursor(self.search_origin),
        }
    }

    fn search_next(&mut self, ed: &mut Editor, forward: bool, out: &mut Outcome) -> Option<usize> {
        if self.search_pattern.is_empty() {
            out.commands
                .push(VimCommand::Message("No previous search pattern".into()));
            return None;
        }
        let c = ed.cursor();
        let from = if forward { c + 1 } else { c };
        match ed.find_from(&self.search_pattern, from, Self::search_opts(forward)) {
            Some(r) => Some(r.start),
            None => {
                out.commands.push(VimCommand::Message(format!(
                    "Pattern not found: {}",
                    self.search_pattern
                )));
                None
            }
        }
    }

    // ----- normal / visual -------------------------------------------------------------

    fn visual_cursor_pos(&self, ed: &Editor) -> usize {
        if matches!(self.mode, VimMode::Visual | VimMode::VisualLine) {
            self.visual_cursor
        } else {
            ed.cursor()
        }
    }

    fn update_visual_selection(&self, ed: &mut Editor) {
        let n = ed.len_chars();
        match self.mode {
            VimMode::Visual => {
                let (a, c) = (self.visual_anchor.min(n), self.visual_cursor.min(n));
                if c >= a {
                    ed.set_selection(a, (c + 1).min(n.max(c)));
                } else {
                    ed.set_selection((a + 1).min(n), c);
                }
            }
            VimMode::VisualLine => {
                let la = ed.line_of(self.visual_anchor);
                let lc = ed.line_of(self.visual_cursor);
                if lc >= la {
                    ed.set_selection(ed.line_start(la), ed.line_end(lc));
                } else {
                    ed.set_selection(ed.line_end(la), ed.line_start(lc));
                }
            }
            _ => {}
        }
    }

    fn enter_visual(&mut self, ed: &mut Editor, line: bool) {
        let c = ed.cursor();
        if !matches!(self.mode, VimMode::Visual | VimMode::VisualLine) {
            self.visual_anchor = c;
            self.visual_cursor = c;
        }
        self.mode = if line {
            VimMode::VisualLine
        } else {
            VimMode::Visual
        };
        self.update_visual_selection(ed);
    }

    fn exit_visual(&mut self, ed: &mut Editor) {
        let c = self.visual_cursor.min(ed.len_chars());
        self.mode = VimMode::Normal;
        ed.set_cursor(c);
        clamp_normal(ed);
    }

    fn normal_key(&mut self, key: Key, ed: &mut Editor, vp: Viewport, out: &mut Outcome) {
        let visual = matches!(self.mode, VimMode::Visual | VimMode::VisualLine);

        // Pending single-character arguments.
        match self.pending {
            Pending::Find(kind) | Pending::OpFind(_, kind) => {
                let op = if let Pending::OpFind(op, _) = self.pending {
                    Some(op)
                } else {
                    None
                };
                self.pending = Pending::None;
                if let Key::Char(ch) = key {
                    self.last_find = Some((kind, ch));
                    let count = self.take_count();
                    if let Some(m) = self.find_char(ed, kind, ch, count) {
                        self.apply_motion(op, m, ed, out);
                    }
                } else {
                    self.reset_pending();
                }
                return;
            }
            Pending::Replace => {
                self.pending = Pending::None;
                if let Key::Char(ch) = key {
                    let count = self.take_count();
                    if visual {
                        let s = ed.primary();
                        let text: String = ed
                            .slice(s.range())
                            .chars()
                            .map(|c| if c == '\n' { c } else { ch })
                            .collect();
                        ed.replace_range(s.range(), &text);
                        ed.set_cursor(s.start());
                        self.mode = VimMode::Normal;
                    } else {
                        let p = ed.cursor();
                        let le = ed.line_end(ed.line_of(p));
                        if p + count <= le {
                            let rep: String = std::iter::repeat_n(ch, count).collect();
                            ed.replace_range(p..p + count, &rep);
                            ed.set_cursor(p + count - 1);
                        }
                    }
                } else {
                    self.reset_pending();
                }
                return;
            }
            Pending::TextObj(op, inner) => {
                self.pending = Pending::None;
                if let Key::Char(ch) = key {
                    let at = self.visual_cursor_pos(ed);
                    if let Some((a, b)) = text_object(ed, at, ch, inner) {
                        self.count = None;
                        self.op_count = None;
                        if op == 'v' {
                            if b > a {
                                self.visual_anchor = a;
                                self.visual_cursor = b - 1;
                                self.update_visual_selection(ed);
                            }
                        } else {
                            self.operate(op, a, b, false, ed, out);
                        }
                    }
                }
                self.reset_pending();
                return;
            }
            _ => {}
        }

        // Counts.
        if let Key::Char(c) = key {
            if c.is_ascii_digit()
                && (c != '0' || self.count.is_some())
                && !matches!(self.pending, Pending::G | Pending::Z)
            {
                let d = c.to_digit(10).unwrap() as usize;
                self.count = Some(
                    self.count
                        .unwrap_or(0)
                        .saturating_mul(10)
                        .saturating_add(d)
                        .min(99_999),
                );
                return;
            }
        }

        // Second key of g / z sequences.
        if self.pending == Pending::G || matches!(self.pending, Pending::OpG(_)) {
            let op = if let Pending::OpG(op) = self.pending {
                Some(op)
            } else {
                None
            };
            self.pending = Pending::None;
            match key {
                Key::Char('g') => {
                    let line = self.raw_count().unwrap_or(1).saturating_sub(1);
                    self.count = None;
                    self.op_count = None;
                    let l = line.min(ed.line_count() - 1);
                    let m = Motion {
                        pos: ed.line_start(l) + ed.first_non_blank(l),
                        linewise: true,
                        inclusive: false,
                    };
                    self.apply_motion(op, m, ed, out);
                }
                Key::Char('e') | Key::Char('E') => {
                    let big = key == Key::Char('E');
                    let n = self.take_count();
                    let mut p = self.visual_cursor_pos(ed);
                    for _ in 0..n {
                        p = word_end_backward(ed, p, big);
                    }
                    self.apply_motion(
                        op,
                        Motion {
                            pos: p,
                            linewise: false,
                            inclusive: true,
                        },
                        ed,
                        out,
                    );
                }
                Key::Char('t') if op.is_none() => {
                    match self.count.take() {
                        Some(n) => out.commands.push(VimCommand::GotoTab(n)),
                        None => out.commands.push(VimCommand::NextTab),
                    }
                    self.reset_pending();
                }
                Key::Char('T') if op.is_none() => {
                    out.commands.push(VimCommand::PrevTab);
                    self.reset_pending();
                }
                Key::Char('0') if op.is_none() => {
                    out.commands.push(VimCommand::FirstTab);
                    self.reset_pending();
                }
                Key::Char('$') if op.is_none() => {
                    out.commands.push(VimCommand::LastTab);
                    self.reset_pending();
                }
                Key::Char('~') | Key::Char('u') | Key::Char('U') if visual => {
                    self.case_selection(ed, key);
                }
                _ => self.reset_pending(),
            }
            return;
        }
        if self.pending == Pending::Z {
            self.pending = Pending::None;
            self.count = None;
            match key {
                Key::Char('z') | Key::Char('.') => {
                    out.commands.push(VimCommand::Scroll(ScrollTo::Center))
                }
                Key::Char('t') | Key::Enter => out.commands.push(VimCommand::Scroll(ScrollTo::Top)),
                Key::Char('b') | Key::Char('-') => {
                    out.commands.push(VimCommand::Scroll(ScrollTo::Bottom))
                }
                _ => {}
            }
            return;
        }

        let op = if let Pending::Op(op) = self.pending {
            Some(op)
        } else {
            None
        };

        // Motions (shared by normal, visual and operator-pending).
        if let Some(m) = self.motion(key, ed, vp, op, out) {
            self.apply_motion(op, m, ed, out);
            return;
        }
        if matches!(self.pending, Pending::Find(_)) {
            // f/F/t/T now wait for their character.
            return;
        }
        if out
            .commands
            .iter()
            .any(|c| matches!(c, VimCommand::Message(_)))
        {
            self.reset_pending();
            return;
        }

        // Operator pending: doubled operator, text objects, g/f/t prefixes.
        if let Some(op) = op {
            match key {
                Key::Char(c) if c == op => {
                    let n = self.take_count();
                    let l = ed.line_of(ed.cursor());
                    let last = (l + n - 1).min(ed.line_count() - 1);
                    self.pending = Pending::None;
                    self.operate(op, ed.line_start(l), ed.line_start(last), true, ed, out);
                }
                Key::Char('i') => self.pending = Pending::TextObj(op, true),
                Key::Char('a') => self.pending = Pending::TextObj(op, false),
                Key::Char('g') => self.pending = Pending::OpG(op),
                Key::Char(k @ ('f' | 'F' | 't' | 'T')) => self.pending = Pending::OpFind(op, k),
                _ => self.reset_pending(),
            }
            return;
        }

        if visual {
            self.visual_command(key, ed, out);
            return;
        }
        self.normal_command(key, ed, vp, out);
    }

    fn apply_motion(&mut self, op: Option<char>, m: Motion, ed: &mut Editor, out: &mut Outcome) {
        match op {
            Some(op) => {
                self.pending = Pending::None;
                let start = ed.cursor();
                let mut target = m.pos;
                // "dw"/"cw" on the last word of a line stop at the line end.
                if !m.linewise && !m.inclusive && matches!(op, 'd' | 'c' | 'y') {
                    let ls = ed.line_of(start);
                    if ed.line_of(target) > ls && target > start {
                        let le = ed.line_end(ls);
                        if le > start {
                            target = le;
                        }
                    }
                }
                let (a, b) = if target >= start {
                    (start, target)
                } else {
                    (target, start)
                };
                let b = if m.inclusive && !m.linewise {
                    (b + 1).min(ed.len_chars())
                } else {
                    b
                };
                self.operate(op, a, b, m.linewise, ed, out);
            }
            None => {
                if matches!(self.mode, VimMode::Visual | VimMode::VisualLine) {
                    self.visual_cursor = m.pos.min(ed.len_chars());
                    self.update_visual_selection(ed);
                } else {
                    ed.set_cursor(m.pos);
                    clamp_normal(ed);
                }
            }
        }
        self.count = None;
        self.op_count = None;
    }

    /// Applies an operator to [a, b) (or to whole lines a..=b when linewise).
    fn operate(
        &mut self,
        op: char,
        a: usize,
        b: usize,
        linewise: bool,
        ed: &mut Editor,
        out: &mut Outcome,
    ) {
        let _ = out;
        self.pending = Pending::None;
        if linewise {
            let l1 = ed.line_of(a);
            let l2 = ed.line_of(b);
            let text = (l1..=l2)
                .map(|l| ed.line_text(l))
                .collect::<Vec<_>>()
                .join("\n");
            let (mut s, mut e) = (ed.line_start(l1), ed.line_end(l2));
            match op {
                'y' => {
                    self.set_register(text, true);
                    let c = ed.cursor();
                    if ed.line_of(c) != l1 {
                        let p =
                            ed.line_start(l1) + ed.col_of(c).min(ed.line_len(l1).saturating_sub(1));
                        ed.set_cursor(p);
                    }
                }
                'd' => {
                    self.set_register(text, true);
                    if l2 + 1 < ed.line_count() {
                        e = ed.line_start(l2 + 1);
                    } else if l1 > 0 {
                        s -= 1;
                    }
                    ed.replace_range(s..e, "");
                    let line = l1.min(ed.line_count() - 1);
                    let p = ed.line_start(line) + ed.first_non_blank(line);
                    ed.set_cursor(p);
                }
                'c' => {
                    self.set_register(text, true);
                    let indent: String = ed
                        .line_text(l1)
                        .chars()
                        .take_while(|c| *c == ' ' || *c == '\t')
                        .collect();
                    ed.replace_range(s..e, &indent);
                    self.mode = VimMode::Insert;
                    return;
                }
                '>' | '<' => {
                    ed.set_selection(s, e);
                    if op == '>' {
                        ed.indent_lines();
                    } else {
                        ed.unindent_lines();
                    }
                    let p = ed.line_start(l1) + ed.first_non_blank(l1);
                    ed.set_cursor(p);
                }
                _ => {}
            }
            self.mode = VimMode::Normal;
            clamp_normal(ed);
            return;
        }
        let text = ed.slice(a..b);
        match op {
            'y' => {
                self.set_register(text, false);
                ed.set_cursor(a);
            }
            'd' => {
                self.set_register(text, false);
                if b > a {
                    ed.replace_range(a..b, "");
                }
                ed.set_cursor(a);
            }
            'c' => {
                self.set_register(text, false);
                if b > a {
                    ed.replace_range(a..b, "");
                }
                ed.set_cursor(a);
                self.mode = VimMode::Insert;
                return;
            }
            '>' | '<' => {
                ed.set_selection(a, b.max(a));
                if op == '>' {
                    ed.indent_lines();
                } else {
                    ed.unindent_lines();
                }
                let l = ed.line_of(a);
                let p = ed.line_start(l) + ed.first_non_blank(l);
                ed.set_cursor(p);
            }
            '~' | 'u' | 'U' => {
                let t: String = text
                    .chars()
                    .map(|c| match op {
                        'u' => c.to_lowercase().next().unwrap_or(c),
                        'U' => c.to_uppercase().next().unwrap_or(c),
                        _ => toggle_case(c),
                    })
                    .collect();
                ed.replace_range(a..b, &t);
                ed.set_cursor(a);
            }
            _ => {}
        }
        self.mode = VimMode::Normal;
        clamp_normal(ed);
    }

    fn set_register(&mut self, text: String, linewise: bool) {
        self.register = text;
        self.register_linewise = linewise;
    }

    fn find_char(&self, ed: &Editor, kind: char, ch: char, count: usize) -> Option<Motion> {
        let p = self.visual_cursor_pos(ed);
        let line = ed.line_of(p);
        let ls = ed.line_start(line);
        let le = ed.line_end(line);
        let mut pos = p;
        for i in 0..count {
            match kind {
                'f' | 't' => {
                    let start = if kind == 't' && i == 0 {
                        pos + 2
                    } else {
                        pos + 1
                    };
                    let start = if kind == 't' && i > 0 { pos + 2 } else { start };
                    let found = (start.min(le)..le).find(|&q| ed.char_at(q) == Some(ch))?;
                    pos = if kind == 't' { found - 1 } else { found };
                }
                _ => {
                    let end = if kind == 'T' {
                        pos.saturating_sub(1)
                    } else {
                        pos
                    };
                    let found = (ls..end).rev().find(|&q| ed.char_at(q) == Some(ch))?;
                    pos = if kind == 'T' { found + 1 } else { found };
                }
            }
        }
        Some(Motion {
            pos,
            linewise: false,
            inclusive: matches!(kind, 'f' | 't'),
        })
    }

    /// Resolves a motion key. Returns None for keys that are not motions.
    fn motion(
        &mut self,
        key: Key,
        ed: &mut Editor,
        vp: Viewport,
        op: Option<char>,
        out: &mut Outcome,
    ) -> Option<Motion> {
        let p = self.visual_cursor_pos(ed);
        let line = ed.line_of(p);
        let ls = ed.line_start(line);
        let len = ed.line_len(line);
        let le = ls + len;
        let count_opt = self.raw_count();
        let n = count_opt.unwrap_or(1).max(1);
        let ch = |m: usize| Motion {
            pos: m,
            linewise: false,
            inclusive: false,
        };
        let visual = matches!(self.mode, VimMode::Visual | VimMode::VisualLine);
        let m = match key {
            Key::Char('h') | Key::Left | Key::Backspace => ch(p.saturating_sub(n).max(ls)),
            Key::Char('l') | Key::Right | Key::Char(' ') => {
                let max = if op.is_some() || visual {
                    le
                } else {
                    le.saturating_sub(1).max(ls)
                };
                ch((p + n).min(max))
            }
            Key::Char('j') | Key::Down | Key::Ctrl('n') => self.vertical(ed, n as isize),
            Key::Char('k') | Key::Up | Key::Ctrl('p') => self.vertical(ed, -(n as isize)),
            Key::Char('0') | Key::Home => ch(ls),
            Key::Char('^') => ch(ls + ed.first_non_blank(line)),
            Key::Char('$') | Key::End => {
                let target_line = (line + n - 1).min(ed.line_count() - 1);
                let e = ed.line_end(target_line);
                let pos = if op.is_some() || visual {
                    e.saturating_sub(1).max(ed.line_start(target_line))
                } else {
                    e
                };
                Motion {
                    pos,
                    linewise: false,
                    inclusive: op.is_some() && e > ed.line_start(target_line),
                }
            }
            Key::Char('w') | Key::Char('W') => {
                let big = key == Key::Char('W');
                // "cw" on a word behaves like "ce".
                if op == Some('c') && ed.char_at(p).is_some_and(|c| !c.is_whitespace()) {
                    let mut q = p;
                    for i in 0..n {
                        q = if i == 0 && word_end_at(ed, q, big) {
                            q
                        } else {
                            word_end_forward(ed, q, big)
                        };
                    }
                    Motion {
                        pos: q,
                        linewise: false,
                        inclusive: true,
                    }
                } else {
                    let mut q = p;
                    for _ in 0..n {
                        q = word_forward(ed, q, big);
                    }
                    ch(q)
                }
            }
            Key::Char('b') | Key::Char('B') => {
                let big = key == Key::Char('B');
                let mut q = p;
                for _ in 0..n {
                    q = word_backward(ed, q, big);
                }
                ch(q)
            }
            Key::Char('e') | Key::Char('E') => {
                let big = key == Key::Char('E');
                let mut q = p;
                for _ in 0..n {
                    q = word_end_forward(ed, q, big);
                }
                Motion {
                    pos: q,
                    linewise: false,
                    inclusive: true,
                }
            }
            Key::Char('G') => {
                let l = count_opt
                    .map(|c| c.saturating_sub(1))
                    .unwrap_or(ed.line_count() - 1)
                    .min(ed.line_count() - 1);
                Motion {
                    pos: ed.line_start(l) + ed.first_non_blank(l),
                    linewise: true,
                    inclusive: false,
                }
            }
            Key::Char('H') => {
                self.screen_line(ed, vp.first_line + count_opt.unwrap_or(1).saturating_sub(1))
            }
            Key::Char('M') => {
                self.screen_line(ed, vp.first_line + vp.visible_lines.saturating_sub(1) / 2)
            }
            Key::Char('L') => {
                let bottom =
                    (vp.first_line + vp.visible_lines.saturating_sub(1)).min(ed.line_count() - 1);
                self.screen_line(
                    ed,
                    bottom.saturating_sub(count_opt.unwrap_or(1).saturating_sub(1)),
                )
            }
            Key::Char('%') => Motion {
                pos: matching_bracket(ed, p)?,
                linewise: false,
                inclusive: true,
            },
            Key::Char('}') => {
                let mut l = line;
                for _ in 0..n {
                    l = paragraph_forward(ed, l);
                }
                ch(if l >= ed.line_count() - 1 && ed.line_len(l) > 0 {
                    ed.line_end(l)
                } else {
                    ed.line_start(l)
                })
            }
            Key::Char('{') => {
                let mut l = line;
                for _ in 0..n {
                    l = paragraph_backward(ed, l);
                }
                ch(ed.line_start(l))
            }
            Key::Ctrl('d') => {
                self.vertical(ed, (vp.visible_lines / 2).max(1) as isize * n as isize)
            }
            Key::Ctrl('u') => {
                self.vertical(ed, -((vp.visible_lines / 2).max(1) as isize * n as isize))
            }
            Key::Ctrl('f') | Key::PageDown => {
                self.vertical(ed, vp.visible_lines.max(1) as isize * n as isize)
            }
            Key::Ctrl('b') | Key::PageUp => {
                self.vertical(ed, -(vp.visible_lines.max(1) as isize * n as isize))
            }
            Key::Char('+') | Key::Enter => {
                let l = (line + n).min(ed.line_count() - 1);
                Motion {
                    pos: ed.line_start(l) + ed.first_non_blank(l),
                    linewise: true,
                    inclusive: false,
                }
            }
            Key::Char('-') => {
                let l = line.saturating_sub(n);
                Motion {
                    pos: ed.line_start(l) + ed.first_non_blank(l),
                    linewise: true,
                    inclusive: false,
                }
            }
            Key::Char('_') => {
                let l = (line + n - 1).min(ed.line_count() - 1);
                Motion {
                    pos: ed.line_start(l) + ed.first_non_blank(l),
                    linewise: true,
                    inclusive: false,
                }
            }
            Key::Char(';') | Key::Char(',') => {
                let (kind, c) = self.last_find?;
                let kind = if key == Key::Char(',') {
                    match kind {
                        'f' => 'F',
                        'F' => 'f',
                        't' => 'T',
                        _ => 't',
                    }
                } else {
                    kind
                };
                self.find_char(ed, kind, c, n)?
            }
            Key::Char('n') | Key::Char('N') => {
                let forward = (key == Key::Char('n')) == self.search_forward;
                let save = ed.cursor();
                if visual {
                    ed.set_cursor(self.visual_cursor);
                }
                let r = (0..n).try_fold(ed.cursor(), |c, _| {
                    ed.set_cursor(c);
                    self.search_next(ed, forward, out)
                });
                if visual {
                    ed.set_cursor(save);
                    self.update_visual_selection(ed);
                }
                ch(r?)
            }
            Key::Char('*') | Key::Char('#') => {
                let r = ed.word_range_at(p)?;
                let word = ed.slice(r.clone());
                self.search_pattern = word.clone();
                self.search_forward = key == Key::Char('*');
                let opts = FindOptions {
                    match_case: false,
                    whole_word: true,
                    forward: self.search_forward,
                    wrap: true,
                };
                let from = if self.search_forward { r.end } else { r.start };
                let hit = ed.find_from(&word, from, opts)?;
                ch(hit.start)
            }
            Key::Char('f') | Key::Char('F') | Key::Char('t') | Key::Char('T') if op.is_none() => {
                if let Key::Char(k) = key {
                    self.pending = Pending::Find(k);
                }
                return None;
            }
            _ => return None,
        };
        Some(m)
    }

    fn vertical(&self, ed: &mut Editor, delta: isize) -> Motion {
        let p = self.visual_cursor_pos(ed);
        let line = ed.line_of(p) as isize;
        let target = (line + delta).clamp(0, ed.line_count() as isize - 1) as usize;
        let col = ed.desired_col.unwrap_or_else(|| ed.col_of(p));
        let len = ed.line_len(target);
        let max_col = if self.mode == VimMode::Normal {
            len.saturating_sub(1)
        } else {
            len
        };
        let pos = ed.line_start(target) + col.min(max_col);
        let m = Motion {
            pos,
            linewise: true,
            inclusive: false,
        };
        // keep the wanted column across short lines
        ed.desired_col = Some(col);
        m
    }

    fn screen_line(&self, ed: &Editor, line: usize) -> Motion {
        let l = line.min(ed.line_count() - 1);
        Motion {
            pos: ed.line_start(l) + ed.first_non_blank(l),
            linewise: true,
            inclusive: false,
        }
    }

    fn case_selection(&mut self, ed: &mut Editor, key: Key) {
        let s = ed.primary();
        let op = match key {
            Key::Char('u') => 'u',
            Key::Char('U') => 'U',
            _ => '~',
        };
        let mut out = Outcome::default();
        self.operate(op, s.start(), s.end(), false, ed, &mut out);
    }

    fn visual_command(&mut self, key: Key, ed: &mut Editor, out: &mut Outcome) {
        let s = ed.primary();
        let line_mode = self.mode == VimMode::VisualLine;
        match key {
            Key::Esc | Key::Ctrl('[') | Key::Ctrl('c') => self.exit_visual(ed),
            Key::Char('v') => {
                if line_mode {
                    self.mode = VimMode::Visual;
                    self.update_visual_selection(ed);
                } else {
                    self.exit_visual(ed);
                }
            }
            Key::Char('V') => {
                if line_mode {
                    self.exit_visual(ed);
                } else {
                    self.mode = VimMode::VisualLine;
                    self.update_visual_selection(ed);
                }
            }
            Key::Char('o') | Key::Char('O') => {
                std::mem::swap(&mut self.visual_anchor, &mut self.visual_cursor);
                self.update_visual_selection(ed);
            }
            Key::Char('d') | Key::Char('x') | Key::Delete | Key::Char('X') | Key::Char('D') => {
                let lw = line_mode || matches!(key, Key::Char('X') | Key::Char('D'));
                self.mode = VimMode::Normal;
                self.operate('d', s.start(), s.end(), lw, ed, out);
            }
            Key::Char('y') | Key::Char('Y') => {
                let lw = line_mode || key == Key::Char('Y');
                self.mode = VimMode::Normal;
                self.operate('y', s.start(), s.end(), lw, ed, out);
            }
            Key::Char('c') | Key::Char('s') | Key::Char('C') | Key::Char('S') | Key::Char('R') => {
                let lw =
                    line_mode || matches!(key, Key::Char('C') | Key::Char('S') | Key::Char('R'));
                self.mode = VimMode::Normal;
                self.operate('c', s.start(), s.end(), lw, ed, out);
            }
            Key::Char('>') | Key::Char('<') => {
                let op = if key == Key::Char('>') { '>' } else { '<' };
                let n = self.take_count();
                self.mode = VimMode::Normal;
                let (a, b) = (
                    s.start(),
                    s.end()
                        .saturating_sub(if line_mode { 0 } else { 1 })
                        .max(s.start()),
                );
                for _ in 0..n {
                    self.operate(op, a, b, true, ed, out);
                }
            }
            Key::Char('~') | Key::Char('u') | Key::Char('U') => self.case_selection(ed, key),
            Key::Char('J') => {
                let (l1, l2) = (
                    ed.line_of(s.start()),
                    ed.line_of(s.end().saturating_sub(1).max(s.start())),
                );
                self.mode = VimMode::Normal;
                ed.set_cursor(ed.line_start(l1));
                join_lines(ed, (l2 - l1 + 1).max(2));
            }
            Key::Char('p') | Key::Char('P') => {
                let (reg, lw) = (self.register.clone(), self.register_linewise);
                self.mode = VimMode::Normal;
                self.operate('d', s.start(), s.end(), line_mode, ed, out);
                // put the old register back (vim keeps the replaced text in the register)
                let replaced = (self.register.clone(), self.register_linewise);
                self.register = reg;
                self.register_linewise = lw;
                self.put(ed, key == Key::Char('P') || !line_mode, 1);
                self.register = replaced.0;
                self.register_linewise = replaced.1;
            }
            Key::Char(':') => {
                self.exit_visual(ed);
                self.mode = VimMode::Command;
                self.cmdline.clear();
            }
            Key::Char('r') => self.pending = Pending::Replace,
            Key::Char('g') => self.pending = Pending::G,
            Key::Char('i') | Key::Char('a') => {
                // visual text objects: viw, va(, ...
                self.pending = Pending::TextObj('v', key == Key::Char('i'));
            }
            _ => {}
        }
    }

    fn normal_command(&mut self, key: Key, ed: &mut Editor, vp: Viewport, out: &mut Outcome) {
        let _ = vp;
        let p = ed.cursor();
        let line = ed.line_of(p);
        let ls = ed.line_start(line);
        let le = ed.line_end(line);
        match key {
            Key::Esc | Key::Ctrl('[') => {
                self.reset_pending();
                ed.clear_secondary();
                ed.set_cursor(p);
                clamp_normal(ed);
            }
            Key::Char('i') => {
                self.mode = VimMode::Insert;
                ed.break_undo_group();
            }
            Key::Char('a') => {
                self.mode = VimMode::Insert;
                ed.set_cursor((p + 1).min(le));
                ed.break_undo_group();
            }
            Key::Char('I') => {
                self.mode = VimMode::Insert;
                ed.set_cursor(ls + ed.first_non_blank(line));
                ed.break_undo_group();
            }
            Key::Char('A') => {
                self.mode = VimMode::Insert;
                ed.set_cursor(le);
                ed.break_undo_group();
            }
            Key::Char('o') | Key::Char('O') => {
                let indent: String = ed
                    .line_text(line)
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .collect();
                if key == Key::Char('o') {
                    ed.replace_range(le..le, &format!("\n{}", indent));
                } else {
                    ed.replace_range(ls..ls, &format!("{}\n", indent));
                    let pos = ls + indent.chars().count();
                    ed.set_cursor(pos);
                }
                self.mode = VimMode::Insert;
                self.count = None;
            }
            Key::Char('v') => {
                self.count = None;
                self.enter_visual(ed, false);
            }
            Key::Char('V') => {
                self.count = None;
                self.enter_visual(ed, true);
            }
            Key::Char(':') => {
                self.mode = VimMode::Command;
                self.cmdline.clear();
                if let Some(n) = self.count.take() {
                    // "5:" in vim prefills a range; treat it as a line number
                    self.cmdline = n.to_string();
                }
            }
            Key::Char('/') | Key::Char('?') => {
                self.mode = VimMode::Search;
                self.search_forward = key == Key::Char('/');
                self.search_origin = p;
                self.cmdline.clear();
                self.count = None;
            }
            Key::Char(o @ ('d' | 'c' | 'y' | '>' | '<')) => {
                self.op_count = self.count.take();
                self.pending = Pending::Op(o);
            }
            Key::Char('g') => self.pending = Pending::G,
            Key::Char('z') => self.pending = Pending::Z,
            Key::Char('r') => self.pending = Pending::Replace,
            Key::Char('x') | Key::Delete => {
                let n = self.take_count();
                if le > p {
                    let e = (p + n).min(le);
                    self.set_register(ed.slice(p..e), false);
                    ed.replace_range(p..e, "");
                    ed.set_cursor(p);
                    clamp_normal(ed);
                }
            }
            Key::Char('X') => {
                let n = self.take_count();
                if p > ls {
                    let a = p.saturating_sub(n).max(ls);
                    self.set_register(ed.slice(a..p), false);
                    ed.replace_range(a..p, "");
                    ed.set_cursor(a);
                }
            }
            Key::Char('s') => {
                let n = self.take_count();
                let e = (p + n).min(le);
                self.operate('c', p, e, false, ed, out);
            }
            Key::Char('S') => {
                let n = self.take_count();
                let last = (line + n - 1).min(ed.line_count() - 1);
                self.operate('c', ls, ed.line_start(last), true, ed, out);
            }
            Key::Char('D') => {
                let n = self.take_count();
                let last = (line + n - 1).min(ed.line_count() - 1);
                self.operate('d', p, ed.line_end(last), false, ed, out);
            }
            Key::Char('C') => {
                let n = self.take_count();
                let last = (line + n - 1).min(ed.line_count() - 1);
                self.operate('c', p, ed.line_end(last), false, ed, out);
            }
            Key::Char('Y') => {
                let n = self.take_count();
                let last = (line + n - 1).min(ed.line_count() - 1);
                self.operate('y', ls, ed.line_start(last), true, ed, out);
                ed.set_cursor(p);
            }
            Key::Char('p') | Key::Char('P') => {
                let n = self.take_count();
                self.put(ed, key == Key::Char('P'), n);
            }
            Key::Char('u') => {
                let n = self.take_count();
                for _ in 0..n {
                    if !ed.undo() {
                        out.commands
                            .push(VimCommand::Message("Already at oldest change".into()));
                        break;
                    }
                }
                let c = ed.primary().start();
                ed.set_cursor(c);
                clamp_normal(ed);
            }
            Key::Ctrl('r') => {
                let n = self.take_count();
                for _ in 0..n {
                    if !ed.redo() {
                        out.commands
                            .push(VimCommand::Message("Already at newest change".into()));
                        break;
                    }
                }
                let c = ed.primary().start();
                ed.set_cursor(c);
                clamp_normal(ed);
            }
            Key::Char('J') => {
                let n = self.take_count().max(2);
                join_lines(ed, n);
            }
            Key::Char('~') => {
                let n = self.take_count();
                let e = (p + n).min(le);
                if e > p {
                    let t: String = ed.slice(p..e).chars().map(toggle_case).collect();
                    ed.replace_range(p..e, &t);
                    ed.set_cursor(e.min(le.saturating_sub(1)).max(ls));
                }
            }
            _ => self.reset_pending(),
        }
    }

    /// p / P.
    fn put(&mut self, ed: &mut Editor, before: bool, count: usize) {
        if self.register.is_empty() && !self.register_linewise {
            return;
        }
        let p = ed.cursor();
        let line = ed.line_of(p);
        if self.register_linewise {
            let block = vec![self.register.clone(); count].join("\n");
            if before {
                let ls = ed.line_start(line);
                ed.replace_range(ls..ls, &format!("{}\n", block));
                ed.set_cursor(ls + ed.first_non_blank(line));
            } else {
                let le = ed.line_end(line);
                ed.replace_range(le..le, &format!("\n{}", block));
                let nl = line + 1;
                let pos = ed.line_start(nl) + ed.first_non_blank(nl);
                ed.set_cursor(pos);
            }
        } else {
            let text = self.register.repeat(count);
            let at = if before || ed.line_len(line) == 0 {
                p
            } else {
                (p + 1).min(ed.line_end(line))
            };
            ed.replace_range(at..at, &text);
            let n = text.chars().count();
            ed.set_cursor(at + n.saturating_sub(1));
        }
        clamp_normal(ed);
    }
}

/// Normal mode keeps the caret on a character: never past the last one of a line.
pub fn clamp_normal(ed: &mut Editor) {
    let p = ed.cursor();
    let line = ed.line_of(p);
    let len = ed.line_len(line);
    let ls = ed.line_start(line);
    if len > 0 && p >= ls + len {
        ed.set_cursor(ls + len - 1);
    }
}

fn toggle_case(c: char) -> char {
    if c.is_lowercase() {
        c.to_uppercase().next().unwrap_or(c)
    } else if c.is_uppercase() {
        c.to_lowercase().next().unwrap_or(c)
    } else {
        c
    }
}

/// J: joins `n` lines starting at the caret's line with single spaces.
pub fn join_lines(ed: &mut Editor, n: usize) {
    let line = ed.line_of(ed.cursor());
    let joins = (n - 1).min(ed.line_count() - 1 - line);
    if joins == 0 {
        return;
    }
    let mut caret = ed.cursor();
    let start = ed.line_start(line);
    let end = ed.line_end(line + joins);
    let mut text = ed.line_text(line);
    for l in line + 1..=line + joins {
        let next = ed.line_text(l);
        let trimmed = next.trim_start_matches([' ', '\t']);
        while text.ends_with(' ') || text.ends_with('\t') {
            text.pop();
        }
        caret = start + text.chars().count();
        if !trimmed.is_empty() && !trimmed.starts_with(')') && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(trimmed);
    }
    ed.replace_range(start..end, &text);
    ed.set_cursor(caret);
}

fn char_or_nl(ed: &Editor, p: usize) -> char {
    ed.char_at(p).unwrap_or('\n')
}

/// w / W.
pub fn word_forward(ed: &Editor, mut p: usize, big: bool) -> usize {
    let n = ed.len_chars();
    if p >= n {
        return n;
    }
    let c0 = class(char_or_nl(ed, p), big);
    if c0 != 0 {
        while p < n && class(char_or_nl(ed, p), big) == c0 {
            p += 1;
        }
    }
    // skip whitespace, stopping on an empty line
    while p < n {
        let c = char_or_nl(ed, p);
        if c == '\n' {
            p += 1;
            if p < n && char_or_nl(ed, p) == '\n' {
                return p;
            }
            continue;
        }
        if c.is_whitespace() {
            p += 1;
        } else {
            break;
        }
    }
    p.min(n)
}

/// b / B.
pub fn word_backward(ed: &Editor, mut p: usize, big: bool) -> usize {
    if p == 0 {
        return 0;
    }
    p -= 1;
    while p > 0 && char_or_nl(ed, p).is_whitespace() {
        if char_or_nl(ed, p) == '\n' && char_or_nl(ed, p - 1) == '\n' {
            return p;
        }
        p -= 1;
    }
    let c0 = class(char_or_nl(ed, p), big);
    while p > 0 && class(char_or_nl(ed, p - 1), big) == c0 && c0 != 0 {
        p -= 1;
    }
    p
}

fn word_end_at(ed: &Editor, p: usize, big: bool) -> bool {
    let c = class(char_or_nl(ed, p), big);
    c != 0 && (p + 1 >= ed.len_chars() || class(char_or_nl(ed, p + 1), big) != c)
}

/// e / E.
pub fn word_end_forward(ed: &Editor, mut p: usize, big: bool) -> usize {
    let n = ed.len_chars();
    if n == 0 {
        return 0;
    }
    p += 1;
    while p < n && char_or_nl(ed, p).is_whitespace() {
        p += 1;
    }
    if p >= n {
        return n - 1;
    }
    let c0 = class(char_or_nl(ed, p), big);
    while p + 1 < n && class(char_or_nl(ed, p + 1), big) == c0 {
        p += 1;
    }
    p
}

/// ge / gE.
pub fn word_end_backward(ed: &Editor, p: usize, big: bool) -> usize {
    if p == 0 {
        return 0;
    }
    let c0 = class(char_or_nl(ed, p), big);
    let mut q = p;
    if c0 != 0 {
        while q > 0 && class(char_or_nl(ed, q - 1), big) == c0 {
            q -= 1;
        }
    }
    if q == 0 {
        return 0;
    }
    q -= 1;
    while q > 0 && char_or_nl(ed, q).is_whitespace() {
        q -= 1;
    }
    q
}

/// %: the bracket matching the one at (or after, on the same line) the caret.
pub fn matching_bracket(ed: &Editor, p: usize) -> Option<usize> {
    let line = ed.line_of(p);
    let le = ed.line_end(line);
    let start =
        (p..le).find(|&q| matches!(ed.char_at(q), Some('(' | ')' | '[' | ']' | '{' | '}')))?;
    let c = ed.char_at(start)?;
    let (open, close, forward) = match c {
        '(' => ('(', ')', true),
        '[' => ('[', ']', true),
        '{' => ('{', '}', true),
        ')' => ('(', ')', false),
        ']' => ('[', ']', false),
        _ => ('{', '}', false),
    };
    let mut depth = 0i32;
    if forward {
        for q in start..ed.len_chars() {
            match ed.char_at(q) {
                Some(x) if x == open => depth += 1,
                Some(x) if x == close => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(q);
                    }
                }
                _ => {}
            }
        }
    } else {
        for q in (0..=start).rev() {
            match ed.char_at(q) {
                Some(x) if x == close => depth += 1,
                Some(x) if x == open => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(q);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn is_blank_line(ed: &Editor, l: usize) -> bool {
    ed.line_text(l).trim().is_empty()
}

/// }: next blank line after a paragraph.
pub fn paragraph_forward(ed: &Editor, mut l: usize) -> usize {
    let last = ed.line_count() - 1;
    while l < last && is_blank_line(ed, l) {
        l += 1;
    }
    while l < last && !is_blank_line(ed, l) {
        l += 1;
    }
    l
}

/// {: previous blank line before a paragraph.
pub fn paragraph_backward(ed: &Editor, mut l: usize) -> usize {
    while l > 0 && is_blank_line(ed, l) {
        l -= 1;
    }
    while l > 0 && !is_blank_line(ed, l) {
        l -= 1;
    }
    l
}

/// Text objects: iw aw iW aW i" a" i' a' i` a` i( a( ib ab i{ a{ iB aB i[ a[ i< a<.
/// Returns [start, end).
pub fn text_object(ed: &Editor, p: usize, obj: char, inner: bool) -> Option<(usize, usize)> {
    match obj {
        'w' | 'W' => {
            let big = obj == 'W';
            let n = ed.len_chars();
            if n == 0 {
                return None;
            }
            let p = p.min(n - 1);
            let line = ed.line_of(p);
            let (ls, le) = (ed.line_start(line), ed.line_end(line));
            let c0 = class(char_or_nl(ed, p), big);
            let mut a = p;
            while a > ls && class(char_or_nl(ed, a - 1), big) == c0 {
                a -= 1;
            }
            let mut b = p;
            while b < le && class(char_or_nl(ed, b), big) == c0 {
                b += 1;
            }
            if !inner {
                let mut e = b;
                while e < le && char_or_nl(ed, e).is_whitespace() {
                    e += 1;
                }
                if e > b {
                    b = e;
                } else {
                    while a > ls && char_or_nl(ed, a - 1).is_whitespace() {
                        a -= 1;
                    }
                }
            }
            Some((a, b))
        }
        '"' | '\'' | '\u{60}' => {
            let line = ed.line_of(p);
            let (ls, le) = (ed.line_start(line), ed.line_end(line));
            let quotes: Vec<usize> = (ls..le).filter(|&q| ed.char_at(q) == Some(obj)).collect();
            let mut pair = None;
            for w in quotes.chunks(2) {
                if w.len() == 2 && w[0] <= p && p <= w[1] {
                    pair = Some((w[0], w[1]));
                    break;
                }
            }
            if pair.is_none() {
                // caret before the first quoted string on the line
                pair = quotes
                    .chunks(2)
                    .find(|w| w.len() == 2 && w[0] > p)
                    .map(|w| (w[0], w[1]));
            }
            let (a, b) = pair?;
            if inner {
                Some((a + 1, b))
            } else {
                Some((a, b + 1))
            }
        }
        '(' | ')' | 'b' | '{' | '}' | 'B' | '[' | ']' | '<' | '>' => {
            let (open, close) = match obj {
                '(' | ')' | 'b' => ('(', ')'),
                '{' | '}' | 'B' => ('{', '}'),
                '[' | ']' => ('[', ']'),
                _ => ('<', '>'),
            };
            let mut depth = 0i32;
            let mut a = None;
            let mut q = p.min(ed.len_chars());
            if ed.char_at(q) == Some(close) && q > 0 {
                depth = 1;
                q -= 1;
                // fall through to scan backwards from before the close bracket
            } else if ed.char_at(q) == Some(open) {
                a = Some(q);
            }
            if a.is_none() {
                loop {
                    match ed.char_at(q) {
                        Some(c) if c == close && !(depth == 1 && q == p) => depth += 1,
                        Some(c) if c == open => {
                            if depth == 0 || (depth == 1 && ed.char_at(p) == Some(close)) {
                                a = Some(q);
                                break;
                            }
                            depth -= 1;
                        }
                        _ => {}
                    }
                    if q == 0 {
                        break;
                    }
                    q -= 1;
                }
            }
            let a = a?;
            let b = matching_bracket_from(ed, a, open, close)?;
            if inner {
                Some((a + 1, b))
            } else {
                Some((a, b + 1))
            }
        }
        _ => None,
    }
}

fn matching_bracket_from(ed: &Editor, a: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0;
    for q in a..ed.len_chars() {
        match ed.char_at(q) {
            Some(c) if c == open => depth += 1,
            Some(c) if c == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(q);
                }
            }
            _ => {}
        }
    }
    None
}
