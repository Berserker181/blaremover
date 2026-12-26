//! What every function in a game does, together with everything that it calls.
//!
//! Following each call again and again takes for ever in a big game, where thousands of functions share
//! names such as "new". So this works out each fact once, for all functions at the same time: it starts at
//! the functions that do it themselves, and goes from there to whoever calls them.

use std::sync::OnceLock;

use super::facts::{self, Call, Facts, FileId, Id, Record, OWN};
use super::follow::{sounds_like_filter, Found, World};
use super::on_all_cores;
use super::timings::{self, Part};
use super::util::Map;
use super::weigh::{weigh, weighs_nothing, Seen, Weigh};
use super::whole::{Ask, Asker, Game, KNOWN};
use crate::budget;

/// The functions that a call could mean, and the calls that mean exactly these.
#[derive(Default)]
struct Group {
    size: u32,
    exact: bool,
    each: bool,
    calls: Vec<From>,
}

/// A call, seen from what it calls.
struct From {
    /// The function that it is in.
    record: u32,
    any: bool,
    filter: bool,
}

/// A list of functions, to see that two calls have the same one.
#[derive(PartialEq, Eq, Hash)]
enum Same<'f> {
    /// The game keeps it, so there is only one: where it is, and how long. It can be too long to compare.
    Kept(*const Id, usize),
    /// Made for one call.
    Made(&'f [Id]),
}

#[derive(Default)]
struct Graph {
    groups: Vec<Group>,
    /// Which groups each function is in.
    member_of: Vec<Vec<u32>>,
    calls: usize,
    /// How many calls were taken out again. Their groups stay, so there can be too many of them.
    gone: usize,
}

#[derive(Default)]
pub struct Known {
    graph: OnceLock<Graph>,
    /// For each fact, if we may guess which function a call means, and if we may not.
    answers: [OnceLock<Vec<bool>>; 2 * Facts::BITS as usize],
}

/// Does a call do it, when `yes` of the functions that it could mean do?
pub fn call_does(fact: Facts, yes: usize, size: usize, any: bool, each: bool, exact: bool, filter: bool) -> bool {
    if any || each && fact & (facts::PAUSES | facts::WAITS | facts::OPEN) == 0 {
        return yes > 0 && yes == size;
    } else if fact != facts::FILTERS {
        return yes > 0;
    }
    // Trust a filter only if every function it could be does filter. Go by the name if we can't tell.
    if size > 0 && yes == size {
        true
    } else if size > 0 && (exact || yes == 0) {
        false
    } else {
        filter
    }
}

weighs_nothing!(From);
weigh!(Group { calls } size, exact, each);
weigh!(Graph { groups, member_of } calls, gone);

impl Weigh for Known {
    fn inside(&self, seen: &mut Seen) -> usize {
        let Self { graph, answers } = self;
        graph.inside(seen) + answers.iter().map(|answers| answers.inside(seen)).sum::<usize>()
    }
}

impl Known {
    /// What is still true when only the calls in these scripts are different, and every script has the same functions
    /// as before: which functions each other call means.
    pub fn after_new_calls(self, game: &Game, scripts: &[usize]) -> Self {
        let graph = self.graph.into_inner().and_then(|graph| graph.with_new_calls(game, scripts));
        Self { graph: graph.map_or_else(OnceLock::new, OnceLock::from), ..Self::default() }
    }

    pub fn has(&self, game: &Game, id: Id, fact: Facts, exact_only: bool) -> bool {
        self.answers(game, 2 * fact.trailing_zeros() + u32::from(exact_only))[game.place(id)]
    }

    /// The answers to one question about every function. They are only worked out when somebody asks.
    fn answers(&self, game: &Game, question: u32) -> &[bool] {
        let answers = &self.answers[question as usize];
        if let Some(answers) = answers.get() {
            return answers;
        }
        let _timer = timings::part(Part::Connect);
        answers.get_or_init(|| {
            budget::shared(|| {
                let graph = self.graph.get_or_init(|| Graph::new(game));
                graph.solve(game.ask(&Asker::new(&KNOWN)), 1 << (question / 2), question % 2 == 1)
            })
        })
    }

    /// The questions that somebody asked, one bit for each.
    pub fn solved(&self) -> u32 {
        let answers = self.answers.iter().enumerate().filter(|(_, answers)| answers.get().is_some());
        answers.fold(0, |all, (question, _)| all | 1 << question)
    }

    /// For each function, one bit for each of these questions.
    pub fn marks(&self, game: &Game, solved: u32) -> Vec<u32> {
        let mut marks = vec![0; game.size()];
        for question in (0..u32::BITS).filter(|question| solved & 1 << question != 0) {
            for (marks, yes) in marks.iter_mut().zip(self.answers(game, question)) {
                *marks |= u32::from(*yes) << question;
            }
        }
        marks
    }
}

