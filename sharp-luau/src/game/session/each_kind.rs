//! For each kind of fact, a game in which one change makes another script ask again for that reason and no other. So each
//! of them has to be noted: with one left out, a finding here comes or goes too late.

use super::super::whole::*;
use super::*;
use crate::game::check;

/// What the last change was.
#[derive(Default)]
pub struct Last {
    cells: Set<Cell>,
    /// The scripts that didn't change and have to be checked again, with the kinds of facts that this is for.
    why: Vec<(usize, Kinds)>,
}

impl Index<'_> {
    pub fn note(&mut self, cells: &Set<Cell>) {
        let why = |entry: &Entry| {
            let same = kinds(entry.asked.iter().filter(|cell| cells.contains(cell)));
            (!entry.is_due && same != 0).then_some((entry.item.number, same))
        };
        self.last = Last { cells: cells.clone(), why: self.entries.iter().filter_map(why).collect() };
    }
}

/// In the order of their bits.
const NAMES: [&str; 30] = [
    "NAMED",
    "FUNCTION",
    "FUNCTIONS",
    "WHOLE",
    "ANY_CASE",
    "CHILDREN",
    "HEAD",
    "SIBLING",
    "INSIDE",
    "READERS",
    "LISTENERS",
    "REGISTRAR",
    "REQUIRED",
    "BEFORE",
    "DISPATCH",
    "REDUCERS",
    "NUMBER",
    "CLOSES",
    "PROTECTED",
    "GIVES",
    "PATCHED",
    "HEARD",
    "MENTIONED",
    "TEXT",
    "HANDED",
    "LOADS",
    "DOES",
    "SAFE",
    "KNOT",
    "METHODS",
];

fn names(kinds: Kinds) -> String {
    let all = NAMES.iter().enumerate().filter(|(bit, _)| kinds >> bit & 1 == 1).map(|(_, name)| *name);
    all.collect::<Vec<_>>().join(" ")
}

