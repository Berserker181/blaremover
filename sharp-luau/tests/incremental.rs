//! A session checks only what a change needs. These tests hold it to two things: the findings are the same as those of
//! a complete check, and nothing else was read or checked for them.
//!
//! `ROUNDS` sets how many random changes each game goes through, `SEED` the first number for them.

#[allow(dead_code)]
#[path = "accuracy/lab.rs"]
mod lab;

use std::sync::Arc;
use std::time::Instant;

use sharp_luau::budget::Budget;
use sharp_luau::game::session::{Answer, Item, Session, Stopped};
use sharp_luau::game::side::Runs;
use sharp_luau::game::{check, check_fixes, Finding, Script};
use sharp_luau::json::Json;

/// A game that can change, and a session that follows it.
struct Followed {
    items: Vec<Item>,
    numbers: Vec<String>,
    session: Session,
}

fn item(number: usize, path: &str, source: &str) -> Item {
    let name = path.rsplit('.').next().unwrap_or(path);
    Item { number, name: name.into(), path: path.into(), source: source.into(), runs: Runs::default() }
}

/// Everything that a finding says, with the scripts by their numbers.
fn told(finding: &Finding, number: impl Fn(usize) -> usize) -> String {
    let place = |place: &sharp_luau::game::Place| format!("{}:{} {}", number(place.script), place.line, place.code);
    let path: Vec<_> = finding.path.iter().map(place).collect();
    let Finding { rule, why, todo, note, edits, .. } = finding;
    format!("{} at {} {why} {todo} {note:?} {path:?} {edits:?}", rule.name, place(&finding.place))
}

impl Followed {
    fn new(scripts: &[(&str, &str)]) -> Self {
        let items = scripts.iter().zip(1..).map(|((path, source), number)| item(number, path, source)).collect();
        Self { items, numbers: Vec::new(), session: Session::default() }
    }

    fn ask(&mut self) -> Answer {
        self.session.check(self.items.clone(), self.numbers.clone(), Arc::default()).expect("nobody stopped it")
    }

    fn scripts(&self) -> Vec<Script<'_>> {
        self.items.iter().map(script_of).collect()
    }

    /// What a complete check says about the game as it is now.
    fn fresh(&self) -> Vec<String> {
        let numbers: Vec<&str> = self.numbers.iter().map(String::as_str).collect();
        let found = check(&self.scripts(), &numbers);
        found.iter().map(|finding| told(finding, |script| self.items[script].number)).collect()
    }

    /// Asks the session, and compares its answer with a complete check.
    fn compare(&mut self, after: &str) -> Answer {
        let answer = self.ask();
        let found: Vec<String> = answer.findings.iter().map(|finding| told(finding, |number| number)).collect();
        let fresh = self.fresh();
        if found != fresh {
            let only = |some: &[String], other: &[String]| -> String {
                some.iter().filter(|one| !other.contains(one)).map(|one| format!("    {one}\n")).collect()
            };
            panic!(
                "{after}: the session differs from a complete check\n  only the session:\n{}  only the complete one:\n{}",
                only(&found, &fresh),
                only(&fresh, &found)
            );
        }
        answer
    }

    fn change(&mut self, path: &str, source: &str) {
        let at = self.items.iter_mut().find(|item| &*item.path == path).expect("a script with this name");
        at.source = source.into();
    }
}

fn script_of(item: &Item) -> Script<'_> {
    Script { name: Some(&item.name), path: Some(&item.path), source: &item.source, runs: item.runs }
}

const SIGN: &str = "local Sign = {}\nfunction Sign.put(label, words)\n\tlabel.Text = words\nend\nreturn Sign";
const RELAY: &str = "local Sign = require(script.Parent.Sign)\nlocal Relay = {}\nfunction Relay.send(label, words)\n\tSign.put(label, words)\nend\nreturn Relay";
const REMOTE: &str = "local Relay = require(script.Parent.Relay)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tRelay.send(workspace.Sign, words)\nend)";
const OTHER: &str = "local Other = {}\nfunction Other.add(a, b)\n\treturn a + b\nend\nreturn Other";

fn signs() -> Followed {
    Followed::new(&[("Sign", SIGN), ("Relay", RELAY), ("Remote", REMOTE), ("Other", OTHER)])
}

/// The rules of the findings, with the number of their script.
fn rules(answer: &Answer) -> Vec<(usize, &'static str)> {
    answer.findings.iter().map(|finding| (finding.place.script, finding.rule.name)).collect()
}

