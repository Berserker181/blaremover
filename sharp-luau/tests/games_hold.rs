//! Whether what modules are said to give is true. Random games are looked at first, and then really run in the
//! interpreter, in a random order and with other scripts coming in between: every value that turns up has to be one of
//! those that were said to be possible there.
//!
//! `ROUNDS=100000 SEED=7 cargo test --release --test games_hold` tries more of them.

#[path = "support/hold.rs"]
mod hold;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use hold::{is_in, Output, Random};
use sharp_luau::ast::{Expr, ExprKind};
use sharp_luau::game::{imports, Script};
use sharp_luau::parser::parse;
use sharp_luau::possible::Value;
use sharp_luau::value::Value as Luau;
use sharp_luau::vm::{Limits, Vm};

/// The game around the scripts. While one of them waits for something, any other one can run.
const OTHERS: &str = r#"
local modules, waiting, kept, loaded, seed = {}, {}, {}, {}, 1
local function random(n)
	seed = (seed * 16807) % 2147483647
	return seed % n
end
local names = { "a", "b", "c", "f", 1 }
local function any()
	local which = random(8)
	if which == 0 then return nil end
	if which == 1 then return random(2) == 0 end
	if which == 2 then return "a" end
	if which == 3 then return { a = 7, b = "z" } end
	if which == 4 and #kept > 0 then return kept[random(#kept) + 1] end
	return random(5) - 1
