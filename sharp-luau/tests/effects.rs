//! What a function can do besides giving back a value. First by hand, and then with random functions that really run: what
//! was said to be impossible must not happen.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::rc::Rc;

use sharp_luau::ast::{Function, StatKind};
use sharp_luau::diag::LineMap;
use sharp_luau::effects::*;
use sharp_luau::parser::{parse, Parsed};
use sharp_luau::vm::{Limits, Vm};

fn read(source: &str) -> Parsed {
    let parsed = parse(source.as_bytes());
    assert!(parsed.errors.is_empty(), "{source}: {:?}", parsed.errors);
    parsed
}

/// The number of the function with this name.
fn number(parsed: &Parsed, name: &str) -> usize {
    let mut found = None;
    let mut look = |func: &Function| {
        if func.name.as_deref() == Some(name) {
            found = Some(func.id);
        }
    };
    parsed.ast.main.body.each_stat(&mut |stat| {
        if let StatKind::LocalFunction { func, .. } | StatKind::Function { func, .. } = &stat.kind {
            look(func);
        }
    });
    found.unwrap_or_else(|| panic!("no function {name}"))
}

fn words(effects: Effects) -> String {
    let all: Vec<&str> = NAMES.iter().filter(|(bit, _)| effects & bit != 0).map(|(_, name)| *name).collect();
    all.join(", ")
}

/// What the function "f" of this script does.
fn does(source: &str, wanted: Effects) {
    let parsed = read(source);
    let found = Doing::new(&parsed).function(number(&parsed, "f"));
    assert_eq!(words(found), words(wanted), "{source}");
}

#[test]
fn a_calculation_can_fail_only_with_the_wrong_values() {
    does("local function f(a, b) local unused = a + b end", FAILS | HIDDEN);
    does("local function f() local a, b = 1, 2 local c = a + b return c * 2 end", 0);
    does("local function f(a) if type(a) == 'number' then return a + 1 end return 0 end", 0);
    does("local function f(a) if type(a) == 'number' or type(a) == 'string' then return a .. '!' end return '' end", 0);
    does("local function f(a) if type(a) == 'string' then return a < 5 end return 0 end", FAILS);
    does("local function f(a) return a == 5 end", 0);
    does("local function f(a) return a.x end", FAILS | HIDDEN);
    does("local function f(a) return `{a}` end", FAILS | HIDDEN);
    does("local function f() local t = { x = 1 } return t.x + 1, #t end", 0);
    does("local function f(n) for i = 1, n do end end", FAILS);
}

#[test]
fn a_change_from_outside_is_seen() {
    does("local n = 0 local function f() n += 1 end", CHANGES_CAPTURED | FAILS | HIDDEN);
    does("local n = 0 local function f() n = 1 end", CHANGES_CAPTURED);
    // Every table that this variable can have is known, and none of them can refuse it.
    does("local t = {} local function f() t.x = 1 end", CHANGES_CAPTURED);
    does("local t = {} other(t) local function f() t.x = 1 end", CHANGES_CAPTURED | FAILS | HIDDEN);
    does("local function f() count = 1 end", CHANGES_GLOBAL);
    does("local function f(t) t.x = 1 end", CHANGES_ARGUMENT | CHANGES_OBJECT | FAILS | HIDDEN);
    does(
        "local function f(t) if type(t) == 'table' then local u = t u.x = 1 end end",
        CHANGES_ARGUMENT | FAILS | HIDDEN,
    );
    does("local function f() local t = {} t.x = 1 t[1] = 2 return t end", 0);
    does("local function f() local t = {} t[0/0] = 1 end", FAILS);
    does(
        "local function f(t) for _, one in { t } do if type(one) == 'table' then one.x = 1 end end end",
        CHANGES_ARGUMENT | FAILS | HIDDEN,
    );
    does("local function f() local t = {} table.insert(t, 1) end", FAILS);
    does("local function f(t) table.insert(t, 1) end", FAILS | CHANGES_ARGUMENT);
    does("local function f() print('hi') end", CHANGES_OBJECT);
    does("local function f() workspace.Part:Destroy() end", EVERYTHING);
}

