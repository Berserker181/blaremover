//! Whether what is said about values is true. Random scripts are looked at first, and then really run in the interpreter:
//! every value that turns up at a place has to be one of those that were said to be possible there, and a place where
//! no run comes to must not be run.
//!
//! `ROUNDS=100000 SEED=7 cargo test --release --test values_hold` tries more of them.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write;
use std::rc::Rc;

use sharp_luau::ast::{Expr, ExprKind};
use sharp_luau::parser::parse;
use sharp_luau::possible::*;
use sharp_luau::room::Counts;
use sharp_luau::vm::{Limits, Vm};

/// What the scripts can call and what nobody can know: "unknown" gives any value, and changes tables that it got before.
const OTHERS: &str = r#"
local seed, kept = ..., {}
local function random(n)
	seed = (seed * 16807) % 2147483647
	return seed % n
end
local function any()
	local which = random(9)
	if which == 0 then return nil end
	if which == 1 then return random(2) == 0 end
	if which == 2 then return "a" end
	if which == 3 then return { a = 7, b = "z" } end
	if which == 4 then return 0 / 0 end
	if which == 5 and #kept > 0 then return kept[random(#kept) + 1] end
	return random(5) - 1
end
local names = { "a", "b", 1, 2 }
local function mess()
	for _, one in kept do
		if random(3) == 0 then one[names[random(4) + 1]] = any() end
	end
end
function unknown() mess() return any(), any() end
function maybe() mess() return random(3) ~= 0 end
function keep(one, two)
	for _, value in { one or 1, two or 1 } do
		if type(value) == "table" then
			table.insert(kept, value)
			-- Whoever has a table also has the tables in it.
			for _, inner in value do
				if type(inner) == "table" then table.insert(kept, inner) end
			end
		end
	end
	mess()
	return one
end
function check(place, value)
	local text = type(value) == "number" and string.format("%.17g", value) or type(value) == "string" and value or tostring(value)
	print(place, type(value), text)
end
"#;

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % limit as u64) as usize
    }
    fn one<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
}

/// Writes a script.
struct Writer {
    random: Random,
    text: String,
    names: Vec<String>,
    functions: Vec<String>,
    count: usize,
    places: usize,
    depth: usize,
    loops: usize,
    /// How many variables the function has that is written now.
    room: usize,
    has_tables: bool,
    /// The interpreter should be able to work out some functions of this script, and what Luau's library gives.
    has_help: bool,
    /// How many of the last variables the function has that is written now, if it is one of these.
    own: Option<usize>,
}

impl Writer {
    fn name(&mut self) -> String {
        if self.names.is_empty() {
            return "(nil)".into();
        }
        if let Some(own) = self.own.map(|before| self.names.len() - before).filter(|own| *own > 0) {
            // Mostly, but sometimes it uses something from outside.
            if self.random.below(12) > 0 {
                return self.names[self.names.len() - 1 - self.random.below(own)].clone();
            }
        }
        let at = self.names.len() - 1 - self.random.below(self.names.len()).min(self.random.below(self.names.len()));
        self.names[at].clone()
    }