end
local function mess()
	for _, one in kept do
		if random(3) == 0 and type(one) == "table" and not table.isfrozen(one) then one[names[random(5) + 1]] = any() end
		if random(3) == 0 and type(one) == "function" then pcall(one, any(), any()) end
	end
	if random(2) == 0 and #waiting > 0 then
		local script = table.remove(waiting, random(#waiting) + 1)
		pcall(script)
	end
end
local depth = 0
local function wait()
	if depth < 3 then depth += 1 mess() depth -= 1 end
end
local function hold(value, level)
	if (type(value) == "table" or type(value) == "function") and level < 5 then
		table.insert(kept, value)
		if type(value) == "table" then for _, inner in value do hold(inner, level + 1) end end
	end
end
function unknown(...)
	for _, one in { ... } do hold(one, 0) end
	wait()
	return any()
end
function pick(which) return "M" .. which end
function maybe() wait() return random(3) ~= 0 end
function require(name)
	if loaded[name] == nil then
		assert(modules[name], "no such module")
		local module = modules[name]
		loaded[name] = module()
	end
	return loaded[name]
end
function check(place, value)
	local text = type(value) == "number" and string.format("%.17g", value) or type(value) == "string" and value or tostring(value)
	print(place, type(value), text)
end
-- What a script sees of the game. Children are the names of the modules.
script = { Parent = {} }
game = { ReplicatedStorage = script.Parent }
function add(name, run, is_module)
	if is_module then
		local text = "M" .. name
		modules[text] = run
		script.Parent[text] = text
	else
		table.insert(waiting, run)
	end
end
function start(first)
	seed = first
	while #waiting > 0 do pcall(table.remove(waiting, random(#waiting) + 1)) end
end
"#;

struct Writer<'p> {
    random: Random,
    text: String,
    /// Variables with a module or something of one.
    modules: Vec<String>,
    /// Variables with anything.
    names: Vec<String>,
    count: usize,
    /// Goes on from one script to the next one.
    places: &'p mut usize,
    depth: usize,
    /// How many modules there are that this script can require.
    known: usize,
    /// Some scripts require modules without saying which.
    has_loader: bool,
}

const FIELDS: [&str; 12] = [".a", ".b", ".c", ".a", ".b", ".c.a", "[1]", ".b.a", ".c.b", ".c.a.a", ".c.c.a", ".b.b"];

impl Writer<'_> {
    fn line(&mut self, text: &str) {
        let _ = writeln!(self.text, "{}{text}", "\t".repeat(self.depth));
    }
    fn new_name(&mut self) -> String {
        self.count += 1;
        format!("v{}", self.count)
    }
    fn pick(&mut self, all: &[String], or: &str) -> String {
        if all.is_empty() {
            or.into()
        } else {
            all[self.random.below(all.len())].clone()
        }
    }
    fn module(&mut self) -> String {
        let all = self.modules.clone();
        self.pick(&all, "{}")
    }
    fn name(&mut self) -> String {
        let all = self.names.clone();
        self.pick(&all, "1")
    }
    fn field(&mut self) -> String {
        let (module, field) = (self.module(), self.random.one(&FIELDS));
        if module == "{}" {
            "nil".into()
        } else {
            format!("{module}{field}")
        }
    }

    fn value(&mut self, depth: usize) -> String {
        match self.random.below(if depth == 0 { 10 } else { 18 }) {
            0..=2 => self.random.one(&["1", "2", "0.5", "10", "-3"]).into(),
            3 => self.random.one(&["'a'", "'b'", "true", "nil", "false"]).into(),
            4..=6 => self.field(),
            7 | 8 => self.name(),
            9 => self.module(),
            10 | 11 => {
                format!("({} {} {})", self.value(depth - 1), self.random.one(&["+", "*", "-"]), self.value(depth - 1))
            }
            12 => format!(
                "({} {} {})",
                self.value(depth - 1),
                self.random.one(&["and", "or", "=="]),
                self.value(depth - 1)
            ),
            13 => format!("{{ a = {}, b = {} }}", self.value(depth - 1), self.value(0)),
            14 => format!("{{ {}, c = {} }}", self.value(0), self.value(depth - 1)),
            15 | 16 => self.call(depth),
            _ => "unknown()".into(),
        }
    }

    fn call(&mut self, depth: usize) -> String {
        let module = self.module();
        if module == "{}" {
            return "nil".into();
        }
        let (one, two) = (self.value(depth.saturating_sub(1)), self.value(0));
        format!("{module}{}({one}, {two})", self.random.one(&[".f", ".f", ".g", ".c.f", ".b"]))
    }

    fn check(&mut self) {
        *self.places += 1;
        let place = *self.places;
        let value = match self.random.below(5) {
            0..=2 => self.field(),
            3 => self.call(1),
            _ => self.name(),
        };
        // Without this, the first mistake ends the script.
        let text = if self.random.below(4) > 0 {
            format!("pcall(function() check({place}, {value}) end)")
        } else {
            format!("check({place}, {value})")
        };
        self.line(&text);
    }

    fn function(&mut self, head: &str) {
        self.line(&format!("{head}(x, y)"));
        self.depth += 1;
        let names = std::mem::replace(&mut self.names, vec!["x".into(), "y".into(), "x".into()]);
        for _ in 0..self.random.below(3) {
            match self.random.below(4) {
                0 => {
                    let text = format!("if {} then return {} end", self.value(1), self.value(1));
                    self.line(&text);
                }
                1 => {
                    let (name, value) = (self.new_name(), self.value(1));
                    self.line(&format!("local {name} = {value}"));
                    self.names.push(name);
                }
                2 if self.random.below(4) == 0 => self.write(),
                _ => self.line("for i = 1, 3 do if type(x) == 'number' then x += i end end"),
            }
        }
        let text = format!("return {}", self.value(2));
        self.line(&text);
        self.names = names;
        self.depth -= 1;
        self.line("end");
    }

    /// Something changes in a module, in one of many ways.
    fn write(&mut self) {
        let (module, value) = (self.module(), self.value(1));
        if module == "{}" {
            return;
        }
        let text = match self.random.below(12) {
            0..=2 => format!("{module}{} = {value}", self.random.one(&FIELDS)),
            3 => format!("{module}[{}] = {value}", self.value(0)),
            4 => format!("unknown({module})"),
            5 => format!("unknown({module}{})", self.random.one(&FIELDS)),
            6 => format!("for k, v in {module} do {module}[k] = {value} end"),
            7 => format!("for _, one in {module} do if type(one) == 'table' then one.a = {value} end end"),
            8 => format!("local all = {{ {module} }} all[1].a = {value}"),
            9 => format!("rawset({module}, 'a', {value})"),
            10 => format!("table.insert({module}, {value})"),
            _ => format!("local _ = (function(m) m.b = {value} end)({module})"),
        };
        self.line(&text);
    }

    fn require(&mut self) {
        if self.known == 0 {
            return;
        }
        let which = self.random.below(self.known);
        let name = self.new_name();
        let from = match self.random.below(9) {
            0..=3 => format!("game.ReplicatedStorage.M{which}"),
            4..=6 => format!("script.Parent.M{which}"),
            7 => format!("(unknown() and script.Parent or script.Parent).M{which}"),
            _ if self.has_loader => format!("script.Parent[pick({which})]"),
            _ if self.random.below(2) == 0 => format!("script.Parent['M' .. {which}]"),
            _ => format!("unknown().M{which}"),
        };
        self.line(&format!("local {name} = require({from})"));
        if self.random.below(3) == 0 {
            let inner = self.new_name();
            let field = self.random.one(&[".c", ".a", ""]);
            self.line(&format!("local {inner} = {name}{field}"));
            self.modules.push(inner);
        }
        self.modules.push(name);
    }

    fn statement(&mut self) {
        match self.random.below(16) {
            0..=2 => {
                let (name, value) = (self.new_name(), self.value(2));
                self.line(&format!("local {name} = {value}"));
                self.names.push(name);
            }
            3 if self.random.below(3) == 0 => self.write(),
            4 | 5 => {
                let cond = if self.random.below(2) == 0 { self.field() } else { self.value(1) };
                self.line(&format!("if {cond} then"));
                self.block();
                if self.random.below(2) == 0 {
                    self.line("else");
                    self.block();
                }
                self.line("end");
            }
            6 => {
                let head = format!("local function l{}", self.new_name());
                self.function(&head);
            }
            7 => {
                self.line("task(function()");
                self.block();
                self.line("end)");
            }
            8 => {
                self.line("while maybe() do");
                self.block();
                self.line("end");
            }
            _ => self.check(),
        }
    }

    fn block(&mut self) {
        self.depth += 1;
        let (names, modules) = (self.names.len(), self.modules.len());
        for _ in 0..1 + self.random.below(2) {
            if self.depth < 4 {
                self.statement()
            } else {
                self.check()
            }
            self.check();
        }
        self.names.truncate(names);
        self.modules.truncate(modules);
        self.depth -= 1;
    }

    /// A module: a table with fields and functions, mostly.
    fn whole_module(&mut self) {
        for _ in 0..self.random.below(3) {
            self.require();
        }
        for _ in 0..self.random.below(3) {
            let (name, value) = (self.new_name(), self.value(1));
            self.line(&format!("local {name} = {value}"));
            self.names.push(name);
        }
        if self.random.below(10) == 0 {
            let value = self.value(2);
            return self.line(&format!("return {value}"));
        }
        if self.random.below(8) == 0 {
            let module = self.module();
            return self.line(&format!("return {module}"));
        }
        let (a, b, c) = (self.value(1), self.value(1), self.value(0));
        let table = match self.random.below(4) {
            0 | 1 => format!("{{ a = {a}, b = {b}, c = {{ a = {c}, b = 2 }} }}"),
            2 => format!("{{ a = {a}, b = {b}, c = {} }}", self.module()),
            _ => format!("{{ a = {a}, b = {}, c = {{ a = {}, b = {b} }} }}", self.module(), self.module()),
        };
        self.line(&format!("local M = {table}"));
        self.modules.push("M".into());
        for _ in 0..self.random.below(4) {
            match self.random.below(5) {
                0 | 1 => self.function("function M.f"),
                2 => self.function("function M.g"),
                3 => {
                    let text = format!("M{} = {}", self.random.one(&FIELDS), self.value(1));
                    self.line(&text);
                }
                _ => {
                    self.line("function M:set(x)");
                    self.line("\tself.b = x");
                    self.line("end");
                }
            }
        }
        if self.random.below(4) == 0 {
            self.statement();
        }
        let end = self.random.one(&["return table.freeze(M)", "return M", "return M", "return M"]);
        self.line(end);
    }

    fn whole_script(&mut self) {
        for _ in 0..1 + self.random.below(3) {
            self.require();
        }
        for _ in 0..6 {
            self.statement();
            self.check();
        }
    }
}

