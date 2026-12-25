//! A made-up game that a person works on: scripts and folders in a tree, and everything that can happen to them.
//!
//! Each change is an [`Op`] with a few plain numbers. The same ones always do the same, and they mean nearly the same
//! when other changes or scripts are left out. That is what makes it possible to shorten a sequence that went wrong.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use sharp_luau::json::Json;

pub type Id = usize;

#[derive(Clone, PartialEq, Debug)]
pub struct Thing {
    pub name: Arc<str>,
    pub class: &'static str,
    pub parent: Option<Id>,
    /// Only scripts have one.
    pub source: Option<Arc<str>>,
    pub run: &'static str,
    pub is_enabled: bool,
}

pub type Things = BTreeMap<Id, Thing>;

/// A script to start from: its full name, its class and its text.
pub type Start = (String, String, String);

pub const CLASSES: [&str; 3] = ["Script", "LocalScript", "ModuleScript"];
const CONTEXTS: [&str; 3] = ["Legacy", "Server", "Client"];
const SERVICES: [&str; 5] = ["Workspace", "ServerScriptService", "ReplicatedStorage", "ServerStorage", "StarterPlayer"];
const MOST_SCRIPTS: usize = 60;
const MOST_STEPS_BACK: usize = 30;

/// Everything that can happen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    // To the text of a script. The first three don't matter to anybody.
    EmptyLine,
    Comment,
    Spaces,
    /// Letters of a line that isn't finished yet, as when somebody types.
    Type,
    LoseLine,
    RepeatLine,
    MoveLine,
    /// A line of another script.
    TakeLine,
    /// The whole text of another script.
    TakeText,
    /// A function gets another place in its script.
    MoveFunction,
    /// A name in the text becomes another one, everywhere in the script.
    OtherWord,
    /// A small change that matters to another script, or back again.
    Link,
    /// The end is missing, so it can't be read.
    Cut,
    /// The text from the beginning, which can be read.
    Repair,
    /// Two modules need each other.
    Circle,
    // To things.
    Rename,
    OwnName,
    RenameFolder,
    Move,
    Copy,
    /// Another thing with the same name, place and text.
    MakeAgain,
    Class,
    Switch,
    Remove,
    RemoveMany,
    AddModel,
    /// Which value objects hold an asset number.
    Numbers,
    Undo,
    Redo,
    // To the program, and to what is on its way there. `play.rs` does these.
    Check,
    Fix,
    Restart,
    LostAnswer,
    LateMessage,
    LateCheck,
    Interrupted,
    OtherChecks,
}
use Kind::*;

pub const KINDS: [Kind; 37] = [
    EmptyLine,
    Comment,
    Spaces,
    Type,
    LoseLine,
    RepeatLine,
    MoveLine,
    TakeLine,
    TakeText,
    MoveFunction,
    OtherWord,
    Link,
    Cut,
    Repair,
    Circle,
    Rename,
    OwnName,
    RenameFolder,
    Move,
    Copy,
    MakeAgain,
    Class,
    Switch,
    Remove,
    RemoveMany,
    AddModel,
    Numbers,
    Undo,
    Redo,
    Check,
    Fix,
    Restart,
    LostAnswer,
    LateMessage,
    LateCheck,
    Interrupted,
    OtherChecks,
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Op {
    /// In which window of Studio.
    pub window: usize,
    pub kind: Kind,
    pub numbers: [u32; 3],
}

impl std::fmt::Display for Op {
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [a, b, c] = self.numbers;
        write!(out, "{} {:?} {a} {b} {c}", self.window, self.kind)
    }
}

impl Op {
    pub fn parse(text: &str) -> Option<Self> {
        let [window, kind, a, b, c] = text.split(' ').collect::<Vec<_>>()[..] else { return None };
        let number = |text: &str| text.parse().ok();
        Some(Self {
            window: window.parse().ok()?,
            kind: *KINDS.iter().find(|known| format!("{known:?}") == kind)?,
            numbers: [number(a)?, number(b)?, number(c)?],
        })
    }
}