    fn value(&mut self, depth: usize) -> String {
        let simple = depth == 0;
        if self.has_help && self.random.below(4) == 0 {
            return self.library(depth);
        }
        if self.own.is_some() {
            return self.plain(depth);
        }
        // Half of the scripts mostly hand tables around.
        if self.has_tables && self.random.below(3) > 0 {
            return match self.random.below(if simple { 5 } else { 9 }) {
                0..=3 => self.name(),
                4 => format!("{}{}", self.name(), self.random.one(&["[1]", ".a", ".b"])),
                5 | 6 => format!("{{ a = {} }}", self.value(depth - 1)),
                7 => format!("({} or {})", self.name(), self.name()),
                _ => format!("(if maybe() then {} else {})", self.name(), self.name()),
            };
        }
        match self.random.below(if simple { 12 } else { 34 }) {
            0..=2 => self.random.one(&["0", "1", "2", "3", "-1", "0.5", "10", "1e300", "-0"]).into(),
            3 => self.random.one(&["'a'", "'b'", "'1'", "'x'", "''"]).into(),
            4 => self.random.one(&["nil", "true", "false", "math.huge", "nil"]).into(),
            5..=8 => self.name(),
            9 | 10 => format!("{}{}", self.name(), self.random.one(&["[1]", ".a", ".b"])),
            11 => format!("{}[{}]", self.name(), self.random.one(&["1", "2", "'a'"])),
            12 | 13 => "unknown()".into(),
            14 | 15 => format!("{{ a = {}, b = {} }}", self.value(depth - 1), self.value(depth - 1)),
            16 => format!("{{ {}, {} }}", self.value(depth - 1), self.value(depth - 1)),
            17 => self.random.one(&["{}", "{ a = 1 }", "{ unknown() }", "{ a = { b = 2 } }"]).into(),
            18..=21 => {
                let op = self.random.one(&["+", "-", "*", "/", "//", "%", "+", "-", "^"]);
                format!("({} {op} {})", self.value(depth - 1), self.value(depth - 1))
            }
            22 | 23 => self.condition(depth - 1),
            24 | 25 => {
                let op = self.random.one(&["and", "or"]);
                format!("({} {op} {})", self.value(depth - 1), self.value(depth - 1))
            }
            26 => format!("(if {} then {} else {})", self.condition(0), self.value(depth - 1), self.value(depth - 1)),
            27 => format!("({} .. {})", self.value(depth - 1), self.value(0)),
            28 => format!("tostring({})", self.value(depth - 1)),
            29 => format!("`<{{{}}}{{{}}}`", self.value(0), self.value(0)),
            30 => format!("(- {})", self.value(0)),
            31 => format!("{}[{}]", self.name(), self.value(depth - 1)),
            _ => match self.functions.len() {
                0 => "keep(1)".into(),
                many => {
                    let name = self.functions[self.random.below(many)].clone();
                    format!("{name}({}, {})", self.value(depth - 1), self.value(0))
                }
            },
        }
    }

    /// Something that only depends on what is written there.
    fn plain(&mut self, depth: usize) -> String {
        match self.random.below(if depth == 0 { 9 } else { 20 }) {
            0..=2 => self.random.one(&["0", "1", "2", "3", "-1", "0.5", "10"]).into(),
            3 => self.random.one(&["'a'", "'b'", "'1'", "nil", "true"]).into(),
            4..=7 => self.name(),
            8 => format!("{}{}", self.name(), self.random.one(&["[1]", ".a", ".b"])),
            9..=12 => {
                let op = self.random.one(&["+", "-", "*", "/", "%", "+", "..", "^"]);
                format!("({} {op} {})", self.plain(depth - 1), self.plain(depth - 1))
            }
            13 => format!("{{ a = {}, b = {} }}", self.plain(depth - 1), self.plain(depth - 1)),
            14 => format!("{{ {}, {} }}", self.plain(depth - 1), self.plain(depth - 1)),
            15 | 16 => {
                format!("({} {} {})", self.plain(depth - 1), self.random.one(&["and", "or"]), self.plain(depth - 1))
            }
            17 => format!("({} == {})", self.plain(depth - 1), self.plain(depth - 1)),
            _ => match self.functions.len() {
                0 => "1".into(),
                many => {
                    let name = self.functions[self.random.below(many)].clone();
                    format!("{name}({}, {})", self.plain(depth - 1), self.plain(0))
                }
            },
        }
    }

    /// What Luau's library gives for something.
    fn library(&mut self, depth: usize) -> String {
        let depth = depth.saturating_sub(1);
        let (one, two) = (self.plain(depth), self.plain(0));
        match self.random.below(22) {
            0 | 1 => format!("tonumber({one})"),
            2 => format!("tostring({one})"),
            3 => format!("type({one})"),
            4 => format!("math.{}({one})", self.random.one(&["floor", "ceil", "abs", "sqrt", "round", "sign"])),
            5 => format!("math.{}({one}, {two})", self.random.one(&["max", "min", "fmod"])),
            6 => format!("string.rep('ab', {two})"),
            7 => format!("string.sub('hello', {one}, {two})"),
            8 => format!("('Word'):{}()", self.random.one(&["upper", "lower", "reverse", "len"])),
            9 => format!("string.format('%d %s', {one}, {two})"),
            10 => "#'four'".into(),
            11 => format!("#{one}"),
            12 => format!("select(2, {one}, {two})"),
            13 => format!("table.concat({{ {one}, {two} }}, ',')"),
            14 => format!("table.find({{ 1, 2, 'a' }}, {two})"),
            15 => format!("table.pack({one}, {two})"),
            16 => format!("table.clone({one})"),
            17 => format!("table.create(3, {one})"),
            18 => "table.create(2)".into(),
            19 => format!("('a b'):split({two})"),
            20 => "string.split('a,b', ',')".into(),
            _ => format!("(string.gsub('banana', 'a', {two}))"),
        }
    }

