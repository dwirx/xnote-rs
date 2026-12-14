//! End-to-end tests of the application model: the same calls the GUI makes for menus,
//! shortcuts and dialogs, against real files in a temporary folder.

use std::fs;
use xnote::core::app::{App, CloseOutcome, Effect, OpenError, OpenOutcome, SaveOutcome};
use xnote::core::config::{self, Session, MAX_TABS};
use xnote::core::editor::FindOptions;
use xnote::core::fileio::{self, Encoding, FileMode, LineEnding, LoadError};
use xnote::core::syntax::Language;
use xnote::core::theme::ThemeId;
use xnote::core::vim::{Key, Viewport, VimCommand};

fn vp() -> Viewport {
    Viewport {
        first_line: 0,
        visible_lines: 30,
    }
}

fn keys(app: &mut App, s: &str) -> Vec<Effect> {
    let mut cmds = Vec::new();
    for c in s.chars() {
        let k = match c {
            '\n' => Key::Enter,
            '\u{1b}' => Key::Esc,
            c => Key::Char(c),
        };
        let cur = app.current;
        let out = app.vim.handle(k, &mut app.tabs[cur].editor, vp());
        if !out.handled {
            app.tabs[cur].editor.insert_text(&c.to_string());
        }
        cmds.extend(out.commands);
    }
    app.apply_vim(cmds)
}

#[test]
fn open_edit_save_keeps_crlf_and_bom() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("notes.txt");
    fs::write(&p, b"\xEF\xBB\xBFline one\r\nline two\r\n").unwrap();
    let mut app = App::new();
    let r = app.open_path(&p, false).unwrap();
    assert_eq!(
        r,
        OpenOutcome::Opened {
            index: 0,
            mode: FileMode::Normal
        },
        "blank Untitled tab is reused"
    );
    assert_eq!(app.tabs.len(), 1);
    let d = app.doc();
    assert_eq!(d.line_ending, LineEnding::Crlf);
    assert_eq!(d.encoding, Encoding::Utf8Bom);
    assert_eq!(d.editor.text(), "line one\nline two\n");
    assert_eq!(app.window_title(), "notes.txt - XNote");

    app.doc_mut().editor.set_cursor(0);
    app.doc_mut().editor.insert_text("NEW ");
    assert!(app.doc().is_modified());
    assert_eq!(app.doc().tab_title(), "notes.txt *");
    assert_eq!(app.save_current().unwrap(), SaveOutcome::Saved);
    assert!(!app.doc().is_modified());
    assert_eq!(
        fs::read(&p).unwrap(),
        b"\xEF\xBB\xBFNEW line one\r\nline two\r\n"
    );
}

#[test]
fn utf8_without_bom_and_lf_files_round_trip_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("main.rs");
    let src = "fn main() {\n    println!(\"h\u{e9}llo\");\n}\n";
    fs::write(&p, src).unwrap();
    let mut app = App::new();
    app.open_path(&p, false).unwrap();
    assert_eq!(app.doc().language, Language::Rust);
    assert_eq!(app.doc().line_ending, LineEnding::Lf);
    assert_eq!(app.doc().encoding, Encoding::Utf8);
    app.doc_mut().editor.insert_text("x");
    app.doc_mut().editor.backspace();
    app.save_current().unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), src);
}

#[test]
fn untitled_save_needs_path_then_save_as() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    assert_eq!(app.window_title(), "Untitled - XNote");
    app.doc_mut().editor.insert_text("{\"a\":1}");
    assert_eq!(app.save_current().unwrap(), SaveOutcome::NeedsPath);
    let p = dir.path().join("data.json");
    app.auto_format_json = true;
    app.save_as(0, &p).unwrap();
    // Auto-format JSON on save: 4 spaces, file keeps the platform line ending.
    let le = if cfg!(windows) { "\r\n" } else { "\n" };
    let expected = format!("{{{le}    \"a\": 1{le}}}");
    let bytes = fs::read(&p).unwrap();
    let text =
        String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).into_owned();
    assert_eq!(text, expected);
    assert_eq!(app.doc().language, Language::Json);
    assert_eq!(
        app.settings.recent_files.first().map(String::as_str),
        Some(p.to_string_lossy().as_ref())
    );
}

