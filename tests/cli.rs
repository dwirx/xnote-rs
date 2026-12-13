//! Runs the real binary for the non-GUI command line paths.

use std::process::Command;

fn xnote(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_xnote"))
        .args(args)
        .output()
        .expect("run xnote")
}

#[test]
fn version_flag() {
    let o = xnote(&["--version"]);
    assert!(o.status.success());
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        format!("XNote {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn help_flag() {
    let o = xnote(&["--help"]);
    assert!(o.status.success());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("Usage: xnote [OPTIONS] [FILE]..."));
    assert!(out.contains("%APPDATA%\\XNote\\xnote_settings.json"));
}

#[test]
fn unknown_flag_fails() {
    let o = xnote(&["--frobnicate"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("unknown option: --frobnicate"));
}