#[test]
fn a_problem_through_three_scripts_comes_and_goes_with_the_last_one() {
    let mut game = signs();
    let first = game.compare("the first check");
    assert_eq!(rules(&first), [(3, "unfiltered-text")]);
    assert_eq!((first.counts.parsed, first.counts.checked, first.counts.is_complete), (4, 4, true));

    // The sign gets a filter. Whoever asked what `put` does is checked again, and nobody else.
    game.change(
        "Sign",
        &SIGN.replace("= words", "= game.TextService:FilterStringAsync(words, 1):GetNonChatStringForBroadcastAsync()"),
    );
    let clean = game.compare("with a filter");
    assert_eq!(rules(&clean), [(3, "no-minute-limit")], "another rule wants to know how often the filter is asked");
    assert!(!clean.counts.is_complete);
    assert_eq!(clean.counts.changed, 1);
    assert!(clean.counts.checked < 4, "Other has nothing to do with it: {:?}", clean.counts);

    game.change("Sign", SIGN);
    assert_eq!(rules(&game.compare("without it again")), [(3, "unfiltered-text")]);
}

#[test]
fn nothing_is_done_when_nothing_changed() {
    let mut game = signs();
    game.ask();
    let again = game.compare("no change");
    assert_eq!((again.counts.changed, again.counts.parsed, again.counts.checked), (0, 0, 0));
    assert_eq!((again.counts.reused, again.counts.kept_findings), (4, 1));
}

#[test]
fn a_change_that_nobody_else_can_notice_stays_in_its_script() {
    let mut game = signs();
    game.ask();
    let changes = [
        ("a comment", format!("{OTHER}\n-- a note")),
        ("the inside of a function", OTHER.replace("a + b", "b + a")),
        ("a line above everything", format!("\n\n{OTHER}")),
        (
            "a new function that nobody calls",
            OTHER.replace("return Other", "function Other.sub(c) return -c end\nreturn Other"),
        ),
    ];
    for (what, source) in changes {
        game.change("Other", &source);
        let answer = game.compare(what);
        assert_eq!((answer.counts.parsed, answer.counts.checked, answer.counts.invalidated), (1, 1, 0), "{what}");
    }
}

#[test]
fn the_way_of_a_problem_follows_lines_that_move() {
    let mut game = signs();
    game.ask();
    game.change("Sign", &format!("-- a new line\n{SIGN}"));
    let answer = game.compare("a new line in the last script");
    assert_eq!(answer.findings[0].path.last().expect("a way").line, 4);
    // Relay only asks what `put` does, and that is still the same.
    assert_eq!(answer.counts.checked, 2, "the sign, and the problem that shows a line of it");
}

#[test]
fn only_the_one_script_is_read_in_a_large_game() {
    let source = |n: usize| {
        format!(
            "local Module{n} = {{}}\nlocal Next = require(script.Parent.Module{})\nfunction Module{n}.step(player, value)\n\tNext.step(player, value)\nend\nreturn Module{n}",
            n + 1
        )
    };
    let scripts: Vec<(String, String)> = (0..3000).map(|n| (format!("Module{n}"), source(n))).collect();
    let scripts: Vec<(&str, &str)> = scripts.iter().map(|(name, source)| (&**name, &**source)).collect();
    let mut game = Followed::new(&scripts);
    game.ask();
    game.change("Module1500", &format!("{}\n-- edited", source(1500)));
    let counts = game.compare("one edit").counts;
    assert_eq!((counts.parsed, counts.checked, counts.reused), (1, 1, 2999), "{counts:?}");
}

#[test]
fn scripts_that_come_go_and_get_other_names() {
    let mut game = signs();
    game.ask();
    let sign = game.items.remove(0);
    assert_eq!(rules(&game.compare("without the sign")), []);
    game.items.insert(0, sign);
    assert_eq!(rules(&game.compare("with the sign again")), [(3, "unfiltered-text")]);
    game.items[0].name = "Board".into();
    game.compare("the sign has another name");
    game.items[0].name = "Sign".into();
    game.items[0].path = "Folder.Sign".into();
    game.compare("the sign is somewhere else");
    let mut twin = game.items[0].clone();
    (twin.number, twin.source) = (9, OTHER.into());
    game.items.push(twin);
    game.compare("two scripts with one name");
    game.items.clear();
    assert_eq!(rules(&game.compare("nothing is left")), []);
}

#[test]
fn modules_that_need_each_other() {
    let needs = |other: &str| format!("local Next = require(script.Parent.{other})\nreturn {{}}");
    let (a, b, c) = (needs("B"), needs("C"), needs("A"));
    let mut game = Followed::new(&[("A", &a), ("B", &b), ("C", "return {}"), ("D", &needs("A"))]);
    assert_eq!(rules(&game.compare("no circle")), []);
    game.change("C", &c);
    assert_eq!(rules(&game.compare("a circle")), [(1, "load-loop")]);
    game.change("B", &format!("\n{b}"));
    assert_eq!(game.compare("a line moved in it").findings[0].path[1].line, 2);
    game.change("B", "return {}");
    assert_eq!(rules(&game.compare("no circle any more")), []);
}