#[test]
fn tabs_open_switch_close_and_limit() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.py");
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b").unwrap();
    app.open_path(&a, false).unwrap();
    app.open_path(&b, false).unwrap();
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(
        app.open_path(&a, false).unwrap(),
        OpenOutcome::AlreadyOpen(0)
    );
    assert_eq!(app.current, 0);
    app.next_tab();
    assert_eq!(app.current, 1);
    app.next_tab();
    assert_eq!(app.current, 0);
    app.prev_tab();
    assert_eq!(app.current, 1);

    app.doc_mut().editor.insert_text("x");
    assert_eq!(app.close_tab(1, false), CloseOutcome::NeedsConfirm);
    assert_eq!(app.close_others(0, false), CloseOutcome::NeedsConfirm);
    assert_eq!(app.close_tab(1, true), CloseOutcome::Closed);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.close_tab(0, false), CloseOutcome::Closed);
    assert_eq!(
        app.tabs.len(),
        1,
        "closing the last tab leaves an Untitled tab"
    );
    assert!(app.doc().is_untitled());

    while app.tabs.len() < MAX_TABS {
        app.new_tab().unwrap();
    }
    assert!(matches!(app.new_tab(), Err(OpenError::TooManyTabs)));
    assert_eq!(app.close_all(true), CloseOutcome::Closed);
    assert_eq!(app.tabs.len(), 1);
}

#[test]
fn excel_and_binary_files_need_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let x = dir.path().join("book.xlsx");
    fs::write(&x, b"PK\x03\x04binary").unwrap();
    let bin = dir.path().join("blob.dat");
    fs::write(&bin, [0u8, 1, 2, 3, 0, 0, 0, 5, 6, 7]).unwrap();
    let mut app = App::new();
    assert!(matches!(
        app.open_path(&x, false),
        Err(OpenError::Load(LoadError::Excel))
    ));
    assert!(matches!(
        app.open_path(&bin, false),
        Err(OpenError::Load(LoadError::Binary))
    ));
    assert!(app.open_path(&x, true).is_ok());
}

#[test]
fn moving_tabs_preserves_active_document_edits_and_session_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    for name in ["a.txt", "b.txt", "c.txt"] {
        let path = dir.path().join(name);
        fs::write(&path, name).unwrap();
        app.open_path(&path, false).unwrap();
    }
    app.switch_to(1);
    app.doc_mut().editor.insert_text("edited ");
    let active = app.doc().id;
    app.take_session_dirty();
    app.move_tab(0, 2);
    assert_eq!(app.current, 0);
    app.move_tab(0, 2);
    assert_eq!(app.current, 2);
    assert_eq!(app.doc().id, active);
    assert!(app.doc().is_modified());
    assert_eq!(app.doc().editor.text(), "edited b.txt");
    assert!(app.take_session_dirty());
    app.move_tab(0, 99);
    app.move_tab(2, 2);
    assert!(!app.take_session_dirty());

    let mut reopened = App::new();
    assert!(reopened.restore_session(&app.to_session()).is_empty());
    let order: Vec<_> = reopened.tabs.iter().map(|d| d.tab_title()).collect();
    assert_eq!(order, ["c.txt", "a.txt", "b.txt"]);
    assert_eq!(reopened.current, 2);
}

