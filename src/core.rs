use std::fmt;

pub const MAX_DEPTH: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairError {
    pub message: String,
    pub position: usize,
}

impl fmt::Display for RepairError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at position {}", self.message, self.position)
    }
}

impl std::error::Error for RepairError {}

pub type RepairResult<T> = Result<T, RepairError>;

/// Repair malformed JSON text into valid RFC 8259 JSON in O(n) single pass.
pub fn repair_json(input: &str) -> RepairResult<String> {
    let mut parser = Repairer::new(input);
    parser.repair()
}

struct Repairer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    out: String,
    depth: usize,
}

fn is_unicode_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\u{00A0}' | '\u{FEFF}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

impl<'a> Repairer<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            out: String::with_capacity(src.len().saturating_add(16)),
            depth: 0,
        }
    }

    fn err(&self, msg: impl Into<String>) -> RepairError {
        RepairError {
            message: msg.into(),
            position: self.pos,
        }
    }

    #[inline]
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    #[inline]
    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    #[inline]
    fn peek_char(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    #[inline]
    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn skip_whitespace_and_comments(&mut self) {
        loop {
            while let Some(ch) = self.peek_char() {
                if matches!(ch, ' ' | '\t' | '\r' | '\n') || is_unicode_whitespace(ch) {
                    self.pos += ch.len_utf8();
                } else {
                    break;
                }
            }
            if self.peek() == Some(b'/') && self.peek_at(1) == Some(b'/') {
                self.pos += 2;
                while let Some(b) = self.peek() {
                    self.pos += 1;
                    if b == b'\n' {
                        break;
                    }
                }
                continue;
            }
            if self.peek() == Some(b'/') && self.peek_at(1) == Some(b'*') {
                self.pos += 2;
                while self.pos + 1 < self.bytes.len() {
                    if self.bytes[self.pos] == b'*' && self.bytes[self.pos + 1] == b'/' {
                        self.pos += 2;
                        break;
                    }
                    self.pos += 1;
                }
                if self.pos + 1 == self.bytes.len() {
                    self.pos = self.bytes.len();
                }
                continue;
            }
            if self.peek() == Some(b'#') {
                self.pos += 1;
                while let Some(b) = self.peek() {
                    self.pos += 1;
                    if b == b'\n' {
                        break;
                    }
                }
                continue;
            }
            break;
        }
    }

    fn strip_markdown_fence_open(&mut self) -> bool {
        if self.src[self.pos..].starts_with("```") {
            self.pos += 3;
            while let Some(b) = self.peek() {
                self.pos += 1;
                if b == b'\n' {
                    break;
                }
            }
            return true;
        }
        false
    }

    fn strip_markdown_fence_close(&mut self) {
        self.skip_whitespace_and_comments();
        if self.src[self.pos..].starts_with("```") {
            self.pos += 3;
            self.skip_whitespace_and_comments();
        }
    }

    /// If the input starts with LLM prose followed by a fenced markdown code block
    /// (e.g. `Sure! Here is the JSON:\n```json\n{...}\n````), advance to the fence.
    fn try_seek_fenced_block(&mut self) -> bool {
        let Some(b) = self.peek() else {
            return false;
        };
        if matches!(
            b,
            b'{' | b'[' | b'"' | b'\'' | b'0'..=b'9' | b'-' | b'+' | b'.'
        ) {
            return false;
        }
        if let Some(rel) = self.src[self.pos..].find("```") {
            self.pos += rel;
            return self.strip_markdown_fence_open();
        }
        false
    }

    fn repair(&mut self) -> RepairResult<String> {
        self.skip_whitespace_and_comments();
        let had_fence = self.strip_markdown_fence_open() || self.try_seek_fenced_block();
        self.skip_whitespace_and_comments();

        if self.is_eof() {
            return Err(self.err("Unexpected end of json string"));
        }

        let had_jsonp = self.try_skip_jsonp_prefix();
        self.skip_whitespace_and_comments();

        if !self.parse_value()? {
            return Err(self.err("Unexpected character"));
        }

        self.skip_whitespace_and_comments();
        if had_jsonp && self.peek() == Some(b')') {
            self.pos += 1;
            self.skip_whitespace_and_comments();
            if self.peek() == Some(b';') {
                self.pos += 1;
            }
        }
        if had_fence {
            self.strip_markdown_fence_close();
            // Ignore any trailing prose after closing markdown fence.
            return Ok(std::mem::take(&mut self.out));
        }

        // Support NDJSON / newline-delimited JSON values (objects, arrays, strings, numbers, bools, null).
        self.skip_whitespace_and_comments();
        // Skip trailing stray commas before checking if another value follows.
        while self.peek() == Some(b',') {
            self.pos += 1;
            self.skip_whitespace_and_comments();
        }
        if !self.is_eof() && !self.src[self.pos..].starts_with("```") {
            let first = std::mem::take(&mut self.out);
            let mut rest_items: Vec<String> = Vec::new();
            loop {
                self.skip_whitespace_and_comments();
                while self.peek() == Some(b',') {
                    self.pos += 1;
                    self.skip_whitespace_and_comments();
                }
                if self.is_eof() || self.src[self.pos..].starts_with("```") {
                    break;
                }
                let before_pos = self.pos;
                self.out.clear();
                if self.parse_value()? && !self.out.is_empty() {
                    rest_items.push(std::mem::take(&mut self.out));
                } else {
                    if self.pos == before_pos {
                        break;
                    }
                    break;
                }
            }
            if rest_items.is_empty() {
                self.out = first;
            } else {
                self.out.clear();
                self.out.push('[');
                self.out.push_str(&first);
                for item in rest_items {
                    self.out.push(',');
                    self.out.push_str(&item);
                }
                self.out.push(']');
            }
        }

        Ok(std::mem::take(&mut self.out))
    }

    fn try_skip_jsonp_prefix(&mut self) -> bool {
        let start = self.pos;
        if let Some(b) = self.peek() {
            if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
                let mut i = start;
                while i < self.bytes.len()
                    && (self.bytes[i].is_ascii_alphanumeric()
                        || matches!(self.bytes[i], b'_' | b'$' | b'.'))
                {
                    i += 1;
                }
                let ident = &self.src[start..i];
                if matches!(
                    ident,
                    "true"
                        | "false"
                        | "null"
                        | "True"
                        | "False"
                        | "None"
                        | "undefined"
                        | "NaN"
                        | "Infinity"
                        | "NumberLong"
                        | "NumberInt"
                        | "NumberDecimal"
                        | "ISODate"
                        | "ObjectId"
                        | "UUID"
                        | "Date"
                        | "Timestamp"
                ) {
                    return false;
                }
                let mut j = i;
                while j < self.bytes.len() && matches!(self.bytes[j], b' ' | b'\t') {
                    j += 1;
                }
                if j < self.bytes.len() && self.bytes[j] == b'(' {
                    self.pos = j + 1;
                    return true;
                }
            }
        }
        false
    }

    fn parse_value(&mut self) -> RepairResult<bool> {
        self.skip_whitespace_and_comments();
        let Some(b) = self.peek() else {
            return Ok(false);
        };
        match b {
            b'{' => {
                self.parse_object()?;
                Ok(true)
            }
            b'[' => {
                self.parse_array()?;
                Ok(true)
            }
            b'"' | b'\'' => {
                self.parse_string_with_concat()?;
                Ok(true)
            }
            b'0'..=b'9' | b'-' | b'+' | b'.' => {
                self.parse_number()?;
                Ok(true)
            }
            _ => {
                if let Some(ch) = self.peek_char() {
                    if matches!(ch, '\u{201C}' | '\u{201D}' | '\u{2018}' | '\u{2019}') {
                        self.parse_string_with_concat()?;
                        return Ok(true);
                    }
                }
                self.parse_keyword_or_unquoted_value()
            }
        }
    }

    fn parse_object(&mut self) -> RepairResult<()> {
        if self.depth >= MAX_DEPTH {
            return Err(self.err(format!("Maximum nesting depth ({MAX_DEPTH}) exceeded")));
        }
        self.depth += 1;
        self.pos += 1; // consume '{'
        self.out.push('{');

        let mut first = true;
        loop {
            self.skip_whitespace_and_comments();
            if self.is_eof() {
                break;
            }
            if self.peek() == Some(b'}') {
                self.pos += 1;
                break;
            }
            if self.peek() == Some(b',') {
                self.pos += 1;
                continue;
            }
            if self.src[self.pos..].starts_with("...") {
                self.pos += 3;
                continue;
            }

            if !first {
                self.out.push(',');
            }
            first = false;

            let key_ok = self.parse_key()?;
            if !key_ok {
                if self.out.ends_with(',') {
                    self.out.pop();
                }
                break;
            }

            self.skip_whitespace_and_comments();
            if matches!(self.peek(), Some(b':' | b'=')) {
                self.pos += 1;
            }
            self.out.push(':');

            self.skip_whitespace_and_comments();
            if self.is_eof() || matches!(self.peek(), Some(b'}' | b',')) || !self.parse_value()? {
                self.out.push_str("null");
            }

            self.skip_whitespace_and_comments();
            if self.peek() == Some(b',') {
                self.pos += 1;
            }
        }

        self.out.push('}');
        self.depth -= 1;
        Ok(())
    }

    fn parse_key(&mut self) -> RepairResult<bool> {
        self.skip_whitespace_and_comments();
        let Some(b) = self.peek() else {
            return Ok(false);
        };
        if matches!(b, b'"' | b'\'')
            || matches!(
                self.peek_char(),
                Some('\u{201C}' | '\u{201D}' | '\u{2018}' | '\u{2019}')
            )
        {
            self.parse_string_with_concat()?;
            return Ok(true);
        }
        let start = self.pos;
        while let Some(ch) = self.peek_char() {
            if matches!(
                ch,
                ':' | '=' | ',' | '}' | '{' | '[' | ']' | '\n' | '\r' | '\t' | ' '
            ) || is_unicode_whitespace(ch)
            {
                break;
            }
            if ch == '/' && matches!(self.peek_at(1), Some(b'/' | b'*')) {
                break;
            }
            self.pos += ch.len_utf8();
        }
        if self.pos == start {
            return Ok(false);
        }
        let raw = &self.src[start..self.pos];
        self.write_escaped_json_string(raw);
        Ok(true)
    }

    fn parse_array(&mut self) -> RepairResult<()> {
        if self.depth >= MAX_DEPTH {
            return Err(self.err(format!("Maximum nesting depth ({MAX_DEPTH}) exceeded")));
        }
        self.depth += 1;
        self.pos += 1; // consume '['
        self.out.push('[');

        let mut first = true;
        loop {
            self.skip_whitespace_and_comments();
            if self.is_eof() {
                break;
            }
            if self.peek() == Some(b']') {
                self.pos += 1;
                break;
            }
            if self.peek() == Some(b',') {
                self.pos += 1;
                continue;
            }
            if self.src[self.pos..].starts_with("...") {
                self.pos += 3;
                continue;
            }

            if !first {
                self.out.push(',');
            }
            first = false;

            if !self.parse_value()? {
                if self.out.ends_with(',') {
                    self.out.pop();
                }
                break;
            }

            self.skip_whitespace_and_comments();
            if self.peek() == Some(b',') {
                self.pos += 1;
            }
        }

        self.out.push(']');
        self.depth -= 1;
        Ok(())
    }

    fn parse_string_with_concat(&mut self) -> RepairResult<()> {
        self.out.push('"');
        self.parse_single_string_body()?;
        loop {
            let saved = self.pos;
            self.skip_whitespace_and_comments();
            if self.peek() == Some(b'+') {
                self.pos += 1;
                self.skip_whitespace_and_comments();
                if matches!(self.peek(), Some(b'"' | b'\''))
                    || matches!(
                        self.peek_char(),
                        Some('\u{201C}' | '\u{201D}' | '\u{2018}' | '\u{2019}')
                    )
                {
                    self.parse_single_string_body()?;
                    continue;
                }
            }
            self.pos = saved;
            break;
        }
        self.out.push('"');
        Ok(())
    }

    /// Peek past horizontal whitespace after a candidate closing quote to check if a valid
    /// JSON delimiter follows. If not, the quote is an unescaped inner quote (e.g. `"hello "world""`).
    fn is_valid_after_closing_quote(&self, after_pos: usize) -> bool {
        let mut j = after_pos;
        while j < self.bytes.len() {
            let b = self.bytes[j];
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                j += 1;
                continue;
            }
            if b == b'/' && matches!(self.bytes.get(j + 1), Some(b'/' | b'*')) {
                return true;
            }
            return matches!(
                b,
                b',' | b'}' | b']' | b':' | b'=' | b'+' | b')' | b';' | b'`' | b'#'
            );
        }
        true // EOF
    }

    fn parse_single_string_body(&mut self) -> RepairResult<()> {
        let Some(open_ch) = self.peek_char() else {
            return Ok(());
        };
        let is_double = matches!(open_ch, '"' | '\u{201C}' | '\u{201D}');
        self.pos += open_ch.len_utf8();

        while let Some(ch) = self.peek_char() {
            let is_close = if is_double {
                matches!(ch, '"' | '\u{201D}')
            } else {
                matches!(ch, '\'' | '\u{2019}')
            };
            if is_close {
                let next_pos = self.pos + ch.len_utf8();
                if self.is_valid_after_closing_quote(next_pos) {
                    self.pos = next_pos;
                    return Ok(());
                }
                // Unescaped inner quote inside string (e.g. `"hello "world""`) — escape and continue.
                self.pos = next_pos;
                self.push_escaped_char(ch);
                continue;
            }
            if ch == '\\' {
                self.pos += 1;
                let Some(esc) = self.peek_char() else {
                    return Ok(());
                };
                self.pos += esc.len_utf8();
                match esc {
                    '"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't' => {
                        self.out.push('\\');
                        self.out.push(esc);
                    }
                    'u' => {
                        if self.pos + 4 <= self.bytes.len()
                            && self.bytes[self.pos..self.pos + 4]
                                .iter()
                                .all(u8::is_ascii_hexdigit)
                        {
                            self.out.push_str("\\u");
                            self.out.push_str(&self.src[self.pos..self.pos + 4]);
                            self.pos += 4;
                        } else {
                            self.out.push('u');
                        }
                    }
                    '\'' => self.out.push('\''),
                    other => {
                        self.push_escaped_char(other);
                    }
                }
                continue;
            }
            self.pos += ch.len_utf8();
            self.push_escaped_char(ch);
        }
        Ok(())
    }

    fn push_escaped_char(&mut self, ch: char) {
        match ch {
            '"' => self.out.push_str("\\\""),
            '\\' => self.out.push_str("\\\\"),
            '\x08' => self.out.push_str("\\b"),
            '\x0c' => self.out.push_str("\\f"),
            '\n' => self.out.push_str("\\n"),
            '\r' => self.out.push_str("\\r"),
            '\t' => self.out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(self.out, "\\u{:04x}", c as u32);
            }
            c => self.out.push(c),
        }
    }

    fn write_escaped_json_string(&mut self, s: &str) {
        self.out.push('"');
        for ch in s.chars() {
            self.push_escaped_char(ch);
        }
        self.out.push('"');
    }

    fn parse_number(&mut self) -> RepairResult<()> {
        let start = self.pos;
        if self.src[start..].starts_with("-Infinity") {
            let after = start + "-Infinity".len();
            let boundary = self
                .bytes
                .get(after)
                .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_');
            if boundary {
                self.pos = after;
                self.out.push_str("null");
                return Ok(());
            }
        }

        if self.peek() == Some(b'+') {
            self.pos += 1;
        }
        let num_start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }

        let leading_dot = self.peek() == Some(b'.');
        let digits_start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        let has_int_digits = self.pos > digits_start;

        let mut has_frac = false;
        let mut frac_digits = 0usize;
        if self.peek() == Some(b'.') {
            has_frac = true;
            self.pos += 1;
            let fstart = self.pos;
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            frac_digits = self.pos - fstart;
        }

        let exp_pos = self.pos;
        let mut has_exp = false;
        let mut exp_digits = 0usize;
        if matches!(self.peek(), Some(b'e' | b'E')) {
            has_exp = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let estart = self.pos;
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            exp_digits = self.pos - estart;
        }

        let next_is_word = self
            .peek()
            .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'));
        if next_is_word || (!has_int_digits && frac_digits == 0) {
            while let Some(ch) = self.peek_char() {
                if matches!(ch, ',' | '}' | ']' | '\n' | '\r' | '\t' | ' ')
                    || is_unicode_whitespace(ch)
                {
                    break;
                }
                self.pos += ch.len_utf8();
            }
            let raw = &self.src[start..self.pos];
            self.write_escaped_json_string(raw);
            return Ok(());
        }

        // Emit mantissa (`num_start..exp_pos`), insert `'0'` immediately after trailing `.`
        // (fixing `5.e2` -> `5.0e2`), then append valid exponent (`exp_pos..self.pos`).
        let mantissa = &self.src[num_start..exp_pos];
        let (neg, body) = if let Some(rest) = mantissa.strip_prefix('-') {
            (true, rest)
        } else {
            (false, mantissa)
        };
        if neg {
            self.out.push('-');
        }
        if leading_dot {
            self.out.push('0');
            self.out.push_str(body);
        } else {
            let trimmed = body.trim_start_matches('0');
            if trimmed.is_empty() || trimmed.starts_with('.') {
                self.out.push('0');
                self.out.push_str(trimmed);
            } else {
                self.out.push_str(trimmed);
            }
        }
        if has_frac && frac_digits == 0 {
            self.out.push('0');
        }
        if has_exp && exp_digits > 0 {
            self.out.push_str(&self.src[exp_pos..self.pos]);
        }
        Ok(())
    }

    fn parse_keyword_or_unquoted_value(&mut self) -> RepairResult<bool> {
        let start = self.pos;
        while let Some(ch) = self.peek_char() {
            if matches!(ch, ',' | '}' | ']' | '\n' | '\r' | '(') {
                break;
            }
            // Do not break on `:` if it is part of a URL scheme (`://`).
            if ch == ':' && !self.src[self.pos..].starts_with("://") {
                break;
            }
            // Stop unquoted value on inline comments `//` or `/*` (outside `://`).
            if ch == '/' && matches!(self.peek_at(1), Some(b'/' | b'*')) {
                let prev_is_colon = self.pos > start && self.bytes[self.pos - 1] == b':';
                if !prev_is_colon {
                    break;
                }
            }
            self.pos += ch.len_utf8();
        }
        let raw_trimmed = self.src[start..self.pos].trim();

        // Handle MongoDB / BSON wrappers with bounded depth!
        if self.peek() == Some(b'(') {
            let fn_name = raw_trimmed;
            if matches!(
                fn_name,
                "NumberLong"
                    | "NumberInt"
                    | "NumberDecimal"
                    | "ISODate"
                    | "ObjectId"
                    | "UUID"
                    | "Date"
                    | "Timestamp"
            ) {
                if self.depth >= MAX_DEPTH {
                    return Err(self.err(format!("Maximum nesting depth ({MAX_DEPTH}) exceeded")));
                }
                self.depth += 1;
                self.pos += 1; // consume '('
                self.skip_whitespace_and_comments();
                if self.is_eof()
                    || matches!(self.peek(), Some(b')' | b'}' | b']' | b','))
                    || !self.parse_value()?
                {
                    self.out.push_str("null");
                }
                self.skip_whitespace_and_comments();
                if self.peek() == Some(b')') {
                    self.pos += 1;
                }
                self.depth -= 1;
                return Ok(true);
            }
        }

        if raw_trimmed.is_empty() {
            return Ok(false);
        }

        match raw_trimmed {
            "true" | "True" | "TRUE" => self.out.push_str("true"),
            "false" | "False" | "FALSE" => self.out.push_str("false"),
            "null" | "None" | "NULL" | "undefined" | "NaN" | "Infinity" => {
                self.out.push_str("null")
            }
            other => {
                self.write_escaped_json_string(other);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_common_llm_json_errors() {
        assert_eq!(
            repair_json("{a: 1, b: 'two',}").unwrap(),
            r#"{"a":1,"b":"two"}"#
        );
        assert_eq!(
            repair_json("```json\n{\"ok\": True, \"none\": None,}\n```").unwrap(),
            r#"{"ok":true,"none":null}"#
        );
        assert_eq!(
            repair_json("/* header */\n{a: 1 // inline\n b: 2}").unwrap(),
            r#"{"a":1,"b":2}"#
        );
    }

    #[test]
    fn repairs_truncated_and_concat_and_mongodb_and_jsonp() {
        assert_eq!(
            repair_json(r#"{"a": [1, 2, "unclosed"#).unwrap(),
            r#"{"a":[1,2,"unclosed"]}"#
        );
        assert_eq!(
            repair_json(r#""hello " + "world""#).unwrap(),
            r#""hello world""#
        );
        assert_eq!(
            repair_json(r#"{"id": ObjectId("507f1f77bcf86cd799439011"), "n": NumberLong(42)}"#)
                .unwrap(),
            r#"{"id":"507f1f77bcf86cd799439011","n":42}"#
        );
        assert_eq!(repair_json("callback({a: 1});").unwrap(), r#"{"a":1}"#);
    }

    #[test]
    fn p0_fixes_recursive_mongodb_empty_args_and_exp_numbers() {
        assert!(repair_json(&"ObjectId(".repeat(600)).is_err());
        assert_eq!(repair_json(r#"{"a": ObjectId(}"#).unwrap(), r#"{"a":null}"#);
        assert_eq!(repair_json(r#"[1, ObjectId(]"#).unwrap(), r#"[1,null]"#);
        assert_eq!(repair_json("5.e2").unwrap(), "5.0e2");
        assert_eq!(repair_json("-0.e1").unwrap(), "-0.0e1");
    }

    #[test]
    fn p1_fixes_prose_fences_inner_quotes_urls_ndjson_unicode_ws() {
        assert_eq!(
            repair_json("Sure! Here is JSON:\n```json\n{\"a\": 1}\n```\nHope this helps!").unwrap(),
            r#"{"a":1}"#
        );
        assert_eq!(
            repair_json(r#"{"a": "hello "world"", "b": 2}"#).unwrap(),
            r#"{"a":"hello \"world\"","b":2}"#
        );
        assert_eq!(
            repair_json("{url: https://example.com/a/b}").unwrap(),
            r#"{"url":"https://example.com/a/b"}"#
        );
        assert_eq!(repair_json("1\n2\n3").unwrap(), "[1,2,3]");
        assert_eq!(
            repair_json("{\u{2000}\"a\":\u{2003}1}").unwrap(),
            r#"{"a":1}"#
        );
    }

    #[test]
    fn enforces_max_nesting_depth() {
        let deep = "[".repeat(600);
        let err = repair_json(&deep).unwrap_err();
        assert!(err.message.contains("depth"));
    }
}