#[test]
fn where_a_script_runs_and_the_asset_numbers_count_too() {
    let mut game = Followed::new(&[
        ("Main", "script.Buy.OnServerEvent:Connect(function(player, amount)\n\tplayer.leaderstats.Cash.Value += amount\nend)"),
        ("Loader", "local id = script.Setup\nrequire(id.Value)"),
    ]);
    game.ask();
    for (class, enabled) in [("LocalScript", true), ("Script", false), ("Script", true)] {
        game.items[0].runs = Runs::new(class, None, Some(enabled), Some("Workspace"));
        assert_eq!(game.compare(class).counts.checked, 1);
    }
    game.numbers.push("id".into());
    assert_eq!(game.compare("a number object").counts.checked, 1);
    game.numbers.clear();
    assert_eq!(game.compare("it is gone").counts.checked, 1);
}

#[test]
fn a_fix_is_tried_without_reading_the_game_again() {
    let loops = "while true do\n\tscript.Parent.CFrame *= CFrame.Angles(0, 1, 0)\nend";
    let mut game = Followed::new(&[("Sign", SIGN), ("Spinner", loops), ("Other", OTHER)]);
    let answer = game.ask();
    let good = game.session.check_fixes(vec![answer.findings[0].clone()], Arc::default()).expect("nobody stopped it");
    assert_eq!(good, [true]);
    let scripts = game.scripts();
    let fresh = check(&scripts, &[]);
    assert_eq!(check_fixes(&scripts, &[], &[&fresh[0]]), good);
    let mut wrong = answer.findings[0].clone();
    wrong.place.script = 77;
    assert_eq!(game.session.check_fixes(vec![wrong], Arc::default()), Ok(vec![false]));
}

// Budget ----------------------------------------------------------------------------------------

#[test]
fn a_used_up_budget_is_told_and_gives_no_findings() {
    let mut game = signs();
    game.items.push(item(5, "Handlers", &game_of_handlers(300)));
    let mut budget = Budget::default();
    budget.steps = 20_000;
    let answer = game.session.check(game.items.clone(), Vec::new(), budget.into()).expect("not cancelled");
    assert_eq!(answer.unfinished, [5]);
    assert_eq!(rules(&answer), [(3, "unfiltered-text")], "the others are finished");
    // The same steps would end at the same place, so nobody tries again without a reason.
    game.change("Other", "return 2");
    let mut budget = Budget::default();
    budget.steps = 20_000;
    let again = game.session.check(game.items.clone(), Vec::new(), budget.into()).expect("not cancelled");
    assert_eq!((again.unfinished, again.counts.checked, again.counts.parsed), (vec![5], 1, 1));
    // With more steps it is done.
    let answer = game.compare("with more steps");
    assert_eq!((answer.counts.checked, answer.unfinished.len()), (1, 0));
    let mut budget = Budget::default();
    budget.until = Some(Instant::now());
    game.change("Other", "return 1");
    let late = game.session.check(game.items.clone(), Vec::new(), budget.into()).expect("not cancelled");
    assert!(late.unfinished.contains(&4), "there was no time: {:?}", late.unfinished);
    game.compare("with more time");
}

fn game_of_handlers(count: usize) -> String {
    (0..count).map(|n| format!("r{n}.OnServerEvent:Connect(function(p, a) one.two(a) t[a](p) end)\n")).collect()
}

/// Starting again only helps against what piled up. A game that is too large on its own is as large afterwards, and each
/// edit in it would take as long as the first check.
#[test]
fn without_room_everything_is_done_again_if_that_helps() {
    let mut game = signs();
    let mut check = |source: &str| {
        game.change("Other", source);
        let mut budget = Budget::default();
        budget.memory = 1;
        let answer = game.session.check(game.items.clone(), Vec::new(), budget.into()).expect("not cancelled");
        assert_eq!(rules(&answer), [(3, "unfiltered-text")]);
        (answer.counts.is_complete, answer.counts.memory)
    };
    let (is_complete, small) = check("return 0");
    assert!(is_complete, "the first check");
    for round in 1..4 {
        let (is_complete, now) = check(&format!("return {round}"));
        assert!(!is_complete && now < small + small / 4, "a small edit, {now} after {small}");
    }
    // Much more than at the start: the next check starts again, and that is the new measure.
    let function = |n| format!("function t.f{n}(a) return print(a) end\n");
    let much = |count: usize| format!("local t = {{}}\n{}return t", (0..count).map(function).collect::<String>());
    let (is_complete, large) = check(&much(200));
    assert!(!is_complete && large > 2 * small, "{large} after {small}");
    assert!(check(&much(201)).0, "it grew");
    assert!(!check(&much(202)).0, "it didn't grow since then");
}

