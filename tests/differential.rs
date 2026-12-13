//! Differential test against the ORIGINAL C implementation.
//!
//! `tests/differential/original/` holds unmodified copies of xnote's `json_format.c`,
//! `syntax.c` and their headers (MIT, (c) dwirx). They are compiled with a tiny Win32
//! shim (`tests/differential/shim/`) into an oracle program, and the Rust port must give
//! byte-identical results for JSON pretty-print/minify (including error messages) and
//! per-character syntax highlighting over a fixed corpus plus generated inputs.
//! Two mechanical adjustments are made to the copy that gets compiled, never to the
//! vendored files: the editor-integration tail of json_format.c (Win32 UI code) is cut
//! off, and `%s` becomes `%ls` in one swprintf (MSVC vs. glibc wide printf).
//!
//! Needs a C compiler (`$CC` or `cc`); skipped when there is none unless
//! `XNOTE_REQUIRE_DIFF=1`. Unix only (the shim assumes a 32-bit wchar_t).

#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use xnote::core::json;
use xnote::core::syntax::{self, Language};

fn build_oracle(dir: &Path) -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/differential");
    let json_src = std::fs::read_to_string(root.join("original/json_format.c")).unwrap();
    let cut = json_src
        .find("/* ============== Editor Integration")
        .expect("marker");
    let json_src = json_src[..cut].replacen("L\"%s at line", "L\"%ls at line", 1);
    std::fs::write(dir.join("json_format.c"), json_src).unwrap();
    for f in ["json_format.h", "syntax.c", "syntax.h", "theme.h"] {
        std::fs::copy(root.join("original").join(f), dir.join(f)).unwrap();
    }
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let exe = dir.join("oracle");
    let status = Command::new(&cc)
        .args(["-std=gnu11", "-w", "-O1", "-I"])
        .arg(root.join("shim"))
        .arg("-I")
        .arg(dir)
        .arg(root.join("oracle.c"))
        .arg(dir.join("json_format.c"))
        .arg(dir.join("syntax.c"))
        .args(["-lm", "-o"])
        .arg(&exe)
        .status();
    match status {
        Ok(s) if s.success() => Some(exe),
        other => {
            let msg = format!("differential oracle not built ({cc}: {other:?})");
            if std::env::var("XNOTE_REQUIRE_DIFF").as_deref() == Ok("1") {
                panic!("{msg}");
            }
            eprintln!("SKIP: {msg}");
            None
        }
    }
}

fn oracle(exe: &Path, mode: &str, input: &str) -> String {
    let mut child = Command::new(exe)
        .arg(mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "oracle failed on {input:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn rust_json(mode: &str, input: &str) -> String {
    let r = if mode == "json-pretty" {
        json::pretty_print(input, 4, "\r\n")
    } else {
        json::minify(input)
    };
    match r {
        Ok(s) => format!("OK\n{s}"),
        Err(e) => format!("ERR\n{}", e.message),
    }
}

fn rust_hl(lang: i32, input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let l = Language::from_id(lang);
    if l == Language::None {
        return ".".repeat(chars.len());
    }
    syntax::highlight(&chars, l)
        .iter()
        .map(|t| t.code())
        .collect()
}

/// Deterministic xorshift generator.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.below(v.len())]
    }
}

fn ws(r: &mut Rng) -> &'static str {
    ["", "", " ", "\n", "\t", "  \r\n "][r.below(6)]
}

fn gen_json(r: &mut Rng, depth: usize) -> String {
    let k = if depth > 3 { r.below(4) } else { r.below(7) };
    match k {
        0 => r.pick(&["null", "true", "false"]).to_string(),
        1 => r
            .pick(&[
                "0",
                "-0",
                "1",
                "42",
                "-17",
                "3.5",
                "1e3",
                "2.5E-3",
                "123456789012345678",
                "0.1",
                "1e400",
                "-1.5e+2",
                "999999999999999",
            ])
            .to_string(),
        2 | 3 => {
            let mut s = String::from("\"");
            for _ in 0..r.below(6) {
                s.push_str(r.pick(&[
                    "a", "Z", " ", "\\n", "\\t", "\\\"", "\\\\", "\\/", "\\u00e9", "\\u0041",
                    "\u{e9}", "\u{4e2d}", "\\b", "\\f", "\\r", "\\u001f",
                ]));
            }
            s.push('"');
            s
        }
        4 | 5 => {
            let n = r.below(4);
            let items: Vec<String> = (0..n)
                .map(|_| format!("{}{}{}", ws(r), gen_json(r, depth + 1), ws(r)))
                .collect();
            format!("[{}{}]", items.join(","), if n == 0 { ws(r) } else { "" })
        }
        _ => {
            let n = r.below(4);
            let items: Vec<String> = (0..n)
                .map(|i| {
                    format!(
                        "{}\"k{}\"{}:{}{}",
                        ws(r),
                        i,
                        ws(r),
                        ws(r),
                        gen_json(r, depth + 1)
                    )
                })
                .collect();
            format!("{{{}}}", items.join(","))
        }
    }
}

fn mutate(r: &mut Rng, s: &str) -> String {
    let mut c: Vec<char> = s.chars().collect();
    if c.is_empty() {
        return "x".into();
    }
    let i = r.below(c.len());
    match r.below(3) {
        0 => {
            c.remove(i);
        }
        1 => c.insert(
            i,
            r.pick(&[",", "}", "]", "\"", ":", "x", "-", ".", "e", "\\"])
                .chars()
                .next()
                .unwrap(),
        ),
        _ => c.truncate(i),
    }
    c.into_iter().collect()
}

