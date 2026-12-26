//! Finds mistakes between scripts: calling a function that isn't there, modules stuck waiting for each
//! other, and remotes that nobody listens to. It stays quiet whenever a module is too clever to be sure.

use std::sync::Arc;

use super::checker::{Checking, Edit, Problem};
use super::facts::{At, Call, File, FileId, Step, Target};
use super::parse::{Parsed, Range};
use super::timings::{self, Part};
use super::token::Kind;
use super::util::{has_any, Map, Set};
use super::whole::Ask;
use crate::budget;
use crate::picture::Sort;
use crate::remotes::Reach;

/// A function that a module gives to other scripts. We can't always see its parameters.
#[derive(Clone, Default, PartialEq, Hash, Debug)]
pub struct Def<'a> {
    pub method: bool,
    pub params: Option<Vec<&'a str>>,
}

/// What a type says, as far as the script that has it knows.
#[derive(Clone, PartialEq, Hash, Debug)]
pub enum Typed<'a> {
    Is(Sort),
    /// The type with this name that a module exports.
    Of(Target<'a>, Arc<str>),
}

/// What a module gives to the scripts that require it.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Module<'a> {
    /// We can't be sure of the whole list.
    pub open: bool,
    pub defs: Map<&'a str, Def<'a>>,
    /// The modules that it needs right away, and in which line.
    pub loads: Vec<(Target<'a>, u32)>,
    /// It is just another name for this module.
    pub is: Option<Target<'a>>,
    /// The modules, and the functions of others, that are in it.
    pub holds: Map<&'a str, Target<'a>>,
    /// What each function of it gives, if that is an object of a class, or a module.
    pub makes: Map<&'a str, Target<'a>>,
    /// The classes that it is built on.
    pub extends: Vec<Target<'a>>,
    /// The types that it exports.
    pub types: Vec<(Arc<str>, Typed<'a>)>,
}

/// Who listens to a remote.
#[derive(Clone, PartialEq, Hash, Debug)]
pub struct Heard<'a> {
    pub params: Vec<&'a str>,
    pub call: Option<Arc<Call<'a>>>,
}

/// What one script tells about its connections to others.
#[derive(Default, PartialEq)]
pub struct Learned<'a> {
    pub module: Module<'a>,
    /// Functions that this script adds to a module.
    pub patched: Vec<(Target<'a>, &'a str)>,
    pub heard: Vec<(&'a str, Heard<'a>)>,
    /// What it can hear without saying the name.
    pub hears: Vec<Reach>,
    pub mentioned: Set<&'a str>,
}

/// The names inside "{ start = f, stop = g }".
fn keys_of<'a>(p: &Parsed<'a>, open: At, info: &mut Module<'a>) {
    let (mut index, last) = (open + 1, p.end_of(open));
    while index < last {
        let is_named = p.code(index + 1) == "=";
        if is_named && p.is_name(index) {
            add_def(p, info, index, index + 2);
        }
        let value = p.first_value(if is_named { index + 2 } else { index }, last - 1);
        index = value.map_or(index + 1, |value| (value.last + 1).max(index + 1));
        if matches!(p.code(index), "," | ";") {
            index += 1;
        }
    }
}
fn def_at<'a>(p: &Parsed<'a>, index: At) -> Def<'a> {
    Def { method: false, params: p.function_at(index).map(|func| p.functions[func].params.clone()) }
}

/// Adds the value at `value` to what a module gives, under the name at `name`.
fn add_def<'a>(p: &Parsed<'a>, info: &mut Module<'a>, name: At, value: At) {
    let name = p.code(name);
    info.defs.insert(name, def_at(p, value));
    match p.first_value(value, p.size()).and_then(|value| p.taken_at(value)) {
        Some(target) => _ = info.holds.insert(name, target),
        None => _ = info.holds.remove(name),
    }
}

