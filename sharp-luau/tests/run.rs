//! What the language does, seen from a program that embeds it.

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use sharp_luau::value::Value;
use sharp_luau::vm::{Limits, Vm};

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

/// Runs a script and returns what it printed, or its error.
fn run_with(limits: Limits, source: &str) -> Result<String, String> {
    let output = Output::default();
    let mut vm = Vm::with_limits(limits);
    vm.set_output(output.clone());
    let function = vm.load(source.as_bytes(), "test").map_err(|errors| errors[0].message.clone())?;
    let result = vm.call(function, &[]);
    vm.flush();
    match result {
        Ok(_) => Ok(String::from_utf8(output.0.take()).expect("text")),
        Err(error) => Err(String::from_utf8(vm.to_bytes(error.value).expect("text")).expect("text")),
    }
}

fn run(source: &str) -> Result<String, String> {
    // Collecting at every chance shows values that are freed too early.
    let stressed = run_with(Limits { stress: true, ..Limits::default() }, source);
    let result = run_with(Limits::default(), source);
    assert_eq!(stressed, result, "{source}");
    result
}

#[test]
fn prints() {
    let cases = [
        ("print(1, 0.1, 1e100, -0, 1/0, 2^53)", "1\t0.1\t1e+100\t-0\tinf\t9007199254740992\n"),
        ("print(7 // 2, -7 // 2, -7 % 3, 7 / 2)", "3\t-4\t2\t3.5\n"),
        // Luau's remainder is a - floor(a / b) * b, whatever that loses.
        ("print(5 % math.huge, 1e300 % 255, -0 % 3)", "nan\t0\t0\n"),
        ("print('a' .. 1, #'abc', 'x' < 'y', '10' + 5)", "a1\t3\ttrue\t15\n"),
        ("local t = { 1, 2, a = 3 } for k, v in t do print(k, v) end", "1\t1\n2\t2\na\t3\n"),
        ("local x = 5 print(`x is {x}`, if x > 3 then 'big' else 'small')", "x is 5\tbig\n"),
        ("local n = 0 for i = 1, 10 do if i % 2 == 0 then continue end n += i end print(n)", "25\n"),
        (
            "local f = {} for i = 1, 3 do f[i] = function() i += 1 return i end end print(f[1](), f[1](), f[2]())",
            "2\t3\t3\n",
        ),
        ("print(select('#', nil, nil), select(-1, 1, 2, 3), (select(2, 'a', 'b', 'c')))", "2\t3\tb\n"),
        ("print(pcall(error, { code = 1 }) , pcall(error, 'x', 0))", "false\tfalse\tx\n"),
        ("print(string.format('%5.2f|%-5s|%05d|%x', 3.14159, 'ab', 42, 255))", " 3.14|ab   |00042|ff\n"),
        ("print(('hello world'):gsub('o', '0'), ('k=v'):match('(%w+)=(%w+)'))", "hell0 w0rld\tk\tv\n"),
        ("print(bit32.bxor(5, 3), buffer.len(buffer.create(8)), vector.create(1, 2, 3))", "6\t8\t1, 2, 3\n"),
    ];
    for (source, wanted) in cases {
        let got = run(source);
        if source.contains("code = 1") {
            assert!(got.is_ok_and(|text| text.starts_with("false\t") && text.ends_with("false\tx\n")), "{source}");
        } else {
            assert_eq!(got.as_deref(), Ok(wanted), "{source}");
        }
    }
}

#[test]
fn objects_and_metatables() {
    let source = "
        local Account = {}
        Account.__index = Account
        Account.__eq = function(a, b) return a.balance == b.balance end
        Account.__tostring = function(self) return 'Account ' .. self.balance end
        function Account.new(balance) return setmetatable({ balance = balance }, Account) end
        function Account:deposit(amount) self.balance += amount return self end
        local a = Account.new(1):deposit(2)
        print(tostring(a), a == Account.new(3), a ~= Account.new(4))";
    assert_eq!(run(source).as_deref(), Ok("Account 3\ttrue\ttrue\n"));
}

