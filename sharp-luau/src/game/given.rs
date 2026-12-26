//! What modules give to the scripts that require them, for the whole game.
//!
//! Each script says for itself what it gives and what it does with modules ([`crate::gives`]). Here all of that comes
//! together: which module each "require" means, and which values no script can change. A script that reads one of those
//! is looked at once more with them. What came out is kept with a print of everything that it was made from, so it is
//! made again exactly when something in it is different.
//!
//! No module is ever loaded for this. If it isn't clear which one is meant, or somebody could change something, the
//! value stays unknown.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use super::util::{Map, Set};
use super::weigh::{weigh, weighs_nothing, Seen, Weigh};
use super::Mistake;
use crate::budget::Budget;
use crate::gives::{Act, Base, Field, Gift, Gifts, Imports, Name, Need, Offer, Place, Snippet};
use crate::possible::{ANY, FUNCTION};
use crate::room::Mode;

/// Tables further inside than this stay unknown, also those that contain themselves.
const DEEP: usize = 16;
/// More than this is never handed on through a module, so a game with strange modules can't take forever.
const MANY_TOUCHES: usize = 100_000;

/// A script, as far as this needs it.
#[derive(Clone, Copy)]
pub struct Giver<'g> {
    /// The number that [`Place`]s have.
    pub number: usize,
    pub path: Option<&'g str>,
    pub offer: &'g Offer,
}

/// What came out when a script was looked at with what it gets from modules.
pub struct Linked {
    /// Of everything that it got.
    pub print: u64,
    /// Nothing if that took too long. Then what is known without modules still counts.
    pub result: Option<Result>,
}

pub struct Result {
    pub mistakes: Vec<Mistake>,
    /// What it gives itself.
    pub gift: Option<Gift>,
}

/// What is kept about a script for the next time.
#[derive(Default)]
pub struct Slot {
    pub linked: Option<Linked>,
    /// The modules that it means. Has to go when any script comes, goes or moves.
    pub meant: Option<Arc<[Meant]>>,
    /// Of everything that its modules give, also what it doesn't read. Has to go when the script itself changes.
    pub given: Option<u64>,
}

/// One look at a script.
pub struct Look {
    pub at: usize,
    pub print: u64,
    pub imports: Imports,
}

/// The modules that a script can mean in one place.
#[derive(Default)]
pub struct Meant {
    /// All that it can be.
    maybe: Vec<usize>,
    /// It is the only one of these, for certain.
    is_certain: bool,
}

/// How far values can come through one module after the other.
fn reach(mode: Mode) -> usize {
    match mode {
        Mode::Off | Mode::Fast => 0,
        Mode::Balanced => 3,
        Mode::Deep => 16,
    }
}

