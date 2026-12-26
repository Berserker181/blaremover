//! The checks of one script, once every script in the game was learned.

use super::facts::{self, At, Call, File, Harm, Id, Key, Listener, Need, Step, Target, Text, OWN};
use super::follow::{Seen, World};
use super::learn::{kept, note_saves, record_flows, stored, Guards};
use super::parse::{Func, Name, Parsed, Range};
use super::rules;
use super::side::Side;
use super::timings::{self, Part};
use super::token::Kind;
use super::trace::{own, sort_of, trace, Harmed};
use super::util::{self, add, has_any, is_player_name, Map, Set};
use super::whole::Ask;
use crate::picture::Sort;
use std::cell::LazyCell;

/// A change to the text of a script. `start` and `end` are bytes.
#[derive(Clone, Debug)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub line: u32,
    pub old: String,
}

/// Something that a check found.
#[derive(Clone, Debug)]
pub struct Problem {
    pub rule: &'static str,
    pub line: u32,
    /// Clearer words than those of the rule.
    pub why: Option<String>,
    pub todo: Option<String>,
    /// Only there when the program can fix it.
    pub edits: Vec<Edit>,
    /// The way the problem travels, when it goes through more than one place.
    pub trail: Vec<Step>,
}
impl Problem {
    pub fn new(rule: &'static str, line: u32) -> Self {
        Self { rule, line, why: None, todo: None, edits: Vec::new(), trail: Vec::new() }
    }
}

/// Which problem each kind of harm is. "text" and "amount" follow a value, the others an object that the
/// player picked.
const HARMS: [Harm; 6] = [Harm::Text, Harm::Amount, Harm::Hit, Harm::Item, Harm::Kick, Harm::Delete];
fn rule_for(harm: Harm) -> &'static str {
    match harm {
        Harm::Text => "unfiltered-text",
        Harm::Amount => "client-amount",
        Harm::Hit => "client-hit",
        Harm::Item => "free-item",
        Harm::Kick => "client-kick",
        Harm::Delete | Harm::Value | Harm::Pick => "client-delete",
    }
}

const LIMIT_HELPER: &str = r#"-- Added by Chat Rule Checker: allows one text change per minute for each player.
local ChatRules_lastChange = {}
local function ChatRules_tooSoon(player, key)
	local id = player.UserId .. ":" .. key
	local now = os.clock()
	if ChatRules_lastChange[id] and now - ChatRules_lastChange[id] < 60 then
		return true
	end
	ChatRules_lastChange[id] = now
	return false
end
"#;
const FILTER_HELPER: &str = r#"-- Added by Chat Rule Checker: returns the filtered text, or nil if it can't be shown.
local function ChatRules_filter(player, text, key): any
	if typeof(text) ~= "string" or ChatRules_tooSoon(player, key) then
		return nil
	end
	local ok, filtered = pcall(function()
		local result = game:GetService("TextService"):FilterStringAsync(text, player.UserId)
		return result:GetNonChatStringForBroadcastAsync()
	end)
	return if ok then filtered else nil
end
"#;

/// What is known about whoever runs a handler.
#[derive(Clone, Copy)]
struct Trust {
    /// How many parameters come from Roblox instead of the player's device.
    skip: At,
    /// The code that calls this handler already limits how often players can do it.
    limited: bool,
    /// That code only runs it for admins, so only the chat rules matter.
    is_admin: bool,
    /// That code checks the numbers first.
    is_checked: bool,
}
const NO_TRUST: Trust = Trust { skip: 1, limited: false, is_admin: false, is_checked: false };

/// A function that handles an event: one in this script, or the name of one in another script.
pub enum Handler {
    Here(usize),
    Elsewhere(At),
}

pub struct Checking<'t, 'a> {
    pub p: &'t Parsed<'a>,
    pub file: &'t mut File<'a>,
    pub game: Option<Ask<'t, 'a>>,
    seen: Set<(&'static str, u32)>,
    handled: Set<usize>,
    problems: Vec<Problem>,
}

/// Checks one script. `file` must be fresh: nothing may have been recorded in it yet.
pub fn check<'a>(p: &Parsed<'a>, mut file: File<'a>, game: Option<Ask<'_, 'a>>) -> Vec<Problem> {
    if p.too_deep {
        return vec![Problem::new("unread-script", 1)];
    }
    let timer = timings::part(Part::Follow);
    record_flows(p, &mut file, game, false);
    note_saves(p, &mut file);
    let guards = Guards::find(p, World { own: &file, game });
    drop(timer);
    let mut checking = Checking::new(p, &mut file, game);
    checking.check_players();
    checking.check_hidden();
    checking.check_bugs(&guards);
    checking.check_links();
    checking.check_old();
    checking.problems.iter().for_each(|problem| checking.notes(&problem.trail));
    let mut problems = checking.problems;
    problems.sort_by_key(|problem| (problem.line, problem.rule));
    problems
}

