//! Splits Luau source into tokens, so that the checks never react to comments
//! or to words inside strings. It reads damaged code too, and never fails.

use crate::budget::Steps;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Name,
    Text,
    Number,
    Symbol,
}

#[derive(Clone, Copy, Debug)]
pub struct Token<'a> {
    pub kind: Kind,
    /// For text, what is between the quotes, as written.
    pub value: &'a str,
    pub line: u32,
    /// Where it is in the source, in bytes. There is one of these for each word of a game, so they are small numbers: no
    /// script has 4 GB.
    from: u32,
    to: u32,
    /// Part of an interpolated string.
    pub joined: bool,
}

impl Token<'_> {
    pub fn start(&self) -> usize {
        self.from as usize
    }
    /// Just after it.
    pub fn end(&self) -> usize {
        self.to as usize
    }
}

const SYMBOLS: &[&str] =
    &["...", "..=", "//=", "..", "==", "~=", "<=", ">=", "->", "::", "+=", "-=", "*=", "/=", "%=", "^=", "//"];

struct Reader<'a> {
    source: &'a str,
    bytes: &'a [u8],
    at: usize,
    line: u32,
    tokens: Vec<Token<'a>>,
    /// One entry per interpolated string we are inside; counts the braces opened in its code.
    braces: Vec<u32>,
}

pub fn tokenize(source: &str) -> Vec<Token<'_>> {
    let mut reader =
        Reader { source, bytes: source.as_bytes(), at: 0, line: 1, tokens: Vec::new(), braces: Vec::new() };
    let steps = Steps::default();
    while reader.at < source.len() {
        steps.tick();
        reader.next();
    }
    reader.tokens
}

fn is_space(byte: u8) -> bool {
    byte.is_ascii_whitespace() || byte == 0x0b
}
fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

impl<'a> Reader<'a> {
    fn peek(&self, ahead: usize) -> u8 {
        self.bytes.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn add(&mut self, kind: Kind, value: &'a str, line: u32, start: usize, joined: bool) {
        let joined = joined || !self.braces.is_empty();
        self.tokens.push(Token { kind, value, line, from: start as u32, to: self.at as u32, joined });
    }

    fn count_lines(&mut self, text: &str) {
        self.line += text.bytes().filter(|b| *b == b'\n').count() as u32;
    }

    /// Reads a [[long]] or [==[long]==] block, if there is one here.
    fn long(&mut self) -> Option<&'a str> {
        let rest = &self.bytes[self.at..];
        let equals = rest.get(1..)?.iter().take_while(|b| **b == b'=').count();
        if rest[0] != b'[' || rest.get(equals + 1) != Some(&b'[') {
            return None;
        }
        let first = self.at + equals + 2;
        let close = format!("]{}]", "=".repeat(equals));
        let last = self.source[first..].find(&close).map(|n| first + n);
        let text = &self.source[first..last.unwrap_or(self.source.len())];
        self.at = last.map_or(self.source.len(), |last| last + close.len());
        self.count_lines(text);
        Some(text)
    }

    /// Skips to the first of `ends`, or to the end of the source.
    fn skip_text(&mut self, ends: [u8; 2]) {
        while self.at < self.bytes.len() && !ends.contains(&self.bytes[self.at]) {
            self.at += if self.bytes[self.at] == b'\\' { 2 } else { 1 };
        }
        // An escaped character may be longer than one byte.
        self.at = self.at.min(self.bytes.len());
        while !self.source.is_char_boundary(self.at) {
            self.at += 1;
        }
    }

    /// Reads the text part of an interpolated string, up to its end or the next piece of code.
    fn interpolated(&mut self) {
        let first = self.at;
        self.skip_text(*b"`{");
        let text = &self.source[first..self.at];
        if !text.is_empty() {
            self.add(Kind::Text, text, self.line, first, true);
        }
        self.count_lines(text);
        if self.peek(0) == b'{' {
            self.braces.push(0);
        }
        self.at = (self.at + 1).min(self.bytes.len());
    }

    fn digits(&self, from: usize, is_digit: fn(u8) -> bool) -> usize {
        from + self.bytes[from.min(self.bytes.len())..].iter().take_while(|b| is_digit(**b) || **b == b'_').count()
    }

