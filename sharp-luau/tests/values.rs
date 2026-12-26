//! What a value can be, without running anything. Each `print(x)` in a script asks about `x` at that place, and the
//! comment after it has the answer. "anything" is never wrong, but every other answer has to hold in every run.

use sharp_luau::ast::{ExprKind, StatKind};
use sharp_luau::parser::parse;

/// Line and answer for each `print(x)`.
fn answers(source: &str) -> Vec<(usize, String)> {
    let parsed = parse(source.as_bytes());
    assert!(parsed.errors.is_empty(), "{source}: {:?}", parsed.errors);
    let flow = parsed.flow();
    let mut found = Vec::new();
    parsed.ast.main.body.each_stat(&mut |stat| {
        let StatKind::Call(call) = &stat.kind else { return };
        let ExprKind::Call(call) = &call.kind else { return };
        if matches!(&call.func.kind, ExprKind::Global(name) if &**name == "print") {
            let line = source[..stat.span.start as usize].matches('\n').count() + 1;
            let is_reached = flow.paths.is_reached(stat.span.start);
            let answer = if is_reached { flow.describe(&call.args[0]) } else { "never here".into() };
            found.push((line, answer));
        }
    });
    found
}

fn wanted(source: &str) -> Vec<(usize, String)> {
    let answers = source.lines().enumerate().filter_map(|(at, line)| {
        let (_, answer) = line.split_once("--> ")?;
        Some((at + 1, answer.to_owned()))
    });
    answers.collect()
}

fn holds(scripts: &[&str]) {
    for source in scripts {
        assert_eq!(answers(source), wanted(source), "{source}");
    }
}

#[test]
fn constants_go_from_one_variable_to_the_next() {
    holds(&[
        "local a = 10\nlocal b = a * 2\nlocal c = b + 5\nprint(c) --> 25\nif c > 100 then\n\tprint(c) --> never here\nend",
        "local a = 10\nlocal b = a * #workspace:GetChildren()\nlocal c = b + 5\nprint(c) --> anything",
        "local a, b = 1, 2\na, b = b, a\nprint(a) --> 2\nprint(b) --> 1",
        "local a = 1\na += 4\na *= 2\nprint(a) --> 10",
        "local a = 7 % 4\nprint(a) --> 3\nlocal b = 7 // 2\nprint(b) --> 3\nlocal c = -b\nprint(c) --> -3",
        "local a = 'Player' .. 'Stats'\nprint(a) --> \"PlayerStats\"",
        "local a = 5\nlocal b = 'n' .. a\nprint(b) --> \"n5\"\nlocal c = `{a} of {b}`\nprint(c) --> \"5 of n5\"",
        "local a = 1 / 0\nprint(a) --> inf\nlocal b = 0 / 0\nprint(b) --> not a number (nan)",
        "local a = 3 > 2\nprint(a) --> true\nlocal b = 'a' < 'b' and 'yes' or 'no'\nprint(b) --> \"yes\"",
        "local a = if 1 > 2 then 'x' else 'y'\nprint(a) --> \"y\"",
        "local a = math.huge\nprint(a) --> inf\nlocal b = -a\nprint(b) --> -inf",
        // Somebody else can have changed it.
        "local a = 1\ntask.spawn(function() a = 2 end)\nprint(a) --> between 1 and 2\nlocal b = 1\ntask.spawn(function() b = f() end)\nprint(b) --> anything",
        "local math = require(script.Math)\nlocal a = math.huge\nprint(a) --> anything",
        // It is worked out where it is made, and nobody changes it.
        "local a = 10\nlocal b = a * 2\nreturn function()\n\tprint(b) --> 20\nend",
    ]);
}