impl<'w, 'a> Checking<'w, 'a> {
    pub fn new(p: &'w Parsed<'a>, file: &'w mut File<'a>, game: Option<Ask<'w, 'a>>) -> Self {
        Self { p, file, game, seen: Set::default(), handled: Set::default(), problems: Vec::new() }
    }
}

impl<'a> Checking<'_, 'a> {
    pub fn world(&self) -> World<'_, 'a> {
        World { own: self.file, game: self.game }
    }

    /// The lines of these steps are used, so this script has to be checked again when they move.
    pub fn notes(&self, trail: &[Step]) {
        if let Some(game) = self.game {
            trail.iter().filter(|step| step.file != OWN).for_each(|step| game.shows(step.file));
        }
    }

    /// Each rule is reported once for each line.
    pub fn report(&mut self, problem: Problem) {
        if self.seen.insert((problem.rule, problem.line)) {
            self.problems.push(problem);
        }
    }
    fn has_seen(&self, rule: &'static str, line: u32) -> bool {
        self.seen.contains(&(rule, line))
    }

    /// The way from a line in this script to where the harm happens.
    pub fn from(&self, index: At, mut trail: Vec<Step>) -> Vec<Step> {
        trail.insert(0, Step { file: OWN, line: self.p.line(index) });
        trail
    }

    // Building fixes ---------------------------------------------------------------------------

    pub fn insert_after(&self, index: At, text: String) -> Edit {
        let (end, line) = self.p.token(index).map_or((0, 1), |token| (token.end(), token.line));
        Edit { start: end, end, text, line, old: String::new() }
    }

    fn helper_edits(&self, needs_filter: bool) -> Vec<Edit> {
        let p = self.p;
        if let Some(limit) = p.function_named("ChatRules_tooSoon") {
            if needs_filter && p.function_named("ChatRules_filter").is_none() {
                let text = format!("\n{}", FILTER_HELPER.trim_end_matches('\n'));
                return vec![self.insert_after(p.functions[limit].last, text)];
            }
            return Vec::new();
        }
        // "--!strict" and similar lines only work at the very top, so go below them.
        let (mut start, mut line) = (0, 1);
        while p.source[start..].starts_with("--!") {
            let Some(newline) = p.source[start..].find('\n') else { break };
            start += newline + 1;
            line += 1;
        }
        let text = format!("{LIMIT_HELPER}{}\n", if needs_filter { FILTER_HELPER } else { "" });
        vec![Edit { start, end: start, text, line, old: String::new() }]
    }

    /// Puts a statement at the start of a function, matching how its code is laid out. Also adds the helper
    /// functions that it needs.
    fn at_start(&self, func: &Func, statements: &[String], needs_filter: bool) -> Vec<Edit> {
        let (p, bracket) = (self.p, func.first - 1);
        let Some(next) = p.token(func.first) else { return Vec::new() };
        if p.code(bracket) != ")" || p.code(func.first) == ":" {
            return Vec::new(); // A return type sits here, so the right place isn't certain.
        }
        // The type of what the function gives back isn't among the tokens.
        let end = p.end_with_type(bracket);
        let edit = if next.line == p.line(bracket) {
            Edit { start: end, end, ..self.insert_after(bracket, format!(" {}", statements.join(" "))) }
        } else {
            let before = &p.source[..next.start()];
            let mut indent = before[before.trim_end_matches([' ', '\t']).len()..].to_owned();
            if p.code(func.first) == "end" {
                indent.push('\t');
            }
            let separator = format!("\n{indent}");
            Edit {
                start: end,
                end,
                ..self.insert_after(bracket, format!("{separator}{}", statements.join(&separator)))
            }
        };
        let mut edits = self.helper_edits(needs_filter);
        edits.push(edit);
        edits
    }

    // Player input -----------------------------------------------------------------------------

    fn report_amount(&mut self, index: At, need: Need, trail: Option<Vec<Step>>) {
        let why = rules::amount_why(need).map(str::to_owned);
        let trail = trail.map_or_else(Vec::new, |trail| self.from(index, trail));
        self.report(Problem { why, trail, ..Problem::new("client-amount", self.p.line(index)) });
    }

    /// The handler is in another script: ask what it does with each thing the player sends.
    fn check_elsewhere(&mut self, index: At, call: &Call<'a>) {
        for argument in 2..=8 {
            for harm in HARMS {
                let way = self.world().reaches(call, argument, harm, OWN, &mut Seen::default());
                let Some((need, trail)) = way else { continue };
                if harm == Harm::Amount {
                    self.report_amount(index, need, Some(trail));
                } else {
                    let trail = self.from(index, trail);
                    self.report(Problem { trail, ..Problem::new(rule_for(harm), self.p.line(index)) });
                }
            }
        }
    }
    /// The player can reach every function in this module.
    fn check_module(&mut self, index: At, module: Target<'a>, receiver: &'a str) {
        for (name, _) in self.game.into_iter().flat_map(|game| game.functions(module.itself())) {
            let call = Call { name, module: Some(module), receiver: Some(receiver), ..Call::default() };
            self.check_elsewhere(index, &call);
        }
    }

    fn check_handler(&mut self, number: usize, trust: Trust) {
        if !self.handled.insert(number) {
            return;
        }
        let (p, func) = (self.p, &self.p.functions[number]);
        let only_text = trust.is_admin || trust.is_checked;
        let found = trace(p, self.file, number, trust.skip, self.game, false);
        // Where text is shown: the place, what is known about it, and the way there.
        let mut shows = Vec::new();
        for sink in &found.shows {
            if sink.known.params != 0 && sink.known.given != Text::No && !sink.maybe {
                shows.push((sink.index, &sink.known, sink.known.leak.into_iter().collect()));
            }
        }
        for pass in found.passes.iter().filter(|pass| pass.known.params != 0) {
            let known = &pass.known;
            if known.given != Text::No {
                let mut seen = Seen::new(known.given == Text::Yes, known.cleaned.clone());
                let way = self.world().reaches(&pass.call, pass.argument, Harm::Text, OWN, &mut seen);
                if let Some((_, trail)) = way {
                    shows.push((pass.index, known, trail));
                }
            }
            if known.counts && !only_text {
                let reaches =
                    |seen: &mut Seen<'a>| self.world().reaches(&pass.call, pass.argument, Harm::Amount, OWN, seen);
                let mut way = reaches(&mut Seen::default());
                if way.as_ref().is_some_and(|(need, _)| pass.checks.covers(*need)) {
                    way = pass.checks.open.clone().and_then(|open| {
                        let mut seen = Seen::default();
                        seen.only = Some(open);
                        reaches(&mut seen).filter(|(need, _)| seen.matched && *need == Need::Limit)
                    });
                }
                if let Some((need, trail)) = way {
                    self.report_amount(pass.index, need, Some(trail));
                }
            }
        }
        for store in &found.stores {
            for harm in [Harm::Text, Harm::Amount] {
                let is_text = harm == Harm::Text;
                if !(if is_text { store.known.text == Text::Yes } else { store.known.counts && !only_text }) {
                    continue;
                }
                let place = stored(&store.place.key, harm, store.checks.clone());
                let way = self.store_reaches(&place, harm);
                match way {
                    Some((_, trail)) if is_text => shows.push((store.index, &store.known, trail)),
                    Some((need, trail)) => self.report_amount(store.index, need, Some(trail)),
                    None => {}
                }
            }
        }
        for item in if trust.is_admin { &[] } else { &found.keeps[..] } {
            for harm in [Harm::Kick, Harm::Delete, Harm::Item, Harm::Hit] {
                if self.world().cleaned(&item.picked.through, OWN, harm, None) {
                    continue;
                }
                let way = self.store_reaches(&kept(&item.key, item.is_owned), harm);
                let Some((_, trail)) = way else { continue };
                if !self.world().proves(own(number), harm) {
                    let trail = self.from(item.index, trail);
                    self.report(Problem { trail, ..Problem::new(rule_for(harm), p.line(item.index)) });
                }
            }
        }
        for sink in &found.amounts {
            if sink.known.params != 0 && sink.known.counts && !sink.keyed && !only_text {
                self.report_amount(sink.index, sink.need, None);
            }
        }
        for (harm, direct) in [
            (Harm::Hit, &found.hits),
            (Harm::Item, &found.items),
            (Harm::Kick, &found.kicks),
            (Harm::Delete, &found.deletes),
        ] {
            if trust.is_admin || self.world().proves(own(number), harm) {
                continue;
            }
            for Harmed { index, picked, key } in direct {
                if self.world().cleaned(&picked.through, OWN, harm, None) {
                    continue;
                }
                let line = p.line(*index);
                if !(key.is_some() && picked.params == 0)
                    && !(harm == Harm::Hit && self.has_seen("client-amount", line))
                {
                    self.report(Problem::new(rule_for(harm), line));
                }
            }
            for pick in &found.picks {
                if self.world().cleaned(&pick.picked.through, OWN, harm, None) {
                    continue;
                }
                let line = p.line(pick.index);
                let way = self.world().reaches(&pick.call, pick.argument, harm, OWN, &mut Seen::default());
                let Some((need, trail)) = way else { continue };
                if !pick.checks.covers(need) && !(harm == Harm::Hit && self.has_seen("client-amount", line)) {
                    let trail = self.from(pick.index, trail);
                    self.report(Problem { trail, ..Problem::new(rule_for(harm), line) });
                }
            }
        }
        self.check_table(number, trust);

        if shows.is_empty() {
            self.check_limit(number, trust);
            return;
        }
        // Only fix the simple case: one parameter that holds the text itself.
        let params = shows.iter().fold(0, |all, (_, known, _)| all | known.params);
        let is_simple = shows.iter().all(|(_, known, _)| known.text == Text::Yes && !known.field);
        let mut edits = Vec::new();
        if is_simple && trust.skip == 1 && params.is_power_of_two() {
            let (name, player) = (func.param(params.trailing_zeros() as At + 1), func.param(1));
            if name != "..." && player != "..." {
                let statements = [
                    format!("{name} = ChatRules_filter({player}, {name}, \"{name}\")"),
                    format!("if not {name} then return end"),
                ];
                edits = self.at_start(func, &statements, true);
            }
        }
        for (index, _, trail) in shows {
            let (trail, edits) = (self.from(index, trail), edits.clone());
            self.report(Problem { trail, edits, ..Problem::new("unfiltered-text", p.line(index)) });
        }
    }

    fn store_reaches(&self, store: &facts::Store<'a>, harm: Harm) -> super::follow::Way {
        let key: &Key = &store.key;
        self.world().store_reaches(store, key, harm, OWN, &mut Seen::default())
    }

    /// "actions[name](player, ...)": the player can reach every function in that table.
    fn check_table(&mut self, number: usize, trust: Trust) {
        let (p, func) = (self.p, &self.p.functions[number]);
        let mut ours = Map::default();
        for index in func.first..=func.last {
            let is_looped = p.is_name(index) && p.code(index + 1) == "(" && !p.is_part(index);
            let looped = if is_looped { p.loop_table.get(p.name(index)).copied() } else { None };
            let is_lookup = p.code(index) == "[" && p.is_name(index - 1) && p.is_name(index + 1);
            let Some(owner) = looped.or(is_lookup.then(|| p.name(index - 1))) else { continue };
            for &other in p.owned_by(owner.text) {
                if other != number {
                    let mut gets_ours =
                        |this: &Self| *ours.entry(owner).or_insert_with(|| this.gets_ours(func, trust.skip, owner));
                    let skip = match p.functions[other].param(1) {
                        "self" => 2,
                        first => At::from(is_player_name(first) || gets_ours(self)),
                    };
                    let world = self.world();
                    let limited = trust.limited || world.has(own(number), facts::LIMITS);
                    let is_admin = trust.is_admin || world.proves(own(number), Harm::Kick);
                    self.check_handler(other, Trust { skip, limited, is_admin, is_checked: false });
                }
            }
            if let (Some(&module), None) = (p.aliases.get(owner), looped) {
                if p.code(p.end_of(index) + 1) == "(" {
                    self.check_module(index, module, owner.text);
                }
            }
        }
    }

    /// Whether each "actions[name](state, ...)" in there gives something first that didn't come from the player's device.
    fn gets_ours(&self, func: &Func<'a>, skip: At, owner: Name<'a>) -> bool {
        let p = self.p;
        let mut given = (func.first..=func.last).filter_map(|index| {
            if p.code(index) != "[" || p.name(index - 1) != owner || p.is_part(index - 1) {
                return None;
            }
            let after = p.end_of(index) + 1;
            match p.code(after) {
                "(" => Some(p.arguments(after).first().copied()),
                // pcall(actions[name], state, ...)
                "," if p.code(index - 2) == "(" && p.code(index - 3) == "pcall" => {
                    Some(p.arguments(index - 2).get(1).copied())
                }
                _ => None,
            }
        });
        let is_ours = |first: Option<Range>| first.is_some_and(|first| self.is_ours(func, skip, first));
        given.next().is_some_and(is_ours) && given.all(is_ours)
    }

    /// Whether this is the player, or a variable that only holds what "states[player]" or "getState(player)" gives.
    fn is_ours(&self, func: &Func<'a>, skip: At, value: Range) -> bool {
        let p = self.p;
        let is_player = |name: Name| name.variable > 0 && (1..=skip).any(|number| func.param_name(number) == name);
        let name = p.single_name(value);
        if is_player(name) {
            return true;
        }
        let Some(made) = p.assigned.get(name).filter(|made| name.variable > 0 && func.holds(made.first)) else {
            return false;
        };
        let writes = (func.first..=func.last).filter(|index| p.name(*index) == name && p.code(index + 1) == "=");
        let Some(open) = p.open_of(made.last).filter(|open| matches!(p.code(*open), "[" | "(")) else { return false };
        let is_path = (made.first..open).all(|index| p.is_name(index) || matches!(p.code(index), "." | ":"));
        writes.count() == 1 && is_path && open + 2 == made.last && is_player(p.name(open + 1))
    }

    /// The text is filtered, but players may only change it once a minute.
    fn check_limit(&mut self, number: usize, trust: Trust) {
        let _timer = timings::part(Part::Limits);
        let (p, func, world) = (self.p, &self.p.functions[number], self.world());
        if func.params.len() < 2 || trust.limited || !world.has(own(number), facts::FILTERS) {
            return;
        }
        if !world.has(own(number), facts::LIMITS) {
            let player = func.param(1);
            let mut edits = Vec::new();
            if player != "..." && trust.skip == 1 {
                let name = func.param(2);
                let statement = format!("if ChatRules_tooSoon({player}, \"{name}\") then return end");
                edits = self.at_start(func, &[statement], false);
            }
            self.report(Problem { edits, ..Problem::new("no-minute-limit", func.line) });
            return;
        }
        let used = self.names_used(number);
        for index in 1..=p.size() {
            if p.code(index + 1) != "=" || !p.has(index, util::LIMIT) || !used.contains(p.code(index)) {
                continue;
            }
            let Some(value) = p.token(index + 2).filter(|value| value.kind == Kind::Number) else { continue };
            if util::number(value.value).is_some_and(|number| number < 60.0) && p.code(index + 3) != "*" {
                let edit = Edit {
                    start: value.start(),
                    end: value.end(),
                    text: "60".into(),
                    line: value.line,
                    old: value.value.into(),
                };
                self.report(Problem { edits: vec![edit], ..Problem::new("short-limit", p.line(index)) });
            }
        }
    }
    /// Every name a function uses, including the functions it calls in this script.
    fn names_used(&self, number: usize) -> Set<&'a str> {
        let (p, mut used) = (self.p, Set::default());
        let (mut visited, mut queue) = (std::iter::once(number).collect::<Set<_>>(), vec![number]);
        while let Some(current) = queue.pop() {
            let func = &p.functions[current];
            for index in (func.first..=func.last).filter(|index| p.is_name(*index)) {
                used.insert(p.code(index));
                queue.extend(p.function_of(index).filter(|called| visited.insert(*called)));
            }
        }
        used
    }

    // Finding handlers -------------------------------------------------------------------------

    /// The functions that start at `start`, even if they are wrapped, as in debounce(function() ... end).
    fn handlers_at(&self, start: At, all: &mut Vec<Handler>) {
        let p = self.p;
        if let Some(func) = p.function_at(start) {
            all.push(Handler::Here(func));
            return;
        }
        let mut last = start;
        while matches!(p.code(last + 1), "." | ":") {
            last += 2;
        }
        if !p.is_name(last) {
            return;
        }
        if p.code(last + 1) == "(" {
            for range in p.arguments(last + 1) {
                let inner = p.function_at(range.first).or_else(|| p.function_of(range.last));
                all.extend(inner.map(Handler::Here));
            }
        } else if let Some(func) = p.function_of(last) {
            all.push(Handler::Here(func));
        } else if let Some(holder) = p.loop_table.get(p.name(last)).filter(|_| last == start) {
            // for name, handler in handlers do remotes[name].OnServerEvent:Connect(handler) end
            all.extend(p.owned_by(holder.text).iter().map(|number| Handler::Here(*number)));
            all.extend(p.refs.get(*holder).into_iter().flatten().map(|at| Handler::Elsewhere(*at)));
        } else {
            all.push(Handler::Elsewhere(last));
        }
    }

    /// Finds the functions given to an event or callback, such as OnServerEvent:Connect(f).
    pub fn handlers_of(&self, event: &str) -> Vec<Handler> {
        let (p, mut all) = (self.p, Vec::new());
        let mut aliases: Set<&str> = Set::default();
        for index in 1..=if p.mentions.contains(event) { p.size() } else { 0 } {
            let is_event = p.code(index) == event && p.code(index - 1) == ".";
            let next = p.code(index + 1);
            if is_event && next != ":" && next != "=" {
                // local event = remote.OnServerEvent
                let first = p.chain_start(index);
                if p.code(first - 1) == "=" && p.is_name(first - 2) {
                    aliases.insert(p.code(first - 2));
                }
            } else if is_event || p.is_name(index) && aliases.contains(p.code(index)) {
                if next == ":" && p.code(index + 3) == "(" {
                    self.handlers_at(index + 4, &mut all);
                } else if is_event && next == "=" {
                    self.handlers_at(index + 2, &mut all);
                }
            }
        }
        all
    }

    fn check_all(&mut self, handlers: Vec<Handler>, trust: Trust) {
        for handler in handlers {
            match handler {
                Handler::Here(func) => self.check_handler(func, trust),
                Handler::Elsewhere(index) => {
                    let call = self.p.reference_to(index);
                    self.check_elsewhere(index, &call);
                }
            }
        }
    }

    /// Checks everything that a player's message can reach.
    fn check_players(&mut self) {
        let _timer = timings::part(Part::Players);
        let p = self.p;
        // A script on the player's device hears the server and not the players. If nobody said where it runs,
        // LocalPlayer gives it away.
        let on_device = match self.file.side {
            Side::Client => true,
            Side::Server => false,
            Side::Unknown => p.mentions.contains("LocalPlayer"),
        };
        for event in ["OnServerEvent", "OnServerInvoke"] {
            if self.file.side != Side::Client {
                let handlers = self.handlers_of(event);
                self.check_all(handlers, NO_TRUST);
            }
        }
        if !on_device {
            for index in 1..=p.size() {
                if p.is_name(index) && p.code(index + 1) == "(" && p.code(index - 1) != "function" {
                    let name = p.code(index);
                    let own = p.function_of(index).map(|own| &self.file.records[own]);
                    if self.game.is_some_and(|game| game.is_registrar(name))
                        || own.is_some_and(|own| !own.registers.is_empty())
                    {
                        self.check_registered(index);
                    }
                }
            }
        }
        self.check_loaded();
        self.check_libraries();
    }

    /// "Router.on('Rename', function(player, text) ... end)", where Router runs it when a message arrives.
    fn check_registered(&mut self, index: At) {
        let (p, world) = (self.p, self.world());
        let call = p.call_at(index);
        let found = world.candidates(&call, OWN);
        let is_sure = found.exact || found.len() == 1 && !world.record(found[0]).registers.is_empty();
        let mut routes: Vec<(Vec<At>, Trust)> = Vec::new();
        for id in found.iter().filter(|_| is_sure) {
            let (record, file) = (world.record(*id), world.head(id.file));
            let (mut limited, mut is_checked) = (file.limited, false);
            let before = file.itself().and_then(|module| Some(self.game?.before(module)));
            for (from, item) in before.into_iter().flatten() {
                let has = |fact| match &item.what {
                    Listener::Here(index) => world.has(Id { file: from, index: *index }, fact),
                    Listener::There(call) => world.call_has(call, fact, from),
                };
                limited = limited || has(facts::LIMITS);
                is_checked = is_checked || has(facts::INSPECTS);
            }
            limited = limited
                || (index + 2..=p.end_of(index + 1)).any(|at| {
                    p.is_name(at) && p.code(at + 1) == "=" && has_any(p.code(at), &["limit", "cooldown", "rate"])
                });
            let shift = At::from(record.method && !call.colon) - At::from(call.colon && !record.method);
            let positions = record.registers.iter().map(|param| param + shift).collect();
            routes.push((positions, Trust { limited, is_checked, ..NO_TRUST }));
        }
        let arguments = p.arguments(index + 1);
        for (positions, trust) in routes {
            for position in positions {
                let range = usize::try_from(position - 1).ok().and_then(|at| arguments.get(at));
                let Some(range) = range else { continue };
                if p.code(range.first) == "{" {
                    let mut at = range.first;
                    while at < range.last {
                        at += 1;
                        if let Some(func) = p.function_at(at) {
                            self.check_handler(func, trust);
                            at = p.functions[func].last;
                        }
                    }
                } else if let (Some(module), true) = (p.alias_of(*range), self.game.is_some()) {
                    self.check_module(range.first, module, module.word());
                } else {
                    let mut handlers = Vec::new();
                    self.handlers_at(range.first, &mut handlers);
                    self.check_all(handlers, trust);
                }
            }
        }
    }

    /// A script loaded by a loop such as "commands[module.Name] = require(module)", then run for players.
    fn check_loaded(&mut self) {
        let (p, Some(game), Some(module)) = (self.p, self.game, self.p.itself()) else { return };
        let dispatch = game.dispatch();
        if dispatch.names.is_empty() && !dispatch.any || game.is_required(module) {
            return;
        }
        let is_gated = dispatch.field.is_some_and(|field| p.mentions.contains(field));
        for (number, func) in p.real_functions().iter().enumerate() {
            let is_shared = func.owner.is_some() || p.in_table(func.start);
            if is_shared && func.name.is_some_and(|name| dispatch.names.contains(name))
                || dispatch.any && self.file.whole == Some(number)
            {
                let trust = Trust {
                    skip: if func.param(1) == "self" { 2 } else { 1 },
                    limited: dispatch.limited,
                    is_admin: dispatch.checked || is_gated,
                    is_checked: false,
                };
                self.check_handler(number, trust);
            }
        }
    }

    /// Popular networking libraries have their own ways to listen to players.
    fn check_libraries(&mut self) {
        let p = self.p;
        for (number, func) in p.real_functions().iter().enumerate() {
            if func.owner == Some("Client") && func.method && func.params.len() >= 2 {
                self.check_handler(number, NO_TRUST); // Knit: function Service.Client:Rename(player, text)
            }
        }
        for index in 1..=p.size() {
            if !p.is_name(index) || p.code(index + 1) != "(" || !p.is_part(index) || !listens(p.code(index)) {
                continue;
            }
            let (mut at, mut is_network) = (index - 2, false);
            while p.is_name(at) {
                let name = p.code(at).to_ascii_lowercase();
                is_network = is_network
                    || name == "client"
                    || name.starts_with("net")
                    || has_any(&name, &["network", "remote", "bridge", "packet"]);
                if !p.is_part(at) {
                    break;
                }
                at -= 2;
            }
            let (mut cursor, last) = (index + 2, p.end_of(index + 1));
            while is_network && cursor < last {
                if let Some(number) = p.function_at(cursor) {
                    let func = &p.functions[number];
                    if func.params.len() >= 2 && super::parse::player_like(func.param(1)) {
                        self.check_handler(number, NO_TRUST);
                    }
                    cursor = func.last;
                }
                cursor += 1;
            }
        }
    }

    /// Is "guide:Chat(...)" a function that the game wrote itself, and not the one from Roblox?
    fn is_own_method(&self, index: At) -> bool {
        let p = self.p;
        if p.code(p.chain_start(index) - 1) == "function" {
            return true;
        }
        let call = p.call_at(index);
        let found = self.world().candidates(&call, OWN);
        found.exact && !found.is_empty()
            || p.real_functions().iter().any(|func| func.name == Some(call.name) && func.owner == call.receiver)
    }

    // Old features and the 2027 changes --------------------------------------------------------

    /// Is the joint in `joint:IsA("Motor6D")` one that only this game has, going by its name? Those stay as they are.
    fn is_own_joint(&self, joint: At) -> bool {
        let p = self.p;
        if !p.is_name(joint) || p.is_part(joint) {
            return false;
        }
        let is_own = |name: &str| {
            let part = name.trim_start_matches("Left").trim_start_matches("Right").trim_start();
            !matches!(
                part,
                "Neck" | "Waist" | "Root" | "RootJoint" | "Shoulder" | "Elbow" | "Wrist" | "Hip" | "Knee" | "Ankle"
            )
        };
        // joint:IsA("Motor6D") and joint.Name == "SwordJoint"
        let after = joint + 6;
        let is_compared = p.code(after) == "and"
            && p.name(after + 1) == p.name(joint)
            && (p.code(after + 2), p.code(after + 3), p.code(after + 4)) == (".", "Name", "==");
        if is_compared {
            return p.text(after + 5).is_some_and(is_own);
        }
        // local joint = rig:FindFirstChild("SwordJoint", true)
        let Some(open) = p.assigned.get(p.name(joint)).and_then(|value| p.open_of(value.last)) else { return false };
        matches!(p.code(open - 1), "FindFirstChild" | "WaitForChild") && p.text(open + 1).is_some_and(is_own)
    }

    /// Is this script only about R6 avatars? Their joints have names of their own, and stay as they are. A script that
    /// also says a name of an R15 avatar is about both.
    fn is_only_for_r6(p: &Parsed) -> bool {
        let is_r15 = |name: &str| {
            let part = name.trim_start_matches("Left").trim_start_matches("Right");
            matches!(name, "R15" | "UpperTorso" | "LowerTorso" | "Waist" | "Root")
                || (part != name && matches!(part, "Shoulder" | "Elbow" | "Wrist" | "Hip" | "Knee" | "Ankle"))
                || matches!(part, "UpperArm" | "LowerArm" | "Hand" | "UpperLeg" | "LowerLeg" | "Foot")
        };
        let mut words = (1..=p.size()).map(|index| p.text(index).unwrap_or_else(|| p.code(index)));
        let mut r6 = false;
        !words.any(|word| {
            r6 |= is_r6_joint(word);
            is_r15(word)
        }) && r6
    }

    /// Is the joint in `joint:IsA("Motor6D")` found by its name? Or is it one of `named`, whose name the script asks for?
    /// If not, the script means every joint.
    fn goes_by_name(&self, joint: At, named: &Set<Name<'a>>) -> bool {
        let p = self.p;
        let is_found = || {
            let open = p.assigned.get(p.name(joint)).and_then(|value| p.open_of(value.last));
            open.is_some_and(|open| matches!(p.code(open - 1), "FindFirstChild" | "WaitForChild"))
        };
        p.is_name(joint) && !p.is_part(joint) && (named.contains(&p.name(joint)) || is_found())
    }

    /// Is the joint in `joint:IsA("Motor6D")` always the one with a name that only R6 avatars have?
    fn is_r6_by_name(&self, joint: At) -> bool {
        let (p, name) = (self.p, self.p.name(joint));
        let Some(found) = p.assigned.get(name).filter(|_| name.variable > 0) else { return false };
        let asks = |open: At| {
            matches!(p.code(open - 1), "FindFirstChild" | "WaitForChild") && p.text(open + 1).is_some_and(is_r6_joint)
        };
        p.open_of(found.last).is_some_and(asks)
            && !(found.first..=found.last).any(|index| p.code(index) == "or")
            && (1..=p.size()).filter(|index| p.name(*index) == name && p.code(index + 1) == "=").count() == 1
    }

    fn check_old(&mut self) {
        let _timer = timings::part(Part::Old);
        let p = self.p;
        let only_r6 = LazyCell::new(|| Self::is_only_for_r6(p));
        let named: LazyCell<Set<Name>, _> = LazyCell::new(|| {
            (1..=p.size()).filter(|at| p.code(at + 1) == "." && p.code(at + 2) == "Name").map(|at| p.name(at)).collect()
        });
        let new_joints: LazyCell<Vec<At>, _> =
            LazyCell::new(|| (1..=p.size()).filter(|at| p.text(*at) == Some("AnimationConstraint")).collect());
        let later = |name: &str, line: u32| Problem {
            todo: Some(rules::later_todo(name).into()),
            ..Problem::new("may-2027", line)
        };
        let is_avatar_joint =
            |name: &str| matches!(name, "Neck" | "Waist" | "RightShoulder" | "LeftShoulder" | "RightHip" | "LeftHip");
        for index in 1..=p.size() {
            let (value, previous, line) = (p.code(index), p.code(index - 1), p.line(index));
            match (p.text(index), previous) {
                (Some("Motor6D"), "(") => {
                    let finder = p.code(index - 2);
                    // "IsA("Motor6D") or IsA("AnimationConstraint")" is ready for the new joints, also if one of them
                    // is asked elsewhere in the function.
                    let around = p.enclosing(index);
                    let knows_new = new_joints.iter().any(|new| {
                        (index - 12..=index + 12).contains(new) || around.is_some_and(|func| func.holds(*new))
                    });
                    if matches!(finder, "IsA" | "FindFirstChildOfClass" | "FindFirstChildWhichIsA")
                        && !knows_new
                        && !(finder == "IsA" && (self.is_own_joint(index - 4) || self.is_r6_by_name(index - 4)))
                        && !(finder == "IsA" && *only_r6 && self.goes_by_name(index - 4, &named))
                    {
                        self.report(Problem::new("feb-2027", line));
                    }
                }
                (Some("Motor6D"), "==" | "~=") if p.code(index - 2) == "ClassName" => {
                    self.report(Problem::new("feb-2027", line));
                }
                (Some("ChatMakeSystemMessage"), "(") if p.code(index - 2) == "SetCore" => {
                    self.report(Problem::new("old-chat-call", line));
                }
                _ => {}
            }
            match (value, previous) {
                ("GetChatForUserAsync", ":") => {
                    let edit = Edit {
                        text: "GetNonChatStringForUserAsync".into(),
                        start: p.token(index).map_or(0, |token| token.start()),
                        old: value.into(),
                        ..self.insert_after(index, String::new())
                    };
                    self.report(Problem { edits: vec![edit], ..Problem::new("blank-filter", line) });
                }
                ("C0" | "C1", ".") if p.code(index + 1) == "=" => {
                    let is_joint =
                        is_avatar_joint(p.code(index - 2)) || p.name_ending(index - 2).is_some_and(is_avatar_joint);
                    if is_joint && !*only_r6 {
                        self.report(Problem::new("feb-2027", line));
                    }
                }
                ("Chat", ":") if p.code(index + 1) == "(" && !self.is_own_method(index) => {
                    self.report(Problem::new("old-chat-call", line));
                }
                ("SendAsync", ":") if !self.is_own_method(index) => self.report(later(value, line)),
                ("Chatted" | "OnIncomingMessage" | "PrefixText", ".") => {
                    self.report(later(value, line));
                }
                _ => {}
            }
        }
        // Functions that read the messages, and the name of the message.
        let mut reads: Vec<(usize, &str)> = Vec::new();
        for event in [
            "OnIncomingMessage",
            "MessageReceived",
            "SendingMessage",
            "ShouldDeliverCallback",
            "OnBubbleAdded",
            "OnChatWindowAdded",
        ] {
            for handler in self.handlers_of(event) {
                if let Handler::Here(func) = handler {
                    add(&mut reads, (func, p.functions[func].param(1)));
                }
            }
        }
        for (number, func) in p.real_functions().iter().enumerate() {
            let typed =
                func.params.iter().zip(&func.sorts).filter(|(_, sort)| sort_of(p, self.game, **sort) == Sort::Message);
            typed.for_each(|(name, _)| add(&mut reads, (number, name)));
        }
        for (func, name) in reads.into_iter().filter(|(_, name)| !name.is_empty()) {
            for index in p.functions[func].first..=p.functions[func].last {
                let field = p.code(index + 2);
                if p.code(index) == name
                    && p.code(index - 1) != "."
                    && p.code(index + 1) == "."
                    && matches!(field, "Text" | "Translation")
                {
                    self.report(later(field, p.line(index)));
                }
            }
        }
    }
}

fn listens(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "on" | "connect"
            | "listen"
            | "bind"
            | "handle"
            | "once"
            | "onevent"
            | "oninvoke"
            | "setcallback"
            | "bindevents"
            | "bindfunctions"
            | "onserver"
            | "onserverevent"
            | "onserverinvoke"
    )
}

/// The names of joints that only R6 avatars have.
fn is_r6_joint(name: &str) -> bool {
    matches!(name, "Left Shoulder" | "Right Shoulder" | "Left Hip" | "Right Hip" | "RootJoint")
}
