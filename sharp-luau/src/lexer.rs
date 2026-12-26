//! Turns source text into tokens. Problems are collected, never fatal.

use std::collections::HashMap;
use std::rc::Rc;

use crate::budget::Steps;
use crate::diag::{Diagnostic, Severity, Span};
use crate::number::parse_literal;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Eof,
    Name(Rc<str>),
    /// Keywords and punctuation.
    Sym(&'static str),
    Str(Rc<[u8]>),
    Number(f64),
    /// `` `text` `` with no expressions.
    InterpSimple(Rc<[u8]>),
    /// `` `text{ ``
    InterpBegin(Rc<[u8]>),
    /// `}text{`
    InterpMid(Rc<[u8]>),
    /// `` }text` ``
    InterpEnd(Rc<[u8]>),
    /// `@name`
    Attribute(Rc<str>),
    /// Text that has already been reported as an error.
    Error,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

const KEYWORDS: [&str; 21] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in", "local", "nil", "not", "or",
    "repeat", "return", "then", "true", "until", "while",
];

/// Longest first, so that prefixes do not win.
const PUNCTUATION: [&str; 45] = [
    "...", "..=", "//=", "==", "~=", "<=", ">=", "->", "::", "//", "..", "+=", "-=", "*=", "/=", "%=", "^=", "@[", "+",
    "-", "*", "/", "%", "^", "#", "<", ">", "=", "(", ")", "{", "}", "[", "]", ";", ":", ",", ".", "?", "|", "&", "!",
    "~", "$", "@",
];

pub struct Lexed {
    pub tokens: Vec<Token>,
    pub errors: Vec<Diagnostic>,
}

pub fn lex(source: &[u8]) -> Lexed {
    let mut lexer = Lexer { src: source, names: HashMap::new(), pos: 0, errors: Vec::new(), braces: Vec::new() };
    if source.starts_with(b"\xef\xbb\xbf") {
        lexer.pos = 3;
    }
    if source[lexer.pos..].starts_with(b"#!") {
        lexer.skip_line();
    }
    let (mut tokens, steps) = (Vec::new(), Steps::default());
    loop {
        steps.tick();
        lexer.skip_trivia();
        let start = lexer.pos;
        let tok = lexer.next();
        let done = tok == Tok::Eof;
        tokens.push(Token { tok, span: lexer.span(start) });
        if done {
            return Lexed { tokens, errors: lexer.errors };
        }
    }
}

struct Lexer<'a> {
    src: &'a [u8],
    /// Each name is only stored once. Most of the memory that a script asks for was for names.
    names: HashMap<&'a str, Rc<str>>,
    pos: usize,
    errors: Vec<Diagnostic>,
    /// Open braces. `true` marks one that belongs to an interpolated string.
    braces: Vec<bool>,
}

impl<'a> Lexer<'a> {
    fn peek(&self, ahead: usize) -> u8 {
        self.src.get(self.pos + ahead).copied().unwrap_or(0)
    }