/// What follows from the whole game is kept by the position of each function, so the order of the functions counts too.
#[test]
fn functions_that_change_places() {
    const TOP: &str = "local Saves = {}\nlocal store = game:GetService(\"DataStoreService\"):GetDataStore(\"Coins\")\n";
    let save = |name: &str| format!("function Saves.{name}(player)\n\tstore:SetAsync(player.UserId, 5)\nend\n");
    let (one, two) = (save("one"), save("two"));
    let caller =
        "local Saves = require(script.Parent.Saves)\npcall(function()\n\tSaves.one(game.Players:GetPlayers()[1])\nend)";
    let mut game = Followed::new(&[
        ("Saves", &format!("{TOP}{one}{two}return Saves")),
        ("Caller", caller),
        ("Other", OTHER),
        ("Sign", SIGN),
    ]);
    let line = |answer: &Answer| -> Vec<u32> {
        let found = answer.findings.iter().filter(|found| found.rule.name == "unprotected-save");
        found.map(|found| found.place.line).collect()
    };
    assert_eq!(line(&game.compare("the first check")), [7]);
    game.change("Saves", &format!("{TOP}{two}{one}return Saves"));
    assert_eq!(line(&game.compare("the other way round")), [4]);
}

/// Functions without a name have only their position.
#[test]
fn functions_without_a_name_that_change_places() {
    const HUB: &str = "local Hub = {}\nlocal handlers, before = {}, {}\nfunction Hub.on(name, handler)\n\thandlers[name] = handler\nend\nfunction Hub.use(first)\n\ttable.insert(before, first)\nend\nscript.Hub.OnServerEvent:Connect(function(player, name, ...)\n\thandlers[name](player, ...)\nend)\nreturn Hub";
    let first = "local Hub = require(script.Parent.Hub)\nHub.on(\"Say\", function(player, words)\n\tlocal clean = game.TextService:FilterStringAsync(words, player.UserId)\n\tworkspace.Sign.Label.Text = clean:GetNonChatStringForBroadcastAsync()\nend)";
    let top = "local Hub = require(script.Parent.Hub)\nlocal last = 0\n";
    let limit =
        "Hub.use(function(player)\n\tif os.clock() - last < 60 then return false end\n\tlast = os.clock()\nend)\n";
    let other = "local all = { function()\n\tprint(1)\nend }\n";
    let mut game = Followed::new(&[
        ("First", first),
        ("Hub", HUB),
        ("Limits", &format!("{top}{limit}{other}")),
        ("Other", OTHER),
        ("Sign", SIGN),
    ]);
    assert_eq!(rules(&game.compare("the first check")), []);
    game.change("Limits", &format!("{top}{other}{limit}"));
    assert_eq!(rules(&game.compare("the other way round")), []);
    // Only now somebody asks about the function at its new place.
    game.change("First", &format!("{first}\n-- a note"));
    assert_eq!(rules(&game.compare("a note in the script that asks")), []);
}

/// A way that goes from one script to another one shows both places, also if they have the same line and full name.
#[test]
fn a_way_between_two_scripts_with_one_name() {
    let say = "script.Say.OnServerEvent:Connect(function(player, words) workspace.Said:Fire(words) end)";
    let show = "workspace.Said.Event:Connect(function(words) workspace.Sign.Label.Text = words end)";
    let mut game = Followed::new(&[("Main", say), ("Folder.Main", show), ("Other", OTHER), ("Sign", SIGN)]);
    assert_eq!(game.compare("in two places").findings[0].path.len(), 2);
    for path in ["Folder.Main", "Away.Main", "Folder.Main"] {
        game.items[0].path = path.into();
        assert_eq!(game.compare(path).findings[0].path.len(), 2, "{path}");
    }
}

/// Old texts are thrown away from time to time, and that must not be noticed.
#[test]
fn thousands_of_edits_in_one_session() {
    let mut game = signs();
    let (mut complete, mut most) = (0, 0);
    for round in 0..12_000 {
        game.change("Other", &format!("return {round} -- {}", "text ".repeat(round % 50)));
        let counts = game.ask().counts;
        complete += usize::from(counts.is_complete);
        most = most.max(counts.memory);
    }
    assert!((2..12).contains(&complete), "{complete} complete checks");
    assert!(most < 8 << 20, "it keeps {most} bytes");
    game.compare("after all of them");
}

// Random changes --------------------------------------------------------------------------------

/// A small generator, so that failures can be repeated.
struct Random(u64);
impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }
}

fn number(name: &str, usual: usize) -> usize {
    std::env::var(name).ok().map_or(usual, |value| value.parse().expect("a number"))
}