#[test]
fn coroutines_yield_through_pcall_and_iterators() {
    let source = "
        local function numbers() for i = 1, 3 do coroutine.yield(i) end end
        for i in coroutine.wrap(numbers) do print(i) end
        local co = coroutine.create(function(a)
            local ok, message = pcall(function() local b = coroutine.yield(a + 1) error('got ' .. b, 0) end)
            return ok, message
        end)
        print(coroutine.resume(co, 1))
        print(coroutine.resume(co, 'x'))
        print(coroutine.status(co), coroutine.resume(co))";
    let wanted = "1\n2\n3\ntrue\t2\ntrue\tfalse\tgot x\ndead\tfalse\tcannot resume dead coroutine\n";
    assert_eq!(run(source).as_deref(), Ok(wanted));
}

#[test]
fn errors_say_where_and_what() {
    let cases = [
        ("local t = nil\nprint(t.x)", "test:2: attempt to index nil with 'x'"),
        ("local t = {}\n\nt.go()", "test:3: attempt to call a nil value"),
        ("return 1 + {}", "test:1: attempt to perform arithmetic (add) on number and table"),
        ("error('stop')", "test:1: stop"),
        ("local function f() return f() + 1 end f()", "test:1: stack overflow"),
    ];
    for (source, wanted) in cases {
        let error = run_with(Limits::default(), source).expect_err(source);
        assert!(error.starts_with(wanted), "{source}: {error}");
    }
}

#[test]
fn limits_stop_scripts() {
    let steps = |source| run_with(Limits { steps: 100_000, ..Limits::default() }, source).expect_err(source);
    for source in [
        "while true do end",
        "while true do continue end",
        "repeat until false",
        "repeat continue until false",
        "for i = 1, math.huge do continue end",
        "for _ in function() return 1 end do continue end",
        "local function f() f() end while true do pcall(f) end",
    ] {
        assert!(steps(source).contains("step limit"), "{source}");
    }
    // Scripts cannot catch the limit.
    assert!(steps("while true do pcall(function() while true do end end) end").contains("step limit"));
    assert!(steps("string.rep('a', 100000):find(('a*'):rep(50) .. 'b')").contains("limit"));
    let memory = |source| run_with(Limits { memory: 4 << 20, ..Limits::default() }, source).expect_err(source);
    for source in [
        "local t = {} while true do t[#t + 1] = {} end",
        "local s = 'x' while true do s ..= s end",
        "string.rep('x', 1e9)",
        "table.create(1e7, 1)",
        "buffer.create(2^29)",
    ] {
        assert!(memory(source).contains("not enough memory"), "{source}");
    }
}

#[test]
fn garbage_is_freed_even_in_cycles() {
    let mut vm = Vm::with_limits(Limits { memory: 8 << 20, ..Limits::default() });
    // Makes about 100 times as much garbage as the limit allows to keep.
    let source = b"
        for i = 1, 1000000 do
            local a, b = {}, {}
            a.other, b.other = b, a
            a.self = function() return a, b end
        end
        return 'done'";
    let function = vm.load(source, "test").expect("it compiles");
    let results = vm.call(function, &[]).expect("it stays below the limit");
    assert_eq!(results, [vm.string_value(b"done")]);
}

#[test]
fn scripts_cannot_reach_the_system() {
    let source = "print(io, os.execute, os.getenv, os.remove, require, dofile, loadfile, package, debug.getregistry)";
    assert_eq!(run(source).as_deref(), Ok("nil\tnil\tnil\tnil\tnil\tnil\tnil\tnil\tnil\n"));
    assert!(run("string.format = nil").is_err());
}

#[test]
fn values_pass_in_and_out() {
    let mut vm = Vm::new();
    let function = vm.load(b"local a, b = ... return a + 1, b .. '!', nil, true", "test").expect("it compiles");
    let name = vm.string_value(b"hi");
    let results = vm.call(function, &[Value::Number(1.0), name]).expect("it runs");
    assert_eq!(results.len(), 4);
    assert_eq!(results[0], Value::Number(2.0));
    assert_eq!(vm.to_bytes(results[1]).expect("text"), b"hi!");
    assert_eq!(results[2..], [Value::Nil, Value::Bool(true)]);
}

/// What official Luau gives for these depends on the level of its compiler, so they aren't in `edges.luau`.
#[test]
fn registers_run_out_where_they_do_in_luau() {
    let long = |part: &str| vec![part; 300].join(" + ");
    assert_eq!(run(&format!("print({})", long("1"))), Ok("300\n".into()), "known before it runs");
    let error =
        run(&format!("local x = 1 print({})", long("x")).replace("local x = 1", "local x = 1 x = 2")).unwrap_err();
    assert!(error.contains("Out of registers when trying to allocate 1 registers: exceeded limit 255"), "{error}");
}