    fn at_end(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn span(&self, start: usize) -> Span {
        Span { start: start as u32, end: self.pos as u32 }
    }

    fn error(&mut self, start: usize, message: impl Into<String>) {
        let span = self.span(start);
        self.errors.push(Diagnostic {
            severity: Severity::Error,
            rule: "Syntax",
            message: message.into(),
            span,
            because: Vec::new(),
        });
    }

    fn skip_line(&mut self) {
        while !self.at_end() && self.peek(0) != b'\n' {
            self.pos += 1;
        }
    }

    fn skip_trivia(&mut self) {
        while !self.at_end() {
            match self.peek(0) {
                b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c => self.pos += 1,
                b'-' if self.peek(1) == b'-' => {
                    let start = self.pos;
                    self.pos += 2;
                    if let Some(level) = self.long_bracket() {
                        if self.long_body(level).is_none() {
                            self.error(start, "Unfinished comment, expected closing brackets");
                        }
                    } else {
                        self.skip_line();
                    }
                }
                _ => return,
            }
        }
    }

    /// The level of a `[==[` at the current position, without consuming it.
    fn long_bracket(&self) -> Option<usize> {
        if self.peek(0) != b'[' {
            return None;
        }
        let level = self.src[self.pos + 1..].iter().take_while(|b| **b == b'=').count();
        (self.peek(level + 1) == b'[').then_some(level)
    }

    fn long_body(&mut self, level: usize) -> Option<Vec<u8>> {
        self.pos += level + 2;
        let start = self.pos;
        while !self.at_end() {
            if self.peek(0) == b']' {
                let equals = self.src[self.pos + 1..].iter().take_while(|b| **b == b'=').count();
                if equals == level && self.peek(level + 1) == b']' {
                    let mut body = self.src[start..self.pos].to_vec();
                    self.pos += level + 2;
                    // Line endings are normalised and the first one is dropped.
                    let mut index = 0;
                    body.retain(|b| {
                        index += 1;
                        *b != b'\r' || self.src.get(start + index) != Some(&b'\n')
                    });
                    if body.first() == Some(&b'\n') {
                        body.remove(0);
                    }
                    return Some(body);
                }
            }
            self.pos += 1;
        }
        None
    }

    fn next(&mut self) -> Tok {
        if self.at_end() {
            return Tok::Eof;
        }
        let start = self.pos;
        let c = self.peek(0);
        if c.is_ascii_alphabetic() || c == b'_' {
            let name = self.name();
            return match KEYWORDS.iter().find(|k| **k == name) {
                Some(keyword) => Tok::Sym(keyword),
                None => Tok::Name(self.names.entry(name).or_insert_with(|| name.into()).clone()),
            };
        }
        if c.is_ascii_digit() || (c == b'.' && self.peek(1).is_ascii_digit()) {
            return self.number();
        }
        match c {
            b'"' | b'\'' => {
                self.pos += 1;
                return match self.quoted(start, c) {
                    Some((bytes, _)) => Tok::Str(bytes.into()),
                    None => Tok::Error,
                };
            }
            b'`' => {
                self.pos += 1;
                return self.interpolated(start, true);
            }
            b'[' => {
                if let Some(level) = self.long_bracket() {
                    return match self.long_body(level) {
                        Some(body) => Tok::Str(body.into()),
                        None => {
                            self.error(start, "Unfinished string, expected closing brackets");
                            Tok::Error
                        }
                    };
                }
            }
            b'{' => self.braces.push(false),
            b'}' if self.braces.pop() == Some(true) => {
                self.pos += 1;
                return self.interpolated(start, false);
            }
            b'@' if self.peek(1).is_ascii_alphabetic() || self.peek(1) == b'_' => {
                self.pos += 1;
                return Tok::Attribute(self.name().into());
            }
            _ => {}
        }
        for symbol in PUNCTUATION {
            if self.src[start..].starts_with(symbol.as_bytes()) {
                self.pos += symbol.len();
                return Tok::Sym(symbol);
            }
        }
        self.pos += 1;
        while !self.at_end() && self.peek(0) & 0xc0 == 0x80 {
            self.pos += 1;
        }
        let text = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
        self.error(start, format!("Unexpected character '{}'", text.escape_debug()));
        Tok::Error
    }

    fn name(&mut self) -> &'a str {
        let start = self.pos;
        while self.peek(0).is_ascii_alphanumeric() || self.peek(0) == b'_' {
            self.pos += 1;
        }
        std::str::from_utf8(&self.src[start..self.pos]).expect("only letters, digits and _")
    }

    fn number(&mut self) -> Tok {
        let start = self.pos;
        while self.peek(0).is_ascii_digit() || self.peek(0) == b'.' || self.peek(0) == b'_' {
            self.pos += 1;
        }
        if matches!(self.peek(0), b'e' | b'E') {
            self.pos += 1;
            if matches!(self.peek(0), b'+' | b'-') {
                self.pos += 1;
            }
        }
        while self.peek(0).is_ascii_alphanumeric() || self.peek(0) == b'_' {
            self.pos += 1;
        }
        match parse_literal(&self.src[start..self.pos]) {
            Some(value) => Tok::Number(value),
            None => {
                self.error(start, "Malformed number");
                Tok::Error
            }
        }
    }

    fn interpolated(&mut self, start: usize, opening: bool) -> Tok {
        let Some((bytes, ended)) = self.quoted(start, b'`') else {
            return Tok::Error;
        };
        let bytes: Rc<[u8]> = bytes.into();
        match (opening, ended) {
            (true, true) => Tok::InterpSimple(bytes),
            (false, true) => Tok::InterpEnd(bytes),
            (opening, false) => {
                self.braces.push(true);
                if opening {
                    Tok::InterpBegin(bytes)
                } else {
                    Tok::InterpMid(bytes)
                }
            }
        }
    }