fn mix(pick: u32, id: usize) -> u64 {
    let mut word = (u64::from(pick) << 32 | id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    word ^= word >> 29;
    word.wrapping_mul(0xbf58_476d_1ce4_e5b9) >> 7
}

/// Picks one of these. If another one is left out, the choice stays the same.
fn choose(pick: u32, among: impl IntoIterator<Item = usize>) -> Option<usize> {
    among.into_iter().min_by_key(|id| mix(pick, *id))
}

/// Only whole lines of plain code, so that a line more or less can't be inside a text.
fn has_plain_lines(source: &str) -> bool {
    !source.contains("[[") && !source.contains("[=") && !source.lines().any(|line| line.ends_with(['\\', '`']))
}

/// A small game in which a change of the second script matters to another one.
pub struct Link {
    pub scripts: Vec<Start>,
    /// What this part of its text becomes.
    text: Option<(String, String)>,
    name: Option<String>,
}

/// One for each kind of fact that a check can depend on, and for some mistakes that were there before.
pub fn links() -> &'static [Link] {
    static LINKS: LazyLock<Vec<Link>> = LazyLock::new(|| {
        let file = Json::parse(include_str!("links.json")).expect("JSON");
        file.list().expect("games").iter().map(link).collect()
    });
    &LINKS
}

fn link(game: &Json) -> Link {
    let text = |name| game.get(name).and_then(Json::text).map(str::to_owned);
    let folder = text("kind").expect("a kind").replace(' ', "");
    let script = |script: &Json| {
        let pair: Vec<&str> = script.list().expect("a script").iter().filter_map(Json::text).collect();
        let gives = pair[1].lines().any(|line| line.starts_with("return"));
        let class = if gives { "ModuleScript" } else { "Script" };
        (format!("ServerScriptService.{folder}.{}", pair[0]), class.to_owned(), pair[1].to_owned())
    };
    let scripts = game.get("scripts").and_then(Json::list).expect("scripts").iter().map(script).collect();
    Link { scripts, text: text("from").zip(text("to")), name: text("name") }
}

pub struct World {
    pub things: Things,
    pub numbers: Vec<&'static str>,
    start: Vec<Start>,
    /// The text that each script began with.
    first: BTreeMap<Id, Arc<str>>,
    next: Id,
    done: Vec<Things>,
    undone: Vec<Things>,
}

impl World {
    pub fn new(start: &[Start]) -> Self {
        let mut world = Self {
            things: Things::new(),
            numbers: Vec::new(),
            start: start.to_vec(),
            first: BTreeMap::new(),
            next: 1,
            done: Vec::new(),
            undone: Vec::new(),
        };
        for service in SERVICES {
            world.add(folder(service, service, None));
        }
        for (path, class, source) in start {
            let mut parts: Vec<&str> = path.split('.').collect();
            let name = parts.pop().unwrap_or_default();
            // Names on their own are from tests with files, which have no place.
            let mut at = if parts.first().is_some_and(|first| SERVICES.contains(first)) { None } else { Some(1) };
            for part in parts {
                let is_it =
                    |(_, thing): &(&Id, &Thing)| &*thing.name == part && thing.parent == at && thing.source.is_none();
                let known = world.things.iter().find(is_it).map(|(id, _)| *id);
                at = Some(known.unwrap_or_else(|| world.add(folder(part, "Folder", at))));
            }
            world.add_script(name, class, at, source);
        }
        world
    }

    fn add(&mut self, thing: Thing) -> Id {
        let id = self.next;
        self.next += 1;
        self.first.extend(thing.source.clone().map(|source| (id, source)));
        self.things.insert(id, thing);
        id
    }

    fn add_script(&mut self, name: &str, class: &str, parent: Option<Id>, source: &str) {
        let class = CLASSES.into_iter().find(|known| *known == class).unwrap_or("Script");
        self.add(Thing { class, source: Some(source.into()), ..folder(name, "Script", parent) });
    }