/// Finds out what every script gets, and tells for which ones that has changed. `look` does the looking for some scripts that don't need each other. If it gives
/// nothing back, everything stops there.
pub fn link(
    givers: &[Giver],
    slots: &mut [Slot],
    changed: &mut Vec<usize>,
    budget: &Budget,
    mut look: impl FnMut(Vec<Look>) -> Option<Vec<Linked>>,
) -> Option<()> {
    let reach = reach(budget.mode);
    let is_any = reach > 0 && givers.iter().any(|giver| giver.offer.gift.is_some());
    if !is_any {
        for (at, slot) in slots.iter_mut().enumerate() {
            slot.given = None;
            if slot.linked.take().is_some() {
                changed.push(at);
            }
        }
        return Some(());
    }
    let all = All::new(givers, slots);
    let (rounds, last) = all.rounds(reach);
    let mut gifts: Vec<Option<Gift>> = vec![None; givers.len()];
    for (at, round) in rounds.iter().chain([&last]).enumerate() {
        if at == rounds.len() {
            // These need each other, or are too far away. They only get what is known without that.
            for at in &last {
                gifts[*at] = all.finish(*at, givers[*at].offer.gift.as_ref(), &gifts);
            }
        }
        let mut looks = Vec::new();
        for at in round {
            let given = all.given(*at, &gifts, budget.steps);
            if slots[*at].given == Some(given) {
                continue;
            }
            slots[*at].given = Some(given);
            match all.imports(*at, &gifts, budget.steps) {
                Some((print, imports)) => {
                    if slots[*at].linked.as_ref().is_none_or(|before| before.print != print) {
                        looks.push(Look { at: *at, print, imports });
                    }
                }
                None => {
                    if slots[*at].linked.take().is_some() {
                        changed.push(*at);
                    }
                }
            }
        }
        let which: Vec<usize> = looks.iter().map(|look| look.at).collect();
        if !which.is_empty() {
            let Some(made) = look(looks) else {
                // Nobody looked at them, so the next time isn't the same as this one.
                which.into_iter().for_each(|at| slots[at].given = None);
                return None;
            };
            for (at, new) in which.into_iter().zip(made) {
                if new.print == 0 {
                    slots[at].given = None;
                }
                slots[at].linked = Some(new);
                changed.push(at);
            }
        }
        if at < rounds.len() {
            for at in round {
                let result = slots[*at].linked.as_ref().and_then(|linked| linked.result.as_ref());
                let gift = result.map_or(&givers[*at].offer.gift, |result| &result.gift);
                gifts[*at] = all.finish(*at, gift.as_ref(), &gifts);
            }
        }
    }
    Some(())
}

/// What a read finds in what a module gives.
enum Read<'g> {
    Field(&'g Field),
    /// Any of the fields of this table.
    Any(&'g Gifts),
    /// Nothing is there, and nobody puts something there. This is the table.
    Nothing(Place),
    Unknown,
}

/// What somebody does with a part of a module.
type Touched<'g> = (&'g [Option<Name>], Act);
/// The number of a module, a part of it, and what somebody does there. Without the last one it is only read.
type Step<'g> = (usize, &'g [Option<Name>], Option<Act>);

/// Everything that is known about the game before the first look.
struct All<'g> {
    givers: &'g [Giver<'g>],
    /// For each script, what each of its needs means.
    meant: Vec<Arc<[Meant]>>,
    /// What all scripts together do with a module.
    touches: Vec<Vec<Touched<'g>>>,
    /// What all scripts read of a module.
    reads: Vec<Vec<&'g [Option<Name>]>>,
    /// The names that somebody writes, if somebody has modules without a name.
    writes: Option<Set<u64>>,
    /// Somebody writes any names into any module.
    is_wild: bool,
}

