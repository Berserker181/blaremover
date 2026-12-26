//! What a local variable can be at each place, and so which places a run can really come to.
//!
//! This goes along the paths ([`crate::paths`]) with what each condition tells ([`crate::told`]), and what the script
//! does with its tables ([`crate::acts`]). Nothing runs: a [`Value`] is everything that something can be, and a variable
//! that somebody else can change is anything.
//!
//! The functions of a script take turns until nothing changes any more: what one returns, others work with. Whatever
//! takes too many rounds is anything from then on, so this always comes to an end.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use crate::acts::{Act, Acts};
use crate::ast::*;
use crate::budget::{self, Steps};
use crate::calc::Calc;
use crate::diag::Span;
use crate::paths::{Change, Code, Given, Paths};
use crate::possible::*;
use crate::told::{tells, Fact};

/// What is known at one place.
#[derive(Clone, Debug, Default, PartialEq)]
struct Known {
    /// The variables that can't be anything, in the order of their numbers.
    variables: Vec<(u32, Value)>,
    /// The last table that was made at each place, if everybody who has it is known. Every other table that comes from
    /// the same place is [`What::Open`].
    tables: Vec<(u32, Rc<Shape>)>,
}

type State = Rc<Known>;

impl Known {
    fn get(&self, variable: u32) -> Option<&Value> {
        self.variables.binary_search_by_key(&variable, |(id, _)| *id).ok().map(|at| &self.variables[at].1)
    }
    fn table(&self, site: u32) -> Option<&Rc<Shape>> {
        self.tables.binary_search_by_key(&site, |(id, _)| *id).ok().map(|at| &self.tables[at].1)
    }
    fn put(&mut self, site: u32, shape: Rc<Shape>) {
        match self.tables.binary_search_by_key(&site, |(id, _)| *id) {
            Ok(at) => self.tables[at].1 = shape,
            Err(at) => self.tables.insert(at, (site, shape)),
        }
    }
    /// From here on, nobody knows what is in this table, nor in those that it leads to.
    fn leak(&mut self, site: u32) {
        let mut sites = vec![site];
        while let Some(site) = sites.pop() {
            let Ok(at) = self.tables.binary_search_by_key(&site, |(id, _)| *id) else { continue };
            let (_, shape) = self.tables.remove(at);
            sites.extend(shape.fields.iter().map(|(_, value)| value).chain([&shape.rest]).filter_map(Value::site));
            self.each(&mut |value| {
                if value.site() == Some(site) {
                    value.what = What::Open;
                }
            });
        }
    }
    fn leads_to(&self, site: u32) -> bool {
        let is_it = |value: &Value| value.site() == Some(site);
        self.variables.iter().any(|(_, value)| is_it(value)) || self.is_in_table(site)
    }
    fn is_in_table(&self, site: u32) -> bool {
        let is_it = |value: &Value| value.site() == Some(site);
        let has_it = |shape: &Shape| shape.fields.iter().any(|(_, value)| is_it(value)) || is_it(&shape.rest);
        self.tables.iter().any(|(_, shape)| has_it(shape))
    }
    fn each(&mut self, change: &mut dyn FnMut(&mut Value)) {
        self.variables.iter_mut().for_each(|(_, value)| change(value));
        for (_, shape) in &mut self.tables {
            let has_site = shape.fields.iter().any(|(_, value)| value.site().is_some()) || shape.rest.site().is_some();
            if has_site {
                let shape = Rc::make_mut(shape);
                shape.fields.iter_mut().for_each(|(_, value)| change(value));
                change(&mut shape.rest);
            }
        }
    }
}

fn set(state: &mut State, variable: u32, value: Value) {
    match (state.variables.binary_search_by_key(&variable, |(id, _)| *id), value.is_any()) {
        (Ok(at), true) => _ = Rc::make_mut(state).variables.remove(at),
        (Ok(at), false) if state.variables[at].1 != value => Rc::make_mut(state).variables[at].1 = value,
        (Err(at), false) => Rc::make_mut(state).variables.insert(at, (variable, value)),
        _ => {}
    }
}

fn leak(state: &mut State, sites: &mut Vec<u32>) {
    for site in sites.drain(..) {
        if state.table(site).is_some() {
            Rc::make_mut(state).leak(site);
        }
    }
}

/// What is possible after either of two paths. In a loop that doesn't come to an end by itself, it gets `wide`.
fn join(one: &State, other: &State, wide: bool) -> State {
    if Rc::ptr_eq(one, other) || one == other {
        return one.clone();
    }
    let mut lost = Vec::new();
    let mut both = Known::default();
    both.variables.reserve(one.variables.len().min(other.variables.len()));
    let mut others = other.variables.iter().peekable();
    let forgotten = |value: &Value, lost: &mut Vec<u32>| lost.extend(value.site());
    for (id, value) in &one.variables {
        while let Some((_, value)) = others.next_if(|(other, _)| other < id) {
            forgotten(value, &mut lost);
        }
        let Some((_, next)) = others.next_if(|(other, _)| other == id) else {
            forgotten(value, &mut lost);
            continue;
        };
        let value = if wide { value.widen(next, &mut lost) } else { value.join(next, &mut lost) };
        if !value.is_any() {
            both.variables.push((*id, value));
        }
    }
    others.for_each(|(_, value)| forgotten(value, &mut lost));
    // Where a table wasn't made yet, nothing leads to it.
    for (site, shape) in &one.tables {
        let shape = match other.table(*site) {
            Some(next) if Rc::ptr_eq(shape, next) => shape.clone(),
            Some(next) if wide => shape.widen(next, &mut lost).into(),
            Some(next) => shape.join(next, &mut lost).into(),
            None => shape.clone(),
        };
        both.tables.push((*site, shape));
    }
    for (site, shape) in other.tables.iter().filter(|(site, _)| one.table(*site).is_none()) {
        both.put(*site, shape.clone());
    }
    let mut both = Rc::new(both);
    leak(&mut both, &mut lost);
    both
}

/// With more spots times variables than this, nothing is said either: every spot has a list of the variables.
const MOST: usize = 4_000_000;

/// Nobody writes loops that need more rounds than this. If one does, nothing is said about its function.
const ROUNDS: usize = 20;
/// After this many rounds of a loop, what still grows gets no limit.
const PATIENCE: usize = 3;
/// How often what a function gets or returns can change before it is anything. The limits go before that.
const CHANGES: u8 = 8;
/// How often the functions of a script may be looked at, for each one of them. After that, every function gets and
/// returns anything.
const TURNS: usize = 8;
/// How many results of a function are kept apart.
const RESULTS: usize = 4;

/// The number of a table that comes out of a call, which stands where a table could begin as well.
const CALLED: u32 = 1 << 31;

