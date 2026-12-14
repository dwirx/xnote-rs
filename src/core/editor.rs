//! The text buffer and every editing command the original performs on its RichEdit
//! control (`edit_ops.c`, `multi_cursor.c`, the find/replace code in `dialogs.c`).
//!
//! Text is stored in a [`ropey::Rope`] with `\n` line breaks only (files are normalised
//! on load and their original line ending is restored on save). All positions are
//! *character* indices, matching what the original's status bar shows ("Pos").

use ropey::Rope;
use std::ops::Range;

/// One selection. `head` is where the caret is; `anchor == head` means no selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(pos: usize) -> Self {
        Selection {
            anchor: pos,
            head: pos,
        }
    }
    pub fn new(anchor: usize, head: usize) -> Self {
        Selection { anchor, head }
    }
    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }
    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
    pub fn range(&self) -> Range<usize> {
        self.start()..self.end()
    }
}

#[derive(Clone)]
struct Snapshot {
    rope: Rope,
    sels: Vec<Selection>,
    primary: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    None,
    Typing,
    Deleting,
}

/// Find/replace options (the Find dialog's checkboxes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindOptions {
    pub match_case: bool,
    pub whole_word: bool,
    pub forward: bool,
    pub wrap: bool,
}

impl Default for FindOptions {
    fn default() -> Self {
        FindOptions {
            match_case: false,
            whole_word: false,
            forward: true,
            wrap: true,
        }
    }
}

/// Maximum simultaneous cursors (`MAX_CURSORS`).
pub const MAX_CURSORS: usize = 100;
/// Default undo depth; large files use [`UNDO_LIMIT_LARGE_FILE`].
pub const UNDO_LIMIT: usize = 1000;
pub const UNDO_LIMIT_LARGE_FILE: usize = 100;

/// Normalises any mix of CRLF / CR / LF to LF.
pub fn normalize_newlines(s: &str) -> String {
    if !s.contains('\r') {
        return s.to_string();
    }
    s.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub struct Editor {
    rope: Rope,
    sels: Vec<Selection>,
    primary: usize,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    undo_limit: usize,
    group: Group,
    revision: u64,
    /// Column the caret wants to return to on vertical moves.
    pub desired_col: Option<usize>,
    /// Overwrite (OVR) instead of insert (INS) mode, toggled with the Insert key.
    pub overwrite: bool,
    /// Read-only documents (large-file preview modes) reject every edit.
    pub read_only: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Editor::new("")
    }
}

impl Editor {
    pub fn new(text: &str) -> Self {
        Editor {
            rope: Rope::from_str(&normalize_newlines(text)),
            sels: vec![Selection::caret(0)],
            primary: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            undo_limit: UNDO_LIMIT,
            group: Group::None,
            revision: 0,
            desired_col: None,
            overwrite: false,
            read_only: false,
        }
    }

    pub fn set_undo_limit(&mut self, limit: usize) {
        self.undo_limit = limit.max(1);
        let excess = self.undo.len().saturating_sub(self.undo_limit);
        self.undo.drain(..excess);
    }

    /// Replaces the whole text without recording undo (used when loading a file).
    pub fn reset_text(&mut self, text: &str) {
        self.rope = Rope::from_str(&normalize_newlines(text));
        self.sels = vec![Selection::caret(0)];
        self.primary = 0;
        self.undo.clear();
        self.redo.clear();
        self.group = Group::None;
        self.revision += 1;
        self.desired_col = None;
    }

    /// Appends text at the end without moving the caret or recording undo (Load More).
    pub fn append_unrecorded(&mut self, text: &str) {
        let end = self.rope.len_chars();
        self.rope.insert(end, &normalize_newlines(text));
        self.revision += 1;
    }

    // ----- read access -------------------------------------------------------------