    /// A function that only works with what it gets, for the most part.
    fn pure_function(&mut self) {
        let name = format!("p{}", self.count);
        self.count += 1;
        let (one, two) = (self.new_name(), self.new_name());
        self.line(&format!("local function {name}({one}, {two})"));
        self.own = Some(self.names.len());
        self.names.extend([one, two]);
        self.functions.push(name);
        self.depth += 1;
        for _ in 0..self.random.below(4) {
            match self.random.below(6) {
                0 | 1 => {
                    let (name, value) = (self.new_name(), self.value(1));
                    self.line(&format!("local {name} = {value}"));
                    self.names.push(name);
                }
                2 => {
                    let text = format!("if {} then return {} end", self.plain(1), self.value(1));
                    self.line(&text);
                }
                3 => {
                    let text = format!("{} = {}", self.name(), self.value(1));
                    self.assign(&text);
                }
                4 => {
                    let (name, other) = (self.name(), self.name());
                    let text = format!("for i = 1, 3 do if type({name}) == 'number' then {name} += i end end\n\tif type({other}) == 'table' then {other}.a = 3 end");
                    self.assign(&text);
                }
                _ => {
                    let (name, value) = (self.new_name(), self.plain(1));
                    self.line(&format!("local {name} = {{}}\n\tfor i = 1, 3 do table.insert({name}, {value}) end"));
                    self.names.push(name);
                }
            }
        }
        let text = format!("return {}, {}", self.value(2), self.value(1));
        self.line(&text);
        self.depth -= 1;
        self.names.truncate(self.own.take().unwrap_or(0));
        self.line("end");
    }

    fn condition(&mut self, depth: usize) -> String {
        if self.own.is_some() {
            return self.plain(depth);
        }
        match self.random.below(12) {
            0..=3 => {
                let op = self.random.one(&["<", "<=", ">", ">=", "==", "~="]);
                format!("({} {op} {})", self.name(), self.value(0))
            }
            4 => format!("(type({}) == '{}')", self.name(), self.random.one(&["number", "string", "table", "nil"])),
            5 => format!("({} ~= nil)", self.name()),
            6 => self.name(),
            7 => format!("(not {})", self.value(depth)),
            8 => format!("({} {} {})", self.condition(0), self.random.one(&["and", "or"]), self.condition(0)),
            9 => format!("({}.{} == {})", self.name(), self.random.one(&["a", "b"]), self.value(0)),
            10 => format!("table.find({{ 1, 'a', 2 }}, {})", self.name()),
            _ => "maybe()".into(),
        }
    }

    fn line(&mut self, text: &str) {
        let _ = writeln!(self.text, "{}{text}", "\t".repeat(self.depth));
    }

    /// Asks what a variable or a field is here.
    fn check(&mut self) {
        let name = self.name();
        if name == "(nil)" {
            return;
        }
        self.places += 1;
        let place = self.places;
        if self.has_help && self.random.below(4) == 0 {
            let value = self.value(1);
            return self.line(&format!("check({place}, {value})"));
        }
        match self.random.below(3) {
            0 => {
                let field = self.random.one(if self.has_help { &["[1]", ".a", "[2]"] } else { &[".a", ".b"] });
                self.line(&format!("if type({name}) == 'table' then check({place}, {name}{field}) end"));
            }
            _ => self.line(&format!("check({place}, {name})")),
        }
    }

    fn new_name(&mut self) -> String {
        self.count += 1;
        format!("v{}", self.count)
    }

