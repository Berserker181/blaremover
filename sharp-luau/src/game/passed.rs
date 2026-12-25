//! Which checks a value has certainly gone through at a place: those that are on every path to it, and since when the
//! variable has not been given another value.
//!
//! [`super::checks`] finds the checks, wherever they are in a function. This follows them along the paths
//! ([`crate::paths`]). A check whose answer changes nothing doesn't count: when the way after a yes and the one after
//! a no meet again, it is forgotten. If each of two ways has a check of its own, what both of them check stays.
//!
//! It is only worked out for a function in which something dangerous has a check. When in doubt, a check counts.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use super::checks::root_before;
use super::facts::{At, Bits, HAS_LIMIT, HAS_SIGN};
use super::parse::{Name, Parsed};
use super::util::Map;
use crate::budget::Steps;
use crate::paths::{Change, Paths, Way, ENDS};

/// A check of a variable. It is known by where it is.
#[derive(Clone, Copy, Debug)]
struct Mark {
    index: At,
    at: u32,
    variable: u32,
    bits: Bits,
    /// The answer after which it protects, if that is known: "count > 10" does so after a no.
    good: Option<bool>,
    /// "levels[id]" says that the id is the name of something and not an amount, whatever is found there.
    is_key: bool,
}

/// A check that is behind us, and what the answer was, if that decided where to go.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Gone {
    mark: u32,
    answer: Option<bool>,
    bits: Bits,
}
/// Checks that differ from path to path, but check the same.
const EACH: u32 = u32::MAX;
/// The script itself wrote the value down, so there is nothing to check.
const FIXED: Gone = Gone { mark: EACH, answer: None, bits: Bits::MAX };

/// The checks that each variable has gone through, in the order of the variables, and then of the checks. One flat
/// list, because a list for each variable needs so many small pieces of memory that the program for Windows is slow.
type State = Rc<Vec<(u32, Gone)>>;

/// Going around loops more often than this doesn't happen in code that people write.
const ROUNDS: usize = 20;
/// With more places times variables than this, checks count wherever they are.
const MOST: usize = 4_000_000;

#[derive(Default)]
pub struct Passed {
    marks: Vec<Mark>,
    known: OnceCell<Option<Known>>,
    asked: RefCell<Map<(u32, At), Bits>>,
}

struct Known {
    /// What is known where each spot begins, if a path leads there.
    states: Vec<Option<State>>,
    /// The spot that the first of them is about.
    from: u32,
    marks: Vec<Mark>,
}

impl Passed {
    pub fn add(&mut self, name: Name, bits: Bits, index: At) {
        if name.variable > 0 {
            self.marks.push(Mark { index, at: 0, variable: name.variable - 1, bits, good: None, is_key: false });
        }
    }

    /// The checks of a variable that count for what happens to it at `index`.
    pub fn at(&self, p: &Parsed, name: Name, index: At) -> Bits {
        // The same place is asked about again and again while values are followed.
        if let Some(bits) = self.asked.borrow().get(&(name.variable, index)) {
            return *bits;
        }
        let bits = self.look_up(p, name, index);
        self.asked.borrow_mut().insert((name.variable, index), bits);
        bits
    }

    fn look_up(&self, p: &Parsed, name: Name, index: At) -> Bits {
        let Some(known) = self.known.get_or_init(|| self.work_out(p)) else { return Bits::MAX };
        let walk = Walk::new(&p.flow, &known.marks, known.from);
        let mut found = walk.bits(&known.states, name, p.place_of(index));
        // In "coins += if count < 10 then count else 0" the check is between the sign and the value.
        let last = if p.code(index + 1) == "(" { p.end_of(index + 1) } else { p.value_end(index + 1, p.size()) };
        for at in index + 1..=last.min(index + 200) {
            if p.name(at) == name && p.is_name(at) && !p.is_part(at) {
                found |= walk.bits(&known.states, name, p.place_of(at));
            }
        }
        found
    }