#[test]
fn what_is_called_counts() {
    does("local n = 0 local function g() n = 1 end local function f() g() end", CHANGES_CAPTURED);
    does(
        "local function g(t) if type(t) == 'table' then t.x = 1 end end local function f() local own = {} g(own) end",
        FAILS | HIDDEN,
    );
    does(
        "local function g(t) if type(t) == 'table' then t.x = 1 end end local function f(t) g(t) end",
        CHANGES_ARGUMENT | FAILS | HIDDEN,
    );
    does(
        "local function g(t) if type(t) == 'table' then t.x = 1 end end local function f() g(all) end",
        CHANGES_GLOBAL | FAILS | HIDDEN,
    );
    does("local function g() task.wait(1) end local function f() g() end", FAILS | PAUSES);
    does("local function f() other() end", EVERYTHING);
    does("local function f(callback) callback() end", EVERYTHING);
    does("local function f() return require(script.M) end", EVERYTHING);
    does("local function g() error('no') end local function f() pcall(g) end", 0);
    does("local function f() return math.floor(2.5), math.max(1, 2) end", 0);
    does("local function f(a) return math.floor(a) end", FAILS | HIDDEN);
    does("function math.floor() end local function f() return math.floor(2.5) end", EVERYTHING);
    // Making a function isn't calling it.
    does("local function f() return function() error('no') end end", 0);
    // Nobody comes there.
    does("local function f() if 1 > 2 then error('no') end end", 0);
}

#[test]
fn functions_in_a_circle_end() {
    does("local g local function f(n) if n then g() end end function g() f(nil) end f(unknown)", FAILS);
    // A thousand of them. Each one calls the one before it, the first one calls the last one and changes something.
    let count = 1000;
    let mut source = String::from("local n = 0\nlocal last\nlocal function f1() n = 1 last() end\n");
    for at in 2..=count {
        // A function can have 200 variables, so the next ones are in a function of their own.
        if at % 150 == 0 {
            source += "(function()\n";
        }
        let name = if at == count { "f".into() } else { format!("f{at}") };
        let _ = writeln!(source, "local function {name}() f{}() end", at - 1);
    }
    source += "function last() f() end\nf()\n";
    source += &"end)()\n".repeat((2..=count).filter(|at| at % 150 == 0).count());
    does(&source, CHANGES_CAPTURED | FAILS);
}

#[test]
fn an_effect_has_its_reasons() {
    let source = "local n = 0\nlocal function change(t)\n\tn = 1\nend\nlocal function g()\n\tchange()\nend\nlocal function f()\n\tg()\nend";
    let parsed = read(source);
    let lines = LineMap::new(source.as_bytes());
    let reasons = Doing::new(&parsed).because(number(&parsed, "f"), CHANGES_CAPTURED);
    let found: Vec<String> = reasons.iter().map(|one| format!("{}: {}", lines.line(one.at), one.says)).collect();
    let calls = "What is called here changes a captured variable";
    assert_eq!(found, [format!("9: {calls}"), format!("6: {calls}"), "3: This changes a captured variable".into()]);
}

#[test]
fn an_expression_can_be_asked_about() {
    let source = "local a = 2\nlocal b = a * 3\nlocal c = b + unknown";
    let parsed = read(source);
    let doing = Doing::new(&parsed);
    let mut found = Vec::new();
    parsed.ast.main.body.each_stat(&mut |stat| {
        if let StatKind::Local { values, .. } = &stat.kind {
            found.push(words(doing.expr(&values[0], 0)));
        }
    });
    assert_eq!(found, ["".to_owned(), "".into(), words(FAILS | HIDDEN)]);
}

/// The same numbers every time.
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
    /// What the functions can use: two parameters, a captured table and variable, a global table, and what they make.
    fn value(&mut self, depth: usize) -> String {
        match self.below(if depth == 0 { 9 } else { 22 }) {
            0 | 1 => self.one(&["1", "2", "'a'", "nil", "true", "0.5"]).into(),
            2..=4 => self.one(&["one", "two", "own", "mine", "outer", "count", "all"]).into(),
            5 => format!("{}.a", self.one(&["one", "own", "mine", "outer", "all"])),
            6 | 7 => self.one(&["own", "mine", "5"]).into(),
            8 => "{}".into(),
            9 => format!("{{ a = {} }}", self.value(depth - 1)),
            10..=13 => {
                let op = self.one(&["+", "-", "*", "/", "%", "..", "<", "==", "and", "or"]);
                format!("({} {op} {})", self.value(depth - 1), self.value(depth - 1))
            }
            14 => format!("(#{})", self.value(0)),
            15 => format!("`{{{}}}`", self.value(0)),
            16 => format!("math.{}({})", self.one(&["floor", "abs", "max"]), self.value(depth - 1)),
            17 => format!("(if {} then {} else {})", self.value(0), self.value(depth - 1), self.value(0)),
            18 => format!("(-{})", self.value(0)),
            19 => format!("{}[{}]", self.one(&["one", "own", "mine", "outer"]), self.value(0)),
            _ => format!("{}({}, {})", self.one(&["g1", "g2", "g3", "tostring", "type"]), self.value(0), self.value(0)),
        }
    }
    fn statement(&mut self, depth: usize) -> String {
        let (value, other) = (self.value(2), self.value(1));
        let name = self.one(&["one", "two", "own", "mine", "outer", "all", "own", "mine"]);
        match self.below(if depth == 0 { 9 } else { 14 }) {
            0 | 1 => format!("{} = {value}", self.one(&["one", "own", "mine", "count", "total", "own", "mine"])),
            2 | 3 => format!("if type({name}) == 'table' then {name}.a = {value} end"),
            4 => format!("if type({name}) == 'table' then {name}[{other}] = {value} end"),
            5 => format!("if type({name}) == 'number' then {name} += {other} end"),
            6 => format!("if type({name}) == 'table' then table.insert({name}, {value}) end"),
            7 => format!("local _ = {value}"),
            8 => format!("{}({value}, {other})", self.one(&["g1", "g2", "g3", "g1", "type"])),
            9 | 10 => format!("if {value} then {} else {} end", self.statement(depth - 1), self.statement(depth - 1)),
            11 => format!("for _, own in {{ {value}, {other} }} do {} end", self.statement(depth - 1)),
            12 => format!("for mine = 1, {} do {} end", self.one(&["2", "3", "two"]), self.statement(depth - 1)),
            _ => format!("pcall(function() {} end)", self.statement(depth - 1)),
        }
    }
}