fn describe<'a>(p: &Parsed<'a>, file: &File<'a>) -> Module<'a> {
    let size = p.size();
    let mut info = Module { open: true, loads: p.loads.clone(), extends: file.extends.clone(), ..Module::default() };
    p.find_made(&mut info.makes);
    info.types = p.exports.iter().map(|(name, sort)| (name.clone(), p.typed(*sort))).collect();
    let Some(at) = p.return_at else { return info };
    let at = if (p.code(at + 1), p.code(at + 2), p.code(at + 3)) == ("table", ".", "freeze") { at + 4 } else { at };
    info.is = p.first_value(at + 1, size).and_then(|value| p.taken_at(value)).filter(|target| target.is_whole());
    if p.code(at + 1) == "{" && p.end_of(at + 1) >= size - 1 {
        info.open = false;
        keys_of(p, at + 1, &mut info);
        return info;
    }
    if !p.is_name(at + 1) || at + 1 < size && !matches!(p.code(at + 2), ";" | ")") {
        return info;
    }
    let name = p.code(at + 1);
    info.open = false;
    let mut made = 0;
    for index in 1..=size {
        if p.code(index) != name || p.is_part(index) {
            continue;
        }
        let (before, after) = (p.code(index - 1), p.code(index + 1));
        if after == "=" {
            made += 1;
            let is_whole = || p.first_value(index + 2, size).is_some_and(|value| value.last == p.end_of(index + 2));
            if p.code(index + 2) == "{" && is_whole() {
                keys_of(p, index + 2, &mut info);
            } else {
                info.open = true;
            }
        } else if after == "[" {
            let close = p.end_of(index + 1);
            if p.code(close + 1) == "=" {
                match p.text(index + 2).filter(|_| close == index + 3) {
                    Some(key) => _ = info.defs.insert(key, Def::default()),
                    None => info.open = true,
                }
            }
        } else if matches!(after, "." | ":") && before == "function" {
            if let (Some(func), "(" | "<") = (p.function_at(index - 1), p.code(index + 3)) {
                let func = &p.functions[func];
                let def = Def { method: func.method, params: Some(func.params.clone()) };
                info.defs.insert(p.code(index + 2), def);
            }
        } else if after == "." && p.code(index + 3) == "=" {
            add_def(p, &mut info, index + 2, index + 4);
        } else if matches!(before, "(" | ",") && matches!(after, ")" | ",") {
            // Another function gets the whole module and may add to it. "setmetatable(object, Class)" doesn't.
            let is_class = before == "," && after == ")";
            let mut open = index - 1;
            while open > 0 && p.code(open) != "(" {
                open = p.open_of(open).unwrap_or(open) - 1;
            }
            if !(is_class && p.code(open - 1) == "setmetatable") {
                info.open = true;
            }
        }
    }
    info.open |= made != 1;
    info
}

/// The remote that a message is sent through at `index`.
fn fires_at<'a>(p: &Parsed<'a>, index: At) -> Option<&'a str> {
    if matches!(p.code(index), "FireServer" | "InvokeServer") && p.code(index - 1) == ":" {
        p.name_ending(index - 2)
    } else {
        None
    }
}
/// Is the thing that ends at `index` just a name, not part of a path?
fn is_bare(p: &Parsed, index: At) -> bool {
    p.is_name(index) && !p.is_part(index)
}

pub fn learn<'a>(p: &Parsed<'a>, file: &File<'a>) -> Learned<'a> {
    let mut all = Learned::default();
    if file.module.is_some() {
        all.module = describe(p, file);
    }
    // A script that only makes the remotes knows all their names, but doesn't listen to them.
    let is_remote = |at: At| {
        p.text(at).is_some_and(|text| matches!(text, "RemoteEvent" | "RemoteFunction" | "UnreliableRemoteEvent"))
    };
    let only_makes = !file.hears_players && p.mentions.contains("Instance") && (1..=p.size()).any(is_remote);
    let mut fired: Set<&str> = Set::default();
    for index in 1..=p.size() {
        let (kind, value) = (p.kind(index), p.code(index));
        let word = p.value(index);
        if kind != Some(Kind::Symbol) && word.len() > 2 && !(only_makes && kind == Some(Kind::Text)) {
            all.mentioned.insert(word);
        }
        if let Some(name) = fires_at(p, index) {
            fired.insert(name);
        } else if matches!(value, "OnServerEvent" | "OnServerInvoke") && p.code(index - 1) == "." {
            learn_listener(p, index, &mut all);
        } else if p.code(index + 1) == "." && (p.code(index + 3) == "=" || p.code(index - 1) == "function") {
            if let Some(patched) = p.aliases.get(p.name(index)) {
                all.patched.push((patched.itself(), p.code(index + 2)));
            }
        }
    }
    all.mentioned.retain(|name| !fired.contains(name));
    all
}

