//! What kinds of value a local variable can have at each place, and so which places a run can really come to.
//!
//! This goes along the paths ([`crate::paths`]) with what each condition tells ([`crate::told`]). It only says what is
//! certain: a variable that another function gives a value to can be anything, and so can what a call returns.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use crate::ast::*;
use crate::budget::{self, Steps};
use crate::paths::{Change, Code, Given, Paths};
use crate::told::{tells, Fact};

/// Each bit is a kind that a value can have. No bit at all means that no run comes here.
type Kinds = u16;

/// Nil, because nothing was given to the variable yet.
const UNSET: Kinds = 1;
const NIL: Kinds = 1 << 1;
const FALSE: Kinds = 1 << 2;
const TRUE: Kinds = 1 << 3;
const NUMBER: Kinds = 1 << 4;
const TEXT: Kinds = 1 << 5;
const TABLE: Kinds = 1 << 6;
const FUNCTION: Kinds = 1 << 7;
/// Something else, such as an object of Roblox.
const OTHER: Kinds = 1 << 8;
const ANY: Kinds = (1 << 9) - 1;
/// Both are nil for the script.
const NILS: Kinds = NIL | UNSET;
const NO: Kinds = NILS | FALSE;

fn is_nil(kinds: Kinds) -> bool {
    kinds != 0 && kinds & !NILS == 0
}

/// Whether all of these count as true, or none of them.
fn holds(kinds: Kinds) -> Option<bool> {
    match (kinds & NO != 0, kinds & !NO != 0) {
        (false, true) => Some(true),
        (true, false) => Some(false),
        _ => None,
    }
}

/// The variables that can't be anything, in the order of their numbers.
type State = Rc<Vec<(u32, Kinds)>>;

fn known(state: &State, variable: u32) -> Kinds {
    state.binary_search_by_key(&variable, |(id, _)| *id).map_or(ANY, |at| state[at].1)
}

fn set(state: &mut State, variable: u32, kinds: Kinds) {
    match (state.binary_search_by_key(&variable, |(id, _)| *id), kinds == ANY) {
        (Ok(at), true) => _ = Rc::make_mut(state).remove(at),
        (Ok(at), false) if state[at].1 != kinds => Rc::make_mut(state)[at].1 = kinds,
        (Err(at), false) => Rc::make_mut(state).insert(at, (variable, kinds)),
        _ => {}
    }
}

/// What is possible after either of two paths.
fn join(one: &State, other: &State) -> State {
    if Rc::ptr_eq(one, other) || one == other {
        return one.clone();
    }
    let mut both = Vec::with_capacity(one.len().min(other.len()));
    let met = one.iter().map(|(variable, kinds)| (*variable, kinds | known(other, *variable)));
    both.extend(met.filter(|(_, kinds)| *kinds != ANY));
    Rc::new(both)
}

/// With more spots times variables than this, nothing is said either: every spot has a list of the variables.
const MOST: usize = 4_000_000;

/// Nobody writes loops that need more rounds than this. If one does, nothing is said about its function.
const ROUNDS: usize = 20;

pub struct Flow {
    /// The paths that are left once the values of the variables are known.
    pub paths: Arc<Paths>,
    /// Whether a run could come to each spot if every condition had both answers.
    reached_by_form: Vec<bool>,
    /// For each place where a variable is read that can't be anything there.
    reads: HashMap<u32, Kinds>,
    /// The variables whose declaration writes down what they are, and which nobody changes.
    fixed: Vec<bool>,
}