#[test]
fn a_value_can_be_one_of_several() {
    holds(&[
        "local a = 1\nif f() then a = 5 end\nprint(a) --> between 1 and 5",
        "local a = 'x'\nif f() then a = 'y' end\nprint(a) --> \"x\" or \"y\"\nif a == 'z' then\n\tprint(a) --> never here\nend",
        "local a\nif f() then a = 5 end\nprint(a) --> nil or 5\nif a then\n\tprint(a) --> 5\nend",
        "local a = f() and 1 or 2\nprint(a) --> between 1 and 2",
        "local a = f() == 1\nprint(a) --> true or false",
        "local a = 1\nif f() then a = 'x' end\nprint(a) --> a number or text",
    ]);
}

#[test]
fn a_table_that_others_can_reach_is_not_known() {
    holds(&[
        // The table in the table goes away with it.
        "local u = { x = 1 }\nlocal t = { a = u }\ng(t)\nlocal b = u.x\nprint(b) --> anything",
        // "old" is the table of the round before, not the one that was just made at the same place.
        "local old\nwhile f() do\n\tlocal t = { a = 1 }\n\tif old then\n\t\tlocal b = old.a\n\t\tprint(b) --> anything\n\tend\n\tt.a = 2\n\told = t\nend",
        // It comes back twice: by itself, and in the other one.
        "local function make()\n\tlocal t = { a = 1 }\n\treturn t, { t }\nend\nlocal one, box = make()\nbox[1].a = 5\nlocal b = one.a\nprint(b) --> anything",
    ]);
}

#[test]
fn dividing_by_what_may_be_zero_can_give_anything() {
    holds(&[
        "for i = -1, 1 do\n\tlocal a = 1 / i\n\tprint(a) --> a number\nend",
        // Zero times infinity is no number, so it is neither below 5 nor above it.
        "for i = -1, 1 do\n\tlocal a = i * math.huge\n\tif a < 5 then\n\t\tf()\n\telseif a >= 5 then\n\t\tf()\n\telse\n\t\tprint(a) --> not a number (nan)\n\tend\nend",
    ]);
}

#[test]
fn conditions_limit_numbers() {
    holds(&[
        "return function(x)\n\tif x > 5 then\n\t\tprint(x) --> above 5\n\t\tif x < 3 then\n\t\t\tprint(x) --> never here\n\t\tend\n\tend\nend",
        "return function(x)\n\tif x >= 1 and x <= 10 then\n\t\tprint(x) --> between 1 and 10\n\tend\nend",
        "return function(x)\n\tif x < 1 or x > 10 then return end\n\tprint(x) --> between 1 and 10, or not a number (nan)\nend",
        "return function(x)\n\tif x == 5 then\n\t\tprint(x) --> 5\n\tend\n\tprint(x) --> anything\nend",
        "return function(x)\n\tif 5 < x then\n\t\tlocal y = x + 1\n\t\tprint(y) --> above 6\n\tend\nend",
        "return function(x)\n\tif x > 5 then\n\t\tx = f()\n\t\tprint(x) --> anything\n\tend\nend",
        "return function(x)\n\tif typeof(x) ~= 'number' then return end\n\tprint(x) --> a number\nend",
        "local KINDS = { Sword = 1, Bow = 2 }\nreturn function(x)\n\tif KINDS[x] then\n\t\tprint(x) --> \"Bow\" or \"Sword\"\n\tend\nend",
        "return function(x)\n\tif table.find({ 'a', 'b' }, x) then\n\t\tprint(x) --> \"a\" or \"b\"\n\tend\nend",
    ]);
}