#[test]
fn large_files_use_partial_and_read_only_modes() {
    let dir = tempfile::tempdir().unwrap();
    let line = "0123456789abcdefghijklmnopqrstuvwxyz\n";
    let partial = dir.path().join("partial.log");
    fs::write(&partial, line.repeat(3 * 1024 * 1024 / line.len())).unwrap();
    let big = dir.path().join("big.log");
    fs::write(&big, line.repeat(11 * 1024 * 1024 / line.len())).unwrap();

    let mut app = App::new();
    let r = app.open_path(&partial, false).unwrap();
    assert!(matches!(
        r,
        OpenOutcome::Opened {
            mode: FileMode::Partial,
            ..
        }
    ));
    assert!(!app.highlighting_active());
    assert!(app.doc().loaded_bytes <= 512 * 1024);
    assert_eq!(app.window_title(), "partial.log [PARTIAL] - XNote");
    assert!(
        app.status().file_type.starts_with("Loaded 0.5/"),
        "{}",
        app.status().file_type
    );
    let err = app.save_current().unwrap_err();
    assert!(err.to_string().contains("F5"));
    while app.doc().can_load_more() {
        app.load_more().unwrap();
    }
    assert_eq!(
        app.load_more().unwrap_err(),
        "Entire file is already loaded."
    );
    assert_eq!(
        app.doc().editor.len_chars() as u64,
        fs::metadata(&partial).unwrap().len()
    );
    assert!(!app.doc().is_modified());

    let r = app.open_path(&big, false).unwrap();
    assert!(matches!(
        r,
        OpenOutcome::Opened {
            mode: FileMode::ReadOnly,
            ..
        }
    ));
    assert!(app.doc().editor.read_only);
    assert_eq!(app.window_title(), "big.log [READ-ONLY] - XNote");
    assert!(app.status().file_type.starts_with("READ-ONLY ("));
    assert!(app.save_current().is_err());
}

#[test]
fn chunked_files_preserve_crlf_and_unicode_at_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chunked.txt");
    for encoding in [Encoding::Utf8, Encoding::Utf16Le, Encoding::Utf16Be] {
        let width = if encoding == Encoding::Utf8 { 1 } else { 2 };
        let bom = fileio::encode("", encoding).len();
        let prefix = (fileio::INITIAL_CHUNK_SIZE as usize - bom) / width - 1;
        let next = fileio::LOAD_MORE_CHUNK as usize / width - 3;
        let text = format!(
            "\r\n{}\r\n{}😀{}",
            "a".repeat(prefix - 2),
            "b".repeat(next),
            "c".repeat(fileio::THRESHOLD_PARTIAL as usize / width / 2),
        );
        let bytes = fileio::encode(&text, encoding);
        fs::write(&path, &bytes).unwrap();

        let mut app = App::new();
        app.open_path(&path, false).unwrap();
        assert_eq!(app.doc().file_mode, FileMode::Partial);
        for _ in 0..3 {
            if app.doc().can_load_more() {
                app.load_more().unwrap();
            }
        }
        assert!(!app.doc().can_load_more());
        app.save_current().unwrap();
        assert!(fs::read(&path).unwrap() == bytes, "{encoding:?} changed");
    }
}

