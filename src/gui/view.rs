//! The editor widget: gutter, syntax-coloured text, selections, multiple carets,
//! word wrap, mouse and keyboard input (including routing keys through Vim mode).

use crate::core::app::Document;
use crate::core::editor::Editor;
use crate::core::layout::{self, TAB_WIDTH};
use crate::core::syntax::{self, Language, Token};
use crate::core::theme::{Rgb, ThemeColors};
use crate::core::vim::{self, ScrollTo, Viewport, Vim, VimCommand, VimMode};
use egui::{Color32, Event, FontId, Key, Modifiers, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::HashMap;

pub fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// Options for drawing one frame.
pub struct ViewOpts<'a> {
    pub theme: &'a ThemeColors,
    pub font: FontId,
    pub word_wrap: bool,
    pub line_numbers: bool,
    pub relative_numbers: bool,
    pub highlight: bool,
}

#[derive(Default)]
pub struct ViewOutput {
    pub vim_commands: Vec<VimCommand>,
    /// Something changed (text, caret, scroll): the session should be saved again.
    pub activity: bool,
}

#[derive(Default)]
struct RowCache {
    key: Option<(u64, usize, bool)>,
    /// Row starts per line (wrap mode only).
    starts: Vec<Vec<usize>>,
    /// First row of each line (wrap mode only).
    prefix: Vec<usize>,
    total: usize,
}

#[derive(Default)]
struct HlCache {
    key: Option<(u64, Language)>,
    tokens: Vec<Token>,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Text,
    Column((usize, usize)),
    Scrollbar(f32),
}

/// Per-document view state.
#[derive(Default)]
pub struct ViewState {
    pub scroll_row: f32,
    pub scroll_x: f32,
    rows: RowCache,
    hl: HlCache,
    follow: bool,
    pending_scroll: Option<ScrollTo>,
    pub restore_line: Option<usize>,
    drag: Option<Drag>,
    clicks: (f64, u32, Pos2),
    pub first_line: usize,
    pub visible_rows: usize,
    last_activity: f64,
}

#[derive(Default)]
pub struct EditorView {
    states: HashMap<u64, ViewState>,
    pub request_focus: bool,
}

impl EditorView {
    pub fn has(&self, id: u64) -> bool {
        self.states.contains_key(&id)
    }

    pub fn state(&mut self, id: u64) -> &mut ViewState {
        self.states.entry(id).or_default()
    }

    /// Forget views of closed documents.
    pub fn retain(&mut self, ids: &[u64]) {
        self.states.retain(|k, _| ids.contains(k));
    }

    pub fn scroll_to(&mut self, id: u64, s: ScrollTo) {
        self.state(id).pending_scroll = Some(s);
    }

    pub fn follow_caret(&mut self, id: u64) {
        self.state(id).follow = true;
    }

