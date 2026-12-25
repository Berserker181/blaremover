//! Plays a sequence in one or more windows of Studio that talk to the same program, and compares the program's answers
//! with those of a program that was just started and gets the whole game once.
//!
//! A window does what the plugin does (src/Session.luau): it knows what the program has, sends only what is different,
//! and starts again if the program lost everything.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use sharp_luau::json::{map, Json};
use sharp_luau::server::{written, Server};

use super::world::{Id, Kind, Op, Start, Thing, World};

/// What to play.
#[derive(Clone, Debug)]
pub struct Sequence {
    /// The scripts of the game in each window.
    pub windows: Vec<Vec<Start>>,
    pub ops: Vec<Op>,
}

/// What was seen while playing.
#[derive(Clone, Copy, Default, Debug)]
pub struct Seen {
    pub comparisons: usize,
    pub findings: usize,
    pub fixes: usize,
    /// Changes after which every finding had to keep its key, because they don't matter.
    pub kept_keys: usize,
    /// Comparisons after a check that didn't look at everything.
    pub in_part: usize,
    /// How many scripts were left alone in these, of how many.
    pub reused: usize,
    pub scripts: usize,
    /// Checks that a newer message stopped.
    pub stopped: usize,
}

impl Seen {
    pub fn add(&mut self, other: Self) {
        let Self { comparisons, findings, fixes, kept_keys, in_part, reused, scripts, stopped } = other;
        self.comparisons += comparisons;
        self.findings += findings;
        self.fixes += fixes;
        self.kept_keys += kept_keys;
        self.in_part += in_part;
        self.reused += reused;
        self.scripts += scripts;
        self.stopped += stopped;
    }
}

type Outcome<T> = Result<T, String>;

fn post(server: &Server, path: &str, body: &Json) -> (u16, Json) {
    written(server.answer(path, &body.to_string(), |_| ()))
}

fn ask(server: &Server, path: &str, body: &Json) -> Outcome<Json> {
    match post(server, path, body) {
        (200, answer) => Ok(answer),
        (status, answer) => Err(format!("{path} was refused with {status}: {answer}")),
    }
}

fn with(body: Json, name: &str, value: Json) -> Json {
    let Json::Map(mut entries) = body else { panic!("a map") };
    entries.retain(|(known, _)| known != name);
    entries.push((name.into(), value));
    Json::Map(entries)
}

fn list(answer: &Json, name: &str) -> Vec<Json> {
    answer.get(name).and_then(Json::list).map(<[Json]>::to_vec).unwrap_or_default()
}

fn index(answer: &Json, name: &str) -> Option<usize> {
    answer.get(name).and_then(Json::index)
}

/// What the program has of a thing. Nothing for one that may or may not have arrived.
type Sent = Option<(Thing, usize)>;

struct Window {
    name: String,
    world: World,
    check: Json,
    revision: usize,
    sent: BTreeMap<Id, Sent>,
    /// The newest text of each script, and its version.
    texts: BTreeMap<Id, (Arc<str>, usize)>,
    last_text: usize,
    /// The last message that had something in it.
    last_message: Option<Json>,
    /// The keys of the findings at the last comparison, if nothing but harmless changes came after it.
    keys: Option<Vec<String>>,
    harmless: usize,
}

fn start(server: &Server, window: &str) -> Outcome<Json> {
    let body = map([("protocol", 4.into()), ("oldest", 4.into()), ("window", window.into())]);
    Ok(ask(server, "/start", &body)?.get("check").ok_or("no name for the check")?.clone())
}

fn entry(id: Id, thing: &Thing, version: usize, has_source: bool) -> Json {
    let mut entry = vec![
        ("id".to_owned(), id.into()),
        ("name".to_owned(), (&*thing.name).into()),
        ("class".to_owned(), thing.class.into()),
    ];
    let mut add = |name: &str, value: Json| entry.push((name.to_owned(), value));
    if let Some(parent) = thing.parent {
        add("parent", parent.into());
    }
    if let Some(source) = &thing.source {
        add("text", version.into());
        if thing.class != "ModuleScript" {
            add("run", thing.run.into());
            add("enabled", Json::Bool(thing.is_enabled));
        }
        if has_source {
            add("source", (&**source).into());
        }
    }
    Json::Map(entry)
}