const JSON_CASES: &[&str] = &[
    "",
    " ",
    "{}",
    "[]",
    "[ ]",
    "{ }",
    "null",
    "true",
    "false",
    "0",
    "-",
    "01",
    "1.",
    ".5",
    "1e",
    "1e+",
    "--1",
    "\"abc",
    "\"a\\x\"",
    "\"\\u12\"",
    "\"\\u00zz\"",
    "[1,]",
    "{\"a\":1,}",
    "{\"a\" 1}",
    "{a:1}",
    "[1 2]",
    "{\"a\":1}{",
    "[[[[[]]]]]",
    "\"\\u0000tail\"",
    "\"tab\there\"",
    "{\"\u{e9}\u{4e2d}\":\"\u{1}\"}",
    "[1e15,1e14,123.456,-0.0,1E2,5e-324]",
    "[1.7976931348623157e308,0.30000000000000004]",
    "  {\"nested\": {\"deep\": [1, {\"x\": [null, true]}]}}  ",
    "[\"a\" , \"b\"]  junk",
    "nul",
    "tru",
    "[\n1,\n2\n,]",
];

#[test]
fn json_matches_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let Some(exe) = build_oracle(dir.path()) else {
        return;
    };
    let mut r = Rng(0x9E3779B97F4A7C15);
    let mut inputs: Vec<String> = JSON_CASES.iter().map(|s| s.to_string()).collect();
    for _ in 0..400 {
        let v = gen_json(&mut r, 0);
        inputs.push(format!("{}{}{}", ws(&mut r), v, ws(&mut r)));
        inputs.push(mutate(&mut r, &v));
    }
    let mut checked = 0;
    for input in &inputs {
        for mode in ["json-pretty", "json-min"] {
            let want = oracle(&exe, mode, input);
            let got = rust_json(mode, input);
            assert_eq!(got, want, "{mode} differs for input {input:?}");
            checked += 1;
        }
    }
    eprintln!("json: {checked} comparisons identical");
}

const SAMPLES: &[&str] = &[
    "#include <stdio.h>\n/* block\ncomment */ int main(void) { char *s = \"hi\\\"x\"; return 0x1F + 3.5e2; } // end\n",
    "#pragma once\nclass A : public B { virtual ~A(); template<typename T> T f() const; };",
    "public final class X { @Override public String toString() { return \"x\" + 1L; } }",
    "const f = async (a, b) => { let s = `tpl ${a}`; return 'q' + 0.5; } // c\n/* b */ export default f;",
    "interface P { readonly x: number; } type T = keyof P; enum E { A = 1 }",
    "def f(x):\n    # comment\n    return \"\"\"doc\"\"\" if x else 'y' + 1.5e3\nclass C: pass\n",
    "package main\nimport \"fmt\"\nfunc main() { var x int = 10; fmt.Println(`raw`, x) }",
    "fn main() { let mut v: Vec<u8> = vec![1, 2]; // c\n match v { _ => () } }\n#[derive(Debug)] struct S;",
    "<!DOCTYPE html>\n<html><!-- c --><body class=\"x\">Text &amp; <b>bold</b></body></html>",
    ".a > b:hover { color: #fff; margin: 0 1.5em; } /* c */ @media screen { x { y: 1px } }",
    "{\"a\": [1, -2.5e3, true, false, null], \"s\": \"x\\\"y\"}",
    "<?xml version=\"1.0\"?>\n<root attr='v'><!-- c --><child>t</child></root>",
    "key: value\nlist:\n  - 1\n  - \"two\" # comment\nbool: true\n",
    "SELECT a, COUNT(*) FROM t WHERE x = 'y' AND n > 10 -- c\nGROUP BY a; /* b */",
    "<?php function f($x) { echo \"hi $x\"; return 1; } // c\n# h\n/* b */ ?>",
    "def f(x)\n  puts \"hi\" # c\n  return :sym if x\nend\n",
    "#!/bin/bash\nif [ -f \"$1\" ]; then echo 'x' # c\nfi\nfor i in 1 2 3; do echo $i; done",
    "@echo off\nREM comment\nset X=1\nif exist \"a\" goto end\n:: label comment\n:end",
    "function Get-X { param([string]$a) # c\n <# block #> Write-Host \"x\" $a; return 42 }",
    "# Title\n\nSome *em* and **strong** `code`\n\n```\nblock\n```\n- item 1\n",
];

#[test]
fn highlighting_matches_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let Some(exe) = build_oracle(dir.path()) else {
        return;
    };
    let pieces = [
        "//", "/*", "*/", "#", "\"", "'", "`", "<!--", "-->", "<", ">", "--", "REM ", "rem ", "::",
        "$v", "@", "\\", "\n", " ", "\t", "if", "for", "return", "class", "SELECT", "true", "null",
        "fn", "def", "x", "Foo", "_a1", "0", "42", "3.14", "0x1F", "1e5", ".5", "-", "+", "{", "}",
        "(", ")", ";", "=", "\u{e9}", "\"\"\"", "<?", "?>", "#!", "#include", "<#", "#>", "&amp;",
    ];
    let mut r = Rng(0xD1B54A32D192ED03);
    let mut checked = 0;
    for lang in 0..=20 {
        let mut inputs: Vec<String> = SAMPLES.iter().map(|s| s.to_string()).collect();
        for _ in 0..60 {
            let n = 1 + r.below(40);
            inputs.push((0..n).map(|_| r.pick(&pieces)).collect());
        }
        for input in &inputs {
            let want = oracle(&exe, &format!("hl:{lang}"), input);
            let got = rust_hl(lang, input);
            assert_eq!(got, want, "language {lang} differs for {input:?}");
            checked += 1;
        }
    }
    eprintln!("highlight: {checked} comparisons identical");
}
