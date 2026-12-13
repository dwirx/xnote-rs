//! File loading and saving (`file_ops.c`, `dragdrop.c`): encoding detection, line endings,
//! binary/Excel detection, large-file modes and safe (temp file + rename) saving.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// `LineEndingType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineEnding {
    #[default]
    Crlf,
    Lf,
    Cr,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Crlf => "\r\n",
            LineEnding::Lf => "\n",
            LineEnding::Cr => "\r",
        }
    }
    /// Status bar label.
    pub fn label(self) -> &'static str {
        match self {
            LineEnding::Crlf => "Windows (CRLF)",
            LineEnding::Lf => "Unix (LF)",
            LineEnding::Cr => "Mac (CR)",
        }
    }
    /// The platform default for new documents (CRLF on Windows, like the original).
    pub fn platform_default() -> Self {
        if cfg!(windows) {
            LineEnding::Crlf
        } else {
            LineEnding::Lf
        }
    }
}

/// `DetectLineEnding`: looks at the first 64 KiB; CRLF wins over LF over CR; CRLF if none.
pub fn detect_line_ending(bytes: &[u8]) -> LineEnding {
    let n = bytes.len().min(65536);
    let (mut cr, mut lf, mut crlf) = (false, false, false);
    let mut i = 0;
    while i < n {
        match bytes[i] {
            b'\r' => {
                if i + 1 < n && bytes[i + 1] == b'\n' {
                    crlf = true;
                    i += 1;
                } else {
                    cr = true;
                }
            }
            b'\n' => lf = true,
            _ => {}
        }
        i += 1;
    }
    if crlf {
        LineEnding::Crlf
    } else if lf {
        LineEnding::Lf
    } else if cr {
        LineEnding::Cr
    } else {
        LineEnding::Crlf
    }
}

/// Text encodings the port can read. The original reads UTF-8 (with or without BOM)
/// and falls back to the ANSI code page; UTF-16 with BOM is an addition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Windows-1252 (the usual ANSI code page) for bytes that are not valid UTF-8.
    Ansi,
}

impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Ansi => "ANSI",
        }
    }
}

/// Decodes bytes, returning the text with its original line breaks.
pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return (
            String::from_utf8_lossy(&bytes[3..]).into_owned(),
            Encoding::Utf8Bom,
        );
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (t, _, _) = encoding_rs::UTF_16LE.decode(bytes);
        return (t.into_owned(), Encoding::Utf16Le);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (t, _, _) = encoding_rs::UTF_16BE.decode(bytes);
        return (t.into_owned(), Encoding::Utf16Be);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_string(), Encoding::Utf8),
        Err(_) => {
            let (t, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
            (t.into_owned(), Encoding::Ansi)
        }
    }
}

/// Encodes text for saving. UTF-16 files keep their encoding; everything else is
/// written as UTF-8 (the original always writes UTF-8).
pub fn encode(text: &str, enc: Encoding) -> Vec<u8> {
    match enc {
        Encoding::Utf8Bom | Encoding::Ansi => {
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(text.as_bytes());
            v
        }
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf16Le => {
            let mut v = vec![0xFF, 0xFE];
            for u in text.encode_utf16() {
                v.extend_from_slice(&u.to_le_bytes());
            }
            v
        }
        Encoding::Utf16Be => {
            let mut v = vec![0xFE, 0xFF];
            for u in text.encode_utf16() {
                v.extend_from_slice(&u.to_be_bytes());
            }
            v
        }
    }
}

/// Large file thresholds (`notepad.h`).
pub const THRESHOLD_PARTIAL: u64 = 2 * 1024 * 1024;
pub const THRESHOLD_READONLY: u64 = 10 * 1024 * 1024;
pub const THRESHOLD_MMAP: u64 = 50 * 1024 * 1024;
pub const THRESHOLD_SYNTAX_OFF: u64 = 256 * 1024;
pub const THRESHOLD_LINE_SYNTAX: usize = 5000;
pub const INITIAL_CHUNK_SIZE: u64 = 512 * 1024;
pub const LOAD_MORE_CHUNK: u64 = 1024 * 1024;
pub const PREVIEW_SIZE: u64 = 512 * 1024;