impl<'g> All<'g> {
    fn new(givers: &'g [Giver<'g>], slots: &mut [Slot]) -> Self {
        let (mut by_path, mut by_name) = (Map::<&str, Vec<usize>>::default(), Map::<&str, Vec<usize>>::default());
        if slots.iter().any(|slot| slot.meant.is_none()) {
            for (at, giver) in givers.iter().enumerate() {
                if let Some(path) = giver.path {
                    by_path.entry(path).or_default().push(at);
                    by_name.entry(path.rsplit('.').next().unwrap_or(path)).or_default().push(at);
                }
            }
        }
        let meant = |(giver, slot): (&Giver, &mut Slot)| -> Arc<[Meant]> {
            let mean = |need| mean(need, giver, givers, &by_path, &by_name);
            slot.meant.get_or_insert_with(|| giver.offer.needs.iter().map(mean).collect()).clone()
        };
        let meant = givers.iter().zip(slots).map(meant).collect();
        let has_loader = givers.iter().any(|giver| giver.offer.is_loader);
        let mut all = Self {
            givers,
            meant,
            touches: vec![Vec::new(); givers.len()],
            reads: vec![Vec::new(); givers.len()],
            writes: has_loader.then(|| givers.iter().flat_map(|giver| giver.offer.writes.iter().copied()).collect()),
            is_wild: givers.iter().any(|giver| giver.offer.is_wild),
        };
        all.collect();
        all
    }

    /// Brings what each script does with a module to that module, also if it got it from another one.
    fn collect(&mut self) {
        let mut open: Vec<Step<'g>> = Vec::new();
        for (giver, meant) in self.givers.iter().zip(&self.meant) {
            for (need, path, act) in &giver.offer.touches {
                open.extend(meant[*need].maybe.iter().map(|module| (*module, &path[..], Some(*act))));
            }
        }
        self.follow(open);
        // What somebody reads only matters if there is something that others change.
        if self.writes.is_none() && self.touches.iter().all(Vec::is_empty) {
            return;
        }
        let mut open = Vec::new();
        for (giver, meant) in self.givers.iter().zip(&self.meant) {
            for (need, path) in &giver.offer.reads {
                let modules = meant[*need].maybe.iter().filter(|module| {
                    let has_modules =
                        matches!(&self.givers[**module].offer.gift, Some(Gift::Table(table)) if table.has_modules);
                    has_modules
                        || matches!(self.givers[**module].offer.gift, Some(Gift::Module(_)))
                        || self.writes.is_some()
                        || !self.touches[**module].is_empty()
                });
                open.extend(modules.map(|module| (*module, &path[..], None)));
            }
        }
        self.follow(open);
    }

    fn follow(&mut self, mut open: Vec<Step<'g>>) {
        let mut seen: Set<Step<'_>> = Set::default();
        while let Some(one @ (module, path, act)) = open.pop() {
            if !seen.insert(one) {
                continue;
            }
            if seen.len() > MANY_TOUCHES {
                self.is_wild = true;
                return;
            }
            let Some(gift) = &self.givers[module].offer.gift else { continue };
            match act {
                Some(act) => self.touches[module].push((path, act)),
                None => self.reads[module].push(path),
            }
            let meant = &self.meant[module];
            hand_on(gift, path, act, &mut |need, path, act| {
                open.extend(meant[need].maybe.iter().map(|module| (*module, path, act)));
            });
        }
    }

    /// The scripts in an order in which each one comes after those that it needs, and the ones for which there is none.
    fn rounds(&self, reach: usize) -> (Vec<Vec<usize>>, Vec<usize>) {
        let count = self.givers.len();
        let (mut waits, mut wanted) = (vec![0; count], vec![Vec::new(); count]);
        for (at, meant) in self.meant.iter().enumerate() {
            let modules: Set<usize> =
                meant.iter().filter(|meant| meant.is_certain).map(|meant| meant.maybe[0]).collect();
            for module in modules {
                waits[at] += 1;
                wanted[module].push(at);
            }
        }
        let mut round: Vec<usize> = (0..count).filter(|at| waits[*at] == 0).collect();
        let mut is_done = vec![false; count];
        let mut rounds = Vec::new();
        while !round.is_empty() && rounds.len() <= reach {
            let mut next = Vec::new();
            for at in &round {
                is_done[*at] = true;
                for other in &wanted[*at] {
                    waits[*other] -= 1;
                    if waits[*other] == 0 {
                        next.push(*other);
                    }
                }
            }
            next.sort_unstable();
            rounds.push(std::mem::replace(&mut round, next));
        }
        (rounds, (0..count).filter(|at| !is_done[*at]).collect())
    }

    /// What a module gives after everything that the scripts do with it. The modules in it are put in.
    fn finish(&self, at: usize, gift: Option<&Gift>, gifts: &[Option<Gift>]) -> Option<Gift> {
        let gift = gift?;
        if self.is_wild {
            return None;
        }
        let gift = self.touched(gift, &self.touches[at], &self.reads[at], at, gifts, 0);
        (gift != Gift::ANYTHING).then(|| gift.with_own())
    }

    fn touched(
        &self,
        gift: &Gift,
        touches: &[(&[Option<Name>], Act)],
        reads: &[&[Option<Name>]],
        at: usize,
        gifts: &[Option<Gift>],
        depth: usize,
    ) -> Gift {
        let table = match gift {
            Gift::Module(need) => {
                let meant = &self.meant[at][*need];
                let module = meant.maybe.first().filter(|_| meant.is_certain);
                return module.and_then(|module| gifts[*module].clone()).unwrap_or(Gift::ANYTHING);
            }
            // Most tables stay as they are.
            Gift::Table(table) if touches.is_empty() && !table.has_modules && self.writes.is_none() => {
                return gift.clone();
            }
            Gift::Table(table) if depth < DEEP => table,
            Gift::Table(_) => return Gift::ANYTHING,
            _ => return gift.clone(),
        };
        if touches.iter().any(|(path, act)| path.is_empty() && *act != Act::Spreads) {
            return Gift::ANYTHING;
        }
        let is_spread = touches.iter().any(|(path, _)| path.is_empty());
        let is_open = table.is_open || touches.iter().any(|(path, act)| matches!(path, [None]) && *act == Act::Writes);
        let is_written = |name: &Name| self.writes.as_ref().is_some_and(|writes| writes.contains(&name.print()));
        let is_changed = |name: &Name| {
            let is_it = |path: &[Option<Name>]| matches!(path, [one] if one.as_ref().is_none_or(|one| one == name));
            is_written(name) || touches.iter().any(|(path, act)| *act == Act::Writes && is_it(path))
        };
        let mut fields: Vec<(Name, Field)> = Vec::with_capacity(table.fields.len());
        for (name, field) in &table.fields {
            let mut inner: Vec<(&[Option<Name>], Act)> = Vec::new();
            let is_it = |one: &Option<Name>| one.as_ref().is_none_or(|one| one == name);
            for (path, act) in touches {
                if let [one, rest @ ..] = path {
                    if is_it(one) {
                        inner.push((rest, *act));
                    }
                }
            }
            if is_spread {
                inner.push((&[], Act::Leaks));
            }
            let read = reads.iter().filter_map(|path| path.split_first().filter(|(one, _)| is_it(one)));
            let read: Vec<&[Option<Name>]> = read.map(|(_, rest)| rest).collect();
            let gift = if is_changed(name) {
                Gift::ANYTHING
            } else {
                self.touched(&field.gift, &inner, &read, at, gifts, depth + 1)
            };
            fields.push((name.clone(), Field { gift, place: field.place }));
        }
        // What isn't there can also be put there, but it only matters if somebody asks for it.
        let mut is_open = is_open;
        let mut missing: Set<&Name> = Set::default();
        for path in reads {
            match path.first() {
                Some(Some(name)) if table.get(name).is_none() && is_changed(name) => _ = missing.insert(name),
                Some(None) => is_open |= self.writes.is_some(),
                _ => {}
            }
        }
        fields
            .extend(missing.into_iter().map(|name| (name.clone(), Field { gift: Gift::ANYTHING, place: table.place })));
        Gift::Table(Gifts::new(fields, is_open, table.place).into())
    }

    /// A print of everything that the modules of a script give.
    fn given(&self, at: usize, gifts: &[Option<Gift>], steps: u64) -> u64 {
        let mut hasher = DefaultHasher::new();
        steps.hash(&mut hasher);
        for meant in &*self.meant[at] {
            match gifts[..].get(meant.maybe.first().copied().unwrap_or(usize::MAX)).filter(|_| meant.is_certain) {
                Some(Some(gift)) => gift.write(&mut hasher),
                _ => 0.hash(&mut hasher),
            }
        }
        hasher.finish()
    }

    /// What a script gets from the modules that it requires, and a print of all that it reads there. Nothing if that
    /// says nothing new.
    fn imports(&self, at: usize, gifts: &[Option<Gift>], steps: u64) -> Option<(u64, Imports)> {
        let giver = &self.givers[at];
        let given = |need: usize| {
            let meant = &self.meant[at][need];
            if meant.is_certain {
                gifts[meant.maybe[0]].as_ref()
            } else {
                None
            }
        };
        let mut hasher = DefaultHasher::new();
        // One that took too long gets another try with more.
        steps.hash(&mut hasher);
        let mut needed: Set<usize> = Set::default();
        for (at, (need, path)) in giver.offer.reads.iter().enumerate() {
            let Some(gift) = given(*need) else { continue };
            let is_worth_it = match read(gift, path) {
                Read::Field(field) => {
                    (0, at, field.place).hash(&mut hasher);
                    field.gift.write(&mut hasher);
                    !matches!(field.gift, Gift::Some(ANY | FUNCTION))
                }
                Read::Any(gifts) => {
                    (1, at, gifts.print).hash(&mut hasher);
                    !gifts.is_open
                }
                Read::Nothing(place) => {
                    (2, at, place).hash(&mut hasher);
                    true
                }
                // Which fields a table has is told by the other reads.
                Read::Unknown if path.is_empty() && !matches!(gift, Gift::Table(_)) => {
                    (3, at).hash(&mut hasher);
                    gift.write(&mut hasher);
                    !matches!(gift, Gift::Some(ANY | FUNCTION))
                }
                Read::Unknown => false,
            };
            if is_worth_it {
                needed.insert(*need);
            }
        }
        if needed.is_empty() {
            return None;
        }
        let mut imports = Imports::new();
        for (at, need) in giver.offer.needs.iter().enumerate() {
            let Some(gift) = given(at) else { continue };
            let place = match gift {
                Gift::Table(gifts) => gifts.place,
                _ => Place { script: giver.number, line: 0, text: 0 },
            };
            let field = Arc::new(Field { gift: gift.clone(), place });
            imports.extend(need.at.iter().map(|at| (*at, field.clone())));
        }
        Some((hasher.finish(), imports))
    }
}

