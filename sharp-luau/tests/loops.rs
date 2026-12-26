//! Five kinds of loops are told apart. "Freezes" is only said if it is certain, so most of these cases look a little
//! like a loop that freezes and aren't one.

use sharp_luau::game::reasons::loops;
use sharp_luau::game::{check, Script};
use sharp_luau::loops::Kind::{self, *};

/// What stands in front of each script. The second one is another script of the same game.
const BEFORE: &str =
    "local count, list = #workspace:GetChildren(), {}\nlocal unknown = ...\nlocal Jobs = require(script.Parent.Jobs)\n";
const JOBS: &str =
    "local Jobs = {}\nfunction Jobs.run() return 1 end\nfunction Jobs.rest() task.wait(1) end\nreturn Jobs";

fn game(source: &str) -> [Script<'_>; 2] {
    let script = |name, source| Script { name: Some(name), path: Some(name), source, ..Script::default() };
    [script("Main", source), script("Jobs", JOBS)]
}

const CASES: &[(Kind, &str)] = &[
    (Freezes, "while true do count += 1 end"),
    (Freezes, "while true do print(count) end"),
    (Freezes, "repeat count += 1 until false"),
    (Freezes, "while 1 == 1 do count += 1 end"),
    (Freezes, "local on = true\nwhile on do count += 1 end"),
    // What the variables can be decides it: nothing changes "n" here, and there it only grows.
    (Freezes, "local n = 0\nwhile true do\n\tif n > 5 then task.wait() end\nend"),
    (Freezes, "local n = 0\nrepeat n -= 1 until n > 10"),
    (CanEnd, "local n = 0\nrepeat n += 1 until n > 10"),
    (Freezes, "while true do\n\tif count > 5 then continue end\n\tcount += 1\nend"),
    // This break only leaves the inner loop.
    (Freezes, "while true do\n\tfor i = 1, 3 do\n\t\tif i == count then break end\n\tend\nend"),
    // These never run.
    (Freezes, "while true do\n\tif false then task.wait() end\nend"),
    (Freezes, "local fast = true\nwhile true do\n\tif not fast then break end\n\tcount += 1\nend"),
    // Another thread waits, not this one.
    (Freezes, "while true do\n\ttask.spawn(function() task.wait(1) end)\nend"),
    (Freezes, "while true do\n\tpcall(function() count += 1 end)\nend"),
    (Freezes, "local function add() count += 1 end\nwhile true do add() end"),
    (Freezes, "while true do Jobs.run() end"),
    // No script gives this global a value.
    (Freezes, "while true do spin() end"),
    (WaitsAlways, "while true do task.wait() end"),
    (WaitsAlways, "while task.wait(1) do count += 1 end"),
    (WaitsAlways, "while true do\n\tif count > 5 then task.wait(1) else workspace.ChildAdded:Wait() end\nend"),
    (WaitsAlways, "while true do\n\tif count > 5 then return end\n\ttask.wait()\nend"),
    (WaitsAlways, "while true do\n\tpcall(function() task.wait(1) count += 1 end)\nend"),
    (WaitsAlways, "local function rest() count += 1 task.wait(1) end\nwhile true do rest() end"),
    (WaitsAlways, "while true do\n\trepeat task.wait() until count > 5\nend"),
    (WaitsSometimes, "while true do\n\tif count > 5 then task.wait() end\nend"),
    (WaitsSometimes, "while true do\n\tlocal ok = count > 5 and task.wait()\nend"),
    (WaitsSometimes, "while true do\n\tfor _, part in list do task.wait() end\nend"),
    (WaitsSometimes, "while true do\n\tif count > 5 then continue end\n\ttask.wait()\nend"),
    (CanEnd, "while count < 5 do count += 1 end"),
    (CanEnd, "while true do\n\tcount += 1\n\tif count > 5 then break end\nend"),
    (CanEnd, "while true do\n\tif count > 5 then error('no') end\nend"),
    (CanEnd, "while true do\n\tassert(count < 5)\n\tcount += 1\nend"),
    (CanEnd, ";(function()\n\twhile true do\n\t\tif count > 5 then return end\n\t\tcount += 1\n\tend\nend)()"),
    (CanEnd, "repeat count += 1 until count > 5"),
    (CanEnd, "while true do\n\tcount += 1\n\tif count > 5 then break end\n\tif count > 3 then task.wait() end\nend"),
    // Somebody else can end it.
    (CanEnd, "local on = true\nworkspace.ChildAdded:Connect(function() on = false end)\nwhile on do count += 1 end"),
    (CallsUnknown, "while true do unknown() end"),
    (CallsUnknown, "while true do list[count]() end"),
    (CallsUnknown, "while true do unknown:step() end"),
    (CallsUnknown, "while true do pcall(unknown) end"),
    (CallsUnknown, "while true do\n\tif count > 5 then unknown() end\nend"),
    (CallsUnknown, "while true do Jobs.rest() end"),
    (CallsUnknown, "while true do Jobs.check(count) end"),
    (CallsUnknown, "while true do Jobs.each(unknown) end"),
    (CallsUnknown, "spin = unknown\nwhile true do spin() end"),
    (CallsUnknown, "while true do workspace.Step:Invoke() end"),
    // What it calls can stop with an error, which ends the loop too.
    (
        CallsUnknown,
        "local function add()\n\tcount += 1\n\tif count > 5 then error('full') end\nend\nwhile true do add() end",
    ),
    (CallsUnknown, "local function maybe()\n\tif count > 5 then task.wait() end\nend\nwhile true do maybe() end"),
];

#[test]
fn each_loop_has_its_kind() {
    for (wanted, source) in CASES {
        let source = format!("{BEFORE}{source}");
        // The first loop, which is around the others.
        let first = loops(&game(&source)).first().map(|(_, _, kind)| *kind);
        assert_eq!(first, Some(*wanted), "{source}");
    }
}

#[test]
fn only_a_certain_freeze_is_reported() {
    for (kind, source) in CASES {
        let source = format!("{BEFORE}{source}");
        let found = check(&game(&source), &[]);
        let is_reported = found.iter().any(|one| one.rule.name == "freezing-loop");
        assert_eq!(is_reported, *kind == Freezes, "{source}");
    }
}

#[test]
fn there_are_cases_for_each_kind() {
    for kind in Kind::ALL {
        assert!(CASES.iter().filter(|(wanted, _)| *wanted == kind).count() >= 4, "{kind:?}");
    }
}
