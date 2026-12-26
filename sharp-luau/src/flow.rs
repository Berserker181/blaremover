//! What a local variable can be at each place, and so which places a run can really come to.
//!
//! This goes along the paths ([`crate::paths`]) with what each condition tells ([`crate::told`]), and what the script
//! does with its tables ([`crate::acts`]). Nothing runs: a [`Value`] is everything that something can be, and a variable
//! that somebody else can change is anything.
//!
//! The functions of a script take turns until nothing changes any more: what one returns, others work with. Whatever
//! takes too many rounds is anything from then on, so this always comes to an end.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use crate::acts::{Act, Acts};
use crate::ast::*;
use crate::budget::{self, Steps};
use crate::calc::Calc;
use crate::diag::Span;
use crate::effects::{self, Doing, Effects};
use crate::gives::{Field, Gift, Imports, Name};
use crate::lint::roblox::api;
use crate::paths::{Change, Code, Given, Paths};
use crate::possible::*;
use crate::room::{
    allowed, Ask, Counts, Evaluation, Failure, Foreign, Functions, Input, Mode, Operator, Outcome, Piece, Room, Same,
    Work,
};
use crate::told::{tells, Fact};

/// What is known at one place.
#[derive(Clone, Debug, Default, PartialEq)]
struct Known {
    /// The variables that can't be anything, in the order of their numbers.
    variables: Vec<(u32, Value)>,
    /// The last table that was made at each place, if everybody who has it is known. Every other table that comes from
    /// the same place is [`What::Open`].
    tables: Vec<(u32, Rc<Shape>)>,
    /// A run only comes here if a module gives something else than it does now. Then what modules give doesn't count.
    is_doubtful: bool,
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
    let mut both = Known { is_doubtful: one.is_doubtful && other.is_doubtful, ..Known::default() };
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
    callee: Rc<[Option<FunctionId>]>,
    /// Calls that always stop with an error, by the interpreter.
    failures: Vec<(Span, Failure)>,
    /// Where calls end whose results the interpreter worked out.
    worked_out: HashSet<u32>,
    /// What the interpreter did for this.
    counts: Counts,
    /// What a module gives, by the places of the expressions.
    gives: HashMap<Span, Value>,
    /// What each variable can be at any time. Only for a module.
    always: Vec<Value>,
    /// The variables that can have something from another script.
    borrowed: Vec<bool>,
    help: Help,
}

/// How the interpreter helps with a script.
#[derive(Clone, Debug, Default)]
struct Help {
    mode: Mode,
    /// What each function does besides giving back a value. Only once it is known, functions can run.
    effects: Option<Rc<[Effects]>>,
    /// What the modules give that the script requires. Nothing if it isn't in a game.
    imports: Option<Rc<Imports>>,
    /// The tables and functions of these, once somebody needs them.
    imported: Rc<RefCell<HashMap<u64, Value>>>,
}

impl Flow {
    pub fn new(ast: &Ast) -> Self {
        Self::with(ast, Calc::default())
    }

    /// The same, but calculating is up to somebody else.
    pub fn with(ast: &Ast, calc: Calc) -> Self {
        Self::helped(ast, calc, Help { mode: budget::mode(), ..Help::default() })
    }

    /// The same for a script of a game.
    pub fn in_game(ast: &Ast, imports: Imports) -> Self {
        let mode = budget::mode();
        let imports = (mode >= Mode::Balanced).then(|| imports.into());
        Self::helped(ast, Calc::default(), Help { mode, imports, ..Help::default() })
    }

    fn helped(ast: &Ast, calc: Calc, help: Help) -> Self {
        budget::between();
        let (paths, code) = Paths::with_code(ast);
        budget::between();
        let mut walk = Walk::new(ast, &paths, code, calc, help);
        budget::between();
        let done = walk.all();
        budget::between();
        if !walk.wants_functions.get() {
            return Self::made(&paths, &walk, done);
        }
        // What the functions do can only be said now, and then some of them can run.
        let first = Self::made(&paths, &walk, done);
        walk.help.effects = Some(first.effects(ast));
        let before = first.counts;
        walk.again();
        budget::between();
        let done = walk.all();
        budget::between();
        let mut last = Self::made(&paths, &walk, done);
        last.counts.add(&before);
        last
    }

    /// What the interpreter did to work all of this out.
    pub fn counts(&self) -> Counts {
        self.counts
    }

    fn effects(&self, ast: &Ast) -> Rc<[Effects]> {
        let doing = Doing::with(ast, self);
        (0..ast.parents.len()).map(|function| doing.function(function)).collect()
    }