impl Window {
    fn new(server: &Server, name: String, scripts: &[Start]) -> Outcome<Self> {
        Ok(Self {
            check: start(server, &name)?,
            name,
            world: World::new(scripts),
            revision: 0,
            sent: BTreeMap::new(),
            texts: BTreeMap::new(),
            last_text: 0,
            last_message: None,
            keys: None,
            harmless: 0,
        })
    }

    fn version(&self, id: Id) -> usize {
        self.texts.get(&id).map_or(0, |(_, version)| *version)
    }

    /// Gives each new text a version.
    fn look(&mut self) {
        for (id, thing) in &self.world.things {
            let Some(source) = &thing.source else { continue };
            if self.texts.get(id).is_none_or(|(known, _)| known != source) {
                self.last_text += 1;
                self.texts.insert(*id, (source.clone(), self.last_text));
            }
        }
    }

    /// The messages with everything that the program doesn't know yet. After this they count as sent.
    fn messages(&mut self) -> Vec<Json> {
        self.look();
        let (mut scripts, mut objects) = (Vec::new(), Vec::new());
        let mut news: BTreeMap<Id, Sent> = BTreeMap::new();
        for (id, thing) in &self.world.things {
            let version = self.version(*id);
            let known = self.sent.get(id).and_then(Option::as_ref);
            if known.is_some_and(|(old, text)| old == thing && *text == version) {
                continue;
            }
            // A thing that became a script, or a text that is still the same.
            let has_source = known.is_none_or(|(_, text)| *text != version);
            let list = if thing.source.is_some() { &mut scripts } else { &mut objects };
            list.push(entry(*id, thing, version, has_source));
            news.insert(*id, Some((thing.clone(), version)));
        }
        let gone: Vec<Id> = self.sent.keys().copied().filter(|id| !self.world.things.contains_key(id)).collect();
        if news.is_empty() && gone.is_empty() {
            return Vec::new();
        }
        self.revision += 1;
        self.sent.retain(|id, _| !gone.contains(id));
        self.sent.extend(news);
        let mut messages = Vec::new();
        let mut add = |name: &str, list: Vec<Json>| {
            let body = map([("revision", self.revision.into()), ("scripts", Json::List(Vec::new()))]);
            messages.push(with(with(body, "check", self.check.clone()), name, Json::List(list)));
        };
        if !gone.is_empty() {
            add("remove", gone.into_iter().map(Json::from).collect());
        }
        if !objects.is_empty() {
            add("objects", objects);
        }
        // More than one message, as in a large game.
        for part in scripts.chunks(7) {
            add("scripts", part.to_vec());
        }
        messages
    }

    fn start_again(&mut self, server: &Server) -> Outcome<()> {
        self.check = start(server, &self.name)?;
        self.sent.clear();
        self.revision = 0;
        self.last_message = None;
        Ok(())
    }

    /// Sends what is new. If the program doesn't know the game any more, everything is sent once more.
    fn send(&mut self, server: &Server) -> Outcome<()> {
        for message in self.messages() {
            match post(server, "/scripts", &message) {
                (200, _) => self.last_message = Some(message),
                (410, _) => {
                    self.start_again(server)?;
                    for message in self.messages() {
                        ask(server, "/scripts", &message)?;
                        self.last_message = Some(message);
                    }
                    return Ok(());
                }
                (status, answer) => return Err(format!("/scripts was refused with {status}: {answer}")),
            }
        }
        Ok(())
    }

    fn check_body(&self) -> Json {
        map([
            ("check", self.check.clone()),
            ("revision", self.revision.into()),
            ("count", self.world.scripts().count().into()),
            ("numbers", Json::List(self.world.numbers.iter().map(|name| (*name).into()).collect())),
            ("items", Json::List(Vec::new())),
        ])
    }

