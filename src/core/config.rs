//! Persistent state: the session file (`session.c`) and the settings file (`settings.c`).
//!
//! | File | Windows location (same as the original) | Elsewhere |
//! |---|---|---|
//! | `xnote_session.json` | `%LOCALAPPDATA%\XNote` | platform local data dir + `XNote/` |
//! | `xnote_settings.json` | `%APPDATA%\XNote` | platform config dir + `XNote/` |
//!
//! Setting `XNOTE_HOME` puts both files in that directory instead (portable mode / tests).
//! Both files keep the original's JSON key names, so the C version and this port can read
//! each other's files.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const SESSION_FILE_NAME: &str = "xnote_session.json";
pub const SETTINGS_FILE_NAME: &str = "xnote_settings.json";
pub const SESSION_VERSION: i32 = 2;
pub const MAX_TABS: usize = 32;
pub const MAX_RECENT_FILES: usize = 10;
/// Session autosave period (`AUTOSAVE_INTERVAL`).
pub const AUTOSAVE_INTERVAL_MS: u64 = 5000;

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Where the session file lives (`GetSessionFilePath`, CSIDL_LOCAL_APPDATA).
pub fn session_dir() -> Option<PathBuf> {
    if let Some(home) = env_dir("XNOTE_HOME") {
        return Some(home);
    }
    if cfg!(windows) {
        if let Some(d) = env_dir("LOCALAPPDATA") {
            return Some(d.join("XNote"));
        }
    }
    dirs::data_local_dir().map(|d| d.join("XNote"))
}

/// Where the settings file lives (`GetSettingsPath`, CSIDL_APPDATA).
pub fn settings_dir() -> Option<PathBuf> {
    if let Some(home) = env_dir("XNOTE_HOME") {
        return Some(home);
    }
    if cfg!(windows) {
        if let Some(d) = env_dir("APPDATA") {
            return Some(d.join("XNote"));
        }
    }
    dirs::config_dir().map(|d| d.join("XNote"))
}

pub fn session_path() -> Option<PathBuf> {
    session_dir().map(|d| d.join(SESSION_FILE_NAME))
}

pub fn settings_path() -> Option<PathBuf> {
    settings_dir().map(|d| d.join(SETTINGS_FILE_NAME))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

/// `CW_USEDEFAULT`: let the OS place the window.
pub const CW_USEDEFAULT: i32 = i32::MIN;

impl Default for WindowState {
    fn default() -> Self {
        WindowState {
            x: CW_USEDEFAULT,
            y: CW_USEDEFAULT,
            width: 1200,
            height: 800,
            maximized: false,
        }
    }
}

/// `FontSettings`; defaults to Consolas 11pt like the original.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontSettings {
    pub name: String,
    pub size: i32,
    pub bold: bool,
    pub italic: bool,
}

impl Default for FontSettings {
    fn default() -> Self {
        FontSettings {
            name: "Consolas".into(),
            size: 11,
            bold: false,
            italic: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionTab {
    pub file_path: String,
    pub cursor_pos: i64,
    pub scroll_pos: i64,
    pub sel_start: i64,
    pub sel_end: i64,
    pub modified: bool,
    pub language: i32,
}

/// `SessionData`. Field order matches the file the original writes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Session {
    pub version: i32,
    pub active_tab: i32,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    pub relative_line_numbers: bool,
    pub vim_mode: bool,
    pub syntax_highlight: bool,
    pub theme: i32,
    pub window: WindowState,
    pub font: FontSettings,
    pub tabs: Vec<SessionTab>,
    /// Port addition (ignored by the original): zoom percentage.
    pub zoom: i32,
}

impl Default for Session {
    fn default() -> Self {
        Session {
            version: SESSION_VERSION,
            active_tab: 0,
            word_wrap: false,
            show_line_numbers: false,
            relative_line_numbers: false,
            vim_mode: false,
            syntax_highlight: true,
            theme: 2,
            window: WindowState::default(),
            font: FontSettings::default(),
            tabs: Vec::new(),
            zoom: 100,
        }
    }
}

impl Session {
    /// `LoadSession` only restores version-2 sessions with at least one tab.
    pub fn is_restorable(&self) -> bool {
        self.version == SESSION_VERSION && !self.tabs.is_empty()
    }
}

/// `xnote_settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    pub relative_line_numbers: bool,
    pub syntax_highlight: bool,
    pub vim_mode: bool,
    #[serde(rename = "windowX")]
    pub window_x: i32,
    #[serde(rename = "windowY")]
    pub window_y: i32,
    pub window_width: i32,
    pub window_height: i32,
    pub window_maximized: bool,
    pub recent_files: Vec<String>,
    pub session_files: Vec<String>,
    pub session_active_tab: i32,
    pub auto_format_json: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            word_wrap: false,
            show_line_numbers: false,
            relative_line_numbers: false,
            syntax_highlight: true,
            vim_mode: false,
            window_x: CW_USEDEFAULT,
            window_y: CW_USEDEFAULT,
            window_width: 1200,
            window_height: 800,
            window_maximized: false,
            recent_files: Vec::new(),
            session_files: Vec::new(),
            session_active_tab: 0,
            auto_format_json: false,
        }
    }
}