/// Changes the game in one way, and says which.
fn shake(game: &mut Followed, first: &[Item], gone: &mut Vec<Item>, random: &mut Random) -> String {
    let kind = random.below(15);
    if game.items.is_empty() || kind == 0 && !gone.is_empty() {
        // Undo brings back the same thing with the same number.
        let back = if gone.is_empty() { return "nothing".into() } else { gone.swap_remove(random.below(gone.len())) };
        let at = game.items.partition_point(|item| item.number < back.number);
        let text = format!("{} comes back", back.path);
        game.items.insert(at, back);
        return text;
    }
    let (at, other) = (random.below(game.items.len()), random.below(first.len()));
    let line = random.below(game.items[at].source.lines().count() + 1);
    let item = &mut game.items[at];
    let mut lines: Vec<&str> = item.source.lines().collect();
    let path = item.path.clone();
    let what = match kind {
        1 => {
            gone.push(game.items.remove(at));
            return format!("{path} is removed");
        }
        2 => {
            lines.insert(line, "");
            "gets an empty line"
        }
        3 => {
            lines.insert(line, "-- a note");
            "gets a comment"
        }
        4 | 5 if line < lines.len() => {
            lines.remove(line);
            "loses a line"
        }
        6 => {
            let from: Vec<&str> = first[other].source.lines().collect();
            lines.insert(line, from.get(random.below(from.len())).copied().unwrap_or("end"));
            "gets a line of another script"
        }
        7 => {
            item.source = first[other].source.clone();
            return format!("{path} gets the text of {}", first[other].path);
        }
        8 => {
            item.name = first[other].name.clone();
            return format!("{path} is called {}", item.name);
        }
        9 => {
            item.path = format!("Folder.{path}").into();
            return format!("{path} moves");
        }
        10 => {
            let class = ["Script", "LocalScript", "ModuleScript"][random.below(3)];
            item.runs = Runs::new(class, None, Some(random.below(2) == 0), Some("Workspace"));
            return format!("{path} becomes a {class}");
        }
        11 => {
            let (name, last) = (first[other].name.clone(), game.items[game.items.len() - 1].number);
            let number = last.max(gone.iter().map(|item| item.number).max().unwrap_or(0)) + 1;
            game.items.push(Item { number, name, ..first[other].clone() });
            return format!("a copy of {}", first[other].path);
        }
        12 => {
            if game.numbers.pop().is_none() {
                game.numbers = vec!["AssetId".into(), "Id".into()];
            }
            return "other asset numbers".into();
        }
        13 if line < lines.len() => {
            lines.truncate(line);
            "loses its end"
        }
        _ => {
            let original = first.iter().find(|one| one.number == item.number).unwrap_or(&first[other]);
            (item.source, item.name) = (original.source.clone(), original.name.clone());
            return format!("{path} is as it was");
        }
    };
    item.source = lines.join("\n").into();
    format!("{path} {what}")
}

/// Runs a game through random changes. Returns how many scripts were left alone, of how many.
fn shaken(name: &str, scripts: &[(String, String)], rounds: usize, seed: usize) -> (usize, usize) {
    let scripts: Vec<(&str, &str)> = scripts.iter().map(|(path, source)| (&**path, &**source)).collect();
    let mut game = Followed::new(&scripts);
    let first = game.items.clone();
    let mut random = Random((seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) + 1);
    let (mut gone, mut steps) = (Vec::new(), vec!["start".to_owned()]);
    let (mut reused, mut all) = (0, 0);
    for _ in 0..rounds {
        let answer = game.compare(&format!("{name}, seed {seed}, after {}", steps.join(", then ")));
        if !answer.counts.is_complete {
            reused += answer.counts.reused;
            all += game.items.len();
        }
        for _ in 0..1 + random.below(3) {
            steps.push(shake(&mut game, &first, &mut gone, &mut random));
        }
    }
    (reused, all)
}

type Named = (String, Vec<(String, String)>);

/// Labelled games of many kinds. Not the holdout, which has to stay unseen.
fn known_games() -> Vec<Named> {
    let sets = ["regressions", "clean", "unclear", "validation"];
    let mut all: Vec<Named> =
        sets.iter().flat_map(|set| lab::games(set)).map(|game| (game.name, game.scripts)).collect();
    let file = Json::parse(include_str!("../../tests/accuracy/examples.json")).expect("JSON");
    for case in file.get("examples").and_then(Json::list).expect("examples") {
        let text = |value: &Json| value.text().expect("text").to_owned();
        let scripts = case.get("scripts").and_then(Json::list).expect("scripts").iter();
        let pair = |script: &Json| script.list().map(|pair| (text(&pair[0]), text(&pair[1]))).expect("a script");
        all.push((text(case.get("name").expect("a name")), scripts.map(pair).collect()));
    }
    all
}

