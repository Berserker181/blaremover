//! Finds code that someone may have hidden on purpose, such as a back door in a free model.

use super::checker::{Checking, Problem};
use super::facts::{self, At, OWN};
use super::parse::{Parsed, Range};
use super::timings::{self, Part};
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

/// Is the bracket at `open` the start of a call's arguments?
fn is_called(p: &Parsed, open: At) -> bool {
    p.is_name(open - 1) && !super::parse::not_operand(p.code(open - 1)) || matches!(p.code(open - 1), ")" | "]")
}

/// "script", or another name for it.
fn is_script(p: &Parsed, index: At) -> bool {
    let is_alias = || p.assigned.get(p.code(index)).is_some_and(|value| p.single(*value) == "script");
    p.code(index) == "script" || p.is_name(index) && is_alias()
}

/// Is a function such as "loadstring" just mentioned here, and neither used nor given another name?
fn is_only_named(p: &Parsed, index: At) -> bool {
    let (name, previous, next) = (p.code(index), p.code(index - 1), p.code(index + 1));
    if next == "(" {
        return previous == "function";
    } else if matches!(previous, "." | ":") {
        // sandbox.loadstring = nil, but not getfenv().loadstring
        return p.is_name(index - 2) && next == "=";
    } else if matches!(previous, "local" | "if" | "elseif" | "not" | "==" | "~=")
        || matches!(next, "=" | ":" | "then" | "==" | "~=")
    {
        return true;
    }
    let open = p.outer_open(index);
    if p.code(open) == "(" && open > 0 {
        let asked = p.code(open - 1);
        let is_parameter = asked == "function" || p.code(p.chain_start(open - 1) - 1) == "function";
        return is_parameter || matches!(asked, "type" | "typeof" | "print" | "tostring" | "assert");
    }
    // "local loadstring, print = loadstring, print" keeps the names.
    let mut first = index;
    while p.code(first - 1) == "," && p.is_name(first - 2) {
        first -= 2;
    }
    let mut last = index;
    while p.code(last + 1) == "," && p.is_name(last + 2) {
        last += 2;
    }
    if p.code(first - 1) == "=" {
        let mut at = first - 2;
        while p.is_name(at) {
            if p.code(at) == name {
                return true;
            }
            if p.code(at - 1) != "," {
                return false;
            }
            at -= 2;
        }
        return false;
    }
    first != index && p.code(first - 1) == "local" || last != index && p.code(last + 1) == "="
}

/// Functions that can run or load other code.
fn is_powerful(name: &str) -> bool {
    matches!(name, "require" | "loadstring" | "getfenv" | "setfenv")
}

/// Is a name looked up in the list of all names, in a way that doesn't show which one it is?
fn looks_up(p: &Parsed, after: At) -> bool {
    match p.code(after) {
        "." => is_powerful(p.code(after + 1)),
        "[" => p.code(p.end_of(after) + 1) != "=",
        _ => false,
    }
}

/// "getfenv()[a .. b]" picks a function without showing its name. "getfenv().print" hides nothing.
fn reads_hidden_names(p: &Parsed, index: At) -> bool {
    if p.code(index + 1) != "(" {
        return true;
    }
    let (open, close) = (index + 1, p.end_of(index + 1));
    if matches!(p.code(close + 1), "." | "[") {
        // "getfenv(test).expect = expect" gives another function a name, and "getfenv().x = nil" takes one away.
        let is_here = close == open + 1 || p.kind(open + 1) == Some(Kind::Number);
        let sets_name = p.code(close + 1) == "." && p.code(close + 3) == "=" && p.code(close + 4) != "nil";
        return sets_name && is_here || looks_up(p, close + 1) || p.code(close + 1) == "[";
    }
    if p.code(open - 2) == "=" && p.is_name(open - 3) {
        let name = p.code(open - 3);
        if p.code(open - 4) == "." || name == "__index" {
            return false;
        }
        return (close + 1..=p.size()).any(|at| {
            if p.code(at) != name || p.is_part(at) || !p.is_name(at) {
                return false;
            }
            let is_given = matches!(p.code(at - 1), "(" | ",") && matches!(p.code(at + 1), ")" | ",");
            looks_up(p, at + 1) || is_given && !keeps_names(p, at)
        });
    }
    matches!(p.code(index - 1), "(" | ",") && !keeps_names(p, index)
}

/// Is what is at `index` given to a function that only runs code with these names?
fn keeps_names(p: &Parsed, index: At) -> bool {
    let mut open = p.outer_open(index);
    if p.code(open) == "{" {
        return true;
    }
    while p.code(open) == "(" && !matches!(p.code(open - 1), "setfenv" | "setmetatable") {
        open = p.outer_open(open);
    }
    p.code(open) == "("
}

/// "setfenv(1, names)" changes what the names in this very script mean.
fn hides_names(p: &Parsed, index: At) -> bool {
    p.code(index + 1) != "(" || p.kind(index + 2) == Some(Kind::Number)
}