pub struct Flow {
    /// The paths that are left once the values of the variables are known.
    pub paths: Arc<Paths>,
    /// Whether a run could come to each spot if every condition had both answers.
    reached_by_form: Vec<bool>,
    /// For each place where a variable is read that can't be anything there.
    reads: HashMap<u32, Value>,
    /// The same for fields, by where they end.
    fields: HashMap<u32, Value>,
    /// The variables whose declaration writes down what they are, and which nobody changes.
    fixed: Vec<bool>,
}

impl Flow {
    pub fn new(ast: &Ast) -> Self {
        Self::with(ast, Calc::default())
    }

    /// The same, but calculating is up to somebody else.
    pub fn with(ast: &Ast, calc: Calc) -> Self {
        budget::between();
        let (paths, code) = Paths::with_code(ast);
        budget::between();
        let walk = Walk::new(ast, &paths, code, calc);
        budget::between();
        let done = walk.all();
        budget::between();
        let mut reached = vec![false; paths.spots.len()];
        let mut open = vec![false; paths.ways.len()];
        let (mut reads, mut fields) = (HashMap::new(), HashMap::new());
        for (function, found) in (0..).zip(done) {
            let Some(found) = found else { continue };
            let first = paths.functions[function as usize].first as usize;
            reached[first..first + found.reached.len()].copy_from_slice(&found.reached);
            for ((way, _), is_open) in paths.numbered_ways(function).zip(found.open) {
                open[way] = is_open;
            }
            reads.extend(found.reads);
            fields.extend(found.fields);
        }
        // "if x == nil" asks whether there is a value, so it doesn't matter that there is none yet.
        for (at, value) in reads.iter_mut().filter(|(_, value)| value.kinds == UNSET) {
            if paths.tests.iter().any(|test| test.start <= *at && *at < test.end) {
                value.kinds = NIL;
            }
        }
        let reached_by_form = paths.reached.clone();
        let fixed = walk.written;
        Self { paths: Arc::new(Paths { reached, open, ..paths }), reached_by_form, reads, fields, fixed }
    }