/// `node tests/changes.mjs` runs this with public projects. It also says how long the checks took.
#[test]
#[ignore = "needs a list of projects: node tests/changes.mjs"]
fn random_changes_in_public_projects() {
    let list = std::fs::read_to_string(std::env::var("PROJECTS").expect("a list")).expect("the list");
    let mut projects: Vec<Named> = Vec::new();
    for line in list.lines() {
        // Without the place that a script has in the game: here each one goes by its full name.
        let [project, name, file, ..] = line.split('\t').collect::<Vec<_>>()[..] else { panic!("{line:?}") };
        let source = String::from_utf8_lossy(&std::fs::read(file).expect(file)).into_owned();
        if projects.last().is_none_or(|(last, _)| last != project) {
            projects.push((project.to_owned(), Vec::new()));
        }
        projects.last_mut().expect("just added").1.push((name.to_owned(), source));
    }
    let (rounds, seed) = (number("ROUNDS", 40), number("SEED", 1));
    for (index, (name, scripts)) in projects.iter().enumerate() {
        let (reused, all) = shaken(name, scripts, rounds, seed + index);
        // One line in one script after the other, as when somebody types.
        let scripts: Vec<(&str, &str)> = scripts.iter().map(|(path, source)| (&**path, &**source)).collect();
        let mut game = Followed::new(&scripts);
        let first = game.ask().counts;
        let mut random = Random((seed + index) as u64 * 77 + 1);
        let (mut times, mut checked) = (Vec::new(), 0);
        for _ in 0..rounds {
            let item = random.below(game.items.len());
            let item = &mut game.items[item];
            let mut lines: Vec<&str> = item.source.lines().collect();
            let line = random.below(lines.len());
            if line < lines.len() {
                lines.remove(line);
            }
            item.source = lines.join("\n").into();
            let counts = game.ask().counts;
            times.push(counts.took);
            checked += counts.checked;
        }
        game.compare(&format!("{name} after lines were lost"));
        times.sort_unstable();
        println!(
            "{name}: {} scripts, {reused} of {all} left alone; first {:.1?}, a lost line {:.1?} (95 of 100: {:.1?}), {:.1} checked again each time",
            scripts.len(),
            first.took,
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            checked as f64 / rounds as f64
        );
    }
}

#[test]
fn random_changes_give_the_same_as_a_complete_check() {
    let (rounds, seed) = (number("ROUNDS", 25), number("SEED", 1));
    let games = known_games();
    assert!(games.len() > 40, "{} games", games.len());
    let (mut reused, mut all) = (0, 0);
    for (index, (name, scripts)) in games.iter().enumerate() {
        let (some, of) = shaken(name, scripts, rounds, seed + index);
        (reused, all) = (reused + some, all + of);
    }
    // Everything in one game, so that names are there many times.
    let together: Vec<_> = games.iter().flat_map(|(_, scripts)| scripts.iter().cloned()).collect();
    for index in 0..4 {
        let (some, of) = shaken("all together", &together, rounds, seed + 1000 + index);
        (reused, all) = (reused + some, all + of);
    }
    println!("{reused} of {all} scripts didn't have to be checked again");
    assert!(reused * 2 > all, "a change should leave most of a game alone: {reused} of {all}");
}

