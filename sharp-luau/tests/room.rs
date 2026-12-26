//! The closed room (src/room.rs): what the interpreter may work out for a check, and what it must not even start.

use std::sync::Arc;

use sharp_luau::budget::{self, Budget};
use sharp_luau::diag::LineMap;
use sharp_luau::flow::Flow;
use sharp_luau::lint;
use sharp_luau::parser::parse;
use sharp_luau::room::{Bounds, Condition, Counts, Evaluation, Mode, Outcome, Room};

fn asked(source: &str) -> Vec<Evaluation> {
    let parsed = parse(source.as_bytes());
    assert!(parsed.errors.is_empty(), "{source}: {:?}", parsed.errors);
    parsed.flow().evaluations(&parsed.ast)
}

/// What the room says about the first thing with this name.
fn answer(source: &str, what: &str) -> Outcome {
    let all = asked(source);
    let found = all.iter().find(|one| one.what == what);
    let found = found.unwrap_or_else(|| panic!("nobody asked about '{what}' in {source}: {all:?}"));
    (*found.outcome).clone()
}

fn refused(source: &str, what: &str, condition: Condition) {
    match answer(source, what) {
        Outcome::Refused(refusal) if refusal.has(condition) => {}
        other => panic!("{source}: {} instead of {condition:?}", other.describe()),
    }
}

/// Nobody in this script may be let in, whatever else is said about it.
fn stays_out(source: &str) {
    assert_eq!(counts(source).entered, 0, "{source}: {:?}", asked(source));
}

fn gives(source: &str, what: &str, wanted: &str) {
    assert_eq!(answer(source, what).describe(), wanted, "{source}");
}

fn counts(source: &str) -> Counts {
    let parsed = parse(source.as_bytes());
    assert!(parsed.errors.is_empty(), "{source}: {:?}", parsed.errors);
    parsed.flow().counts()
}

/// Line, message and reasons of everything that is found with this mode.
fn found(source: &str, mode: Mode) -> Vec<String> {
    let lines = LineMap::new(source.as_bytes());
    let budget = Arc::new(Budget::with_mode(mode));
    let all = budget::within(&budget, || lint::check(source.as_bytes())).expect("nobody stops it");
    all.iter()
        .filter(|one| {
            !matches!(one.rule, "UnusedLocal" | "UnusedFunction") && !one.message.contains("does not exist here")
        })
        .map(|one| {
            let because: Vec<_> =
                one.because.iter().map(|reason| format!("{}: {}", lines.line(reason.at), reason.says)).collect();
            format!("{}: {} [{}]", lines.line(one.span.start), one.message, because.join("; "))
        })
        .collect()
}

fn finds(source: &str, wanted: &[&str]) {
    assert_eq!(found(source, Mode::Balanced), wanted, "{source}");
}

/// The twelve cases with which the owner of the project described when something may run.
mod twelve {
    use super::*;

    #[test]
    fn one_a_multiplication() {
        let source = "local x = 25 * 4\nprint(x)";
        gives(source, "*", "100");
        assert_eq!(counts(source).entered, 1);
    }

    #[test]
    fn two_an_error_of_the_interpreter_is_the_finding() {
        let source = "print(tonumber('hello') + 10)";
        gives(source, "tonumber", "nil");
        let all = found(source, Mode::Balanced);
        assert_eq!(all.len(), 1, "{all:?}");
        assert!(all[0].contains("Luau stops here: attempt to perform arithmetic (add) on nil and number"), "{all:?}");
    }

    #[test]
    fn three_an_unknown_value() {
        let source = "local x = unknownValue * 4\nprint(x)";
        refused(source, "*", Condition::Inputs);
        stays_out(source);
        // It is still a calculation with a number.
        finds(source, &[]);
    }

    #[test]
    fn four_another_function_with_that_name() {
        let source = "local tonumber = function(value) return 500 end\nprint(tonumber('5'))";
        gives(source, "tonumber", "500");
        let kept = "local tonumber = function(value) print(value) return 500 end\nprint(tonumber('5'))";
        refused(kept, "tonumber", Condition::Effects);
        for other in ["tonumber = print", "getfenv().tonumber = print", "setfenv(1, {})", "function tonumber() end"] {
            let source = format!("{other}\nlocal x = tonumber('5')");
            refused(&source, "tonumber", Condition::Identity);
            stays_out(&source);
        }
    }

    #[test]
    fn five_a_change_in_the_game() {
        let source = "local function f() workspace.Part.Transparency = 1 end\nf()";
        refused(source, "f", Condition::Effects);
        stays_out(source);
    }

    #[test]
    fn six_a_metatable() {
        for source in [
            "local t = setmetatable({}, { __index = function() return 5 end })\nprint(rawget(t, 1), #t)",
            "local function f(t) return t.x end\nprint(f(setmetatable({}, { __index = print })))",
            "local t = setmetatable({}, { __add = function() return 5 end })\nprint(t + 1)",
        ] {
            stays_out(source);
        }
        let inside = "local function f() local t = setmetatable({}, { __index = print }) return t.x end\nf()";
        refused(inside, "f", Condition::Operation);
        stays_out(inside);
    }