    /// Reads up to the closing `quote`. The flag is false if it stopped at the
    /// `{` of an interpolated expression instead.
    fn quoted(&mut self, start: usize, quote: u8) -> Option<(Vec<u8>, bool)> {
        let mut out = Vec::new();
        loop {
            let c = self.peek(0);
            if self.at_end() || c == b'\n' || (c == b'\r' && quote != b'`') {
                let what = if quote == b'`' { "interpolated string" } else { "string" };
                self.error(start, format!("Malformed {what}; did you forget to finish it?"));
                return None;
            }
            self.pos += 1;
            match c {
                _ if c == quote => return Some((out, true)),
                b'{' if quote == b'`' => {
                    if self.peek(0) == b'{' {
                        self.error(
                            self.pos - 1,
                            "Double braces are not permitted within interpolated strings; did you mean '\\{'?",
                        );
                    }
                    return Some((out, false));
                }
                b'\\' => self.escape(&mut out),
                _ => out.push(c),
            }
        }
    }

    fn escape(&mut self, out: &mut Vec<u8>) {
        let start = self.pos - 1;
        let c = self.peek(0);
        self.pos += 1;
        match c {
            b'a' => out.push(7),
            b'b' => out.push(8),
            b'f' => out.push(12),
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'v' => out.push(11),
            b'\n' => out.push(b'\n'),
            b'\r' => {
                out.push(b'\n');
                if self.peek(0) == b'\n' {
                    self.pos += 1;
                }
            }
            b'z' => {
                while !self.at_end() && (self.peek(0).is_ascii_whitespace() || self.peek(0) == 0x0b) {
                    self.pos += 1;
                }
            }
            b'x' => {
                let digit = |b: u8| char::from(b).to_digit(16);
                match (digit(self.peek(0)), digit(self.peek(1))) {
                    (Some(high), Some(low)) => {
                        out.push((high * 16 + low) as u8);
                        self.pos += 2;
                    }
                    _ => self.error(start, "String literal contains malformed escape sequence"),
                }
            }
            b'u' => {
                let digits: Vec<u8> = self.src[self.pos.min(self.src.len())..]
                    .iter()
                    .skip(1)
                    .take_while(|b| b.is_ascii_hexdigit())
                    .copied()
                    .collect();
                let code = digits.iter().try_fold(0u32, |code, b| {
                    let next = code * 16 + char::from(*b).to_digit(16)?;
                    (next <= 0x10_ffff).then_some(next)
                });
                match code {
                    Some(code) if self.peek(0) == b'{' && !digits.is_empty() && self.peek(digits.len() + 1) == b'}' => {
                        push_utf8(out, code);
                        self.pos += digits.len() + 2;
                    }
                    _ => self.error(start, "String literal contains malformed escape sequence"),
                }
            }
            b'0'..=b'9' => {
                let mut code = u32::from(c - b'0');
                for _ in 0..2 {
                    if self.peek(0).is_ascii_digit() {
                        code = code * 10 + u32::from(self.peek(0) - b'0');
                        self.pos += 1;
                    }
                }
                match u8::try_from(code) {
                    Ok(byte) => out.push(byte),
                    Err(_) => self.error(start, "String literal contains malformed escape sequence"),
                }
            }
            _ if self.pos > self.src.len() => self.pos = self.src.len(),
            _ => out.push(c),
        }
    }
}

/// Encodes a code point the way Lua does: surrogates are allowed.
pub fn push_utf8(out: &mut Vec<u8>, code: u32) {
    let tail = |shift: u32| 0x80 | ((code >> shift) & 0x3f) as u8;
    match code {
        0..=0x7f => out.push(code as u8),
        0x80..=0x7ff => out.extend([0xc0 | (code >> 6) as u8, tail(0)]),
        0x800..=0xffff => out.extend([0xe0 | (code >> 12) as u8, tail(6), tail(0)]),
        _ => out.extend([0xf0 | (code >> 18) as u8, tail(12), tail(6), tail(0)]),
    }
}