fn learn_listener<'a>(p: &Parsed<'a>, index: At, all: &mut Learned<'a>) {
    // for name, handler in handlers do folder[name].OnServerEvent:Connect(handler) end
    let open = p.open_of(index - 2).filter(|open| p.is_name(open + 1) && p.end_of(*open) == open + 2);
    if let Some(holder) = open.and_then(|open| p.loop_table.get(p.name(open + 1))) {
        let before = all.heard.len();
        for func in p.owned_by(holder.text).iter().map(|number| &p.functions[*number]) {
            if let Some(name) = func.name {
                all.heard.push((name, Heard { params: func.params.clone(), call: None }));
            }
        }
        for at in p.refs.get(*holder).into_iter().flatten() {
            if p.code(at - 3) == "=" && p.is_name(at - 4) {
                let heard = Heard { params: Vec::new(), call: Some(p.call_at(*at)) };
                all.heard.push((p.code(at - 4), heard));
            }
        }
        if all.heard.len() > before {
            return;
        }
    }
    let remote = p.name_ending(index - 2);
    let is_unknown = is_bare(p, index - 2) && !p.paths.contains(p.name(index - 2));
    let Some(remote) = remote.filter(|_| !is_unknown) else {
        let reaches = p.remotes.heard.iter().find(|(at, _)| p.index_of(*at) == Some(index));
        // Without a syntax tree nobody knows what it is.
        let reaches = reaches.map_or(&[Reach::Any][..], |(_, reaches)| reaches);
        for reach in reaches {
            if !all.hears.contains(reach) {
                all.hears.push(reach.clone());
            }
        }
        return;
    };
    let at = if p.code(index + 1) == ":" { index + 4 } else { index + 2 };
    let func = p.function_here(at);
    let is_elsewhere =
        func.is_none() && p.is_name(at) && p.code(at + 1) == "." && p.is_name(at + 2) && p.code(at + 3) != "(";
    let heard = Heard {
        params: func.map_or_else(Vec::new, |func| p.functions[func].params.clone()),
        call: is_elsewhere.then(|| p.call_at(at + 2)),
    };
    all.heard.push((remote, heard));
}

/// How many letters differ, to suggest the name that was probably meant.
fn difference(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.bytes().enumerate() {
            let cost = usize::from(!x.eq_ignore_ascii_case(&y));
            let best = (row[j + 1] + 1).min(row[j] + 1).min(corner + cost);
            corner = std::mem::replace(&mut row[j + 1], best);
        }
    }
    row[b.len()]
}
fn closest<'a>(name: &str, defs: &Map<&'a str, Def<'a>>) -> Option<&'a str> {
    let most = (name.len() / 2).max(3);
    let scores = defs.keys().map(|other| (difference(name, other), *other));
    scores.filter(|(score, _)| *score <= most).min().map(|(_, name)| name)
}

/// The shortest circle of modules that starts and ends at this one. It has to be in one.
fn circle(start: FileId, game: Ask) -> Option<Vec<FileId>> {
    let mut came_from: Map<FileId, FileId> = Map::default();
    let (mut queue, mut position) = (vec![start], 0);
    let knot = game.knot(start);
    while position < queue.len().min(4999) {
        let current = queue[position];
        position += 1;
        budget::tick();
        for (file, _) in game.loads(current) {
            if file == start {
                let (mut path, mut at) = (vec![start, current], current);
                while at != start {
                    at = came_from[&at];
                    path.push(at);
                }
                path.reverse();
                return Some(path);
            }
            // Whatever isn't in the same knot can't lead back.
            if !came_from.contains_key(&file) && knot.is_some() && game.knot(file) == knot {
                came_from.insert(file, current);
                queue.push(file);
            }
        }
    }
    None
}