    #[test]
    fn seven_a_limit() {
        for (body, says) in [
            ("while true do end return 1", "budget used up (steps)"),
            ("local n = 0 for i = 1, 1e9 do n += i end return n", "budget used up (steps)"),
            ("local s = 'x' for i = 1, 40 do s = s .. s end return s", "budget used up (memory)"),
            ("return string.rep('abc', 1e6)", "budget used up (memory)"),
            ("return table.create(5e7, 1)", "budget used up (memory)"),
        ] {
            let source = format!("local function f() {body} end\nlocal x = f()\nprint(x + 1)");
            gives(&source, "f", says);
            let all = found(&source, Mode::Balanced);
            assert!(!all.iter().any(|one| one.contains("fails") || one.contains("Luau")), "{source}: {all:?}");
        }
    }

    #[test]
    fn eight_a_number_operation_that_was_not_verified() {
        refused("local x = 2 ^ 0.3", "^", Condition::Verified);
        stays_out("local x = 2 ^ 0.3");
        refused("local x = 3 ^ 300", "^", Condition::Verified);
        stays_out("local x = 3 ^ 300");
        for name in ["math.sin", "math.exp", "math.log", "math.noise", "math.random", "os.time"] {
            stays_out(&format!("print({name}(1))"));
            stays_out(&format!("local function f(x) return {name}(x) end\nprint(f(1))"));
        }
        refused("local function f(x) return math.sin(x) end\nprint(f(1))", "f", Condition::Operation);
    }

    #[test]
    fn nine_the_script_changed_in_the_meantime() {
        let parsed = parse(b"local function f(a) return a * 2 end\nprint(f(4))");
        let budget = Arc::new(Budget::default());
        let stop = budget.clone();
        let answer = budget::within(&budget, || {
            stop.cancel();
            Flow::new(&parsed.ast).counts()
        });
        assert!(answer.is_err(), "the answer must be thrown away");
        assert_eq!(budget.counts().entered, 0);
    }

    #[test]
    fn ten_a_function_that_nobody_knows() {
        for source in [
            "local function f(g) return g(1) end\nprint(f(callback))",
            "local function f(g) return g(1) end\nprint(f(print))",
            "local function f(t) table.sort(t, callback) return t[1] end\nprint(f({ 2, 1 }))",
            "print(pcall(callback))",
            "print((string.gsub('a', 'a', callback)))",
        ] {
            stays_out(source);
        }
        refused("local function f() return callback() end\nprint(f())", "f", Condition::Effects);
    }

    #[test]
    fn eleven_something_that_always_fails() {
        finds(
            "local function first(list)\n\treturn list[1].Name\nend\nprint(first({}))",
            &["4: This call always fails: attempt to index nil with 'Name' [2: It stops here with what is given to it]"],
        );
    }

    #[test]
    fn twelve_a_part_is_known() {
        let source = "local base, multiplier = 100, 2\nlocal all = base * multiplier + unknownBonus\nprint(all)";
        gives(source, "*", "200");
        refused(source, "+", Condition::Inputs);
        assert_eq!(counts(source).entered, 1);
    }
}

#[test]
fn what_a_function_gives_for_these_arguments() {
    let calculate = "local function calculate(v)\n\tif v > 10 then return 50 end\n\treturn nil\nend\n";
    finds(&format!("{calculate}local r = calculate(20)\nprint(r + 10, calculate(unknown))"), &[]);
    let all = found(&format!("{calculate}local r = calculate(5)\nprint(r + 10, calculate(unknown))"), Mode::Balanced);
    assert!(all.len() == 1 && all[0].starts_with("6: This is nil"), "{all:?}");
    assert!(all[0].contains("5: 'calculate' gives nil in this call"), "{all:?}");
    let loops =
        "local function sum(list)\n\tlocal all = 0\n\tfor _, n in ipairs(list) do all += n end\n\treturn all\nend\n";
    gives(&format!("{loops}print(sum({{ 1, 2, 3 }}))"), "sum", "6");
    let recursion = "local function fact(n)\n\tif n <= 1 then return 1 end\n\treturn n * fact(n - 1)\nend\n";
    let all = asked(&format!("{recursion}print(fact(5))"));
    assert!(all.iter().any(|one| one.outcome.describe() == "120"), "{all:?}");
    gives("local function two() return 1, 'b' end\nlocal a, b = two()\nprint(a, b)", "two", "1, \"b\"");
}

#[test]
fn functions_use_other_functions_and_constants() {
    let source = "local SPEED = 16\nlocal function double(n) return n * 2 end\n\
                  local function speed(n) return double(n) + SPEED end\nprint(speed(2))";
    gives(source, "speed", "20");
    // Somebody changes it, so nobody knows what it is when the function runs.
    let changed = "local SPEED = 16\nlocal function speed(n) return n + SPEED end\nSPEED = unknown()\nprint(speed(2))";
    assert!(matches!(answer(changed, "speed"), Outcome::Refused(_)));
    stays_out(changed);
}