    fn work_out(&self, p: &Parsed) -> Option<Known> {
        let paths = &*p.flow;
        if paths.functions.is_empty() {
            return None;
        }
        let place = |mark: &Mark| Mark {
            at: p.place_of(mark.index),
            good: good_answer(p, mark),
            is_key: p.code(mark.index) == "[" && mark.bits & (HAS_LIMIT | HAS_SIGN) != 0,
            ..*mark
        };
        let mut marks: Vec<Mark> = self.marks.iter().map(place).collect();
        marks.sort_by_key(|mark| mark.at);
        let first = paths.function_at(marks.first()?.at);
        // The marks are in one function and in those inside it.
        let outer = marks.iter().fold(first, |outer, mark| {
            let mut function = outer;
            while function > 0 && paths.functions[function as usize].end <= mark.at {
                function = paths.functions[function as usize].parent;
            }
            function
        });
        let mut variables: Vec<u32> = marks.iter().map(|mark| mark.variable).collect();
        variables.sort_unstable();
        variables.dedup();
        let route = &paths.functions[outer as usize];
        // The spots of a function come right after those of the functions in it.
        let inside = paths.functions[outer as usize..].iter().take_while(|other| other.start < route.end);
        let from = inside.map(|route| route.first).min()?;
        let spots = (route.last - from) as usize;
        if spots * variables.len() > MOST {
            return None;
        }
        let walk = Walk::new(paths, &marks, from);
        let mut states = vec![None; spots];
        walk.function(outer, State::default(), &mut states)?;
        Some(Known { states, from, marks })
    }
}

/// The answer to a comparison after which the variable is within the limit that was meant. "sign" checks look for
/// numbers that are too small, and the others for those that are too large.
fn good_answer(p: &Parsed, mark: &Mark) -> Option<bool> {
    let is_less = match p.code(mark.index) {
        "==" => return Some(true),
        "~=" => return Some(false),
        "<" | "<=" => true,
        ">" | ">=" => false,
        _ => return None,
    };
    let is_it = |name: Name| name.variable == mark.variable + 1;
    let is_left = match (is_it(root_before(p, mark.index - 1)), is_it(p.name(mark.index + 1))) {
        (true, false) => true,
        (false, true) => false,
        _ => return None,
    };
    let is_below = is_less == is_left;
    if mark.bits & HAS_LIMIT != 0 {
        Some(is_below)
    } else {
        (mark.bits & HAS_SIGN != 0).then_some(!is_below)
    }
}

struct Walk<'p> {
    paths: &'p Paths,
    marks: &'p [Mark],
    from: u32,
    steps: Steps,
}

/// Something that happens in a spot.
enum Event<'p> {
    Mark(u32),
    Change(&'p Change),
    /// Another function is written here.
    Function(u32),
}

/// Where a variable is in the list.
fn place(state: &State, variable: u32) -> std::ops::Range<usize> {
    let first = state.partition_point(|(id, _)| *id < variable);
    first..first + state[first..].iter().take_while(|(id, _)| *id == variable).count()
}

fn get(state: &State, variable: u32) -> &[(u32, Gone)] {
    &state[place(state, variable)]
}

fn set(state: &mut State, variable: u32, gone: impl IntoIterator<Item = Gone>) {
    let place = place(state, variable);
    let mut gone = gone.into_iter().peekable();
    if !place.is_empty() || gone.peek().is_some() {
        Rc::make_mut(state).splice(place, gone.map(|one| (variable, one)));
    }
}

/// One more check, or another answer to it.
fn add(state: &mut State, variable: u32, one: Gone) {
    let place = place(state, variable);
    let known = &state[place.clone()];
    // Around a loop it is there already.
    if known.iter().filter(|(_, gone)| gone.mark == one.mark).eq([&(variable, one)]) {
        return;
    }
    remove(state, variable, one.mark);
    let at = state.partition_point(|other| *other < (variable, one));
    Rc::make_mut(state).insert(at, (variable, one));
}

fn remove(state: &mut State, variable: u32, mark: u32) {
    let is_it = |(id, gone): &(u32, Gone)| *id == variable && gone.mark == mark;
    if state.iter().any(is_it) {
        Rc::make_mut(state).retain(|one| !is_it(one));
    }
}

fn all_bits(gone: &[(u32, Gone)]) -> Bits {
    gone.iter().fold(0, |bits, (_, one)| bits | one.bits)
}

/// What holds for a variable on both of two paths, added to `both`.
fn meet(variable: u32, one: &[(u32, Gone)], other: &[(u32, Gone)], both: &mut Vec<(u32, Gone)>) {
    let first = both.len();
    both.extend(one.iter().filter(|gone| other.contains(gone)));
    // A check that went one way here and the other way there has decided nothing.
    let alone = |gone: &[(u32, Gone)], other: &[(u32, Gone)]| {
        let is_open = |(_, gone): &&(u32, Gone)| {
            gone.mark == EACH || !other.iter().any(|(_, other)| other.mark == gone.mark && other.answer != gone.answer)
        };
        gone.iter().filter(is_open).fold(0, |bits, (_, gone)| bits | gone.bits)
    };
    let bits = alone(one, other) & alone(other, one) & !all_bits(&both[first..]);
    if bits != 0 {
        both.push((variable, Gone { mark: EACH, answer: None, bits }));
        both[first..].sort_unstable();
    }
}