/// `FileModeType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileMode {
    #[default]
    Normal,
    /// 2-10 MB: the first 512 KiB is loaded, F5 loads 1 MiB more.
    Partial,
    /// 10-50 MB: read-only preview of the first 512 KiB.
    ReadOnly,
    /// 50 MB+: read-only preview (the original memory-maps; the port previews too).
    Mmap,
}

impl FileMode {
    pub fn is_read_only(self) -> bool {
        matches!(self, FileMode::ReadOnly | FileMode::Mmap)
    }
    /// Window title suffix.
    pub fn title_suffix(self) -> &'static str {
        match self {
            FileMode::ReadOnly | FileMode::Mmap => " [READ-ONLY]",
            FileMode::Partial => " [PARTIAL]",
            FileMode::Normal => "",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            FileMode::Normal => "Normal",
            FileMode::Partial => "Partial Loading Mode",
            FileMode::ReadOnly => "Read-Only Preview Mode",
            FileMode::Mmap => "Memory-Mapped Mode",
        }
    }
    /// The explanation the original shows when opening a large file (Indonesian, verbatim).
    pub fn details(self) -> &'static str {
        match self {
            FileMode::Partial => "File akan dimuat dalam chunks untuk performa lebih baik.\nTekan F5 untuk memuat konten tambahan.\nSyntax highlighting dinonaktifkan untuk file ini.",
            FileMode::ReadOnly => "File besar ini dibuka dalam mode read-only untuk performa.\nHanya preview 512KB pertama yang ditampilkan.\nUntuk edit, gunakan editor khusus file besar.",
            FileMode::Mmap => "File sangat besar ini dibuka menggunakan memory-mapping.\nFile tidak dimuat ke RAM, memberikan akses instan.\nMode read-only untuk performa optimal.",
            FileMode::Normal => "",
        }
    }
}

/// `DetectOptimalFileMode`.
pub fn detect_file_mode(size: u64) -> FileMode {
    if size < THRESHOLD_PARTIAL {
        FileMode::Normal
    } else if size < THRESHOLD_READONLY {
        FileMode::Partial
    } else if size < THRESHOLD_MMAP {
        FileMode::ReadOnly
    } else {
        FileMode::Mmap
    }
}

fn ext_lower(path: &Path) -> String {
    path.extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_default()
}

/// `IsExcelFile`: the original warns before opening these as raw text.
pub fn is_excel_file(path: &Path) -> bool {
    matches!(
        ext_lower(path).as_str(),
        ".xls" | ".xlsx" | ".xlsm" | ".xlsb"
    )
}

/// `IsCSVFile`.
pub fn is_csv_file(path: &Path) -> bool {
    matches!(ext_lower(path).as_str(), ".csv" | ".tsv")
}

pub fn is_json_file(path: &Path) -> bool {
    ext_lower(path) == ".json"
}

/// `IsKnownBinaryExtension`.
pub fn is_known_binary_extension(path: &Path) -> bool {
    matches!(
        ext_lower(path).as_str(),
        ".png"
            | ".jpg"
            | ".jpeg"
            | ".gif"
            | ".bmp"
            | ".ico"
            | ".webp"
            | ".mp4"
            | ".avi"
            | ".mkv"
            | ".mp3"
            | ".wav"
            | ".flac"
            | ".exe"
            | ".dll"
            | ".sys"
            | ".o"
            | ".obj"
            | ".lib"
            | ".a"
            | ".zip"
            | ".rar"
            | ".7z"
            | ".tar"
            | ".gz"
            | ".docx"
            | ".xlsx"
            | ".pptx"
            | ".doc"
            | ".xls"
            | ".ppt"
            | ".db"
            | ".sqlite"
            | ".mdb"
    )
}