    pub fn viewport(&mut self, id: u64) -> Viewport {
        let s = self.state(id);
        Viewport {
            first_line: s.first_line,
            visible_lines: s.visible_rows.max(1),
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        doc: &mut Document,
        vim: &mut Vim,
        opts: &ViewOpts,
    ) -> ViewOutput {
        let mut out = ViewOutput::default();
        let id = egui::Id::new(("xnote-editor", doc.id));
        let rect = ui.available_rect_before_wrap();
        let response = ui.interact(rect, id, Sense::click_and_drag());
        if self.request_focus || response.clicked() || response.drag_started() {
            response.request_focus();
            self.request_focus = false;
        }
        let focused = response.has_focus();
        if focused {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }
        let vs = self.states.entry(doc.id).or_default();
        let now = ui.input(|i| i.time);

        // ---- metrics --------------------------------------------------------------
        let (char_w, row_h) = ui.fonts(|f| {
            (
                f.glyph_width(&opts.font, 'M').max(1.0),
                f.row_height(&opts.font).max(1.0),
            )
        });
        let line_count = doc.editor.line_count();
        let gutter_w = if opts.line_numbers {
            (layout::gutter_digits(line_count) as f32 + 1.5) * char_w
        } else {
            0.0
        };
        let scrollbar_w = 10.0;
        let pad = 4.0;
        let text_left = rect.left() + gutter_w + pad;
        let text_w = (rect.width() - gutter_w - pad - scrollbar_w).max(char_w * 4.0);
        let wrap_cols = if opts.word_wrap {
            ((text_w - char_w) / char_w).floor().max(8.0) as usize
        } else {
            0
        };
        let visible_rows = (rect.height() / row_h).floor().max(1.0) as usize;
        vs.visible_rows = visible_rows;
        rebuild_rows(&mut vs.rows, &doc.editor, opts.word_wrap, wrap_cols);
        if let Some(l) = vs.restore_line.take() {
            vs.scroll_row = row_of_line(&vs.rows, opts.word_wrap, l.min(line_count - 1)) as f32;
        }

        // ---- input --------------------------------------------------------------------
        if focused {
            let viewport = Viewport {
                first_line: vs.first_line,
                visible_lines: visible_rows,
            };
            let (changed, cmds) = handle_keys(ui, &mut doc.editor, vim, viewport, visible_rows);
            if changed {
                vs.follow = true;
                vs.last_activity = now;
                out.activity = true;
            }
            out.vim_commands.extend(cmds);
            // Text may have changed: refresh rows before painting.
            rebuild_rows(&mut vs.rows, &doc.editor, opts.word_wrap, wrap_cols);
        }

        // Mouse wheel / zoom handled by caller; scrolling here.
        if response.hovered() {
            let (delta, mods) = ui.input(|i| (i.smooth_scroll_delta, i.modifiers));
            if !mods.command && delta != Vec2::ZERO {
                let (dx, dy) = if mods.shift && delta.x == 0.0 {
                    (delta.y, 0.0)
                } else {
                    (delta.x, delta.y)
                };
                vs.scroll_row -= dy / row_h;
                if !opts.word_wrap {
                    vs.scroll_x = (vs.scroll_x - dx).max(0.0);
                }
                out.activity = true;
            }
        }

        let (pointer, input_mods) = ui.input(|i| (i.pointer.clone(), i.modifiers));
        let scrollbar_rect =
            Rect::from_min_max(Pos2::new(rect.right() - scrollbar_w, rect.top()), rect.max);
        let total_rows = vs.rows.total.max(1);

        // ---- mouse ----------------------------------------------------------------------
        let hit = |vs: &ViewState, ed: &Editor, p: Pos2| -> (usize, usize, usize) {
            let row =
                (vs.scroll_row.floor() + ((p.y - rect.top()) / row_h).floor()).max(0.0) as usize;
            let (line, sub) = line_of_row(
                &vs.rows,
                opts.word_wrap,
                row.min(total_rows - 1),
                ed.line_count(),
            );
            let chars: Vec<char> = ed.line_text(line).chars().collect();
            let cols = layout::columns(&chars, TAB_WIDTH);
            let (rs, re) = row_range(&vs.rows, opts.word_wrap, line, sub, chars.len());
            let base = cols[rs] as f32;
            let colf =
                (p.x - text_left + if opts.word_wrap { 0.0 } else { vs.scroll_x }) / char_w + base;
            let mut i = layout::char_at_col(&cols, colf);
            i = i.clamp(rs, re);
            (ed.line_start(line) + i, line, i)
        };
        if let Some(pos) = pointer.interact_pos() {
            if pointer.primary_pressed() && rect.contains(pos) {
                if scrollbar_rect.contains(pos) {
                    vs.drag = Some(Drag::Scrollbar(pos.y));
                } else {
                    let (p, line, col) = hit(vs, &doc.editor, pos);
                    let mods = input_mods;
                    let (t, n, last) = vs.clicks;
                    let count = if now - t < 0.4 && last.distance(pos) < 4.0 {
                        n + 1
                    } else {
                        1
                    };
                    vs.clicks = (now, count, pos);
                    if pos.x < rect.left() + gutter_w {
                        doc.editor.select_line_at(p);
                        vs.drag = None;
                    } else if mods.alt && mods.shift {
                        vs.drag = Some(Drag::Column((line, col)));
                        doc.editor.column_select((line, col), (line, col));
                    } else if mods.alt {
                        doc.editor.toggle_cursor_at(p);
                        vs.drag = None;
                    } else if count == 2 {
                        doc.editor.select_word_at(p);
                        vs.drag = None;
                    } else if count >= 3 {
                        doc.editor.select_line_at(p);
                        vs.drag = None;
                    } else if mods.shift {
                        let a = doc.editor.primary().anchor;
                        doc.editor.set_selection(a, p);
                        vs.drag = Some(Drag::Text);
                    } else {
                        doc.editor.set_cursor(p);
                        vs.drag = Some(Drag::Text);
                    }
                    if vim.enabled() && matches!(vim.mode(), VimMode::Visual | VimMode::VisualLine)
                    {
                        vim.handle(vim::Key::Esc, &mut doc.editor, Viewport::default());
                        doc.editor.set_cursor(p);
                    }
                    vs.last_activity = now;
                    out.activity = true;
                }
            }
            if pointer.primary_down() {
                match vs.drag {
                    Some(Drag::Text) => {
                        let (p, _, _) = hit(vs, &doc.editor, pos);
                        let a = doc.editor.primary().anchor;
                        if p != doc.editor.primary().head {
                            doc.editor.set_selection(a, p);
                            vs.follow = true;
                        }
                    }
                    Some(Drag::Column(from)) => {
                        let (_, line, col) = hit(vs, &doc.editor, pos);
                        doc.editor.column_select(from, (line, col));
                        vs.follow = true;
                    }
                    Some(Drag::Scrollbar(y0)) => {
                        let dy = pos.y - y0;
                        vs.scroll_row += dy / rect.height() * total_rows as f32;
                        vs.drag = Some(Drag::Scrollbar(pos.y));
                    }
                    None => {}
                }
            }
        }
        if !pointer.primary_down() {
            if vs.drag == Some(Drag::Text)
                && vim.enabled()
                && vim.mode() == VimMode::Normal
                && !doc.editor.has_selection()
            {
                vim::clamp_normal(&mut doc.editor);
            }
            vs.drag = None;
        }

        // ---- scrolling to the caret ---------------------------------------------------
        let caret = doc.editor.cursor();
        let caret_line = doc.editor.line_of(caret);
        let caret_col = caret - doc.editor.line_start(caret_line);
        let caret_row = row_of_pos(&vs.rows, opts.word_wrap, caret_line, caret_col);
        if let Some(s) = vs.pending_scroll.take() {
            vs.scroll_row = match s {
                ScrollTo::Top => caret_row as f32,
                ScrollTo::Center => caret_row as f32 - (visible_rows as f32 / 2.0).floor(),
                ScrollTo::Bottom => caret_row as f32 - visible_rows as f32 + 1.0,
            };
        } else if vs.follow {
            if (caret_row as f32) < vs.scroll_row {
                vs.scroll_row = caret_row as f32;
            } else if caret_row as f32 >= vs.scroll_row + visible_rows as f32 {
                vs.scroll_row = caret_row as f32 - visible_rows as f32 + 1.0;
            }
            if !opts.word_wrap {
                let chars: Vec<char> = doc.editor.line_text(caret_line).chars().collect();
                let cols = layout::columns(&chars, TAB_WIDTH);
                let x = cols[caret_col.min(chars.len())] as f32 * char_w;
                if x < vs.scroll_x {
                    vs.scroll_x = (x - char_w * 4.0).max(0.0);
                } else if x > vs.scroll_x + text_w - char_w * 2.0 {
                    vs.scroll_x = x - text_w + char_w * 6.0;
                }
            }
        }
        vs.follow = false;
        let max_scroll = (total_rows as f32 - 1.0).max(0.0);
        vs.scroll_row = vs.scroll_row.clamp(0.0, max_scroll);
        if opts.word_wrap {
            vs.scroll_x = 0.0;
        }
        let first_row = vs.scroll_row.floor() as usize;
        vs.first_line = line_of_row(
            &vs.rows,
            opts.word_wrap,
            first_row.min(total_rows - 1),
            line_count,
        )
        .0;
        doc.scroll_line = vs.first_line;

        // ---- highlighting ---------------------------------------------------------------
        let hl_on = opts.highlight;
        if hl_on {
            let key = (doc.editor.revision(), doc.language);
            if vs.hl.key != Some(key) {
                vs.hl.tokens = syntax::highlight(&doc.editor.chars(), doc.language);
                vs.hl.key = Some(key);
            }
        }

        // ---- painting ------------------------------------------------------------------
        let th = opts.theme;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, c32(th.background));
        if opts.line_numbers {
            let g = Rect::from_min_max(rect.min, Pos2::new(rect.left() + gutter_w, rect.bottom()));
            painter.rect_filled(g, 0.0, c32(th.line_number_bg));
        }
        let text_clip = Rect::from_min_max(
            Pos2::new(rect.left() + gutter_w, rect.top()),
            Pos2::new(rect.right() - scrollbar_w, rect.bottom()),
        );
        let text_painter = painter.with_clip_rect(text_clip);
        let x_off = if opts.word_wrap { 0.0 } else { vs.scroll_x };
        let sels = doc.editor.selections().to_vec();
        let block = vim.block_cursor() && sels.len() == 1;
        let blink_on =
            !focused || ((now - vs.last_activity) % 1.0) < 0.6 || now - vs.last_activity < 0.6;
        let mut line_cache: Option<(usize, Vec<char>, Vec<usize>)> = None;
        for vr in 0..=visible_rows {
            let row = first_row + vr;
            if row >= total_rows {
                break;
            }
            let (line, sub) = line_of_row(&vs.rows, opts.word_wrap, row, line_count);
            if line_cache.as_ref().map(|c| c.0) != Some(line) {
                let chars: Vec<char> = doc.editor.line_text(line).chars().collect();
                let cols = layout::columns(&chars, TAB_WIDTH);
                line_cache = Some((line, chars, cols));
            }
            let (_, chars, cols) = line_cache.as_ref().unwrap();
            let (rs, re) = row_range(&vs.rows, opts.word_wrap, line, sub, chars.len());
            let y = rect.top() + vr as f32 * row_h;
            let line_start = doc.editor.line_start(line);
            let base_col = cols[rs] as f32;
            let x_of = |i: usize| text_left - x_off + (cols[i] as f32 - base_col) * char_w;
            if line == caret_line && !doc.editor.has_selection() {
                let r = Rect::from_min_size(
                    Pos2::new(text_clip.left(), y),
                    Vec2::new(text_clip.width(), row_h),
                );
                text_painter.rect_filled(r, 0.0, c32(th.current_line));
            }
            // selections
            for s in &sels {
                if s.is_empty() {
                    continue;
                }
                let a = s.start().max(line_start + rs);
                let row_end = line_start + re;
                let ends_here = sub + 1 >= rows_in_line(&vs.rows, opts.word_wrap, line);
                let b = s.end().min(row_end);
                let includes_break = ends_here && s.end() > row_end && line + 1 < line_count;
                if a > b
                    || (a == b && !includes_break)
                    || s.start() > row_end
                    || s.end() < line_start + rs
                {
                    continue;
                }
                let x1 = x_of(a - line_start);
                let mut x2 = x_of(b - line_start);
                if includes_break {
                    x2 += char_w * 0.6;
                }
                let r =
                    Rect::from_min_max(Pos2::new(x1, y), Pos2::new(x2.max(x1 + 1.0), y + row_h));
                text_painter.rect_filled(r, 0.0, c32(th.selection));
            }
            // text
            if re > rs {
                let mut job = egui::text::LayoutJob::default();
                let mut seg = String::new();
                let mut seg_color = c32(th.foreground);
                for i in rs..re {
                    let color = if hl_on {
                        token_color(
                            th,
                            vs.hl
                                .tokens
                                .get(line_start + i)
                                .copied()
                                .unwrap_or_default(),
                        )
                    } else {
                        c32(th.foreground)
                    };
                    if color != seg_color && !seg.is_empty() {
                        job.append(
                            &seg,
                            0.0,
                            egui::TextFormat {
                                font_id: opts.font.clone(),
                                color: seg_color,
                                ..Default::default()
                            },
                        );
                        seg.clear();
                    }
                    seg_color = color;
                    let c = chars[i];
                    if c == '\t' {
                        for _ in 0..cols[i + 1] - cols[i] {
                            seg.push(' ');
                        }
                    } else if (c as u32) < 0x20 {
                        seg.push(char::from_u32(0x2400 + c as u32).unwrap_or('?'));
                    } else {
                        seg.push(c);
                    }
                }
                if !seg.is_empty() {
                    job.append(
                        &seg,
                        0.0,
                        egui::TextFormat {
                            font_id: opts.font.clone(),
                            color: seg_color,
                            ..Default::default()
                        },
                    );
                }
                job.wrap.max_width = f32::INFINITY;
                let galley = ui.fonts(|f| f.layout_job(job));
                text_painter.galley(Pos2::new(text_left - x_off, y), galley, c32(th.foreground));
            }
            // carets
            for s in &sels {
                let h = s.head;
                if h < line_start + rs || h > line_start + re {
                    continue;
                }
                // a caret at a wrapped row boundary belongs to the next row
                if h == line_start + re && re < chars.len() && opts.word_wrap {
                    continue;
                }
                if !blink_on && !block {
                    continue;
                }
                let x = x_of(h - line_start);
                if block {
                    let w = if h - line_start < chars.len() {
                        (cols[h - line_start + 1] - cols[h - line_start]) as f32 * char_w
                    } else {
                        char_w
                    };
                    let r = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w.max(2.0), row_h));
                    let cc = c32(th.cursor);
                    text_painter.rect_filled(
                        r,
                        0.0,
                        Color32::from_rgba_unmultiplied(
                            cc.r(),
                            cc.g(),
                            cc.b(),
                            if focused { 120 } else { 60 },
                        ),
                    );
                } else if doc.editor.overwrite {
                    let r =
                        Rect::from_min_size(Pos2::new(x, y + row_h - 3.0), Vec2::new(char_w, 3.0));
                    text_painter.rect_filled(r, 0.0, c32(th.cursor));
                } else {
                    text_painter.line_segment(
                        [Pos2::new(x, y), Pos2::new(x, y + row_h)],
                        Stroke::new(2.0_f32, c32(th.cursor)),
                    );
                }
                if focused && *s == doc.editor.primary() {
                    let cursor_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(2.0, row_h));
                    ui.ctx().output_mut(|o| {
                        o.ime = Some(egui::output::IMEOutput { rect, cursor_rect })
                    });
                }
            }
            // gutter
            if opts.line_numbers && sub == 0 {
                let label = layout::gutter_label(line, caret_line, opts.relative_numbers);
                let color = if line == caret_line {
                    c32(th.foreground)
                } else {
                    c32(th.line_number)
                };
                painter.text(
                    Pos2::new(rect.left() + gutter_w - char_w * 0.75, y),
                    egui::Align2::RIGHT_TOP,
                    label,
                    opts.font.clone(),
                    color,
                );
            }
        }
        // scrollbar
        if total_rows > visible_rows {
            let track = scrollbar_rect.shrink2(Vec2::new(2.0, 2.0));
            let frac = visible_rows as f32 / (total_rows + visible_rows) as f32;
            let h = (track.height() * frac).max(20.0);
            let t = vs.scroll_row / max_scroll.max(1.0);
            let top = track.top() + (track.height() - h) * t;
            let thumb =
                Rect::from_min_size(Pos2::new(track.left(), top), Vec2::new(track.width(), h));
            let mut col = c32(th.line_number);
            col = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 140);
            painter.rect_filled(thumb, 3.0, col);
        }
        if focused {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }
        if response.hovered() {
            let over_text = pointer
                .hover_pos()
                .is_some_and(|p| p.x > rect.left() + gutter_w && !scrollbar_rect.contains(p));
            if over_text {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
            }
        }
        out
    }
}