#[test]
fn is_a_tells_the_class() {
    holds(&[
        "return function(x)\n\tif x:IsA('Model') then\n\t\tprint(x) --> a Model\n\tend\n\tprint(x) --> anything\nend",
        "return function(x)\n\tif not x:IsA('Model') then return end\n\tprint(x) --> a Model\nend",
        "return function(x)\n\tif x:IsA('Part') and x:IsA('BasePart') then\n\t\tprint(x) --> a Part\n\tend\nend",
        "return function(x)\n\tif x:IsA('BasePart') and x:IsA('Part') then\n\t\tprint(x) --> a Part\n\tend\nend",
        "return function(x)\n\tif typeof(x) == 'CFrame' then\n\t\tprint(x) --> a CFrame\n\tend\n\tprint(x) --> anything\nend",
        "return function(x)\n\tif typeof(x) == 'Instance' and x:IsA('Model') then\n\t\tprint(x) --> a Model\n\tend\nend",
        // It can't be both, so nothing more is claimed.
        "return function(x)\n\tif x:IsA('Model') and x:IsA('BasePart') then\n\t\tprint(x) --> an object\n\tend\nend",
        "return function(x)\n\tif x:IsA('Model') and typeof(x) == 'Instance' then\n\t\tprint(x) --> a Model\n\tend\nend",
        "return function(x)\n\tif type(x) == 'userdata' then\n\t\tprint(x) --> an object\n\tend\nend",
        // Nobody knows such a class, so it may be an object that the script made up.
        "return function(x)\n\tif x:IsA('Weapon') then\n\t\tprint(x) --> anything\n\tend\nend",
        "return function(x)\n\tif x:IsA('KeyCode') then\n\t\tprint(x) --> anything\n\tend\nend",
        "local x = {}\nif x:IsA('Model') then\n\tprint(x) --> a table\nend",
        "return function(x)\n\tif x:IsA('Model') then\n\t\tx = f()\n\t\tprint(x) --> anything\n\tend\nend",
    ]);
}

#[test]
fn loops_come_to_an_end() {
    holds(&[
        "local n = 0\nwhile f() do\n\tn += 1\nend\nprint(n) --> at least 0",
        "local n = 0\nwhile n < 10 do\n\tprint(n) --> at least 0 and below 10\n\tn += 1\nend\nprint(n) --> at least 10 and below 11",
        "local n = 0\nwhile f() do\n\tif g() then n += 1 else n -= 1 end\nend\nprint(n) --> a number",
        "local t = 'x'\nwhile f() do\n\tt = t .. 'x'\nend\nprint(t) --> text",
        "for i = 1, 5 do\n\tprint(i) --> between 1 and 5\nend",
        "for i = 5, 1, -1 do\n\tprint(i) --> between 1 and 5\nend",
        "for i = 1, f() do\n\tprint(i) --> at least 1\nend",
        "local a, b = 1, 2\nwhile f() do\n\ta, b = b, a + b\nend\nprint(a) --> at least 1",
    ]);
}