    /// Which of the findings can be fixed.
    fn fixes(&self, server: &Server, check: &Json, findings: &[Json]) -> Outcome<(Vec<Json>, Vec<Json>)> {
        let ids: Vec<Json> =
            findings.iter().filter(|it| it.get("edits").is_some()).filter_map(|it| it.get("id").cloned()).collect();
        if ids.is_empty() {
            return Ok((ids, Vec::new()));
        }
        let body = map([("check", check.clone()), ("findings", Json::List(ids.clone()))]);
        let good = list(&ask(server, "/fix", &body)?, "good");
        Ok((ids, good))
    }

    /// Lets the program catch up, and compares it with one that was just started.
    fn compare(&mut self, server: &Server, seen: &mut Seen) -> Outcome<Vec<(Json, bool)>> {
        self.send(server)?;
        let answer = match post(server, "/check", &self.check_body()) {
            (200, answer) => answer,
            // Nothing was new, so nobody noticed yet that the program was restarted.
            (410, _) => {
                self.start_again(server)?;
                self.send(server)?;
                ask(server, "/check", &self.check_body())?
            }
            (status, answer) => return Err(format!("/check was refused with {status}: {answer}")),
        };
        let findings = list(&answer, "findings");

        let fresh = Server::default();
        let all: Vec<_> =
            self.world.things.iter().map(|(id, it)| (it, entry(*id, it, self.version(*id), true))).collect();
        let of = |is_script: bool| {
            let some = all.iter().filter(|(thing, _)| thing.source.is_some() == is_script);
            Json::List(some.map(|(_, entry)| entry.clone()).collect())
        };
        let check = start(&fresh, "fresh")?;
        let body = [
            ("check", check.clone()),
            ("revision", self.revision.into()),
            ("scripts", of(true)),
            ("objects", of(false)),
        ];
        ask(&fresh, "/scripts", &map(body))?;
        let whole = ask(&fresh, "/check", &with(self.check_body(), "check", check.clone()))?;
        let wanted = list(&whole, "findings");
        same("finding", &findings, &wanted)?;
        for name in ["scripts", "revision"] {
            same(
                name,
                &[answer.get(name).cloned().unwrap_or(Json::Null)],
                &[whole.get(name).cloned().unwrap_or(Json::Null)],
            )?;
        }
        let ((ids, good), (_, wanted)) =
            (self.fixes(server, &self.check, &findings)?, self.fixes(&fresh, &check, &wanted)?);
        same("answer about a fix", &good, &wanted)?;
        let snapshot = |server, check: &Json| ask(server, "/snapshot", &map([("check", check.clone())]));
        same("snapshot", &[snapshot(server, &self.check)?], &[snapshot(&fresh, &check)?])?;
        self.is_true(&findings)?;
        self.kept_keys(&findings, seen)?;

        let work = answer.get("work").ok_or("nothing about the work")?;
        seen.comparisons += 1;
        seen.findings += findings.len();
        seen.fixes += ids.len();
        if work.get("complete") == Some(&Json::Bool(false)) {
            seen.in_part += 1;
            seen.reused += index(work, "reused").unwrap_or(0);
            seen.scripts += self.world.scripts().count();
        }
        let is_good =
            |id: &Json| ids.iter().position(|other| other == id).is_some_and(|at| good[at] == Json::Bool(true));
        Ok(findings.iter().map(|it| (it.clone(), it.get("id").is_some_and(is_good))).collect())
    }

    /// Every place that a finding shows is what the game has there. This doesn't ask any program.
    fn is_true(&self, findings: &[Json]) -> Outcome<()> {
        for finding in findings {
            for place in std::iter::once(finding).chain(&list(finding, "path")) {
                let wrong = |what: &str| Err(format!("{what} is wrong: {place}"));
                let id = index(place, "script").ok_or("a place without a script")?;
                let Some(source) = self.world.things.get(&id).and_then(|thing| thing.source.as_ref()) else {
                    return wrong("the script");
                };
                if index(place, "text") != Some(self.version(id)) {
                    return wrong("the version of the text");
                }
                if place.get("where").and_then(Json::text) != Some(&self.world.path(id)) {
                    return wrong("the full name");
                }
                let (Some(line), Some(code)) = (index(place, "line"), place.get("code").and_then(Json::text)) else {
                    continue; // The script couldn't be read.
                };
                let text = source.split('\n').nth(line.wrapping_sub(1)).unwrap_or("\0");
                if !text.contains(code.trim_end_matches("...")) {
                    return wrong("the line");
                }
            }
            for edit in list(finding, "edits") {
                let id = index(finding, "script").ok_or("a fix without a script")?;
                let source = self.world.things[&id].source.as_ref().expect("a script");
                let range = index(&edit, "start").zip(index(&edit, "end"));
                let old = range.and_then(|(start, end)| source.get(start..end));
                if old.is_none() || old != edit.get("old").and_then(Json::text) {
                    return Err(format!("the edit doesn't fit the text: {edit}"));
                }
            }
        }
        Ok(())
    }