/// `IsBinaryFile`: magic numbers, any NUL byte, or >10% control characters in the first 8 KiB.
/// UTF-16 text (which contains NULs) is recognised by its BOM first.
pub fn is_binary(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return false;
    }
    let check = &bytes[..bytes.len().min(8192)];
    if bytes.len() >= 4 {
        if bytes.starts_with(b"\x89PNG")
            || bytes.starts_with(&[0xFF, 0xD8])
            || bytes.starts_with(b"GIF")
        {
            return true;
        }
        if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"MZ") {
            return true;
        }
        if bytes.starts_with(b"%PDF") {
            return false;
        }
    }
    let mut control = 0usize;
    for &c in check {
        if c == 0 {
            return true;
        }
        if c < 32 && !matches!(c, 9 | 10 | 13 | 27) {
            control += 1;
        }
    }
    control > check.len() / 10
}

/// Extensions `dragdrop.c` always accepts.
const DROP_EXTENSIONS: &[&str] = &[
    ".txt",
    ".c",
    ".h",
    ".cpp",
    ".hpp",
    ".java",
    ".js",
    ".ts",
    ".jsx",
    ".tsx",
    ".py",
    ".go",
    ".rs",
    ".html",
    ".htm",
    ".css",
    ".json",
    ".xml",
    ".yaml",
    ".yml",
    ".sql",
    ".php",
    ".rb",
    ".sh",
    ".bat",
    ".ps1",
    ".md",
    ".markdown",
    ".log",
    ".ini",
    ".cfg",
    ".conf",
    ".rc",
    ".gitignore",
    ".env",
    ".csv",
    ".tsv",
    ".makefile",
    ".cmake",
];

/// `DragDrop_IsValidFile`: no extension or a known text extension is fine; otherwise
/// files under 10 MB are accepted when their first 8 KiB has no NUL byte.
pub fn is_droppable(path: &Path) -> bool {
    let ext = ext_lower(path);
    if ext.is_empty() || DROP_EXTENSIONS.contains(&ext.as_str()) {
        return true;
    }
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() >= 10 * 1024 * 1024 {
        return false;
    }
    let mut buf = vec![0u8; 8192];
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let n = f.read(&mut buf).unwrap_or(0);
    !buf[..n].contains(&0)
}

/// A file read from disk.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// Text with `\n` line breaks.
    pub text: String,
    pub line_ending: LineEnding,
    pub encoding: Encoding,
    pub mode: FileMode,
    pub total_size: u64,
    pub loaded_bytes: u64,
}

#[derive(Debug)]
pub enum LoadError {
    Io(io::Error),
    /// The content looks binary; the caller may ask and retry with `allow_binary`.
    Binary,
    /// An Excel workbook; the caller may ask and retry with `allow_binary`.
    Excel,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "{}", e),
            LoadError::Binary => f.write_str("The file appears to be binary"),
            LoadError::Excel => f.write_str("The file is an Excel workbook"),
        }
    }
}

impl From<io::Error> for LoadError {
    fn from(e: io::Error) -> Self {
        LoadError::Io(e)
    }
}

/// Cuts a UTF-8 byte buffer at the last complete character so chunked loading never
/// splits a multi-byte sequence. Returns the usable length.
pub fn utf8_safe_len(bytes: &[u8]) -> usize {
    let n = bytes.len();
    for back in 0..4.min(n) {
        let i = n - 1 - back;
        let b = bytes[i];
        if b & 0x80 == 0 {
            return n; // ASCII last byte: complete
        }
        if b & 0xC0 == 0xC0 {
            let need = if b >= 0xF0 {
                4
            } else if b >= 0xE0 {
                3
            } else {
                2
            };
            return if n - i >= need { n } else { i };
        }
    }
    n
}

/// Leave incomplete characters and a possible split CRLF for the next chunk.
fn trim_chunk(bytes: &mut Vec<u8>, encoding: Encoding) {
    match encoding {
        Encoding::Utf16Le | Encoding::Utf16Be => {
            bytes.truncate(bytes.len() & !1);
            let last_unit = |bytes: &[u8]| {
                let [a, b] = *bytes.last_chunk::<2>()?;
                Some(if encoding == Encoding::Utf16Le {
                    u16::from_le_bytes([a, b])
                } else {
                    u16::from_be_bytes([a, b])
                })
            };
            if matches!(last_unit(bytes), Some(0xD800..=0xDBFF)) {
                bytes.truncate(bytes.len() - 2);
            }
            if last_unit(bytes) == Some(13) {
                bytes.truncate(bytes.len() - 2);
            }
        }
        _ => {
            if encoding != Encoding::Ansi {
                bytes.truncate(utf8_safe_len(bytes));
            }
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
        }
    }
}