impl Flow {
    pub fn new(ast: &Ast) -> Self {
        budget::between();
        let (paths, code) = Paths::with_code(ast);
        budget::between();
        let mut found = Found {
            reads: HashMap::new(),
            reached: vec![false; paths.spots.len()],
            open: vec![false; paths.ways.len()],
        };
        let walk = Walk::new(ast, &paths, code);
        budget::between();
        for (function, route) in (0..).zip(&paths.functions) {
            // A function in a place where no run comes is never made.
            let is_made = function == 0 || found.reached[paths.spot_at(route.start, route.parent) as usize];
            if is_made {
                walk.function(function, &mut found);
            }
        }
        budget::between();
        let Found { mut reads, reached, open } = found;
        // "if x == nil" asks whether there is a value, so it doesn't matter that there is none yet.
        for (at, kinds) in reads.iter_mut().filter(|(_, kinds)| **kinds == UNSET) {
            if paths.tests.iter().any(|test| test.start <= *at && *at < test.end) {
                *kinds = NIL;
            }
        }
        let reached_by_form = paths.reached.clone();
        let fixed = walk.fixed.iter().map(|kinds| *kinds != ANY).collect();
        Self { paths: Arc::new(Paths { reached, open, ..paths }), reached_by_form, reads, fixed }
    }

    /// Whether the variable that is read at this place is certainly nil.
    pub fn is_nil(&self, at: u32) -> bool {
        self.reads.get(&at).is_some_and(|kinds| *kinds != 0 && kinds & !NILS == 0)
    }

    /// Whether the variable that is read here is one that nobody gave a value to yet.
    pub fn is_unset(&self, at: u32) -> bool {
        self.reads.get(&at) == Some(&UNSET)
    }

    /// Whether the declaration of this variable says what it is, and nobody changes that.
    pub fn is_fixed(&self, variable: LocalId) -> bool {
        self.fixed[variable]
    }

    /// Whether the words around a place, such as a "return" above it, already keep every run away from it.
    pub fn is_cut_off(&self, at: u32) -> bool {
        !self.reached_by_form[self.paths.spot_at(at, self.paths.function_at(at)) as usize]
    }
}

/// What a walk through the functions writes down.
struct Found {
    reads: HashMap<u32, Kinds>,
    reached: Vec<bool>,
    open: Vec<bool>,
}

struct Walk<'t> {
    ast: &'t Ast,
    paths: &'t Paths,
    code: Code<'t>,
    /// Where each variable is read that nobody else changes, from top to bottom.
    reads: Vec<(u32, u32)>,
    /// What each variable always is, if its declaration writes that down and nobody changes it.
    fixed: Vec<Kinds>,
    /// How many variables each function declares.
    owned: Vec<u32>,
    steps: Steps,
}

impl<'t> Walk<'t> {
    fn new(ast: &'t Ast, paths: &'t Paths, code: Code<'t>) -> Self {
        let mut walk = Self {
            ast,
            paths,
            code,
            reads: Vec::new(),
            fixed: vec![ANY; ast.locals.len()],
            owned: vec![0; ast.parents.len()],
            steps: Steps::default(),
        };
        walk.look();
        walk
    }

    fn look(&mut self) {
        for (id, local) in self.ast.locals.iter().enumerate() {
            self.owned[local.home] += 1;
            if is_own(local) {
                let is_known = |place: &&Use| place.function == local.home || !local.assigned();
                let places = local.reads.iter().filter(|place| !place.in_type).filter(is_known);
                self.reads.extend(places.map(|place| (place.span.start, id as u32)));
            }
        }
        self.reads.sort_unstable();
        for (change, given) in self.paths.changes.iter().zip(&self.code.given) {
            let variable = change.variable as usize;
            if !self.ast.locals[variable].assigned() {
                self.fixed[variable] = match given {
                    Given::Value(value) => match &value.ungrouped().kind {
                        // What another variable was at that time isn't written down here.
                        ExprKind::Nil
                        | ExprKind::Bool(_)
                        | ExprKind::Number(_)
                        | ExprKind::Str(_)
                        | ExprKind::Table(_)
                        | ExprKind::Function(_) => self.kinds(value, &State::default()),
                        _ => ANY,
                    },
                    given => self.kinds_given(*given, &State::default()),
                };
            }
        }
    }