    /// After changes that don't matter, each finding still has the key by which the plugin knows it: Report.key.
    fn kept_keys(&mut self, findings: &[Json], seen: &mut Seen) -> Outcome<()> {
        let part = |finding: &Json, name: &str| finding.get(name).and_then(Json::text).unwrap_or_default().to_owned();
        let key = |it: &Json| [part(it, "rule"), part(it, "where"), part(it, "code")].join("|");
        let mut keys: Vec<String> = findings.iter().map(key).collect();
        keys.sort_unstable();
        if let Some(before) = self.keys.replace(keys.clone()).filter(|_| self.harmless > 0) {
            let [before, keys] = [before, keys].map(|all| all.iter().map(|key| Json::from(&**key)).collect::<Vec<_>>());
            same("key after changes that don't matter", &keys, &before)?;
            seen.kept_keys += self.harmless;
        }
        self.harmless = 0;
        Ok(())
    }

    /// Writes one of the fixes that are good into the game.
    fn fix(&mut self, server: &Server, pick: usize, seen: &mut Seen) -> Outcome<()> {
        let findings = self.compare(server, seen)?;
        let good: Vec<&Json> = findings.iter().filter(|(_, is_good)| *is_good).map(|(finding, _)| finding).collect();
        let Some(finding) = good.get(pick % good.len().max(1)) else { return Ok(()) };
        let id = index(finding, "script").expect("it was compared");
        let mut source = self.world.things[&id].source.as_ref().expect("a script").to_string();
        let mut edits = list(finding, "edits");
        edits.sort_by_key(|edit| std::cmp::Reverse(index(edit, "start")));
        for edit in edits {
            let range = index(&edit, "start").expect("a start")..index(&edit, "end").expect("an end");
            source.replace_range(range, edit.get("text").and_then(Json::text).expect("a text"));
        }
        self.keys = None;
        self.world.step(|world| world.write(id, &source));
        Ok(())
    }
}

/// Says what is only on one side.
fn same(what: &str, found: &[Json], wanted: &[Json]) -> Outcome<()> {
    if found == wanted {
        return Ok(());
    }
    let only = |some: &[Json], other: &[Json]| -> String {
        some.iter().filter(|one| !other.contains(one)).map(|one| format!("    {one}\n")).collect()
    };
    Err(format!(
        "{what} is different\n  only after the sequence:\n{}  only in a fresh check:\n{}",
        only(found, wanted),
        only(wanted, found)
    ))
}

/// Plays all of it. The error says after which step something was wrong.
pub fn play(sequence: &Sequence) -> Outcome<Seen> {
    // Many mistakes are found by the program itself, which then stops.
    catch_unwind(AssertUnwindSafe(|| play_all(sequence))).unwrap_or_else(|panic| {
        let text = panic.downcast_ref::<String>().cloned();
        Err(text.or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned())).unwrap_or("it broke".into()))
    })
}

fn play_all(sequence: &Sequence) -> Outcome<Seen> {
    let mut server = Server::default();
    let mut seen = Seen::default();
    let mut windows = Vec::new();
    for (number, scripts) in sequence.windows.iter().enumerate() {
        windows.push(Window::new(&server, format!("window {number}"), scripts)?);
    }
    for (at, op) in sequence.ops.iter().enumerate() {
        let window = &mut windows[op.window % sequence.windows.len()];
        do_one(&mut server, window, op, &mut seen).map_err(|why| format!("step {at}, {op}: {why}"))?;
    }
    for window in &mut windows {
        window.compare(&server, &mut seen).map_err(|why| format!("at the end, {}: {why}", window.name))?;
    }
    Ok(seen)
}