/// What happens to the second script of a game.
enum Change {
    /// This part of its text becomes that.
    Text(&'static str, &'static str),
    Name(&'static str),
    /// Nothing happens to it. A value object with this name holds an asset number.
    Number(&'static str),
}
use Change::{Name, Number, Text};

struct Case {
    kind: Kinds,
    /// The rule that finds something in the first script, either before or after the change.
    rule: &'static str,
    scripts: &'static [(&'static str, &'static str)],
    change: Change,
    /// Which scripts are checked again because of others, and for which kinds of facts.
    why: &'static [(usize, Kinds)],
    /// Whether the steps before the checks have to run again.
    is_connected: bool,
}

const CASES: &[Case] = &[
    Case {
        kind: NAMED,
        rule: "unfiltered-text",
        scripts: &[("First", "script.Say.OnServerEvent:Connect(function(player, words)\n\tscript.Parent.Board:post(words)\nend)"), ("Notes", "local Notes = {}\nfunction Notes:post(words)\n\tprint(words)\nend\nreturn Notes")],
        change: Text("print(words)", "workspace.Sign.Label.Text = words"),
        why: &[(1, NAMED)],
        is_connected: true,
    },
    Case {
        kind: FUNCTION,
        rule: "unfiltered-text",
        scripts: &[("First", "local Relay = require(script.Parent.Relay)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tRelay.send(words)\nend)"), ("Relay", "local Relay = {}\nfunction Relay.send(words)\n\tprint(words)\nend\nreturn Relay")],
        change: Text("print(words)", "workspace.Sign.Label.Text = words"),
        why: &[(1, FUNCTION)],
        is_connected: true,
    },
    Case {
        kind: FUNCTIONS,
        rule: "unfiltered-text",
        scripts: &[("First", "local Acts = require(script.Parent.Acts)\nscript.Do.OnServerEvent:Connect(function(player, what, words)\n\tActs[what](words)\nend)"), ("Acts", "local Acts = {}\nfunction Acts.one(words)\n\tprint(words)\nend\n-- more\nreturn Acts")],
        change: Text("-- more", "function Acts.two(words)\n\tworkspace.Sign.Label.Text = words\nend"),
        why: &[(1, FUNCTIONS)],
        is_connected: true,
    },
    Case {
        kind: WHOLE,
        rule: "unfiltered-text",
        scripts: &[("First", "local show = require(script.Parent.Show)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tshow(words)\nend)"), ("Show", "return function(words)\n\tprint(words)\nend")],
        change: Text("print(words)", "workspace.Sign.Label.Text = words"),
        why: &[(1, WHOLE)],
        is_connected: true,
    },
    Case {
        kind: ANY_CASE,
        rule: "unfiltered-text",
        scripts: &[("First", "script.Say.OnServerEvent:Connect(function(player, words)\n\tlocal pet = workspace.Pet\n\tpet:rename(words)\nend)"), ("Cat", "local Pet = {}\nfunction Pet:rename(words)\n\tworkspace.Sign.Label.Text = words\nend\nreturn Pet"), ("Dog", "local Dog = {}\nfunction Dog:rename(words)\n\tprint(words)\nend\nreturn Dog")],
        change: Name("Pet"),
        why: &[(1, ANY_CASE)],
        is_connected: true,
    },
    Case {
        kind: CHILDREN,
        rule: "unfiltered-text",
        scripts: &[("First", "local Base = {}\nBase.__index = Base\nfunction Base:put(words)\n\tprint(words)\nend\nfunction Base:start()\n\tscript.Say.OnServerEvent:Connect(function(player, words)\n\t\tself:put(words)\n\tend)\nend\nreturn Base"), ("Child", "local Base = require(script.Parent.First)\nlocal Child = setmetatable({}, {})\nfunction Child:put(words)\n\tworkspace.Sign.Label.Text = words\nend\nreturn Child")],
        change: Text("setmetatable({}, {})", "setmetatable({}, { __index = Base })"),
        why: &[(1, CHILDREN)],
        is_connected: true,
    },
    Case {
        kind: HEAD,
        rule: "no-minute-limit",
        scripts: &[("First", "local Hub = require(script.Parent.Hub)\nHub.on(\"Say\", function(player, words)\n\tlocal clean = game.TextService:FilterStringAsync(words, player.UserId)\n\tworkspace.Sign.Label.Text = clean:GetNonChatStringForBroadcastAsync()\nend)"), ("Hub", "local Hub = {}\nlocal handlers, before = {}, {}\nfunction Hub.on(name, handler)\n\thandlers[name] = handler\nend\nfunction Hub.use(first)\n\ttable.insert(before, first)\nend\nscript.Hub.OnServerEvent:Connect(function(player, name, ...)\n\tif os.clock() - last < 60 then return end\n\thandlers[name](player, ...)\nend)\nreturn Hub")],
        change: Text("if os.clock() - last < 60 then return end", ""),
        why: &[(1, HEAD)],
        is_connected: true,
    },
    Case {
        kind: SIBLING,
        rule: "unfiltered-text",
        scripts: &[("First", "local Relay = require(script.Parent.Relay)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tRelay.send(words)\nend)"), ("Relay", "local Relay = {}\nlocal function put(words)\n\tprint(words)\nend\nfunction Relay.send(words)\n\tput(words)\nend\nreturn Relay")],
        change: Text("print(words)", "workspace.Sign.Label.Text = words"),
        why: &[(1, SIBLING)],
        is_connected: true,
    },
    Case {
        kind: INSIDE,
        rule: "client-amount",
        scripts: &[("First", "local Relay = require(script.Parent.Relay)\nscript.Pay.OnServerEvent:Connect(function(player, amount)\n\tif amount > 100 then return end\n\tRelay.keep(amount * 2)\nend)"), ("Relay", "local Relay = {}\nlocal saved = {}\nfunction Relay.keep(amount)\n\tsaved.price = amount\nend\nfunction Relay.pay(player)\n\tplayer.leaderstats.Cash.Value += saved.price\nend\nreturn Relay")],
        change: Text("+=", "-="),
        why: &[(1, INSIDE)],
        is_connected: false,
    },
    Case {
        kind: INSIDE,
        rule: "client-amount",
        scripts: &[("First", "local Relay = require(script.Parent.Relay)\nscript.Pay.OnServerEvent:Connect(function(player, amount)\n\tif amount > 100 then return end\n\tRelay.tell(tonumber(amount) * 2)\nend)"), ("Relay", "local Relay = {}\nfunction Relay.tell(amount)\n\tworkspace.Paid:Fire(amount)\nend\nworkspace.Paid.Event:Connect(function(amount)\n\tworkspace.Bank.Cash.Value += amount\nend)\nreturn Relay")],
        change: Text("+=", "-="),
        why: &[(1, INSIDE)],
        is_connected: true,
    },
    Case {
        kind: READERS,
        rule: "unfiltered-text",
        scripts: &[("First", "script.Say.OnServerEvent:Connect(function(player, words)\n\tscript.GuildSlogan.Value = words\nend)"), ("Signs", "local slogan = workspace.GuildSlogan\nlocal title = slogan.Value")],
        change: Text("local title =", "workspace.Sign.Label.Text ="),
        why: &[(1, READERS)],
        is_connected: false,
    },
    Case {
        kind: LISTENERS,
        rule: "unfiltered-text",
        scripts: &[("First", "script.Say.OnServerEvent:Connect(function(player, words)\n\tworkspace.Said:Fire(words)\nend)"), ("Signs", "workspace.Said.Event:Connect(function(words)\n\tprint(words)\nend)")],
        change: Text("print(words)", "workspace.Sign.Label.Text = words"),
        why: &[(1, LISTENERS)],
        is_connected: true,
    },
    Case {
        kind: REGISTRAR,
        rule: "unfiltered-text",
        scripts: &[("First", "local Hub = require(script.Parent.Hub)\nHub.on(\"Say\", function(player, words)\n\tworkspace.Sign.Label.Text = words\nend)"), ("Hub", "local Hub = {}\nlocal handlers, before = {}, {}\nfunction Hub.on(name, handler)\n\thandlers[name] = handler\nend\nfunction Hub.use(first)\n\ttable.insert(before, first)\nend\nscript.Hub.OnServerEvent:Connect(function(player, name, ...)\n\tprint(name)\nend)\nreturn Hub")],
        change: Text("print(name)", "handlers[name](player, ...)"),
        why: &[(1, FUNCTION | REGISTRAR)],
        is_connected: true,
    },
    Case {
        kind: REQUIRED,
        rule: "client-kick",
        scripts: &[("First", "return {\n\tRun = function(player, target)\n\t\ttarget:Kick(\"Bye\")\n\tend,\n}"), ("Loader", "local commands = {}\nfor _, module in script:GetChildren() do\n\tcommands[module.Name] = require(module)\nend\nscript.Run.OnServerEvent:Connect(function(player, name, ...)\n\tcommands[name].Run(player, ...)\nend)\nlocal First = script.Parent.First")],
        change: Text("= script.Parent.First", "= require(script.Parent.First)"),
        why: &[(1, REQUIRED)],
        is_connected: true,
    },
    Case {
        kind: BEFORE,
        rule: "no-minute-limit",
        scripts: &[("First", "local Hub = require(script.Parent.Hub)\nHub.on(\"Say\", function(player, words)\n\tlocal clean = game.TextService:FilterStringAsync(words, player.UserId)\n\tworkspace.Sign.Label.Text = clean:GetNonChatStringForBroadcastAsync()\nend)"), ("Limits", "local Hub = require(script.Parent.Hub)\nlocal last = 0\nprint(function(player)\n\tif os.clock() - last < 60 then return false end\n\tlast = os.clock()\nend)"), ("Hub", "local Hub = {}\nlocal handlers, before = {}, {}\nfunction Hub.on(name, handler)\n\thandlers[name] = handler\nend\nfunction Hub.use(first)\n\ttable.insert(before, first)\nend\nscript.Hub.OnServerEvent:Connect(function(player, name, ...)\n\thandlers[name](player, ...)\nend)\nreturn Hub")],
        change: Text("print(", "Hub.use("),
        why: &[(1, BEFORE), (3, BEFORE)],
        is_connected: true,
    },
    Case {
        kind: DISPATCH,
        rule: "client-kick",
        scripts: &[("First", "return {\n\tRun = function(player, target)\n\t\ttarget:Kick(\"Bye\")\n\tend,\n}"), ("Loader", "local commands = {}\nfor _, module in script:GetChildren() do\n\tcommands[module.Name] = require(module)\nend\nscript.Run.OnServerEvent:Connect(function(player, name, ...)\n\tcommands[name].Stop(player, ...)\nend)")],
        change: Text(".Stop(", ".Run("),
        why: &[(1, DISPATCH), (7, DISPATCH), (8, DISPATCH), (9, DISPATCH), (10, DISPATCH), (11, DISPATCH)],
        is_connected: true,
    },
    Case {
        kind: REDUCERS,
        rule: "unfiltered-text",
        scripts: &[("First", "local store = require(script.Parent.Store)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tstore:dispatch({ type = \"say\", text = words })\nend)"), ("Signs", "local function keep(state, action)\n\treturn state\nend\nreturn function(data, action)\n\tworkspace.Sign.Label.Text = action.text\n\treturn data\nend")],
        change: Text("(data,", "(state,"),
        why: &[(1, REDUCERS)],
        is_connected: true,
    },
    Case {
        kind: NUMBER,
        rule: "hidden-code",
        scripts: &[("First", "local id = script.Setup\nrequire(id.Value)")],
        change: Number("id"),
        why: &[(1, NUMBER)],
        is_connected: false,
    },
    Case {
        kind: CLOSES,
        rule: "no-shutdown-save",
        scripts: &[("First", "local store = game:GetService(\"DataStoreService\"):GetDataStore(\"Coins\")\ngame.Players.PlayerRemoving:Connect(function(player)\n\tpcall(function()\n\t\tstore:SetAsync(player.UserId, 5)\n\tend)\nend)"), ("Closing", "print(1)")],
        change: Text("print(1)", "game:BindToClose(function()\n\ttask.wait(5)\nend)"),
        why: &[(1, CLOSES), (7, CLOSES), (8, CLOSES), (9, CLOSES), (10, CLOSES), (11, CLOSES)],
        is_connected: true,
    },
    Case {
        kind: PROTECTED,
        rule: "unprotected-save",
        scripts: &[("First", "local Saves = {}\nlocal store = game:GetService(\"DataStoreService\"):GetDataStore(\"Coins\")\nfunction Saves.write(player)\n\tstore:SetAsync(player.UserId, 5)\nend\nreturn Saves"), ("Caller", "local Saves = script.Parent.First\ntask.spawn(function()\n\tSaves.write(game.Players:GetPlayers()[1])\nend)")],
        change: Text("task.spawn(", "pcall("),
        why: &[(1, PROTECTED)],
        is_connected: true,
    },
    Case {
        kind: GIVES,
        rule: "missing-function",
        scripts: &[("First", "local Tool = require(script.Parent.Tool)\nTool.extra(5)"), ("Tool", "local Tool = {}\nreturn Tool")],
        change: Text("local Tool = {}", "local Tool = {}\nTool.extra = print"),
        why: &[(1, GIVES)],
        is_connected: true,
    },
    Case {
        kind: PATCHED,
        rule: "missing-function",
        scripts: &[("First", "local Tool = require(script.Parent.Tool)\nTool.extra(5)"), ("Patch", "local Tool = require(script.Parent.Tool)\nprint(Tool.extra)"), ("Tool", "local Tool = {}\nreturn Tool")],
        change: Text("print(Tool.extra)", "Tool.extra = print"),
        why: &[(1, PATCHED)],
        is_connected: true,
    },
    Case {
        kind: HEARD,
        rule: "unheard-remote",
        scripts: &[("First", "game.ReplicatedStorage.Ping:FireServer(5)"), ("Signs", "for _, remote in game.ReplicatedStorage:GetChildren() do\n\tprint(remote)\nend")],
        change: Text("print(remote)", "remote.OnServerEvent:Connect(print)"),
        why: &[(1, HEARD)],
        is_connected: false,
    },
    Case {
        kind: MENTIONED,
        rule: "unheard-remote",
        scripts: &[("First", "game.ReplicatedStorage.Ping:FireServer(5)"), ("Signs", "print(game.ReplicatedStorage.Name)")],
        change: Text("ReplicatedStorage.Name", "ReplicatedStorage.Ping.Name"),
        why: &[(1, MENTIONED)],
        is_connected: false,
    },
    Case {
        kind: TEXT,
        rule: "unfiltered-text",
        scripts: &[("First", "script.Say.OnServerEvent:Connect(function(player, words)\n\tworkspace.Said:Fire(words)\nend)"), ("Signs", "workspace.Said.Event:Connect(function(words)\n\tworkspace.Sign.Label.Text = words\nend)")],
        change: Text("workspace.Said", "-- a note\nworkspace.Said"),
        why: &[(1, TEXT)],
        is_connected: false,
    },
    Case {
        kind: SAFE,
        rule: "unprotected-save",
        scripts: &[("First", "local Saves = {}\nlocal store = game:GetService(\"DataStoreService\"):GetDataStore(\"Coins\")\nfunction Saves.write(player)\n\tstore:SetAsync(player.UserId, 5)\nend\nreturn Saves"), ("Caller", "local Middle = require(script.Parent.Middle)\nprint(Middle.go)"), ("Middle", "local Middle = {}\nlocal Saves = require(script.Parent.First)\nfunction Middle.go()\n\tSaves.write(game.Players:GetPlayers()[1])\nend\nreturn Middle")],
        change: Text("print(", "pcall("),
        why: &[(1, SAFE), (3, FUNCTION)],
        is_connected: true,
    },
    Case {
        kind: KNOT,
        rule: "load-loop",
        scripts: &[("First", "local Next = require(script.Parent.Middle)\nreturn {}"), ("Last", "return {}"), ("Middle", "local Next = require(script.Parent.Last)\nreturn {}")],
        change: Text("return", "local Next = require(script.Parent.First)\nreturn"),
        why: &[(1, KNOT), (3, KNOT)],
        is_connected: true,
    },
    Case {
        kind: METHODS,
        rule: "wrong-call",
        scripts: &[("First", "local profile = workspace.Profiles:FindFirstChild(\"One\")\nprofile.Release()"), ("Door", "local Door = {}\nfunction Door.Release()\n\tprint(1)\nend\nreturn Door"), ("Profile", "local Profile = {}\nfunction Profile:Release()\n\tself.open = false\nend\nreturn Profile")],
        change: Text("Door.Release", "Door:Release"),
        why: &[(1, METHODS)],
        is_connected: true,
    },
    Case {
        kind: HANDED,
        rule: "unprotected-save",
        scripts: &[("First", "local Saves = {}\nlocal store = game:GetService(\"DataStoreService\"):GetDataStore(\"Coins\")\nfunction Saves.write(player)\n\tstore:SetAsync(player.UserId, 5)\nend\nreturn Saves"), ("Caller", "local Middle = require(script.Parent.Middle)\nprint(Middle.go, warn)"), ("Middle", "local Middle = {}\nlocal Saves = require(script.Parent.First)\nfunction Middle.go()\n\tSaves.write(game.Players:GetPlayers()[1])\nend\nreturn Middle")],
        change: Text("print(", "xpcall("),
        why: &[(1, SAFE), (3, FUNCTION)],
        is_connected: true,
    },
    Case {
        kind: LOADS,
        rule: "load-loop",
        scripts: &[("First", "local Next = require(script.Parent.Middle)\nreturn {}"), ("Last", "local Next = script.Parent.First\nreturn {}"), ("Middle", "local Next = require(script.Parent.Last)\nreturn {}")],
        change: Text("= script.Parent.First", "= require(script.Parent.First)"),
        why: &[(1, KNOT), (3, KNOT)],
        is_connected: true,
    },
    Case {
        kind: DOES,
        rule: "no-minute-limit",
        scripts: &[("First", "local Relay = require(script.Parent.Relay)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tworkspace.Sign.Label.Text = Relay.tidy(words)\nend)"), ("Deep", "local Deep = {}\nfunction Deep.filter(words)\n\treturn words\nend\nreturn Deep"), ("Relay", "local Relay = {}\nlocal Deep = require(script.Parent.Deep)\nfunction Relay.tidy(words)\n\treturn Deep.filter(words)\nend\nreturn Relay")],
        change: Text("return words", "return game.TextService:FilterStringAsync(words, 1):GetNonChatStringForBroadcastAsync()"),
        why: &[(1, FUNCTION), (3, FUNCTION)],
        is_connected: true,
    },
];

fn item(number: usize, name: &str, source: &str) -> Item {
    Item { number, name: name.into(), path: name.into(), source: source.into(), runs: Runs::default() }
}

/// The rules of the findings, with the places they show.
fn told(findings: &[Finding], number: impl Fn(usize) -> usize) -> Vec<String> {
    let place = |place: &crate::game::Place| format!("{}:{}", number(place.script), place.line);
    let tell = |found: &Finding| {
        let way: Vec<String> = found.path.iter().map(place).collect();
        format!("{} {} {way:?} {}", found.rule.name, place(&found.place), found.todo)
    };
    findings.iter().map(tell).collect()
}

fn script(item: &Item) -> Script<'_> {
    Script { name: Some(&item.name), path: Some(&item.path), source: &item.source, runs: item.runs }
}

/// Checks what is there now, and compares it with a complete check.
fn check_both(index: &mut Index, items: &[Item], numbers: &[&str], what: &str) -> Answer {
    let names = numbers.iter().map(|name| (*name).to_owned()).collect();
    let answer = index.check(items.to_vec(), names, &Arc::default()).ok().expect("nobody stops it");
    let scripts: Vec<Script> = items.iter().map(script).collect();
    let fresh = check(&scripts, numbers);
    assert_eq!(told(&answer.findings, |number| number), told(&fresh, |at| items[at].number), "{what}");
    answer
}

#[test]
fn a_change_of_one_kind_of_fact_does_again_what_reads_it() {
    let mut alone = 0;
    for case in CASES {
        let what = names(case.kind);
        let texts = Texts::new(100);
        let mut index = Index::new(&texts);
        let scripts = case.scripts.iter().zip(1..);
        let mut items: Vec<Item> = scripts.map(|((name, source), number)| item(number, name, source)).collect();
        // With so few scripts most changes would lead to a complete check.
        items.extend((7..12).map(|number| item(number, &format!("Extra{number}"), "return 1")));
        let before = check_both(&mut index, &items, &[], &what);
        let mut numbers = Vec::new();
        match case.change {
            Text(from, to) => {
                let changed = items[1].source.replacen(from, to, 1);
                assert_ne!(changed, *items[1].source, "{what}: nothing to replace");
                items[1].source = changed.into();
            }
            Name(name) => items[1].name = name.into(),
            Number(name) => numbers.push(name),
        }
        let after = check_both(&mut index, &items, &numbers, &what);
        let found = |answer: &Answer| -> Vec<Finding> {
            let first = |found: &&Finding| found.place.script == 1 && found.rule.name == case.rule;
            answer.findings.iter().filter(first).cloned().collect()
        };
        let [before, after_it] = [found(&before), found(&after)].map(|all| told(&all, |number| number));
        assert_ne!(before, after_it, "{what}: {} is the same as before", case.rule);

        let show = |why: &[(usize, Kinds)]| -> Vec<String> {
            why.iter().map(|(number, kinds)| format!("{number}: {}", names(*kinds))).collect()
        };
        assert_eq!(show(&index.last.why), show(case.why), "{what}: who is checked again, and why");
        let is_different = kinds(&index.last.cells) & case.kind != 0;
        assert!(is_different || case.kind == DOES, "{what} is no different");
        let counts = after.counts;
        assert_eq!((counts.is_complete, counts.is_connected), (false, case.is_connected), "{what}");
        assert_eq!(counts.invalidated, case.why.len(), "{what}");
        assert_eq!(counts.parsed, usize::from(!matches!(case.change, Number(_))) + case.why.len(), "{what}");
        if case.why.contains(&(1, case.kind)) {
            alone |= case.kind;
        }
    }
    // Loads and what a function does are never noted. Whoever depends on them asks for what the steps before make of them.
    // Whoever calls something that could be a registrar also asks for the function itself, in `check_raw_saves`.
    let missing = CHECK.reads() & !(LOADS | DOES | REGISTRAR) & !alone;
    assert_eq!(names(missing), "", "no game in which this is the only reason");
    let all = CASES.iter().fold(0, |all, case| all | case.kind);
    assert_eq!(all.count_ones(), 30, "every kind has a game");
}