    /// The same with everything that is only needed to explain a value. Nobody needs that for most scripts.
    pub(crate) fn details(ast: &Ast) -> Details<'_> {
        let (paths, code) = Paths::with_code(ast);
        let mut walk = Walk::new(ast, &paths, code, Calc::default());
        walk.is_detailed = true;
        let changes = walk.all().into_iter().flatten().flat_map(|found| found.changes).collect();
        let Walk { code: Code { given, said, returns, .. }, acts, .. } = walk;
        Details { changes, given, said, returns, callee: acts.callee, direct: acts.direct }
    }

    /// What the variable that is read at this place can be, if it can't be anything.
    pub fn known_at(&self, at: u32) -> Option<&Value> {
        self.reads.get(&at)
    }

    /// Whether the variable that is read at this place is certainly nil.
    pub fn is_nil(&self, at: u32) -> bool {
        self.reads.get(&at).is_some_and(|value| value.is(NILS))
    }

    /// Whether the variable that is read here is one that nobody gave a value to yet.
    pub fn is_unset(&self, at: u32) -> bool {
        self.reads.get(&at).is_some_and(|value| value.kinds == UNSET)
    }

    /// What a variable or a field can be where it is read, if it can't be anything.
    pub fn value(&self, expr: &Expr) -> Option<&Value> {
        match &expr.kind {
            ExprKind::Local(_) => self.reads.get(&expr.span.start),
            ExprKind::Field(..) | ExprKind::Index(..) => self.fields.get(&expr.span.end),
            ExprKind::Group(inner) => self.value(inner),
            _ => None,
        }
    }

    /// Whether something is known about a variable or a field that is read here.
    pub fn has_value(&self, span: Span) -> bool {
        self.reads.contains_key(&span.start) || self.fields.contains_key(&span.end)
    }

    /// The same in words.
    pub fn describe(&self, expr: &Expr) -> String {
        self.value(expr).unwrap_or(&Value::ALL).describe()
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

/// What explains the values.
pub(crate) struct Details<'t> {
    /// What a variable is after each of [`Paths::changes`], if it can't be anything.
    pub changes: HashMap<u32, Value>,
    pub given: Vec<Given<'t>>,
    pub said: Vec<&'t Expr>,
    pub returns: Vec<(u32, &'t [Expr])>,
    pub callee: Vec<Option<FunctionId>>,
    pub direct: Vec<bool>,
}

/// What a walk through one function writes down.
#[derive(Default)]
struct Found {
    reads: Vec<(u32, Value)>,
    fields: Vec<(u32, Value)>,
    changes: Vec<(u32, Value)>,
    reached: Vec<bool>,
    open: Vec<bool>,
    /// What it gives to functions of which all calls are known.
    calls: Vec<(FunctionId, Vec<Value>)>,
    returns: Option<Returns>,
}

/// What a function returns: the first results, and all the others.
#[derive(Clone, PartialEq, Debug)]
struct Returns {
    first: [Value; RESULTS],
    rest: Value,
}

impl Returns {
    fn all(value: Value) -> Self {
        Self { first: std::array::from_fn(|_| value.clone()), rest: value }
    }
    fn get(&self, number: usize) -> &Value {
        self.first.get(number).unwrap_or(&self.rest)
    }
    fn with(&self, other: &Self, wide: bool) -> Self {
        let both = |a: &Value, b: &Value| both(a, b, wide);
        Self {
            first: std::array::from_fn(|at| both(&self.first[at], &other.first[at])),
            rest: both(&self.rest, &other.rest),
        }
    }
    fn is_none(&self) -> bool {
        self.first[0].is_none()
    }
}

fn both(a: &Value, b: &Value, wide: bool) -> Value {
    let mut lost = Vec::new();
    match a.kinds {
        0 => b.clone(),
        _ if wide => a.widen(b, &mut lost),
        _ => a.join(b, &mut lost),
    }
}

/// A value in another function, which doesn't know the tables of this one.
fn outside(mut value: Value) -> Value {
    if value.can(TABLE) && matches!(value.what, What::Site(_) | What::Fresh(_) | What::Fixed(_)) {
        value.what = What::Open;
    }
    value
}

/// What is known about a function from the others.
struct Turn {
    /// What it gets, once somebody calls it.
    args: Option<Vec<Value>>,
    returns: Returns,
    /// How often these two changed.
    changed: (u8, u8),
    /// Who works with what it returns.
    asked_by: BTreeSet<u32>,
}

struct Walk<'t, 'p> {
    ast: &'t Ast,
    paths: &'p Paths,
    code: Code<'t>,
    acts: Acts<'t>,
    calc: Calc,
    /// Where each variable is read of which something can be known, from top to bottom.
    reads: Vec<(u32, u32)>,
    /// What each variable can be at any time, from all that it ever gets.
    fixed: Vec<Value>,
    /// Whether its declaration writes down what it is, and nobody changes it.
    written: Vec<bool>,
    /// How many variables each function declares.
    owned: Vec<u32>,
    /// By the number in the tree.
    turns: RefCell<Vec<Turn>>,
    /// The functions whose results the current walk needed.
    asked: RefCell<Vec<FunctionId>>,
    steps: Steps,
    is_detailed: bool,
}

impl<'t, 'p> Walk<'t, 'p> {
    fn new(ast: &'t Ast, paths: &'p Paths, code: Code<'t>, calc: Calc) -> Self {
        let values = paths.changes.iter().zip(&code.given).filter_map(|(change, given)| match given {
            Given::Value(value) => Some((change.variable as usize, *value)),
            _ => None,
        });
        let acts = Acts::new(ast, &values.collect::<Vec<_>>());
        let turn =
            |_| Turn { args: None, returns: Returns::all(Value::NONE), changed: (0, 0), asked_by: BTreeSet::new() };
        let mut walk = Self {
            ast,
            paths,
            code,
            acts,
            calc,
            reads: Vec::new(),
            fixed: vec![Value::ALL; ast.locals.len()],
            written: vec![false; ast.locals.len()],
            owned: vec![0; ast.parents.len()],
            turns: RefCell::new((0..ast.parents.len()).map(turn).collect()),
            asked: RefCell::default(),
            steps: Steps::default(),
            is_detailed: false,
        };
        walk.look();
        walk
    }

    fn look(&mut self) {
        // What a function returns isn't known yet, so here it is anything.
        let before = self.turns.replace(Vec::new());
        let nothing = State::default();
        let mut gathered: HashMap<u32, Value> = HashMap::new();
        for (change, given) in self.paths.changes.iter().zip(&self.code.given) {
            let variable = change.variable as usize;
            let local = &self.ast.locals[variable];
            if local.assigned() {
                let value = match gathered.get(&change.variable) {
                    Some(before) if before.is_any() => continue,
                    Some(before) => both(before, &self.given(*given, change, &nothing, &mut Vec::new()), false),
                    None => self.given(*given, change, &nothing, &mut Vec::new()),
                };
                gathered.insert(change.variable, outside(value));
                continue;
            }
            let written = match given {
                Given::Value(value) => Some(value.ungrouped()),
                Given::Nothing | Given::Missing | Given::Function(_) => None,
                _ => {
                    self.fixed[variable] = outside(self.given(*given, change, &nothing, &mut Vec::new()));
                    continue;
                }
            };
            self.written[variable] = written.is_none_or(|value| {
                matches!(
                    value.kind,
                    ExprKind::Nil
                        | ExprKind::Bool(_)
                        | ExprKind::Number(_)
                        | ExprKind::Str(_)
                        | ExprKind::Table(_)
                        | ExprKind::Function(_)
                )
            });
            let shape = written.filter(|value| local.captured && matches!(value.kind, ExprKind::Table(_)));
            let shape = shape.and_then(|table| {
                self.acts.fixed(variable, table, &|value| outside(self.value(value, &nothing, &mut Vec::new())))
            });
            self.fixed[variable] = match shape {
                Some(shape) => Value::new(What::Fixed(shape.into())),
                None => outside(self.given(*given, change, &nothing, &mut Vec::new())),
            };
        }
        for (variable, value) in gathered {
            // A parameter also has what it got in the call.
            if self.ast.locals[variable as usize].kind != LocalKind::Parameter {
                self.fixed[variable as usize] = value;
            }
        }
        self.turns.replace(before);
        for (id, local) in self.ast.locals.iter().enumerate() {
            self.owned[local.home] += 1;
            let is_own = is_own(local);
            let is_known = |place: &&Use| is_own && place.function == local.home || !self.fixed[id].is_any();
            let places = local.reads.iter().filter(|place| !place.in_type).filter(is_known);
            self.reads.extend(places.map(|place| (place.span.start, id as u32)));
        }
        self.reads.sort_unstable();
    }

    /// Goes through the functions until nobody learns anything new.
    fn all(&self) -> Vec<Option<Found>> {
        let count = self.paths.functions.len();
        let mut numbers = vec![u32::MAX; self.ast.parents.len()];
        for (number, route) in (0..).zip(&self.paths.functions) {
            numbers[route.id as usize] = number;
        }
        let mut done: Vec<Option<Found>> = (0..count).map(|_| None).collect();
        let mut next = BTreeSet::from([0]);
        let mut left = count * TURNS + 100;
        let mut is_made = vec![false; count];
        is_made[0] = true;
        loop {
            let Some(number) = next.pop_first() else {
                if !self.settle(&is_made, &done, &mut next) {
                    return done;
                }
                continue;
            };
            left -= 1;
            if left == 0 {
                return self.give_up();
            }
            let found = self.function(number);
            for (function, args) in &found.calls {
                let route = numbers[*function];
                if route != u32::MAX && self.gets(*function, args) {
                    next.insert(route);
                }
            }
            for (inner, route) in (0..).zip(&self.paths.functions).skip(number as usize + 1) {
                if route.start >= self.paths.functions[number as usize].end {
                    break;
                }
                let spot = self.paths.spot_at(route.start, number) - self.paths.functions[number as usize].first;
                if route.parent == number && !is_made[inner as usize] && found.reached[spot as usize] {
                    is_made[inner as usize] = true;
                    // The others wait until somebody calls them.
                    if !self.acts.direct[route.id as usize] {
                        next.insert(inner);
                    }
                }
            }
            let id = self.paths.functions[number as usize].id as usize;
            for function in self.asked.take() {
                self.turns.borrow_mut()[function].asked_by.insert(number);
            }
            if let Some(returns) = &found.returns {
                if self.returns(id, returns) {
                    next.extend(&self.turns.borrow()[id].asked_by);
                }
            }
            done[number as usize] = Some(found);
        }
    }

    /// When nobody has anything to do any more: functions that nobody calls can get anything, and those that never
    /// return may do it after all. Tells whether there is something to do again.
    fn settle(&self, is_made: &[bool], done: &[Option<Found>], next: &mut BTreeSet<u32>) -> bool {
        let mut turns = self.turns.borrow_mut();
        for (number, route) in (0..).zip(&self.paths.functions) {
            let turn = &mut turns[route.id as usize];
            if is_made[number as usize] && done[number as usize].is_none() {
                turn.args = None;
                next.insert(number);
            } else if turn.returns.is_none() && !turn.asked_by.is_empty() {
                turn.returns = Returns::all(Value::ALL);
                next.extend(&turn.asked_by);
            }
        }
        !next.is_empty()
    }

    /// Nothing is known about any function from the others.
    fn give_up(&self) -> Vec<Option<Found>> {
        for turn in self.turns.borrow_mut().iter_mut() {
            turn.args = None;
            turn.returns = Returns::all(Value::ALL);
        }
        let mut done: Vec<Option<Found>> = Vec::with_capacity(self.paths.functions.len());
        for (number, route) in (0..).zip(&self.paths.functions) {
            // A function in a place where no run comes is never made.
            let around = &self.paths.functions[route.parent as usize];
            let spot = (self.paths.spot_at(route.start, route.parent) - around.first) as usize;
            let is_made = number == 0 || done[route.parent as usize].as_ref().is_some_and(|found| found.reached[spot]);
            done.push(is_made.then(|| self.function(number)));
        }
        done
    }

    /// Somebody calls a function with this. Tells whether that is new.
    fn gets(&self, function: FunctionId, args: &[Value]) -> bool {
        let turn = &mut self.turns.borrow_mut()[function];
        let next = match &turn.args {
            None => args.to_vec(),
            Some(_) if turn.changed.0 > CHANGES => vec![Value::ALL; args.len()],
            Some(before) => {
                let wide = turn.changed.0 as usize >= PATIENCE;
                before.iter().zip(args).map(|(a, b)| both(a, b, wide)).collect()
            }
        };
        if turn.args.as_ref() == Some(&next) {
            return false;
        }
        turn.changed.0 = turn.changed.0.saturating_add(1);
        turn.args = Some(next);
        true
    }

    fn returns(&self, function: FunctionId, found: &Returns) -> bool {
        let turn = &mut self.turns.borrow_mut()[function];
        let next = if turn.changed.1 > CHANGES {
            Returns::all(Value::ALL)
        } else {
            turn.returns.with(found, turn.changed.1 as usize >= PATIENCE)
        };
        if turn.returns == next {
            return false;
        }
        turn.changed.1 = turn.changed.1.saturating_add(1);
        turn.returns = next;
        true
    }

    fn function(&self, number: u32) -> Found {
        self.asked.borrow_mut().clear();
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
            return self.write_down(number, &ends, &endless);
        }
        // It takes too long, so only what is certain without the variables stays.
        let spots = route.first as usize..route.last as usize;
        let calls = self.acts.of[route.id as usize].iter().filter_map(|(_, act)| match act {
            Act::Call(call) => self.callee(call),
            _ => None,
        });
        Found {
            reached: self.paths.reached[spots].to_vec(),
            open: self.paths.numbered_ways(number).map(|(way, _)| self.paths.open[way]).collect(),
            calls: calls.map(|id| (id, vec![Value::ALL; self.acts.params[id].len()])).collect(),
            returns: Some(Returns::all(Value::ALL)),
            ..Found::default()
        }
    }

    /// The function that is called, if all calls of it are known.
    fn callee(&self, call: &Call) -> Option<FunctionId> {
        match call.func.kind {
            ExprKind::Local(id) if call.method.is_none() => self.acts.callee[id],
            _ => None,
        }
    }

    /// For each spot of a function, what is known at its end, if a run comes to it.
    fn ends_of(&self, number: u32, endless: &HashSet<u32>) -> Option<Vec<Option<State>>> {
        let route = &self.paths.functions[number as usize];
        let mut ends: Vec<Option<State>> = vec![None; (route.last - route.first) as usize];
        if self.owned[route.id as usize] as usize * ends.len() > MOST {
            return None;
        }
        let mut heads: HashMap<u32, State> = HashMap::new();
        for way in self.paths.ways_of(number).iter().filter(|way| way.is_back()) {
            heads.insert(way.to, State::default());
        }
        for round in 0..ROUNDS {
            let mut is_done = true;
            let mut next = 0;
            for spot in route.first..route.last {
                let mut state = self.begin(number, spot, &mut next, &ends, endless);
                if let (Some(state), Some(before)) = (&mut state, heads.get_mut(&spot)) {
                    if round > PATIENCE {
                        *state = join(before, state, true);
                    }
                    *before = state.clone();
                }
                if let Some(state) = &mut state {
                    self.go(number, spot, state, &mut None);
                }
                let end = &mut ends[(spot - route.first) as usize];
                is_done = is_done && *end == state;
                *end = state;
            }
            if heads.is_empty() || is_done && round <= PATIENCE {
                return Some(ends);
            }
            if is_done {
                // The limits may have gone too far. Whatever follows from something that is certain is certain too, so
                // one more round brings back those that the loop has itself.
                let mut next = 0;
                for spot in route.first..route.last {
                    let mut state = self.begin(number, spot, &mut next, &ends, endless);
                    if let Some(state) = &mut state {
                        self.go(number, spot, state, &mut None);
                    }
                    ends[(spot - route.first) as usize] = state;
                }
                return Some(ends);
            }
        }
        None
    }

    /// What a function knows when it begins.
    fn start(&self, number: u32) -> State {
        let id = self.paths.functions[number as usize].id as usize;
        let mut state = State::default();
        if let Some(args) = self.turns.borrow().get(id).and_then(|turn| turn.args.as_ref()) {
            for (id, value) in self.acts.params[id].iter().zip(args) {
                if is_own(&self.ast.locals[*id]) {
                    set(&mut state, *id as u32, value.clone());
                }
            }
        }
        state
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
        let mut state = (spot == route.first).then(|| self.start(number));
        while let Some(way) = self.paths.ways_of(number).get(*next).filter(|way| way.to == spot) {
            *next += 1;
            if way.is_past() && !endless.contains(&spot) {
                continue;
            }
            let end = ends[(way.from - route.first) as usize].as_ref();
            let after = end.and_then(|end| self.answer(end, way.when()));
            state = match (state, after) {
                (Some(before), Some(after)) => Some(join(&before, &after, false)),
                (state, after) => state.or(after),
            };
        }
        state
    }

    /// Once nothing changes any more, notes what is certain.
    fn write_down(&self, number: u32, ends: &[Option<State>], endless: &HashSet<u32>) -> Found {
        let route = &self.paths.functions[number as usize];
        let mut found = Found { reached: ends.iter().map(Option::is_some).collect(), ..Found::default() };
        let mut returns = Returns::all(Value::NONE);
        for way in self.paths.ways_of(number) {
            let end = ends[(way.from - route.first) as usize].as_ref();
            let is_open = end.is_some_and(|end| self.answer(end, way.when()).is_some());
            found.open.push(is_open && (!way.is_past() || endless.contains(&way.to)));
        }
        let first = self.code.returns.partition_point(|(spot, _)| *spot < route.first);
        for (spot, values) in self.code.returns[first..].iter().take_while(|(spot, _)| *spot < route.last) {
            if let Some(state) = &ends[(*spot - route.first) as usize] {
                returns = returns.with(&self.returned(values, state), false);
            }
        }
        if ends.last().is_some_and(Option::is_some) {
            returns = returns.with(&Returns::all(Value::kinds(NIL)), false);
        }
        found.returns = Some(returns);
        let mut next = 0;
        for spot in route.first..route.last {
            if let Some(mut state) = self.begin(number, spot, &mut next, ends, endless) {
                self.go(number, spot, &mut state, &mut Some(&mut found));
            }
        }
        found
    }

    fn returned(&self, values: &[Expr], state: &State) -> Returns {
        let mut lost = Vec::new();
        let mut results = Returns::all(Value::kinds(NIL));
        let count = values.len();
        for (at, value) in values.iter().enumerate() {
            let result = match &value.kind {
                _ if at >= RESULTS => {
                    results.rest = Value::ALL;
                    break;
                }
                ExprKind::Table(_) if count == 1 => {
                    let mut state = state.clone();
                    let made = self.make(value, &mut state, &mut lost);
                    self.fresh(made, &state)
                }
                _ if count == 1 => self.fresh(self.value(value, state, &mut lost), state),
                _ => outside(self.value(value, state, &mut lost)),
            };
            results.first[at] = result.given();
            if at + 1 == count && value.is_multi() {
                (at + 1..RESULTS).for_each(|more| {
                    results.first[more] = outside(self.further(value, more - at)).given();
                });
                results.rest = Value::ALL;
            }
        }
        results
    }

    /// A table that leaves its function. If nothing else leads to it, whoever gets it is the only one who has it.
    fn fresh(&self, mut value: Value, state: &State) -> Value {
        if let Some(shape) = value.site().filter(|site| !state.is_in_table(*site)).and_then(|site| state.table(site)) {
            let fields = shape.fields.iter().map(|(key, value)| (key.clone(), outside(value.clone())));
            let shape = Shape { fields: fields.collect(), rest: outside(shape.rest.clone()) };
            value.what = What::Fresh(shape.into());
            return value;
        }
        if matches!(value.what, What::Fresh(_)) {
            return value;
        }
        outside(value)
    }

    fn get(&self, state: &State, variable: u32) -> Value {
        let fixed = &self.fixed[variable as usize];
        match state.get(variable) {
            Some(value) if fixed.is_any() => value.clone(),
            Some(value) => value.meet(fixed),
            None => fixed.clone(),
        }
    }

    /// What is known after an answer, or nothing if there can't be that answer.
    fn answer(&self, before: &State, when: Option<(usize, bool)>) -> Option<State> {
        let mut state = before.clone();
        let Some((test, answer)) = when else { return Some(state) };
        let asked = self.paths.tests[test].start;
        let mut is_possible = true;
        let mut lost = Vec::new();
        for number in self.paths.said_after(test, answer) {
            let (said, cond) = (&self.paths.said[number], self.code.said[number]);
            if said.start == asked && self.value(cond, before, &mut lost).holds() == Some(!said.is) {
                return None;
            }
            tells(cond, said.is, &mut |subject, fact| {
                self.steps.tick();
                let place = match &subject.kind {
                    ExprKind::Local(id) if is_own(&self.ast.locals[*id]) => {
                        if said.start != asked && self.paths.is_changed(*id as u32, said.end, asked) {
                            return;
                        }
                        Err(*id as u32)
                    }
                    ExprKind::Field(..) | ExprKind::Index(..) if said.start == asked => {
                        match self.field_of(subject, &state) {
                            Some(place) => Ok(place),
                            None => return,
                        }
                    }
                    _ => return,
                };
                let value = match &place {
                    Err(variable) => self.get(&state, *variable),
                    Ok((site, key)) => state.table(*site).map_or(Value::ALL, |shape| shape.field(key).clone()),
                };
                // Whoever gives it the value has to come first.
                if value.is_none() {
                    return;
                }
                let value = self.left_by(value, fact, &state);
                is_possible = is_possible && !value.is_none();
                match place {
                    Err(variable) => set(&mut state, variable, value),
                    Ok((site, key)) => {
                        let mut shape = state.table(site).expect("it was there before").clone();
                        Rc::make_mut(&mut shape).set(key, value);
                        Rc::make_mut(&mut state).put(site, shape);
                    }
                }
            });
        }
        // "if local x = f() then": the new variable has the value that was asked about.
        if let Some(id) = self.code.lets[test] {
            let value = self.get(&state, id as u32);
            if !value.is_none() {
                let value = value.only(if answer { !NO } else { NO });
                is_possible = is_possible && !value.is_none();
                set(&mut state, id as u32, value);
            }
        }
        is_possible.then_some(state)
    }

    /// The table that is followed, and the name of the field in it.
    fn field_of(&self, expr: &Expr, state: &State) -> Option<(u32, Key)> {
        let (object, key) = match &expr.kind {
            ExprKind::Field(object, name, _) => (object, Key::Text(name.as_bytes().into())),
            ExprKind::Index(object, key) => (object, self.value(key, state, &mut Vec::new()).key()?),
            _ => return None,
        };
        let site = self.value(object, state, &mut Vec::new()).site()?;
        state.table(site).map(|_| (site, key))
    }

    /// What it can still be if this is so.
    fn left_by(&self, value: Value, fact: Fact, state: &State) -> Value {
        let value_of = |expr: &Expr| self.value(expr, state, &mut Vec::new());
        match fact {
            Fact::True(yes) => value.only(if yes { !NO } else { NO }),
            Fact::There(yes) => value.only(if yes { !NILS } else { NILS }),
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
                    (true, _) => value.only(kinds),
                    (false, true) => value.only(!kinds),
                    (false, false) => value,
                }
            }
            Fact::Equal(other, yes) => {
                let other = value_of(other);
                match yes {
                    _ if other.is_none() => value,
                    true => value.meet(&other.equals()),
                    false if other.is_constant() => value.without(&other),
                    false => value,
                }
            }
            Fact::Below { limit, .. } | Fact::Above { limit, .. } if value_of(limit).is_none() => value,
            Fact::Below { limit, or_equal, or_nan } => value.beside(&value_of(limit), true, or_equal, or_nan),
            Fact::Above { limit, or_equal, or_nan } => value.beside(&value_of(limit), false, or_equal, or_nan),
            Fact::Member(list, true) | Fact::Listed(list, true) => {
                let value = value.only(!NILS);
                let is_name = matches!(fact, Fact::Member(..));
                let names = if let ExprKind::Table(items) = &list.ungrouped().kind {
                    self.shape_of(items, &mut state.clone(), &mut Vec::new()).members(is_name)
                } else {
                    let list = value_of(list);
                    self.shape(&list, state).and_then(|shape| shape.members(is_name))
                };
                match names {
                    Some(names) if !names.is_none() => value.meet(&names.equals()),
                    _ => value,
                }
            }
            Fact::Member(_, false) | Fact::Listed(_, false) => value,
        }
    }

    /// Goes through a spot, and changes what is known. With `found`, it also writes down what is certain.
    fn go(&self, function: u32, spot: u32, state: &mut State, found: &mut Option<&mut Found>) {
        let (first, last) = (self.paths.spots[spot as usize].at, self.paths.end_of(spot, function));
        let route = &self.paths.functions[function as usize];
        let is_last = spot + 1 == route.last;
        let is_here = |at: u32| self.paths.function_at(at) == function;
        let ends_here = |end: u32| end < last || is_last && end == last;
        let changes = &self.paths.changes;
        let acts = &self.acts.of[route.id as usize];
        let mut change = changes.partition_point(|change| change.end < first);
        let mut act = acts.partition_point(|(at, _)| *at < first);
        let mut read = self.reads.partition_point(|(at, _)| *at < first);
        loop {
            while changes.get(change).is_some_and(|one| one.function != function && one.end < last) {
                change += 1;
            }
            let next = changes.get(change).filter(|one| ends_here(one.end) && one.function == function);
            let step = acts.get(act).filter(|(at, _)| ends_here(*at));
            // What happens at the same place as a change belongs to it, and comes first.
            let step = step.filter(|(at, _)| next.is_none_or(|one| *at <= one.end));
            let until = step.map(|(at, _)| *at).or(next.map(|one| one.end)).unwrap_or(last);
            while let Some((at, variable)) =
                self.reads.get(read).filter(|(at, _)| *at < until || step.is_some() && *at == until)
            {
                self.steps.tick();
                read += 1;
                if let Some(found) = found {
                    let value = self.get(state, *variable);
                    if !value.is_any() && is_here(*at) {
                        found.reads.push((*at, value));
                    }
                }
            }
            if let Some((_, one)) = step {
                self.steps.tick();
                act += 1;
                self.act(*one, state, found);
                continue;
            }
            let Some(one) = next else { return };
            // All values of "a, b = b, a" are worked out before the first variable changes.
            let same = |other: &&Change| other.end == one.end && other.start == one.start;
            let together = changes[change..].iter().take_while(same).count();
            self.change(change..change + together, state);
            if let Some(found) = found.as_mut().filter(|_| self.is_detailed) {
                for (number, one) in changes.iter().enumerate().skip(change).take(together) {
                    let value = self.get(state, one.variable);
                    if !value.is_any() {
                        found.changes.push((number as u32, value));
                    }
                }
            }
            change += together;
        }
    }

    /// Some variables get their values at the same time.
    fn change(&self, numbers: std::ops::Range<usize>, state: &mut State) {
        let mut lost = Vec::new();
        for number in numbers.clone() {
            if let Given::Value(value) = self.code.given[number] {
                self.prepare(value, state);
            }
        }
        let mut values: [Value; 1] = [Value::ALL];
        let mut more = Vec::new();
        for (at, number) in numbers.clone().enumerate() {
            self.steps.tick();
            let (change, given) = (&self.paths.changes[number], self.code.given[number]);
            let local = &self.ast.locals[change.variable as usize];
            let value = if !is_own(local) {
                Value::ALL
            } else if self.acts.is_followed(change.variable as usize) {
                match given {
                    Given::Value(value) => self.make(value, state, &mut lost),
                    _ => self.given(given, change, state, &mut lost),
                }
            } else {
                outside(self.given(given, change, state, &mut lost))
            };
            if at == 0 {
                values[0] = value;
            } else {
                more.push(value);
            }
        }
        for (number, value) in numbers.zip(values.into_iter().chain(more)) {
            set(state, self.paths.changes[number].variable, value);
        }
        leak(state, &mut lost);
    }

    fn act(&self, act: Act<'t>, state: &mut State, found: &mut Option<&mut Found>) {
        let mut lost = Vec::new();
        match act {
            Act::Look(expr) => {
                if let Some(found) = found {
                    let value = self.value(expr, state, &mut lost);
                    if !value.is_any() {
                        found.fields.push((expr.span.end, value));
                    }
                    lost.clear();
                }
            }
            Act::Leak(expr) => {
                let value = self.value(expr, state, &mut lost);
                lost.extend(value.site());
            }
            Act::Spread(expr) => {
                let value = self.value(expr, state, &mut lost);
                if let Some(shape) = value.site().and_then(|site| state.table(site)) {
                    let inside = shape.fields.iter().map(|(_, value)| value).chain([&shape.rest]);
                    lost.extend(inside.filter_map(Value::site));
                }
            }
            Act::Call(call) => {
                let (Some(function), Some(found)) = (self.callee(call), found) else { return };
                let last = call.args.len().wrapping_sub(1);
                let args = (0..self.acts.params[function].len()).map(|at| match call.args.get(at) {
                    Some(arg) => outside(self.value(arg, state, &mut lost)).given(),
                    None if call.args.last().is_some_and(Expr::is_multi) => {
                        outside(self.further(&call.args[last], at - last)).given()
                    }
                    None => Value::kinds(NIL),
                });
                found.calls.push((function, args.collect()));
                lost.clear();
            }
            Act::Write(target, value) => {
                let value = match value {
                    Some(value) => {
                        self.prepare(value, state);
                        self.make(value, state, &mut lost).given()
                    }
                    None => Value::ALL,
                };
                self.write(target, value, state, &mut lost);
            }
            Act::Compound(target, op, value) => {
                let before = self.value(target, state, &mut lost);
                let value = Value::calculate(op, &before, &self.value(value, state, &mut lost), &self.calc);
                self.write(target, value, state, &mut lost);
            }
        }
        leak(state, &mut lost);
    }

    /// A field gets a value.
    fn write(&self, target: &Expr, value: Value, state: &mut State, lost: &mut Vec<u32>) {
        let (object, key) = match &target.kind {
            ExprKind::Field(object, name, _) => (object, Some(Key::Text(name.as_bytes().into()))),
            ExprKind::Index(object, key) => (object, self.value(key, state, &mut Vec::new()).key()),
            _ => return,
        };
        let site = self.value(object, state, lost).site();
        let Some((site, shape)) = site.and_then(|site| Some((site, state.table(site)?))) else {
            // Somebody else has this table, so now they have the value as well.
            return lost.extend(value.site());
        };
        let mut shape = shape.clone();
        let one = Rc::make_mut(&mut shape);
        match key {
            Some(key) if one.fields.len() < FIELDS => one.set(key, value),
            _ => {
                lost.extend(one.fields.iter().map(|(_, value)| value).chain([&value]).filter_map(Value::site));
                *one = Shape { rest: Value::ALL, ..Shape::empty() };
            }
        }
        Rc::make_mut(state).put(site, shape);
    }

    /// Before a table is made again at the same place: whoever has the one from before has another table.
    fn prepare(&self, expr: &Expr, state: &mut State) {
        let mut forget = |site: u32| {
            if state.table(site).is_some() {
                let state = Rc::make_mut(state);
                if state.leads_to(site) {
                    state.leak(site);
                } else {
                    state.tables.retain(|(other, _)| *other != site);
                }
            }
        };
        match &expr.kind {
            ExprKind::Group(inner) => self.prepare(inner, state),
            ExprKind::Table(items) => {
                forget(expr.span.start);
                for item in items {
                    let (TableItem::Positional(value) | TableItem::Named(_, _, value) | TableItem::Keyed(_, value)) =
                        item;
                    self.prepare(value, state);
                }
            }
            _ => forget(expr.span.start | CALLED),
        }
    }

    /// The value of an expression whose tables are followed from here on. See [`Self::prepare`].
    fn make(&self, expr: &Expr, state: &mut State, lost: &mut Vec<u32>) -> Value {
        let (site, shape) = match &expr.kind {
            ExprKind::Group(inner) => return self.make(inner, state, lost),
            ExprKind::Table(items) => (expr.span.start, self.shape_of(items, state, lost).into()),
            _ => {
                let value = self.value(expr, state, lost);
                let What::Fresh(shape) = &value.what else { return value };
                let site = expr.span.start | CALLED;
                Rc::make_mut(state).put(site, shape.clone());
                return Value { what: What::Site(site), ..value };
            }
        };
        Rc::make_mut(state).put(site, shape);
        Value::new(What::Site(site))
    }

    fn shape_of(&self, items: &[TableItem], state: &mut State, lost: &mut Vec<u32>) -> Shape {
        let mut shape = Shape::empty();
        let mut count = 0.0;
        let mut is_whole = items.len() <= FIELDS;
        for (at, item) in items.iter().enumerate() {
            let (key, value) = match item {
                TableItem::Positional(value) => {
                    count += 1.0;
                    is_whole &= at + 1 < items.len() || !value.is_multi();
                    (Key::number(count), value)
                }
                TableItem::Named(name, _, value) => (Some(Key::Text(name.as_bytes().into())), value),
                TableItem::Keyed(key, value) => (self.value(key, state, lost).key(), value),
            };
            let value = self.make(value, state, lost).given();
            match key {
                Some(key) if is_whole => shape.set(key, value),
                _ => {
                    is_whole = false;
                    lost.extend(value.site());
                }
            }
        }
        if !is_whole {
            lost.extend(shape.fields.iter().filter_map(|(_, value)| value.site()));
            shape = Shape { rest: Value::ALL, ..Shape::empty() };
        }
        shape
    }

    fn given(&self, given: Given, change: &Change, state: &State, lost: &mut Vec<u32>) -> Value {
        match given {
            Given::Value(value) => self.value(value, state, lost),
            Given::Nothing => Value::kinds(UNSET),
            Given::Missing => Value::kinds(NIL),
            Given::Function(id) => Value::new(What::Function(id as u32)),
            Given::Further(value, number) => self.further(value, number),
            Given::Adds(op, value) => {
                let before = self.get(state, change.variable);
                Value::calculate(op, &before, &self.value(value, state, lost), &self.calc)
            }
            Given::Counted(from, to, step) => {
                let step = step.map_or(Value::number(1.0), |step| self.value(step, state, lost));
                Value::counted(&self.value(from, state, lost), &self.value(to, state, lost), &step)
            }
            Given::Looped => Value::kinds(ANY & !NILS),
            Given::Unknown => Value::ALL,
        }
    }

    /// One of the results of a call after the first one, which is number 0.
    fn further(&self, expr: &Expr, number: usize) -> Value {
        let ExprKind::Call(call) = &expr.kind else { return Value::ALL };
        self.result(call, &State::default(), number, &mut Vec::new())
    }

    /// What a function of this script returns.
    fn result(&self, call: &Call, state: &State, number: usize, lost: &mut Vec<u32>) -> Value {
        if call.method.is_some() {
            return Value::ALL;
        }
        let What::Function(id) = self.value(&call.func, state, lost).what else { return Value::ALL };
        let turns = self.turns.borrow();
        let Some(turn) = turns.get(id as usize) else { return Value::ALL };
        self.asked.borrow_mut().push(id as usize);
        turn.returns.get(number).clone()
    }

    /// What is in a table.
    fn shape<'v>(&self, value: &'v Value, state: &'v State) -> Option<&'v Shape> {
        match &value.what {
            What::Site(site) => state.table(*site).map(|shape| &**shape),
            What::Fixed(shape) | What::Fresh(shape) => Some(shape),
            _ => None,
        }
    }

    fn field(&self, object: &Expr, key: Option<Key>, state: &State, lost: &mut Vec<u32>) -> Value {
        let object = self.value(object, state, lost);
        // Everything else has no fields, so a run stops there.
        match self.shape(&object, state) {
            Some(shape) if !object.can(TEXT | OTHER) => match key {
                Some(key) => shape.field(&key).clone(),
                None => shape.some_field(lost),
            },
            _ if object.is_none() => Value::NONE,
            _ => Value::ALL,
        }
    }

    /// Whether a global is what Luau and Roblox made it.
    fn is_builtin(&self, expr: &Expr, wanted: &str) -> bool {
        matches!(&expr.kind, ExprKind::Global(name) if &**name == wanted && !self.acts.replaced.contains(wanted))
    }

    fn call(&self, call: &Call, state: &State, lost: &mut Vec<u32>) -> Value {
        let named = |arg: Option<&Expr>| match arg.map(|arg| &arg.kind) {
            Some(ExprKind::Str(name)) => std::str::from_utf8(name).ok().map(|name| What::Object(name.into(), true)),
            _ => None,
        };
        match (&call.func.kind, &call.method) {
            (ExprKind::Local(_), None) => self.result(call, state, 0, lost),
            (ExprKind::Global(_), Some((method, _))) if &**method == "GetService" => {
                named(call.args.first()).filter(|_| self.is_builtin(&call.func, "game")).map_or(Value::ALL, Value::new)
            }
            (ExprKind::Global(name), None) if !self.acts.replaced.contains(&**name) => {
                match (&**name, &call.args[..]) {
                    ("tostring", [value]) => self.value(value, state, lost).shown(&self.calc),
                    ("type" | "typeof", [_, ..]) => Value::kinds(TEXT),
                    ("tick" | "time", _) => Value::kinds(NUMBER),
                    ("require", [module]) => {
                        module_name(module).map_or(Value::ALL, |name| Value::new(What::Module(name)))
                    }
                    ("tonumber", [_, ..]) => Value::kinds(NUMBER | NIL),
                    _ => Value::ALL,
                }
            }
            (ExprKind::Field(library, name, _), None) => match (&library.kind, &**name) {
                (ExprKind::Global(library), _) if self.acts.replaced.contains(&**library) => Value::ALL,
                (ExprKind::Global(library), name) => match (&**library, name) {
                    ("Instance", "new") => named(call.args.first()).map_or(Value::ALL, Value::new),
                    ("math", "random") => match &call.args[..] {
                        [from, to] if !to.is_multi() => {
                            let (from, to) = (self.value(from, state, lost), self.value(to, state, lost));
                            Value::counted(&from, &to, &Value::number(1.0))
                        }
                        _ => Value::kinds(NUMBER),
                    },
                    ("math", "floor" | "ceil" | "round" | "abs" | "sqrt" | "max" | "min" | "clamp")
                    | ("os", "clock" | "time") => Value::kinds(NUMBER),
                    ("string", "format" | "sub" | "rep" | "lower" | "upper" | "reverse") | ("table", "concat") => {
                        Value::kinds(TEXT)
                    }
                    ("table", "create" | "pack") => Value::kinds(TABLE),
                    _ => Value::ALL,
                },
                _ => Value::ALL,
            },
            _ => Value::ALL,
        }
    }

    /// What an expression can be. If a table comes out that can't be followed any more, it is in `lost`.
    fn value(&self, expr: &Expr, state: &State, lost: &mut Vec<u32>) -> Value {
        match &expr.kind {
            ExprKind::Nil => Value::kinds(NIL),
            ExprKind::Bool(is) => Value::bool(*is),
            ExprKind::Number(number) => Value::number(*number),
            ExprKind::Str(text) => Value::text(text.clone()),
            ExprKind::Table(_) => Value::kinds(TABLE),
            ExprKind::Function(func) => Value::new(What::Function(func.id as u32)),
            ExprKind::Group(inner) | ExprKind::Let(_, inner) => self.value(inner, state, lost),
            ExprKind::Local(id) => self.get(state, *id as u32).given(),
            ExprKind::Field(object, name, _) if &**name == "huge" && self.is_builtin(object, "math") => {
                Value::number(f64::INFINITY)
            }
            ExprKind::Field(object, name, _) => {
                self.field(object, Some(Key::Text(name.as_bytes().into())), state, lost)
            }
            ExprKind::Index(object, key) => {
                let key = self.value(key, state, lost).key();
                self.field(object, key, state, lost)
            }
            ExprKind::Call(call) => self.call(call, state, lost),
            ExprKind::Interp(texts, values) => {
                let mut all = Value::text(texts[0].clone());
                for (value, text) in values.iter().zip(&texts[1..]) {
                    let value = self.value(value, state, lost).shown(&self.calc);
                    if value.is_none() {
                        return value;
                    }
                    all = Value::calculate(BinOp::Concat, &all, &value, &self.calc);
                    all = Value::calculate(BinOp::Concat, &all, &Value::text(text.clone()), &self.calc);
                }
                all
            }
            ExprKind::Unary(UnOp::Not, inner) => {
                let value = self.value(inner, state, lost);
                if value.is_none() {
                    return value;
                }
                Value::answer(value.holds().map(|is| !is))
            }
            ExprKind::Unary(UnOp::Neg, inner) => {
                let value = self.value(inner, state, lost);
                Value::negated(&value, &self.calc)
            }
            ExprKind::Unary(UnOp::Len, inner) => {
                let value = self.value(inner, state, lost);
                match value.kinds {
                    0 => Value::NONE,
                    _ if value.can(OTHER) => Value::ALL,
                    _ if value.is(TEXT) => Value::range(Range { lo: 0.0, hi: f64::INFINITY, nan: false }),
                    _ => Value::kinds(NUMBER),
                }
            }
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                let one = self.value(a, state, lost);
                let is_yes = if *op == BinOp::And { NO } else { !NO };
                if one.is(is_yes) {
                    return one;
                }
                let other = self.value(b, state, lost);
                if !one.can(is_yes) {
                    lost.extend(one.site());
                    return if one.is_none() { one } else { other };
                }
                let site = one.site();
                let stays = one.only(is_yes);
                lost.extend(site.filter(|_| stays.site().is_none()));
                stays.join(&other, lost)
            }
            ExprKind::Binary(op, a, b) => {
                let (one, other) = (self.value(a, state, lost), self.value(b, state, lost));
                let answer = match op {
                    _ if one.is_none() || other.is_none() => return Value::NONE,
                    BinOp::Eq => one.is_equal(&other),
                    BinOp::Ne => one.is_equal(&other).map(|is| !is),
                    BinOp::Lt => one.is_below(&other, false),
                    BinOp::Le => one.is_below(&other, true),
                    BinOp::Gt => other.is_below(&one, false),
                    BinOp::Ge => other.is_below(&one, true),
                    _ => return Value::calculate(*op, &one, &other, &self.calc),
                };
                Value::answer(answer)
            }
            ExprKind::IfElse(parts) => {
                let [cond, yes, no] = &**parts;
                let cond = self.value(cond, state, lost);
                match cond.holds() {
                    _ if cond.is_none() => Value::NONE,
                    Some(true) => self.value(yes, state, lost),
                    Some(false) => self.value(no, state, lost),
                    None => {
                        let (yes, no) = (self.value(yes, state, lost), self.value(no, state, lost));
                        yes.join(&no, lost)
                    }
                }
            }
            ExprKind::Vararg | ExprKind::Global(_) | ExprKind::Error => Value::ALL,
        }
    }
}

/// Only the function that declares it gives it values, so nobody can do that in the meantime.
fn is_own(local: &Local) -> bool {
    local.writes.iter().all(|place| place.function == local.home)
}

/// The name of the module in `require(script.Parent.Shop)`, if it is written there.
fn module_name(module: &Expr) -> Option<Rc<str>> {
    let of_text = |text: &[u8]| {
        let name = std::str::from_utf8(text).ok()?.rsplit('/').next()?;
        (!name.is_empty()).then(|| name.into())
    };
    match &module.kind {
        ExprKind::Field(_, name, _) => Some(name.clone()),
        ExprKind::Str(text) => of_text(text),
        ExprKind::Number(number) => Some(crate::number::format(*number).into()),
        ExprKind::Call(call) => match (&call.method, call.args.first().map(|arg| &arg.kind)) {
            (Some((method, _)), Some(ExprKind::Str(text)))
                if matches!(&**method, "FindFirstChild" | "WaitForChild") =>
            {
                of_text(text)
            }
            _ => None,
        },
        _ => None,
    }
}