impl<'p> Walk<'p> {
    fn new(paths: &'p Paths, marks: &'p [Mark], from: u32) -> Self {
        Self { paths, marks, from, steps: Steps::default() }
    }

    /// Follows one function and those inside it. Gives what holds after it, wherever it returns, or nothing if it
    /// takes too long.
    fn function(&self, number: u32, start: State, states: &mut Vec<Option<State>>) -> Option<Option<State>> {
        let route = &self.paths.functions[number as usize];
        let ways: Vec<Way> =
            self.paths.numbered_ways(number).filter(|(way, _)| self.paths.open[*way]).map(|(_, way)| *way).collect();
        // For each spot, what holds at its end.
        let mut ends: Vec<Option<State>> = vec![None; (route.last - route.first) as usize];
        let has_loop = ways.iter().any(|way| way.is_back());
        for _ in 0..ROUNDS {
            let mut is_done = true;
            let mut next = 0;
            for spot in route.first..route.last {
                let mut state = (spot == route.first).then(|| start.clone());
                while let Some(way) = ways.get(next).filter(|way| way.to == spot) {
                    next += 1;
                    let Some(end) = &ends[(way.from - route.first) as usize] else { continue };
                    let after = self.answer(end, way.when());
                    state = Some(match state {
                        Some(before) => self.join(&before, &after),
                        None => after,
                    });
                }
                if let Some(end) = &mut state {
                    states[(spot - self.from) as usize] = Some(end.clone());
                    let (first, last) = (self.paths.spots[spot as usize].at, self.paths.end_of(spot, number));
                    self.go(number, end, (first, last), Some(states))?;
                }
                let end = &mut ends[(spot - route.first) as usize];
                is_done = is_done && *end == state;
                *end = state;
            }
            if is_done || !has_loop {
                let mut after: Option<State> = None;
                for way in ways.iter().filter(|way| way.to == ENDS) {
                    let Some(end) = &ends[(way.from - route.first) as usize] else { continue };
                    after = Some(after.map_or_else(|| end.clone(), |before| self.join(&before, end)));
                }
                return Some(after);
            }
        }
        None
    }

    fn join(&self, one: &State, other: &State) -> State {
        if Rc::ptr_eq(one, other) || one == other {
            return one.clone();
        }
        let mut both = Vec::with_capacity(one.len().min(other.len()) + 1);
        for gone in one.chunk_by(|a, b| a.0 == b.0) {
            self.steps.tick();
            let variable = gone[0].0;
            let others = get(other, variable);
            if gone == others {
                both.extend_from_slice(gone);
            } else {
                meet(variable, gone, others, &mut both);
            }
        }
        Rc::new(both)
    }

    fn marks_in(&self, start: u32, end: u32) -> std::ops::Range<usize> {
        self.marks.partition_point(|mark| mark.at < start)..self.marks.partition_point(|mark| mark.at < end)
    }

    /// What an answer adds: the checks in the question now have it.
    fn answer(&self, before: &State, when: Option<(usize, bool)>) -> State {
        let mut state = before.clone();
        let Some((test, answer)) = when else { return state };
        let asked = self.paths.tests[test].start;
        for said in self.paths.follows(test, answer) {
            for number in self.marks_in(said.start, said.end) {
                self.steps.tick();
                let mark = &self.marks[number];
                if mark.is_key {
                    continue;
                }
                // "local ok = count < 10", then another count, and then "if ok".
                if self.paths.is_changed(mark.variable, said.end, asked) {
                    continue;
                }
                let number = number as u32;
                if mark.good != Some(!said.is) {
                    add(&mut state, mark.variable, Gone { mark: number, answer: Some(said.is), bits: mark.bits });
                } else {
                    remove(&mut state, mark.variable, number);
                }
            }
        }
        state
    }