/// Follows a path in what a module gives.
fn read<'g>(gift: &'g Gift, path: &[Option<Name>]) -> Read<'g> {
    let mut gift = gift;
    let mut last = None;
    for name in path {
        let Gift::Table(gifts) = gift else { return last.map_or(Read::Unknown, Read::Field) };
        let Some(name) = name else { return Read::Any(gifts) };
        match gifts.get(name) {
            Some(field) => (gift, last) = (&field.gift, Some(field)),
            None if gifts.is_open => return last.map_or(Read::Unknown, Read::Field),
            None => return Read::Nothing(gifts.place),
        }
    }
    last.map_or(Read::Unknown, Read::Field)
}

/// Tells what happens to the modules in what a module gives, if this happens to that.
fn hand_on<'g>(
    gift: &Gift,
    path: &'g [Option<Name>],
    act: Option<Act>,
    tell: &mut dyn FnMut(usize, &'g [Option<Name>], Option<Act>),
) {
    match gift {
        Gift::Module(need) => tell(*need, path, act),
        Gift::Table(gifts) => match path {
            [] => {
                if act.is_some_and(|act| act != Act::Writes) {
                    gifts.fields.iter().for_each(|(_, field)| hand_on(&field.gift, path, Some(Act::Leaks), tell));
                }
            }
            [name, rest @ ..] => {
                let is_it = |other: &Name| name.as_ref().is_none_or(|name| name == other);
                for (_, field) in gifts.fields.iter().filter(|(other, _)| is_it(other)) {
                    // Another value in the place of a module changes nothing in the module.
                    if !(rest.is_empty() && act == Some(Act::Writes)) {
                        hand_on(&field.gift, rest, act, tell);
                    }
                }
            }
        },
        _ => {}
    }
}