    fn block(&mut self, size: usize) {
        self.depth += 1;
        let (names, functions) = (self.names.len(), self.functions.len());
        for _ in 0..size {
            self.statement();
            self.check();
        }
        self.names.truncate(names);
        self.functions.truncate(functions);
        self.depth -= 1;
    }

    fn statement(&mut self) {
        if self.has_help && self.random.below(5) == 0 {
            if self.functions.is_empty() || self.random.below(3) == 0 {
                return self.pure_function();
            }
            if self.room > 1 {
                self.room -= 2;
                let function = self.functions[self.random.below(self.functions.len())].clone();
                let (one, two) = (self.new_name(), self.new_name());
                let text = format!("local {one}, {two} = {function}({}, {})", self.plain(1), self.plain(0));
                self.line(&text);
                return self.names.extend([one, two]);
            }
        }
        if self.has_help && self.random.below(6) == 0 {
            let (name, other) = (self.name(), self.value(1));
            let text = match self.random.below(4) {
                0 | 1 => format!("if type({name}) == 'table' then table.insert({name}, {other}) end"),
                2 => format!("if type({name}) == 'table' then table.clear({name}) end"),
                _ => format!("if type({name}) == 'table' then {name}[1] = {other} end"),
            };
            return self.assign(&text);
        }
        let mut choice = self.random.below(if self.depth > 4 { 14 } else { 30 });
        if self.has_tables && self.random.below(3) == 0 {
            choice = 6 + self.random.below(5);
        }
        match choice {
            0..=4 if self.room > 0 => {
                self.room -= 1;
                let (name, value) = (self.new_name(), self.value(2));
                self.line(&format!("local {name} = {value}"));
                self.names.push(name);
            }
            5 if self.room > 1 => {
                self.room -= 2;
                let (one, two, value) = (self.new_name(), self.new_name(), self.value(2));
                self.line(&format!("local {one}, {two} = {value}"));
                self.names.extend([one, two]);
            }
            6..=8 => {
                let text = format!("{} = {}", self.name(), self.value(2));
                self.assign(&text);
            }
            9 | 10 => {
                let (name, field) = (self.name(), self.random.one(&["a", "b", "b.a"]));
                let text = format!("if type({name}) == 'table' then {name}.{field} = {} end", self.value(2));
                self.assign(&text);
            }
            11 => {
                let name = self.name();
                let text = format!("if type({name}) == 'table' then {name}[{}] = {} end", self.value(1), self.value(1));
                self.assign(&text);
            }
            12 => {
                let (name, op) = (self.name(), self.random.one(&["+=", "-=", "*="]));
                let text = format!("if type({name}) == 'number' then {name} {op} {} end", self.value(0));
                self.assign(&text);
            }
            13 => {
                let text = format!("{}, {} = {}, {}", self.name(), self.name(), self.value(1), self.value(1));
                self.assign(&text);
            }
            14..=17 => {
                let cond = self.condition(1);
                self.line(&format!("if {cond} then"));
                let size = 1 + self.random.below(3);
                self.block(size);
                if self.random.below(2) == 0 {
                    self.line("else");
                    self.block(size);
                }
                self.line("end");
            }
            18 | 19 => {
                let cond = if self.random.below(2) == 0 { "maybe()".into() } else { self.condition(1) };
                self.line(&format!("while {cond} do"));
                self.in_loop();
                self.line("end");
            }
            20 => {
                self.line("repeat");
                self.in_loop();
                self.line("until maybe()");
            }
            21 | 22 => {
                let name = self.new_name();
                let range = match self.random.below(3) {
                    0 => "1, 3".into(),
                    1 => "3, 1, -1".into(),
                    _ => format!("1, {}", self.value(0)),
                };
                self.line(&format!("for {name} = {range} do"));
                self.names.push(name);
                self.in_loop();
                self.names.pop();
                self.line("end");
            }
            23 => {
                let (key, name, list) = (self.new_name(), self.new_name(), self.name());
                let list = if self.random.below(2) == 0 { format!("pairs({list})") } else { list };
                self.line(&format!("for {key}, {name} in {list} do"));
                self.names.extend([key, name]);
                self.in_loop();
                self.names.truncate(self.names.len() - 2);
                self.line("end");
            }
            24 | 25 => {
                let name = format!("f{}", self.count);
                self.count += 1;
                let (one, two) = (self.new_name(), self.new_name());
                self.line(&format!("local function {name}({one}, {two})"));
                // The function can use what is around it, and call itself.
                self.functions.push(name);
                self.names.extend([one, two]);
                let (loops, room) = (std::mem::take(&mut self.loops), std::mem::replace(&mut self.room, 20));
                let size = 1 + self.random.below(3);
                self.depth += 1;
                self.line("if maybe() then return end");
                self.depth -= 1;
                self.block(size);
                self.depth += 1;
                match self.random.below(4) {
                    0 => {}
                    1 => {
                        let text = format!("return {}, {}", self.value(1), self.value(1));
                        self.line(&text);
                    }
                    2 => self.line("local made = { a = 1 }\n\treturn made"),
                    _ => {
                        let text = format!("return {}", self.value(2));
                        self.line(&text);
                    }
                }
                self.depth -= 1;
                self.names.truncate(self.names.len() - 2);
                (self.loops, self.room) = (loops, room);
                self.line("end");
            }
            26 => {
                let text = format!("keep({}, {})", self.name(), self.name());
                self.line(&text);
            }
            27 if !self.functions.is_empty() => {
                let at = self.random.below(self.functions.len());
                let name = self.functions[at].clone();
                let text = format!("{name}({}, {})", self.value(1), self.value(1));
                self.line(&text);
            }
            28 if self.loops > 0 => self.line("if maybe() then break end"),
            29 if self.loops > 0 => self.line("if maybe() then continue end"),
            _ => self.line("unknown()"),
        }
    }