/// The names and texts of the scripts. The modules come first.
type Texts = Vec<(String, String)>;

fn write(seed: u64) -> Texts {
    let mut places = 0;
    let mut texts = Texts::new();
    let mut random = Random((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let modules = 1 + random.below(4);
    for at in 0..modules + 1 + random.below(3) {
        let mut writer = Writer {
            random: Random(((seed + 1) * 64 + at as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
            text: String::new(),
            modules: Vec::new(),
            names: Vec::new(),
            count: 0,
            places: &mut places,
            depth: 0,
            known: at.min(modules),
            has_loader: seed.is_multiple_of(3),
        };
        if at < modules {
            writer.whole_module();
            texts.push((format!("ReplicatedStorage.M{at}"), writer.text));
        } else {
            writer.whole_script();
            texts.push((format!("ReplicatedStorage.S{at}"), writer.text));
        }
    }
    // This one never runs. It only says which fields "unknown" changes.
    let writer = "local t = {} t.a = 1 t.b = 1 t.c = 1 t.f = 1 t[1] = 1";
    texts.push(("ServerStorage.Writer".into(), writer.into()));
    texts
}

fn run(texts: &Texts, seed: u32) -> String {
    let limits = Limits { steps: 60_000, memory: 16 << 20, ..Limits::default() };
    let mut vm = Vm::with_limits(limits);
    let output = Output::default();
    vm.set_output(output.clone());
    let others = vm.load(OTHERS.as_bytes(), "others").expect("the others");
    vm.call(others, &[]).expect("the others run");
    let task = vm.load(b"function task(run) maybe() pcall(run) end", "task").expect("it is right");
    vm.call(task, &[]).expect("it runs");
    let add = vm.load(b"add(...)", "add").expect("it is right");
    for (at, (path, text)) in texts.iter().enumerate().filter(|(_, (path, _))| path != "ServerStorage.Writer") {
        let script = vm.load(text.as_bytes(), path).unwrap_or_else(|errors| panic!("{text}\n{errors:?}"));
        let is_module = path.starts_with("ReplicatedStorage.M");
        vm.call(add, &[Luau::Number(at as f64), script, Luau::Bool(is_module)]).expect("it is added");
    }
    let start = vm.load(b"start(...)", "start").expect("it is right");
    // Some never end.
    let _ = vm.call(start, &[Luau::Number(seed.into())]);
    vm.flush();
    let bytes = output.0.borrow().clone();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// How many values turned up, and at how many of these places something was known because of modules.
fn try_one(texts: &Texts, seed: u64) -> Result<(usize, usize), String> {
    let scripts: Vec<Script> = texts
        .iter()
        .map(|(path, source)| Script { name: path.rsplit('.').next(), path: Some(path), source, ..Script::default() })
        .collect();
    let trees: Vec<_> = imports(&scripts)
        .into_iter()
        .zip(&scripts)
        .map(|(imports, script)| {
            let parsed = parse(script.source.as_bytes());
            parsed.flow_in_game(imports);
            (parsed, parse(script.source.as_bytes()))
        })
        .collect();
    let mut asked: BTreeMap<usize, (usize, &Expr)> = BTreeMap::new();
    for (script, (parsed, _)) in trees.iter().enumerate() {
        parsed.ast.main.body.each_expr(&mut |expr| {
            let ExprKind::Call(call) = &expr.kind else { return };
            if let (ExprKind::Global(name), Some(ExprKind::Number(place))) =
                (&call.func.kind, call.args.first().map(|arg| &arg.kind))
            {
                if &**name == "check" {
                    asked.insert(*place as usize, (script, &call.args[1]));
                }
            }
        });
    }
    let (mut count, mut known) = (0, 0);
    for run_seed in [1, 7919, 104_729] {
        for line in run(texts, run_seed + seed as u32).lines() {
            let mut parts = line.splitn(3, ['\t', ' ']);
            let (Some(place), Some(kind), Some(text)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let Ok(place) = place.parse::<usize>() else { continue };
            let (script, expr) = asked[&place];
            let (flow, alone) = (trees[script].0.flow(), trees[script].1.flow());
            let value = flow.value(expr).unwrap_or(&Value::ALL);
            count += 1;
            known += usize::from(value != alone.value(expr).unwrap_or(&Value::ALL));
            let fails =
                flow.failures().iter().any(|(span, _)| expr.span.start <= span.start && span.end <= expr.span.end);
            if fails && matches!(expr.kind, ExprKind::Call(_)) {
                return Err(format!("check({place}) was reached, but the call in it should always fail"));
            }
            if !(flow.paths.is_reached(expr.span.start) && is_in(kind, text, value)) {
                return Err(format!(
                    "at check({place}) there was {kind} {text}, but it should be {}",
                    value.describe()
                ));
            }
        }
    }
    Ok((count, known))
}

/// The same mistake in a smaller game.
fn shorten(mut texts: Texts, seed: u64) -> Texts {
    for size in [8, 4, 3, 2, 1, 3, 2, 1] {
        for script in 0..texts.len() - 1 {
            let mut at = 0;
            while at < texts[script].1.lines().count() {
                let lines = texts[script].1.lines().enumerate().filter(|(line, _)| !(at..at + size).contains(line));
                let shorter: String = lines.map(|(_, line)| format!("{line}\n")).collect();
                let mut fewer = texts.clone();
                fewer[script].1 = shorter;
                if parse(fewer[script].1.as_bytes()).errors.is_empty() && try_one(&fewer, seed).is_err() {
                    texts = fewer;
                } else {
                    at += 1;
                }
            }
        }
    }
    texts
}

#[test]
fn whatever_modules_are_said_to_give_holds() {
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (rounds, seed) = (number("ROUNDS", 1_000), number("SEED", 1));
    let (mut count, mut known) = (0, 0);
    for seed in seed..seed + rounds {
        let texts = write(seed);
        for (_, text) in &texts {
            let errors = parse(text.as_bytes()).errors;
            assert!(errors.is_empty(), "{text}\n{errors:?}");
        }
        let (more, more_known) = try_one(&texts, seed).unwrap_or_else(|_| {
            let short = shorten(texts, seed);
            let error = try_one(&short, seed).expect_err("it is still wrong");
            let shown: String = short.iter().map(|(path, text)| format!("--- {path}\n{text}")).collect();
            panic!("SEED={seed}: {error}\n{shown}")
        });
        (count, known) = (count + more, known + more_known);
    }
    println!("{count} values in {rounds} games, something was known about {known} of them because of modules");
    assert!(known * 40 > count, "only {known} of {count} values came from modules, so this test proves too little");
}