/// One script says something that another one depends on, and then doesn't, in all the ways that this can happen.
/// Each of these games depends on a kind of fact of its own: see `whole.rs`.
#[test]
fn each_kind_of_fact_is_noticed() {
    const LABEL: &str = "workspace.Sign.Label.Text = words";
    const HUB: &str = "local Hub = {}\nlocal handlers, before = {}, {}\nfunction Hub.on(name, handler)\n\thandlers[name] = handler\nend\nfunction Hub.use(first)\n\ttable.insert(before, first)\nend\nscript.Hub.OnServerEvent:Connect(function(player, name, ...)\n\thandlers[name](player, ...)\nend)\nreturn Hub";
    // The kind, the script that has the problem, the other one with its name, what is replaced in that one, and by what.
    let games = [
        (
            "functions",
            "local Acts = require(script.Parent.Acts)\nscript.Do.OnServerEvent:Connect(function(player, what, words)\n\tActs[what](words)\nend)",
            ("Acts", format!("local Acts = {{}}\nfunction Acts.one(words)\n\tprint(words)\nend\nfunction Acts.two(words)\n\t{LABEL}\nend\nreturn Acts")),
            (format!("function Acts.two(words)\n\t{LABEL}\nend\n"), ""),
            "unfiltered-text",
        ),
        (
            "whole",
            "local show = require(script.Parent.Show)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tshow(words)\nend)",
            ("Show", format!("return function(words)\n\t{LABEL}\nend")),
            (LABEL.into(), "print(words)"),
            "unfiltered-text",
        ),
        (
            "children",
            "local Base = {}\nBase.__index = Base\nfunction Base:put(words)\n\tprint(words)\nend\nfunction Base:start()\n\tscript.Say.OnServerEvent:Connect(function(player, words)\n\t\tself:put(words)\n\tend)\nend\nreturn Base",
            ("Child", format!("local Base = require(script.Parent.First)\nlocal Child = setmetatable({{}}, {{ __index = Base }})\nfunction Child:put(words)\n\t{LABEL}\nend\nreturn Child")),
            ("setmetatable({}, { __index = Base })".into(), "{}"),
            "unfiltered-text",
        ),
        (
            "sibling",
            "local Relay = require(script.Parent.Relay)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tRelay.send(words)\nend)",
            ("Relay", format!("local Relay = {{}}\nlocal function put(words)\n\t{LABEL}\nend\nfunction Relay.send(words)\n\tput(words)\nend\nreturn Relay")),
            (LABEL.into(), "print(words)"),
            "unfiltered-text",
        ),
        (
            "inside",
            "local Relay = require(script.Parent.Relay)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tRelay.keep(words)\nend)",
            ("Relay", "local Relay = {}\nlocal saved = {}\nfunction Relay.keep(words)\n\tsaved.title = words\nend\nfunction Relay.show()\n\tworkspace.Sign.Label.Text = saved.title\nend\nreturn Relay".into()),
            ("workspace.Sign.Label.Text = saved.title".into(), "print(saved.title)"),
            "unfiltered-text",
        ),
        (
            "registrar",
            "local Router = require(script.Parent.Router)\nRouter.on(\"Say\", function(player, words)\n\tworkspace.Sign.Label.Text = words\nend)",
            ("Router", "local Router = {}\nlocal handlers = {}\nfunction Router.on(name, handler)\n\thandlers[name] = handler\nend\nscript.Say.OnServerEvent:Connect(function(player, name, ...)\n\thandlers[name](player, ...)\nend)\nreturn Router".into()),
            ("handlers[name](player, ...)".into(), "print(name)"),
            "unfiltered-text",
        ),
        (
            "closes",
            "local store = game:GetService(\"DataStoreService\"):GetDataStore(\"Coins\")\ngame.Players.PlayerRemoving:Connect(function(player)\n\tpcall(function()\n\t\tstore:SetAsync(player.UserId, 5)\n\tend)\nend)",
            ("Closing", "game:BindToClose(function()\n\ttask.wait(5)\nend)".into()),
            ("game:BindToClose(function()\n\ttask.wait(5)\nend)".into(), "print(1)"),
            "no-shutdown-save",
        ),
        (
            "patched",
            "local Tool = require(script.Parent.Tool)\nTool.extra(5)",
            ("Patch", "local Tool = require(script.Parent.Tool)\nTool.extra = print".into()),
            ("Tool.extra = print".into(), ""),
            "missing-function",
        ),
        (
            "safe",
            "local Saves = {}\nlocal store = game:GetService(\"DataStoreService\"):GetDataStore(\"Coins\")\nfunction Saves.write(player)\n\tstore:SetAsync(player.UserId, 5)\nend\nreturn Saves",
            ("Caller", "local Saves = require(script.Parent.First)\npcall(function()\n\tSaves.write(game.Players:GetPlayers()[1])\nend)".into()),
            ("pcall(function()".into(), "task.spawn(function()"),
            "unprotected-save",
        ),
        (
            "methods",
            "local profile = workspace.Profiles:FindFirstChild(\"One\")\nprofile.Release()",
            ("Session", "local Profile = {}\nfunction Profile:Release()\n\tself.open = false\nend\nreturn {}".into()),
            ("Profile:Release".into(), "Profile.Release"),
            "wrong-call",
        ),
        (
            "head",
            "local Router = require(script.Parent.Router)\nRouter.on(\"Say\", function(player, words)\n\tlocal clean = game.TextService:FilterStringAsync(words, player.UserId)\n\tworkspace.Sign.Label.Text = clean:GetNonChatStringForBroadcastAsync()\nend)",
            ("Router", "local Router = {}\nlocal handlers, last = {}, 0\nfunction Router.on(name, handler)\n\thandlers[name] = handler\nend\nscript.Say.OnServerEvent:Connect(function(player, name, ...)\n\tif os.clock() - last < 60 then return end\n\tlast = os.clock()\n\thandlers[name](player, ...)\nend)\nreturn Router".into()),
            ("\tif os.clock() - last < 60 then return end\n\tlast = os.clock()\n".into(), ""),
            "no-minute-limit",
        ),
        (
            "before",
            "local Hub = require(script.Parent.Hub)\nHub.on(\"Say\", function(player, words)\n\tlocal clean = game.TextService:FilterStringAsync(words, player.UserId)\n\tworkspace.Sign.Label.Text = clean:GetNonChatStringForBroadcastAsync()\nend)",
            ("Limits", "local Hub = require(script.Parent.Hub)\nlocal last = 0\nHub.use(function(player)\n\tif os.clock() - last < 60 then return false end\n\tlast = os.clock()\nend)".into()),
            ("Hub.use(".into(), "print("),
            "no-minute-limit",
        ),
        (
            "required",
            "return {\n\tRun = function(player, target)\n\t\ttarget:Kick(\"Bye\")\n\tend,\n}",
            ("Loader", "local commands = {}\nfor _, module in script:GetChildren() do\n\tcommands[module.Name] = require(module)\nend\nscript.Run.OnServerEvent:Connect(function(player, name, ...)\n\tcommands[name].Run(player, ...)\nend)\nlocal First = require(script.Parent.First)".into()),
            ("local First = require(script.Parent.First)".into(), ""),
            "client-kick",
        ),
        (
            "reducers",
            "local store = require(script.Parent.Store)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tstore:dispatch({ type = \"say\", text = words })\nend)",
            ("Signs", "return function(state, action)\n\tworkspace.Sign.Label.Text = action.text\n\treturn state\nend".into()),
            ("workspace.Sign.Label.Text = action.text".into(), "print(action.text)"),
            "unfiltered-text",
        ),
        (
            "listeners",
            "script.Say.OnServerEvent:Connect(function(player, words)\n\tworkspace.Said:Fire(words)\nend)",
            ("Signs", format!("workspace.Said.Event:Connect(function(words)\n\t{LABEL}\nend)")),
            (LABEL.into(), "print(words)"),
            "unfiltered-text",
        ),
        (
            "readers",
            "script.Say.OnServerEvent:Connect(function(player, words)\n\tscript.GuildSlogan.Value = words\nend)",
            (
                "Signs",
                "local slogan = workspace.GuildSlogan\nworkspace.Sign.Label.Text = slogan.Value".into(),
            ),
            ("workspace.Sign.Label.Text = ".into(), "local title = "),
            "unfiltered-text",
        ),
        (
            "mentioned",
            "game.ReplicatedStorage.Ping:FireServer(5)",
            ("Signs", "print(game.ReplicatedStorage.Ping.Name)".into()),
            ("Ping.Name".into(), "Name"),
            "unheard-remote",
        ),
    ];
    for (kind, first, (name, second), (from, to), rule) in games {
        let mut game = Followed::new(&[
            ("First", first),
            (name, &second),
            ("Tool", "local Tool = {}\nreturn Tool"),
            ("Hub", HUB),
            ("Other", OTHER),
        ]);
        let has =
            |answer: &Answer| answer.findings.iter().any(|found| found.place.script == 1 && found.rule.name == rule);
        let before = game.compare(&format!("{kind}: the first check"));
        let changed = second.replace(&from, to);
        assert_ne!(changed, second, "{kind}: nothing to replace");
        game.change(name, &changed);
        let after = game.compare(&format!("{kind}: the other script changes"));
        assert_ne!(has(&before), has(&after), "{kind}: {:?}, then {:?}", rules(&before), rules(&after));
        assert!(!after.counts.is_complete, "{kind}");
        game.change(name, &second);
        assert_eq!(rules(&game.compare(&format!("{kind}: and back"))), rules(&before));
    }
}