#[test]
fn json_format_and_minify() {
    let mut app = App::new();
    assert_eq!(app.format_json().unwrap_err(), "Document is empty");
    app.doc_mut()
        .editor
        .insert_text(r#"{"b":[1,2.5,{"c":null}],"s":"x\ty"}"#);
    app.format_json().unwrap();
    assert_eq!(
        app.doc().editor.text(),
        "{\n    \"b\": [\n        1,\n        2.5,\n        {\n            \"c\": null\n        }\n    ],\n    \"s\": \"x\\ty\"\n}"
    );
    app.minify_json().unwrap();
    assert_eq!(
        app.doc().editor.text(),
        r#"{"b":[1,2.5,{"c":null}],"s":"x\ty"}"#
    );
    app.doc_mut().editor.insert_text("oops");
    assert!(app.format_json().unwrap_err().contains("line 1"));
}

#[test]
fn find_replace_through_editor() {
    let mut app = App::new();
    let ed = &mut app.doc_mut().editor;
    ed.insert_text("cat Cat category cat");
    ed.set_cursor(0);
    let o = FindOptions {
        match_case: true,
        whole_word: true,
        forward: true,
        wrap: true,
    };
    assert!(ed.find_next("cat", o));
    assert_eq!(ed.selected_text(), "cat");
    assert_eq!(ed.primary().start(), 0);
    assert!(ed.find_next("cat", o));
    assert_eq!(ed.primary().start(), 17);
    let n = ed.replace_all(
        "cat",
        "dog",
        FindOptions {
            match_case: false,
            whole_word: false,
            forward: true,
            wrap: true,
        },
    );
    assert_eq!(n, 4);
    assert_eq!(ed.text(), "dog dog dogegory dog");
    assert!(ed.undo());
    assert_eq!(
        ed.text(),
        "cat Cat category cat",
        "replace all is one undo step"
    );
}

#[test]
fn streaming_search_matches_reference_across_buffer_chunks() {
    use xnote::core::editor::{search, Editor};

    let ed = Editor::new(&"cat scatter Ää Kk 😃 chat\n".repeat(200));
    let hay = ed.chars();
    let boundary = ed.rope().chunks().next().unwrap().chars().count();
    assert!(boundary < hay.len());
    let spanning: String = hay[boundary - 2..boundary + 2].iter().collect();
    for pattern in ["cat", "Ä", "K", "😃", "\ncat", "", "missing", &spanning] {
        let needle: Vec<_> = pattern.chars().collect();
        for from in [0, 2, boundary - 2, boundary, hay.len(), usize::MAX] {
            for flags in 0..16 {
                let opts = FindOptions {
                    forward: flags & 1 != 0,
                    wrap: flags & 2 != 0,
                    match_case: flags & 4 != 0,
                    whole_word: flags & 8 != 0,
                };
                assert_eq!(
                    ed.find_from(pattern, from, opts),
                    search(&hay, &needle, from, opts),
                    "{pattern:?}, {from}, {opts:?}"
                );
            }
        }
    }
}

#[test]
fn replace_respects_word_boundaries_and_search_direction() {
    let mut app = App::new();
    let ed = &mut app.doc_mut().editor;
    ed.reset_text("cat scatter cat cat");
    let mut opts = FindOptions {
        whole_word: true,
        wrap: false,
        ..FindOptions::default()
    };
    ed.set_selection(5, 8);
    assert!(!ed.replace_current("cat", "dog", opts));
    assert_eq!(ed.text(), "cat scatter cat cat");
    assert_eq!(ed.primary().range(), 12..15);

    opts.forward = false;
    assert!(ed.replace_current("cat", "dog", opts));
    assert_eq!(ed.text(), "cat scatter dog cat");
    assert_eq!(ed.primary().range(), 0..3);
    assert!(!ed.find_next("cat", opts));
    opts.wrap = true;
    assert!(ed.find_next("cat", opts));
    assert_eq!(ed.primary().range(), 16..19);
}

#[test]
fn status_bar_strings_match_the_original() {
    let mut app = App::new();
    app.doc_mut().editor.insert_text("ab\ncd");
    let s = app.status();
    assert_eq!(s.length, "length: 5");
    assert_eq!(s.lines, "lines: 2");
    assert_eq!(s.position, "Ln: 2  Col: 3  Pos: 5");
    assert_eq!(s.insert_mode, "INS");
    app.doc_mut().editor.overwrite = true;
    assert_eq!(app.status().insert_mode, "OVR");
}

#[test]
fn vim_ex_commands_reach_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("v.txt");
    fs::write(&p, "one\ntwo\nthree\n").unwrap();
    let mut app = App::new();
    app.open_path(&p, false).unwrap();
    app.toggle_vim();
    assert!(app.vim.enabled());
    keys(&mut app, "jdd");
    assert_eq!(app.doc().editor.text(), "one\nthree\n");
    let fx = keys(&mut app, ":w\n");
    assert_eq!(fx, vec![Effect::Message("\"v.txt\" written".into())]);
    assert_eq!(fs::read_to_string(&p).unwrap(), "one\nthree\n");
    keys(&mut app, "x");
    let fx = keys(&mut app, ":q\n");
    assert_eq!(
        fx,
        vec![Effect::Message(
            "E37: No write since last change (add ! to override)".into()
        )]
    );
    keys(&mut app, ":set nu\n");
    assert!(app.show_line_numbers);
    keys(&mut app, ":set rnu\n");
    assert!(app.relative_line_numbers);
    keys(&mut app, ":tabnew\n");
    assert_eq!(app.tabs.len(), 2);
    keys(&mut app, ":tabp\n");
    assert_eq!(app.current, 0);
    keys(&mut app, ":q!\n");
    assert_eq!(app.tabs.len(), 1);
    let fx = keys(&mut app, ":bogus\n");
    assert_eq!(
        fx,
        vec![Effect::Message("Not an editor command: bogus".into())]
    );
    assert_eq!(
        app.apply_vim(vec![VimCommand::Open]),
        vec![Effect::OpenDialog]
    );
}

