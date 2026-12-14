//! Display geometry for the editor view: tab expansion, wide characters and word wrap.
//! Kept GUI-free so it can be unit tested.

use unicode_width::UnicodeWidthChar;

pub const TAB_WIDTH: usize = 4;

/// Width of one character in columns (tabs are handled by [`columns`]).
pub fn char_cols(c: char) -> usize {
    match c {
        '\t' => 1,
        c if (c as u32) < 0x20 => 1,
        c => c.width().unwrap_or(1),
    }
}

/// `cols[i]` is the display column where character `i` starts; `cols[len]` is the total width.
pub fn columns(line: &[char], tab: usize) -> Vec<usize> {
    let tab = tab.max(1);
    let mut v = Vec::with_capacity(line.len() + 1);
    let mut col = 0;
    for &c in line {
        v.push(col);
        col += if c == '\t' {
            tab - col % tab
        } else {
            char_cols(c)
        };
    }
    v.push(col);
    v
}

/// The character boundary nearest to a (fractional) display column in `columns` output.
pub fn char_at_col(cols: &[usize], col: f32) -> usize {
    if cols.is_empty() || col <= 0.0 {
        return 0;
    }
    let mut lo = 0;
    let mut hi = cols.len() - 1;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if col < (cols[mid] + cols[mid + 1]) as f32 / 2.0 {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}

/// Start index of every visual row of a line wrapped at `width` columns. Breaks after
/// the last space that fits, otherwise mid-word. Always returns at least `[0]`.
pub fn wrap_rows(line: &[char], cols: &[usize], width: usize) -> Vec<usize> {
    let mut rows = vec![0];
    let width = width.max(1);
    let n = line.len();
    let mut start = 0;
    while start < n {
        let base = cols[start];
        // furthest end so that the row fits
        let mut end = start;
        while end < n && cols[end + 1] - base <= width {
            end += 1;
        }
        if end >= n {
            break;
        }
        if end == start {
            end = start + 1; // a single over-wide character
        } else if line[end] == ' ' || line[end] == '\t' {
            end += 1; // the breaking space hangs at the end of the row
        } else if let Some(sp) = (start + 1..=end)
            .rev()
            .find(|&i| line[i - 1] == ' ' || line[i - 1] == '\t')
        {
            end = sp;
        }
        if end >= n {
            break;
        }
        rows.push(end);
        start = end;
    }
    rows
}

/// Converts a tab-containing line to what is painted (tabs become spaces).
pub fn expand_tabs(line: &[char], cols: &[usize]) -> String {
    let mut s = String::with_capacity(line.len());
    for (i, &c) in line.iter().enumerate() {
        if c == '\t' {
            for _ in 0..cols[i + 1] - cols[i] {
                s.push(' ');
            }
        } else if (c as u32) < 0x20 {
            s.push(char::from_u32(0x2400 + c as u32).unwrap_or('?'));
        } else {
            s.push(c);
        }
    }
    s
}

/// Width in columns of the gutter for `line_count` lines (`CalculateLineNumberWidth`).
pub fn gutter_digits(line_count: usize) -> usize {
    line_count.max(1).to_string().len().max(3)
}

/// What the gutter shows for `line` (0-based). Relative mode shows the distance to the
/// caret line and the absolute number on the caret line itself.
pub fn gutter_label(line: usize, caret_line: usize, relative: bool) -> String {
    if relative && line != caret_line {
        line.abs_diff(caret_line).to_string()
    } else {
        (line + 1).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn tabs_and_wide_chars() {
        assert_eq!(columns(&chars("a\tb"), 4), vec![0, 1, 4, 5]);
        assert_eq!(columns(&chars("\t\t"), 4), vec![0, 4, 8]);
        assert_eq!(columns(&chars("漢a"), 4), vec![0, 2, 3]);
        assert_eq!(
            expand_tabs(&chars("a\tb"), &columns(&chars("a\tb"), 4)),
            "a   b"
        );
    }

    #[test]
    fn hit_testing() {
        let c = columns(&chars("abc"), 4);
        assert_eq!(char_at_col(&c, 0.4), 0);
        assert_eq!(char_at_col(&c, 0.6), 1);
        assert_eq!(char_at_col(&c, 10.0), 3);
        assert_eq!(char_at_col(&c, -1.0), 0);
        let c = columns(&chars("a\t漢\u{301}z"), 4);
        // Compare against the linear reference, including repeated column boundaries.
        for quarter in 1..=32 {
            let x = quarter as f32 / 4.0;
            let expected = c
                .windows(2)
                .position(|pair| x < (pair[0] + pair[1]) as f32 / 2.0)
                .unwrap_or(c.len() - 1);
            assert_eq!(char_at_col(&c, x), expected, "x={x}");
        }
    }

    #[test]
    fn wrapping() {
        let l = chars("hello world foo");
        let c = columns(&l, 4);
        assert_eq!(wrap_rows(&l, &c, 11), vec![0, 12]);
        assert_eq!(wrap_rows(&l, &c, 100), vec![0]);
        let long = chars("abcdefghij");
        let c = columns(&long, 4);
        assert_eq!(wrap_rows(&long, &c, 4), vec![0, 4, 8]);
        assert_eq!(wrap_rows(&[], &[0], 4), vec![0]);
        let wide = chars("漢漢漢");
        let c = columns(&wide, 4);
        assert_eq!(wrap_rows(&wide, &c, 1), vec![0, 1, 2]);
    }

    #[test]
    fn gutter() {
        assert_eq!(gutter_digits(5), 3);
        assert_eq!(gutter_digits(12345), 5);
        assert_eq!(gutter_label(9, 4, false), "10");
        assert_eq!(gutter_label(9, 4, true), "5");
        assert_eq!(gutter_label(4, 4, true), "5");
    }
}