/// Which modules a script can mean.
fn mean(
    need: &Need,
    giver: &Giver,
    givers: &[Giver],
    by_path: &Map<&str, Vec<usize>>,
    by_name: &Map<&str, Vec<usize>>,
) -> Meant {
    let Some(last) = need.steps.last() else { return Meant::default() };
    let name = last.rsplit('.').next().unwrap_or(last);
    let same = by_name.get(name).map_or(&[][..], Vec::as_slice);
    let exact = match need.base {
        Base::Unknown => None,
        Base::Game => Some(need.steps.join(".")),
        Base::Script => giver.path.and_then(|path| from_script(path, &need.steps)),
    };
    if let Some(found) = exact.as_ref().and_then(|path| by_path.get(&**path)) {
        return Meant { maybe: found.clone(), is_certain: need.is_certain && found.len() == 1 };
    }
    if need.base != Base::Unknown {
        return Meant { maybe: same.to_vec(), is_certain: false };
    }
    let end = need.steps.join(".");
    let is_it = |at: &&usize| {
        let rest = givers[**at].path.and_then(|path| path.strip_suffix(&*end));
        rest.is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    };
    match same.iter().filter(is_it).collect::<Vec<_>>()[..] {
        // The others can't be meant, because their names on the way are different ones.
        [only] => Meant { maybe: vec![*only], is_certain: need.is_certain },
        _ => Meant { maybe: same.to_vec(), is_certain: false },
    }
}

