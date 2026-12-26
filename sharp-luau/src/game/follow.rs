//! Follows a value from one function to the next, across scripts, stored values and events.
//! Each script leaves behind a small record of what its functions do. This file connects those records.

use std::ops::Deref;
use std::sync::Arc;

use super::facts::{
    self, Asked, At, Back, Call, Cleaned, Does, Facts, File, FileId, Harm, How, Id, Key, Listener, Need, Own, Proven,
    Reader, Record, Step, Store, Target, Text, Which, OWN,
};
use super::known::{call_does, seems_to};
use super::parse::last_word;
use super::trace::bit;
use super::util::{has_any, Set};
use super::whole::{Ask, Head};
use super::work;
use crate::budget;
use crate::picture::Sort;
use crate::picture::{Root, Why};

/// The script that is being read, and the game around it if that is known already.
#[derive(Clone, Copy)]
pub struct World<'w, 'a> {
    pub own: &'w File<'a>,
    pub game: Option<Ask<'w, 'a>>,
}

/// The functions that a call could mean.
pub struct Found<'w> {
    records: Records<'w>,
    /// We know for sure that it is one of these.
    pub exact: bool,
    /// Each of them can really run, as with a method that every subclass writes in its own way.
    pub each: bool,
}
enum Records<'w> {
    One(Id),
    Many(&'w [Id]),
    All(Vec<Id>),
}
impl<'w> Found<'w> {
    /// The list, if the game keeps it for every call that means the same functions.
    pub fn shared(&self) -> Option<&'w [Id]> {
        match self.records {
            Records::Many(ids) => Some(ids),
            _ => None,
        }
    }
}
impl Deref for Found<'_> {
    type Target = [Id];
    fn deref(&self) -> &[Id] {
        match &self.records {
            Records::One(id) => std::slice::from_ref(id),
            Records::Many(ids) => ids,
            Records::All(ids) => ids,
        }
    }
}

/// Where a call goes.
pub enum Goal {
    /// To a function of the game. `World::candidates` has the ones it can be.
    Here,
    /// To a function of Luau or Roblox.
    BuiltIn,
}

/// Why a module with this name can't be used: there is none, or there are several.
pub fn module_missing(game: Ask, module: Target) -> Option<Why> {
    match game.modules(module) {
        0 => Some(Why::NoModule),
        1 => None,
        _ => Some(Why::Several),
    }
}

/// Whether both are the same module, as far as anybody knows.
fn is_same(one: Target, other: Target) -> bool {
    one.is_whole() && other.is_whole() && one.name == other.name && one.which.meets(other.which)
}

/// What a search has seen so far.
#[derive(Default)]
pub struct Seen<'a> {
    /// The value is certainly text, not just something the player sent.
    pub certain: bool,
    /// Just the functions with these names can do harm: `checks.Sell` forgets something, so `handlers.Sell`.
    pub only: Option<Arc<Set<&'a str>>>,
    pub matched: bool,
    cleaned: Option<Cleaned<'a>>,
    stores: Set<(Key, Harm)>,
    params: Set<(Id, At, Harm)>,
}

impl<'a> Seen<'a> {
    /// Starts with a value that is certainly text or not, and the parts of it that are filtered already.
    pub fn new(certain: bool, cleaned: Option<Cleaned<'a>>) -> Self {
        Self { certain, cleaned, ..Self::default() }
    }
}

/// The best guess for a function that we can't read.
pub fn sounds_like_filter(call: &Call) -> bool {
    let words = ["filter", "censor", "sanitize"];
    has_any(call.name, &words) || call.module.is_some_and(|module| has_any(module.word(), &words))
}

/// How many functions are asked, one inside the other, whether they only say yes to names of the game.
const DEEPEST: usize = 8;

