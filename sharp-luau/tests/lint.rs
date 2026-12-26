//! Every rule finds what it is for, and leaves correct code alone.

use sharp_luau::diag::Severity::{self, Error, Warning};
use sharp_luau::lint::{check, RULES};

const FINDS: &[(&str, Severity, &str)] = &[
    ("Syntax", Error, "local x = = 1"),
    ("Syntax", Error, "if x then print(1)"),
    ("TypeMismatch", Error, "local x = nil print(x.y)"),
    ("TypeMismatch", Error, "print('a' + 1)"),
    ("TypeMismatch", Error, "print('score: ' .. true)"),
    ("TypeMismatch", Error, "local n = 5 n()"),
    ("TypeMismatch", Error, "for _, part in workspace do print(part) end"),
    ("TypeMismatch", Error, "for _, part in pairs(workspace) do print(part) end"),
    ("TypeMismatch", Error, "Instance.new('Part').Size = UDim2.new()"),
    ("TypeMismatch", Error, "print(Vector3.new() + 1)"),
    ("TypeMismatch", Error, "print(1 < 'a')"),
    ("TypeMismatch", Warning, "print(#'a' == 'a')"),
    ("UnknownGlobal", Error, "pritn('hi')"),
    ("UnknownGlobal", Error, "helper() local function helper() end helper()"),
    ("UnknownGlobal", Warning, "print(speed)"),
    ("UnknownMember", Error, "print(math.flor(1.5))"),
    ("UnknownMember", Error, "print(Enum.Material.Wod)"),
    ("UnknownMember", Error, "Instance.new('Part').Colour = nil"),
    ("UnknownMember", Error, "workspace:GetChildern()"),
    ("UnknownMember", Warning, "return function(model) model:FindFirstChlid('x') end"),
    ("UnknownType", Error, "print(game:GetService('Playrs'))"),
    ("UnknownType", Error, "print(Instance.new('Prat'))"),
    ("UnknownType", Error, "print(Instance.new('Players'))"),
    ("UnknownType", Warning, "print(type(1) == 'nubmer')"),
    ("UnknownType", Warning, "return function(x) return typeof(x) == 'Part' end"),
    ("ReadOnlyMember", Error, "Instance.new('Part').Position.X = 5"),
    ("ReadOnlyMember", Error, "Instance.new('Part').ClassName = 'x'"),
    ("ArgumentCount", Error, "table.insert({})"),
    ("ArgumentCount", Warning, "local function f(a) return a end f(1, 2)"),
    ("FailingCall", Error, "local function first(list) return list[1].Name end print(first({}))"),
    ("FormatString", Error, "print(string.format('%d %d', 1))"),
    ("FormatString", Error, "print(('%y'):format(1))"),
    ("FormatString", Error, "print(string.find('x', '[a'))"),
    ("CallbackResult", Error, "local function go() end workspace.ChildAdded:Connect(go())"),
    ("CallbackResult", Error, "local function go() end task.spawn(go())"),
    ("MethodCall", Error, "Instance.new('Part').Destroy()"),
    ("MethodCall", Error, "Instance.new('Part'):Touched()"),
    ("MethodCall", Warning, "local M = {} function M:go() end M.go()"),
    ("MethodCall", Warning, "local M = {} function M.go(speed) return speed end M:go()"),
    ("InfiniteLoop", Error, "while true do end"),
    ("UninitializedLocal", Warning, "local x print(x)"),
    ("InfiniteLoop", Error, "local n = 0 while 1 == 1 do n += 1 end"),
    ("InfiniteLoop", Error, "local n = 0 while true do for i = 1, 3 do if i == n then break end end n += 1 end"),
    ("InfiniteLoop", Error, "local n, on = 0, true while on do n += 1 end"),
    ("InfiniteLoop", Error, "local n = 0 repeat n += 1 if false then task.wait() end until false"),
    ("InfiniteLoop", Error, "local n = 0 while true do n += 1 do continue end task.wait() end"),
    ("UninitializedLocal", Warning, "local x print(x) x = 1 print(x)"),
    ("AlwaysTrue", Warning, "return function(x) if x == 'a' or 'b' then print(x) end end"),
    ("AlwaysTrue", Warning, "return function(x) if x ~= 1 or x ~= 2 then print(x) end end"),
    ("ComparisonPrecedence", Warning, "return function(x) return not x == 1 end"),
    ("MisleadingAndOr", Warning, "return function(x) return x and false or 1 end"),
    ("DuplicateCondition", Warning, "return function(x) if x == 1 then print(1) elseif x == 1 then print(2) end end"),
    ("DuplicateFunction", Warning, "local M = {} function M.a() end function M.a() end return M"),
    ("DuplicateLocal", Warning, "local a, a = 1, 2 print(a)"),
    ("LocalShadow", Warning, "local x if math.random() > 0.5 then local x = 1 print(x) end print(x)"),
    ("TableLiteral", Warning, "return { a = 1, a = 2 }"),
    ("TableLiteral", Warning, "return { 'x', [1] = 2 }"),
    ("ForRange", Warning, "for i = 10, 1 do print(i) end"),
    ("ForRange", Warning, "return function(t) for i = #t, 1 do print(i) end end"),
    ("ForRange", Error, "for i = 1, 2, 0 do print(i) end"),
    ("UnbalancedAssignment", Warning, "local a, b = 1 print(a, b)"),
    ("SelfAssignment", Warning, "local a = 1 a = a print(a)"),
    ("UnreachableCode", Warning, "while true do task.wait() end print(1)"),
    ("UnreachableCode", Warning, "local n = 0 while 1 == 1 do task.wait() n += 1 end print(n)"),
    ("UnreachableCode", Warning, "repeat task.wait() until false print(1)"),
    ("UnreachableCode", Warning, "return function(x) if x then return 1 else error('no') end print(x) end"),
    ("ImpossibleCondition", Warning, "return function(x) if not x then return end if x == nil then print(1) end end"),
    (
        "ImpossibleCondition",
        Warning,
        "return function(x) if type(x) == 'number' and type(x) == 'string' then print(1) end end",
    ),
    (
        "ImpossibleCondition",
        Warning,
        "return function(x) if x == nil then return 1 elseif x ~= nil then return 2 else return 3 end end",
    ),
    ("ImplicitReturn", Warning, "return function(x) if x then return 1 end end"),
    ("ImplicitReturn", Warning, "return function(list) for _, x in list do if x.ok then return x end end end"),
    ("GlobalUsedAsLocal", Warning, "return function() count = 1 print(count) end"),
    ("BuiltinGlobalWrite", Warning, "print = 1"),
    ("DeprecatedGlobal", Warning, "wait(1)"),
    ("DeprecatedApi", Warning, "workspace.ChildAdded:connect(print)"),
    ("DeprecatedApi", Warning, "print(table.getn({}))"),
    ("UnusedResult", Warning, "('x'):upper()"),
    ("LocalUnused", Warning, "local x = 1"),
    ("LocalUnused", Warning, "local x = 1 x = 2"),
    ("FunctionUnused", Warning, "local function f() end"),
    ("ImportUnused", Warning, "local m = require(script.Parent)"),
    ("Syntax", Error, "if local a, b = f() then print(a, b) end"),
    ("Syntax", Error, "if local x then print(x) end"),
    ("Syntax", Error, "if const x = 1 then x = 2 end"),
    ("Syntax", Error, "type Bag = { [string]: number, [number]: string }"),
    ("Syntax", Error, "type Bag = { read [string]: number, write [string]: number }"),
    ("Syntax", Error, "type Pair = { number, string }"),
    ("Syntax", Error, "type Bag = { Name: string, number }"),
    ("Syntax", Error, "type List<> = { number }"),
    ("Syntax", Error, "type List<T,> = { T }"),
    ("Syntax", Error, "type List<T = number, U> = { T }"),
    ("Syntax", Error, "type Call<T..., U> = (T...) -> U"),
    ("Syntax", Error, "local x: Map<string,> = {}"),
    ("Syntax", Error, "local x: (number,) -> () = print"),
    ("Syntax", Error, "local x: (...number, string) -> () = print"),
    ("Syntax", Error, "local x: typeof = 1"),
    ("Syntax", Error, "local x: Model & Part | nil = nil"),
    ("Syntax", Error, "local x: Model & Part? = nil"),
    ("Syntax", Error, "const function f() end f = nil"),
    ("Syntax", Error, "do export local x = 1 end"),
    ("Syntax", Error, "local function f() export local x = 1 end f()"),
    ("Syntax", Error, "export local x = 1 export function x() end"),
    ("Syntax", Error, "export local x = 1 return x"),
    ("Syntax", Error, "if game then return end export local x = 1"),
    ("Syntax", Error, "export local function f() end"),
    ("Syntax", Error, "export const function f() end"),
    ("Syntax", Error, "export function f() end f = nil"),
    ("Syntax", Error, "export const x"),
    ("ImpossibleCondition", Warning, "local function go(x) if x then print(x) end end go(nil)"),
    ("UnknownGlobal", Warning, "if local x = workspace:FindFirstChild('x') then print(x) else print(x) end"),
    ("LocalUnused", Warning, "if local x = workspace:FindFirstChild('x') then print(1) end"),
    ("CommentDirective", Warning, "--!nolint LocalUnusd"),
];