    pub fn rope(&self) -> &Rope {
        &self.rope
    }
    pub fn text(&self) -> String {
        self.rope.to_string()
    }
    pub fn chars(&self) -> Vec<char> {
        self.rope.chars().collect()
    }
    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }
    pub fn is_empty(&self) -> bool {
        self.rope.len_chars() == 0
    }
    /// Increments on every change; used for the modified flag and caches.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn char_at(&self, pos: usize) -> Option<char> {
        (pos < self.rope.len_chars()).then(|| self.rope.char(pos))
    }
    pub fn slice(&self, r: Range<usize>) -> String {
        let n = self.len_chars();
        let a = r.start.min(n);
        let b = r.end.clamp(a, n);
        self.rope.slice(a..b).to_string()
    }
    /// Number of lines; "abc\n" has 2, like the EDIT control.
    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }
    pub fn line_of(&self, pos: usize) -> usize {
        self.rope.char_to_line(pos.min(self.len_chars()))
    }
    pub fn line_start(&self, line: usize) -> usize {
        self.rope
            .line_to_char(line.min(self.line_count().saturating_sub(1)))
    }
    /// Length of a line without its line break.
    pub fn line_len(&self, line: usize) -> usize {
        if line >= self.line_count() {
            return 0;
        }
        let l = self.rope.line(line);
        let n = l.len_chars();
        if n > 0 && l.char(n - 1) == '\n' {
            n - 1
        } else {
            n
        }
    }
    pub fn line_end(&self, line: usize) -> usize {
        self.line_start(line) + self.line_len(line)
    }
    pub fn line_text(&self, line: usize) -> String {
        let s = self.line_start(line);
        self.slice(s..s + self.line_len(line))
    }
    pub(crate) fn line_chars(&self, line: usize) -> Vec<char> {
        let start = self.line_start(line);
        let len = self.line_len(line);
        let mut chars = Vec::with_capacity(len);
        chars.extend(self.rope.slice(start..start + len).chars());
        chars
    }
    pub fn col_of(&self, pos: usize) -> usize {
        pos.min(self.len_chars()) - self.line_start(self.line_of(pos))
    }
    pub fn pos_at(&self, line: usize, col: usize) -> usize {
        let line = line.min(self.line_count() - 1);
        self.line_start(line) + col.min(self.line_len(line))
    }
    /// First non-blank column of a line.
    pub fn first_non_blank(&self, line: usize) -> usize {
        let s = self.line_start(line);
        let n = self.line_len(line);
        (0..n)
            .find(|&i| !matches!(self.rope.char(s + i), ' ' | '\t'))
            .unwrap_or(n)
    }

    pub fn selections(&self) -> &[Selection] {
        &self.sels
    }
    pub fn primary(&self) -> Selection {
        self.sels[self.primary]
    }
    pub fn primary_index(&self) -> usize {
        self.primary
    }
    pub fn cursor(&self) -> usize {
        self.primary().head
    }
    pub fn cursor_count(&self) -> usize {
        self.sels.len()
    }
    pub fn has_selection(&self) -> bool {
        self.sels.iter().any(|s| !s.is_empty())
    }
    /// Selected text of every selection, joined by newlines (what Copy puts on the clipboard).
    pub fn selected_text(&self) -> String {
        self.sels
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| self.slice(s.range()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// `CountWords` from statusbar.c: runs of characters separated by space/tab/CR/LF.
    pub fn word_count(&self) -> usize {
        let mut words = 0;
        let mut in_word = false;
        for c in self.rope.chars() {
            if matches!(c, ' ' | '\t' | '\r' | '\n') {
                in_word = false;
            } else if !in_word {
                in_word = true;
                words += 1;
            }
        }
        words
    }

    // ----- selection management ------------------------------------------------------

    fn clamp(&self, p: usize) -> usize {
        p.min(self.len_chars())
    }

    pub fn set_selection(&mut self, anchor: usize, head: usize) {
        let s = Selection::new(self.clamp(anchor), self.clamp(head));
        self.sels = vec![s];
        self.primary = 0;
        self.group = Group::None;
        self.desired_col = None;
    }

    pub fn set_cursor(&mut self, pos: usize) {
        self.set_selection(pos, pos);
    }

    pub fn select_all(&mut self) {
        let n = self.len_chars();
        self.set_selection(0, n);
    }

    /// Replaces all selections (keeps at most [`MAX_CURSORS`]).
    pub fn set_selections(&mut self, sels: Vec<Selection>, primary: usize) {
        if sels.is_empty() {
            return self.set_cursor(0);
        }
        let n = self.len_chars();
        let mut v: Vec<Selection> = sels
            .into_iter()
            .take(MAX_CURSORS)
            .map(|s| Selection::new(s.anchor.min(n), s.head.min(n)))
            .collect();
        let p = v[primary.min(v.len() - 1)];
        self.normalize_into(&mut v, p);
        self.group = Group::None;
    }

    fn normalize_into(&mut self, v: &mut Vec<Selection>, primary_sel: Selection) {
        v.sort_by_key(|s| (s.start(), s.end()));
        let mut out: Vec<Selection> = Vec::with_capacity(v.len());
        let mut primary = 0;
        for s in v.drain(..) {
            if let Some(last) = out.last_mut() {
                let overlap =
                    s.start() < last.end() || (s.start() == last.start() && s.end() == last.end());
                if overlap {
                    let merged_start = last.start().min(s.start());
                    let merged_end = last.end().max(s.end());
                    let forward = last.head >= last.anchor;
                    *last = if forward {
                        Selection::new(merged_start, merged_end)
                    } else {
                        Selection::new(merged_end, merged_start)
                    };
                    if s == primary_sel {
                        primary = out.len() - 1;
                    }
                    continue;
                }
            }
            if s == primary_sel {
                primary = out.len();
            }
            out.push(s);
        }
        self.sels = out;
        self.primary = primary.min(self.sels.len() - 1);
    }

    /// Keeps only the primary cursor (Esc in multi-cursor mode).
    pub fn clear_secondary(&mut self) {
        let p = self.primary();
        self.sels = vec![p];
        self.primary = 0;
    }

    /// Alt+Click: adds a caret, or removes an existing one at that position.
    pub fn toggle_cursor_at(&mut self, pos: usize) {
        let pos = self.clamp(pos);
        if let Some(i) = self.sels.iter().position(|s| s.is_empty() && s.head == pos) {
            if self.sels.len() > 1 {
                self.sels.remove(i);
                self.primary = self.primary.min(self.sels.len() - 1);
                if i < self.primary {
                    self.primary -= 1;
                }
            }
            return;
        }
        if self.sels.len() >= MAX_CURSORS {
            return;
        }
        let mut v = self.sels.clone();
        let new = Selection::caret(pos);
        v.push(new);
        self.normalize_into(&mut v, new);
        self.group = Group::None;
    }

    /// Alt+Shift drag: one selection per line between two (line, column) corners.
    pub fn column_select(&mut self, from: (usize, usize), to: (usize, usize)) {
        let (l1, l2) = (from.0.min(to.0), from.0.max(to.0));
        let l2 = l2.min(self.line_count() - 1);
        let mut v = Vec::new();
        for line in l1..=l2 {
            if v.len() >= MAX_CURSORS {
                break;
            }
            v.push(Selection::new(
                self.pos_at(line, from.1),
                self.pos_at(line, to.1),
            ));
        }
        let primary = if to.0 >= from.0 { v.len() - 1 } else { 0 };
        let p = v[primary];
        self.normalize_into(&mut v, p);
        self.group = Group::None;
    }

    /// Word boundaries around `pos` (letters, digits, underscore).
    pub fn word_range_at(&self, pos: usize) -> Option<Range<usize>> {
        let n = self.len_chars();
        let pos = pos.min(n);
        let mut a = pos;
        while a > 0 && is_word_char(self.rope.char(a - 1)) {
            a -= 1;
        }
        let mut b = pos;
        while b < n && is_word_char(self.rope.char(b)) {
            b += 1;
        }
        (a < b).then_some(a..b)
    }

    /// Ctrl+D with a selection (`MultiCursor_SelectNextOccurrence`): with an empty primary
    /// selection selects the word at the caret, otherwise adds the next occurrence of the
    /// selected text (case-sensitive, wrapping) as a new selection.
    pub fn select_next_occurrence(&mut self) -> bool {
        let p = self.primary();
        if p.is_empty() {
            return match self.word_range_at(p.head) {
                Some(r) => {
                    self.sels[self.primary] = Selection::new(r.start, r.end);
                    true
                }
                None => false,
            };
        }
        let needle: Vec<char> = self.slice(p.range()).chars().collect();
        if needle.is_empty() || needle.len() >= 256 || self.sels.len() >= MAX_CURSORS {
            return false;
        }
        let hay = self.chars();
        let after = self.sels.iter().map(|s| s.end()).max().unwrap_or(0);
        let found = find_in(&hay, &needle, after, true, false, true).filter(|r| {
            !self
                .sels
                .iter()
                .any(|s| s.start() == r.start && s.end() == r.end)
        });
        match found {
            Some(r) => {
                let mut v = self.sels.clone();
                let new = Selection::new(r.start, r.end);
                v.push(new);
                self.normalize_into(&mut v, new);
                true
            }
            None => false,
        }
    }

    // ----- undo ----------------------------------------------------------------------

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            rope: self.rope.clone(),
            sels: self.sels.clone(),
            primary: self.primary,
        }
    }

    fn begin(&mut self, group: Group) {
        if group != Group::None && group == self.group {
            return;
        }
        self.undo.push(self.snapshot());
        if self.undo.len() > self.undo_limit {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.group = group;
    }

    fn restore(&mut self, s: Snapshot) {
        self.rope = s.rope;
        self.sels = s.sels;
        self.primary = s.primary;
        self.revision += 1;
        self.group = Group::None;
        self.desired_col = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(s) => {
                let cur = self.snapshot();
                self.redo.push(cur);
                self.restore(s);
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(s) => {
                let cur = self.snapshot();
                self.undo.push(cur);
                self.restore(s);
                true
            }
            None => false,
        }
    }

    /// Ends the current typing group so the next edit becomes its own undo step.
    pub fn break_undo_group(&mut self) {
        self.group = Group::None;
    }

    // ----- low level edits -----------------------------------------------------------

    /// Replaces a range with text as a single undo step and puts the caret after it.
    pub fn replace_range(&mut self, r: Range<usize>, text: &str) -> bool {
        if self.read_only {
            return false;
        }
        self.begin(Group::None);
        let end = self.raw_replace(r, text);
        self.sels = vec![Selection::caret(end)];
        self.primary = 0;
        true
    }

    /// Applies a replacement without touching undo; returns the end of the inserted text.
    fn raw_replace(&mut self, r: Range<usize>, text: &str) -> usize {
        let n = self.len_chars();
        let a = r.start.min(n);
        let b = r.end.clamp(a, n);
        if b > a {
            self.rope.remove(a..b);
        }
        let text = normalize_newlines(text);
        self.rope.insert(a, &text);
        self.revision += 1;
        self.desired_col = None;
        a + text.chars().count()
    }

    /// Runs one edit per selection (from the last to the first) and re-places carets.
    /// `f` returns (range to replace, replacement, caret offset from range start).
    fn edit_each<F>(&mut self, group: Group, mut f: F) -> bool
    where
        F: FnMut(&Editor, Selection) -> Option<(Range<usize>, String, usize)>,
    {
        if self.read_only {
            return false;
        }
        let order: Vec<usize> = {
            let mut idx: Vec<usize> = (0..self.sels.len()).collect();
            idx.sort_by_key(|&i| std::cmp::Reverse(self.sels[i].start()));
            idx
        };
        let plans: Vec<Option<(Range<usize>, String, usize)>> =
            order.iter().map(|&i| f(self, self.sels[i])).collect();
        if plans.iter().all(|p| p.is_none()) {
            return false;
        }
        self.begin(group);
        let mut carets: Vec<(usize, usize)> = Vec::new(); // (selection index, caret)
        for (k, &i) in order.iter().enumerate() {
            let sel = self.sels[i];
            match &plans[k] {
                Some((r, text, off)) => {
                    let removed = r.end - r.start;
                    let inserted = normalize_newlines(text).chars().count();
                    self.raw_replace(r.clone(), text);
                    let delta = inserted as isize - removed as isize;
                    for c in carets.iter_mut() {
                        c.1 = (c.1 as isize + delta).max(0) as usize;
                    }
                    carets.push((i, r.start + off));
                }
                None => carets.push((i, sel.head)),
            }
        }
        let primary_idx = self.primary;
        let mut v: Vec<Selection> = Vec::with_capacity(carets.len());
        let mut primary_sel = Selection::caret(0);
        carets.sort_by_key(|c| c.0);
        for (i, c) in carets {
            let s = Selection::caret(c.min(self.len_chars()));
            if i == primary_idx {
                primary_sel = s;
            }
            v.push(s);
        }
        self.normalize_into(&mut v, primary_sel);
        true
    }

    // ----- typing --------------------------------------------------------------------

    /// Types/pastes text at every caret, replacing selections. Honours overwrite mode
    /// for single characters.
    pub fn insert_text(&mut self, text: &str) -> bool {
        let text = normalize_newlines(text);
        let typing = text.chars().count() == 1;
        let overwrite = self.overwrite && typing && text != "\n";
        let group = if typing { Group::Typing } else { Group::None };
        let len = text.chars().count();
        self.edit_each(group, |ed, s| {
            let mut r = s.range();
            if overwrite && s.is_empty() && r.end < ed.line_end(ed.line_of(r.end)) {
                r.end += 1;
            }
            Some((r, text.clone(), len))
        })
    }

    pub fn backspace(&mut self) -> bool {
        self.edit_each(Group::Deleting, |_, s| {
            if !s.is_empty() {
                Some((s.range(), String::new(), 0))
            } else if s.head > 0 {
                Some((s.head - 1..s.head, String::new(), 0))
            } else {
                None
            }
        })
    }

    pub fn delete_forward(&mut self) -> bool {
        let n = self.len_chars();
        self.edit_each(Group::Deleting, |_, s| {
            if !s.is_empty() {
                Some((s.range(), String::new(), 0))
            } else if s.head < n {
                Some((s.head..s.head + 1, String::new(), 0))
            } else {
                None
            }
        })
    }

    /// Deletes every selection; returns false when nothing was selected.
    pub fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        self.edit_each(Group::None, |_, s| {
            (!s.is_empty()).then(|| (s.range(), String::new(), 0))
        })
    }

    /// Cut: returns the removed text (empty when nothing was selected).
    pub fn cut(&mut self) -> String {
        if self.read_only {
            return String::new();
        }
        let t = self.selected_text();
        self.delete_selection();
        t
    }

    // ----- caret movement ------------------------------------------------------------

    fn move_all<F>(&mut self, extend: bool, mut f: F)
    where
        F: FnMut(&Editor, Selection) -> usize,
    {
        let primary_before = self.primary;
        let mut v: Vec<Selection> = Vec::with_capacity(self.sels.len());
        let mut p = Selection::caret(0);
        for (i, s) in self.sels.clone().into_iter().enumerate() {
            let head = f(self, s).min(self.len_chars());
            let ns = if extend {
                Selection::new(s.anchor, head)
            } else {
                Selection::caret(head)
            };
            if i == primary_before {
                p = ns;
            }
            v.push(ns);
        }
        self.normalize_into(&mut v, p);
        self.group = Group::None;
    }

    pub fn move_left(&mut self, extend: bool) {
        self.desired_col = None;
        self.move_all(extend, |_, s| {
            if !extend && !s.is_empty() {
                s.start()
            } else {
                s.head.saturating_sub(1)
            }
        });
    }

    pub fn move_right(&mut self, extend: bool) {
        self.desired_col = None;
        self.move_all(extend, |ed, s| {
            if !extend && !s.is_empty() {
                s.end()
            } else {
                (s.head + 1).min(ed.len_chars())
            }
        });
    }

    fn vertical(&mut self, delta: isize, extend: bool) {
        let want = self
            .desired_col
            .unwrap_or_else(|| self.col_of(self.cursor()));
        let primary_col = want;
        self.move_all(extend, |ed, s| {
            let line = ed.line_of(s.head) as isize;
            let target = line + delta;
            let col = if s.head == ed.cursor() {
                primary_col
            } else {
                ed.col_of(s.head)
            };
            if target < 0 {
                0
            } else if target as usize >= ed.line_count() {
                ed.len_chars()
            } else {
                ed.pos_at(target as usize, col)
            }
        });
        self.desired_col = Some(want);
    }

    pub fn move_up(&mut self, extend: bool) {
        self.vertical(-1, extend);
    }
    pub fn move_down(&mut self, extend: bool) {
        self.vertical(1, extend);
    }
    pub fn page_up(&mut self, lines: usize, extend: bool) {
        self.vertical(-(lines.max(1) as isize), extend);
    }
    pub fn page_down(&mut self, lines: usize, extend: bool) {
        self.vertical(lines.max(1) as isize, extend);
    }

    pub fn move_home(&mut self, extend: bool) {
        self.desired_col = None;
        self.move_all(extend, |ed, s| ed.line_start(ed.line_of(s.head)));
    }
    pub fn move_end(&mut self, extend: bool) {
        self.desired_col = None;
        self.move_all(extend, |ed, s| ed.line_end(ed.line_of(s.head)));
    }
    pub fn move_doc_start(&mut self, extend: bool) {
        self.desired_col = None;
        self.move_all(extend, |_, _| 0);
    }
    pub fn move_doc_end(&mut self, extend: bool) {
        self.desired_col = None;
        self.move_all(extend, |ed, _| ed.len_chars());
    }

    /// Ctrl+Left: start of the previous word.
    pub fn move_word_left(&mut self, extend: bool) {
        self.desired_col = None;
        self.move_all(extend, |ed, s| ed.prev_word_start(s.head));
    }
    /// Ctrl+Right: start of the next word.
    pub fn move_word_right(&mut self, extend: bool) {
        self.desired_col = None;
        self.move_all(extend, |ed, s| ed.next_word_start(s.head));
    }

    pub fn prev_word_start(&self, mut p: usize) -> usize {
        while p > 0 && self.rope.char(p - 1).is_whitespace() {
            p -= 1;
        }
        if p > 0 {
            let cls = char_class(self.rope.char(p - 1));
            while p > 0
                && char_class(self.rope.char(p - 1)) == cls
                && !self.rope.char(p - 1).is_whitespace()
            {
                p -= 1;
            }
        }
        p
    }

    pub fn next_word_start(&self, mut p: usize) -> usize {
        let n = self.len_chars();
        if p < n && !self.rope.char(p).is_whitespace() {
            let cls = char_class(self.rope.char(p));
            while p < n
                && char_class(self.rope.char(p)) == cls
                && !self.rope.char(p).is_whitespace()
            {
                p += 1;
            }
        }
        while p < n && self.rope.char(p).is_whitespace() {
            p += 1;
        }
        p
    }

    /// Double-click: select the word (or the run of punctuation/space) at `pos`.
    pub fn select_word_at(&mut self, pos: usize) {
        let n = self.len_chars();
        let pos = pos.min(n);
        if let Some(r) = self.word_range_at(pos) {
            return self.set_selection(r.start, r.end);
        }
        if pos < n {
            let line_end = self.line_end(self.line_of(pos));
            self.set_selection(pos, (pos + 1).min(line_end.max(pos + 1)));
        } else {
            self.set_cursor(pos);
        }
    }

    /// Triple-click: select the whole line including its break.
    pub fn select_line_at(&mut self, pos: usize) {
        let line = self.line_of(pos);
        let start = self.line_start(line);
        let end = if line + 1 < self.line_count() {
            self.line_start(line + 1)
        } else {
            self.len_chars()
        };
        self.set_selection(start, end);
    }

    // ----- line operations (edit_ops.c) ---------------------------------------------

    /// Lines covered by the primary selection (a selection ending at column 0 of a
    /// line does not include that line).
    pub fn selected_lines(&self) -> Range<usize> {
        let s = self.primary();
        let first = self.line_of(s.start());
        let mut last = self.line_of(s.end());
        if last > first && s.end() == self.line_start(last) {
            last -= 1;
        }
        first..last + 1
    }

    fn lines_block(&self, lines: &Range<usize>) -> (usize, usize) {
        let start = self.line_start(lines.start);
        let end = self.line_end(lines.end - 1);
        (start, end)
    }

    /// Ctrl+D (no selection): duplicate the current line(s) below, caret on the copy.
    pub fn duplicate_line(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        self.clear_secondary();
        let lines = self.selected_lines();
        let (start, end) = self.lines_block(&lines);
        let block = self.slice(start..end);
        let sel = self.primary();
        self.begin(Group::None);
        self.raw_replace(end..end, &format!("\n{}", block));
        let shift = block.chars().count() + 1;
        self.sels = vec![Selection::new(sel.anchor + shift, sel.head + shift)];
        self.primary = 0;
        true
    }

    /// Ctrl+Shift+K: delete the current line(s).
    pub fn delete_line(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        self.clear_secondary();
        let lines = self.selected_lines();
        let mut start = self.line_start(lines.start);
        let end;
        if lines.end < self.line_count() {
            end = self.line_start(lines.end);
        } else {
            end = self.len_chars();
            if lines.start > 0 {
                start -= 1; // take the preceding line break
            }
        }
        if start == end {
            return false;
        }
        self.begin(Group::None);
        self.raw_replace(start..end, "");
        let caret = start.min(self.len_chars());
        let caret = self.line_start(self.line_of(caret));
        self.sels = vec![Selection::caret(caret.min(self.len_chars()))];
        self.primary = 0;
        true
    }

    /// Alt+Up.
    pub fn move_line_up(&mut self) -> bool {
        self.move_lines(-1)
    }
    /// Alt+Down.
    pub fn move_line_down(&mut self) -> bool {
        self.move_lines(1)
    }

    fn move_lines(&mut self, dir: isize) -> bool {
        if self.read_only {
            return false;
        }
        self.clear_secondary();
        let lines = self.selected_lines();
        if (dir < 0 && lines.start == 0) || (dir > 0 && lines.end >= self.line_count()) {
            return false;
        }
        let sel = self.primary();
        let (bs, be) = self.lines_block(&lines);
        let block = self.slice(bs..be);
        self.begin(Group::None);
        if dir < 0 {
            let prev = lines.start - 1;
            let ps = self.line_start(prev);
            let pe = self.line_end(prev);
            let prev_text = self.slice(ps..pe);
            self.raw_replace(ps..be, &format!("{}\n{}", block, prev_text));
            let shift = prev_text.chars().count() + 1;
            self.sels = vec![Selection::new(sel.anchor - shift, sel.head - shift)];
        } else {
            let next = lines.end;
            let ns = self.line_start(next);
            let ne = self.line_end(next);
            let next_text = self.slice(ns..ne);
            self.raw_replace(bs..ne, &format!("{}\n{}", next_text, block));
            let shift = next_text.chars().count() + 1;
            self.sels = vec![Selection::new(sel.anchor + shift, sel.head + shift)];
        }
        self.primary = 0;
        true
    }

    /// Ctrl+/: toggles a line comment on the selected lines. Lines are uncommented when
    /// every non-blank selected line already starts (after indentation) with `prefix`.
    pub fn toggle_comment(&mut self, prefix: &str, suffix: &str) -> bool {
        if self.read_only {
            return false;
        }
        self.clear_secondary();
        let lines = self.selected_lines();
        let single = lines.len() == 1;
        let targets: Vec<usize> = lines
            .clone()
            .filter(|&l| single || self.first_non_blank(l) < self.line_len(l))
            .collect();
        if targets.is_empty() {
            return false;
        }
        let all_commented = targets.iter().all(|&l| {
            let t = self.line_text(l);
            let fnb = self.first_non_blank(l);
            t.chars().skip(fnb).collect::<String>().starts_with(prefix)
        });
        let sel = self.primary();
        self.begin(Group::None);
        let plen = prefix.chars().count() as isize;
        let slen = suffix.chars().count() as isize;
        let mut new_anchor = sel.anchor as isize;
        let mut new_head = sel.head as isize;
        for &l in targets.iter().rev() {
            let ls = self.line_start(l);
            let fnb = self.first_non_blank(l);
            let insert_at = ls + fnb;
            let le = self.line_end(l);
            let mut delta_before = 0isize; // change at insert_at
            if all_commented {
                if !suffix.is_empty() {
                    let t = self.line_text(l);
                    if t.ends_with(suffix)
                        && t.chars().count() as isize >= fnb as isize + plen + slen
                    {
                        self.raw_replace(le - slen as usize..le, "");
                    }
                }
                self.raw_replace(insert_at..insert_at + plen as usize, "");
                delta_before -= plen;
            } else {
                if !suffix.is_empty() {
                    self.raw_replace(le..le, suffix);
                }
                self.raw_replace(insert_at..insert_at, prefix);
                delta_before += plen;
            }
            for p in [&mut new_anchor, &mut new_head] {
                if *p as usize >= insert_at {
                    *p = (*p + delta_before).max(insert_at as isize);
                }
            }
        }
        self.sels = vec![Selection::new(
            new_anchor.max(0) as usize,
            new_head.max(0) as usize,
        )];
        self.primary = 0;
        let n = self.len_chars();
        let s = self.sels[0];
        self.sels[0] = Selection::new(s.anchor.min(n), s.head.min(n));
        true
    }

    /// Format → Indent: a tab at the start of each selected line; selects the lines.
    pub fn indent_lines(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        self.clear_secondary();
        let lines = self.selected_lines();
        self.begin(Group::None);
        for l in lines.clone().rev() {
            let s = self.line_start(l);
            self.raw_replace(s..s, "\t");
        }
        let (a, b) = self.lines_block(&lines);
        self.sels = vec![Selection::new(a, b)];
        self.primary = 0;
        true
    }

    /// Shift+Tab: remove one tab or up to four spaces from each selected line.
    pub fn unindent_lines(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        self.clear_secondary();
        let lines = self.selected_lines();
        let sel = self.primary();
        let mut removals: Vec<(usize, usize)> = Vec::new();
        for l in lines.clone() {
            let s = self.line_start(l);
            let t: Vec<char> = self.line_text(l).chars().take(4).collect();
            let k = if t.first() == Some(&'\t') {
                1
            } else {
                t.iter().take_while(|&&c| c == ' ').count()
            };
            if k > 0 {
                removals.push((s, k));
            }
        }
        if removals.is_empty() {
            return false;
        }
        self.begin(Group::None);
        let mut anchor = sel.anchor;
        let mut head = sel.head;
        for &(s, k) in removals.iter().rev() {
            self.raw_replace(s..s + k, "");
            for p in [&mut anchor, &mut head] {
                if *p > s {
                    *p = s.max(p.saturating_sub(k));
                }
            }
        }
        self.sels = vec![Selection::new(anchor, head)];
        self.primary = 0;
        true
    }

    /// Moves to the start of a 1-based line, clamped to the last line.
    pub fn goto_line(&mut self, line: usize) -> bool {
        if line < 1 {
            return false;
        }
        let l = (line - 1).min(self.line_count() - 1);
        let p = self.line_start(l);
        self.set_cursor(p);
        true
    }

    // ----- find & replace ------------------------------------------------------------

    /// Finds `pattern` relative to the primary selection (after it going forward,
    /// before it going backward) and selects the match.
    pub fn find_next(&mut self, pattern: &str, opts: FindOptions) -> bool {
        let p = self.primary();
        let from = if opts.forward { p.end() } else { p.start() };
        self.select_match_from(pattern, from, opts)
    }

    fn select_match_from(&mut self, pattern: &str, from: usize, opts: FindOptions) -> bool {
        match self.find_from(pattern, from, opts) {
            Some(r) => {
                self.set_selection(r.start, r.end);
                true
            }
            None => false,
        }
    }

    pub fn find_from(&self, pattern: &str, from: usize, opts: FindOptions) -> Option<Range<usize>> {
        let needle: Vec<char> = pattern.chars().collect();
        let (&first, rest) = needle.split_first()?;
        let stop = self.len_chars().checked_sub(needle.len())? + 1;
        let split = from.min(stop);
        let scan = |mut indexes: Range<usize>| {
            let start = if opts.forward {
                indexes.start
            } else {
                indexes.end
            };
            let mut chars = self.rope.chars_at(start);
            let matches = |i: &usize| {
                let lead = if opts.forward {
                    chars.next()
                } else {
                    chars.prev()
                };
                if !lead.is_some_and(|c| eq_char(c, first, !opts.match_case)) {
                    return false;
                }
                (rest.is_empty() || {
                    let mut tail = chars.clone();
                    // `prev` leaves the iterator before the candidate's first character.
                    if !opts.forward {
                        tail.next();
                    }
                    rest.iter()
                        .zip(tail)
                        .all(|(&a, b)| eq_char(a, b, !opts.match_case))
                }) && (!opts.whole_word || self.whole_word_at(*i..*i + needle.len()))
            };
            if opts.forward {
                indexes.find(matches)
            } else {
                indexes.rev().find(matches)
            }
        };
        let (first, second) = if opts.forward {
            (split..stop, 0..split)
        } else {
            (0..split, split..stop)
        };
        scan(first)
            .or_else(|| if opts.wrap { scan(second) } else { None })
            .map(|i| i..i + needle.len())
    }

    fn whole_word_at(&self, range: Range<usize>) -> bool {
        (range.start == 0 || !self.rope.char(range.start - 1).is_alphanumeric())
            && !self.char_at(range.end).is_some_and(char::is_alphanumeric)
    }

    /// "Replace": replaces the current selection if it matches, then finds the next match.
    /// Returns true when a replacement happened.
    pub fn replace_current(&mut self, pattern: &str, replacement: &str, opts: FindOptions) -> bool {
        self.replace_and_find(pattern, replacement, opts).0
    }

    pub(crate) fn replace_and_find(
        &mut self,
        pattern: &str,
        replacement: &str,
        opts: FindOptions,
    ) -> (bool, bool) {
        if self.read_only || pattern.is_empty() {
            return (false, false);
        }
        let sel = self.primary();
        let matches = {
            let mut selected = self.rope.slice(sel.range()).chars();
            pattern.chars().all(|p| {
                selected
                    .next()
                    .is_some_and(|c| eq_char(c, p, !opts.match_case))
            }) && selected.next().is_none()
                && (!opts.whole_word || self.whole_word_at(sel.range()))
        };
        if matches {
            self.replace_range(sel.range(), replacement);
        }
        let from = if opts.forward {
            self.primary().end()
        } else {
            sel.start()
        };
        (matches, self.select_match_from(pattern, from, opts))
    }

    /// "Replace All": one undo step; returns the number of replacements.
    pub fn replace_all(&mut self, pattern: &str, replacement: &str, opts: FindOptions) -> usize {
        if self.read_only || pattern.is_empty() {
            return 0;
        }
        let needle: Vec<char> = pattern.chars().collect();
        let hay = self.chars();
        let mut ranges = Vec::new();
        let mut i = 0;
        while let Some(r) = find_in(&hay, &needle, i, true, !opts.match_case, false) {
            i = r.end;
            if !opts.whole_word || is_whole_word(&hay, &r) {
                ranges.push(r);
            } else {
                i = r.start + 1;
            }
        }
        if ranges.is_empty() {
            return 0;
        }
        self.begin(Group::None);
        for r in ranges.iter().rev() {
            self.raw_replace(r.clone(), replacement);
        }
        let n = self.len_chars();
        let c = self.cursor().min(n);
        self.sels = vec![Selection::caret(c)];
        self.primary = 0;
        ranges.len()
    }
}