#[test]
fn session_and_settings_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.md");
    let b = dir.path().join("b.c");
    fs::write(&a, "# title\n\ntext\n").unwrap();
    fs::write(&b, "int main(void) { return 0; }\n").unwrap();
    let mut app = App::new();
    app.open_path(&a, false).unwrap();
    app.open_path(&b, false).unwrap();
    app.new_tab().unwrap(); // untitled tabs are not stored
    app.switch_to(1);
    app.doc_mut().editor.set_selection(4, 8);
    app.set_theme(ThemeId::from_index(6));
    app.toggle_word_wrap();
    app.toggle_line_numbers();
    app.zoom_in();

    let session = app.to_session();
    assert_eq!(session.tabs.len(), 2);
    assert_eq!(session.active_tab, 1);
    let json = serde_json::to_value(&session).unwrap();
    for key in [
        "version",
        "activeTab",
        "wordWrap",
        "showLineNumbers",
        "relativeLineNumbers",
        "vimMode",
        "syntaxHighlight",
        "theme",
        "window",
        "font",
        "tabs",
    ] {
        assert!(json.get(key).is_some(), "missing {key}");
    }
    assert_eq!(json["tabs"][1]["selStart"], 4);
    assert_eq!(
        json["tabs"][1]["language"], 1,
        "LANG_C = 1 like the original enum"
    );

    let sp = dir.path().join("session.json");
    config::write_json(&sp, &session).unwrap();
    let loaded: Session = config::read_json(&sp);
    let mut app2 = App::new();
    let errors = app2.restore_session(&loaded);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(app2.tabs.len(), 2);
    assert_eq!(app2.current, 1);
    assert_eq!(app2.doc().editor.primary().range(), 4..8);
    assert_eq!(app2.theme, ThemeId::from_index(6));
    assert!(app2.word_wrap && app2.show_line_numbers && !app2.vim.enabled());
    assert_eq!(app2.zoom, 110);

    // A deleted file is skipped on restore.
    fs::remove_file(&a).unwrap();
    let mut app3 = App::new();
    app3.restore_session(&loaded);
    assert_eq!(app3.tabs.len(), 1);
    assert_eq!(app3.doc().path.as_deref(), Some(b.as_path()));

    // A corrupt file falls back to defaults.
    fs::write(&sp, "{ not json").unwrap();
    let s: Session = config::read_json(&sp);
    assert_eq!(s.version, config::SESSION_VERSION);
    assert!(s.tabs.is_empty());

    let settings = app.to_settings();
    let st = dir.path().join("settings.json");
    config::write_json(&st, &settings).unwrap();
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&st).unwrap()).unwrap();
    for key in [
        "windowX",
        "windowY",
        "recentFiles",
        "sessionFiles",
        "sessionActiveTab",
        "autoFormatJson",
    ] {
        assert!(v.get(key).is_some(), "missing {key}");
    }
}

#[test]
fn config_paths_honour_xnote_home() {
    let dir = tempfile::tempdir().unwrap();
    // Only this test touches the environment.
    std::env::set_var("XNOTE_HOME", dir.path());
    assert_eq!(
        config::session_path().unwrap(),
        dir.path().join("xnote_session.json")
    );
    assert_eq!(
        config::settings_path().unwrap(),
        dir.path().join("xnote_settings.json")
    );
    let s = Session {
        theme: 4,
        ..Session::default()
    };
    config::save_session(&s).unwrap();
    assert_eq!(config::load_session().theme, 4);
    std::env::remove_var("XNOTE_HOME");
    let p = config::session_path().unwrap();
    assert!(
        p.ends_with(std::path::Path::new("XNote").join("xnote_session.json")),
        "{}",
        p.display()
    );
}
