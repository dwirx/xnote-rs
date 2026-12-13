//! Language detection and syntax highlighting, ported from the original `src/syntax.c`.

use super::keywords::*;

/// Languages, in the same order (and therefore the same numeric ids) as the original
/// `LanguageType` enum. Session files store these ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Language {
    #[default]
    None = 0,
    C,
    Cpp,
    Java,
    JavaScript,
    TypeScript,
    Python,
    Go,
    Rust,
    Html,
    Css,
    Json,
    Xml,
    Yaml,
    Sql,
    Php,
    Ruby,
    Shell,
    Batch,
    PowerShell,
    Markdown,
}

impl Language {
    pub const ALL: [Language; 21] = [
        Language::None,
        Language::C,
        Language::Cpp,
        Language::Java,
        Language::JavaScript,
        Language::TypeScript,
        Language::Python,
        Language::Go,
        Language::Rust,
        Language::Html,
        Language::Css,
        Language::Json,
        Language::Xml,
        Language::Yaml,
        Language::Sql,
        Language::Php,
        Language::Ruby,
        Language::Shell,
        Language::Batch,
        Language::PowerShell,
        Language::Markdown,
    ];

    pub fn id(self) -> i32 {
        self as i32
    }

    pub fn from_id(id: i32) -> Language {
        usize::try_from(id)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
            .unwrap_or(Language::None)
    }

    /// `GetLanguageName`.
    pub fn name(self) -> &'static str {
        match self {
            Language::C => "C",
            Language::Cpp => "C++",
            Language::Java => "Java",
            Language::JavaScript => "JavaScript",
            Language::TypeScript => "TypeScript",
            Language::Python => "Python",
            Language::Go => "Go",
            Language::Rust => "Rust",
            Language::Html => "HTML",
            Language::Css => "CSS",
            Language::Json => "JSON",
            Language::Xml => "XML",
            Language::Yaml => "YAML",
            Language::Sql => "SQL",
            Language::Php => "PHP",
            Language::Ruby => "Ruby",
            Language::Shell => "Shell",
            Language::Batch => "Batch",
            Language::PowerShell => "PowerShell",
            Language::Markdown => "Markdown",
            Language::None => "Plain Text",
        }
    }

    fn keywords(self) -> &'static [&'static str] {
        match self {
            Language::C | Language::Cpp => C_KEYWORDS,
            Language::JavaScript | Language::TypeScript => JS_KEYWORDS,
            Language::Python => PYTHON_KEYWORDS,
            Language::Go => GO_KEYWORDS,
            Language::Rust => RUST_KEYWORDS,
            Language::Java => JAVA_KEYWORDS,
            Language::Sql => SQL_KEYWORDS,
            Language::Css => CSS_KEYWORDS,
            Language::Json => JSON_KEYWORDS,
            _ => &[],
        }
    }

    /// Comment delimiters used by the highlighter (`GetCommentStyle`).
    pub fn comment_style(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Language::C
            | Language::Cpp
            | Language::Java
            | Language::JavaScript
            | Language::TypeScript
            | Language::Go
            | Language::Rust
            | Language::Css
            | Language::Php => ("//", "/*", "*/"),
            Language::Python | Language::Shell | Language::Yaml => ("#", "", ""),
            Language::Sql => ("--", "/*", "*/"),
            Language::Html | Language::Xml => ("", "<!--", "-->"),
            Language::Batch => ("REM ", "", ""),
            Language::PowerShell => ("#", "<#", "#>"),
            _ => ("", "", ""),
        }
    }

    /// What "Toggle Comment" (Ctrl+/) inserts: `(prefix, suffix)`. Taken from
    /// `EditToggleComment`; CSS and HTML/XML also get their closing delimiter
    /// (the original inserted only the opening one, leaving an unclosed comment).
    pub fn toggle_comment_tokens(self) -> (&'static str, &'static str) {
        match self {
            Language::Python
            | Language::Ruby
            | Language::Shell
            | Language::PowerShell
            | Language::Yaml => ("# ", ""),
            Language::Html | Language::Xml => ("<!-- ", " -->"),
            Language::Css => ("/* ", " */"),
            Language::Batch => ("REM ", ""),
            Language::Sql => ("-- ", ""),
            _ => ("// ", ""),
        }
    }
}

/// `DetectLanguage`: by the text after the last '.', case-insensitive.
pub fn detect_language(file_name: &str) -> Language {
    let Some(dot) = file_name.rfind('.') else {
        return Language::None;
    };
    let ext = file_name[dot..].to_ascii_lowercase();
    match ext.as_str() {
        ".c" | ".h" => Language::C,
        ".cpp" | ".cxx" | ".cc" | ".hpp" | ".hxx" => Language::Cpp,
        ".js" | ".jsx" | ".mjs" => Language::JavaScript,
        ".ts" | ".tsx" => Language::TypeScript,
        ".py" | ".pyw" | ".pyx" => Language::Python,
        ".go" => Language::Go,
        ".rs" => Language::Rust,
        ".java" => Language::Java,
        ".html" | ".htm" => Language::Html,
        ".xml" => Language::Xml,
        ".css" | ".scss" | ".less" => Language::Css,
        ".json" => Language::Json,
        ".yaml" | ".yml" => Language::Yaml,
        ".sql" => Language::Sql,
        ".php" => Language::Php,
        ".rb" => Language::Ruby,
        ".sh" | ".bash" | ".zsh" => Language::Shell,
        ".bat" | ".cmd" => Language::Batch,
        ".ps1" => Language::PowerShell,
        ".md" | ".markdown" => Language::Markdown,
        _ => Language::None,
    }
}