/// Somebody will correct a loop that never ends, so what comes after it is looked at too.
#[test]
fn looks_past_a_loop_that_never_ends() {
    let loops = "local n = 0\nwhile true do n += 1 end\nlocal on = true\nwhile on do n += 1 end\nlocal x\nprint(x.a)";
    let found = check(loops.as_bytes());
    let errors: Vec<_> = found.iter().filter(|one| one.severity == Error).map(|one| one.rule).collect();
    assert_eq!(errors, ["InfiniteLoop", "InfiniteLoop", "TypeMismatch"], "{found:#?}");
    // But nobody will correct a "return".
    let found = check(b"do return end\nlocal n = 0\nwhile true do n += 1 end");
    assert!(found.iter().all(|one| one.severity == Warning), "{found:#?}");
}

/// Correct code that looks a little like the mistakes above.
const CLEAN: &[&str] = &[
    "",
    // Nothing here is unused: other scripts can have it.
    "export local price, name = 5, 'Sword'\nexport const limit = 5\nexport function buy() return price end",
    "@native export function f() end",
    // Others can call it with something else.
    "export function go(x) if x then print(x) end end go(nil)",
    "export type Item = { name: string }\nreturn {}",
    "local export = 1\nexport += 1\nprint(export)",
    "type Bag<T = number, U... = ...number> = { read [string]: T, [\"Size\"]: number, read: string }\nreturn {} :: Bag<>",
    "local x: ((Model & Part) | nil, ...number) -> () = print\nx()",
    "local x = nil\nif x == nil then x = {} end\nprint(x.y)",
    "print('5' + 1, 'a' .. 1, #'a', #{})",
    "for _, part in workspace:GetChildren() do print(part) end",
    "for key, value in { a = 1 } do print(key, value) end",
    "local part = Instance.new('Part')\npart.Position += Vector3.new(0, 1, 0)\npart.Parent = workspace",
    "local part = Instance.new('Part')\npart.Touched:Connect(function(hit) print(hit.Name) end)",
    "local part = workspace.Map.Door\npart.Colour = 1\npart:Open()",
    "print(Vector3.new(1, 2, 3) * 2, 2 * Vector3.new())",
    "print(Enum.Material.Wood, Enum.KeyCode.E.Name, Enum.KeyCode:GetEnumItems())",
    "local Players = game:GetService('Players')\nprint(Players.LocalPlayer.Character.Humanoid.Health)",
    "function later() print(1) end\nlater()",
    "local go\nlocal function other() go() end\nfunction go() other() end\ngo()",
    "local function make() return function() end end\nworkspace.ChildAdded:Connect(make())",
    "print(string.format('%d%%', 5), ('%s'):format('x'), string.format('%s %s', table.unpack({ 1, 2 })))",
    "print(string.find('a[b', '[', 1, true), ('x'):gsub('%[(%d+)%]', '%1'))",
    "while true do\n\ttask.wait(1)\nend",
    "while true do\n\tif math.random() > 0.5 then break end\nend\nprint('done')",
    "return function(x) return x ~= x end",
    "return function(x) return not (x == 1), x and x.y or nil end",
    "return function(x) if x == 'a' or x == 'b' then return 1 end return 2 end",
    "for i = 10, 1, -1 do print(i) end",
    "return function(t) for i = #t, 1, -1 do print(i) end end",
    "local M = {}\nfunction M:go() return self end\nfunction M.new(class) return class end\nM:go()\nM.go(M)\nM:new()\nreturn M",
    "local a, b = math.modf(1.5)\nlocal c, d = nil\nprint(a, b, c, d)",
    "return function(x)\n\tif x then\n\t\terror('no')\n\tend\n\tprint(x)\nend",
    "return function()\n\terror('not made yet')\n\treturn nil\nend",
    "local _unused = 1\nfor i, _ in {} do print(i) end",
    "local success, result = pcall(function() return 1 end)\nprint(success, result)",
    "describe('x', function() it('y', function() expect(1).to.equal(1) end) end)",
    "('x'):gsub('.', print)",
    "getfenv().anything = 1\nprint(anything)",
    "--!nolint LocalUnused\nlocal x = 1",
    "--!strict\n--!nolint\nlocal x = pritn",
    "type A = { b: number }\nlocal a: A = { b = 1 }\nprint(a.b :: any, `{a.b}`)",
    "print(typeof(1) == 'Instance', type({}) == 'table')",
    // Every path returns, and so does one that can't come to its end.
    "return function(x) if x then return 1 else return 2 end end",
    "return function(x) if x then return 1 end error('no') end",
    "return function(x) while true do if x() then return 1 end task.wait() end end",
    "return function(x) if x then return end print(x) end",
    "return function(x) if x then return nil end print(x) end",
    // Whoever changes these does it on purpose.
    "local DEBUG = false\nif DEBUG then print('debug') end",
    "local on = true\nwhile on do task.wait() end",
    // Somebody may change it in the meantime.
    "local on = true\nworkspace.ChildAdded:Connect(function() on = false end)\nwhile on do task.wait() end\nprint('off')",
    "local last\nreturn function(x)\n\tif last == nil then last = x end\n\treturn last\nend",
    "local best\nfor _, x in { 1, 2 } do\n\tif best == nil or x > best then best = x end\nend\nprint(best)",
    "local x\nif math.random() > 0.5 then x = 1 end\nprint(x)",
    "while true do\n\tfor i = 1, 3 do\n\t\tif i == 2 then break end\n\tend\n\ttask.wait()\nend",
    // Roblox turned these on for everyone on 2026-12-02.
    "local function find() return workspace:FindFirstChild('x') end\nif local x = find() then print(x) elseif local y = find() then print(y) end",
    "local list = { 1, 2 }\nwhile local item: number? = table.remove(list) do\n\tprint(item)\nend",
    "if const door = workspace:FindFirstChild('Door') then print(door) else print('none') end",
    "local name = if local x = workspace:FindFirstChild('x') then x.Name elseif const y = game.Name then y else 'none'\nprint(name)",
    "local const = 1\nif const then print(const) end\nwhile const == 2 do task.wait() end",
];