impl Graph {
    fn new(game: &Game) -> Self {
        let mut graph = Self { member_of: vec![Vec::new(); game.size()], ..Self::default() };
        // Looking up what a call means takes most of the time, and that can happen on all cores.
        let asker = Asker::new(&KNOWN);
        let records: Vec<_> = game.ask(&asker).all_records().zip(0u32..).collect();
        graph.add_calls(game, &records);
        graph
    }

    /// Nothing if it is better to start again.
    fn with_new_calls(mut self, game: &Game, scripts: &[usize]) -> Option<Self> {
        let places: Vec<_> = scripts.iter().map(|script| game.places(*script)).collect();
        let is_old = |call: &From| places.iter().any(|places| places.contains(&(call.record as usize)));
        for group in &mut self.groups {
            group.calls.retain(|call| !is_old(call));
        }
        let left: usize = self.groups.iter().map(|group| group.calls.len()).sum();
        self.gone += self.calls - left;
        self.calls = left;
        // A small game starts again less often than it would need to, so that the tests with small games come by here.
        if self.gone > left / 4 + 1000 {
            return None;
        }
        let asker = Asker::new(&KNOWN);
        let records = game.ask(&asker).all_records().zip(0u32..);
        let records: Vec<_> =
            records.filter(|(_, at)| places.iter().any(|all| all.contains(&(*at as usize)))).collect();
        self.add_calls(game, &records);
        Some(self)
    }

    fn add_calls<'g, 'a: 'g>(&mut self, game: &'g Game<'a>, records: &[((FileId, &'g Record<'a>), u32)]) {
        let own = facts::File::default();
        let parts = records.chunks((records.len() / 32).max(1000));
        let mut askers: Vec<Asker> = parts.clone().map(|_| Asker::new(&KNOWN)).collect();
        let found = on_all_cores(askers.iter_mut().zip(parts).collect(), |(asker, part)| {
            let world = World { own: &own, game: Some(game.ask(asker)) };
            let mut found = Vec::new();
            for ((file, record), index) in part {
                found.extend(record.calls.iter().map(|call| (*index, call, world.candidates(call, *file))));
            }
            found
        });
        // Most calls mean the same functions as many others.
        let mut known = Map::default();
        for (index, call, found) in found.iter().flatten() {
            self.add_call(game, call, found, *index, &mut known);
        }
    }

    fn add_call<'f>(
        &mut self,
        game: &Game,
        call: &Call,
        found: &'f Found,
        record: u32,
        known: &mut Map<(Same<'f>, bool, bool), u32>,
    ) {
        let add = || {
            let number = self.groups.len() as u32;
            for id in found.iter() {
                debug_assert_ne!(id.file, OWN);
                self.member_of[game.place(*id)].push(number);
            }
            let (exact, each) = (found.exact, found.each);
            self.groups.push(Group { size: found.len() as u32, exact, each, calls: Vec::new() });
            number
        };
        let same = found.shared().map_or(Same::Made(found), |ids| Same::Kept(ids.as_ptr(), ids.len()));
        let group = *known.entry((same, found.exact, found.each)).or_insert_with(add);
        let filter = sounds_like_filter(call);
        self.groups[group as usize].calls.push(From { record, any: call.any, filter });
        self.calls += 1;
    }

    /// Which functions do this, themselves or through what they call.
    fn solve(&self, game: Ask, fact: Facts, exact_only: bool) -> Vec<bool> {
        let own = facts::File::default();
        let world = World { own: &own, game: Some(game) };
        let mut does = vec![false; game.size()];
        let mut never = vec![false; game.size()];
        // The functions whose callers still have to hear about it.
        let mut news: Vec<u32> = Vec::new();
        for ((file, record), index) in game.all_records().zip(0u32..) {
            if record.own & fact != 0 || seems_to(&world, record, file, fact) {
                does[index as usize] = true;
                news.push(index);
            } else if fact == facts::FILTERS && record.leak_line.is_some() {
                never[index as usize] = true; // It can hand back the raw text.
            }
        }
        let mut yes = vec![0u32; self.groups.len()];
        let mut tell = |group: &Group, yes: u32, news: &mut Vec<u32>| {
            if exact_only && !group.exact {
                return;
            }
            for call in &group.calls {
                let record = call.record as usize;
                if !does[record]
                    && !never[record]
                    && call_does(
                        fact,
                        yes as usize,
                        group.size as usize,
                        call.any,
                        group.each,
                        group.exact,
                        call.filter,
                    )
                {
                    does[record] = true;
                    news.push(call.record);
                }
            }
        };
        for group in self.groups.iter().filter(|group| group.size == 0) {
            tell(group, 0, &mut news);
        }
        while let Some(record) = news.pop() {
            for number in &self.member_of[record as usize] {
                let (group, yes) = (&self.groups[*number as usize], &mut yes[*number as usize]);
                *yes += 1;
                // Between one and all of them, nothing changes.
                if *yes == 1 || *yes == group.size {
                    tell(group, *yes, &mut news);
                }
            }
        }
        does
    }
}