    fn made(paths: &Paths, walk: &Walk, done: Vec<Option<Found>>) -> Self {
        let (mut failures, mut worked_out) = (Vec::new(), HashSet::new());
        let mut reached = vec![false; paths.spots.len()];
        let mut open = vec![false; paths.ways.len()];
        let (mut reads, mut fields, mut gives) = (HashMap::new(), HashMap::new(), HashMap::new());
        for (function, found) in (0..).zip(done) {
            let Some(found) = found else { continue };
            let first = paths.functions[function as usize].first as usize;
            reached[first..first + found.reached.len()].copy_from_slice(&found.reached);
            for ((way, _), is_open) in paths.numbered_ways(function).zip(found.open) {
                open[way] = is_open;
            }
            reads.extend(found.reads);
            fields.extend(found.fields);
            gives.extend(found.gives);
            failures.extend(found.failures);
            worked_out.extend(found.worked_out);
        }
        let mut room = walk.room.borrow_mut();
        let counts = room.take_counts();
        budget::note(&counts);
        // "if x == nil" asks whether there is a value, so it doesn't matter that there is none yet.
        for (at, value) in reads.iter_mut().filter(|(_, value)| value.kinds == UNSET) {
            if paths.tests.iter().any(|test| test.start <= *at && *at < test.end) {
                value.kinds = NIL;
            }
        }
        let reached_by_form = paths.reached.clone();
        let (fixed, callee, help) = (walk.written.clone(), walk.acts.callee.as_slice().into(), walk.help.clone());
        let borrowed = walk.borrowed.clone();
        let always = if help.imports.is_some() { walk.fixed.clone() } else { Vec::new() };
        let paths = Arc::new(Paths { reached, open, ..paths.clone() });
        Self {
            paths,
            reached_by_form,
            reads,
            fields,
            fixed,
            callee,
            failures,
            worked_out,
            counts,
            gives,
            always,
            borrowed,
            help,
        }
    }

