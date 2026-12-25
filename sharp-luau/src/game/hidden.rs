//! Finds code that someone may have hidden on purpose, such as a back door in a free model.

use super::checker::{Checking, Problem};
use super::facts::{self, At, OWN};
use super::parse::{Parsed, Range};
use super::token::{Kind, Token};
use super::util::{self, add, Set};

const MANY_CODES: usize = 40;
const LONG_GAP: usize = 120;
const TALL_GAP: u32 = 80;
const LONG_TEXT: usize = 800;
const BIG_NUMBER: f64 = 1000.0;

/// Names that hold an asset number, a list of them, or "require" itself.
struct Names<'a> {
    numbers: Set<&'a str>,
    lists: Set<&'a str>,
    requires: Set<&'a str>,
}

fn is_number_value(p: &Parsed, range: Range) -> bool {
    let mut found = false;
    for index in range.first..=range.last {
        let (kind, value) = (p.kind(index), p.value(index));
        if kind == Some(Kind::Number) {
            found = found || util::number(value).unwrap_or(0.0) >= BIG_NUMBER;
        } else if matches!(value, "tonumber" | "GetAttribute") {
            return true;
        } else if !matches!(value, "script" | "." | ":") && kind != Some(Kind::Symbol) {
            return false;
        }
    }
    found
}

impl<'a> Names<'a> {
    fn find(p: &Parsed<'a>) -> Self {
        let requires = std::iter::once("require").collect();
        let mut all = Self { numbers: Set::default(), lists: Set::default(), requires };
        for index in 1..=p.size() {
            if p.code(index) != "=" || !p.is_name(index - 1) {
                continue;
            }
            let name = p.code(index - 1);
            let Some(range) = p.first_value(index + 1, p.size()) else { continue };
            if p.single(range) == "require" {
                all.requires.insert(name);
            } else if p.code(range.first) == "{" {
                let inside = Range { first: range.first + 1, last: range.last - 1 };
                if inside.last >= inside.first && is_number_value(p, inside) {
                    all.lists.insert(name);
                }
            } else if is_number_value(p, range) {
                all.numbers.insert(name);
            }
        }
        all
    }
}

fn count(text: &str, is_match: fn(u8) -> bool) -> usize {
    let (bytes, mut at, mut count) = (text.as_bytes(), 0, 0);
    while at + 1 < bytes.len() {
        if bytes[at] == b'\\' && is_match(bytes[at + 1]) {
            count += 1;
            at += 1;
        }
        at += 1;
    }
    count
}

/// Is this text most likely code that was turned into something nobody can read?
fn is_scrambled(text: &str) -> bool {
    if text.len() < MANY_CODES * 2 {
        return false;
    }
    let codes = count(text, |byte| byte.is_ascii_digit()) + count(text, |byte| byte == b'x');
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"+/=_-\\".contains(&byte);
    codes >= MANY_CODES || text.len() >= LONG_TEXT && text.bytes().all(is_plain)
}

/// Tools that scramble code use names like IlIlIIl or _0x3fa2.
fn is_lookalike(name: &str) -> bool {
    name.len() >= 6
        && (name.bytes().all(|byte| b"Il1".contains(&byte))
            || name.strip_prefix("_0x").is_some_and(|rest| rest.bytes().all(|byte| byte.is_ascii_hexdigit())))
}