    fn assign(&mut self, text: &str) {
        if !text.contains("nil =") && !text.contains("nil,") || !self.names.is_empty() {
            self.line(text);
        }
    }

    fn in_loop(&mut self) {
        self.loops += 1;
        let size = 1 + self.random.below(3);
        self.block(size);
        self.loops -= 1;
    }
}

fn script(seed: u64, has_help: bool) -> String {
    let random = Random((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut writer = Writer {
        random,
        text: String::new(),
        names: Vec::new(),
        functions: Vec::new(),
        count: 0,
        places: 0,
        depth: 0,
        loops: 0,
        room: 60,
        has_tables: seed.is_multiple_of(2),
        has_help,
        own: None,
    };
    for name in ["v0", "w0"] {
        let value = writer.value(1);
        writer.line(&format!("local {name} = {value}"));
        writer.names.push(name.into());
    }
    for _ in 0..12 {
        writer.statement();
        writer.check();
    }
    writer.text
}

#[derive(Clone, Default)]
struct Output(Rc<RefCell<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The lines that a run prints: place, type and value.
fn run(source: &str, seed: u32) -> String {
    let limits = Limits { steps: 40_000, memory: 16 << 20, ..Limits::default() };
    let mut vm = Vm::with_limits(limits);
    let output = Output::default();
    vm.set_output(output.clone());
    let others = vm.load(OTHERS.as_bytes(), "others").expect("the others");
    vm.call(others, &[sharp_luau::value::Value::Number(seed.into())]).expect("the others run");
    let script = vm.load(source.as_bytes(), "script").unwrap_or_else(|errors| panic!("{source}\n{errors:?}"));
    // Most of them end with an error at some point. What came before that counts.
    let _ = vm.call(script, &[]);
    vm.flush();
    let bytes = output.0.borrow().clone();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn is_in(kind: &str, text: &str, value: &Value) -> bool {
    let bit = match (kind, text) {
        ("nil", _) => NILS,
        ("boolean", "true") => TRUE,
        ("boolean", _) => FALSE,
        ("number", _) => NUMBER,
        ("string", _) => TEXT,
        ("table", _) => TABLE,
        ("function", _) => FUNCTION,
        _ => OTHER,
    };
    if !value.can(bit) {
        return false;
    }
    match &value.what {
        What::Numbers(range) if bit == NUMBER => {
            let number: f64 = text.parse().unwrap_or(f64::NAN);
            if number.is_nan() {
                range.nan
            } else {
                range.lo.total_cmp(&number).is_le() && number.total_cmp(&range.hi).is_le()
            }
        }
        What::Texts(texts) if bit == TEXT => texts.iter().any(|one| &**one == text.as_bytes()),
        _ => true,
    }
}

/// How many values turned up, and at how many of these places something was known.
fn try_one(source: &str, seed: u64) -> Result<(usize, usize, Counts), String> {
    let parsed = parse(source.as_bytes());
    if !parsed.errors.is_empty() {
        return Ok((0, 0, Counts::default()));
    }
    let flow = parsed.flow();
    let mut asked: BTreeMap<usize, &Expr> = BTreeMap::new();
    parsed.ast.main.body.each_expr(&mut |expr| {
        let ExprKind::Call(call) = &expr.kind else { return };
        if let (ExprKind::Global(name), Some(ExprKind::Number(place))) =
            (&call.func.kind, call.args.first().map(|arg| &arg.kind))
        {
            if &**name == "check" {
                asked.insert(*place as usize, &call.args[1]);
            }
        }
    });
    // A call that always fails gives nothing that could be checked.
    let fails = |expr: &Expr| {
        flow.failures().iter().any(|(span, _)| expr.span.start <= span.start && span.end <= expr.span.end)
    };
    let (mut count, mut known) = (0, 0);
    for run_seed in [1, 7919] {
        for line in run(source, run_seed + seed as u32).lines() {
            let mut parts = line.splitn(3, ['\t', ' ']);
            let (Some(place), Some(kind), Some(text)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let Ok(place) = place.parse::<usize>() else { continue };
            let expr = asked[&place];
            let value = flow.value(expr).unwrap_or(&Value::ALL);
            let is_right = flow.paths.is_reached(expr.span.start) && is_in(kind, text, value);
            count += 1;
            known += usize::from(!value.is_any());
            if fails(expr) && matches!(expr.kind, ExprKind::Call(_)) {
                return Err(format!("check({place}) was reached, but the call in it should always fail"));
            }
            if !is_right {
                let is_reached = flow.paths.is_reached(expr.span.start);
                let said = if is_reached { value.describe() } else { "a place where no run comes to".into() };
                return Err(format!("at check({place}) there was {kind} {text}, but it should be {said}"));
            }
        }
    }
    Ok((count, known, flow.counts()))
}

/// The same mistake in a shorter script: leaves out lines as long as it is still there.
fn shorten(mut source: String, seed: u64) -> String {
    for size in [16, 8, 4, 3, 2, 1, 4, 3, 2, 1] {
        let mut at = 0;
        while at < source.lines().count() {
            let lines = source.lines().enumerate().filter(|(line, _)| !(at..at + size).contains(line));
            let shorter: String = lines.map(|(_, line)| format!("{line}\n")).collect();
            if parse(shorter.as_bytes()).errors.is_empty() && try_one(&shorter, seed).is_err() {
                source = shorter;
            } else {
                at += 1;
            }
        }
    }
    source
}

#[test]
fn whatever_is_said_about_a_value_holds() {
    values_hold(false);
}

/// The same for scripts in which the interpreter can work out much.
#[test]
fn whatever_the_interpreter_works_out_holds() {
    values_hold(true);
}

fn values_hold(has_help: bool) {
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (rounds, seed) = (number("ROUNDS", 1_500), number("SEED", 1));
    let (mut count, mut known, mut counts) = (0, 0, Counts::default());
    for seed in seed..seed + rounds {
        let source = script(seed, has_help);
        let errors = parse(source.as_bytes()).errors;
        assert!(errors.is_empty(), "{source}\n{errors:?}");
        let (more, more_known, done) = try_one(&source, seed).unwrap_or_else(|_| {
            let short = shorten(source, seed);
            panic!("SEED={seed}: {}\n{short}", try_one(&short, seed).expect_err("it is still wrong"))
        });
        (count, known) = (count + more, known + more_known);
        counts.add(&done);
    }
    println!("{count} values in {rounds} scripts, something was known about {known} of them. {counts:?}");
    if has_help {
        let enough = 2 * rounds;
        assert!(counts.known > enough && counts.failed > enough / 10, "the interpreter did too little: {counts:?}");
    }
    assert!(known * 4 > count, "only {known} of {count} values were known, so this test proves too little");
}
