//! Command line: `xnote [FILE]...` (the original accepts one file; any number works here).

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub enum CliAction {
    Run {
        files: Vec<PathBuf>,
        restore_session: bool,
    },
    Help,
    Version,
}

pub fn help_text() -> String {
    format!(
        "XNote {} - lightweight text editor\n\n\
         Usage: xnote [OPTIONS] [FILE]...\n\n\
         Options:\n\
         \x20 --no-session   Start without restoring the previous session\n\
         \x20 -h, --help     Show this help\n\
         \x20 -V, --version  Show the version\n\n\
         Settings: %APPDATA%\\XNote\\xnote_settings.json\n\
         Session:  %LOCALAPPDATA%\\XNote\\xnote_session.json\n\
         Set XNOTE_HOME to keep both in another folder (portable mode).\n",
        env!("CARGO_PKG_VERSION")
    )
}

pub fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Result<CliAction, String> {
    let mut files = Vec::new();
    let mut restore = true;
    let mut only_files = false;
    for a in args {
        let s = a.to_string_lossy().into_owned();
        if !only_files && s.starts_with('-') && s.len() > 1 {
            match s.as_str() {
                "--" => only_files = true,
                "-h" | "--help" | "/?" => return Ok(CliAction::Help),
                "-V" | "--version" => return Ok(CliAction::Version),
                "--no-session" => restore = false,
                _ => return Err(format!("unknown option: {}\n\n{}", s, help_text())),
            }
        } else if s == "/?" {
            return Ok(CliAction::Help);
        } else {
            files.push(PathBuf::from(a));
        }
    }
    Ok(CliAction::Run {
        files,
        restore_session: restore,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[&str]) -> Result<CliAction, String> {
        parse(v.iter().map(OsString::from))
    }

    #[test]
    fn parses() {
        assert_eq!(
            p(&[]).unwrap(),
            CliAction::Run {
                files: vec![],
                restore_session: true
            }
        );
        assert_eq!(p(&["-h"]).unwrap(), CliAction::Help);
        assert_eq!(p(&["/?"]).unwrap(), CliAction::Help);
        assert_eq!(p(&["--version"]).unwrap(), CliAction::Version);
        assert_eq!(
            p(&["a.txt", "--no-session", "--", "-b.txt"]).unwrap(),
            CliAction::Run {
                files: vec!["a.txt".into(), "-b.txt".into()],
                restore_session: false
            }
        );
        assert!(p(&["--bogus"]).is_err());
    }
}