fn refused(what: &str, status: u16, allowed: &[u16]) -> Outcome<()> {
    if allowed.contains(&status) {
        Ok(())
    } else {
        Err(format!("{what} got the answer {status}"))
    }
}

fn do_one(server: &mut Server, window: &mut Window, op: &Op, seen: &mut Seen) -> Outcome<()> {
    let [a, b, _] = op.numbers;
    match op.kind {
        Kind::Check => _ = window.compare(server, seen)?,
        Kind::Fix => window.fix(server, a as usize, seen)?,
        Kind::Restart => *server = Server::default(),
        // The program got it, but the plugin never heard so, and doesn't know what the program has.
        Kind::LostAnswer => {
            let before = window.sent.clone();
            for message in window.messages() {
                if post(server, "/scripts", &message).0 == 410 {
                    return window.start_again(server);
                }
            }
            let ids: BTreeSet<Id> = before.keys().chain(window.sent.keys()).copied().collect();
            for id in ids {
                if before.get(&id) != window.sent.get(&id) {
                    window.sent.insert(id, None);
                }
            }
        }
        // An older message arrives after a newer one, and must not count.
        Kind::LateMessage => {
            let old = window.last_message.clone();
            window.send(server)?;
            if let Some(old) = old.filter(|old| index(old, "revision") < Some(window.revision)) {
                // 400 is for a text that the game had no room for, which can't happen here.
                refused("a late message", post(server, "/scripts", &old).0, &[409, 410])?;
            }
        }
        // A question about an older or newer state of the game.
        Kind::LateCheck => {
            window.send(server)?;
            for other in [window.revision.wrapping_sub(1), window.revision + 1] {
                let body = with(window.check_body(), "revision", other.into());
                refused("a check of another state", post(server, "/check", &body).0, &[409, 410, 400])?;
            }
        }
        // Something newer comes while a check runs, and stops it.
        Kind::Interrupted => {
            window.send(server)?;
            let body = window.check_body();
            let change =
                Op { kind: [Kind::LoseLine, Kind::Comment, Kind::Remove, Kind::TakeText][b as usize % 4], ..*op };
            window.keys = None;
            window.world.change(&change);
            let messages = window.messages();
            let status = std::thread::scope(|scope| {
                let running = scope.spawn(|| post(server, "/check", &body).0);
                std::thread::sleep(std::time::Duration::from_micros(u64::from(a % 2000)));
                let sent: Vec<u16> = messages.iter().map(|message| post(server, "/scripts", message).0).collect();
                (running.join(), sent)
            });
            let (Ok(status), sent) = status else { return Err("the check broke".into()) };
            refused("the check that was stopped", status, &[200, 409, 410])?;
            seen.stopped += usize::from(status == 409);
            for status in sent {
                if status == 410 {
                    return window.start_again(server);
                }
                refused("the newer message", status, &[200])?;
            }
        }
        // Other checks in the same window, such as one of a model that was added.
        Kind::OtherChecks => {
            for _ in 0..a % 3 {
                let check = start(server, &window.name)?;
                let source = entry(1, &Thing { source: Some("while true do end".into()), ..other_script() }, 1, true);
                ask(server, "/scripts", &map([("check", check.clone()), ("scripts", Json::List(vec![source]))]))?;
                ask(
                    server,
                    "/check",
                    &map([("check", check.clone()), ("numbers", Json::List(vec![])), ("items", Json::List(vec![]))]),
                )?;
                if b % 2 == 0 {
                    ask(server, "/finish", &map([("check", check)]))?;
                }
            }
        }
        _ => {
            let before = window.world.things.clone();
            window.world.change(op);
            let is_harmless = matches!(op.kind, Kind::EmptyLine | Kind::Comment | Kind::Spaces);
            if !is_harmless {
                window.keys = None;
            } else if before != window.world.things {
                window.harmless += 1;
            }
        }
    }
    Ok(())
}

fn other_script() -> Thing {
    Thing { name: "Model".into(), class: "Script", parent: None, source: None, run: "Legacy", is_enabled: true }
}