/// Which lists of numbers a script turns into text with "string.char".
struct Decoded<'a> {
    names: Set<&'a str>,
    any: bool,
}

impl<'a> Decoded<'a> {
    fn find(p: &Parsed<'a>) -> Self {
        let mut all = Self { names: Set::default(), any: false };
        for index in 1..=p.size() {
            if p.code(index) != "char" || !p.is_part(index) {
                continue;
            }
            all.any = true;
            all.take(p, index + 1, p.end_of(index + 1));
            // decode(codes), where decode uses string.char
            for number in p.around(index) {
                let Some(name) = p.functions[number].name else { continue };
                for call in (1..=p.size()).filter(|at| p.code(*at) == name && p.code(at + 1) == "(") {
                    all.take(p, call + 1, p.end_of(call + 1));
                }
            }
        }
        // for _, code in codes do local letter = code - 3 ...
        for _ in 0..3 {
            for name in all.names.iter().copied().collect::<Vec<_>>() {
                all.names.extend(p.loop_table.get(name));
                all.names.extend(p.picked_from.get(name));
                if let Some(value) = p.assigned.get(name).filter(|value| p.code(value.first) != "{") {
                    all.take(p, value.first, value.last);
                }
            }
        }
        all
    }
    fn take(&mut self, p: &Parsed<'a>, first: At, last: At) {
        self.names.extend((first..=last).filter(|at| p.is_name(*at)).map(|at| p.code(at)));
    }
    /// Is this about the list with the number at `index`?
    fn has(&self, p: &Parsed, index: At) -> bool {
        let mut open = p.outer_open(index);
        while p.code(p.outer_open(open)) == "{" {
            open = p.outer_open(open);
        }
        let name = p.code(open - 2);
        let is_named = p.code(open) == "{" && p.code(open - 1) == "=" && p.is_name(open - 2);
        self.any && (!is_named || self.names.contains(name))
    }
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
                || name == "Value" && self.game.is_some_and(|game| game.is_asset_number(p.code(last - 2)));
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
        let _timer = timings::part(Part::Hidden);
        let p = self.p;
        let names = Names::find(p);
        // Roblox's own way to run a script in parallel is to copy it into Actors.
        let runs_parallel =
            p.mentions.contains("GetActor") || (1..=p.size()).any(|index| p.text(index) == Some("Actor"));
        let mut lookalikes: Set<&str> = Set::default();
        let (mut run, mut run_start) = (0, 0);
        // Where a list of codes starts.
        let mut codes: Vec<At> = Vec::new();
        let (mut line_start, mut functions_on_line) = (1, 0);
        for index in 1..=p.size() {
            let token = *p.token(index).expect("the index is in range");
            let before = p.token(index - 1);
            let mut found = Vec::new();
            if token.kind == Kind::Name {
                self.check_name(index, &names, runs_parallel, &mut found);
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
                    run_start = index;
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
        if !codes.is_empty() {
            let decoded = Decoded::find(p);
            for index in codes.into_iter().filter(|index| decoded.has(p, *index)) {
                self.report(Problem::new("scrambled-code", p.line(index)));
            }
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
        } else if name == "loadstring" && !is_only_named(p, index)
            || name == "getfenv" && previous != "." && !is_only_named(p, index) && reads_hidden_names(p, index)
            || name == "setfenv" && previous != "." && !is_only_named(p, index) && hides_names(p, index)
            || matches!(name, "LoadAsset" | "LoadAssetVersion" | "GetObjects" | "LoadAssetAsync")
                && previous == ":"
                && next == "("
        {
            found.push("hidden-code");
        } else if name == "Clone"
            && previous == ":"
            && p.code(index - 3) != "."
            && is_script(p, index - 2)
            && !runs_parallel
        {
            found.push("self-copy");
        } else if matches!(name, "PostAsync" | "RequestAsync") && previous == ":" {
            found.push("sends-data");
        } else if name == "reverse" && next == "(" {
            let is_text = match previous {
                // ("txet"):reverse(), but not text:gsub("(%d%d%d)", "%1,"):reverse()
                ":" => {
                    let open = p.open_of(index - 2).filter(|open| *open == index - 4);
                    p.text(index - 3).is_some() && open.is_some_and(|open| !is_called(p, open))
                }
                "." => p.text(index + 2).is_some() && p.end_of(index + 1) == index + 3,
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
    for byte in source.as_bytes()[..token.start()].iter().rev() {
        gap += match byte {
            b' ' => 1,
            b'\t' => 4,
            _ => break,
        };
    }
    let is_empty = |before: &Token| {
        let between = &source.as_bytes()[before.end()..token.start()];
        between.iter().all(|byte| byte.is_ascii_whitespace() || *byte == 0x0b)
    };
    // The token before may be a long text, so count from its end.
    let is_far = |before: &Token| {
        let lines = source.as_bytes()[before.end()..token.start()].iter().filter(|byte| **byte == b'\n').count();
        lines >= TALL_GAP as usize && is_empty(before)
    };
    gap >= LONG_GAP || before.is_some_and(is_far)
}
