//! Vim engine behaviour, key by key (expected results checked against Vim).

use xnote::core::editor::Editor;
use xnote::core::vim::{Key, Viewport, Vim, VimMode};

fn run(text: &str, cursor: usize, keys: &str) -> (String, usize, Vim) {
    let mut ed = Editor::new(text);
    ed.set_cursor(cursor);
    let mut vim = Vim::new();
    vim.set_enabled(true, Some(&mut ed));
    feed(&mut vim, &mut ed, keys);
    (ed.text(), ed.cursor(), vim)
}

fn feed(vim: &mut Vim, ed: &mut Editor, keys: &str) {
    let mut chars = keys.chars().peekable();
    while let Some(c) = chars.next() {
        let k = match c {
            '\u{1b}' => Key::Esc,
            '\n' => Key::Enter,
            '^' if chars.peek().is_some_and(|n| n.is_ascii_lowercase()) => {
                Key::Ctrl(chars.next().unwrap())
            }
            c => Key::Char(c),
        };
        let out = vim.handle(
            k,
            ed,
            Viewport {
                first_line: 0,
                visible_lines: 10,
            },
        );
        if !out.handled {
            ed.insert_text(&c.to_string());
        }
    }
}

#[test]
fn motions() {
    let t = "hello world foo\nsecond line\n";
    assert_eq!(run(t, 0, "w").1, 6);
    assert_eq!(run(t, 0, "2w").1, 12);
    assert_eq!(run(t, 0, "e").1, 4);
    assert_eq!(run(t, 0, "$").1, 14);
    assert_eq!(run(t, 14, "0").1, 0);
    assert_eq!(run(t, 0, "j").1, 16);
    assert_eq!(run(t, 0, "G").1, 28);
    assert_eq!(run(t, 20, "gg").1, 0);
    assert_eq!(run(t, 0, "fo").1, 4);
    assert_eq!(run(t, 0, "fo;").1, 7);
    assert_eq!(run(t, 0, "to").1, 3);
    assert_eq!(run("  indented", 9, "^").1, 2);
    assert_eq!(run("a (b c) d", 2, "%").1, 6);
    assert_eq!(run(t, 12, "b").1, 6);
}

#[test]
fn operators() {
    assert_eq!(run("one two three", 0, "dw").0, "two three");
    assert_eq!(run("one two three", 0, "d2w").0, "three");
    assert_eq!(run("one two three", 4, "D").0, "one ");
    assert_eq!(run("one two three", 4, "cwXX\u{1b}").0, "one XX three");
    assert_eq!(run("a\nb\nc\n", 0, "dd").0, "b\nc\n");
    assert_eq!(run("a\nb\nc\n", 0, "2dd").0, "c\n");
    assert_eq!(run("a\nb\nc\n", 0, "yyp").0, "a\na\nb\nc\n");
    assert_eq!(run("a\nb\nc\n", 2, "ddP").0, "a\nb\nc\n");
    assert_eq!(run("abc", 0, "x").0, "bc");
    assert_eq!(run("abc", 0, "3x").0, "");
    assert_eq!(run("abc", 0, "rz").0, "zbc");
    assert_eq!(run("abc", 0, "~").0, "Abc");
    assert_eq!(run("a\nb", 0, "J").0, "a b");
    assert_eq!(
        run("x", 0, ">>").0,
        "\tx",
        "indent inserts a tab like EditIndent"
    );
    assert_eq!(run("    x", 0, "<<").0, "x");
    assert_eq!(run("say (hello world) now", 7, "di(").0, "say () now");
    assert_eq!(
        run("say \"hi there\" now", 6, "ci\"yo\u{1b}").0,
        "say \"yo\" now"
    );
    assert_eq!(run("one two three", 5, "daw").0, "one three");
    assert_eq!(run("one two", 0, "dwu").0, "one two");
    assert_eq!(run("one two", 0, "dwu^r").0, "two");
}

#[test]
fn insert_commands() {
    assert_eq!(run("abc", 0, "iX\u{1b}").0, "Xabc");
    assert_eq!(run("abc", 0, "aX\u{1b}").0, "aXbc");
    assert_eq!(run("abc", 1, "AX\u{1b}").0, "abcX");
    assert_eq!(run("  abc", 4, "IX\u{1b}").0, "  Xabc");
    assert_eq!(run("a\nb", 0, "oX\u{1b}").0, "a\nX\nb");
    assert_eq!(run("a\nb", 2, "OX\u{1b}").0, "a\nX\nb");
    let (_, cur, vim) = run("abc", 0, "A\u{1b}");
    assert_eq!(vim.mode(), VimMode::Normal);
    assert_eq!(cur, 2, "Esc moves the cursor left like Vim");
}

#[test]
fn visual_mode() {
    assert_eq!(run("one two three", 0, "vwd").0, "wo three");
    assert_eq!(run("a\nb\nc\n", 0, "Vjd").0, "c\n");
    assert_eq!(run("abc", 0, "vlU").0, "ABc");
    assert_eq!(run("a\nb\n", 0, "Vy").2.register(), ("a", true));
    let (_, _, vim) = run("abc", 0, "v");
    assert_eq!(vim.mode(), VimMode::Visual);
    assert_eq!(vim.status_text(), "VISUAL", "same label as GetVimModeName");
    let (_, _, vim) = run("abc", 0, "V");
    assert_eq!(vim.mode(), VimMode::VisualLine);
}

#[test]
fn search() {
    let t = "foo bar foo baz foo";
    assert_eq!(run(t, 0, "/foo\n").1, 8);
    assert_eq!(run(t, 0, "/foo\nn").1, 16);
    assert_eq!(run(t, 0, "/foo\nnN").1, 8);
    assert_eq!(run(t, 0, "*").1, 8);
    assert_eq!(run(t, 0, "/zzz\n").1, 0);
    let (_, cur, _) = run(t, 0, "/ba\u{1b}");
    assert_eq!(cur, 0, "Esc restores the cursor");
}

#[test]
fn counts_and_dot_free_repeat() {
    assert_eq!(run("a\nb\nc\nd\n", 0, "3j").1, 6);
    assert_eq!(run("abcdef", 0, "3l").1, 3);
    assert_eq!(run("abcdef", 5, "10h").1, 0);
}