fn token_color(th: &ThemeColors, t: Token) -> Color32 {
    c32(match t {
        Token::Default => th.foreground,
        Token::Keyword => th.keyword,
        Token::String => th.string,
        Token::Comment => th.comment,
        Token::Number => th.number,
        Token::Preprocessor => th.preprocessor,
    })
}

fn rebuild_rows(rc: &mut RowCache, ed: &Editor, wrap: bool, cols: usize) {
    let key = (ed.revision(), cols, wrap);
    if rc.key == Some(key) {
        return;
    }
    rc.key = Some(key);
    rc.starts.clear();
    rc.prefix.clear();
    if !wrap {
        rc.total = ed.line_count();
        return;
    }
    let mut total = 0;
    for l in 0..ed.line_count() {
        let chars: Vec<char> = ed.line_text(l).chars().collect();
        let c = layout::columns(&chars, TAB_WIDTH);
        let rows = layout::wrap_rows(&chars, &c, cols);
        rc.prefix.push(total);
        total += rows.len();
        rc.starts.push(rows);
    }
    rc.total = total.max(1);
}

fn rows_in_line(rc: &RowCache, wrap: bool, line: usize) -> usize {
    if wrap {
        rc.starts.get(line).map_or(1, |r| r.len())
    } else {
        1
    }
}

