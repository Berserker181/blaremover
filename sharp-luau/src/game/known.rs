//! What every function in a game does, together with everything that it calls.
//!
//! Following each call again and again takes for ever in a big game, where thousands of functions share
//! names such as "new". So this works out each fact once, for all functions at the same time: it starts at
//! the functions that do it themselves, and goes from there to whoever calls them.

use std::sync::OnceLock;

use super::facts::{self, Call, Facts, FileId, Game, Id, Record, OWN};
use super::follow::{sounds_like_filter, World};
use super::util::Map;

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

/// Where a list of functions is, how long it is, and if it is exact and each.
type Same = (*const Id, usize, bool, bool);

#[derive(Default)]
struct Graph {
    /// The number of the first function of each script.
    starts: Vec<u32>,
    size: usize,
    groups: Vec<Group>,
    /// Which groups each function is in.
    member_of: Vec<Vec<u32>>,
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

impl Known {
    pub fn has(&self, game: &Game, id: Id, fact: Facts, exact_only: bool) -> bool {
        let graph = self.graph.get_or_init(|| Graph::new(game));
        let answers = &self.answers[2 * fact.trailing_zeros() as usize + usize::from(exact_only)];
        let answers = answers.get_or_init(|| graph.solve(game, fact, exact_only));
        answers[graph.starts[id.file as usize] as usize + id.index]
    }
}

impl Graph {
    fn new(game: &Game) -> Self {
        let mut graph = Self::default();
        for file in &game.files {
            graph.starts.push(graph.size as u32);
            graph.size += file.records.len();
        }
        graph.member_of = vec![Vec::new(); graph.size];
        let own = facts::File::default();
        let world = World { own: &own, game: Some(game) };
        // Most calls mean the same functions as many others.
        let mut known: Map<Same, u32> = Map::default();
        for (file, id) in game.files.iter().zip(0..) {
            for (record, index) in file.records.iter().zip(graph.starts[id as usize]..) {
                for call in record.calls.iter() {
                    graph.add_call(&world, call, id, index, &mut known);
                }
            }
        }
        graph
    }

    fn add_call<'a>(
        &mut self,
        world: &World<'_, 'a>,
        call: &Call<'a>,
        file: FileId,
        record: u32,
        known: &mut Map<Same, u32>,
    ) {
        let found = world.candidates(call, file);
        let mut add = || {
            let number = self.groups.len() as u32;
            for id in found.iter() {
                debug_assert_ne!(id.file, OWN);
                self.member_of[self.starts[id.file as usize] as usize + id.index].push(number);
            }
            let (exact, each) = (found.exact, found.each);
            self.groups.push(Group { size: found.len() as u32, exact, each, calls: Vec::new() });
            number
        };
        let group = match found.shared() {
            Some(ids) => *known.entry((ids.as_ptr(), ids.len(), found.exact, found.each)).or_insert_with(add),
            None => add(),
        };
        let filter = sounds_like_filter(call);
        self.groups[group as usize].calls.push(From { record, any: call.any, filter });
    }

    /// Which functions do this, themselves or through what they call.
    fn solve(&self, game: &Game, fact: Facts, exact_only: bool) -> Vec<bool> {
        let own = facts::File::default();
        let world = World { own: &own, game: Some(game) };
        let mut does = vec![false; self.size];
        let mut never = vec![false; self.size];
        // The functions whose callers still have to hear about it.
        let mut news: Vec<u32> = Vec::new();
        let records = game.files.iter().zip(0..).flat_map(|(file, id)| file.records.iter().map(move |r| (r, id)));
        for ((record, file), index) in records.zip(0u32..) {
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