/// Reads a file, choosing the large-file mode from its size.
pub fn load(path: &Path, allow_binary: bool) -> Result<Loaded, LoadError> {
    if !allow_binary && is_excel_file(path) {
        return Err(LoadError::Excel);
    }
    let mut f = File::open(path)?;
    let total = f.metadata()?.len();
    let mode = detect_file_mode(total);
    let limit = match mode {
        FileMode::Normal => total,
        FileMode::Partial => INITIAL_CHUNK_SIZE,
        FileMode::ReadOnly | FileMode::Mmap => PREVIEW_SIZE,
    };
    let mut bytes = Vec::with_capacity(limit.min(total) as usize);
    (&mut f).take(limit).read_to_end(&mut bytes)?;
    if !allow_binary && is_binary(&bytes) {
        return Err(LoadError::Binary);
    }
    let utf16 = if bytes.starts_with(&[0xFF, 0xFE]) {
        Some(Encoding::Utf16Le)
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        Some(Encoding::Utf16Be)
    } else {
        None
    };
    if (bytes.len() as u64) < total {
        trim_chunk(&mut bytes, utf16.unwrap_or(Encoding::Utf8));
    }
    let (text, encoding) = decode(&bytes);
    let line_ending = detect_line_ending(if utf16.is_some() {
        text.as_bytes()
    } else {
        &bytes
    });
    Ok(Loaded {
        text: crate::core::editor::normalize_newlines(&text),
        line_ending,
        encoding,
        mode,
        total_size: total,
        loaded_bytes: bytes.len() as u64,
    })
}

/// F5 "Load More" for partial files: the next chunk after `offset`. Returns the text
/// (`\n` line breaks) and the new offset.
pub fn load_more(
    path: &Path,
    offset: u64,
    chunk: u64,
    encoding: Encoding,
) -> io::Result<(String, u64)> {
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    let total = f.metadata()?.len();
    f.take(chunk).read_to_end(&mut bytes)?;
    if offset + (bytes.len() as u64) < total {
        trim_chunk(&mut bytes, encoding);
    }
    let text = match encoding {
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let codec = if encoding == Encoding::Utf16Le {
                encoding_rs::UTF_16LE
            } else {
                encoding_rs::UTF_16BE
            };
            codec.decode_without_bom_handling(&bytes).0.into_owned()
        }
        Encoding::Ansi => encoding_rs::WINDOWS_1252.decode(&bytes).0.into_owned(),
        _ => String::from_utf8_lossy(&bytes).into_owned(),
    };
    let new_offset = offset + bytes.len() as u64;
    Ok((crate::core::editor::normalize_newlines(&text), new_offset))
}

/// Converts `\n` text to the given line ending.
pub fn with_line_ending(text: &str, le: LineEnding) -> String {
    match le {
        LineEnding::Lf => text.to_string(),
        _ => text.replace('\n', le.as_str()),
    }
}

