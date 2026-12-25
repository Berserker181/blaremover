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
    if any || each && fact & (facts::PAUSES | facts::WAITS) == 0 {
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
        if self.gone > left / 4 {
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