/// `GetFileTypeString` (status bar text when highlighting is off or the language is unknown).
pub fn file_type_string(file_name: &str) -> &'static str {
    let base = file_name.rsplit(['\\', '/']).next().unwrap_or("");
    let Some(dot) = base.rfind('.') else {
        return "Normal text file";
    };
    match base[dot..].to_ascii_lowercase().as_str() {
        ".c" => "C source file",
        ".cpp" => "C++ source file",
        ".h" => "C/C++ header file",
        ".hpp" => "C++ header file",
        ".py" => "Python file",
        ".js" => "JavaScript file",
        ".ts" => "TypeScript file",
        ".html" | ".htm" => "HTML file",
        ".css" => "CSS file",
        ".json" => "JSON file",
        ".xml" => "XML file",
        ".md" => "Markdown file",
        ".java" => "Java file",
        ".cs" => "C# file",
        ".php" => "PHP file",
        ".rb" => "Ruby file",
        ".go" => "Go file",
        ".rs" => "Rust file",
        ".sql" => "SQL file",
        ".sh" => "Shell script",
        ".bat" => "Batch file",
        ".ps1" => "PowerShell file",
        ".ini" => "INI file",
        ".cfg" => "Config file",
        ".log" => "Log file",
        ".rc" => "Resource file",
        _ => "Normal text file",
    }
}

/// Colour class of one character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Token {
    #[default]
    Default = 0,
    Keyword,
    String,
    Comment,
    Number,
    Preprocessor,
}

impl Token {
    /// One-letter code used by the differential tests.
    pub fn code(self) -> char {
        match self {
            Token::Default => '.',
            Token::Keyword => 'K',
            Token::String => 'S',
            Token::Comment => 'C',
            Token::Number => 'N',
            Token::Preprocessor => 'P',
        }
    }
}

/// The original skips highlighting above 1M characters.
pub const MAX_HIGHLIGHT_CHARS: usize = 1024 * 1024;

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

fn starts_with(text: &[char], i: usize, pat: &[char]) -> bool {
    !pat.is_empty() && i + pat.len() <= text.len() && &text[i..i + pat.len()] == pat
}