/// Safe save (`WriteFileContent`): writes a temp file next to the target, flushes it,
/// then renames it over the original so a failed save never destroys the old file.
pub fn save(path: &Path, text: &str, le: LineEnding, encoding: Encoding) -> io::Result<()> {
    let bytes = encode(&with_line_ending(text, le), encoding);
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "xnote".into());
    let tmp = dir.join(format!(".{}.xnote-tmp-{}", name, std::process::id()));
    let result = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        // Keep the original's permissions (e.g. executable scripts) where possible.
        if let Ok(meta) = fs::metadata(path) {
            let _ = fs::set_permissions(&tmp, meta.permissions());
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// The file name shown in tabs and the title (the part after the last \\ or /).
pub fn display_name(path: &Path) -> String {
    let s = path.to_string_lossy();
    s.rsplit(['\\', '/']).next().unwrap_or(&s).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_endings() {
        assert_eq!(detect_line_ending(b"a\r\nb\nc"), LineEnding::Crlf);
        assert_eq!(detect_line_ending(b"a\nb"), LineEnding::Lf);
        assert_eq!(detect_line_ending(b"a\rb"), LineEnding::Cr);
        assert_eq!(detect_line_ending(b"abc"), LineEnding::Crlf);
        assert_eq!(with_line_ending("a\nb", LineEnding::Crlf), "a\r\nb");
        assert_eq!(with_line_ending("a\nb", LineEnding::Cr), "a\rb");
    }

    #[test]
    fn modes() {
        assert_eq!(detect_file_mode(0), FileMode::Normal);
        assert_eq!(detect_file_mode(THRESHOLD_PARTIAL - 1), FileMode::Normal);
        assert_eq!(detect_file_mode(THRESHOLD_PARTIAL), FileMode::Partial);
        assert_eq!(detect_file_mode(THRESHOLD_READONLY), FileMode::ReadOnly);
        assert_eq!(detect_file_mode(THRESHOLD_MMAP), FileMode::Mmap);
        assert!(FileMode::Mmap.is_read_only());
        assert!(!FileMode::Partial.is_read_only());
    }

    #[test]
    fn decoding() {
        assert_eq!(
            decode(b"\xEF\xBB\xBFhi"),
            ("hi".to_string(), Encoding::Utf8Bom)
        );
        assert_eq!(
            decode("héllo".as_bytes()),
            ("héllo".to_string(), Encoding::Utf8)
        );
        assert_eq!(decode(b"caf\xE9"), ("café".to_string(), Encoding::Ansi));
        assert_eq!(
            decode(b"\xFF\xFEh\x00i\x00"),
            ("hi".to_string(), Encoding::Utf16Le)
        );
        assert_eq!(
            decode(b"\xFE\xFF\x00h\x00i"),
            ("hi".to_string(), Encoding::Utf16Be)
        );
        assert_eq!(encode("hi", Encoding::Utf8Bom), b"\xEF\xBB\xBFhi");
        assert_eq!(encode("hi", Encoding::Utf16Le), b"\xFF\xFEh\x00i\x00");
    }

    #[test]
    fn utf16_round_trip_preserves_crlf_and_leading_character() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("utf16.txt");
        for encoding in [Encoding::Utf16Le, Encoding::Utf16Be] {
            let original = encode("\u{feff}halo\r\ndunia\r\n", encoding);
            fs::write(&path, &original).unwrap();
            let loaded = load(&path, false).unwrap();
            assert_eq!(loaded.line_ending, LineEnding::Crlf);
            assert_eq!(loaded.text, "\u{feff}halo\ndunia\n");
            save(&path, &loaded.text, loaded.line_ending, loaded.encoding).unwrap();
            assert_eq!(fs::read(&path).unwrap(), original);
        }
    }

    #[test]
    fn binary_detection() {
        assert!(is_binary(b"\x89PNG\r\n"));
        assert!(is_binary(b"MZ\x90\x00"));
        assert!(is_binary(b"abc\x00def"));
        assert!(!is_binary(b"%PDF-1.4 \x01"));
        assert!(!is_binary(b"plain text\n"));
        assert!(is_binary(&[1u8; 100]));
        assert!(!is_binary(b"\xFF\xFEa\x00"));
        assert!(is_excel_file(Path::new("C:/x/Book.XLSX")));
        assert!(is_known_binary_extension(Path::new("a.exe")));
        assert!(!is_known_binary_extension(Path::new("a.svg")));
    }

    #[test]
    fn utf8_boundaries() {
        let s = "aé€😀".as_bytes();
        for cut in 0..=s.len() {
            let k = utf8_safe_len(&s[..cut]);
            assert!(std::str::from_utf8(&s[..k]).is_ok(), "cut {cut}");
            assert!(cut - k < 4);
        }
    }

    #[test]
    fn names() {
        assert_eq!(
            display_name(Path::new(r"C:\Users\me\notes.txt")),
            "notes.txt"
        );
        assert_eq!(display_name(Path::new("/home/me/a.rs")), "a.rs");
    }
}