    fn function(&self, number: u32, found: &mut Found) {
        let route = &self.paths.functions[number as usize];
        // The loops that never end, by the spot after them.
        let mut endless = HashSet::new();
        let mut ends = self.ends_of(number, &endless);
        for _ in 0..ROUNDS {
            let Some(known) = &ends else { break };
            let end_at = |spot: u32| known[(spot - route.first) as usize].as_ref();
            let is_open = |way: usize| {
                let way = &self.paths.ways[way];
                end_at(way.from).is_some_and(|end| self.answer(end, way.when()).is_some())
            };
            let loops = self.paths.loops_of(number).filter(|one| {
                end_at(one.first).is_some() && end_at(one.last).is_none() && !self.paths.ways_out(one).any(is_open)
            });
            let more: Vec<u32> = loops.map(|one| one.last).collect();
            if more.is_empty() {
                break;
            }
            endless.extend(more);
            ends = self.ends_of(number, &endless);
        }
        if let Some(ends) = ends {
            return self.write_down(number, &ends, &endless, found);
        }
        // It takes too long, so only what is certain without the variables stays.
        let spots = route.first as usize..route.last as usize;
        found.reached[spots.clone()].copy_from_slice(&self.paths.reached[spots]);
        self.paths.numbered_ways(number).for_each(|(way, _)| found.open[way] = self.paths.open[way]);
    }

    /// For each spot of a function, what is known at its end, if a run comes to it.
    fn ends_of(&self, number: u32, endless: &HashSet<u32>) -> Option<Vec<Option<State>>> {
        let route = &self.paths.functions[number as usize];
        let mut ends: Vec<Option<State>> = vec![None; (route.last - route.first) as usize];
        if self.owned[route.id as usize] as usize * ends.len() > MOST {
            return None;
        }
        let has_loop = self.paths.ways_of(number).iter().any(|way| way.is_back());
        for _ in 0..ROUNDS {
            let mut is_done = true;
            let mut next = 0;
            for spot in route.first..route.last {
                let mut state = self.begin(number, spot, &mut next, &ends, endless);
                if let Some(state) = &mut state {
                    self.go(number, spot, state, &mut |_, _| {});
                }
                let end = &mut ends[(spot - route.first) as usize];
                is_done = is_done && *end == state;
                *end = state;
            }
            if is_done || !has_loop {
                return Some(ends);
            }
        }
        None
    }

    /// What is known where a spot begins, from all that leads to it. `next` is the first way that wasn't looked at yet.
    fn begin(
        &self,
        number: u32,
        spot: u32,
        next: &mut usize,
        ends: &[Option<State>],
        endless: &HashSet<u32>,
    ) -> Option<State> {
        let route = &self.paths.functions[number as usize];
        let mut state = (spot == route.first).then(State::default);
        while let Some(way) = self.paths.ways_of(number).get(*next).filter(|way| way.to == spot) {
            *next += 1;
            if way.is_past() && !endless.contains(&spot) {
                continue;
            }
            let end = ends[(way.from - route.first) as usize].as_ref();
            let after = end.and_then(|end| self.answer(end, way.when()));
            state = match (state, after) {
                (Some(before), Some(after)) => Some(join(&before, &after)),
                (state, after) => state.or(after),
            };
        }
        state
    }

    /// Once nothing changes any more, notes what is certain.
    fn write_down(&self, number: u32, ends: &[Option<State>], endless: &HashSet<u32>, found: &mut Found) {
        let route = &self.paths.functions[number as usize];
        for (spot, end) in (route.first..).zip(ends) {
            found.reached[spot as usize] = end.is_some();
        }
        for (number, way) in self.paths.numbered_ways(number) {
            let end = ends[(way.from - route.first) as usize].as_ref();
            let is_open = end.is_some_and(|end| self.answer(end, way.when()).is_some());
            found.open[number] = is_open && (!way.is_past() || endless.contains(&way.to));
        }
        let mut next = 0;
        for spot in route.first..route.last {
            if let Some(mut state) = self.begin(number, spot, &mut next, ends, endless) {
                self.go(number, spot, &mut state, &mut |at, kinds| _ = found.reads.insert(at, kinds));
            }
        }
    }

