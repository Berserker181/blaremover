//! Lua's string patterns: a backtracking matcher over byte positions.

const MAX_CAPTURES: usize = 32;
const MAX_DEPTH: u32 = 200;

/// Why a match could not be carried out.
pub(super) enum Failure {
    /// The pattern is malformed.
    Pattern(String),
    /// The step budget ran out.
    Budget,
}

type Matched<T> = Result<T, Failure>;

#[derive(Clone, Copy, PartialEq)]
enum Length {
    Open,
    Position,
    Closed(usize),
}

/// What a capture holds.
pub(super) enum Capture<'a> {
    Text(&'a [u8]),
    Position(usize),
}

pub(super) struct Matcher<'a> {
    source: &'a [u8],
    pattern: &'a [u8],
    captures: Vec<(usize, Length)>,
    depth: u32,
    /// How many more steps the matcher may take.
    pub budget: u64,
}

fn failure<T>(message: impl Into<String>) -> Matched<T> {
    Err(Failure::Pattern(message.into()))
}

/// Whether a pattern can only match its own text.
pub(super) fn is_plain(pattern: &[u8]) -> bool {
    !pattern.iter().any(|b| b"^$*+?.([%-".contains(b))
}

pub(super) fn find_plain(source: &[u8], needle: &[u8]) -> Option<usize> {
    let Some((first, rest)) = needle.split_first() else { return Some(0) };
    let mut start = 0;
    while let Some(offset) = source[start..].iter().position(|b| b == first) {
        let at = start + offset;
        if source[at + 1..].starts_with(rest) {
            return Some(at);
        }
        start = at + 1;
    }
    None
}

/// Checks a pattern without running it.
pub(crate) fn validate(pattern: &[u8]) -> Result<(), String> {
    let pattern = pattern.strip_prefix(b"^").unwrap_or(pattern);
    let matcher = Matcher::new(b"", pattern, 0);
    let mut open = Vec::new();
    let mut captures = 0;
    let mut p = 0;
    let class_end = |p| match matcher.class_end(p) {
        Ok(end) => Ok(end),
        Err(Failure::Pattern(message)) => Err(message),
        Err(Failure::Budget) => Err("pattern too complex".into()),
    };
    while p < pattern.len() {
        match (matcher.p(p), matcher.p(p + 1)) {
            (b'(', next) => {
                captures += 1;
                if next == b')' {
                    p += 1;
                } else {
                    open.push(p);
                }
                p += 1;
            }
            (b')', _) => {
                open.pop().ok_or("invalid pattern capture")?;
                p += 1;
            }
            (b'%', b'b') if p + 3 >= pattern.len() => return Err("missing arguments to '%b'".into()),
            (b'%', b'b') => p += 4,
            (b'%', b'f') if matcher.p(p + 2) != b'[' => return Err("missing '[' after '%f' in pattern".into()),
            (b'%', b'f') => p = class_end(p + 2)?,
            (b'%', digit @ b'0'..=b'9') => {
                if digit == b'0' || usize::from(digit - b'0') > captures {
                    return Err(format!("invalid capture index %{}", char::from(digit)));
                }
                p += 2;
            }
            _ => p = class_end(p)?,
        }
    }
    if open.is_empty() {
        Ok(())
    } else {
        Err("unfinished capture".into())
    }
}

impl<'a> Matcher<'a> {
    /// `pattern` must not include the leading `^`.
    pub fn new(source: &'a [u8], pattern: &'a [u8], budget: u64) -> Self {
        Self { source, pattern, captures: Vec::new(), depth: 0, budget }
    }

    /// Matches at exactly `start`. Returns the end of the match.
    pub fn match_at(&mut self, start: usize) -> Matched<Option<usize>> {
        self.captures.clear();
        self.depth = 0;
        self.run(start, 0)
    }

    pub fn capture_count(&self) -> usize {
        self.captures.len()
    }