/// Searches in the order the dialog does (forward from "from", or backward before it,
/// wrapping when asked) and honours "match case" and "whole word".
pub fn search(
    hay: &[char],
    needle: &[char],
    from: usize,
    opts: FindOptions,
) -> Option<Range<usize>> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let last = hay.len() - needle.len();
    let from = from.min(hay.len());
    let fold = !opts.match_case;
    let ok = |i: usize| {
        matches_at(hay, needle, i, fold)
            && (!opts.whole_word || is_whole_word(hay, &(i..i + needle.len())))
    };
    let split = from.min(last + 1);
    let hit = if opts.forward {
        (from..=last).find(|&i| ok(i)).or_else(|| {
            if opts.wrap {
                (0..split).find(|&i| ok(i))
            } else {
                None
            }
        })
    } else {
        (0..split).rev().find(|&i| ok(i)).or_else(|| {
            if opts.wrap {
                (split..=last).rev().find(|&i| ok(i))
            } else {
                None
            }
        })
    };
    hit.map(|i| i..i + needle.len())
}

fn char_class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if is_word_char(c) {
        1
    } else {
        2
    }
}

fn eq_char(a: char, b: char, fold: bool) -> bool {
    a == b
        || fold
            && if a.is_ascii() && b.is_ascii() {
                a.eq_ignore_ascii_case(&b)
            } else {
                a.to_lowercase().eq(b.to_lowercase())
            }
}