    fn get(&self, state: &State, variable: u32) -> Kinds {
        known(state, variable) & self.fixed[variable as usize]
    }

    /// What is known after an answer, or nothing if there can't be that answer.
    fn answer(&self, before: &State, when: Option<(usize, bool)>) -> Option<State> {
        let mut state = before.clone();
        let Some((test, answer)) = when else { return Some(state) };
        let asked = self.paths.tests[test].start;
        let mut is_possible = true;
        for number in self.paths.said_after(test, answer) {
            let (said, cond) = (&self.paths.said[number], self.code.said[number]);
            if said.start == asked && holds(self.kinds(cond, before)) == Some(!said.is) {
                return None;
            }
            tells(cond, said.is, &mut |subject, fact| {
                self.steps.tick();
                let ExprKind::Local(id) = subject.kind else { return };
                if !is_own(&self.ast.locals[id])
                    || said.start != asked && self.paths.is_changed(id as u32, said.end, asked)
                {
                    return;
                }
                let kinds = self.get(&state, id as u32) & self.left_by(fact, &state);
                is_possible = is_possible && kinds != 0;
                set(&mut state, id as u32, kinds);
            });
        }
        // "if local x = f() then": the new variable has the value that was asked about.
        if let Some(id) = self.code.lets[test] {
            let kinds = self.get(&state, id as u32) & if answer { !NO } else { NO };
            is_possible = is_possible && kinds != 0;
            set(&mut state, id as u32, kinds);
        }
        is_possible.then_some(state)
    }

    /// The kinds for which this can be so.
    fn left_by(&self, fact: Fact, state: &State) -> Kinds {
        match fact {
            Fact::True(yes) => {
                if yes {
                    !NO
                } else {
                    NO
                }
            }
            Fact::There(yes) => {
                if yes {
                    !NILS
                } else {
                    NILS
                }
            }
            Fact::Type(name, yes) => {
                let (kinds, is_all) = match name {
                    "nil" => (NILS, true),
                    "boolean" => (TRUE | FALSE, true),
                    "number" => (NUMBER, true),
                    "string" => (TEXT, true),
                    "table" => (TABLE, true),
                    "function" => (FUNCTION, true),
                    _ => (OTHER, false),
                };
                match (yes, is_all) {
                    (true, _) => kinds,
                    (false, true) => !kinds,
                    (false, false) => ANY,
                }
            }
            Fact::Equal(other, yes) => {
                let kinds = self.kinds(other, state);
                let is_one = [NILS, TRUE, FALSE].iter().any(|one| kinds != 0 && kinds & !one == 0);
                let kinds = if kinds & NILS != 0 { kinds | NILS } else { kinds };
                match (yes, is_one) {
                    (true, _) => kinds,
                    (false, true) => !kinds,
                    (false, false) => ANY,
                }
            }
            // Comparing the size of these stops with an error.
            Fact::Below { .. } | Fact::Above { .. } => !(NO | TRUE | FUNCTION),
            Fact::Member(_, yes) => {
                if yes {
                    !NILS
                } else {
                    ANY
                }
            }
        }
    }