/// The best guess for a function that we can't read: "Items.get(id)" finds something under this name.
fn looks_up_names(call: &Call) -> bool {
    let is_built_in = call.root == Root::BuiltIn && !call.name.starts_with("FindFirst");
    let lower = call.name.to_ascii_lowercase();
    let is_look_up = ["get", "find", "lookup", "fetch", "owns", "has", "exists", "isknown"].iter().any(|word| {
        lower.strip_prefix(word).is_some_and(|_| {
            // "Has" and "hasItem", but not "hash" or "getter".
            call.name[word.len()..].chars().next().is_none_or(|next| next.is_ascii_uppercase() || next == '_')
        })
    });
    // "text:find(word)" and "getFiltered(text)" are about the text, not about a name.
    let is_about_text = lower.ends_with("async")
        || lower == "find" && call.colon
        || matches!(call.receiver, Some("string" | "utf8"))
        || has_any(call.name, &["text", "string", "filter", "word", "message", "chat", "length", "swear", "profan"]);
    is_look_up && !is_built_in && !is_about_text
}

/// What check is missing, and the way there.
pub type Way = Option<(Need, Vec<Step>)>;

/// How a value travels to each kind of harm.
fn travels_as(harm: Harm) -> Harm {
    match harm {
        Harm::Text | Harm::Amount => harm,
        _ => Harm::Pick,
    }
}

/// Names too common to connect two scripts that only share a third one.
fn is_common(key: &str) -> bool {
    const COMMON: [&str; 13] = [
        "text",
        "name",
        "message",
        "title",
        "value",
        "data",
        "id",
        "state",
        "amount",
        "count",
        "type",
        "owner",
        "description",
    ];
    COMMON.iter().any(|name| key.eq_ignore_ascii_case(name))
}

/// These are stored in one place for the whole game.
pub fn is_for_all(key: &str) -> bool {
    key.starts_with("()") || key.starts_with("_G.") || key.starts_with('&')
}

/// Two scripts that use this name don't mean the same thing only because both use a third script.
pub fn says_little(key: &str) -> bool {
    is_common(key) || key.starts_with('$') || key.ends_with("[]")
}

/// Two scripts can only share a stored value if one uses the other, or both use the same third script.
pub fn related(from: Head, to: Head, key: &str, closely: bool) -> bool {
    if is_for_all(key) || from.reduces && to.watches {
        // What a module hands back goes to those who use it, and not to those who use another one with its name.
        let others = from.module.filter(|_| key.starts_with("()")).map_or(&[][..], |module| to.requires.of(module));
        return others.is_empty() || others.iter().any(|target| target.which.meets(Which::Is(from.number)));
    } else if let Some(holder) = key.strip_suffix(".Value") {
        return !is_common(holder);
    }
    let uses =
        |one: Head, other: Head| other.module.is_some_and(|module| one.requires.has(module, Which::Is(other.number)));
    if uses(from, to) || uses(to, from) {
        return true;
    }
    if closely || says_little(key) {
        return false;
    }
    from.requires.shares_one(to.requires)
}

/// "a:b(x)" and "a.b(x)" count arguments differently from how the function was written.
pub fn shift_of(call: &Call, record: &Record) -> At {
    if record.slice || call.colon && !record.method {
        1
    } else if record.method && call.receiver.is_some() && !call.colon {
        -1
    } else {
        0
    }
}

fn together<'a>(first: Option<&Cleaned<'a>>, second: Option<&Cleaned<'a>>) -> Option<Cleaned<'a>> {
    let (Some(first), Some(second)) = (first, second) else { return first.or(second).cloned() };
    let mut all: Vec<_> =
        first.iter().filter(|(part, _)| !second.iter().any(|(other, _)| other == part)).cloned().collect();
    all.extend(second.iter().cloned());
    Some(Arc::new(all))
}

impl<'w, 'a> World<'w, 'a> {
    /// The game, if this is about one of its scripts and not about the one that is being read.
    fn elsewhere(&self, id: FileId) -> Option<Ask<'w, 'a>> {
        self.game.filter(|_| id != OWN)
    }
    pub fn head(&self, id: FileId) -> Head<'w, 'a> {
        self.elsewhere(id).map_or_else(|| Head::new(self.own), |game| game.head(id))
    }
    fn sibling(&self, id: FileId, name: &str, own: Own) -> Option<usize> {
        self.elsewhere(id).map_or_else(|| self.own.sibling(name, own), |game| game.sibling(id, name, own))
    }
    pub fn record(&self, id: Id) -> &'w Record<'a> {
        self.elsewhere(id.file).map_or_else(|| &self.own.records[id.index], |game| game.record(id))
    }