#[test]
fn tables_have_a_shape() {
    holds(&[
        "local s = { Damage = 25, Speed = 16 }\nlocal h = s.Health\nprint(h) --> nil\nlocal d = s.Damage\nprint(d) --> 25",
        "local s = { Sword = { Damage = 20 } }\nlocal p = s.Sword.Price\nprint(p) --> nil\nlocal d = s['Sword']['Damage']\nprint(d) --> 20",
        "local a = {}\nlocal b = a\nb.Damage = 50\nlocal d = a.Damage\nprint(d) --> 50",
        "local a = { 5, 6 }\nlocal b = a[2]\nprint(b) --> 6\nlocal c = a[3]\nprint(c) --> nil",
        "local a = { x = 1 }\na.x = nil\nlocal b = a.x\nprint(b) --> nil",
        "local a = { x = 1 }\nif f() then a.x = 3 end\nlocal b = a.x\nprint(b) --> between 1 and 3",
        "local a = {}\nif f() then a.x = 3 end\nlocal b = a.x\nprint(b) --> nil or 3",
        // From here on others can change it, too.
        "local a = { x = 1 }\nf(a)\nlocal b = a.x\nprint(b) --> anything",
        "local a = { x = 1 }\nlocal c = { a }\nlocal b = a.y\nprint(b) --> nil\nc[1].y = 5\nlocal d = a.y\nprint(d) --> 5",
        "local a = { x = 1 }\nlocal c = { a }\nf(c)\nlocal b = a.y\nprint(b) --> anything",
        "local a = { x = 1 }\nsetmetatable(a, { __index = f })\nlocal b = a.y\nprint(b) --> anything",
        "local a = { x = 1 }\nlocal function change() a.x = 2 end\nchange()\nlocal b = a.x\nprint(b) --> anything",
        "local a = { x = {} }\nf(a.x)\nlocal b = a.x.y\nprint(b) --> anything",
        "local a = { x = 1 }\na[f()] = 5\nlocal b = a.y\nprint(b) --> anything",
        "local a = { f() }\nlocal b = a[2]\nprint(b) --> anything",
        "local a = { x = {} }\nfor _, one in a do one.y = 1 end\nlocal b = a.x.y\nprint(b) --> anything",
        "local a = { x = 1 }\nlocal b = { x = 2 }\nlocal c = if f() then a else b\nc.y = 5\nlocal d = a.y\nprint(d) --> anything",
        "local a, b = { x = 1 }, { x = 2 }\nlocal c = a\nif f() then c = b end\nc.x = 5\nlocal d = a.x\nprint(d) --> anything",
        // Each round makes a new one.
        "local last\nwhile f() do\n\tlocal a = {}\n\tif last then\n\t\tlocal b = last.x\n\t\tprint(b) --> anything\n\tend\n\ta.x = 1\n\tlast = a\nend",
        // Only read, wherever that is.
        "local s = { Speed = 16 }\nreturn function()\n\tlocal a = s.Speed\n\tprint(a) --> 16\n\tlocal b = s.Health\n\tprint(b) --> nil\nend",
        "local s = { Speed = 16 }\nfunction s.f() end\nreturn function()\n\tlocal a = s.Health\n\tprint(a) --> nil\n\tlocal b = s.f\n\tprint(b) --> anything\nend",
        "return function(p)\n\tlocal t = { x = p }\n\tif t.x == nil then return end\n\tlocal a = t.x\n\tif a == nil then\n\t\tprint(a) --> never here\n\tend\nend",
    ]);
}

#[test]
fn functions_give_what_they_return() {
    holds(&[
        "local function f() return nil end\nlocal a = f()\nprint(a) --> nil",
        "local function f() end\nlocal a = f()\nprint(a) --> nil",
        "local function f(x) if x then return 1 end return 2 end\nlocal a = f(g())\nprint(a) --> between 1 and 2",
        "local function f() return 1, 'x' end\nlocal a, b, c = f()\nprint(a) --> 1\nprint(b) --> \"x\"\nprint(c) --> nil",
        "local function f() return { x = 5 } end\nlocal a = f()\nlocal b = a.x\nprint(b) --> 5\na.x = 6\nlocal c = f().x\nprint(c) --> 5",
        "local function f() return g() end\nlocal a = f()\nprint(a) --> anything",
        "local f = function() return 1 end\nif g() then f = h end\nlocal a = f()\nprint(a) --> anything",
        // All calls are here, so it is known what comes in.
        "local function f(x)\n\tprint(x) --> between 1 and 3\nend\nf(1)\nf(3)",
        "local function f(x, y)\n\tprint(y) --> nil\nend\nf(1)",
        "local function f(x, y)\n\tprint(y) --> anything\nend\nf(1, g())",
        "local function f(x, y)\n\tprint(y) --> anything\nend\nf(g())",
        "local function f(x)\n\tprint(x) --> anything\nend\nf(1)\nworkspace.ChildAdded:Connect(f)",
        "local function f(x)\n\tprint(x) --> anything\nend",
        "local function f(t)\n\tlocal a = t.x\n\tprint(a) --> anything\nend\nlocal t = { x = 1 }\nf(t)",
        // Round and round.
        "local function f(n)\n\tprint(n) --> at least 0\n\tif g() then return n end\n\treturn f(n + 1)\nend\nlocal a = f(0)\nprint(a) --> at least 0",
        "local even\nlocal function odd(n) if n == 0 then return false end return even(n - 1) end\nfunction even(n) if n == 0 then return true end return odd(n - 1) end\nlocal a = odd(4)\nprint(a) --> true or false",
    ]);
}