    /// Goes through a spot, and tells which kinds each variable that is read there can be.
    fn go(&self, function: u32, spot: u32, state: &mut State, tell: &mut dyn FnMut(u32, Kinds)) {
        let (first, last) = (self.paths.spots[spot as usize].at, self.paths.end_of(spot, function));
        let is_last = spot + 1 == self.paths.functions[function as usize].last;
        let is_here = |at: u32| self.paths.function_at(at) == function;
        let changes = &self.paths.changes;
        let mut change = changes.partition_point(|change| change.end < first);
        let mut read = self.reads.partition_point(|(at, _)| *at < first);
        loop {
            while changes.get(change).is_some_and(|one| one.function != function && one.end < last) {
                change += 1;
            }
            let next = changes.get(change).filter(|one| one.end < last || is_last && one.end == last);
            let until = next.map_or(last, |one| one.end);
            while let Some((at, variable)) = self.reads.get(read).filter(|(at, _)| *at < until) {
                self.steps.tick();
                read += 1;
                let kinds = self.get(state, *variable);
                if kinds != ANY && is_here(*at) {
                    tell(*at, kinds);
                }
            }
            let Some(one) = next else { return };
            // All values of "a, b = b, a" are worked out before the first variable changes.
            let same = |other: &&Change| other.end == one.end && other.start == one.start;
            let together = changes[change..].iter().take_while(same).count();
            let kinds_of = |number: usize| {
                let is_known = is_own(&self.ast.locals[changes[number].variable as usize]);
                if is_known {
                    self.kinds_given(self.code.given[number], state)
                } else {
                    ANY
                }
            };
            let all: Vec<Kinds> = (change..change + together).map(kinds_of).collect();
            for (one, kinds) in changes[change..].iter().zip(all) {
                self.steps.tick();
                set(state, one.variable, kinds);
            }
            change += together;
        }
    }

    fn kinds_given(&self, given: Given, state: &State) -> Kinds {
        match given {
            Given::Value(value) => self.kinds(value, state),
            Given::Nothing => UNSET,
            Given::Missing => NIL,
            Given::Function => FUNCTION,
            Given::Number => NUMBER,
            Given::Unknown => ANY,
        }
    }

    /// The kinds that the value of an expression can have.
    fn kinds(&self, expr: &Expr, state: &State) -> Kinds {
        match &expr.kind {
            ExprKind::Nil => NIL,
            ExprKind::Bool(false) => FALSE,
            ExprKind::Bool(true) => TRUE,
            ExprKind::Number(_) => NUMBER,
            ExprKind::Str(_) | ExprKind::Interp(..) => TEXT,
            ExprKind::Table(_) => TABLE,
            ExprKind::Function(_) => FUNCTION,
            ExprKind::Group(inner) | ExprKind::Let(_, inner) => self.kinds(inner, state),
            ExprKind::Local(id) if is_own(&self.ast.locals[*id]) => match self.get(state, *id as u32) {
                // From here on, somebody gave it.
                kinds if kinds & UNSET != 0 && kinds != ANY => kinds & !UNSET | NIL,
                kinds => kinds,
            },
            ExprKind::Unary(UnOp::Not, inner) => match holds(self.kinds(inner, state)) {
                Some(true) => FALSE,
                Some(false) => TRUE,
                None => TRUE | FALSE,
            },
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                let (one, other) = (self.kinds(a, state), self.kinds(b, state));
                let (stays, goes_on) = if *op == BinOp::And { (one & NO, one & !NO) } else { (one & !NO, one & NO) };
                stays | if goes_on == 0 { 0 } else { other }
            }
            ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) => {
                let (one, other) = (self.kinds(a, state), self.kinds(b, state));
                let same = |kinds: Kinds| if kinds & NILS != 0 { kinds | NILS } else { kinds };
                let is_equal = if same(one) & same(other) == 0 && one != 0 && other != 0 {
                    Some(false)
                } else if is_nil(one) && is_nil(other) || one == other && matches!(one, TRUE | FALSE) {
                    Some(true)
                } else {
                    None
                };
                match is_equal.map(|is| is == (*op == BinOp::Eq)) {
                    Some(true) => TRUE,
                    Some(false) => FALSE,
                    None => TRUE | FALSE,
                }
            }
            ExprKind::IfElse(parts) => {
                let [cond, yes, no] = &**parts;
                match holds(self.kinds(cond, state)) {
                    Some(true) => self.kinds(yes, state),
                    Some(false) => self.kinds(no, state),
                    None => self.kinds(yes, state) | self.kinds(no, state),
                }
            }
            _ => ANY,
        }
    }
}

/// Only the function that declares it gives it values, so nobody can do that in the meantime.
fn is_own(local: &Local) -> bool {
    local.writes.iter().all(|place| place.function == local.home)
}