fn line_of_row(rc: &RowCache, wrap: bool, row: usize, line_count: usize) -> (usize, usize) {
    if !wrap || rc.prefix.is_empty() {
        return (row.min(line_count.saturating_sub(1)), 0);
    }
    let line = match rc.prefix.binary_search(&row) {
        Ok(l) => l,
        Err(l) => l.saturating_sub(1),
    };
    let line = line.min(rc.prefix.len() - 1);
    (
        line,
        (row - rc.prefix[line]).min(rows_in_line(rc, wrap, line) - 1),
    )
}

fn row_range(rc: &RowCache, wrap: bool, line: usize, sub: usize, len: usize) -> (usize, usize) {
    if !wrap {
        return (0, len);
    }
    match rc.starts.get(line) {
        Some(r) => {
            let s = r.get(sub).copied().unwrap_or(0).min(len);
            let e = r.get(sub + 1).copied().unwrap_or(len).min(len);
            (s, e)
        }
        None => (0, len),
    }
}

fn row_of_line(rc: &RowCache, wrap: bool, line: usize) -> usize {
    if !wrap {
        line
    } else {
        rc.prefix.get(line).copied().unwrap_or(0)
    }
}

fn row_of_pos(rc: &RowCache, wrap: bool, line: usize, col: usize) -> usize {
    if !wrap {
        return line;
    }
    let base = row_of_line(rc, wrap, line);
    match rc.starts.get(line) {
        Some(r) => base + r.iter().rposition(|&s| s <= col).unwrap_or(0),
        None => base,
    }
}