    /// "pet" or "currentPet" is most likely an object made by the module called Pet.
    fn module_like(game: Ask<'w, 'a>, receiver: &str) -> Option<&'a str> {
        game.module_in_any_case(receiver).or_else(|| game.module_in_any_case(last_word(receiver)?))
    }

    fn with_overrides(&self, call: &Call, records: &'w [Id], base: Option<Target<'a>>) -> Found<'w> {
        self.overridden(call, Records::Many(records), base)
    }
    fn overridden(&self, call: &Call, records: Records<'w>, base: Option<Target<'a>>) -> Found<'w> {
        let mut found = Found { records, exact: true, each: false };
        if let (Some(game), Some(base), true) = (self.game, base, call.receiver.is_some()) {
            let mut all = Vec::new();
            for child in game.children(base) {
                let is_other = || game.head(child).itself().is_none_or(|child| !is_same(child, base));
                if let Some(index) = game.sibling(child, call.name, Own::Last).filter(|_| is_other()) {
                    all.push(Id { file: child, index });
                }
            }
            if !all.is_empty() {
                found.each = true;
                all.splice(0..0, found.iter().copied());
                found.records = Records::All(all);
            }
        }
        found
    }

    /// The functions a call could mean.
    pub fn candidates(&self, call: &Call<'a>, file_id: FileId) -> Found<'w> {
        work::count(|work| work.steps += 1);
        budget::tick();
        if call.any {
            let mut all = Vec::new();
            for option in &call.options {
                let found = self.candidates(option, file_id);
                if found.exact {
                    all.extend_from_slice(&found);
                }
            }
            let known = call.module.and_then(|module| Some(self.game?.functions(module.itself())));
            for (name, records) in known.into_iter().flatten() {
                if name == call.name || call.name == "*" {
                    all.extend(records.iter().filter(|id| self.record(**id).owner.is_some()));
                }
            }
            return Found { records: Records::All(all), exact: true, each: true };
        }
        let own = self.sibling(file_id, call.name, call.own).map(|index| Records::One(Id { file: file_id, index }));
        let itself = self.head(file_id).itself();
        let is_self = call.receiver == Some("self")
            || call
                .module
                .is_some_and(|module| itself.is_none_or(|itself| is_same(module, itself)) && itself.is_some());
        let mut own = own;
        if is_self || call.receiver.is_none() {
            if let Some(own) = own.take() {
                return self.overridden(call, own, if call.receiver == Some("self") { itself } else { None });
            }
        }
        let mut is_clear = false;
        if let Some(game) = self.game {
            if let Some(module) = call.module {
                let found = self.in_module(game, call, module);
                if found.as_ref().is_some_and(|found| !found.is_empty()) || module.which == Which::Nowhere {
                    let nothing = Found { records: Records::Many(&[]), exact: false, each: false };
                    return found.unwrap_or(nothing);
                }
                // Another module with this name isn't the one that is meant.
                is_clear = module.is_whole() && module.which != Which::ByName;
            }
            let like = call.receiver.filter(|_| !is_clear).and_then(|receiver| Self::module_like(game, receiver));
            if let Some(like) = like.map(Target::by_name) {
                let records = game.given(like, call.name);
                if !records.is_empty() {
                    return self.with_overrides(call, records, call.colon.then_some(like));
                }
            }
        }
        // "Config.start" of another module isn't the "start" of this script.
        if let Some(own) = own.filter(|_| !is_clear) {
            return Found { records: own, exact: true, each: false };
        }
        // A parameter called "give" is whatever somebody hands over, not the function that happens to have its name.
        let named = self.game.filter(|_| call.own != Own::Other).and_then(|game| game.named(call.name));
        Found { records: Records::Many(named.unwrap_or_default()), exact: false, each: false }
    }

    /// The functions that a call could mean in the module that it goes to.
    fn in_module(&self, game: Ask<'w, 'a>, call: &Call<'a>, module: Target<'a>) -> Option<Found<'w>> {
        let base = |module: Target<'a>| call.colon.then_some(module);
        let one = |id: Id| Found { records: Records::One(id), exact: true, each: false };
        if module.is_whole() {
            if let Some(whole) = game.whole(module).filter(|_| call.receiver.is_none()) {
                return Some(one(whole));
            }
            // Most calls end here, and nobody has to look at what the module takes from others.
            let records = game.function(module, call.name);
            if !records.is_empty() {
                return Some(self.with_overrides(call, records, base(module)));
            }
        }
        let reached = game.reach(module);
        let (module, part) = (reached.module, reached.part);
        if call.receiver.is_none() {
            return match part {
                // "local add = Bank.add"
                Some(part) => Some(self.with_overrides(call, game.given(module, part), None)),
                None => game.whole(module).map(one),
            };
        }
        // Nobody knows what the "Shop" of "All.Shop.buy()" is, but there can be a module with this name.
        let guess = part.map(|part| game.function(Target::by_name(part), call.name)).filter(|ids| !ids.is_empty());
        let records = guess.unwrap_or_else(|| game.given(module, call.name));
        Some(self.with_overrides(call, records, base(if guess.is_some() { Target::by_name(part?) } else { module })))
    }

    /// Where a call goes, or why nobody can say for sure.
    pub fn follow(&self, call: &Call<'a>, file: FileId) -> Result<Goal, Why> {
        let found = self.candidates(call, file);
        if found.exact && !found.is_empty() {
            return Ok(Goal::Here);
        } else if call.any {
            return Err(Why::Running);
        }
        // "local Pets = require(...)" makes Pets.add a function of the module, whatever its name here.
        let game = self.game.filter(|_| call.root == Root::Module);
        if let (Some(game), Some(module)) = (game, call.module) {
            return Err(module_missing(game, module.itself()).unwrap_or(Why::Running));
        }
        match call.root {
            Root::BuiltIn => Ok(Goal::BuiltIn),
            Root::Unclear(why @ (Why::Parameter | Why::Global | Why::Budget)) => Err(why),
            Root::Unclear(Why::Several) => Err(Why::Several),
            _ if found.len() > 1 => Err(Why::Several),
            _ if call.colon => Err(Why::Method),
            Root::Unclear(why) => Err(why),
            // It is put into the table while the game runs.
            Root::Known | Root::Module => Err(Why::Running),
        }
    }

    // Facts about functions --------------------------------------------------------------------

    /// Does this function, or anything it calls, have the fact?
    fn has_fact(&self, id: Id, fact: Facts, exact_only: bool, visited: &mut Set<Id>) -> bool {
        if let Some(game) = self.elsewhere(id.file) {
            return game.does(id, fact, exact_only);
        }
        let record = self.record(id);
        if record.own & fact != 0 {
            return true;
        } else if fact == facts::FILTERS && record.leak_line.is_some() {
            return false; // It can hand back the raw text.
        }
        if !visited.insert(id) {
            return false;
        }
        if seems_to(self, record, id.file, fact) {
            return true;
        }
        record.calls.iter().any(|call| self.call_has_after(call, fact, id.file, exact_only, Some(visited)))
    }

    pub fn call_has(&self, call: &Call<'a>, fact: Facts, file: FileId) -> bool {
        self.call_has_after(call, fact, file, false, None)
    }
    pub fn call_surely_has(&self, call: &Call<'a>, fact: Facts, file: FileId) -> bool {
        self.call_has_after(call, fact, file, true, None)
    }

    fn call_has_after(
        &self,
        call: &Call<'a>,
        fact: Facts,
        file: FileId,
        exact_only: bool,
        mut visited: Option<&mut Set<Id>>,
    ) -> bool {
        let found = self.candidates(call, file);
        if exact_only && !found.exact {
            return false;
        }
        let mut yes = 0;
        for id in found.iter() {
            yes += usize::from(match &mut visited {
                Some(visited) => self.has_fact(*id, fact, exact_only, visited),
                None => self.has_fact(*id, fact, exact_only, &mut Set::default()),
            });
        }
        call_does(fact, yes, found.len(), call.any, found.each, found.exact, sounds_like_filter(call))
    }

    pub fn has(&self, id: Id, fact: Facts) -> bool {
        self.has_fact(id, fact, false, &mut Set::default())
    }
    pub fn surely_has(&self, id: Id, fact: Facts) -> bool {
        self.has_fact(id, fact, true, &mut Set::default())
    }

    /// Does the function do what makes this kind of harm fine, such as checking the distance before a hit?
    pub fn proves(&self, id: Id, harm: Harm) -> bool {
        let fact = match harm {
            Harm::Hit => facts::CLOSE,
            Harm::Item => facts::PAID,
            Harm::Kick => facts::ADMIN,
            _ => return false,
        };
        self.surely_has(id, fact)
    }

    // Following values -------------------------------------------------------------------------

    /// What a call hands back of the value given as this argument, if we know the function.
    pub fn hands_back(&self, call: &Call<'a>, argument: At, file: FileId) -> Option<&'w Back<'a>> {
        let found = self.candidates(call, file);
        if !found.exact || found.len() != 1 {
            return None;
        }
        let record = self.record(found[0]);
        record.back(argument + shift_of(call, record))
    }

    /// Did the value go through a filter on the way, or through something that only used it to look things up?
    pub fn cleaned(&self, through: &[Arc<Call<'a>>], file: FileId, harm: Harm, need: Option<Need>) -> bool {
        if travels_as(harm) == Harm::Pick {
            // A copy of what the player picked is still a free item, but nobody misses it when it's gone.
            return harm == Harm::Delete && through.iter().any(|call| self.only_makes(call, file));
        }
        through.iter().any(|call| {
            if self.call_has(call, facts::FILTERS, file) {
                return true;
            }
            let Some(argument) = call.argument.filter(|_| harm == Harm::Amount || !call.certain) else {
                return false;
            };
            match self.hands_back(call, argument, file) {
                None => true,
                Some(back) => match harm {
                    Harm::Amount => !back.amount || need.is_some_and(|need| facts::covers(back.done, need)),
                    Harm::Text => back.text == Text::No,
                    _ => false,
                },
            }
        })
    }
    /// Did a helper on the way treat the value as text?
    fn made_text(&self, through: &[Arc<Call<'a>>], file: FileId) -> bool {
        through.iter().any(|call| {
            let back = call.argument.and_then(|argument| self.hands_back(call, argument, file));
            back.is_some_and(|back| back.text == Text::Yes)
        })
    }

    /// Is every part of the table that ends up here filtered already? `safe` says how each part was filtered.
    fn all_clean(&self, fields: &[&'a str], safe: Option<&Cleaned<'a>>, file: FileId) -> bool {
        let Some(safe) = safe.filter(|_| !fields.is_empty()) else { return false };
        fields.iter().all(|part| match safe.iter().find(|(other, _)| other == part) {
            Some((_, How::Certain)) => true,
            Some((_, How::By(calls))) => self.cleaned(calls, file, Harm::Text, None),
            None => false,
        })
    }

    /// Whether a text is one of the names that the game knows.
    pub fn is_proven(&self, proven: Option<&Proven<'a>>, file: FileId) -> bool {
        proven.is_some_and(|proven| self.holds(proven, file, &mut Set::default()))
    }

    fn holds(&self, proven: &Proven<'a>, file: FileId, visited: &mut Set<(Id, At)>) -> bool {
        proven.iter().all(|asked| {
            asked.iter().any(|Asked { call, argument, is_result }| {
                if *is_result {
                    self.keeps_to_itself(call, *argument, file)
                } else {
                    self.accepts(call, *argument, file, &mut visited.clone())
                }
            })
        })
    }

    /// Whether a call always gives nothing, or something that was just made for it.
    pub fn only_makes(&self, call: &Call<'a>, file: FileId) -> bool {
        match (call.receiver, call.name) {
            (_, "Clone") if call.colon => return true,
            (Some("Instance"), "new") if call.root == Root::BuiltIn => return true,
            _ => {}
        }
        let found = self.candidates(call, file);
        found.exact && !found.is_empty() && found.iter().all(|id| self.record(*id).makes)
    }

    /// Whether nothing of a text comes back out of a call.
    fn keeps_to_itself(&self, call: &Call<'a>, argument: At, file: FileId) -> bool {
        let found = self.candidates(call, file);
        if found.is_empty() || !found.exact {
            return looks_up_names(call);
        }
        found.iter().all(|id| {
            let record = self.record(*id);
            let param = argument + shift_of(call, record);
            record.rest.is_none() && !(1..=64).contains(&param) || record.returns & bit(param) == 0
        })
    }

    /// Whether a function only says yes to names that the game knows.
    fn accepts(&self, call: &Call<'a>, argument: At, file: FileId, visited: &mut Set<(Id, At)>) -> bool {
        if visited.len() == DEEPEST {
            return false;
        }
        let found = self.candidates(call, file);
        if found.is_empty() || !found.exact {
            return looks_up_names(call);
        }
        found.iter().all(|id| {
            let record = self.record(*id);
            let param = argument + shift_of(call, record);
            let proven = record.accepts.iter().find(|(at, _)| *at == param).map(|(_, proven)| proven);
            proven.is_some_and(|proven| {
                proven.is_empty() || visited.insert((*id, param)) && self.holds(proven, id.file, visited)
            })
        })
    }

    fn look(&self, store: &Store<'a>, harm: Harm, file: FileId, reader: &Reader<'a>, seen: &mut Seen<'a>) -> Way {
        let step = Step { file, line: reader.line };
        if harm == Harm::Text && self.is_proven(reader.proven.as_ref(), file) {
            return None;
        }
        let mut found = match &reader.does {
            Does::Harm { harm: other, need, record } if *other == harm => {
                let is_fine = store.checks.covers(*need)
                    || self.cleaned(&reader.through, file, harm, Some(*need))
                    || record.is_some_and(|index| self.proves(Id { file, index }, harm));
                return (!is_fine).then(|| (*need, vec![step]));
            }
            Does::Harm { .. } => None,
            Does::Pass { call, argument, text, certain, amount, checks } => {
                if !(harm == Harm::Text && *text || harm == Harm::Amount && *amount) {
                    return None;
                }
                let before = seen.certain;
                seen.certain = before || *certain || harm == Harm::Text && store.harm == harm && !store.unsure;
                let found = self.reaches(call, *argument, harm, file, seen);
                seen.certain = before;
                found.filter(|(need, _)| !checks.covers(*need))
            }
            Does::Return { key } => self.store_reaches(store, key, harm, file, seen),
        };
        let (need, trail) = found.as_mut()?;
        if store.checks.covers(*need) || self.cleaned(&reader.through, file, harm, Some(*need)) {
            return None;
        }
        trail.insert(0, step);
        found
    }

    /// Does a stored value end in this kind of harm somewhere?
    pub fn store_reaches(&self, store: &Store<'a>, key: &Key, harm: Harm, file_id: FileId, seen: &mut Seen<'a>) -> Way {
        if !seen.stores.insert((key.clone(), harm)) {
            return None;
        }
        let readers = self.elsewhere(file_id).map_or_else(
            || self.own.readers.get(key).map_or(&[][..], Vec::as_slice),
            |game| game.readers_in(file_id, key),
        );
        for reader in readers {
            let way = self.look(store, harm, file_id, reader, seen);
            if way.is_some() {
                return way;
            }
        }
        let game = self.game?;
        let head = self.head(file_id);
        for (from, reader) in game.readers(head, key, travels_as(harm) == Harm::Pick) {
            let way = self.look(store, harm, from, reader, seen);
            if way.is_some() {
                return way;
            }
        }
        // hidden.Wanted.Changed:Connect(function(tool) ... end)
        let name = key.strip_suffix(".Value").filter(|name| !name.is_empty())?;
        for (from, listener) in game.listeners(&format!("@{name}.Changed")) {
            if let Listener::Here(index) = listener {
                let id = Id { file: from, index: *index };
                let way = self.param_reaches(id, 1, harm, seen, false, None);
                if let Some((need, _)) = &way {
                    if !store.checks.covers(*need) {
                        return way;
                    }
                }
            }
        }
        None
    }

    /// Does the value given as this argument end in this kind of harm?
    pub fn reaches(&self, call: &Call<'a>, argument: At, harm: Harm, file: FileId, seen: &mut Seen<'a>) -> Way {
        let is_only =
            |seen: &Seen, id: Id| -> Option<bool> { Some(seen.only.as_ref()?.contains(self.record(id).name?)) };
        if let Some(key) = call.key.as_ref().filter(|_| argument > call.shift) {
            let own = self.elsewhere(file).map_or_else(
                || self.own.listeners.get(key).map_or(&[][..], Vec::as_slice),
                |game| game.listeners_in(file, key),
            );
            let others = self.game.into_iter().flat_map(|game| game.listeners(key));
            for (from, listener) in own.iter().map(|listener| (file, listener)).chain(others) {
                let at = argument - call.shift;
                let way = match listener {
                    Listener::Here(index) => {
                        self.param_reaches(Id { file: from, index: *index }, at, harm, seen, false, None)
                    }
                    Listener::There(call) => self.reaches(call, at, harm, from, seen),
                };
                if way.is_some() {
                    return way;
                }
            }
        }
        if let (Some(game), 1, true) = (self.game, argument, call.name.eq_ignore_ascii_case("dispatch")) {
            // An action goes through the middleware, then to every function that changes the store.
            let before = seen.cleaned.take();
            let is_safe = |from: FileId, how: &How<'a>| match how {
                How::Certain => true,
                How::By(calls) => self.cleaned(calls, from, Harm::Text, None),
            };
            let (reducers, cleaned) = game.reducers();
            let safe = cleaned.iter().filter(|(_, (from, how))| is_safe(*from, how));
            let safe: Cleaned = Arc::new(safe.map(|(part, _)| (*part, How::Certain)).collect());
            for id in reducers {
                let is_only = is_only(seen, *id);
                if is_only == Some(false) {
                    continue;
                }
                seen.cleaned = together(before.as_ref(), Some(&safe));
                let way = self.param_reaches(*id, 2, harm, seen, false, None);
                if way.is_some() {
                    seen.matched |= is_only == Some(true);
                    seen.cleaned = before;
                    return way;
                }
            }
            seen.cleaned = before;
        }
        let found = self.candidates(call, file);
        if found.is_empty() && harm == Harm::Amount {
            return call.guess.map(|need| (need, Vec::new()));
        }
        let mut way = None;
        for id in found.iter() {
            let is_only = is_only(seen, *id);
            if found.each && is_only == Some(false) {
                continue;
            }
            let shift = shift_of(call, self.record(*id));
            way = self.param_reaches(*id, argument + shift, harm, seen, call.money, Some((call, shift)));
            seen.matched |= way.is_some() && is_only == Some(true);
            if way.is_some() == found.each {
                break; // One bad function in a table is enough. Otherwise every function it could be must be bad.
            }
        }
        way
    }

    /// Whether a type of another script says that a parameter can't do this harm: a number is no text.
    fn is_no_such_type(&self, record: &Record<'a>, param: At, harm: Harm) -> bool {
        let Some((_, typed)) = record.typed.iter().find(|(at, _)| *at == param) else { return false };
        let sort = self.game.map_or(Sort::Unknown, |game| game.sort(typed.clone()));
        match harm {
            Harm::Text => matches!(sort, Sort::Number | Sort::Other),
            Harm::Amount => matches!(sort, Sort::Text | Sort::Other),
            _ => false,
        }
    }

    pub fn param_reaches(
        &self,
        id: Id,
        mut param: At,
        harm: Harm,
        seen: &mut Seen<'a>,
        money: bool,
        call: Option<(&Call<'a>, At)>,
    ) -> Way {
        work::count(|work| work.steps += 1);
        budget::tick();
        let (record, file) = (self.record(id), id.file);
        if let Some(rest) = record.rest {
            param = param.min(rest);
        }
        if self.proves(id, harm) || self.is_no_such_type(record, param, harm) {
            return None;
        }
        let safe = if harm == Harm::Text { seen.cleaned.clone() } else { None };
        for end in record.ends.iter().filter(|end| end.harm == harm && end.param == param) {
            // "add(player, key, amount)" only changes money when the caller asks for a money key.
            if !self.all_clean(&end.fields, safe.as_ref(), file)
                && (money || !end.keyed)
                && (!end.maybe || seen.certain)
                && !self.cleaned(&end.through, file, harm, Some(end.need))
                && !self.is_proven(end.proven.as_ref(), file)
            {
                return Some((end.need, vec![Step { file, line: end.line }]));
            }
        }
        if !seen.params.insert((id, param, harm)) {
            return None;
        }
        let travels = travels_as(harm);
        for pass in record.passes.iter().filter(|pass| pass.param == param && pass.harm == travels) {
            if self.cleaned(&pass.through, file, harm, None)
                || self.all_clean(&pass.fields, safe.as_ref(), file)
                || self.is_proven(pass.proven.as_ref(), file)
            {
                continue;
            }
            // The parts that were filtered stay filtered while the whole table is passed on.
            let is_whole = pass.fields.contains(&"*");
            seen.cleaned = if is_whole { together(safe.as_ref(), pass.cleaned.as_ref()) } else { None };
            let before = seen.certain;
            seen.certain |= pass.certain;
            let way = self.reaches(&pass.call, pass.argument, harm, file, seen);
            seen.certain = before;
            seen.cleaned.clone_from(&safe);
            if let Some((need, mut trail)) = way {
                if !pass.checks.covers(need) && !self.cleaned(&pass.through, file, harm, Some(need)) {
                    trail.insert(0, Step { file, line: pass.line });
                    return Some((need, trail));
                }
            }
        }
        for store in record.stores.iter().filter(|store| store.param == param && store.harm == travels) {
            if self.all_clean(&store.fields, safe.as_ref(), file)
                || self.cleaned(&store.through, file, harm, None)
                || self.is_proven(store.proven.as_ref(), file)
                || store.unsure && !self.made_text(&store.through, file)
            {
                continue;
            }
            let key = match store.key_param {
                // The caller says where it goes: Data.Set(player, "motto", text)
                Some(param) => {
                    let given = call.and_then(|(call, shift)| call.strings.iter().find(|(at, _)| *at == param - shift));
                    let Some((_, key)) = given else { continue };
                    Key::from(*key)
                }
                None => store.key.clone(),
            };
            seen.cleaned = None;
            let way = self.store_reaches(store, &key, harm, file, seen);
            seen.cleaned.clone_from(&safe);
            if let Some((need, mut trail)) = way {
                if !self.cleaned(&store.through, file, harm, Some(need)) {
                    trail.insert(0, Step { file, line: store.line });
                    return Some((need, trail));
                }
            }
        }
        None
    }

    // Protection -------------------------------------------------------------------------------

    /// Is the function run inside a pcall somewhere, even if that happens in another script?
    pub fn is_protected(&self, id: Id) -> bool {
        let record = self.record(id);
        self.game.is_some_and(|game| {
            record.name.is_some_and(|name| game.is_name_protected(name))
                || match id.file {
                    OWN => game.is_line_safe(self.own.script as FileId, record.line),
                    _ => game.is_safe(id),
                }
        })
    }

    /// The way from a function to one that has this line, such as the place where it starts a loop.
    /// With `guess`, a function that is the only one of its name in the game will do.
    pub fn way_to(
        &self,
        id: Id,
        line: fn(&Record) -> Option<u32>,
        guess: bool,
        seen: &mut Set<Id>,
    ) -> Option<Vec<Step>> {
        if !seen.insert(id) {
            return None;
        }
        let record = self.record(id);
        if let Some(line) = line(record) {
            return Some(vec![Step { file: id.file, line }]);
        }
        for call in &record.calls {
            let found = self.candidates(call, id.file);
            if (found.exact || guess) && found.len() == 1 {
                if let Some(mut way) = self.way_to(found[0], line, guess, seen) {
                    way.insert(0, Step { file: id.file, line: call.line });
                    return Some(way);
                }
            }
        }
        None
    }
}

/// Which functions run inside a pcall, because they are given to one or called by such a function. One answer for each
/// function of the game.
pub fn find_safe(game: Ask) -> Vec<bool> {
    let nothing = File::default();
    let world = World { own: &nothing, game: Some(game) };
    let (mut found, mut queue) = (vec![false; game.size()], Vec::new());
    let mut add = |ids: &[Id], queue: &mut Vec<Id>| {
        for id in ids {
            if !std::mem::replace(&mut found[game.place(*id)], true) {
                queue.push(*id);
            }
        }
    };
    for (file, item) in game.handed() {
        if item.to.as_ref().is_none_or(|call| world.call_surely_has(call, facts::GUARDS, file)) {
            match &item.what {
                Listener::Here(index) => add(&[Id { file, index: *index }], &mut queue),
                Listener::There(call) => {
                    let records = world.candidates(call, file);
                    if records.exact {
                        add(&records, &mut queue);
                    }
                }
            }
        }
    }
    while let Some(id) = queue.pop() {
        for call in &world.record(id).calls {
            let records = world.candidates(call, id.file);
            if records.exact {
                add(&records, &mut queue);
            }
        }
    }
    found
}
