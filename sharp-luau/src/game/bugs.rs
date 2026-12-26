//! Finds serious bugs: lost progress, frozen games, and loops that pile up.

use std::cell::OnceCell;

use super::checker::{Checking, Edit, Handler, Problem};
use super::facts::{self, At, File, Harm, Id, Step, OWN};
use super::follow::{Goal, Seen};
use super::learn::Guards;
use super::parse::{is_frame_event, Parsed, Range};
use super::side::Side;
use super::timings::{self, Part};
use super::token;
use super::trace::own;
use super::util::{is_money, Set};
use super::whole::Ask;
use crate::lint::roblox::api;
use crate::loops::{self, Act, Kind};
use crate::picture::Why;

fn makes_store(name: &str) -> bool {
    matches!(name, "GetDataStore" | "GetOrderedDataStore" | "GetGlobalDataStore")
}
/// Does this call on a store save (true) or load (false)?
fn writes(name: &str) -> Option<bool> {
    match name {
        "GetAsync" | "GetSortedAsync" => Some(false),
        "SetAsync" | "UpdateAsync" | "IncrementAsync" | "RemoveAsync" => Some(true),
        _ => None,
    }
}
fn repeats(name: &str) -> bool {
    matches!(name, "CharacterAdded" | "PlayerAdded" | "Touched" | "CharacterAppearanceLoaded")
}

/// Words that can stand in front of a bracket without calling anything.
const KEYWORDS: [&str; 14] =
    ["and", "do", "else", "elseif", "function", "if", "in", "not", "or", "repeat", "return", "then", "until", "while"];

/// Does Roblox have something with this name that may take its time?
fn waits_in_roblox(name: &str) -> bool {
    matches!(
        name,
        "wait"
            | "Wait"
            | "WaitForChild"
            | "yield"
            | "InvokeServer"
            | "InvokeClient"
            | "Invoke"
            | "require"
            | "LoadCharacter"
            | "GetProductInfo"
            | "LoadAsset"
            | "LoadAssetVersion"
            | "IsFriendsWith"
            | "IsInGroup"
            | "GetRankInGroup"
            | "GetRoleInGroup"
            | "loadstring"
            | "getfenv"
    ) || name.ends_with("Async")
}

/// Each "while" and "repeat" of a script, by its line, and which kind of loop it is.
pub fn loops<'a>(p: &Parsed<'a>, mut file: File<'a>, game: Option<Ask<'_, 'a>>) -> Vec<(u32, Kind)> {
    let checking = Checking::new(p, &mut file, game);
    let is_loop = |index: &At| matches!(p.code(*index), "while" | "repeat") && p.is_name(*index);
    let kind = |index: At| Some((p.line(index), checking.loop_kind(index)?));
    (1..=p.size()).filter(is_loop).filter_map(kind).collect()
}