/// "canCast(player)" sounds like a check. If we can read it, only believe what it really does.
pub fn seems_to<'a>(world: &World<'_, 'a>, record: &Record<'a>, file: FileId, fact: Facts) -> bool {
    let weak = match fact {
        facts::CLOSE => &record.weak_close,
        facts::PAID => &record.weak_paid,
        _ => return false,
    };
    weak.iter().any(|call| {
        let found = world.candidates(call, file);
        !found.exact || found.is_empty()
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::learn::{learn, Learned};
    use super::super::places::Aims;
    use super::super::whole::{has_same_names, Old};
    use super::super::{parse, picture, tree, Reading, Script};
    use super::*;

    const SCRIPTS: usize = 8;

    /// The same numbers every time.
    struct Random(u64);

    impl Random {
        fn below(&mut self, end: usize) -> usize {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as usize % end
        }
        fn one<'c>(&mut self, of: &[&'c str]) -> &'c str {
            of[self.below(of.len())]
        }
    }

    /// A module with some functions. `shape` says how they are written, and everything else is what they do.
    fn source(shape: usize, random: &mut Random) -> String {
        let mut text = "local M = {}\n".to_owned();
        for other in 0..SCRIPTS {
            text += &format!("local M{other} = require(script.Parent.M{other})\n");
        }
        if shape & 1 != 0 {
            text += "setmetatable(M, { __index = M0 })\n";
        }
        for name in ["load", "check", "run"] {
            text += match shape >> 1 & 3 {
                0 => "function M.",
                1 => "function M:",
                2 => "function _G.",
                _ => "local function ",
            };
            text += &format!("{name}(player, value)\n");
            for _ in 0..random.below(4) {
                let (module, called) = (random.below(SCRIPTS), random.one(&["load", "check", "run", "M"]));
                text += &match random.below(9) {
                    0 => format!("\tM{module}.{called}(player, value)\n"),
                    1 => format!("\tM{module}:{called}(value)\n"),
                    2 => format!("\t{called}(player, value)\n"),
                    3 => format!("\tthing.{called}(value)\n"),
                    4 => format!("\tpcall(M{module}.{called}, value)\n"),
                    5 => format!("\tM{module}(value)\n"),
                    6 => "\ttask.wait(1)\n".into(),
                    7 => "\tvalue = game.TextService:FilterStringAsync(value, player.UserId)\n".into(),
                    _ => "\tif os.clock() - last < 1 then return end\n".into(),
                };
            }
            text += "end\n";
        }
        text + if shape & 8 != 0 { "return run\n" } else { "return M\n" }
    }

    fn learned<'a>(names: &'a [String], (at, source): &'a (usize, String)) -> Learned<'a> {
        let script = Script { name: Some(&names[*at]), source, ..Script::default() };
        let (parsed, file) = parse(&script, &picture(&tree(source), Reading::ByMeaning), Aims::default());
        learn(&parsed, file)
    }

    #[test]
    fn a_graph_with_new_calls_is_the_same_as_a_new_one() {
        let mut random = Random(7);
        let rounds = 3000;
        let texts: Vec<(usize, String)> = (0..SCRIPTS + rounds)
            .map(|round| {
                let at = if round < SCRIPTS { round } else { random.below(SCRIPTS) };
                let shape = if random.below(3) == 0 { random.below(16) } else { 0 };
                (at, source(shape, &mut random))
            })
            .collect();
        let names: Vec<String> = (0..SCRIPTS).map(|at| format!("M{at}")).collect();
        let game = |scripts: &[Arc<_>], old| Game::new(scripts.to_vec(), (0..SCRIPTS).collect(), Arc::default(), old);
        let all = (1u64 << (2 * Facts::BITS)) - 1;
        let questions = u32::try_from(all & 0x7fff_ffff).expect("the highest bit has another meaning");
        let mut scripts: Vec<_> = texts[..SCRIPTS].iter().map(|text| Arc::new(learned(&names, text))).collect();
        let mut before = game(&scripts, Old::Nothing);
        let mut kept = 0;
        for text in &texts[SCRIPTS..] {
            before.marks(questions);
            let new = Arc::new(learned(&names, text));
            let is_same = has_same_names(&scripts[text.0], &new);
            scripts[text.0] = new;
            let fresh = game(&scripts, Old::Nothing);
            if is_same {
                kept += 1;
                let patched = game(&scripts, Old::Functions(before.into_derived(), vec![text.0]));
                let (one, other) = (patched.marks(questions), fresh.marks(questions));
                for at in 0..SCRIPTS {
                    assert_eq!(one.of(at), other.of(at), "script {at} after {}:\n{}", text.0, text.1);
                }
                before = patched;
            } else {
                before = fresh;
            }
        }
        assert!(kept > rounds / 4 && kept < rounds, "{kept} of {rounds} had the same functions");
    }
}
