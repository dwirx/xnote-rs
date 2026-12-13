//! JSON pretty-printer and minifier, ported from the original `src/json_format.c`.
//!
//! The parser deliberately mirrors the original hand-written recursive-descent
//! parser (same accepted grammar, same error messages, same line/column
//! bookkeeping) instead of using `serde_json`, so that the editor reports the
//! exact same errors and produces byte-identical output.

/// A parsed JSON value. Objects keep insertion order and duplicate keys, like the original.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

/// A parse failure with the original's message format: `"<what> at line L, column C"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for JsonError {}

struct Parser<'a> {
    input: &'a [char],
    pos: usize,
    line: usize,
    column: usize,
    error: String,
}

impl<'a> Parser<'a> {
    fn new(input: &'a [char]) -> Self {
        Parser {
            input,
            pos: 0,
            line: 1,
            column: 1,
            error: String::new(),
        }
    }

    fn current(&self) -> char {
        self.input.get(self.pos).copied().unwrap_or('\0')
    }

    fn next(&mut self) -> char {
        if self.pos >= self.input.len() {
            return '\0';
        }
        let ch = self.input[self.pos];
        self.pos += 1;
        if ch == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        ch
    }

    fn skip_ws(&mut self) {
        while self.pos < self.input.len() {
            match self.current() {
                ' ' | '\t' | '\n' | '\r' => {
                    self.next();
                }
                _ => break,
            }
        }
    }

    fn set_error(&mut self, message: &str) {
        self.error = format!("{} at line {}, column {}", message, self.line, self.column);
    }

    fn fail<T>(&mut self, message: &str) -> Option<T> {
        self.set_error(message);
        None
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.current() != '"' {
            return self.fail("Expected '\"'");
        }
        self.next();
        // UTF-16 code units, exactly like the original WCHAR buffer.
        let mut units: Vec<u16> = Vec::new();
        while self.pos < self.input.len() {
            let ch = self.current();
            if ch == '"' {
                self.next();
                return Some(finish_string(&units));
            }
            if ch == '\\' {
                self.next();
                let esc = self.current();
                match esc {
                    '"' => units.push('"' as u16),
                    '\\' => units.push('\\' as u16),
                    '/' => units.push('/' as u16),
                    'b' => units.push(0x08),
                    'f' => units.push(0x0c),
                    'n' => units.push('\n' as u16),
                    'r' => units.push('\r' as u16),
                    't' => units.push('\t' as u16),
                    'u' => {
                        self.next();
                        let mut value: u32 = 0;
                        for i in 0..4 {
                            let h = self.current();
                            match h.to_digit(16) {
                                Some(d) if h.is_ascii_hexdigit() => value = value * 16 + d,
                                _ => return self.fail("Invalid Unicode escape"),
                            }
                            if i < 3 {
                                self.next();
                            }
                        }
                        units.push(value as u16);
                    }
                    _ => return self.fail("Invalid escape sequence"),
                }
                self.next();
            } else if ch == '\0' || ch == '\n' {
                return self.fail("Unterminated string");
            } else {
                let mut buf = [0u16; 2];
                units.extend_from_slice(ch.encode_utf16(&mut buf));
                self.next();
            }
        }
        self.fail("Unterminated string")
    }

    fn is_digit(&self) -> bool {
        self.current().is_ascii_digit()
    }

    fn parse_number(&mut self) -> Option<JsonValue> {
        let start = self.pos;
        if self.current() == '-' {
            self.next();
        }
        if self.current() == '0' {
            self.next();
        } else if ('1'..='9').contains(&self.current()) {
            while self.is_digit() {
                self.next();
            }
        } else {
            return self.fail("Invalid number");
        }
        if self.current() == '.' {
            self.next();
            if !self.is_digit() {
                return self.fail("Invalid number: expected digit after decimal");
            }
            while self.is_digit() {
                self.next();
            }
        }
        if self.current() == 'e' || self.current() == 'E' {
            self.next();
            if self.current() == '+' || self.current() == '-' {
                self.next();
            }
            if !self.is_digit() {
                return self.fail("Invalid number: expected digit in exponent");
            }
            while self.is_digit() {
                self.next();
            }
        }
        let text: String = self.input[start..self.pos].iter().collect();
        // The grammar above only lets valid float literals through, so this cannot fail.
        Some(JsonValue::Number(text.parse::<f64>().unwrap_or(0.0)))
    }