#[test]
fn objects_have_a_class() {
    holds(&[
        "local a\na = Instance.new('Part')\nprint(a) --> a Part",
        "local a\na = game:GetService('Players')\nprint(a) --> a Players",
    ]);
}

#[test]
fn a_module_is_known_by_its_name() {
    holds(&[
        "local Shop = require(script.Parent.Shop)\nprint(Shop) --> what the module Shop returns\nlocal price = Shop.price\nprint(price) --> anything",
        "local Shop = require(game.ReplicatedStorage:WaitForChild('Shop'))\nlocal other = Shop\nreturn function()\n\tprint(other) --> what the module Shop returns\nend",
        "local a = require('./Shop')\nprint(a) --> what the module Shop returns\nlocal b = require(123)\nprint(b) --> what the module 123 returns",
        "local a = require(script.Shop)\nif f() then a = require(script.Bank) end\nprint(a) --> anything",
        "local a = require(script.Shop)\nif f() then a = nil end\nprint(a) --> anything",
        // Nobody knows which one.
        "local a = require(f())\nprint(a) --> anything\nlocal b = require(script[f()])\nprint(b) --> anything",
        // Another function of that name.
        "local function require() return 1 end\nlocal a = require(script.Shop)\nprint(a) --> 1",
        "require = f\nlocal a = require(script.Shop)\nprint(a) --> anything",
    ]);
}

/// Functions with the names f1, f2 and so on, each of which can use the one before it. A function can't have more than
/// 200 local variables, so after some of them the next ones are in a function of their own.
fn chain(count: usize, function: impl Fn(usize) -> String, end: &str) -> String {
    let mut source = String::new();
    let mut depth = 0;
    for at in 1..=count {
        if at % 150 == 0 {
            source += "task.spawn(function()\n";
            depth += 1;
        }
        source += &function(at);
    }
    source + end + &"\nend)".repeat(depth)
}

#[test]
fn a_circle_of_functions_ends() {
    // Each one calls the one before it with a higher number, and the first one calls the last one.
    let around = |at: usize| match at {
        1 => "local last\nlocal function f1(n) if g(n) then return n end return last(n + 1) end\n".into(),
        _ => format!("local function f{at}(n) if g(n) then return n end return f{}(n + 1) end\n", at - 1),
    };
    let end = "function last(n) return f1000(n + 1) end\nlocal a = f1000(0)\nprint(a) --> at least 0";
    // Nothing goes around here, so all of it is known in the end.
    let along = |at: usize| match at {
        1 => "local function f1(n) if g(n) then return n end return n + 1 end\n".into(),
        _ => format!("local function f{at}(n) return f{}(n) end\n", at - 1),
    };
    let started = std::time::Instant::now();
    holds(&[&chain(1000, around, end), &chain(1000, along, "local a = f1000(0)\nprint(a) --> between 0 and 1")]);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// Whatever is worked out comes from the interpreter. With another one behind the door, every result is another one.
#[test]
fn only_the_interpreter_calculates() {
    let source = "local a = 1 + 1\nprint(a)\nlocal b = 'n' .. 7\nprint(b)\nlocal c = a * a - 5\nprint(c)\nlocal d = -a\nprint(d)\n\
                  local e = math.max(3, 4)\nprint(e)\nlocal function f(x: number) for i = 1, 2 do x += i end return x end\nlocal g = f(1)\nprint(g)";
    let parsed = parse(source.as_bytes());
    let flow = sharp_luau::flow::Flow::with(&parsed.ast, sharp_luau::calc::Calc::wrong());
    let mut found = Vec::new();
    parsed.ast.main.body.each_expr(&mut |expr| {
        let ExprKind::Call(call) = &expr.kind else { return };
        if matches!(&call.func.kind, ExprKind::Global(name) if &**name == "print") {
            found.push(flow.describe(&call.args[0]));
        }
    });
    assert_eq!(found, ["42", "\"n42\"", "42", "42", "42", "42"]);
}