    /// Goes through a part of a spot. With `states`, also through the functions that are written in it.
    fn go(
        &self,
        function: u32,
        state: &mut State,
        (first, last): (u32, u32),
        mut states: Option<&mut Vec<Option<State>>>,
    ) -> Option<()> {
        let (paths, mut at) = (self.paths, first);
        let mut mark = self.marks.partition_point(|mark| mark.at < first);
        let mut change = paths.changes.partition_point(|change| change.end < first);
        let mut inner = paths.functions.partition_point(|route| route.start < first).max(function as usize + 1);
        loop {
            // Whatever comes first in the text.
            let mut next: Option<(u32, Event)> = None;
            while paths
                .changes
                .get(change)
                .is_some_and(|one| one.end < at || one.function != function && one.end < last)
            {
                change += 1;
            }
            if let Some(one) = paths.changes.get(change).filter(|one| one.end < last && one.function == function) {
                next = Some((one.end, Event::Change(one)));
            }
            while self.marks.get(mark).is_some_and(|one| one.at < at) {
                mark += 1;
            }
            if let Some(one) = self.marks.get(mark).filter(|one| one.at < last) {
                if next.as_ref().is_none_or(|(place, _)| one.at < *place) {
                    next = Some((one.at, Event::Mark(mark as u32)));
                }
            }
            while paths.functions.get(inner).is_some_and(|route| route.start < at) {
                inner += 1;
            }
            if let Some(route) = paths.functions.get(inner).filter(|route| route.start < last) {
                if next.as_ref().is_none_or(|(place, _)| route.start <= *place) {
                    next = Some((route.start, Event::Function(inner as u32)));
                }
            }
            let Some((_, event)) = next else { return Some(()) };
            self.steps.tick();
            match event {
                Event::Mark(number) => {
                    mark += 1;
                    self.pass(state, number);
                }
                Event::Change(one) => {
                    change += 1;
                    self.change(state, one);
                }
                Event::Function(number) => {
                    let route = &paths.functions[number as usize];
                    at = route.end;
                    if let Some(states) = &mut states {
                        let after = self.function(number, self.inside(state, number), states)?;
                        if let (true, Some(after)) = (route.in_place, after) {
                            *state = after;
                        }
                    } else if route.in_place {
                        // What it hands on was worked out before, but isn't kept: the marks in it are enough here.
                        self.marks_in(route.start, route.end).for_each(|number| self.pass(state, number as u32));
                    }
                }
            }
        }
    }

    fn pass(&self, state: &mut State, number: u32) {
        let mark = &self.marks[number as usize];
        add(state, mark.variable, Gone { mark: number, answer: None, bits: mark.bits });
    }

    /// The new value has gone through what the values that it is made of went through.
    fn change(&self, state: &mut State, change: &Change) {
        if change.is_fixed {
            return set(state, change.variable, [FIXED]);
        }
        let sources = self.paths.sources_of(change);
        let mut gone: Vec<Gone> = Vec::new();
        let mut add = |one: Gone| {
            if !gone.contains(&one) {
                gone.push(one);
            }
        };
        sources.iter().flat_map(|source| get(state, *source)).for_each(|(_, one)| add(*one));
        // "count = count > 10 and 10 or count" and "local plot = plots:find(x)" have their check in the statement itself.
        for number in self.marks_in(change.start, change.end) {
            let mark = &self.marks[number];
            if mark.variable == change.variable || sources.contains(&mark.variable) {
                add(Gone { mark: number as u32, answer: None, bits: mark.bits });
            }
        }
        gone.sort_unstable();
        set(state, change.variable, gone);
    }

    /// What a function knows when it starts later on: only about variables that nobody changes after this place.
    fn inside(&self, state: &State, number: u32) -> State {
        let route = &self.paths.functions[number as usize];
        if route.in_place {
            return state.clone();
        }
        let stays = |(variable, _): &&(u32, Gone)| self.paths.lasts[*variable as usize] < route.start;
        if state.iter().all(|one| stays(&one)) {
            return state.clone();
        }
        Rc::new(state.iter().filter(stays).copied().collect())
    }

    fn bits(&self, states: &[Option<State>], name: Name, at: u32) -> Bits {
        let function = self.paths.function_at(at);
        let spot = self.paths.spot_at(at, function);
        // Nobody comes here, so nothing dangerous happens. Whatever was said about such code before stays.
        let known = spot.checked_sub(self.from).and_then(|at| states.get(at as usize));
        let Some(mut state) = known.cloned().flatten() else { return Bits::MAX };
        let first = self.paths.spots[spot as usize].at;
        self.go(function, &mut state, (first, at.max(first)), None);
        all_bits(get(&state, name.variable - 1))
    }
}