    fn parse_array(&mut self) -> Option<JsonValue> {
        if self.current() != '[' {
            return self.fail("Expected '['");
        }
        self.next();
        let mut items = Vec::new();
        self.skip_ws();
        if self.current() == ']' {
            self.next();
            return Some(JsonValue::Array(items));
        }
        loop {
            self.skip_ws();
            items.push(self.parse_value()?);
            self.skip_ws();
            if self.current() == ']' {
                self.next();
                return Some(JsonValue::Array(items));
            }
            if self.current() != ',' {
                return self.fail("Expected ',' or ']'");
            }
            self.next();
        }
    }

    fn parse_object(&mut self) -> Option<JsonValue> {
        if self.current() != '{' {
            return self.fail("Expected '{'");
        }
        self.next();
        let mut members = Vec::new();
        self.skip_ws();
        if self.current() == '}' {
            self.next();
            return Some(JsonValue::Object(members));
        }
        loop {
            self.skip_ws();
            if self.current() != '"' {
                return self.fail("Expected string key");
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.current() != ':' {
                return self.fail("Expected ':'");
            }
            self.next();
            self.skip_ws();
            let value = self.parse_value()?;
            members.push((key, value));
            self.skip_ws();
            if self.current() == '}' {
                self.next();
                return Some(JsonValue::Object(members));
            }
            if self.current() != ',' {
                return self.fail("Expected ',' or '}'");
            }
            self.next();
        }
    }

    fn literal(&mut self, word: &str) -> bool {
        let n = word.chars().count();
        if self.pos + n > self.input.len() {
            return false;
        }
        if !self.input[self.pos..self.pos + n]
            .iter()
            .copied()
            .eq(word.chars())
        {
            return false;
        }
        let next = self.input.get(self.pos + n).copied().unwrap_or('\0');
        if matches!(next, '\0' | ',' | ']' | '}' | ' ' | '\t' | '\n' | '\r') {
            self.pos += n;
            self.column += n;
            true
        } else {
            false
        }
    }

    fn parse_value(&mut self) -> Option<JsonValue> {
        self.skip_ws();
        let ch = self.current();
        if ch == '"' {
            return self.parse_string().map(JsonValue::String);
        }
        if ch == '{' {
            return self.parse_object();
        }
        if ch == '[' {
            return self.parse_array();
        }
        if ch == '-' || ch.is_ascii_digit() {
            return self.parse_number();
        }
        if self.literal("true") {
            return Some(JsonValue::Bool(true));
        }
        if self.literal("false") {
            return Some(JsonValue::Bool(false));
        }
        if self.literal("null") {
            return Some(JsonValue::Null);
        }
        self.fail("Unexpected character")
    }
}

/// The original stores strings in NUL-terminated WCHAR buffers, so a \u0000 escape
/// truncates the string there. UTF-16 surrogate pairs are combined; a lone surrogate
/// becomes U+FFFD (Rust strings cannot hold it).
fn finish_string(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    char::decode_utf16(units[..end].iter().copied())
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// Parses a whole document. Mirrors `JsonParse`.
pub fn parse(input: &str) -> Result<JsonValue, JsonError> {
    // The original works on NUL-terminated text: anything after a NUL is invisible to it.
    let visible = input.split('\0').next().unwrap_or("");
    if visible.is_empty() {
        return Err(JsonError {
            message: "Empty input".into(),
            line: 1,
            column: 1,
        });
    }
    let chars: Vec<char> = visible.chars().collect();
    let mut p = Parser::new(&chars);
    match p.parse_value() {
        Some(root) => {
            p.skip_ws();
            if p.current() != '\0' {
                p.set_error("Unexpected content after JSON");
                Err(JsonError {
                    message: p.error,
                    line: p.line,
                    column: p.column,
                })
            } else {
                Ok(root)
            }
        }
        None => Err(JsonError {
            message: p.error,
            line: p.line,
            column: p.column,
        }),
    }
}

fn push_escaped(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Formats a number the way the original does: `%.0f` for integral values below 1e15,
/// otherwise C's `%.15g`.
pub fn format_number(num: f64) -> String {
    if num.is_nan() {
        return if num.is_sign_negative() {
            "-nan".into()
        } else {
            "nan".into()
        };
    }
    if num.is_infinite() {
        return if num < 0.0 {
            "-inf".into()
        } else {
            "inf".into()
        };
    }
    if num == num.floor() && num.abs() < 1e15 {
        return format!("{:.0}", num);
    }
    format_g(num, 15)
}

/// C `printf("%.*g")` for finite values.
fn format_g(num: f64, precision: usize) -> String {
    let p = precision.max(1);
    let sci = format!("{:.*e}", p - 1, num);
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let x: i32 = exp.parse().unwrap_or(0);
    if (x as i64) < p as i64 && x >= -4 {
        let decimals = (p as i32 - 1 - x).max(0) as usize;
        strip_zeros(format!("{:.*}", decimals, num))
    } else {
        let m = strip_zeros(mantissa.to_string());
        let sign = if x < 0 { '-' } else { '+' };
        format!("{}e{}{:02}", m, sign, x.abs())
    }
}

fn strip_zeros(s: String) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn format_value(out: &mut String, value: &JsonValue, indent: usize, step: usize, nl: &str) {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(n) => out.push_str(&format_number(*n)),
        JsonValue::String(s) => push_escaped(out, s),
        JsonValue::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            out.push_str(nl);
            for (i, item) in items.iter().enumerate() {
                out.extend(std::iter::repeat_n(' ', indent + step));
                format_value(out, item, indent + step, step, nl);
                if i + 1 < items.len() {
                    out.push(',');
                }
                out.push_str(nl);
            }
            out.extend(std::iter::repeat_n(' ', indent));
            out.push(']');
        }
        JsonValue::Object(members) => {
            if members.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            out.push_str(nl);
            for (i, (k, v)) in members.iter().enumerate() {
                out.extend(std::iter::repeat_n(' ', indent + step));
                push_escaped(out, k);
                out.push_str(": ");
                format_value(out, v, indent + step, step, nl);
                if i + 1 < members.len() {
                    out.push(',');
                }
                out.push_str(nl);
            }
            out.extend(std::iter::repeat_n(' ', indent));
            out.push('}');
        }
    }
}

fn minify_value(out: &mut String, value: &JsonValue) {
    match value {
        JsonValue::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                minify_value(out, item);
            }
            out.push(']');
        }
        JsonValue::Object(members) => {
            out.push('{');
            for (i, (k, v)) in members.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                push_escaped(out, k);
                out.push(':');
                minify_value(out, v);
            }
            out.push('}');
        }
        other => format_value(out, other, 0, 0, ""),
    }
}