fn matches_at(hay: &[char], needle: &[char], i: usize, fold: bool) -> bool {
    i + needle.len() <= hay.len()
        && hay[i..i + needle.len()]
            .iter()
            .zip(needle)
            .all(|(&a, &b)| eq_char(a, b, fold))
}

/// Plain substring search over chars. Forward searches start at `from`; backward searches
/// find the last match that starts before `from`. With `wrap` the search continues from
/// the other end.
pub fn find_in(
    hay: &[char],
    needle: &[char],
    from: usize,
    forward: bool,
    fold: bool,
    wrap: bool,
) -> Option<Range<usize>> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let last = hay.len() - needle.len();
    let from = from.min(hay.len());
    if forward {
        let hit = (from..=last).find(|&i| matches_at(hay, needle, i, fold));
        let hit = hit.or_else(|| {
            if wrap {
                (0..from.min(last + 1)).find(|&i| matches_at(hay, needle, i, fold))
            } else {
                None
            }
        });
        hit.map(|i| i..i + needle.len())
    } else {
        let hit = (0..from.min(last + 1))
            .rev()
            .find(|&i| matches_at(hay, needle, i, fold));
        let hit = hit.or_else(|| {
            if wrap {
                (from.min(last + 1)..=last)
                    .rev()
                    .find(|&i| matches_at(hay, needle, i, fold))
            } else {
                None
            }
        });
        hit.map(|i| i..i + needle.len())
    }
}

/// The Find dialog's "whole word": no alphanumeric character on either side.
pub fn is_whole_word(hay: &[char], r: &Range<usize>) -> bool {
    let before = r.start == 0 || !hay[r.start - 1].is_alphanumeric();
    let after = r.end >= hay.len() || !hay[r.end].is_alphanumeric();
    before && after
}