impl<'a> Checking<'_, 'a> {
    pub fn check_links(&mut self) {
        let Some(game) = self.game else { return };
        let _timer = timings::part(Part::Links);
        self.check_circle();
        let p = self.p;
        for index in 1..=p.size() {
            if p.is_name(index) {
                let is_call = p.is_name(index + 2) && p.code(index + 3) == "(";
                let separator = p.code(index + 1);
                let is_first = !p.is_part(index) && p.code(index - 1) != "function";
                if is_call && matches!(separator, "." | ":") {
                    // "All.Shop.buy()", but not "self.All.Shop.buy()".
                    let is_second = || p.code(index - 1) == "." && !p.is_part(index - 2);
                    let module = p.stands_for(index + 2).filter(|module| is_first || !module.is_whole() && is_second());
                    match module {
                        Some(module)
                            if !module.is_made() && !(module.is_whole() && p.parts.contains(p.name(index))) =>
                        {
                            self.check_module_call(index, module)
                        }
                        None if is_first && separator == "." => self.check_object_call(index),
                        _ => {}
                    }
                    if separator == "." && p.code(index - 1) == "." {
                        self.check_part_call(index);
                    }
                }
            }
            if let Some(remote) = fires_at(p, index) {
                self.check_message(index, remote, game);
            }
        }
    }

    fn check_circle(&mut self) {
        let (Some(game), Some(_)) = (self.game, self.p.module) else { return };
        let own = self.file.script as FileId;
        if game.knot(own).is_none() {
            return;
        }
        let Some(path) = circle(own, game) else { return };
        if path.iter().any(|file| game.name_in_knot(own) > game.name_in_knot(*file)) {
            return; // Report each circle once.
        }
        let step = |(position, file): (usize, &FileId)| {
            let next = path.get(position + 1).unwrap_or(&path[1]);
            let line = game.loads(*file).find(|(other, _)| other == next).map_or(0, |(_, line)| line);
            Step { file: *file, line }
        };
        let trail: Vec<Step> = path.iter().enumerate().map(step).collect();
        self.report(Problem { trail: trail.clone(), ..Problem::new("load-loop", trail[0].line) });
    }

    /// The fix for a call that needs the other separator.
    fn swap(&self, index: At, right: &str, todo: String) -> Problem {
        let token = self.p.token(index + 1).expect("the separator was read before");
        let edit = Edit {
            start: token.start(),
            end: token.end(),
            text: right.into(),
            line: token.line,
            old: token.value.into(),
        };
        Problem { todo: Some(todo), edits: vec![edit], ..Problem::new("wrong-call", self.p.line(index)) }
    }
    fn wrong_dot(&self, index: At) -> Problem {
        let (name, called) = (self.p.code(index), self.p.code(index + 2));
        self.swap(index, ":", format!("Write {name}:{called}(...) instead of {name}.{called}(...)."))
    }

    /// Does the script look whether "Module.name" is there, as in: if Module.name then Module.name() end
    fn asks_for(&self, call: At) -> bool {
        let p = self.p;
        (1..=p.size()).any(|index| {
            p.code(index) == p.code(call)
                && p.code(index + 1) == "."
                && p.code(index + 2) == p.code(call + 2)
                && (matches!(p.code(index - 1), "if" | "elseif" | "not" | "and" | "or")
                    || matches!(p.code(index + 3), "then" | "and" | "or" | "==" | "~="))
                && p.code(index + 3) != "("
        })
    }

    fn check_module_call(&mut self, index: At, module: Target<'a>) {
        let (p, game) = (self.p, self.game.expect("only called with a game"));
        let (name, separator, called) = (p.code(index), p.code(index + 1), p.code(index + 2));
        let reached = game.reach(module);
        let (module, None) = (reached.module, reached.part) else { return };
        let Some(info) = game.only_module(module) else { return };
        let word = module.name;
        let Some(def) = info.defs.get(called) else {
            // "Maid: typeof(Maid)" is a type, not a call.
            let is_type = separator == ":" && called == "typeof";
            let is_patched = game.is_patched(module, called);
            if !info.open && !is_patched && !is_type && !self.asks_for(index) {
                let todo = closest(called, &info.defs)
                    .map(|meant| format!("Did you mean \"{meant}\"? If not, add \"{called}\" to {word}."));
                let why =
                    format!("{word} has no function called \"{called}\", so this line stops the script with an error.");
                let line = p.line(index);
                self.report(Problem { why: Some(why), todo, ..Problem::new("missing-function", line) });
            }
            return;
        };
        let Some(params) = &def.params else { return };
        let given = p.arguments(index + 3);
        if is_rest(p, &given) {
            return;
        }
        let is_shifted = if def.method && separator == "." {
            let passes_object = given.first().is_some_and(|first| {
                first.first == first.last
                    && (p.code(first.first) == name
                        || p.code(first.first) == "self"
                        || p.value(first.first).eq_ignore_ascii_case(module.name))
            });
            !params.is_empty() && given.len() <= params.len() && !passes_object
        } else if !def.method && separator == ":" {
            let owner = params.first().map_or_else(|| "self".into(), |first| first.to_ascii_lowercase());
            !matches!(owner.as_str(), "self" | "_" | "class" | "this" | "...") && given.len() >= params.len()
        } else {
            false
        };
        if is_shifted {
            let right = if separator == "." { ":" } else { "." };
            let todo = format!("Write {name}{right}{called}(...) instead of {name}{separator}{called}(...).");
            self.report(self.swap(index, right, todo));
        }
    }

    /// "profile.Release()" where the only functions called Release belong to objects: function Profile:Release()
    fn check_object_call(&mut self, index: At) {
        let (p, game) = (self.p, self.game.expect("only called with a game"));
        let name = p.code(index);
        let Some(methods) = game.methods(p.code(index + 2)).filter(|methods| methods.is_object(name)) else { return };
        let given = p.arguments(index + 3);
        let passes_object = given.first().is_some_and(|first| p.code(first.last) == name);
        if given.len() <= methods.most && !passes_object && !is_rest(p, &given) {
            self.report(self.wrong_dot(index));
        }
    }

    /// "self.wallet.Add(5)" where Wallet:Add needs the object before the dot.
    fn check_part_call(&mut self, index: At) {
        let (p, game) = (self.p, self.game.expect("only called with a game"));
        let name = p.code(index);
        let Some(like) = game.module_in_any_case(name) else { return };
        let class = game.only_module(Target::by_name(like)).filter(|_| Some(like) != p.module);
        let method = class.and_then(|class| class.defs.get(p.code(index + 2))).filter(|def| def.method);
        let Some(params) = method.and_then(|method| method.params.as_ref()) else { return };
        let given = p.arguments(index + 3);
        let passes_object = given.first().is_some_and(|first| p.code(first.last) == name || p.single(*first) == "self");
        if given.len() <= params.len() && !passes_object && !is_rest(p, &given) {
            self.report(self.wrong_dot(index));
        }
    }

    fn check_message(&mut self, index: At, remote: &str, game: Ask<'_, 'a>) {
        let p = self.p;
        let is_known = !is_bare(p, index - 2) || p.paths.contains(p.name(index - 2));
        let Some((file, listener)) = game.heard(remote) else {
            let sent = p.remotes.sent.iter().find(|sent| p.index_of(sent.at) == Some(index));
            let way = sent.map(|sent| &*sent.steps);
            if is_known && !game.hears(remote, way) && !game.is_mentioned(remote) {
                self.report(Problem::new("unheard-remote", p.line(index)));
            }
            return;
        };
        let mut params = &listener.params;
        if let Some(call) = &listener.call {
            let world = self.world();
            let found = world.candidates(call, file);
            if found.exact && found.len() == 1 {
                params = &world.record(found[0]).params;
            }
        }
        let [first, second, ..] = params[..] else { return };
        let maybe_player = [
            "player", "plr", "target", "other", "victim", "who", "from", "to", "friend", "user", "opponent", "partner",
        ];
        if first == "..." || second == "..." || has_any(second, &maybe_player) {
            return;
        }
        let Some(sent) = p.arguments(index + 1).into_iter().next() else { return };
        let is_local = |range: &Range| p.code(range.last) == "LocalPlayer";
        if is_local(&sent) || sent.first == sent.last && p.assigned.get(p.name(sent.first)).is_some_and(is_local) {
            let todo =
                format!("Leave the player out: start with \"{second}\", because Roblox adds the player for you.");
            self.report(Problem { todo: Some(todo), ..Problem::new("player-sent-twice", p.line(index)) });
        }
    }
}

/// Is the last argument "..."? Then we can't tell how many there are.
fn is_rest(p: &Parsed, given: &[Range]) -> bool {
    given.last().is_some_and(|last| p.code(last.last) == "...")
}