    pub fn scripts(&self) -> impl Iterator<Item = Id> + '_ {
        self.things.iter().filter(|(_, thing)| thing.source.is_some()).map(|(id, _)| *id)
    }

    /// The full name, worked out without the program.
    pub fn path(&self, id: Id) -> String {
        let mut names = Vec::new();
        let mut at = Some(id);
        while let Some(thing) = at.map(|id| &self.things[&id]) {
            names.push(if thing.name.trim().is_empty() { "(blank name)" } else { &thing.name });
            at = thing.parent;
        }
        names.reverse();
        names.join(".")
    }

    fn is_inside(&self, id: Id, around: Id) -> bool {
        let mut at = Some(id);
        while let Some(id) = at {
            if id == around {
                return true;
            }
            at = self.things.get(&id).and_then(|thing| thing.parent);
        }
        false
    }

    fn remove(&mut self, id: Id) {
        let gone: Vec<Id> = self.things.keys().copied().filter(|other| self.is_inside(*other, id)).collect();
        self.things.retain(|other, _| !gone.contains(other));
    }

    fn start(&self, pick: u32) -> &Start {
        &self.start[choose(pick, 0..self.start.len()).expect("a game has scripts")]
    }

    pub fn write(&mut self, id: Id, source: &str) {
        self.things.get_mut(&id).expect("it is there").source = Some(source.into());
    }

    /// Does something to the game that can be undone.
    pub fn step(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.things.clone();
        change(self);
        if before != self.things {
            self.done.push(before);
            self.undone.clear();
            if self.done.len() > MOST_STEPS_BACK {
                self.done.remove(0);
            }
        }
    }

    /// Does one of the changes that happen to the game itself.
    pub fn change(&mut self, op: &Op) {
        let [a, b, c] = op.numbers;
        match op.kind {
            Undo | Redo => {
                let (from, to) = if op.kind == Undo {
                    (&mut self.done, &mut self.undone)
                } else {
                    (&mut self.undone, &mut self.done)
                };
                if let Some(things) = from.pop() {
                    to.push(std::mem::replace(&mut self.things, things));
                }
            }
            Numbers => self.numbers = [&[][..], &["AssetId", "Id"], &["Setup", "id"]][a as usize % 3].to_vec(),
            RenameFolder => {
                let folders = self.things.iter().filter(|(_, thing)| thing.source.is_none()).map(|(id, _)| *id);
                let Some(id) = choose(a, folders) else { return };
                let name = ["Folder", "Shop", " ", "A.B", "Workspace"][b as usize % 5];
                self.step(|world| world.rename(id, name));
            }
            AddModel => self.step(|world| world.add_model(op.numbers)),
            Link => {
                let links = links();
                let link = |id: Id| {
                    links.iter().find(|link| link.scripts.get(1).is_some_and(|script| *script.2 == *self.first[&id]))
                };
                let Some(id) = choose(a, self.scripts().filter(|id| link(*id).is_some())) else { return };
                let link = link(id).expect("it was just found");
                self.step(|world| world.follow(id, link));
            }
            _ => {
                let Some(id) = choose(a, self.scripts()) else { return };
                self.step(|world| world.change_script(id, op.kind, b, c));
            }
        }
    }

    fn rename(&mut self, id: Id, name: &str) {
        self.things.get_mut(&id).expect("it is there").name = name.into();
    }

    /// Does what changes in this game, or takes it back if it was done already.
    fn follow(&mut self, id: Id, link: &Link) {
        let Thing { name, source, .. } = self.things[&id].clone();
        let source = source.expect("only scripts get here");
        if let Some((from, to)) = &link.text {
            let is_done = !to.is_empty() && source.contains(to) && (to.contains(from) || !source.contains(from));
            let (from, to) = if is_done { (to, from) } else { (from, to) };
            self.write(id, &source.replacen(from, to, 1));
        }
        if let Some(other) = &link.name {
            let own = link.scripts[1].0.rsplit('.').next().unwrap_or_default();
            self.rename(id, if *name == **other { own } else { other });
        }
    }

    fn add_model(&mut self, [a, b, c]: [u32; 3]) {
        let count = 1 + c as usize % 4;
        if self.scripts().count() + count > MOST_SCRIPTS {
            return;
        }
        let place = choose(a, self.things.keys().copied());
        let model = self.add(folder("Model", "Model", place));
        for number in 0..count as u32 {
            let (path, class, source) = self.start(b.wrapping_add(number)).clone();
            self.add_script(path.rsplit('.').next().unwrap_or_default(), &class, Some(model), &source);
        }
    }

    fn change_script(&mut self, id: Id, kind: Kind, b: u32, c: u32) {
        let thing = self.things[&id].clone();
        let source = thing.source.clone().expect("only scripts get here");
        match kind {
            Rename => {
                let (path, ..) = self.start(b);
                let name = path.rsplit('.').next().unwrap_or_default().to_owned();
                self.rename(id, &if c.is_multiple_of(8) { name.to_lowercase() } else { name });
            }
            OwnName => self.rename(id, &format!("Name{}", b % 5)),
            Move => {
                let places = self.things.keys().copied().filter(|place| !self.is_inside(*place, id));
                let place = choose(b, places);
                self.things.get_mut(&id).expect("it is there").parent = place;
            }
            Copy if self.scripts().count() < MOST_SCRIPTS => _ = self.add(thing),
            MakeAgain => {
                self.remove(id);
                self.add(thing);
            }
            Class => {
                let thing = self.things.get_mut(&id).expect("it is there");
                thing.class = CLASSES[b as usize % 3];
                thing.run = CONTEXTS[c as usize % 3];
            }
            Switch => self.things.get_mut(&id).expect("it is there").is_enabled ^= true,
            Remove => self.remove(id),
            RemoveMany => {
                let scripts: Vec<Id> = self.scripts().filter(|other| mix(b, *other).is_multiple_of(3)).collect();
                for id in scripts {
                    if self.things.contains_key(&id) {
                        self.remove(id);
                    }
                }
            }
            Circle => {
                let Some(other) = choose(b, self.scripts().filter(|other| *other != id)) else { return };
                for (one, two) in [(id, other), (other, id)] {
                    let (name, source) = (self.things[&two].name.clone(), self.things[&one].source.clone());
                    let line = format!("local Needed = require(script.Parent.{name})");
                    self.write(one, &format!("{line}\n{}", source.expect("a script")));
                }
            }
            _ => {
                if let Some(changed) = self.edited(id, &source, kind, b, c) {
                    self.write(id, &changed);
                }
            }
        }
    }

    /// The text after an edit.
    fn edited(&self, id: Id, source: &str, kind: Kind, b: u32, c: u32) -> Option<String> {
        let mut lines: Vec<&str> = source.lines().collect();
        let count = lines.len();
        let place = b as usize % (count + 1);
        // One that is there.
        let line = b as usize % count.max(1);
        let made;
        match kind {
            EmptyLine | Comment | Spaces if !has_plain_lines(source) => return None,
            EmptyLine => lines.insert(place, ""),
            Comment => lines.insert(place, ["-- a note", "\t-- TODO: later", "--"][c as usize % 3]),
            Spaces => {
                made = format!("  {}  ", lines.get(line)?);
                lines[line] = &made;
            }
            Type => {
                let (_, _, other) = self.start(c);
                let whole = other.lines().nth(b as usize % other.lines().count().max(1))?;
                let end = whole.floor_char_boundary(1 + (c >> 8) as usize % whole.len().max(1));
                lines.insert(place, &whole[..end]);
            }
            LoseLine if count > 0 => _ = lines.remove(line),
            RepeatLine if count > 0 => lines.insert(line, lines[line]),
            MoveLine if count > 0 => {
                let moved = lines.remove(line);
                lines.insert(c as usize % count, moved);
            }
            TakeLine => {
                let (_, _, other) = self.start(c);
                lines.insert(place, other.lines().nth(b as usize % other.lines().count().max(1))?);
            }
            TakeText => return Some(self.start(b).2.clone()),
            MoveFunction => {
                // From a line at the left edge to its "end" at the left edge.
                let blocks: Vec<(usize, usize)> = (0..count)
                    .filter(|at| lines[*at].contains("function") && !lines[*at].starts_with(['\t', ' ']))
                    .filter_map(|at| Some((at, at + (at..count).position(|to| lines[to].starts_with("end"))?)))
                    .collect();
                let (first, last) = *blocks.get(b as usize % blocks.len().max(1))?;
                let block: Vec<&str> = lines.drain(first..=last).collect();
                // To another line at the left edge, or to the end.
                let edges = (0..lines.len()).filter(|at| lines[*at].starts_with(|c: char| c.is_ascii_alphabetic()));
                let to = choose(c, edges.filter(|at| !lines[*at].starts_with("end"))).unwrap_or(lines.len());
                lines.splice(to..to, block);
            }
            OtherWord => {
                let (_, _, other) = self.start(c);
                let words = |text: &'_ str| -> Vec<String> {
                    let all = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
                    let mut all: Vec<_> =
                        all.filter(|word| word.len() > 2 && !word.starts_with(|c: char| c.is_ascii_digit())).collect();
                    all.sort_unstable();
                    all.dedup();
                    all.into_iter().map(str::to_owned).collect()
                };
                let (from, to) = (words(source), words(other));
                let from = from.get(b as usize % from.len().max(1))?;
                let to = to.get((c >> 8) as usize % to.len().max(1))?;
                return Some(source.replace(from.as_str(), to));
            }
            Cut => {
                let end = source.floor_char_boundary(b as usize % (source.len() + 1));
                return Some(source[..end].into());
            }
            Repair => return self.first.get(&id).map(|first| first.to_string()),
            _ => return None,
        }
        Some(lines.join("\n"))
    }
}

fn folder(name: &str, class: &'static str, parent: Option<Id>) -> Thing {
    Thing { name: name.into(), class, parent, source: None, run: "Legacy", is_enabled: true }
}