impl<'a> Checking<'_, 'a> {
    /// Is this what "require" would need to load something from outside the game?
    fn is_asset_number(&self, names: &Names, range: Range) -> bool {
        let (p, Range { mut first, mut last }) = (self.p, range);
        while p.code(first) == "(" && p.end_of(first) == last {
            (first, last) = (first + 1, last - 1);
        }
        let mut index = first;
        while index <= last {
            let value = p.code(index);
            if p.kind(index) == Some(Kind::Number) || matches!(value, "tonumber" | "GetAttribute") {
                return true;
            } else if matches!(value, "(" | "[") {
                index = p.end_of(index);
            }
            index += 1;
        }
        let name = p.code(last);
        if p.is_name(last) {
            return names.numbers.contains(name)
                || name == "Value" && self.game.is_some_and(|game| game.numbers.contains(p.code(last - 2)));
        }
        if let (")", Some(open)) = (name, p.open_of(last)) {
            if open > first && p.is_name(open - 1) {
                // require(join(parts)), where "join" ends with: return tonumber(...)
                let world = self.world();
                let found = world.candidates(&p.call_at(open - 1), OWN);
                let is_number = found.first().is_some_and(|id| world.record(*id).own & facts::NUMBER != 0);
                return found.exact && is_number;
            }
        }
        p.is_name(first) && p.code(first + 1) == "[" && names.lists.contains(p.code(first))
    }

    pub fn check_hidden(&mut self) {
        let p = self.p;
        let names = Names::find(p);
        // Roblox's own way to run a script in parallel is to copy it into Actors.
        let runs_parallel = p.mentions.contains("GetActor");
        let mut lookalikes: Set<&str> = Set::default();
        let (mut run, mut run_start, mut uses_char) = (0, 0, false);
        // Lines where a list of codes starts.
        let mut codes: Vec<u32> = Vec::new();
        let (mut line_start, mut functions_on_line) = (1, 0);
        for index in 1..=p.size() {
            let token = *p.token(index).expect("the index is in range");
            let before = p.token(index - 1);
            let mut found = Vec::new();
            if token.kind == Kind::Name {
                self.check_name(index, &names, runs_parallel, &mut found);
                uses_char = uses_char || token.value == "char" && p.code(index - 1) == ".";
                if is_lookalike(token.value) && lookalikes.insert(token.value) && lookalikes.len() == 6 {
                    found.push("scrambled-code");
                }
            } else if token.kind == Kind::Text && is_scrambled(token.value) {
                found.push("scrambled-code");
            }

            // A long list of numbers from 0 to 255 is often hidden text.
            let number = if token.kind == Kind::Number { util::number(token.value) } else { None };
            if number.is_some_and(|number| number <= 255.0 && number % 1.0 == 0.0) {
                run += 1;
                if run == 1 {
                    run_start = token.line;
                }
            } else if p.code(index) != "," {
                run = 0;
            }
            if run == MANY_CODES {
                add(&mut codes, run_start);
            }

            // A whole program squeezed onto one line.
            if before.is_some_and(|before| before.line != token.line) {
                (line_start, functions_on_line) = (index, 0);
            }
            functions_on_line += u32::from(p.code(index) == "function");
            if index - line_start == 2500 && functions_on_line >= 15 {
                found.push("scrambled-code");
            }

            if is_out_of_sight(p.source, &token, before) {
                found.push("off-screen-code");
            }
            for rule in found {
                self.report(Problem::new(rule, token.line));
            }
        }
        for line in if uses_char { codes } else { Vec::new() } {
            self.report(Problem::new("scrambled-code", line));
        }
    }

    fn check_name(&self, index: At, names: &Names, runs_parallel: bool, found: &mut Vec<&'static str>) {
        let p = self.p;
        let (name, previous, next) = (p.code(index), p.code(index - 1), p.code(index + 1));
        let is_require = names.requires.contains(name);
        if is_require && next == "(" && !matches!(previous, "." | ":" | "function") {
            let range = p.arguments(index + 1).into_iter().next();
            if range.is_some_and(|range| self.is_asset_number(names, range)) {
                found.push("hidden-code");
            }
        } else if is_require && previous == "(" && next == "," {
            // pcall(require, 123)
            if p.first_value(index + 2, p.size()).is_some_and(|range| self.is_asset_number(names, range)) {
                found.push("hidden-code");
            }
        } else if name == "loadstring"
            || matches!(name, "getfenv" | "setfenv") && previous != "."
            || matches!(name, "LoadAsset" | "LoadAssetVersion" | "GetObjects" | "LoadAssetAsync")
                && previous == ":"
                && next == "("
        {
            found.push("hidden-code");
        } else if name == "Clone"
            && previous == ":"
            && p.code(index - 2) == "script"
            && p.code(index - 3) != "."
            && !runs_parallel
        {
            found.push("self-copy");
        } else if matches!(name, "PostAsync" | "RequestAsync") && previous == ":" {
            found.push("sends-data");
        } else if name == "reverse" && next == "(" {
            let is_text = match previous {
                ":" => p.value(index - 2) == ")" && p.text(index - 3).is_some(),
                "." => p.text(index + 2).is_some(),
                _ => false,
            };
            if is_text {
                found.push("scrambled-code");
            }
        } else if name == "char" && previous == "." && next == "(" {
            let inside = index + 2..=p.end_of(index + 1);
            if inside.filter(|at| p.kind(*at) == Some(Kind::Number)).count() >= MANY_CODES {
                found.push("scrambled-code");
            }
        }
    }
}

/// Code pushed a long way to the right or down.
fn is_out_of_sight(source: &str, token: &Token, before: Option<&Token>) -> bool {
    let mut gap = 0;
    for byte in source.as_bytes()[..token.start].iter().rev() {
        gap += match byte {
            b' ' => 1,
            b'\t' => 4,
            _ => break,
        };
    }
    let is_empty = |before: &Token| {
        let between = &source.as_bytes()[before.end..token.start];
        between.iter().all(|byte| byte.is_ascii_whitespace() || *byte == 0x0b)
    };
    gap >= LONG_GAP || before.is_some_and(|before| token.line - before.line >= TALL_GAP && is_empty(before))
}