#[test]
fn finds_mistakes() {
    for (rule, severity, source) in FINDS {
        let found = check(source.as_bytes());
        assert!(found.iter().any(|d| d.rule == *rule && d.severity == *severity), "{rule} in {source}: {found:#?}");
        for diagnostic in &found {
            assert!(
                diagnostic.span.start <= diagnostic.span.end && diagnostic.span.end as usize <= source.len(),
                "{source}"
            );
        }
    }
}

#[test]
fn tests_and_code_use_the_listed_rules() {
    for (rule, _) in RULES {
        assert!(FINDS.iter().any(|(tested, ..)| tested == rule), "no test for {rule}");
    }
    for (_, _, source) in FINDS {
        for diagnostic in check(source.as_bytes()) {
            assert!(RULES.iter().any(|(rule, _)| *rule == diagnostic.rule), "{} is not listed", diagnostic.rule);
        }
    }
}

#[test]
fn leaves_correct_code_alone() {
    for source in CLEAN {
        let found = check(source.as_bytes());
        assert!(found.is_empty(), "{source}: {found:#?}");
    }
}

#[test]
fn reports_every_syntax_error_at_its_place() {
    let source = "local a = \nprint(a)\nlocal function f(\nend\nlocal b = 1 +\nreturn b";
    let found = check(source.as_bytes());
    assert!(found.len() >= 2, "{found:#?}");
    assert!(found.iter().all(|d| d.rule == "Syntax" && d.severity == Error), "{found:#?}");
}

#[test]
fn long_expressions_do_not_take_exponential_time() {
    let sum = vec!["1"; 200].join(" + ");
    let text = vec!["'a'"; 200].join(" .. ");
    check(format!("print({sum}, {text}, game{})", ":GetChildren()".repeat(200)).as_bytes());
}
