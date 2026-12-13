// No console window for release builds on Windows (like the original -mwindows build).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use xnote::gui::cli::{self, CliAction};

fn main() {
    match cli::parse(std::env::args_os().skip(1)) {
        Ok(CliAction::Help) => print!("{}", cli::help_text()),
        Ok(CliAction::Version) => println!("XNote {}", env!("CARGO_PKG_VERSION")),
        Ok(CliAction::Run {
            files,
            restore_session,
        }) => {
            if let Err(e) = xnote::gui::run(files, restore_session) {
                eprintln!("xnote: {e}");
                std::process::exit(1);
            }
        }
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    }
}