impl Settings {
    /// Moves `path` to the front of the recent list (max 10, no duplicates,
    /// case-insensitive on Windows).
    pub fn add_recent(&mut self, path: &str) {
        let same = |a: &str| {
            if cfg!(windows) {
                a.eq_ignore_ascii_case(path)
            } else {
                a == path
            }
        };
        self.recent_files.retain(|p| !same(p));
        self.recent_files.insert(0, path.to_string());
        self.recent_files.truncate(MAX_RECENT_FILES);
    }
}

/// Reads JSON, tolerating a missing or corrupt file (returns defaults, like the original).
pub fn read_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    match fs::read(path) {
        Ok(bytes) => {
            let bytes = bytes
                .strip_prefix(&[0xEF, 0xBB, 0xBF][..])
                .unwrap_or(&bytes);
            serde_json::from_slice(bytes).unwrap_or_default()
        }
        Err(_) => T::default(),
    }
}

/// Writes JSON atomically (temp file + rename), creating the directory.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    text.push('\n');
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

pub fn load_session() -> Session {
    session_path().map(|p| read_json(&p)).unwrap_or_default()
}

pub fn save_session(s: &Session) -> io::Result<()> {
    match session_path() {
        Some(p) => write_json(&p, s),
        None => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no session directory",
        )),
    }
}

pub fn load_settings() -> Settings {
    settings_path().map(|p| read_json(&p)).unwrap_or_default()
}

pub fn save_settings(s: &Settings) -> io::Result<()> {
    match settings_path() {
        Some(p) => write_json(&p, s),
        None => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no settings directory",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_original_session_format() {
        let original = r#"{
  "version": 2,
  "activeTab": 1,
  "wordWrap": true,
  "showLineNumbers": true,
  "relativeLineNumbers": false,
  "vimMode": true,
  "syntaxHighlight": true,
  "theme": 6,
  "window": {
    "x": 10,
    "y": 20,
    "width": 1000,
    "height": 700,
    "maximized": false
  },
  "font": {
    "name": "Cascadia Mono",
    "size": 12,
    "bold": false,
    "italic": true
  },
  "tabs": [
    {
      "filePath": "C:\\Users\\me\\a.txt",
      "cursorPos": 5,
      "scrollPos": 0,
      "selStart": 5,
      "selEnd": 7,
      "modified": false,
      "language": 0
    }
  ]
}
"#;
        let s: Session = serde_json::from_str(original).unwrap();
        assert_eq!(s.active_tab, 1);
        assert!(s.word_wrap && s.vim_mode);
        assert_eq!(s.theme, 6);
        assert_eq!(s.window.width, 1000);
        assert_eq!(s.font.name, "Cascadia Mono");
        assert_eq!(s.tabs[0].file_path, r"C:\Users\me\a.txt");
        assert_eq!(s.tabs[0].sel_end, 7);
        assert_eq!(s.zoom, 100);
        assert!(s.is_restorable());
        let out = serde_json::to_string_pretty(&s).unwrap();
        for key in [
            "\"activeTab\"",
            "\"relativeLineNumbers\"",
            "\"filePath\"",
            "\"cursorPos\"",
            "\"maximized\"",
        ] {
            assert!(out.contains(key), "{key}");
        }
    }

    #[test]
    fn settings_keys_match_original() {
        let s = Settings::default();
        let out = serde_json::to_string(&s).unwrap();
        for key in [
            "windowX",
            "windowY",
            "windowWidth",
            "windowMaximized",
            "recentFiles",
            "sessionFiles",
            "sessionActiveTab",
            "autoFormatJson",
        ] {
            assert!(out.contains(&format!("\"{key}\"")), "{key}");
        }
        let parsed: Settings =
            serde_json::from_str("{\"autoFormatJson\": true, \"recentFiles\": [\"a\"]}").unwrap();
        assert!(parsed.auto_format_json);
        assert!(parsed.syntax_highlight, "missing keys keep defaults");
    }

    #[test]
    fn recent_files_are_capped_and_deduplicated() {
        let mut s = Settings::default();
        for i in 0..15 {
            s.add_recent(&format!("f{i}"));
        }
        s.add_recent("f10");
        assert_eq!(s.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(s.recent_files[0], "f10");
        assert_eq!(s.recent_files.iter().filter(|p| *p == "f10").count(), 1);
    }

    #[test]
    fn corrupt_files_fall_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.json");
        fs::write(&p, "{not json").unwrap();
        let s: Session = read_json(&p);
        assert_eq!(s, Session::default());
        write_json(
            &p,
            &Session {
                theme: 3,
                ..Session::default()
            },
        )
        .unwrap();
        let s: Session = read_json(&p);
        assert_eq!(s.theme, 3);
    }
}