    fn number_end(&self) -> usize {
        if self.peek(0) == b'0' && matches!(self.peek(1), b'x' | b'X' | b'b' | b'B') {
            let end = self.digits(self.at + 2, |b| b.is_ascii_hexdigit());
            if end > self.at + 2 {
                return end;
            }
        }
        let decimal = |b: u8| b.is_ascii_digit();
        let whole = self.digits(self.at, decimal);
        let at = |i: usize| self.bytes.get(i).copied().unwrap_or(0);
        let part = if at(whole) == b'.' { self.digits(whole + 1, decimal) } else { whole };
        if matches!(at(part), b'e' | b'E') {
            let sign = part + 1 + usize::from(matches!(at(part + 1), b'+' | b'-'));
            let end = sign + self.bytes[sign.min(self.bytes.len())..].iter().take_while(|b| b.is_ascii_digit()).count();
            if end > sign {
                return end;
            }
        }
        // "1..2" joins two numbers, so only take a dot that a digit follows.
        if part > whole + 1 {
            part
        } else {
            whole
        }
    }

    fn next(&mut self) {
        let (byte, first, line) = (self.bytes[self.at], self.at, self.line);
        match byte {
            b'\n' => {
                self.line += 1;
                self.at += 1;
            }
            _ if is_space(byte) => self.at += 1,
            b'-' if self.peek(1) == b'-' => {
                self.at += 2;
                if self.at < self.bytes.len() && self.long().is_none() {
                    self.at = self.source[self.at..].find('\n').map_or(self.source.len(), |n| self.at + n);
                }
            }
            b'"' | b'\'' => {
                self.at += 1;
                self.skip_text([byte, b'\n']);
                let text = &self.source[first + 1..self.at];
                self.count_lines(text);
                if self.peek(0) == byte {
                    self.at += 1;
                }
                self.add(Kind::Text, text, line, first, false);
            }
            b'`' => {
                self.at += 1;
                self.interpolated();
            }
            b'}' if self.braces.last() == Some(&0) => {
                self.braces.pop();
                self.at += 1;
                self.interpolated();
            }
            _ if is_word(byte) && !byte.is_ascii_digit() => {
                self.at += self.bytes[first..].iter().take_while(|b| is_word(**b)).count();
                self.add(Kind::Name, &self.source[first..self.at], line, first, false);
            }
            _ if byte.is_ascii_digit() || byte == b'.' && self.peek(1).is_ascii_digit() => {
                self.at = self.number_end();
                self.add(Kind::Number, &self.source[first..self.at], line, first, false);
            }
            _ => {
                if let Some(text) = self.long() {
                    self.add(Kind::Text, text, line, first, false);
                    return;
                }
                let rest = &self.source[first..];
                let length = SYMBOLS.iter().find(|s| rest.starts_with(**s)).map(|s| s.len());
                let length = length.unwrap_or_else(|| rest.chars().next().map_or(1, char::len_utf8));
                let symbol = &rest[..length];
                if let Some(open) = self.braces.last_mut() {
                    match symbol {
                        "{" => *open += 1,
                        "}" => *open = open.saturating_sub(1),
                        _ => {}
                    }
                }
                self.at += length;
                self.add(Kind::Symbol, symbol, line, first, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_code() {
        for (source, wanted) in [
            (
                "a.b = \"hi\"\nc(1.5)",
                "Name:a@1 Symbol:.@1 Name:b@1 Symbol:=@1 Text:hi@1 Name:c@2 Symbol:(@2 Number:1.5@2 Symbol:)@2",
            ),
            ("a -- b\n--[[ c\n d ]] e --[==[ ]] ]==] f", "Name:a@1 Name:e@3 Name:f@3"),
            ("[[x\ny]] \"a\\\"b\" z", "Text:x\ny@1 Text:a\\\"b@2 Name:z@2"),
            ("`hi {name}!` b", "Text:hi @1 Name:name@1 Text:!@1 Name:b@1"),
            // Unfinished strings and comments.
            ("x = \"abc\ny", "Name:x@1 Symbol:=@1 Text:abc@1 Name:y@2"),
            ("x = 'abc", "Name:x@1 Symbol:=@1 Text:abc@1"),
            ("a --[[ never closed", "Name:a@1"),
            ("`a {b", "Text:a @1 Name:b@1"),
        ] {
            let show = |token: &Token| format!("{:?}:{}@{}", token.kind, token.value, token.line);
            assert_eq!(tokenize(source).iter().map(show).collect::<Vec<_>>().join(" "), wanted);
        }
    }
}