fn vim_key(key: Key, m: Modifiers) -> Option<vim::Key> {
    if m.command || m.ctrl {
        let c = match key {
            Key::A => 'a',
            Key::B => 'b',
            Key::C => 'c',
            Key::D => 'd',
            Key::E => 'e',
            Key::F => 'f',
            Key::N => 'n',
            Key::P => 'p',
            Key::R => 'r',
            Key::U => 'u',
            Key::Y => 'y',
            Key::OpenBracket => '[',
            _ => return None,
        };
        return Some(vim::Key::Ctrl(c));
    }
    Some(match key {
        Key::Escape => vim::Key::Esc,
        Key::Enter => vim::Key::Enter,
        Key::Backspace => vim::Key::Backspace,
        Key::Delete => vim::Key::Delete,
        Key::Tab => vim::Key::Tab,
        Key::ArrowLeft => vim::Key::Left,
        Key::ArrowRight => vim::Key::Right,
        Key::ArrowUp => vim::Key::Up,
        Key::ArrowDown => vim::Key::Down,
        Key::Home => vim::Key::Home,
        Key::End => vim::Key::End,
        Key::PageUp => vim::Key::PageUp,
        Key::PageDown => vim::Key::PageDown,
        _ => return None,
    })
}

/// Processes this frame's keyboard events for the focused editor.
/// Returns (something changed, vim commands for the app).
fn handle_keys(
    ui: &egui::Ui,
    ed: &mut Editor,
    vim: &mut Vim,
    vp: Viewport,
    page: usize,
) -> (bool, Vec<VimCommand>) {
    let events = ui.input(|i| i.events.clone());
    let mut changed = false;
    let mut cmds = Vec::new();
    for ev in events {
        // Vim gets the first look at everything outside Insert mode.
        if vim.enabled() && vim.mode() != VimMode::Insert {
            let keys: Vec<vim::Key> = match &ev {
                Event::Text(t) => t.chars().map(vim::Key::Char).collect(),
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => vim_key(*key, *modifiers).into_iter().collect(),
                _ => Vec::new(),
            };
            if !keys.is_empty() {
                for k in keys {
                    let o = vim.handle(k, ed, vp);
                    cmds.extend(o.commands);
                    if !o.handled {
                        // switched to Insert mid-event: treat the rest as typing
                        if let vim::Key::Char(c) = k {
                            ed.insert_text(&c.to_string());
                        }
                    }
                }
                changed = true;
                continue;
            }
            if matches!(ev, Event::Key { .. }) {
                continue;
            }
        }
        if vim.enabled() && vim.mode() == VimMode::Insert {
            if let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = &ev
            {
                if *key == Key::Escape || (modifiers.ctrl && *key == Key::OpenBracket) {
                    vim.handle(vim::Key::Esc, ed, vp);
                    changed = true;
                    continue;
                }
            }
        }
        match ev {
            Event::Text(t) => {
                changed |= ed.insert_text(&t);
            }
            Event::Ime(egui::ImeEvent::Commit(t)) => {
                changed |= ed.insert_text(&t);
            }
            Event::Paste(t) => {
                ed.break_undo_group();
                changed |= ed.insert_text(&t);
                ed.break_undo_group();
            }
            Event::Copy => {
                let t = ed.selected_text();
                if !t.is_empty() {
                    ui.ctx().copy_text(t);
                }
            }
            Event::Cut => {
                let t = ed.cut();
                if !t.is_empty() {
                    ui.ctx().copy_text(t);
                    changed = true;
                }
            }
            Event::Key {
                key,
                pressed: true,
                modifiers: m,
                ..
            } => {
                changed |= editor_key(ed, key, m, page);
            }
            _ => {}
        }
    }
    (changed, cmds)
}