    /// The same with everything that is only needed to explain a value. Nobody needs that for most scripts.
    pub(crate) fn details<'t>(&self, ast: &'t Ast) -> Details<'t> {
        let (paths, code) = Paths::with_code(ast);
        let mut walk = Walk::new(ast, &paths, code, Calc::default(), self.help.clone());
        walk.is_detailed = true;
        let changes = walk.all().into_iter().flatten().flat_map(|found| found.changes).collect();
        let Walk { code: Code { given, said, returns, .. }, acts, .. } = walk;
        Details { changes, given, said, returns, callee: acts.callee, direct: acts.direct }
    }

    /// Everything that somebody asked a closed room about, from top to bottom, also if nothing ran. This looks at the
    /// functions of the script in any case.
    pub fn evaluations(&self, ast: &Ast) -> Vec<Evaluation> {
        let (paths, code) = Paths::with_code(ast);
        let help = Help { effects: Some(self.effects(ast)), ..self.help.clone() };
        let mut walk = Walk::new(ast, &paths, code, Calc::default(), help);
        walk.is_detailed = true;
        // The first look left out the functions that never run.
        walk.pieces.take();
        walk.all();
        let mut all: Vec<_> = walk.asks.take().into_values().collect();
        all.sort_by_key(|one| (one.span.start, one.span.end));
        all
    }

    /// The calls that always stop with an error, and what Luau says about it.
    pub fn failures(&self) -> &[(Span, Failure)] {
        &self.failures
    }

    /// What a module gives here.
    pub(crate) fn gives(&self, expr: &Expr) -> Option<&Value> {
        self.gives.get(&expr.span)
    }

    /// What a variable can be at any time, if it can't be anything.
    pub(crate) fn always(&self, variable: LocalId) -> Option<&Value> {
        self.always.get(variable).filter(|value| !value.is_any())
    }

    /// Whether this variable can have something from another script.
    pub(crate) fn is_borrowed(&self, variable: LocalId) -> bool {
        self.borrowed.get(variable).is_some_and(|is| *is)
    }

    /// Whether the interpreter worked out what this call gives.
    pub fn is_worked_out(&self, call: &Expr) -> bool {
        self.worked_out.contains(&call.span.end)
    }

    /// Lets the interpreter try an operation on two values, if both are known. Gives Luau's message if it fails, and
    /// nothing in it if it works.
    #[allow(clippy::option_option)]
    pub fn try_out(&self, op: BinOp, a: &Expr, b: &Expr) -> Option<Option<String>> {
        if self.help.mode == Mode::Off {
            return None;
        }
        let input = |expr: &Expr| {
            let value = match &expr.ungrouped().kind {
                ExprKind::Nil => Value::kinds(NIL),
                ExprKind::Bool(is) => Value::bool(*is),
                ExprKind::Number(number) => Value::number(*number),
                ExprKind::Str(text) => Value::text(text.clone()),
                _ => self.value(expr)?.clone().given(),
            };
            Input::plain(&value).map(|input| vec![input])
        };
        let inputs = [input(a)?, input(b)?];
        let ask = Ask { work: Work::Operator(Operator::Two(op)), inputs: Some(&inputs), is_certain: true, effects: 0 };
        let mut room = Room::new(self.help.mode, false);
        let outcome = room.ask(&ask);
        budget::note(&room.take_counts());
        match &*outcome {
            Outcome::Fails(failure) => Some(Some(failure.says.clone())),
            Outcome::Known(_) => Some(None),
            _ => None,
        }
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
            ExprKind::Field(..) | ExprKind::Index(..) | ExprKind::Call(_) => self.fields.get(&expr.span.end),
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

    /// The function that a variable always stands for, if it is only ever called.
    pub(crate) fn callee(&self, variable: LocalId) -> Option<FunctionId> {
        self.callee[variable]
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
    failures: Vec<(Span, Failure)>,
    worked_out: Vec<u32>,
    gives: Vec<(Span, Value)>,
    /// For each spot, whether it is a [doubtful](Known::is_doubtful) one.
    doubtful: Vec<bool>,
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

fn turns(ast: &Ast) -> Vec<Turn> {
    let turn = |_| Turn { args: None, returns: Returns::all(Value::NONE), changed: (0, 0), asked_by: BTreeSet::new() };
    (0..ast.parents.len()).map(turn).collect()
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
    help: Help,
    room: RefCell<Room>,
    /// The functions of the script. Only made when one of them may run.
    functions: OnceCell<Functions<'t>>,
    pieces: RefCell<HashMap<FunctionId, Option<Rc<Piece<'t>>>>>,
    /// A function could run, if somebody knew what it does.
    wants_functions: Cell<bool>,
    /// The variables that can have something from another script.
    borrowed: Vec<bool>,
    /// The conditions that depend on that, by the numbers of [`Paths::said`].
    borrowed_tests: Vec<bool>,
    /// The functions that are made at a [doubtful](Known::is_doubtful) place.
    doubtful: RefCell<HashSet<u32>>,
    /// What the room was asked, by the places. Only with `is_detailed`.
    asks: RefCell<HashMap<(u32, u32), Evaluation>>,
}

impl<'t, 'p> Walk<'t, 'p> {
    fn new(ast: &'t Ast, paths: &'p Paths, code: Code<'t>, calc: Calc, help: Help) -> Self {
        let values = paths.changes.iter().zip(&code.given).filter_map(|(change, given)| match given {
            Given::Value(value) => Some((change.variable as usize, *value)),
            _ => None,
        });
        let acts = Acts::new(ast, &values.collect::<Vec<_>>(), help.mode != Mode::Off, help.imports.as_deref());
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
            turns: RefCell::new(turns(ast)),
            asked: RefCell::default(),
            steps: Steps::default(),
            is_detailed: false,
            room: RefCell::new(Room::new(help.mode, calc.is_wrong())),
            help,
            functions: OnceCell::new(),
            pieces: RefCell::default(),
            wants_functions: Cell::new(false),
            asks: RefCell::default(),
            borrowed: Vec::new(),
            borrowed_tests: Vec::new(),
            doubtful: RefCell::default(),
        };
        walk.borrow();
        walk.look();
        walk
    }

    /// Forgets what came out, to do it once more with more help.
    fn again(&mut self) {
        self.reads.clear();
        self.fixed.fill(Value::ALL);
        self.owned.fill(0);
        self.turns.replace(turns(self.ast));
        self.asked.take();
        self.doubtful.take();
        self.look();
    }

    /// Finds what depends on other scripts. Somebody can change a number there at any time, and a switch such as
    /// "if Config.Debug then" is there to be changed, so no such condition makes code count as "never runs".
    fn borrow(&mut self) {
        self.borrowed = vec![false; self.ast.locals.len()];
        self.borrowed_tests = vec![false; self.code.said.len()];
        if self.help.imports.as_ref().is_none_or(|imports| imports.is_empty()) {
            return;
        }
        let functions = self.ast.functions();
        let mut returns = vec![false; functions.len()];
        // Each variable with a value that it can get.
        let mut given: Vec<(LocalId, &Expr)> = Vec::new();
        for (change, one) in self.paths.changes.iter().zip(&self.code.given) {
            let variable = change.variable as usize;
            match one {
                Given::Value(value) | Given::Further(value, _) | Given::Adds(_, value) => given.push((variable, value)),
                Given::Counted(from, to, step) => {
                    given.extend([Some(*from), Some(*to), *step].into_iter().flatten().map(|value| (variable, value)));
                }
                _ => {}
            }
        }
        self.ast.main.body.each_stat(&mut |stat| match &stat.kind {
            StatKind::Assign { targets, values } => {
                let roots = targets.iter().filter_map(root_of);
                given.extend(roots.flat_map(|root| values.iter().map(move |value| (root, value))));
            }
            StatKind::Compound { target, value, .. } => given.extend(root_of(target).map(|root| (root, value))),
            _ => {}
        });
        self.ast.main.body.each_expr(&mut |expr| {
            let ExprKind::Call(call) = &expr.kind else { return };
            if let (None, ExprKind::Local(id)) = (&call.method, &call.func.kind) {
                if let Some(function) = self.acts.callee[*id] {
                    given.extend(self.acts.params[function].iter().copied().zip(&call.args));
                }
            }
        });
        let mut is_new = true;
        while is_new {
            is_new = false;
            for (id, value) in &given {
                if !self.borrowed[*id] && self.is_borrowed(value, &returns) {
                    self.borrowed[*id] = true;
                    is_new = true;
                }
            }
            for (id, function) in functions.iter().enumerate() {
                let Some(function) = function.filter(|_| !returns[id]) else { continue };
                function.body.each_expr(&mut |expr| returns[id] |= self.is_borrowed_name(expr));
                is_new |= returns[id];
            }
        }
        self.borrowed_tests = self.code.said.iter().map(|cond| self.is_borrowed(cond, &returns)).collect();
    }

    fn is_borrowed_name(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Local(id) => self.borrowed[*id],
            ExprKind::Global(name) => &**name == "require",
            _ => false,
        }
    }

    /// `functions` are those that use something from another script.
    fn is_borrowed(&self, expr: &Expr, functions: &[bool]) -> bool {
        let mut is = false;
        expr.walk(&mut |inner| {
            is = is || self.is_borrowed_name(inner);
            if let ExprKind::Local(id) = inner.kind {
                is = is || self.acts.callee[id].is_some_and(|function| functions[function]);
            }
        });
        is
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
                if route.parent != number {
                    continue;
                }
                let spot = self.paths.spot_at(route.start, number) - self.paths.functions[number as usize].first;
                let is_doubtful = found.doubtful.get(spot as usize).is_some_and(|is| *is);
                let is_other = if is_doubtful {
                    self.doubtful.borrow_mut().insert(inner)
                } else {
                    self.doubtful.borrow_mut().remove(&inner)
                };
                if is_other && done[inner as usize].is_some() {
                    next.insert(inner);
                }
                if !is_made[inner as usize] && found.reached[spot as usize] {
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
        let is_doubtful = self.doubtful.borrow().contains(&number);
        let mut state = Rc::new(Known { is_doubtful, ..Known::default() });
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
        found.doubtful = ends.iter().map(|end| end.as_ref().is_some_and(|end| end.is_doubtful)).collect();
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
                    results.first[more] = outside(self.further(value, more - at, state)).given();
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
        if state.is_doubtful && self.borrowed[variable as usize] {
            return Value::ALL;
        }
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
                if !self.borrowed_tests[number] {
                    return None;
                }
                Rc::make_mut(&mut state).is_doubtful = true;
                continue;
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
                if value.is_none() && self.borrowed_tests[number] {
                    Rc::make_mut(&mut state).is_doubtful = true;
                    return;
                }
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
                if value.is_none() && self.borrowed[id] {
                    Rc::make_mut(&mut state).is_doubtful = true;
                    return is_possible.then_some(state);
                }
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
                    (true, false) if api().types.contains_key(name) => left_by_class(value, name),
                    (true, _) => value.only(kinds),
                    (false, true) => value.only(!kinds),
                    (false, false) => value,
                }
            }
            Fact::IsA(class) if value.can(OTHER) && api().types.get(class).is_some_and(|ty| ty.is_class) => {
                left_by_class(value, class)
            }
            Fact::IsA(_) => value,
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
                    if let ExprKind::Call(call) = &expr.kind {
                        match self.work_out(call, state).as_deref() {
                            Some(Outcome::Fails(failure)) => found.failures.push((expr.span, failure.clone())),
                            Some(Outcome::Known(_) | Outcome::MayFail(..)) => found.worked_out.push(expr.span.end),
                            _ => {}
                        }
                    }
                    lost.clear();
                }
            }
            Act::Lend(expr, call) => {
                if !self.leaves_alone(call, state) {
                    let value = self.value(expr, state, &mut lost);
                    lost.extend(value.site());
                }
            }
            Act::Leak(expr) => {
                let value = self.value(expr, state, &mut lost);
                lost.extend(value.site());
            }
            Act::Give(expr) => {
                if let Some(found) = found {
                    found.gives.push((expr.span, outside(self.value(expr, state, &mut lost))));
                    lost.clear();
                }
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
                        outside(self.further(&call.args[last], at - last, state)).given()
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
                let value = self.value(value, state, &mut lost);
                let value = self.calculate(op, &before, &value);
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
            Given::Further(value, number) => self.further(value, number, state),
            Given::Adds(op, value) => {
                let before = self.get(state, change.variable);
                self.calculate(op, &before, &self.value(value, state, lost))
            }
            Given::Counted(from, to, step) => {
                let step = step.map_or(Value::number(1.0), |step| self.value(step, state, lost));
                let value = Value::counted(&self.value(from, state, lost), &self.value(to, state, lost), &step);
                if value.is_none() && self.borrowed[change.variable as usize] {
                    Value::kinds(NUMBER)
                } else {
                    value
                }
            }
            Given::Looped => Value::kinds(ANY & !NILS),
            Given::Unknown => Value::ALL,
        }
    }

    /// One of the results of a call after the first one, which is number 0.
    fn further(&self, expr: &Expr, number: usize, state: &State) -> Value {
        let ExprKind::Call(call) = &expr.kind else { return Value::ALL };
        if let Some(value) = self.worked_out(call, number, state) {
            return value;
        }
        self.result(call, &State::default(), number, &mut Vec::new())
    }

    /// `a + b` and the like. What is known exactly, the interpreter works out.
    fn calculate(&self, op: BinOp, a: &Value, b: &Value) -> Value {
        // Joining texts isn't calculating, for a test that has something else behind the door.
        if self.help.mode != Mode::Off && !(op == BinOp::Concat && self.calc.is_wrong()) {
            if let (Some(one), Some(other)) = (Input::plain(a), Input::plain(b)) {
                if let Some(value) = self.operate(Operator::Two(op), &[vec![one], vec![other]]) {
                    return value;
                }
            }
        }
        Value::calculate(op, a, b, &self.calc)
    }

    fn operate(&self, op: Operator, inputs: &[Vec<Input>]) -> Option<Value> {
        let ask = Ask { work: Work::Operator(op), inputs: Some(inputs), is_certain: true, effects: 0 };
        match &*self.room.borrow_mut().ask(&ask) {
            Outcome::Known(values) => values.first().cloned(),
            _ => None,
        }
    }

    /// One of the results of a call, if the interpreter can tell it.
    fn worked_out(&self, call: &Call, number: usize, state: &State) -> Option<Value> {
        match &*self.work_out(call, state)? {
            Outcome::Known(values) | Outcome::MayFail(values, _) => {
                Some(values.get(number).cloned().unwrap_or(Value::kinds(NIL)))
            }
            // Nobody comes further than this. But what comes after it stays in the picture.
            _ => None,
        }
    }

    /// Whether a call of a function of the script neither changes nor keeps nor gives back a table that it gets.
    fn leaves_alone(&self, call: &Expr, state: &State) -> bool {
        let ExprKind::Call(call) = &call.kind else { return false };
        let is_open = |value: &Value| match &value.what {
            What::Fresh(shape) => shape.fields.iter().any(|(_, value)| value.can(TABLE)),
            _ => value.can(TABLE),
        };
        match self.work_out(call, state).as_deref() {
            Some(Outcome::Known(values) | Outcome::MayFail(values, _)) => !values.iter().any(is_open),
            _ => false,
        }
    }

    /// Asks the closed room about a call, if it is one that a room may know something about.
    fn work_out(&self, call: &Call, state: &State) -> Option<Rc<Outcome>> {
        if self.help.mode == Mode::Off {
            return None;
        }
        let (name, root) = match (&call.method, &call.func.kind) {
            (None, ExprKind::Local(_) | ExprKind::Index(..)) if self.help.mode >= Mode::Balanced => {
                return self.call_foreign(call, state).or_else(|| self.call_piece(call, state));
            }
            (Some((method, _)), _) => (allowed("string", method), "string"),
            (None, ExprKind::Global(function)) => (allowed("", function), &**function),
            (None, ExprKind::Field(library, function, _)) => match &library.kind {
                ExprKind::Global(library) => (allowed(library, function), &**library),
                _ => return self.call_foreign(call, state),
            },
            _ => return None,
        };
        let name = name.filter(|name| !matches!(*name, "pairs" | "ipairs"))?;
        let mut lost = Vec::new();
        let mut effects = 0;
        let mut inputs = Some(Vec::new());
        if call.method.is_some() {
            // Only what is certainly a text has the functions of texts. Zero values means that nobody comes here.
            let text = self.value(&call.func, state, &mut lost);
            if !text.is(TEXT) {
                return None;
            }
            inputs = self.inputs_of(&text, state).map(|one| vec![one]);
        }
        let more = self.inputs(&call.args, state, false, &mut effects)?;
        let inputs = inputs.zip(more).map(|(mut inputs, more)| {
            inputs.extend(more);
            inputs
        });
        if inputs.is_none() && !self.is_detailed {
            return None;
        }
        let is_certain = self.functions().is_builtin(root);
        let ask = Ask { work: Work::Library(name), inputs: inputs.as_deref(), is_certain, effects };
        let outcome = self.room.borrow_mut().ask(&ask);
        self.note(call, name, &outcome);
        Some(outcome)
    }

    /// The same for a function that a module gives. What it does besides giving back a value was looked at there.
    fn call_foreign(&self, call: &Call, state: &State) -> Option<Rc<Outcome>> {
        if self.help.imports.as_ref().is_none_or(|imports| imports.is_empty()) {
            return None;
        }
        let What::Foreign(foreign) = self.value(&call.func, state, &mut Vec::new()).what else { return None };
        let mut effects = 0;
        let inputs = self.inputs(&call.args, state, true, &mut effects)?;
        if inputs.is_none() && !self.is_detailed {
            return None;
        }
        let ask = Ask { work: Work::Foreign(&foreign), inputs: inputs.as_deref(), is_certain: true, effects };
        let outcome = self.room.borrow_mut().ask(&ask);
        let name = match &call.func.kind {
            ExprKind::Local(id) => &*self.ast.locals[*id].name,
            ExprKind::Field(_, name, _) => name,
            _ => "",
        };
        self.note(call, name, &outcome);
        Some(outcome)
    }

    fn functions(&self) -> &Functions<'t> {
        self.functions.get_or_init(|| Functions::new(self.ast))
    }

    /// Writes down what the room says about a calculation, also if it didn't run.
    fn note_operator(&self, expr: &Expr, op: Operator, sides: &[&Value], state: &State) {
        if !self.is_detailed || self.help.mode == Mode::Off || sides.iter().any(|side| side.is_none()) {
            return;
        }
        let inputs: Option<Vec<_>> = sides.iter().map(|side| Some(vec![self.input(side, state, 0)?])).collect();
        // A table can have a metatable, unless all of it is known.
        let hidden = inputs.is_none() && sides.iter().any(|side| side.can(TABLE | OTHER));
        let effects = if hidden { effects::HIDDEN } else { 0 };
        let ask = Ask { work: Work::Operator(op), inputs: inputs.as_deref(), is_certain: true, effects };
        let outcome = self.room.borrow_mut().ask(&ask);
        self.write_evaluation(expr.span, op.name(), &outcome);
    }

    fn note(&self, call: &Call, what: &str, outcome: &Rc<Outcome>) {
        let end = call.args.last().map_or(call.name_at(), |arg| arg.span.end);
        self.write_evaluation(Span { start: call.func.span.start, end }, what, outcome);
    }

    fn write_evaluation(&self, span: Span, what: &str, outcome: &Rc<Outcome>) {
        if self.is_detailed {
            let one = Evaluation { span, what: what.to_owned(), outcome: outcome.clone() };
            self.asks.borrow_mut().insert((span.start, span.end), one);
        }
    }

    /// The same for a function of the script.
    fn call_piece(&self, call: &Call, state: &State) -> Option<Rc<Outcome>> {
        // The variables aren't known before the functions had their turns.
        let What::Function(id) = self.value(&call.func, state, &mut Vec::new()).what else { return None };
        let id = id as usize;
        let find = || {
            let piece = self.functions().piece(id)?;
            // Nobody has to look at the arguments for one that will be refused.
            let can_run = piece.operations.iter().all(|name| crate::room::is_known(name));
            (can_run || self.is_detailed).then(|| Rc::new(piece))
        };
        let piece = self.pieces.borrow_mut().entry(id).or_insert_with(find).clone()?;
        let mut effects = 0;
        let inputs = self.inputs(&call.args, state, true, &mut effects)?;
        if inputs.is_none() && !self.is_detailed {
            return None;
        }
        let input = |id: &LocalId| {
            let value = &self.fixed[*id];
            // The rest of a table doesn't matter for a function that only reads some of it.
            self.input(value, state, 0).or_else(|| self.part(value, &piece.fields_of(*id)?, state))
        };
        let known: Option<Vec<Input>> = piece.known.iter().map(input).collect();
        if known.is_none() && !self.is_detailed {
            return None;
        }
        let Some(done) = &self.help.effects else {
            self.wants_functions.set(true);
            return None;
        };
        effects |= done[id];
        let work = Work::Function(&piece, &self.ast.locals, known.as_deref());
        let ask = Ask { work, inputs: inputs.as_deref(), is_certain: true, effects };
        let outcome = self.room.borrow_mut().ask(&ask);
        let name = if let ExprKind::Local(id) = call.func.kind { &*self.ast.locals[id].name } else { "" };
        self.note(call, name, &outcome);
        Some(outcome)
    }

    /// What goes into a call, for each argument all that it can be. Nothing at all if nobody comes here so far, and
    /// nothing in it if something isn't known. `effects` gets what can happen with that.
    #[allow(clippy::option_option)]
    fn inputs(
        &self,
        args: &[Expr],
        state: &State,
        is_own: bool,
        effects: &mut Effects,
    ) -> Option<Option<Vec<Vec<Input>>>> {
        let mut inputs = Some(Vec::with_capacity(args.len()));
        for (at, arg) in args.iter().enumerate() {
            let mut lost = Vec::new();
            if at + 1 == args.len() && arg.is_multi() {
                // How many values come out of it matters.
                let outcome = if let ExprKind::Call(call) = &arg.kind { self.work_out(call, state) } else { None };
                if let Some(Outcome::Known(values)) = outcome.as_deref() {
                    if is_own || values.len() == 1 {
                        let more: Option<Vec<_>> = values.iter().map(|value| self.inputs_of(value, state)).collect();
                        inputs = inputs.zip(more).map(|(mut inputs, more)| {
                            inputs.extend(more);
                            inputs
                        });
                        continue;
                    }
                }
                if self.value(arg, state, &mut lost).is_none() {
                    return None;
                }
                inputs = None;
                continue;
            }
            let (value, input) = if let ExprKind::Table(_) = arg.ungrouped().kind {
                let mut state = state.clone();
                let value = self.make(arg, &mut state, &mut lost);
                let input = self.inputs_of(&value, &state);
                (value, input)
            } else {
                let value = self.value(arg, state, &mut lost);
                let input = self.inputs_of(&value, state);
                (value, input)
            };
            if value.is_none() {
                return None;
            }
            if input.is_none() {
                // A function would be called, and a table can have a metatable.
                *effects |= if value.can(FUNCTION) { effects::UNKNOWN } else { 0 };
                *effects |= if value.can(TABLE | OTHER) { effects::HIDDEN } else { 0 };
            }
            inputs = inputs.zip(input).map(|(mut inputs, input)| {
                inputs.push(input);
                inputs
            });
        }
        Some(inputs)
    }

    /// All that a value can be, if that is only a few.
    fn inputs_of(&self, value: &Value, state: &State) -> Option<Vec<Input>> {
        if value.is(TABLE) {
            return self.input(value, state, 0).map(|one| vec![one]);
        }
        let most = self.room.borrow().bounds().ways;
        Input::each(value, most)
    }

    fn input(&self, value: &Value, state: &State, depth: usize) -> Option<Input> {
        if !value.is(TABLE) {
            return Input::plain(value);
        }
        // A table can be in itself.
        if depth > 5 {
            return None;
        }
        let shape = self.shape(value, state).filter(|shape| shape.rest.is(NILS))?;
        let same = match &value.what {
            What::Site(site) => Some(Same::Site(*site)),
            What::Fixed(shape) => Some(Same::Shape(Rc::as_ptr(shape) as usize)),
            What::Import(import) => Some(Same::Shape(Rc::as_ptr(&import.shape) as usize)),
            _ => None,
        };
        let there = shape.fields.iter().filter(|(_, value)| !value.is(NILS));
        let fields: Option<Vec<_>> =
            there.map(|(key, value)| Some((key.clone(), self.input(value, state, depth + 1)?))).collect();
        Some(Input::Table(same, fields?.into()))
    }

    /// A table that only has these fields.
    fn part(&self, value: &Value, names: &[&str], state: &State) -> Option<Input> {
        let shape = if value.is(TABLE) { self.shape(value, state)? } else { return None };
        let mut fields = Vec::new();
        for name in names {
            let key = Key::Text(name.as_bytes().into());
            match shape.fields.iter().find(|(other, _)| *other == key) {
                Some((_, value)) if value.is(NILS) => {}
                Some((_, value)) => fields.push((key, self.input(value, state, 1)?)),
                None if shape.rest.is(NILS) => {}
                None => return None,
            }
        }
        Some(Input::Table(None, fields.into()))
    }

    /// The value for something that a module gives. Every table and every function is only made once.
    fn imported(&self, gift: &Gift) -> Value {
        let print = match gift {
            Gift::Some(kinds) => return Value::kinds(*kinds),
            Gift::Number(number) => return Value::number(*number),
            Gift::Text(text) => return Value::text((&**text).into()),
            Gift::Module(_) => return Value::ALL,
            Gift::Table(gifts) => gifts.print,
            Gift::Function(snippet) => snippet.print,
        };
        if let Some(value) = self.help.imported.borrow().get(&print) {
            return value.clone();
        }
        let value = match gift {
            Gift::Table(gifts) => {
                let field = |(name, field): &(Name, Field)| (Key::of(name), self.imported(&field.gift));
                let fields = gifts.fields.iter().map(field).collect();
                let rest = if gifts.is_open { Value::ALL } else { Value::kinds(NIL) };
                let shape = Shape { fields, rest }.into();
                Value::new(What::Import(Import { shape, gifts: gifts.clone() }.into()))
            }
            Gift::Function(snippet) => match Foreign::new(snippet) {
                Some(foreign) => Value::new(What::Foreign(foreign.into())),
                None => Value::kinds(FUNCTION),
            },
            _ => Value::ALL,
        };
        self.help.imported.borrow_mut().insert(print, value.clone());
        value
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
            What::Import(import) => Some(&import.shape),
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
        if let Some(value) = self.worked_out(call, 0, state) {
            return value;
        }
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
                        let field = self.help.imports.as_ref().and_then(|all| all.get(&call.func.span.start));
                        if let Some(field) =
                            field.filter(|_| !state.is_doubtful && self.functions().is_builtin("require"))
                        {
                            return self.imported(&field.gift);
                        }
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
                    all = self.calculate(BinOp::Concat, &all, &value);
                    all = self.calculate(BinOp::Concat, &all, &Value::text(text.clone()));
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
                if self.help.mode != Mode::Off && value.is(TEXT | TABLE) {
                    let known = self.inputs_of(&value, state).filter(|inputs| inputs.len() == 1);
                    if let Some(length) = known.and_then(|inputs| self.operate(Operator::One(UnOp::Len), &[inputs])) {
                        return length;
                    }
                }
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
                    _ => {
                        self.note_operator(expr, Operator::Two(*op), &[&one, &other], state);
                        return self.calculate(*op, &one, &other);
                    }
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

/// It is an object of this class or data type of Roblox.
fn left_by_class(value: Value, class: &str) -> Value {
    match &value.what {
        What::Object(known, _) if api().inherits(known, class) => value.only(OTHER),
        // It can't be both. Better to claim nothing.
        What::Object(known, _) if !api().inherits(class, known) => Value::kinds(value.kinds & OTHER),
        _ if !value.can(OTHER) => value.only(OTHER),
        _ => Value::new(What::Object(class.into(), false)),
    }
}

/// Only the function that declares it gives it values, so nobody can do that in the meantime.
fn is_own(local: &Local) -> bool {
    local.writes.iter().all(|place| place.function == local.home)
}

/// The variable at the beginning of `a.b.c`.
fn root_of(target: &Expr) -> Option<LocalId> {
    match &target.kind {
        ExprKind::Local(id) => Some(*id),
        ExprKind::Field(object, ..) | ExprKind::Index(object, _) | ExprKind::Group(object) => root_of(object),
        _ => None,
    }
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