#[test]
fn an_object_is_known_by_the_name_of_its_module() {
    let show = "local Pet = {}\nfunction Pet:rename(words)\n\tworkspace.Sign.Label.Text = words\nend\nreturn Pet";
    let print = "local Dog = {}\nfunction Dog:rename(words)\n\tprint(words)\nend\nreturn Dog";
    let first = "script.Say.OnServerEvent:Connect(function(player, words)\n\tlocal pet = workspace.Pet\n\tpet:rename(words)\nend)";
    let mut game = Followed::new(&[("First", first), ("Cat", show), ("Dog", print), ("Bird", print), ("Other", OTHER)]);
    assert_eq!(rules(&game.compare("called Cat")), []);
    for (name, wanted) in [("Pet", 1), ("Cat", 0), ("PET", 1)] {
        game.items[1].name = name.into();
        assert_eq!(game.compare(&format!("called {name}")).findings.len(), wanted, "{name}");
    }
}

/// Every line is left out once, and every script. In a game that is whole otherwise, one line is most often what
/// another script depends on.
#[test]
fn each_line_that_is_missing_for_a_moment() {
    for (name, scripts) in known_games() {
        let scripts: Vec<(&str, &str)> = scripts.iter().map(|(path, source)| (&**path, &**source)).collect();
        let mut game = Followed::new(&scripts);
        // With so few scripts most changes would lead to a complete check, which is not what is tested here.
        game.items.extend((1..=3).map(|n| item(9000 + n, &format!("Extra{n}"), "return 1")));
        game.compare(&name);
        for at in 0..scripts.len() {
            let whole = game.items[at].source.clone();
            for line in 0..whole.lines().count() {
                let rest: Vec<&str> =
                    whole.lines().enumerate().filter(|(n, _)| *n != line).map(|(_, text)| text).collect();
                game.items[at].source = rest.join("\n").into();
                game.compare(&format!("{name}: {} without line {}", game.items[at].path, line + 1));
            }
            game.items[at].source = whole;
            let gone = game.items.remove(at);
            game.compare(&format!("{name} without {}", gone.path));
            game.items.insert(at, gone);
        }
        game.compare(&format!("{name} as it was"));
    }
}

/// Somebody who goes on typing while a large game is checked for the first time stops that check again and again.
#[test]
fn a_first_check_can_be_stopped_many_times() {
    let mut session = Session::default();
    let game = |time: usize| {
        (0..1500).map(|number| item(number, &format!("Game.M{number}"), &format!("local a = {time}\n"))).collect()
    };
    for time in 0..20 {
        let budget = Budget::default();
        budget.cancel();
        let answer = session.check(game(time), Vec::new(), Arc::new(budget));
        assert!(matches!(answer, Err(Stopped::Cancelled)), "it broke at time {time}");
    }
    let answer = session.check(game(20), Vec::new(), Arc::default()).expect("nobody stopped it");
    assert_eq!((answer.counts.scripts, answer.unfinished), (1500, vec![]));
}