/// Standard (non-vim) editing keys.
fn editor_key(ed: &mut Editor, key: Key, m: Modifiers, page: usize) -> bool {
    let ctrl = m.command || m.ctrl;
    let shift = m.shift;
    match key {
        Key::ArrowLeft if !m.alt => {
            if ctrl {
                ed.move_word_left(shift)
            } else {
                ed.move_left(shift)
            }
        }
        Key::ArrowRight if !m.alt => {
            if ctrl {
                ed.move_word_right(shift)
            } else {
                ed.move_right(shift)
            }
        }
        Key::ArrowUp if !m.alt => ed.move_up(shift),
        Key::ArrowDown if !m.alt => ed.move_down(shift),
        Key::Home => {
            if ctrl {
                ed.move_doc_start(shift)
            } else {
                ed.move_home(shift)
            }
        }
        Key::End => {
            if ctrl {
                ed.move_doc_end(shift)
            } else {
                ed.move_end(shift)
            }
        }
        Key::PageUp if !ctrl => ed.page_up(page.saturating_sub(1), shift),
        Key::PageDown if !ctrl => ed.page_down(page.saturating_sub(1), shift),
        Key::Backspace => {
            if ctrl && !ed.has_selection() {
                let c = ed.cursor();
                let p = ed.prev_word_start(c);
                ed.set_selection(p, c);
            }
            return ed.backspace();
        }
        Key::Delete => {
            if shift && !ctrl {
                return false; // Shift+Delete arrives as a Cut event
            }
            if ctrl && !ed.has_selection() {
                let c = ed.cursor();
                let p = ed.next_word_start(c);
                ed.set_selection(c, p);
            }
            return ed.delete_forward();
        }
        Key::Enter => return ed.insert_text("\n"),
        Key::Tab if !ctrl => {
            if shift {
                return ed.unindent_lines();
            }
            if ed.selected_lines().len() > 1 {
                return ed.indent_lines();
            }
            return ed.insert_text("\t");
        }
        Key::Insert if !ctrl && !shift => ed.overwrite = !ed.overwrite,
        Key::Escape => ed.clear_secondary(),
        Key::A if ctrl => ed.select_all(),
        Key::Z if ctrl && !shift => return ed.undo(),
        Key::Z if ctrl && shift => return ed.redo(),
        Key::Y if ctrl => return ed.redo(),
        _ => return false,
    }
    true
}