/// Serialises a value with the original's layout. `newline` is `"\r\n"` in the original.
pub fn to_pretty(value: &JsonValue, indent_spaces: usize, newline: &str) -> String {
    let mut out = String::new();
    format_value(&mut out, value, 0, indent_spaces, newline);
    out
}

pub fn to_minified(value: &JsonValue) -> String {
    let mut out = String::new();
    minify_value(&mut out, value);
    out
}

/// `JsonPrettyPrint`: parse + pretty print. The editor uses 4 spaces.
pub fn pretty_print(input: &str, indent_spaces: usize, newline: &str) -> Result<String, JsonError> {
    parse(input).map(|v| to_pretty(&v, indent_spaces, newline))
}

/// `JsonMinifyString`.
pub fn minify(input: &str) -> Result<String, JsonError> {
    parse(input).map(|v| to_minified(&v))
}

/// The indent the editor's "Format JSON" command uses (`FormatJsonInEditor`).
pub const EDITOR_INDENT: usize = 4;

/// Above this many characters the original asks before formatting.
pub const LARGE_JSON_CHARS: usize = 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_prints_like_original() {
        let out =
            pretty_print(r#"{"a":1,"b":[true,false,null],"c":{},"d":[]}"#, 4, "\r\n").unwrap();
        assert_eq!(
            out,
            "{\r\n    \"a\": 1,\r\n    \"b\": [\r\n        true,\r\n        false,\r\n        null\r\n    ],\r\n    \"c\": {},\r\n    \"d\": []\r\n}"
        );
    }

    #[test]
    fn minifies() {
        assert_eq!(
            minify("{ \"a\" : [ 1 , 2.5 ] ,\n \"b\":\"x y\" }").unwrap(),
            r#"{"a":[1,2.5],"b":"x y"}"#
        );
    }

    #[test]
    fn number_formatting_matches_printf() {
        assert_eq!(format_number(1.0), "1");
        assert_eq!(format_number(-0.0), "-0");
        assert_eq!(format_number(0.1), "0.1");
        assert_eq!(format_number(1e15), "1e+15");
        assert_eq!(format_number(123456789012345678.0), "1.23456789012346e+17");
        assert_eq!(format_number(1.5e-7), "1.5e-07");
        assert_eq!(format_number(0.0001), "0.0001");
        assert_eq!(format_number(1.23456789012345), "1.23456789012345");
        assert_eq!(format_number(f64::INFINITY), "inf");
        assert_eq!(format_number(999999999999999.0), "999999999999999");
    }

    #[test]
    fn error_messages_and_positions() {
        assert_eq!(parse("").unwrap_err().message, "Empty input");
        assert_eq!(
            parse("  ").unwrap_err().message,
            "Unexpected character at line 1, column 3"
        );
        let e = parse("{\n  \"a\" 1}").unwrap_err();
        assert_eq!(e.message, "Expected ':' at line 2, column 7");
        assert_eq!((e.line, e.column), (2, 7));
        assert_eq!(
            parse("[1,]").unwrap_err().message,
            "Unexpected character at line 1, column 4"
        );
        assert_eq!(
            parse("[1 2]").unwrap_err().message,
            "Expected ',' or ']' at line 1, column 4"
        );
        assert_eq!(
            parse("{\"a\":1} x").unwrap_err().message,
            "Unexpected content after JSON at line 1, column 9"
        );
        assert_eq!(
            parse("\"abc").unwrap_err().message,
            "Unterminated string at line 1, column 5"
        );
        assert_eq!(
            parse("\"a\\q\"").unwrap_err().message,
            "Invalid escape sequence at line 1, column 4"
        );
        assert_eq!(
            parse("\"\\u12g4\"").unwrap_err().message,
            "Invalid Unicode escape at line 1, column 6"
        );
        assert_eq!(
            parse("01").unwrap_err().message,
            "Unexpected content after JSON at line 1, column 2"
        );
        assert_eq!(
            parse("1.").unwrap_err().message,
            "Invalid number: expected digit after decimal at line 1, column 3"
        );
        assert_eq!(
            parse("1e+").unwrap_err().message,
            "Invalid number: expected digit in exponent at line 1, column 4"
        );
        assert_eq!(
            parse("truex").unwrap_err().message,
            "Unexpected character at line 1, column 1"
        );
        assert_eq!(
            parse("{1:2}").unwrap_err().message,
            "Expected string key at line 1, column 2"
        );
    }

    #[test]
    fn escapes_round_trip() {
        let out = minify(r#"["\"\\\/\b\f\n\r\t\u0001\u00e9\ud83d\ude00"]"#).unwrap();
        assert_eq!(out, "[\"\\\"\\\\/\\b\\f\\n\\r\\t\\u0001\u{e9}\u{1F600}\"]");
        // NUL escape truncates, like the C string in the original.
        assert_eq!(minify(r#"["ab\u0000cd"]"#).unwrap(), r#"["ab"]"#);
    }

    #[test]
    fn keeps_duplicate_keys_and_order() {
        assert_eq!(
            minify(r#"{"b":1,"a":2,"b":3}"#).unwrap(),
            r#"{"b":1,"a":2,"b":3}"#
        );
    }

    #[test]
    fn unicode_columns_count_characters() {
        let e = parse("[\"é\" x]").unwrap_err();
        assert_eq!(e.column, 6);
    }
}