/// The full name of what a script finds from its own place.
fn from_script(own: &str, steps: &[Arc<str>]) -> Option<String> {
    let mut path = own;
    let mut steps = steps.iter().peekable();
    while steps.next_if(|step| &***step == "Parent").is_some() {
        path = path.rsplit_once('.')?.0;
    }
    let mut path = path.to_owned();
    for step in steps {
        if &**step == "Parent" {
            path.truncate(path.rfind('.')?);
        } else {
            path = path + "." + step;
        }
    }
    Some(path)
}

weigh!(Slot { linked, meant } given);
weigh!(Meant { maybe } is_certain);
weigh!(Linked { result } print);
weigh!(Result { mistakes, gift });
weigh!(Offer { gift, needs, touches, reads, writes } is_loader, is_wild);
weigh!(Need { steps, at } base, is_certain);
weigh!(Gifts { fields } is_open, place, has_modules, has_readers, print);
weigh!(Field { gift } place);
weigh!(Snippet { source, known, own, lines } script, print);
weighs_nothing!(Act, Place);

impl Weigh for Name {
    fn inside(&self, seen: &mut Seen) -> usize {
        match self {
            Self::Text(text) => text.inside(seen),
            Self::Number(_) => 0,
        }
    }
}
impl Weigh for Gift {
    fn inside(&self, seen: &mut Seen) -> usize {
        match self {
            Self::Text(text) => size_of_val(&**text),
            Self::Table(gifts) => gifts.inside(seen),
            Self::Function(snippet) => snippet.inside(seen),
            Self::Some(_) | Self::Number(_) | Self::Module(_) => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gives, parser};

    /// A check that is stopped here goes on where it was the next time.
    #[test]
    fn a_stopped_look_is_done_again() {
        let sources = ["return { Speed = 16 }", "local M = require(script.Parent.M)\nprint(M.Speed.X.Y)"];
        let offers: Vec<Offer> = sources
            .iter()
            .enumerate()
            .map(|(at, source)| {
                let parsed = parser::parse(source.as_bytes());
                parsed.flow_in_game(Imports::default());
                gives::offer(source.as_bytes(), &parsed, at)
            })
            .collect();
        let paths = ["Workspace.M", "Workspace.Main"];
        let givers: Vec<Giver> =
            (0..2).map(|at| Giver { number: at, path: Some(paths[at]), offer: &offers[at] }).collect();
        let mut slots: Vec<Slot> = (0..2).map(|_| Slot::default()).collect();
        let budget = Budget::default();
        let mut looked = Vec::new();
        for is_stopped in [true, false, false] {
            let mut changed = Vec::new();
            let done = link(&givers, &mut slots, &mut changed, &budget, |looks| {
                looked.extend(looks.iter().map(|look| look.at));
                let made = looks.iter().map(|look| Linked { print: look.print, result: None }).collect();
                (!is_stopped).then_some(made)
            });
            assert_eq!(done.is_none(), is_stopped);
        }
        assert_eq!(looked, [1, 1], "once for the one that was stopped, once for the next, and then never again");
    }
}