const FRAME: &str = "
local function show(value, seen)
	if type(value) ~= 'table' then return tostring(value) end
	if seen[value] then return 'again' end
	seen[value] = true
	local parts = {}
	for key, inner in value do table.insert(parts, tostring(type(key) == 'table' and 'table' or key) .. '=' .. show(inner, seen)) end
	table.sort(parts)
	return '{' .. table.concat(parts, ',') .. '}'
end
local function state() return show({ outer, count, wall, total, given[1], given[2] }, {}) end
";

#[derive(Clone, Default)]
struct Output(Rc<RefCell<Vec<u8>>>);

impl std::io::Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn what_is_called_impossible_never_happens() {
    let rounds = std::env::var("ROUNDS").map_or(3000, |rounds| rounds.parse().expect("ROUNDS: a number"));
    let seed: u64 = std::env::var("SEED").map_or(1, |seed| seed.parse().expect("SEED: a number"));
    let (mut without_failure, mut without_change, mut seen) = (0, 0, BTreeSet::new());
    for round in 0..rounds {
        let mut random = Random((seed + round + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut source = String::from("local outer, count = { a = 1, b = { a = 2 } }, 1\nall = { a = 3 }\ntotal = 1\n");
        for name in ["g1", "g2", "g3", "f"] {
            let _ = writeln!(
                source,
                "local function {name}(one, two)\n\tlocal own, mine = {{ a = 1 }}, {}",
                random.value(1)
            );
            for _ in 0..1 + random.below(3) {
                let _ = writeln!(source, "\t{}", random.statement(2));
            }
            let _ = writeln!(source, "\treturn {}\nend", random.value(1));
        }
        // Functions that come later aren't there yet, so g1 calls globals that have no value.
        let parsed = parse(source.as_bytes());
        if !parsed.errors.is_empty() {
            continue;
        }
        let effects = Doing::new(&parsed).function(number(&parsed, "f"));
        let changes = CHANGES_ARGUMENT | CHANGES_CAPTURED | CHANGES_GLOBAL | CHANGES_OBJECT;
        seen.insert(effects);
        let (is_safe, is_still) = (effects & FAILS == 0, effects & changes == 0);
        if !is_safe && !is_still {
            continue;
        }
        let given = random.one(&["{ a = 1 }, 2", "5, 6", "'x', nil", "outer, { a = 1 }", "all, 3", "nil, nil"]);
        let frame = FRAME.replace("wall", "all");
        let whole = format!(
            "{source}\nlocal given = {{ {given} }}\n{frame}\nlocal before = state()\nlocal ok, why = pcall(f, given[1], given[2])\nprint(ok, before == state(), why)"
        );
        let mut vm = Vm::with_limits(Limits { steps: 200_000, memory: 16 << 20, ..Limits::default() });
        let output = Output::default();
        vm.set_output(output.clone());
        let script = vm.load(whole.as_bytes(), "script").unwrap_or_else(|errors| panic!("{whole}\n{errors:?}"));
        let _ = vm.call(script, &[]);
        vm.flush();
        let text = String::from_utf8_lossy(&output.0.borrow()).into_owned();
        let mut words_of = text.split_whitespace();
        let (Some(ok), Some(same)) = (words_of.next(), words_of.next()) else { continue };
        // Functions that call each other can use up the stack, which is no effect.
        if is_safe && !text.contains("stack overflow") {
            without_failure += 1;
            assert_eq!(ok, "true", "round {round}: {}\n{whole}\n{text}", words(effects));
        }
        if is_still {
            without_change += 1;
            assert_eq!(same, "true", "round {round}: {}\n{whole}\n{text}", words(effects));
        }
    }
    println!("{without_failure} without failure, {without_change} without change, {} kinds", seen.len());
    assert!(without_failure as u64 > rounds / 100 && without_change as u64 > rounds / 100);
}