#[test]
fn a_table_that_goes_in_is_not_changed() {
    for body in ["t.a = 5", "table.insert(t, 1)", "t[1] = nil", "table.clear(t)", "local u = t u.b = 1"] {
        let source = format!("local function f(t) {body} return 1 end\nlocal t = {{ a = 1 }}\nprint(f(t), t.a)");
        assert!(!matches!(answer(&source, "f"), Outcome::Known(_)), "{source}: {:?}", answer(&source, "f"));
    }
    // A table of its own is another matter.
    gives("local function f() local t = {} t.a = 5 return t.a end\nprint(f())", "f", "5");
}

#[test]
fn never_let_in() {
    for call in [
        "require(script.Parent.M)",
        "require(5)",
        "loadstring('return 1')()",
        "getfenv()",
        "game:GetService('Players')",
        "Instance.new('Part')",
        "task.wait(1)",
        "task.spawn(function() end)",
        "coroutine.wrap(function() return 1 end)()",
        "debug.traceback()",
        "os.clock()",
        "print('x')",
        "error('x')",
        "newproxy()",
        "shared.x",
        "_G.x",
        "workspace.Part",
        "Vector3.new(1, 2, 3)",
    ] {
        stays_out(&format!("local x = {call}\nprint(x)"));
        // Inside of a function nobody may start it either.
        let inside = format!("local function f() local x = {call} return 1 end\nlocal y = f()\nprint(y)");
        stays_out(&inside);
        assert!(matches!(answer(&inside, "f"), Outcome::Refused(_)), "{inside}: {:?}", answer(&inside, "f"));
    }
}

#[test]
fn hard_work_ends_soon() {
    for body in [
        "return string.find(string.rep('a', 3000), string.rep('a*', 30) .. 'b')",
        "return (string.gsub(string.rep('a', 5000), '.', '%0%0%0%0'))",
        "local function g(n) return g(n + 1) + 1 end return g(1)",
        "local t = {} for i = 1, 1e6 do t[i] = { i } end return #t",
        "local t = {} for i = 1, 200 do t[i] = string.rep('a', 1e4) end return #table.concat(t)",
        "return #string.format('%99999d', 1)",
        "return string.rep('', 1e9)",
        "local t = table.create(1000, 1) for i = 1, 1e6 do table.insert(t, 1, i) end return 1",
    ] {
        let source = format!("local function f() {body} end\nlocal x = f()\nprint(x)");
        for (mode, most) in [(Mode::Balanced, 100), (Mode::Deep, 1000)] {
            let started = std::time::Instant::now();
            found(&source, mode);
            let took = started.elapsed().as_millis();
            assert!(took < most, "{took} ms with {} for {source}: {:?}", mode.name(), answer(&source, "f"));
        }
    }
}

#[test]
fn there_is_an_end_to_the_evaluations() {
    let source = "local function f(n) return n * 2 end\n".to_owned()
        + &(0..40).map(|n| format!("print(f({n}))\n")).collect::<String>();
    let parsed = parse(source.as_bytes());
    let few = Bounds { evaluations: 10, ..Bounds::of(Mode::Balanced) };
    assert_eq!(Room::with(few, false).bounds().evaluations, 10);
    let done = parsed.flow().counts();
    assert_eq!((done.known, done.entered), (40, 40), "each call is worked out once");
}

#[test]
fn without_it_everything_is_as_before() {
    let source =
        "local function first(list)\n\treturn list[1].Name\nend\nprint(first({}), tonumber('x') + 1, ('a'):rep(2) + 1)";
    assert_eq!(found(source, Mode::Off), [""; 0]);
    let budget = Arc::new(Budget::with_mode(Mode::Off));
    budget::within(&budget, || lint::check(source.as_bytes())).expect("nobody stops it");
    assert_eq!(budget.counts(), Counts::default());
    // The first step of three: operations and Luau's library, but no functions of the script.
    let fast = found(source, Mode::Fast);
    assert_eq!(fast.len(), 2, "{fast:?}");
    assert_eq!(found(source, Mode::Balanced).len(), 3);
}

#[test]
fn code_after_an_error_stays_in_the_picture() {
    let source =
        "local function first(list) return list[1].Name end\nlocal n = first({})\nlocal t = nil\nprint(n, t.x)";
    let all = found(source, Mode::Balanced);
    assert!(all.iter().any(|one| one.starts_with("2: This call always fails")), "{all:?}");
    assert!(all.iter().any(|one| one.starts_with("4: ")), "{all:?}");
}

#[test]
fn a_table_from_the_library_is_followed_like_any_other() {
    for make in ["table.create(2)", "table.pack()", "table.clone({})", "string.split('a', 'b')"] {
        let source = format!(
            "local t = {make}\nlocal one = t[2]\ntable.insert(t, workspace)\nlocal two = t[2]\nprint(one.X, two.X)"
        );
        let all = found(&source, Mode::Balanced);
        assert!(all.len() == 1 && all[0].contains("'one' is always nil"), "{source}: {all:?}");
    }
}