    /// The capture at `index`. A pattern without captures has one: the match.
    pub fn capture(&self, index: usize, start: usize, end: usize) -> Matched<Capture<'a>> {
        match self.captures.get(index) {
            None if index == 0 => Ok(Capture::Text(&self.source[start..end])),
            None => failure("invalid capture index"),
            Some((_, Length::Open)) => failure("unfinished capture"),
            Some((at, Length::Position)) => Ok(Capture::Position(at + 1)),
            Some((at, Length::Closed(length))) => Ok(Capture::Text(&self.source[*at..at + length])),
        }
    }

    /// The text of the match itself.
    pub fn whole(&self, start: usize, end: usize) -> Capture<'a> {
        Capture::Text(&self.source[start..end])
    }

    /// The pattern byte at a position, or zero past the end.
    fn p(&self, at: usize) -> u8 {
        self.pattern.get(at).copied().unwrap_or(0)
    }

    fn spend(&mut self) -> Matched<()> {
        self.budget = self.budget.checked_sub(1).ok_or(Failure::Budget)?;
        Ok(())
    }

    fn run(&mut self, s: usize, p: usize) -> Matched<Option<usize>> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return failure("pattern too complex");
        }
        let result = self.steps(s, p);
        self.depth -= 1;
        result
    }

    fn steps(&mut self, mut s: usize, mut p: usize) -> Matched<Option<usize>> {
        while p < self.pattern.len() {
            self.spend()?;
            match (self.p(p), self.p(p + 1)) {
                (b'(', b')') => return self.open(s, p + 2, Length::Position),
                (b'(', _) => return self.open(s, p + 1, Length::Open),
                (b')', _) => return self.close(s, p + 1),
                (b'$', _) if p + 1 == self.pattern.len() => return Ok((s == self.source.len()).then_some(s)),
                (b'%', b'b') => match self.balanced(s, p + 2)? {
                    Some(end) => (s, p) = (end, p + 4),
                    None => return Ok(None),
                },
                (b'%', b'f') => {
                    p += 2;
                    if self.p(p) != b'[' {
                        return failure("missing '[' after '%f' in pattern");
                    }
                    let end = self.class_end(p)?;
                    let previous = if s == 0 { 0 } else { self.source[s - 1] };
                    let next = self.source.get(s).copied().unwrap_or(0);
                    if self.in_set(previous, p, end - 1) || !self.in_set(next, p, end - 1) {
                        return Ok(None);
                    }
                    p = end;
                }
                (b'%', digit @ b'0'..=b'9') => {
                    let Some(text) = self.earlier_capture(digit)?.filter(|text| self.source[s..].starts_with(text))
                    else {
                        return Ok(None);
                    };
                    (s, p) = (s + text.len(), p + 2);
                }
                _ => {
                    let end = self.class_end(p)?;
                    let matches = self.single(s, p, end);
                    match (self.p(end), matches) {
                        (b'?', true) => {
                            if let Some(found) = self.run(s + 1, end + 1)? {
                                return Ok(Some(found));
                            }
                            p = end + 1;
                        }
                        (b'+', true) => return self.longest(s + 1, p, end),
                        (b'*', true) => return self.longest(s, p, end),
                        (b'-', true) => return self.shortest(s, p, end),
                        (b'*' | b'?' | b'-', false) => p = end + 1,
                        (_, false) => return Ok(None),
                        (_, true) => (s, p) = (s + 1, end),
                    }
                }
            }
        }
        Ok(Some(s))
    }

    /// The position after the class that starts at `p`.
    fn class_end(&self, p: usize) -> Matched<usize> {
        match self.p(p) {
            b'%' if p + 1 >= self.pattern.len() => failure("malformed pattern (ends with '%')"),
            b'%' => Ok(p + 2),
            b'[' => {
                let mut at = if self.p(p + 1) == b'^' { p + 2 } else { p + 1 };
                // The first byte is part of the set even if it is a `]`.
                loop {
                    if at >= self.pattern.len() {
                        return failure("malformed pattern (missing ']')");
                    }
                    at += if self.p(at) == b'%' && at + 1 < self.pattern.len() { 2 } else { 1 };
                    if self.p(at) == b']' {
                        return Ok(at + 1);
                    }
                }
            }
            _ => Ok(p + 1),
        }
    }

    /// Whether the byte at `s` matches the class from `p` to `end`.
    fn single(&self, s: usize, p: usize, end: usize) -> bool {
        let Some(byte) = self.source.get(s).copied() else { return false };
        match self.p(p) {
            b'.' => true,
            b'%' => in_class(byte, self.p(p + 1)),
            b'[' => self.in_set(byte, p, end - 1),
            literal => literal == byte,
        }
    }

    /// Whether a byte is in the set between the `[` at `p` and the `]` at `end`.
    fn in_set(&self, byte: u8, p: usize, end: usize) -> bool {
        let negated = self.p(p + 1) == b'^';
        let mut at = if negated { p + 2 } else { p + 1 };
        while at < end {
            let found = if self.p(at) == b'%' {
                at += 1;
                in_class(byte, self.p(at))
            } else if self.p(at + 1) == b'-' && at + 2 < end {
                at += 2;
                (self.p(at - 2)..=self.p(at)).contains(&byte)
            } else {
                self.p(at) == byte
            };
            if found {
                return !negated;
            }
            at += 1;
        }
        negated
    }

    fn longest(&mut self, s: usize, p: usize, end: usize) -> Matched<Option<usize>> {
        let mut count = 0;
        while self.single(s + count, p, end) {
            count += 1;
        }
        self.budget = self.budget.saturating_sub(count as u64 / 8);
        for count in (0..=count).rev() {
            if let Some(found) = self.run(s + count, end + 1)? {
                return Ok(Some(found));
            }
            self.spend()?;
        }
        Ok(None)
    }

    fn shortest(&mut self, mut s: usize, p: usize, end: usize) -> Matched<Option<usize>> {
        loop {
            if let Some(found) = self.run(s, end + 1)? {
                return Ok(Some(found));
            }
            if !self.single(s, p, end) {
                return Ok(None);
            }
            self.spend()?;
            s += 1;
        }
    }

    fn balanced(&self, s: usize, p: usize) -> Matched<Option<usize>> {
        if p + 1 >= self.pattern.len() {
            return failure("malformed pattern (missing arguments to '%b')");
        }
        let (open, close) = (self.p(p), self.p(p + 1));
        if self.source.get(s) != Some(&open) {
            return Ok(None);
        }
        let mut depth = 1;
        for (offset, byte) in self.source[s + 1..].iter().enumerate() {
            if *byte == close {
                depth -= 1;
                if depth == 0 {
                    return Ok(Some(s + offset + 2));
                }
            } else if *byte == open {
                depth += 1;
            }
        }
        Ok(None)
    }

    fn open(&mut self, s: usize, p: usize, length: Length) -> Matched<Option<usize>> {
        if self.captures.len() >= MAX_CAPTURES {
            return failure("too many captures");
        }
        self.captures.push((s, length));
        let result = self.run(s, p)?;
        if result.is_none() {
            self.captures.pop();
        }
        Ok(result)
    }

    fn close(&mut self, s: usize, p: usize) -> Matched<Option<usize>> {
        let Some(index) = self.captures.iter().rposition(|(_, length)| *length == Length::Open) else {
            return failure("invalid pattern capture");
        };
        self.captures[index].1 = Length::Closed(s - self.captures[index].0);
        let result = self.run(s, p)?;
        if result.is_none() {
            self.captures[index].1 = Length::Open;
        }
        Ok(result)
    }

    /// The text of the capture that `%1` to `%9` refer back to.
    fn earlier_capture(&self, digit: u8) -> Matched<Option<&'a [u8]>> {
        let number = usize::from(digit - b'0');
        match number.checked_sub(1).and_then(|index| self.captures.get(index)) {
            Some((at, Length::Closed(length))) => Ok(Some(&self.source[*at..at + length])),
            // A place in the text has no length, so nothing is equal to it.
            Some((_, Length::Position)) => Ok(None),
            _ => failure(format!("invalid capture index %{number}")),
        }
    }
}

fn in_class(byte: u8, class: u8) -> bool {
    let found = match class.to_ascii_lowercase() {
        b'a' => byte.is_ascii_alphabetic(),
        b'c' => byte.is_ascii_control(),
        b'd' => byte.is_ascii_digit(),
        b'g' => byte.is_ascii_graphic(),
        b'l' => byte.is_ascii_lowercase(),
        b'p' => byte.is_ascii_punctuation(),
        b's' => byte.is_ascii_whitespace() || byte == 0x0b,
        b'u' => byte.is_ascii_uppercase(),
        b'w' => byte.is_ascii_alphanumeric(),
        b'x' => byte.is_ascii_hexdigit(),
        b'z' => byte == 0,
        _ => return class == byte,
    };
    found == class.is_ascii_lowercase()
}
