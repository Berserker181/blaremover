//! Measures the checker with made-up games. `node tests/run.mjs bench` runs all of it, each measurement in a program
//! of its own, so that the memory of one doesn't count for the next. Each result is one line of JSON.
//!
//!     cargo bench --bench checker -- size 2000

use std::sync::Arc;
use std::time::{Duration, Instant};

use sharp_luau::budget::Budget;
use sharp_luau::game::session::{Item, Session};
use sharp_luau::game::side::Runs;
use sharp_luau::game::timings;
use sharp_luau::game::{check, check_fixes, Script};
use sharp_luau::json::{map, Json};
use sharp_luau::server::Server;

type Game = Vec<(String, String)>;

const LOOP: &str = "while true do\n\tscript.Parent.CFrame *= CFrame.Angles(0, 1, 0)\nend";

/// A number from Linux about the memory of this program, in MB. Other systems don't have it.
fn memory(what: &str) -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with(what))?;
    Some(line.split_whitespace().nth(1)?.parse::<f64>().ok()? / 1024.0)
}

fn shown(value: Option<f64>) -> String {
    value.map_or("null".into(), |value| format!("{value:.1}"))
}

/// A module that needs the next one, with a remote and 12 functions. The last one needs a module that isn't there.
fn module(number: usize) -> String {
    let next = number + 1;
    let mut text = format!(
        "local Module{number} = {{}}\nlocal Other = require(script.Parent.Module{next})\n\
         local Players = game:GetService(\"Players\")\nlocal PRICES, buy = {{}}, script.Buy{number}\n"
    );
    for step in 1..=12 {
        text += &format!(
            "function Module{number}.step{step}(player, value)
	local total = if value > {step} then value * 2 else 0
	for index, item in ipairs(player.Backpack:GetChildren()) do
		if item.Name == \"Tool{step}\" and total < 100 then
			total += index
		elseif item:IsA(\"Folder\") then
			Other.step{step}(player, total)
		end
	end
	return {{ total = total, name = \"step{step}\" }}
end
"
        );
    }
    text + &format!(
        "buy.OnServerEvent:Connect(function(player, id)\n\tModule{number}.step1(player, PRICES[id])\nend)\nreturn Module{number}"
    )
}

fn game(size: usize) -> Game {
    (1..=size).map(|number| (format!("Module{number}"), module(number))).collect()
}

fn scripts(game: &Game) -> Vec<Script<'_>> {
    game.iter()
        .map(|(name, source)| Script { name: Some(name), path: Some(name), source, ..Script::default() })
        .collect()
}

/// The middle one of a few times, in milliseconds, and the last result.
fn measure<T>(rounds: usize, work: impl FnMut(usize) -> T) -> (f64, T) {
    let (times, last) = measure_all(rounds, work);
    (times[times.len() / 2], last)
}
/// All times, the shortest first, and the last result.
fn measure_all<T>(rounds: usize, mut work: impl FnMut(usize) -> T) -> (Vec<f64>, T) {
    let mut times = Vec::new();
    let mut last = None;
    for round in 0..rounds {
        let started = Instant::now();
        last = Some(work(round));
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    (times, last.expect("at least one round"))
}

fn say(name: &str, n: usize, ms: f64, findings: usize) {
    let peak = shown(memory("VmHWM"));
    println!("{{\"name\":\"{name}\",\"n\":{n},\"ms\":{ms:.1},\"findings\":{findings},\"peak_mb\":{peak}}}");
}

fn size(n: usize) {
    let game = game(n);
    let scripts = scripts(&game);
    let (ms, found) = measure(if n > 5000 { 3 } else { 5 }, |_| check(&scripts, &[]).len());
    say("whole check", n, ms, found);
}

/// Asks the server, as the plugin does.
fn ask(server: &Server, path: &str, body: &Json) -> Json {
    server.answer(path, &body.to_string(), |_| ()).unwrap_or_else(|(status, why)| panic!("{path}: {status} {why}"))
}

fn send(server: &Server, name: &Json, game: &[(String, String)], first: usize) {
    send_inside(server, name, game, first, &|_| 0);
}

/// `parent` gives the number of what a script is inside of, for the number of the script.
fn send_inside(server: &Server, name: &Json, game: &[(String, String)], first: usize, parent: &dyn Fn(usize) -> usize) {
    let script = |(index, (name, source)): (usize, &(String, String))| {
        let name = name.as_str();
        map([
            ("id", (first + index).into()),
            ("name", name.into()),
            ("class", "ModuleScript".into()),
            ("parent", parent(first + index).into()),
            ("text", source.len().into()),
            ("source", source.as_str().into()),
        ])
    };
    let scripts = game.iter().enumerate().map(script).collect();
    let service = map([("id", 0.into()), ("name", "Game".into()), ("class", "ReplicatedStorage".into())]);
    let body = [("check", name.clone()), ("scripts", Json::List(scripts)), ("objects", Json::List(vec![service]))];
    ask(server, "/scripts", &map(body));
}

fn checked(server: &Server, name: &Json) -> Json {
    let empty = || Json::List(Vec::new());
    ask(server, "/check", &map([("check", name.clone()), ("numbers", empty()), ("items", empty())]))
}
fn answer(server: &Server, name: &Json) -> usize {
    checked(server, name).get("findings").and_then(Json::list).expect("findings").len()
}

fn open(server: &Server, game: &Game) -> Json {
    let name = ask(server, "/start", &map([("protocol", 4.into())])).get("check").expect("a name").clone();
    for (index, part) in game.chunks(60).enumerate() {
        send(server, &name, part, index * 60 + 1);
    }
    name
}

/// One script changes, and the server is asked again. `kind` is what changes in it. The first time is measured too,
/// and at the end how much of the work was left out.
fn edit(n: usize, kind: &str) {
    let mut game = game(n);
    let server = Server::default();
    let name = open(&server, &game);
    let (first, _) = measure(1, |_| answer(&server, &name));
    let (times, last) = measure_all(40, |round| {
        let at = (n / 2 + round * 7) % n;
        let text = module(at + 1);
        game[at].1 = match kind {
            "edit" => format!("{text}\n-- {round}"),
            "change inside a function" => text.replace("value * 2", &format!("value * {}", round + 3)),
            // Whoever calls it has to know whether it filters now.
            "change that others notice" => {
                text.replace("total += index", "total += #game.TextService:FilterStringAsync(item.Name, 1)")
            }
            _ => panic!("unknown: {kind}"),
        };
        send(&server, &name, &game[at..=at], at + 1);
        checked(&server, &name)
    });
    let work = last.get("work").expect("what it did");
    let count = |what: &str| work.get(what).and_then(Json::index).expect("a number");
    let article = if kind == "edit" { "an" } else { "a" };
    let of = |part: usize| times[(times.len() * part / 100).min(times.len() - 1)];
    println!(
        "{{\"name\":\"after {article} {kind}\",\"n\":{n},\"ms\":{:.1},\"p95_ms\":{:.1},\"first_ms\":{first:.1},\"parsed\":{},\"checked\":{},\"reused\":{},\"kept_mb\":{},\"peak_mb\":{}}}",
        of(50),
        of(95),
        count("parsed"),
        count("checked"),
        count("reused"),
        count("memory") >> 20,
        shown(memory("VmHWM")),
    );
}

/// A module with constants and pure functions, that uses those of the module before it.
fn calculating(number: usize, price: usize) -> String {
    let before = number.max(2) - 1;
    format!(
        "local Before = require(script.Parent.Module{before})\nlocal Shop = {{ Price = {price}, Tax = 0.5, Names = {{ \"Axe\", \"Bow\" }} }}\n\
         local STEP = Shop.Price // 7 + 2\n\
         function Shop.cost(count: number)\n\tlocal sum = 0\n\tfor index = 1, count do\n\t\tsum += index * STEP\n\tend\n\treturn math.floor(sum * (1 + Shop.Tax))\nend\n\
         function Shop.label(name: string)\n\treturn string.upper(name) .. \":\" .. string.format(\"%05d\", STEP)\nend\n\
         local TOTAL = Shop.cost(5) + Before.Price * 2\nlocal LABEL = Shop.label(\"axe\") .. #Shop.Names\n\
         print(TOTAL, LABEL, Before.Price + Shop.Price, #LABEL)\n{}",
        module(number).replace(&format!("return Module{number}"), "return Shop")
    )
}

/// The first check and the ones after small edits, with each setting of the interpreter: how much time does it cost?
fn modes(n: usize, mode: &str, kind: &str) {
    let mut game = game(n);
    let text = |number, round: usize| match kind {
        "ordinary" => module(number) + &format!("\n-- {round}"),
        // The modules that read the price have to be looked at again too.
        "calculations" => calculating(number, 100 + round),
        _ => panic!("unknown: {kind}"),
    };
    for (index, (_, source)) in game.iter_mut().enumerate() {
        *source = text(index + 1, 0);
    }
    let server = Server::default();
    let name = open(&server, &game);
    let check = || {
        let empty = || Json::List(Vec::new());
        let body = [("check", name.clone()), ("numbers", empty()), ("items", empty()), ("interpreter", mode.into())];
        ask(&server, "/check", &map(body))
    };
    let count = |answer: &Json, what: &str| {
        answer.get("work").and_then(|work| work.get(what)).and_then(Json::index).expect("a number")
    };
    let (first, answer) = measure(1, |_| check());
    let worked_out = count(&answer, "workedOut");
    let (times, last) = measure_all(40, |round| {
        let at = (n / 2 + round * 7) % n;
        game[at].1 = text(at + 1, round + 1);
        send(&server, &name, &game[at..=at], at + 1);
        check()
    });
    println!(
        "{{\"name\":\"{mode}, {kind}\",\"n\":{n},\"first_ms\":{first:.1},\"ms\":{:.1},\"p95_ms\":{:.1},\"worked_out\":{worked_out},\"checked\":{},\"peak_mb\":{}}}",
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        count(&last, "checked"),
        shown(memory("VmHWM")),
    );
}

/// Many scripts with the same text come into a small game that was checked before, as a pasted model full of copies.
fn copies(n: usize) {
    let text = "local part = script.Parent\npart.Touched:Connect(function(hit)\n\tprint(hit.Name)\nend)\n".repeat(10);
    let copies: Game = (1..=n).map(|number| (format!("S{number}"), text.clone())).collect();
    let few = game(25);
    let (mut times, mut found) = (Vec::new(), 0);
    for _ in 0..3 {
        let server = Server::default();
        let name = open(&server, &few);
        answer(&server, &name);
        for (index, part) in copies.chunks(60).enumerate() {
            send(&server, &name, part, 100 + index * 60);
        }
        let (ms, last) = measure(1, |_| answer(&server, &name));
        times.push(ms);
        found = last;
    }
    times.sort_by(f64::total_cmp);
    say("copies come in", n, times[1], found);
}

/// One line is lost in one script after the other, in a real project. `list` has lines of "project TAB full name of the
/// script TAB file", as for `examples/findings.rs`.
fn lost_lines(list: &str, project: &str) {
    let list = std::fs::read_to_string(list).expect("the list");
    let lines = list.lines().map(|line| line.split('\t').collect::<Vec<_>>()).filter(|line| line[0] == project);
    let items = lines.enumerate().map(|(number, line)| Item {
        number,
        name: line[1].rsplit('.').next().unwrap_or_default().into(),
        path: line[1].into(),
        source: String::from_utf8_lossy(&std::fs::read(line[2]).expect(line[2])).into(),
        runs: Runs::default(),
    });
    let mut items: Vec<Item> = items.collect();
    assert!(!items.is_empty(), "no project is called {project}");
    let mut session = Session::default();
    let mut ask = |items: &[Item]| session.check(items.to_vec(), Vec::new(), Arc::new(Budget::default())).ok();
    let (first, answer) = measure(1, |_| ask(&items));
    let found = answer.expect("an answer").findings.len();
    if timings::is_on() {
        eprintln!("The first check\n{}\nAll others together", timings::take());
    }
    // The same places every time. The numbers are primes, so that they don't come back to the same script soon.
    let (times, _) = measure_all(200, |round| {
        let at = round * 7919 % items.len();
        let mut lines: Vec<&str> = items[at].source.lines().collect();
        if !lines.is_empty() {
            lines.remove(round * 104_729 % lines.len());
        }
        items[at].source = lines.join("\n").into();
        ask(&items)
    });
    if timings::is_on() {
        eprintln!("{}", timings::take());
    }
    let of = |part: usize| times[times.len() * part / 100];
    println!(
        "{{\"name\":\"a lost line in {project}\",\"n\":{},\"ms\":{:.1},\"p95_ms\":{:.1},\"first_ms\":{first:.1},\"findings\":{found},\"peak_mb\":{}}}",
        items.len(),
        of(50),
        of(95),
        shown(memory("VmHWM")),
    );
}

/// A fix in a game that was checked just now, as the plugin asks for it.
fn fix_now(n: usize) {
    let mut game = game(n);
    game.push(("Spinner".into(), LOOP.into()));
    let server = Server::default();
    let name = open(&server, &game);
    let found = answer(&server, &name);
    let ids = Json::List(vec![1.into()]);
    let (ms, good) = measure(20, |_| ask(&server, "/fix", &map([("check", name.clone()), ("findings", ids.clone())])));
    assert_eq!(good, map([("good", Json::List(vec![Json::Bool(true)]))]));
    say("a fix after a check", n, ms, found);
}

fn fix(n: usize) {
    let mut game = game(n);
    game.push(("Spinner".into(), LOOP.into()));
    let scripts = scripts(&game);
    let found = check(&scripts, &[]);
    let finding = found.iter().find(|finding| !finding.edits.is_empty()).expect("something to fix");
    let (ms, good) = measure(5, |_| check_fixes(&scripts, &[], &[finding]));
    assert_eq!(good, [true]);
    say("a fix", n, ms, found.len());
}

/// How the time grows when one script, or one kind of thing in it, doubles.
/// The script with this number, counted from 1, in a game of `n` scripts.
fn shaped(shape: &str, number: usize, n: usize) -> String {
    let own = |needs: &str, call: &str| {
        module(number)
            .replace("local Other = require(script.Parent.Module", "local Unused = (nil :: Module")
            .replace("local Players", &format!("{needs}\nlocal Players"))
            .replace("Other.step", call)
    };
    match shape {
        "independent scripts" => own("", "item.step"),
        "one long chain" => module(number),
        // Every script needs eight of those after it, so the graph is wide and only a few levels deep.
        "a wide graph" => {
            let first = number * 8 - 6;
            let needs = (first..first + 8).filter(|at| *at <= n);
            own(
                &needs.map(|at| format!("local Other{at} = require(script.Parent.Module{at})\n")).collect::<String>(),
                &if first > n { "item.step".into() } else { format!("Other{first}.step") },
            )
        }
        _ if shape.starts_with("a central module") => match number {
            1 => own("", "item.step"),
            _ => own("local Shared = require(script.Parent.Module1)", "Shared.step"),
        },
        "one large circle" => match number {
            _ if number == n => module(number).replace(&format!("Module{}", n + 1), "Module1"),
            _ => module(number),
        },
        "many event handlers" => {
            let handler = |at| {
                format!("Remotes.Event{at}.OnServerEvent:Connect(function(player, id, amount)\n\tif typeof(amount) ~= \"number\" then return end\n\tprices[id] = amount\n\tEvents.fire(player, id)\nend)\n")
            };
            let events = "local Remotes = game.ReplicatedStorage.Remotes\nlocal Events, prices = require(script.Parent.Module1), {}\n";
            match number {
                1 => own("", "item.step") + "\n",
                _ => {
                    events.to_owned()
                        + &(number * 20..number * 20 + 20).map(handler).collect::<String>()
                        + "return prices"
                }
            }
        }
        // Each one needs the one that it is inside of.
        "deeply nested modules" => match number % DEPTH {
            1 => own("", "item.step"),
            _ => module(number).replace(&format!("script.Parent.Module{}", number + 1), "script.Parent"),
        },
        _ => panic!("unknown: {shape}"),
    }
}

/// How many modules are inside each other in "deeply nested modules".
const DEPTH: usize = 50;

/// A whole check and then 20 changes in a game of this shape.
fn shape(n: usize, shape: &str) {
    let is_nested = shape == "deeply nested modules";
    let parent = |id: usize| if is_nested && id % DEPTH != 1 { id - 1 } else { 0 };
    let mut game: Game = (1..=n).map(|number| (format!("Module{number}"), shaped(shape, number, n))).collect();
    let server = Server::default();
    let name = ask(&server, "/start", &map([("protocol", 4.into())])).get("check").expect("a name").clone();
    for (index, part) in game.chunks(60).enumerate() {
        send_inside(&server, &name, part, index * 60 + 1, &parent);
    }
    let (ms, found) = measure(1, |_| answer(&server, &name));
    let (times, _) = measure_all(20, |round| {
        let at = if shape.ends_with("changes") { 0 } else { (n / 2 + round * 7) % n };
        game[at].1 =
            shaped(shape, at + 1, n).replace("value * 2", &format!("value * {}", round + 3)) + &format!("\n-- {round}");
        send_inside(&server, &name, &game[at..=at], at + 1, &parent);
        checked(&server, &name)
    });
    println!(
        "{{\"name\":\"{shape}\",\"n\":{n},\"ms\":{ms:.1},\"edit_ms\":{:.1},\"edit_p95_ms\":{:.1},\"findings\":{found},\"peak_mb\":{}}}",
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        shown(memory("VmHWM")),
    );
}

fn growth(n: usize, only: &str) {
    let repeat = |piece: &dyn Fn(usize) -> String| (0..n).map(piece).collect::<String>();
    let source = match only {
        "functions" => repeat(&|i| format!("local function f{i}(a) return a end\n")),
        "handlers" => repeat(&|i| format!("r{i}.OnServerEvent:Connect(function(p, a) t[a](p) end)\n")),
        "data store calls" => {
            "local s = game:GetService('DataStoreService'):GetDataStore('a')\n".to_owned()
                + &repeat(&|i| format!("local function g{i}() return s:GetAsync('a') end\n"))
        }
        "frame events" => repeat(&|i| format!("local function h{i}()\n\tgame.RunService.Heartbeat:Connect(z)\nend\n")),
        "misspelled names" => repeat(&|i| format!("local variable{i} = 1\nprint(varible{i}x)\n")),
        "table rows" => {
            let row = |i| format!("\t{{ id = {i}, name = \"Item{i}\", price = {} }},\n", i * 3);
            format!("return {{\n{}}}", repeat(&row))
        }
        "values used twice" => {
            "local function mix(a) return a end\nlocal function on(player, text)\n\tlocal a = text\n".to_owned()
                + &repeat(&|_| "\ta = mix(a) .. a\n".into())
                + "\tscript.Parent.Text = a\nend\nscript.R.OnServerEvent:Connect(on)\n"
        }
        "problems" => "loadstring(a)\n".repeat(n),
        "modules in circles" => {
            let source = |i: usize| {
                let (a, b) = ((i * 2 + 1) % n, (i * 2 + 2) % n);
                format!("local A = require(script.Parent.M{a})\nlocal B = require(script.Parent.M{b})\nreturn {{}}")
            };
            let game: Game = (0..n).map(|i| (format!("M{i}"), source(i))).collect();
            let (ms, found) = measure(1, |_| check(&scripts(&game), &[]).len());
            return say(only, n, ms, found);
        }
        _ => panic!("unknown: {only}"),
    };
    let (ms, found) = measure(1, |_| {
        check(&[Script { name: Some("A"), path: Some("A"), source: &source, ..Script::default() }], &[]).len()
    });
    say(only, n, ms, found);
}

/// Edits and new checks for a long time. The answers have to stay the same, and the memory about the same.
fn soak(seconds: u64) {
    let server = Server::default();
    let mut game = game(300);
    let end = Instant::now() + Duration::from_secs(seconds);
    let (mut edits, mut early) = (0usize, None);
    while Instant::now() < end {
        let name = open(&server, &game);
        for round in 0..50 {
            let at = edits * 7 % game.len();
            let bad = round % 2 == 0;
            game[at].1 = if bad { LOOP.into() } else { module(at + 1) };
            send(&server, &name, &game[at..=at], at + 1);
            let found = answer(&server, &name);
            assert_eq!(found, usize::from(bad), "after {edits} edits");
            if bad {
                game[at].1 = module(at + 1);
                send(&server, &name, &game[at..=at], at + 1);
                assert_eq!(answer(&server, &name), 0, "after {edits} edits");
            }
            edits += 1;
        }
        // The first rounds fill the caches.
        if edits == 200 {
            early = memory("VmRSS");
        }
    }
    let late = memory("VmRSS");
    println!("{{\"name\":\"soak\",\"edits\":{edits},\"early_mb\":{},\"late_mb\":{}}}", shown(early), shown(late));
    if let (Some(early), Some(late)) = (early, late) {
        assert!(late < early * 1.5 + 50.0, "the memory grew from {early:.0} to {late:.0} MB");
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).filter(|arg| arg != "--bench").collect();
    if args.last().is_some_and(|arg| arg == "--timings") {
        args.pop();
        timings::turn_on();
    }
    let work = move || {
        let number = || args.get(1).and_then(|n| n.parse().ok()).expect("a number");
        match args.first().map(String::as_str) {
            Some("size") => size(number()),
            Some("edit") => edit(number(), args.get(2).map_or("edit", String::as_str)),
            Some("modes") => {
                modes(number(), args.get(2).expect("which setting"), args.get(3).map_or("ordinary", String::as_str))
            }
            Some("copies") => copies(number()),
            Some("lost-lines") => lost_lines(&args[1], &args[2]),
            Some("fix-now") => fix_now(number()),
            Some("fix") => fix(number()),
            Some("shape") => shape(number(), args.get(2).expect("which shape")),
            Some("growth") => growth(number(), args.get(2).expect("of what")),
            Some("soak") => soak(number() as u64),
            _ => {
                eprintln!(
                    "Usage: size N | edit N [KIND] | modes N SETTING [KIND] | copies N | lost-lines LIST PROJECT | fix N | fix-now N | shape N WHICH | growth N WHAT | soak SECONDS, and --timings after `lost-lines`"
                );
                std::process::exit(2);
            }
        }
    };
    let thread = std::thread::Builder::new().stack_size(256 << 20).spawn(work).expect("a thread");
    if thread.join().is_err() {
        std::process::exit(1);
    }
}