/// `ApplySyntaxHighlighting`: returns one token per character of `text`.
/// Returns all-default for `Language::None` or texts above [`MAX_HIGHLIGHT_CHARS`].
pub fn highlight(text: &[char], lang: Language) -> Vec<Token> {
    let n = text.len();
    let mut out = vec![Token::Default; n];
    if lang == Language::None || n == 0 || n > MAX_HIGHLIGHT_CHARS {
        return out;
    }
    let (lc, bs, be) = lang.comment_style();
    let lc: Vec<char> = lc.chars().collect();
    let bs: Vec<char> = bs.chars().collect();
    let be: Vec<char> = be.chars().collect();
    let keywords = lang.keywords();
    let is_json = lang == Language::Json;
    let paint = |out: &mut Vec<Token>, a: usize, b: usize, t: Token| {
        for slot in &mut out[a..b.min(n)] {
            *slot = t;
        }
    };

    let mut i = 0usize;
    while i < n {
        // Line comment.
        if starts_with(text, i, &lc) {
            let start = i;
            while i < n && text[i] != '\n' {
                i += 1;
            }
            paint(&mut out, start, i, Token::Comment);
            continue;
        }
        // Block comment.
        if starts_with(text, i, &bs) {
            let start = i;
            i += bs.len();
            while i < n {
                if i + be.len() <= n && text[i..i + be.len()] == be[..] {
                    i += be.len();
                    break;
                }
                i += 1;
            }
            paint(&mut out, start, i, Token::Comment);
            continue;
        }
        let c = text[i];
        // Strings.
        let backtick = c == '\u{60}'
            && matches!(
                lang,
                Language::Python | Language::JavaScript | Language::TypeScript
            );
        if c == '"' || c == '\'' || backtick {
            let quote = c;
            let start = i;
            i += 1;
            while i < n {
                if text[i] == '\\' && i + 1 < n {
                    i += 2;
                    continue;
                }
                if text[i] == quote {
                    i += 1;
                    break;
                }
                if text[i] == '\n' && quote != '\u{60}' {
                    break;
                }
                i += 1;
            }
            let mut tok = Token::String;
            if is_json && quote == '"' {
                let mut j = i;
                while j < n && (text[j] == ' ' || text[j] == '\t') {
                    j += 1;
                }
                if j < n && text[j] == ':' {
                    tok = Token::Keyword;
                }
            }
            paint(&mut out, start, i, tok);
            continue;
        }
        // Preprocessor.
        if matches!(lang, Language::C | Language::Cpp) && c == '#' {
            let start = i;
            while i < n && text[i] != '\n' {
                i += 1;
            }
            paint(&mut out, start, i, Token::Preprocessor);
            continue;
        }
        // Numbers.
        if c.is_ascii_digit() || (c == '.' && i + 1 < n && text[i + 1].is_ascii_digit()) {
            let start = i;
            if c == '0' && i + 1 < n {
                if text[i + 1] == 'x' || text[i + 1] == 'X' {
                    i += 2;
                    while i < n && text[i].is_ascii_hexdigit() {
                        i += 1;
                    }
                } else if text[i + 1] == 'b' || text[i + 1] == 'B' {
                    i += 2;
                    while i < n && (text[i] == '0' || text[i] == '1') {
                        i += 1;
                    }
                }
            }
            if i == start {
                while i < n
                    && (text[i].is_ascii_digit()
                        || matches!(text[i], '.' | 'e' | 'E' | 'f' | 'F' | 'l' | 'L' | 'u' | 'U'))
                {
                    i += 1;
                }
            }
            paint(&mut out, start, i, Token::Number);
            continue;
        }
        // Identifiers / keywords.
        if is_ident(c) && !c.is_ascii_digit() {
            let start = i;
            while i < n && is_ident(text[i]) {
                i += 1;
            }
            let word = &text[start..i];
            if keywords.iter().any(|k| k.chars().eq(word.iter().copied())) {
                paint(&mut out, start, i, Token::Keyword);
            }
            continue;
        }
        // HTML/XML tags.
        if matches!(lang, Language::Html | Language::Xml) && c == '<' {
            let start = i;
            i += 1;
            if i < n && text[i] == '/' {
                i += 1;
            }
            let tag_start = i;
            while i < n && is_ident(text[i]) {
                i += 1;
            }
            if i > tag_start {
                paint(&mut out, start, i, Token::Preprocessor);
            }
            while i < n && text[i] != '>' {
                if is_ident(text[i]) && !text[i].is_ascii_digit() {
                    let a = i;
                    while i < n && is_ident(text[i]) {
                        i += 1;
                    }
                    paint(&mut out, a, i, Token::String);
                } else if text[i] == '"' || text[i] == '\'' {
                    let q = text[i];
                    let a = i;
                    i += 1;
                    while i < n && text[i] != q {
                        i += 1;
                    }
                    if i < n {
                        i += 1;
                    }
                    paint(&mut out, a, i, Token::String);
                } else {
                    i += 1;
                }
            }
            if i < n {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out
}

/// Convenience wrapper for &str input.
pub fn highlight_str(text: &str, lang: Language) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    highlight(&chars, lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(text: &str, lang: Language) -> String {
        highlight_str(text, lang)
            .into_iter()
            .map(Token::code)
            .collect()
    }

    #[test]
    fn detects_languages() {
        assert_eq!(detect_language(r"C:\src\main.C"), Language::C);
        assert_eq!(detect_language("a.tsx"), Language::TypeScript);
        assert_eq!(detect_language("x.YML"), Language::Yaml);
        assert_eq!(detect_language("Makefile"), Language::None);
        assert_eq!(detect_language("archive.tar.ps1"), Language::PowerShell);
        assert_eq!(detect_language(""), Language::None);
    }

    #[test]
    fn ids_round_trip() {
        for l in Language::ALL {
            assert_eq!(Language::from_id(l.id()), l);
        }
        assert_eq!(Language::from_id(99), Language::None);
        assert_eq!(Language::Markdown.id(), 20);
    }

    #[test]
    fn highlights_c() {
        assert_eq!(
            codes("#include <x>\nint a = 0x1F; // hi", Language::C),
            "PPPPPPPPPPPP.KKK.....NNNN..CCCCC"
        );
        assert_eq!(codes("/* a */\"s\\\"\"", Language::C), "CCCCCCCSSSSS");
    }

    #[test]
    fn highlights_json_keys() {
        assert_eq!(codes("{\"k\" : true}", Language::Json), ".KKK...KKKK.");
        assert_eq!(codes("[\"v\", 1.5e3]", Language::Json), ".SSS..NNNNN.");
    }

    #[test]
    fn highlights_html_tags() {
        assert_eq!(
            codes("<a href=\"x\">t</a>", Language::Html),
            "PP.SSSS.SSS..PPP."
        );
        assert_eq!(codes("<!-- c -->", Language::Html), "CCCCCCCCCC");
    }

    #[test]
    fn file_type_strings() {
        assert_eq!(file_type_string(r"C:\a\b.INI"), "INI file");
        assert_eq!(file_type_string("noext"), "Normal text file");
        assert_eq!(file_type_string("x.cs"), "C# file");
    }
}