impl<'a> Checking<'_, 'a> {
    pub fn check_bugs(&mut self, guards: &Guards<'a>) {
        self.check_saves(guards);
        self.check_loops();
        self.check_sides();
    }

    // Saving and loading -----------------------------------------------------------------------

    fn is_guarded(&self, guards: &Guards, index: At) -> bool {
        let (p, world) = (self.p, self.world());
        p.around(index).any(|number| guards.functions.contains(&number) || world.is_protected(own(number)))
    }

    /// A save that stands alone can be wrapped. If its result is used, the owner must decide what to do.
    fn save_fix(&self, index: At) -> Vec<Edit> {
        let p = self.p;
        let (first, last) = (p.chain_start(index - 2), p.end_of(index + 1));
        let is_used = p.kind(last + 1) == Some(token::Kind::Symbol) && !matches!(p.code(last + 1), ";" | "(" | ")");
        if !p.starts_statement(first) || is_used || (first..=last).any(|at| p.code(at) == "...") {
            return Vec::new();
        }
        let (Some(from), Some(to)) = (p.token(first), p.token(last)) else { return Vec::new() };
        let old = p.source[from.start()..to.end()].to_owned();
        let text = format!(
            "do local saved, problem = pcall(function() {old} end) \
             if not saved then warn(\"Saving failed: \" .. tostring(problem)) end end"
        );
        vec![Edit { start: from.start(), end: to.end(), line: from.line, old, text }]
    }

    /// Does nothing look at the name at `ok`, which says since `from` if something worked? A variable from further out
    /// can be looked at anywhere in the script.
    fn is_ignored(&self, ok: At, from: At, inside: At) -> bool {
        let p = self.p;
        if p.code(ok) != "_" && p.code(ok - 1) != "local" {
            return !(1..=p.size()).any(|at| p.name(at) == p.name(ok) && !self.is_set_at(at));
        }
        let last = p.enclosing(inside).map_or(p.size(), |func| func.last);
        !(from..=last).any(|at| p.code(at) == p.code(ok))
    }

    /// Does the name at `index` only get a value there, as in "local ok, data" or "ok, data = ..."?
    fn is_set_at(&self, index: At) -> bool {
        let p = self.p;
        let (mut first, mut last) = (index, index);
        while p.code(first - 1) == "," && p.is_name(first - 2) {
            first -= 2;
        }
        while p.code(last + 1) == "," && p.is_name(last + 2) {
            last += 2;
        }
        p.code(first - 1) == "local" || (p.code(last + 1) == "=" && p.starts_statement(first))
    }

    /// "local ok, data = pcall(...)" where ok is never looked at again.
    /// `back` is the last pcall before it.
    fn check_load(&mut self, index: At, back: At) {
        let p = self.p;
        let close = p.end_of(back + 1);
        if close >= index
            && p.code(back - 1) == "="
            && p.is_name(back - 2)
            && p.code(back - 3) == ","
            && p.is_name(back - 4)
            && self.is_ignored(back - 4, close, back)
        {
            self.report(Problem::new("ignored-load-error", p.line(back)));
        }
    }

    fn check_saves(&mut self, guards: &Guards<'a>) {
        let _timer = timings::part(Part::Saves);
        let p = self.p;
        let mut stores: Set<&str> = Set::default();
        let may_store =
            ["GetDataStore", "GetOrderedDataStore", "GetGlobalDataStore"].iter().any(|name| p.mentions.contains(name));
        for index in 1..=if may_store { p.size() } else { 0 } {
            if p.code(index) == "=" && p.is_name(index - 1) {
                let Some(range) = p.first_value(index + 1, p.size()) else { continue };
                let mut inside = (range.first..=range.last).take_while(|at| p.function_at(*at).is_none());
                if inside.any(|at| makes_store(p.code(at))) {
                    stores.insert(p.code(index - 1));
                }
            }
        }
        let mut guard = None;
        for index in 1..=if may_store { p.size() } else { 0 } {
            if matches!(p.code(index), "pcall" | "xpcall") && p.code(index + 1) == "(" {
                guard = Some(index);
            }
            let Some(writes) = writes(p.code(index)).filter(|_| p.is_part(index)) else { continue };
            let open = p.open_of(index - 2);
            let is_store = match (p.code(index - 2), open) {
                ("]", Some(open)) => stores.contains(p.code(open - 1)), // stores[name]:GetAsync(key)
                (")", Some(open)) => makes_store(p.code(open - 1)),
                (name, _) => p.is_name(index - 2) && stores.contains(name),
            };
            if !is_store {
                continue;
            }
            if let (Some(guard), false) = (guard, writes) {
                self.check_load(index, guard);
            }
            if p.code(index - 1) == ":" && p.code(index + 1) == "(" && !self.is_guarded(guards, index) {
                let edits = if writes && p.is_name(index - 2) { self.save_fix(index) } else { Vec::new() };
                self.report(Problem { edits, ..Problem::new("unprotected-save", p.line(index)) });
            }
        }
        self.check_given_loads();
        self.check_raw_saves(guards);
        self.check_closing();
    }

    /// Progress is saved when a player leaves, but nothing saves it when the whole server stops.
    fn check_closing(&mut self) {
        let p = self.p;
        if self.game.map_or_else(|| p.mentions.contains("BindToClose"), |game| game.closes()) {
            return;
        }
        for handler in self.handlers_of("PlayerRemoving") {
            let world = self.world();
            let start = match handler {
                Handler::Here(func) => Some(own(func)),
                Handler::Elsewhere(index) => {
                    let found = world.candidates(&p.reference_to(index), OWN);
                    found.first().copied().filter(|_| found.len() == 1)
                }
            };
            let way = start.and_then(|id| world.way_to(id, |record| record.save_line, true, &mut Set::default()));
            let Some(way) = way else { continue };
            let line = match handler {
                Handler::Here(func) => p.functions[func].line,
                Handler::Elsewhere(index) => p.line(index),
            };
            let is_here = |step: &Step| step.file == OWN || step.file as usize == self.file.script;
            let saves_here = way.last().filter(|step| is_here(step)).map(|step| step.line);
            let trail = std::iter::once(Step { file: OWN, line }).chain(way).collect();
            self.report(Problem { trail, ..Problem::new("no-shutdown-save", saves_here.unwrap_or(line)) });
        }
    }

    /// "local _, data = Retry.run(Stores.read, ...)": the first result says whether loading worked.
    fn check_given_loads(&mut self) {
        let p = self.p;
        for given in p.handed() {
            let first = p.chain_start(given.index);
            if p.code(first - 1) != "="
                || !p.is_name(first - 2)
                || p.code(first - 3) != ","
                || !p.is_name(first - 4)
                || p.code(first - 5) != "local"
            {
                continue;
            }
            let (world, call) = (self.world(), p.call_at(given.index));
            let catches = matches!(call.name, "pcall" | "xpcall") || world.call_surely_has(&call, facts::GUARDS, OWN);
            let loads = || match given.func {
                Some(func) => world.surely_has(super::trace::own(func), facts::LOADS),
                None => world.call_surely_has(&p.call_at(given.range.last), facts::LOADS, OWN),
            };
            let ok = first - 4;
            if catches && loads() && (p.code(ok) == "_" || self.is_ignored(ok, p.end_of(given.index + 1), given.index))
            {
                self.report(Problem::new("ignored-load-error", p.line(given.index)));
            }
        }
    }

    /// "Store.write(...)" without protection, while others call it through pcall because it can fail.
    fn check_raw_saves(&mut self, guards: &Guards<'a>) {
        let p = self.p;
        for index in 1..=if self.game.is_some() { p.size() } else { 0 } {
            if !p.is_name(index) || p.code(index + 1) != "(" || p.code(index - 1) == "function" {
                continue;
            }
            let world = self.world();
            let found = world.candidates(&p.call_at(index), OWN);
            let Some(id) = found.first().filter(|_| found.exact && found.len() == 1) else { continue };
            let Some(raw_line) = world.record(*id).raw_line else { continue };
            if world.is_protected(*id) && !self.is_guarded(guards, index) {
                let line = p.line(index);
                let trail = vec![Step { file: OWN, line }, Step { file: id.file, line: raw_line }];
                self.report(Problem { trail, ..Problem::new("unprotected-save", line) });
            }
        }
    }

    // Loops ------------------------------------------------------------------------------------

    /// What a call does that is made, or a function that is handed over, at `index`. Nothing if it surely comes back at
    /// once. `callers` are the functions of this script that are being looked at already.
    fn act_at(&self, index: At, callers: &mut Vec<usize>) -> Option<Act> {
        let (p, world) = (self.p, self.world());
        let value = p.code(index);
        let is_call = p.code(index + 1) == "(";
        if matches!(value, "]" | ")") && is_call {
            return Some(Act::MayWait); // states[state]() may wait for as long as it wants.
        } else if !p.is_name(index) || KEYWORDS.contains(&value) || p.code(p.chain_start(index) - 1) == "function" {
            return None;
        }
        let is_given = matches!(p.code(index - 1), "(" | "," | ".") && matches!(p.code(index + 1), ")" | ",");
        if !is_call && !(is_given && (p.function_of(index).is_some() || waits_in_roblox(value))) {
            return None;
        }
        let call = p.call_at(index);
        let act = match world.follow(&call, OWN) {
            Ok(Goal::Here) => {
                let found = world.candidates(&call, OWN);
                let acts: Vec<_> = found.iter().map(|id| self.act_of(*id, callers)).collect();
                match acts[..] {
                    [act] => act,
                    _ => acts.iter().any(Option::is_some).then_some(Act::MayWait),
                }
            }
            _ if p.is_pause(index) => Some(Act::Waits),
            _ if waits_in_roblox(value) => Some(Act::MayWait),
            Ok(Goal::BuiltIn) => {
                // pcall(work) runs whatever "work" is.
                let runs = matches!(value, "pcall" | "xpcall") && p.function_here(index + 2).is_none();
                (runs && p.function_of(index + 2).is_none()).then_some(Act::MayWait)
            }
            // A method that Roblox has, and no script of this game.
            Err(_) if call.colon && api().methods.contains_key(value) => {
                self.game.is_some_and(|game| game.named(value).is_some()).then_some(Act::MayWait)
            }
            // Nobody gives this global a value here, and Roblox has none with this name. So it is no function that waits.
            Err(Why::Global) if call.receiver.is_none() && !p.assigned.contains(p.name(index)) => None,
            Err(_) => Some(Act::MayWait),
        };
        // Handing a function over isn't calling it.
        act.map(|act| if is_call { act } else { Act::MayWait })
    }

    /// What a call of this function does. The paths of other scripts aren't here, so there one wait anywhere is enough
    /// to leave it open.
    fn act_of(&self, id: Id, callers: &mut Vec<usize>) -> Option<Act> {
        if id.file != OWN {
            let world = self.world();
            return (world.has(id, facts::WAITS) || world.has(id, facts::OPEN)).then_some(Act::MayWait);
        }
        let paths = &self.p.flow;
        let func = &self.p.functions[id.index];
        let number = paths.function_at(self.p.place_of(func.start));
        if callers.contains(&id.index) || paths.functions[number as usize].start != self.p.place_of(func.start) {
            return Some(Act::MayWait);
        }
        callers.push(id.index);
        let acts = self.acts_between(func.first, func.last, callers);
        callers.pop();
        if loops::always_waits(paths, number, &acts) {
            Some(Act::Waits)
        } else if !acts.is_empty() || paths.can_fail(number) {
            Some(Act::MayWait)
        } else {
            None
        }
    }

    fn acts_between(&self, first: At, last: At, callers: &mut Vec<usize>) -> Vec<(u32, Act)> {
        let p = self.p;
        let mut acts = Vec::new();
        let mut index = first;
        while index <= last {
            if let Some(func) = p.function_at(index).filter(|func| !p.runs_in_place(*func)) {
                index = p.functions[func].last;
            } else if let Some(act) = self.act_at(index, callers) {
                acts.push((p.place_of(index), act));
            }
            index += 1;
        }
        acts
    }

    /// Which kind of loop begins at this "while" or "repeat". Nothing for a script that can't be read.
    pub(super) fn loop_kind(&self, index: At) -> Option<Kind> {
        let p = self.p;
        let one = p.flow.loop_at(p.place_of(index))?;
        let last = p.last_before(one.end);
        Some(loops::kind(&p.flow, one, &self.acts_between(index, last, &mut Vec::new())))
    }

    /// Where a "while" has its "do".
    fn body_of(&self, index: At) -> At {
        let p = self.p;
        let mut at = index + 1;
        while at < p.size() && !(p.code(at) == "do" && p.is_name(at)) {
            at = p.function_at(at).map_or(at, |func| p.functions[func].last) + 1;
        }
        at
    }

    fn check_loops(&mut self) {
        let _timer = timings::part(Part::Loops);
        let p = self.p;
        let handlers = OnceCell::new();
        for index in 1..=p.size() {
            let value = p.code(index);
            if matches!(value, "while" | "repeat") && p.is_name(index) {
                let is_stuck = p.flow.loop_at(p.place_of(index)).is_some_and(|one| !p.flow.can_leave(one));
                if is_stuck && self.loop_kind(index) == Some(Kind::Freezes) {
                    let after = if value == "while" { self.body_of(index) } else { index };
                    self.report_freeze(index, after);
                }
            } else if p.code(index - 1) != "." || p.code(index + 1) != ":" {
                continue;
            } else if is_frame_event(value) {
                if p.code(index + 2) == "Connect" && p.starts_statement(p.path_start(index)) {
                    self.check_stacking(index, &handlers);
                }
            } else if repeats(value) && matches!(p.code(index + 2), "Connect" | "connect") && p.code(index + 3) == "(" {
                self.check_calls_of(index + 4);
            }
        }
    }
    fn report_freeze(&mut self, index: At, after: At) {
        let edits = vec![self.insert_after(after, " task.wait()".into())];
        self.report(Problem { edits, ..Problem::new("freezing-loop", self.p.line(index)) });
    }

    /// Nobody keeps this connection, so it can never be stopped. Does it start again and again?
    /// `handlers` are the names of all functions that are given to such an event, once somebody needs them.
    fn check_stacking(&mut self, index: At, handlers: &OnceCell<Set<&'a str>>) {
        let p = self.p;
        let is_given = |at: At| p.code(at - 1) == "(" && repeats(p.code(at - 4));
        let find = || (1..=p.size()).filter(|at| p.code(at + 1) == ")" && is_given(*at)).map(|at| p.code(at)).collect();
        let starts_again = p.around(index).map(|number| &p.functions[number]).any(|func| {
            is_given(func.start) || func.name.is_some_and(|name| handlers.get_or_init(find).contains(name))
        });
        if starts_again {
            self.report(Problem::new("stacking-loop", p.line(index)));
        }
    }

    /// The loop may start in a function that this event calls, here or in another script.
    fn check_calls_of(&mut self, given: At) {
        let p = self.p;
        let func = p.function_here(given);
        let ways = if let Some(func) = func {
            self.file.records[func].calls.clone()
        } else if p.is_name(given) && p.code(given + 1) == "." && p.is_name(given + 2) && p.code(given + 3) == ")" {
            vec![p.reference_to(given + 2)]
        } else {
            Vec::new()
        };
        for call in ways {
            let world = self.world();
            let found = world.candidates(&call, OWN);
            if !found.exact || found.len() != 1 {
                continue;
            }
            let way = world.way_to(found[0], |record| record.stack_line, false, &mut Set::default());
            let Some(mut way) = way else { continue };
            let is_elsewhere = way[0].file != OWN && world.head(way[0].file).module != self.file.module;
            self.notes(&way);
            if way.len() > 1 || is_elsewhere {
                way.insert(0, Step { file: OWN, line: call.line });
                self.report(Problem { trail: way, ..Problem::new("stacking-loop", call.line) });
            } else if func.is_some() {
                self.report(Problem::new("stacking-loop", way[0].line));
            }
        }
    }

    // Client and server mix-ups ----------------------------------------------------------------

    fn check_sides(&mut self) {
        let _timer = timings::part(Part::Sides);
        let p = self.p;
        let mut local_players: Set<&str> = std::iter::once("LocalPlayer").collect();
        let mut local_stats: Set<&str> = Set::default();
        let side = self.file.side;
        // On a player's device it doesn't matter how the script found the player.
        let is_client = side == Side::Client;
        let is_local = is_client || side == Side::Unknown && p.mentions.contains("LocalPlayer");
        let any =
            |first: At, last: At, names: &Set<&str>| is_client || (first..=last).any(|at| names.contains(p.code(at)));
        let is_stats = |first: At, last: At| (first..=last).any(|at| p.code(at) == "leaderstats");
        for index in 1..=p.size() {
            let value = p.code(index);
            match value {
                "=" | "+=" | "-=" if is_local => {
                    let range = if value == "=" { p.first_value(index + 1, p.size()) } else { None };
                    if let (Some(range), true) = (range, p.is_name(index - 1) && p.code(index - 2) != ".") {
                        let name = p.code(index - 1);
                        if p.code(range.last) == "LocalPlayer" {
                            local_players.insert(name);
                        } else if range.last - range.first < 16 && any(range.first, range.last, &local_players) {
                            let has_stats = (range.first..=range.last).any(|at| p.value(at) == "leaderstats");
                            if has_stats && p.code(range.last) != "Value" {
                                local_stats.insert(name);
                            } else {
                                local_stats.remove(name);
                            }
                        }
                    } else if p.code(index - 1) == "Value" && p.code(index - 2) == "." {
                        let first = p.chain_start(index - 1);
                        if local_stats.contains(p.code(first))
                            || any(first, index, &local_players) && is_stats(first, index)
                        {
                            self.report(Problem::new("client-stats", p.line(index)));
                        }
                    }
                }
                "(" if is_local
                    && p.is_name(index - 1)
                    && p.code(index - 2) != "function"
                    && p.code(index + 1) != ")" =>
                {
                    // Is this the player's own stat, as seen on their device: stats.Coins
                    let is_local_stat = |Range { first, last }: Range| {
                        last > first
                            && last - first < 8
                            && p.code(last) != "Value"
                            && (local_stats.contains(p.code(first))
                                || any(first, last, &local_players) && is_stats(first, last))
                    };
                    for (argument, range) in (1..).zip(p.arguments(index)) {
                        if is_local_stat(range) {
                            let call = p.call_at(index - 1);
                            let seen = &mut Seen::default();
                            let way = self.world().reaches(&call, argument, Harm::Value, OWN, seen);
                            if let Some((_, trail)) = way {
                                let trail = self.from(index, trail);
                                self.report(Problem { trail, ..Problem::new("client-stats", p.line(index)) });
                            }
                        }
                    }
                }
                "InvokeClient" if p.code(index - 1) == ":" && p.code(index + 1) == "(" => {
                    self.report(Problem::new("invoke-client", p.line(index)));
                }
                "PromptProductPurchaseFinished" if p.code(index + 1) == ":" && p.code(index + 3) == "(" => {
                    if let Some(func) = p.function_here(index + 4).map(|func| &p.functions[func]) {
                        let gives = |at: At| p.is_name(at) && (p.code(at) == "Clone" || is_money(p.code(at)));
                        if (func.first..=func.last).any(gives) {
                            self.report(Problem::new("wrong-receipt", p.line(index)));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
