//! Which texts have to be one of the names that the game knows.
//!
//! After `if not table.find(maps, name) then return end`, the name is one of the maps, whoever sent it. The same holds
//! after `if not Maps.has(name)`, if a yes from `has` says so. Whether it does is up to the function, which can be in
//! another script. So what is worked out here has conditions: "the text is one of the game's names if this call only
//! says yes to those". [`crate::game`] looks at the functions and decides.
//!
//! It follows the paths ([`crate::paths`]), like the other analyses. When in doubt, nothing is proven.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use crate::ast::{Ast, BinOp, Call, Expr, ExprKind, Local, LocalId, LocalKind, Stat, StatKind, UnOp};
use crate::budget::{self, Steps};
use crate::paths::{Code, Given, Paths, Way};
use crate::told::{answers, tells, Fact};

/// One thing that is enough to know that a text is one of the game's names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Atom {
    /// It is in something that this parameter brings, unless that comes from the player as well.
    In(u32),
    /// This call said yes to it. The call is known by [`Call::name_at`], and the arguments count from 1.
    Asked { call: u32, argument: u32 },
}

/// Each of the lists needs one thing in it to be so. With no lists, it is certain.
pub type Proof = Vec<Vec<Atom>>;

/// A place where a variable is read, or a field of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Where the name of the variable starts, in bytes.
    pub at: u32,
    pub field: Option<Box<str>>,
    pub proof: Proof,
}

/// What a yes from a function says about a parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct Yes {
    /// Where the function starts, in bytes.
    pub function: u32,
    pub variable: u32,
    pub proof: Proof,
}

#[derive(Default, Debug)]
pub struct Proofs {
    /// From top to bottom.
    pub places: Vec<Place>,
    pub yes: Vec<Yes>,
}

/// A variable, and one of its fields as one more than its number, or 0 for the variable itself.
type Key = (u32, u32);
type Shared = Rc<Proof>;
type Facts = Vec<(Key, Shared)>;

/// What follows if a variable counts as true.
#[derive(Clone, PartialEq)]
enum Truth {
    /// It is nil or false.
    Never,
    When(Rc<Facts>),
}

/// What is proven at a place. Both lists are sorted.
#[derive(Clone, Default, PartialEq)]
struct Known {
    names: Facts,
    truths: Vec<(u32, Truth)>,
}
type State = Rc<Known>;

/// Going around loops more often than this doesn't happen in code that people write.
const ROUNDS: usize = 20;
/// The most conditions, and the most ways to fulfil each.
const MOST: usize = 8;
/// How far values and lists are followed.
const FAR: u32 = 10;

impl Proofs {
    pub fn new(ast: &Ast, open: &Paths) -> Self {
        let (paths, code) = Paths::with_code(ast);
        budget::between();
        let walk = Walk::new(ast, &paths, &code, open);
        let result = walk.all();
        budget::between();
        result
    }

    /// What is proven about the variable that is read here, or about a field of it.
    pub fn at(&self, at: u32, field: Option<&str>) -> Option<&Proof> {
        let first = self.places.partition_point(|place| place.at < at);
        let mut here = self.places[first..].iter().take_while(|place| place.at == at);
        here.find(|place| place.field.as_deref() == field).map(|place| &place.proof)
    }
}

/// Whether two proofs both hold: the conditions of both.
fn both(one: &Shared, other: &Shared) -> Option<Shared> {
    if one == other || other.is_empty() {
        return Some(one.clone());
    } else if one.is_empty() {
        return Some(other.clone());
    }
    let all = tidy(one.iter().chain(&**other).cloned().collect());
    (all.len() <= MOST).then(|| Rc::new(all))
}

/// Two proofs of the same thing: one of them is enough.
fn either(one: &Shared, other: &Shared) -> Shared {
    if one == other || one.is_empty() {
        return one.clone();
    } else if other.is_empty() {
        return other.clone();
    }
    let mut all = Vec::new();
    for a in &**one {
        for b in &**other {
            let mut atoms: Vec<Atom> = a.iter().chain(b).copied().collect();
            atoms.sort_unstable();
            atoms.dedup();
            all.push(atoms);
        }
    }
    let all = tidy(all);
    // The first one is enough by itself.
    if all.len() > MOST || all.iter().any(|atoms| atoms.len() > MOST) {
        one.clone()
    } else {
        Rc::new(all)
    }
}

/// Leaves out conditions that follow from others.
fn tidy(mut all: Proof) -> Proof {
    all.sort_unstable();
    all.dedup();
    let follows = |atoms: &Vec<Atom>| {
        all.iter().any(|other| other.len() < atoms.len() && other.iter().all(|atom| atoms.contains(atom)))
    };
    let keep: Vec<bool> = all.iter().map(|atoms| !follows(atoms)).collect();
    let mut keep = keep.into_iter();
    all.retain(|_| keep.next() == Some(true));
    all
}

/// One of these is so, but nobody knows which.
fn meet(one: &Facts, other: &Facts) -> Facts {
    let find = |key: &Key| other.binary_search_by_key(key, |(key, _)| *key).ok().map(|at| &other[at].1);
    one.iter().filter_map(|(key, proof)| Some((*key, both(proof, find(key)?)?))).collect()
}

/// All of these are so.
fn add(all: &mut Facts, more: &Facts) {
    for (key, proof) in more {
        match all.binary_search_by_key(key, |(key, _)| *key) {
            Ok(at) => all[at].1 = either(&all[at].1, proof),
            Err(at) => all.insert(at, (*key, proof.clone())),
        }
    }
}

fn set_truth(truths: &mut Vec<(u32, Truth)>, variable: u32, truth: Option<Truth>) {
    let place = truths.binary_search_by_key(&variable, |(id, _)| *id);
    match (place, truth) {
        (Ok(at), Some(truth)) => truths[at].1 = truth,
        (Ok(at), None) => _ = truths.remove(at),
        (Err(at), Some(truth)) => truths.insert(at, (variable, truth)),
        (Err(_), None) => {}
    }
}

fn join(one: &State, other: &State) -> State {
    if Rc::ptr_eq(one, other) || one == other {
        return one.clone();
    }
    let mut truths = Vec::new();
    for (variable, truth) in &one.truths {
        let Ok(at) = other.truths.binary_search_by_key(variable, |(id, _)| *id) else { continue };
        let truth = match (truth, &other.truths[at].1) {
            (Truth::Never, truth) | (truth, Truth::Never) => truth.clone(),
            (Truth::When(one), Truth::When(other)) => Truth::When(Rc::new(meet(one, other))),
        };
        truths.push((*variable, truth));
    }
    Rc::new(Known { names: meet(&one.names, &other.names), truths })
}

struct Walk<'t> {
    ast: &'t Ast,
    paths: &'t Paths,
    code: &'t Code<'t>,
    /// The same paths, with the ways that are really open.
    open: &'t Paths,
    /// For each variable, its first change, and whether there are more.
    changes: Vec<Option<(usize, bool)>>,
    /// Where a part of something is used, which stops with an error if it isn't there: the end of it in bytes, the
    /// function, and the thing. From top to bottom.
    needs: Vec<(u32, u32, &'t Expr)>,
    /// Another function gives it a value at a time that nobody knows.
    escapes: Vec<bool>,
    /// Something depends on whether it counts as true.
    is_asked: Vec<bool>,
    fields: Vec<&'t str>,
    field_numbers: std::collections::HashMap<&'t str, u32>,
    /// The names of the fields that the script writes, and the variables with "x[key] = value".
    written: (HashSet<&'t str>, HashSet<LocalId>),
    /// Whether anything was proven about each variable somewhere.
    is_found: RefCell<Vec<bool>>,
    steps: Steps,
}

impl<'t> Walk<'t> {
    fn new(ast: &'t Ast, paths: &'t Paths, code: &'t Code<'t>, open: &'t Paths) -> Self {
        let mut changes: Vec<Option<(usize, bool)>> = vec![None; ast.locals.len()];
        for (number, change) in paths.changes.iter().enumerate() {
            let first = &mut changes[change.variable as usize];
            *first = Some(first.map_or((number, false), |(first, _)| (first, true)));
        }
        let mut is_asked = vec![false; ast.locals.len()];
        let mut ask = |expr: &Expr| {
            expr.walk(&mut |expr| {
                if let ExprKind::Local(id) = expr.kind {
                    is_asked[id] = true;
                }
            });
        };
        for said in &code.said {
            if matches!(said.kind, ExprKind::Local(_) | ExprKind::Binary(..)) {
                ask(said);
            }
        }
        code.returns.iter().filter_map(|(_, values)| values.first()).for_each(|value| {
            if !matches!(value.ungrouped().kind, ExprKind::Call(_) | ExprKind::Table(_) | ExprKind::Function(_)) {
                ask(value);
            }
        });
        let Uses { needs, written } = uses(ast, paths, code);
        needs.iter().for_each(|(_, _, thing)| ask(thing));
        let escapes = |local: &Local| local.writes.iter().any(|place| place.function != local.home);
        let mut walk = Self {
            ast,
            paths,
            code,
            open,
            changes,
            needs,
            escapes: ast.locals.iter().map(escapes).collect(),
            is_asked,
            fields: Vec::new(),
            field_numbers: Default::default(),
            written,
            is_found: RefCell::new(vec![false; ast.locals.len()]),
            steps: Steps::default(),
        };
        walk.find_fields();
        walk
    }

    /// Gives a number to each field that is asked about, as in "isMap(request.map)".
    fn find_fields(&mut self) {
        let mut names: Vec<&'t str> = Vec::new();
        let mut look = |expr: &'t Expr| {
            expr.walk(&mut |expr| {
                if let ExprKind::Field(object, name, _) = &expr.kind {
                    if matches!(object.kind, ExprKind::Local(_)) {
                        names.push(name);
                    }
                }
            });
        };
        self.code.said.iter().for_each(|said| look(said));
        for name in names {
            let next = self.fields.len() as u32 + 1;
            if *self.field_numbers.entry(name).or_insert(next) == next {
                self.fields.push(name);
            }
        }
    }

    /// The variable or the field that is followed under this name.
    fn key(&self, expr: &Expr) -> Option<Key> {
        match &expr.ungrouped().kind {
            ExprKind::Local(id) => (!self.escapes[*id]).then_some((*id as u32, 0)),
            ExprKind::Field(object, name, _) => {
                let ExprKind::Local(id) = object.kind else { return None };
                let field = *self.field_numbers.get(&**name)?;
                let (names, variables) = &self.written;
                let is_fixed = !self.escapes[id] && !names.contains(&**name) && !variables.contains(&id);
                is_fixed.then_some((id as u32, field))
            }
            _ => None,
        }
    }

    /// The parameter that brings a list, if one does. What a function of the game gives is the game's own.
    fn origin(&self, expr: &Expr, far: u32) -> Option<u32> {
        self.steps.tick();
        if far == FAR {
            return None;
        }
        let far = far + 1;
        match &expr.kind {
            ExprKind::Group(inner) | ExprKind::Field(inner, ..) | ExprKind::Index(inner, _) => self.origin(inner, far),
            ExprKind::Local(id) => self.origin_of(*id, far),
            ExprKind::Binary(_, a, b) => self.origin(a, far).or_else(|| self.origin(b, far)),
            ExprKind::IfElse(parts) => self.origin(&parts[1], far).or_else(|| self.origin(&parts[2], far)),
            ExprKind::Interp(_, values) => values.iter().find_map(|value| self.origin(value, far)),
            ExprKind::Call(call) if keeps(call) => {
                let object = call.method.as_ref().and_then(|_| self.origin(&call.func, far));
                object.or_else(|| call.args.iter().find_map(|arg| self.origin(arg, far)))
            }
            _ => None,
        }
    }

    fn origin_of(&self, id: LocalId, far: u32) -> Option<u32> {
        if self.ast.locals[id].kind == LocalKind::Parameter {
            return Some(id as u32);
        }
        let (number, _) = self.changes[id]?;
        match self.code.given[number] {
            Given::Value(value) => self.origin(value, far),
            Given::Looped | Given::Unknown if far < FAR => {
                let sources = self.paths.sources_of(&self.paths.changes[number]);
                sources.iter().find_map(|source| self.origin_of(*source as usize, far + 1))
            }
            _ => None,
        }
    }

    /// Being found in this list, or being the same as a part of it.
    fn found_in(&self, key: Key, list: &Expr) -> Option<Shared> {
        match self.origin(list, 0) {
            // In a list that is made of the text itself.
            Some(variable) if variable == key.0 => None,
            Some(variable) => Some(Rc::new(vec![vec![Atom::In(variable)]])),
            None => Some(Shared::default()),
        }
    }

    /// What follows from an answer, or nothing if there can't be such an answer.
    fn proves(&self, expr: &Expr, answer: bool, state: &Known) -> Option<Facts> {
        self.steps.tick();
        let mut all = Facts::new();
        match &expr.kind {
            ExprKind::Group(inner) | ExprKind::Let(_, inner) => return self.proves(inner, answer, state),
            ExprKind::Unary(UnOp::Not, inner) => return self.proves(inner, !answer, state),
            ExprKind::Nil | ExprKind::Bool(false) => return (!answer).then_some(all),
            ExprKind::Bool(true)
            | ExprKind::Number(_)
            | ExprKind::Str(_)
            | ExprKind::Table(_)
            | ExprKind::Function(_)
            | ExprKind::Interp(..) => return answer.then_some(all),
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                // The answer that "a" needs before anybody looks at "b".
                let goes_on = *op == BinOp::And;
                let late = self.proves(a, goes_on, state).and_then(|mut first| {
                    add(&mut first, &self.proves(b, answer, state)?);
                    Some(first)
                });
                if answer == goes_on {
                    return late;
                }
                return one_of(self.proves(a, answer, state), late);
            }
            ExprKind::IfElse(parts) => {
                let [cond, yes, no] = &**parts;
                let branch = |is: bool, value: &Expr| {
                    let mut first = self.proves(cond, is, state)?;
                    add(&mut first, &self.proves(value, answer, state)?);
                    Some(first)
                };
                return one_of(branch(true, yes), branch(false, no));
            }
            ExprKind::Local(id) if answer => {
                if let Ok(at) = state.truths.binary_search_by_key(&(*id as u32), |(id, _)| *id) {
                    match &state.truths[at].1 {
                        Truth::Never => return None,
                        Truth::When(facts) => all.extend(facts.iter().cloned()),
                    }
                }
            }
            // "data.items[id] == true"
            ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) if answer == (*op == BinOp::Eq) => {
                for (one, other) in [(a, b), (b, a)] {
                    let is_true = matches!(other.ungrouped().kind, ExprKind::Bool(true) | ExprKind::Number(_));
                    if is_true && one.ungrouped().place().is_some() {
                        add(&mut all, &self.proves(one, true, state).unwrap_or_default());
                    }
                }
            }
            _ => {}
        }
        if let Some((call, true)) = answers(expr, answer) {
            self.asked(call, &mut all);
        }
        tells(expr, answer, &mut |subject, fact| {
            let Some(key) = self.key(subject) else { return };
            let proof = match fact {
                // Nil and false aren't texts.
                Fact::True(false) | Fact::There(false) => Some(Shared::default()),
                Fact::Member(list, true) | Fact::Listed(list, true) => self.found_in(key, list),
                Fact::Equal(other, true) => match &other.kind {
                    ExprKind::Str(_) | ExprKind::Number(_) | ExprKind::Bool(_) => Some(Shared::default()),
                    // Two texts that both come from somewhere else.
                    ExprKind::Local(id) if self.ast.locals[*id].kind == LocalKind::Parameter => None,
                    _ if other.place().is_some() => self.found_in(key, other),
                    _ => None,
                },
                _ => None,
            };
            if let Some(proof) = proof {
                add(&mut all, &vec![(key, proof)]);
            }
        });
        Some(all)
    }

    /// The call said yes to each of its arguments.
    fn asked(&self, call: &Call, all: &mut Facts) {
        let is_find = matches!(&call.func.kind, ExprKind::Field(library, name, _)
            if &**name == "find" && matches!(&library.kind, ExprKind::Global(library) if &**library == "table"));
        if !call.has_name() || is_find {
            return;
        }
        for (argument, value) in (1..).zip(&call.args) {
            if let Some(key) = self.key(value) {
                add(all, &vec![(key, Rc::new(vec![vec![Atom::Asked { call: call.name_at(), argument }]]))]);
            }
        }
    }

    /// Whether a value can only be one of the game's names, or no text at all.
    fn proof_of(&self, value: &Expr, state: &Known) -> Option<Shared> {
        self.steps.tick();
        // What holds for a part of the value, once its condition had this answer. Nothing if it never gets there.
        let part = |cond: &Expr, answer: bool, value: &Expr| -> Option<Option<Shared>> {
            let mut state = state.clone();
            let facts = self.proves(cond, answer, &state)?;
            add(&mut state.names, &facts);
            Some(self.proof_of(value, &state))
        };
        let of_both = |one: Option<Option<Shared>>, other: Option<Option<Shared>>| match (one, other) {
            (Some(one), Some(other)) => both(&one?, &other?),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => Some(Shared::default()),
        };
        match &value.kind {
            ExprKind::Nil | ExprKind::Bool(_) | ExprKind::Number(_) | ExprKind::Str(_) => Some(Shared::default()),
            ExprKind::Group(inner) => self.proof_of(inner, state),
            ExprKind::Local(_) | ExprKind::Field(..) => {
                let key = self.key(value)?;
                let at = state.names.binary_search_by_key(&key, |(key, _)| *key).ok()?;
                Some(state.names[at].1.clone())
            }
            // If "a" isn't true, it is nil or false.
            ExprKind::Binary(BinOp::And, a, b) => part(a, true, b).unwrap_or_else(|| Some(Shared::default())),
            ExprKind::Binary(BinOp::Or, a, b) => of_both(part(a, true, a), part(a, false, b)),
            ExprKind::IfElse(parts) => {
                let [cond, yes, no] = &**parts;
                of_both(part(cond, true, yes), part(cond, false, no))
            }
            _ => None,
        }
    }

    fn change(&self, state: &mut State, number: usize) {
        let variable = self.paths.changes[number].variable;
        let id = variable as usize;
        // A parameter has a value before the first change.
        let is_single =
            self.changes[id].is_some_and(|(_, has_more)| !has_more) && self.ast.locals[id].kind != LocalKind::Parameter;
        let given = self.code.given[number];
        // A value that the script writes down is only interesting next to others.
        let proof = match given {
            _ if self.escapes[id] => None,
            Given::Value(value) => {
                let is_plain = matches!(value.kind, ExprKind::Nil | ExprKind::Number(_) | ExprKind::Str(_));
                if is_single && is_plain {
                    None
                } else {
                    self.proof_of(value, state)
                }
            }
            Given::Nothing | Given::Missing if !is_single => Some(Shared::default()),
            _ => None,
        };
        let truth = match given {
            _ if self.escapes[id] || !self.is_asked[id] => None,
            Given::Nothing | Given::Missing => Some(Truth::Never),
            Given::Value(value) => match self.proves(value, true, state) {
                None => Some(Truth::Never),
                Some(mut facts) => {
                    // Whoever finds it true later knows that a run came past here.
                    if !is_single {
                        add(&mut facts, &state.names);
                    }
                    facts.retain(|((other, _), _)| *other != variable);
                    Some(Truth::When(Rc::new(facts)))
                }
            },
            _ => None,
        };
        let truth = truth.filter(|truth| !is_single || !matches!(truth, Truth::When(facts) if facts.is_empty()));
        let is_about = |facts: &Facts| facts.iter().any(|((id, _), _)| *id == variable);
        let is_known = is_about(&state.names)
            || state
                .truths
                .iter()
                .any(|(id, truth)| *id == variable || matches!(truth, Truth::When(facts) if is_about(facts)));
        if !is_known && proof.is_none() && truth.is_none() {
            return;
        }
        let state = Rc::make_mut(state);
        if is_known {
            state.names.retain(|((id, _), _)| *id != variable);
            for (_, truth) in &mut state.truths {
                if let Truth::When(facts) = truth {
                    if is_about(facts) {
                        Rc::make_mut(facts).retain(|((id, _), _)| *id != variable);
                    }
                }
            }
        }
        if let Some(proof) = proof {
            self.is_found.borrow_mut()[id] = true;
            add(&mut state.names, &vec![((variable, 0), proof)]);
        }
        set_truth(&mut state.truths, variable, truth);
    }

    /// Goes through a part of a spot.
    fn go(&self, function: u32, state: &mut State, first: u32, last: u32) {
        let since = self.paths.changes.partition_point(|change| change.end < first);
        // It belongs to where it ends, and not to a spot that begins there.
        let mut need = self.needs.partition_point(|(end, ..)| *end <= first);
        let mut use_until = |state: &mut State, until: u32| {
            while let Some((_, owner, thing)) = self.needs.get(need).filter(|(end, ..)| *end <= until) {
                need += 1;
                if *owner == function {
                    self.learn(state, &self.proves(thing, true, state).unwrap_or_default());
                }
            }
        };
        for (number, change) in self.paths.changes.iter().enumerate().skip(since) {
            if change.end >= last {
                break;
            }
            self.steps.tick();
            if change.function == function {
                use_until(state, change.end);
                self.change(state, number);
            }
        }
        use_until(state, last);
    }

    fn learn(&self, state: &mut State, facts: &Facts) {
        let is_known = |(key, proof): &(Key, Shared)| {
            let at = state.names.binary_search_by_key(key, |(key, _)| *key);
            at.is_ok_and(|at| state.names[at].1.is_empty() || state.names[at].1 == *proof)
        };
        if !facts.iter().all(is_known) {
            let mut is_found = self.is_found.borrow_mut();
            facts.iter().for_each(|((variable, _), _)| is_found[*variable as usize] = true);
            add(&mut Rc::make_mut(state).names, facts);
        }
    }

    fn answer(&self, before: &State, way: &Way) -> State {
        let mut state = before.clone();
        let Some((test, answer)) = way.when() else { return state };
        let asked = self.paths.tests[test].start;
        for number in self.paths.said_after(test, answer) {
            let said = &self.paths.said[number];
            let expr = self.code.said[number];
            // What a variable that was asked about stands for is known already.
            let is_old = said.start < asked;
            if is_old && matches!(expr.kind, ExprKind::Local(_)) {
                continue;
            }
            let Some(mut facts) = self.proves(expr, said.is, &state) else { continue };
            if is_old {
                facts.retain(|((variable, _), _)| !self.paths.is_changed(*variable, said.end, asked));
            }
            self.learn(&mut state, &facts);
        }
        state
    }

    /// Follows one function. Gives what holds where each spot begins, or nothing if it takes too long.
    fn function(&self, number: u32, start: State) -> Option<Vec<Option<State>>> {
        let route = &self.paths.functions[number as usize];
        let ways: Vec<Way> =
            self.paths.numbered_ways(number).filter(|(way, _)| self.open.open[*way]).map(|(_, way)| *way).collect();
        let count = (route.last - route.first) as usize;
        let (mut starts, mut ends): (Vec<Option<State>>, Vec<Option<State>>) = (vec![None; count], vec![None; count]);
        let has_loop = ways.iter().any(Way::is_back);
        for _ in 0..ROUNDS {
            let (mut is_done, mut next) = (true, 0);
            for spot in route.first..route.last {
                let mut state = (spot == route.first).then(|| start.clone());
                while let Some(way) = ways.get(next).filter(|way| way.to == spot) {
                    next += 1;
                    self.steps.tick();
                    let Some(end) = &ends[(way.from - route.first) as usize] else { continue };
                    let after = self.answer(end, way);
                    state = Some(state.map_or_else(|| after.clone(), |before| join(&before, &after)));
                }
                let at = (spot - route.first) as usize;
                starts[at].clone_from(&state);
                if let Some(end) = &mut state {
                    self.go(number, end, self.paths.spots[spot as usize].at, self.paths.end_of(spot, number));
                }
                is_done = is_done && ends[at] == state;
                ends[at] = state;
            }
            if is_done || !has_loop {
                return Some(starts);
            }
        }
        None
    }

    /// What holds right before a place.
    fn state_at(&self, states: &[Option<State>], function: u32, at: u32) -> Option<State> {
        let spot = self.paths.spot_at(at, function);
        let mut state = states[spot as usize].clone()?;
        self.go(function, &mut state, self.paths.spots[spot as usize].at, at);
        Some(state)
    }

    /// What a function knows when it runs later on: only about variables that never get another value.
    fn inside(&self, state: &State) -> State {
        let stays = |variable: u32| {
            let local = &self.ast.locals[variable as usize];
            !local.assigned()
        };
        let kept = |facts: &Facts| facts.iter().filter(|((id, _), _)| stays(*id)).cloned().collect::<Facts>();
        let truth = |truth: &Truth| match truth {
            Truth::Never => Truth::Never,
            Truth::When(facts) => Truth::When(Rc::new(kept(facts))),
        };
        let truths = state.truths.iter().filter(|(id, _)| stays(*id));
        Rc::new(Known { names: kept(&state.names), truths: truths.map(|(id, when)| (*id, truth(when))).collect() })
    }

    fn all(&self) -> Proofs {
        let mut states: Vec<Option<State>> = vec![None; self.paths.spots.len()];
        let nothing = State::default();
        for (number, route) in (0..).zip(&self.paths.functions) {
            let start = if number == 0 {
                nothing.clone()
            } else {
                let before = self.state_at(&states, route.parent, route.start).unwrap_or_else(|| nothing.clone());
                if *before == *nothing || route.in_place {
                    before
                } else {
                    self.inside(&before)
                }
            };
            if let Some(found) = self.function(number, start) {
                states[route.first as usize..route.last as usize].clone_from_slice(&found);
            }
        }
        let yes = self.yes(&states);
        let is_found = self.is_found.borrow().clone();
        let mut places = Vec::new();
        for (id, local) in self.ast.locals.iter().enumerate().filter(|(id, _)| is_found[*id]) {
            for read in local.reads.iter().filter(|read| !read.in_type) {
                self.steps.tick();
                let at = read.span.start;
                let Some(state) = self.state_at(&states, self.paths.function_at(at), at) else { continue };
                for ((variable, field), proof) in &state.names {
                    if *variable == id as u32 {
                        let field = field.checked_sub(1).map(|at| self.fields[at as usize].into());
                        places.push(Place { at, field, proof: (**proof).clone() });
                    }
                }
            }
        }
        places.sort_by_key(|place| place.at);
        Proofs { places, yes }
    }

    /// What it says about the parameters of each function if it gives back something that counts as true.
    fn yes(&self, states: &[Option<State>]) -> Vec<Yes> {
        let mut found: Vec<Option<Facts>> = vec![None; self.paths.functions.len()];
        for (spot, values) in &self.code.returns {
            let Some(value) = values.first() else { continue };
            let function = self.paths.function_at(value.span.start);
            // Nobody comes here.
            let Some(mut state) = states[*spot as usize].clone() else { continue };
            self.go(function, &mut state, self.paths.spots[*spot as usize].at, value.span.end);
            let Some(mut facts) = self.proves(value, true, &state) else { continue };
            add(&mut facts, &state.names);
            let all = &mut found[function as usize];
            *all = Some(all.as_ref().map_or_else(|| facts.clone(), |all| meet(all, &facts)));
        }
        if found.iter().flatten().all(Vec::is_empty) {
            return Vec::new();
        }
        let mut yes = Vec::new();
        for (route, facts) in self.paths.functions.iter().zip(found) {
            for ((variable, field), proof) in facts.into_iter().flatten() {
                // The caller only knows what it gave.
                let local = &self.ast.locals[variable as usize];
                let is_param = local.kind == LocalKind::Parameter && local.home == route.id as usize;
                if is_param && field == 0 && !local.assigned() {
                    yes.push(Yes { function: route.start, variable, proof: (*proof).clone() });
                }
            }
        }
        yes
    }
}

/// What has to be known about the whole script before anything is followed.
struct Uses<'t> {
    /// See [`Walk::needs`] and [`Walk::written`].
    needs: Vec<(u32, u32, &'t Expr)>,
    written: (HashSet<&'t str>, HashSet<LocalId>),
}

fn uses<'t>(ast: &'t Ast, paths: &Paths, code: &Code<'t>) -> Uses<'t> {
    // The variables that can stand for something that was found under a name.
    let mut is_found = vec![false; ast.locals.len()];
    for (change, given) in paths.changes.iter().zip(&code.given) {
        let Given::Value(value) = given else { continue };
        is_found[change.variable as usize] |= match &value.ungrouped().kind {
            ExprKind::Index(_, key) => key.place().is_some(),
            ExprKind::Call(call) => call.args.iter().any(|arg| arg.place().is_some()),
            ExprKind::IfElse(_) | ExprKind::Binary(BinOp::And | BinOp::Or, ..) => true,
            _ => false,
        };
    }
    let (mut needs, mut names, mut variables) = (Vec::new(), HashSet::new(), HashSet::new());
    let on_expr = &mut |expr: &'t Expr| {
        let thing = match &expr.kind {
            ExprKind::Field(thing, ..) | ExprKind::Index(thing, _) => thing,
            ExprKind::Call(call) if call.method.is_some() => &call.func,
            _ => return,
        };
        let can_say = match &thing.ungrouped().kind {
            ExprKind::Local(id) => is_found[*id],
            ExprKind::Index(_, key) => key.place().is_some(),
            _ => false,
        };
        if can_say {
            needs.push((expr.span.end, paths.function_at(expr.span.start), thing));
        }
    };
    let on_stat = &mut |stat: &'t Stat| {
        let targets = match &stat.kind {
            StatKind::Assign { targets, .. } => &targets[..],
            StatKind::Compound { target, .. } | StatKind::Function { target, .. } => std::slice::from_ref(target),
            _ => return,
        };
        for target in targets {
            match &target.kind {
                ExprKind::Field(_, name, _) => _ = names.insert(&**name),
                ExprKind::Index(object, _) => {
                    if let ExprKind::Local(id) = object.kind {
                        variables.insert(id);
                    }
                }
                _ => {}
            }
        }
    };
    ast.main.body.walk(on_stat, on_expr);
    needs.sort_by_key(|(end, ..)| *end);
    Uses { needs, written: (names, variables) }
}

/// Either of them happened. Nothing means that it can't.
fn one_of(one: Option<Facts>, other: Option<Facts>) -> Option<Facts> {
    match (one, other) {
        (Some(one), Some(other)) => Some(meet(&one, &other)),
        (one, other) => one.or(other),
    }
}

/// Whether a part of what goes in comes out again: "text:split(" ")", "ipairs(list)".
fn keeps(call: &Call) -> bool {
    match (&call.method, &call.func.kind) {
        (Some((name, _)), _) => {
            matches!(&**name, "split" | "lower" | "upper" | "sub" | "gsub" | "match" | "gmatch" | "format" | "rep")
        }
        (None, ExprKind::Field(library, ..)) => {
            matches!(&library.kind, ExprKind::Global(name) if matches!(&**name, "string" | "table" | "utf8"))
        }
        (None, ExprKind::Global(name)) => {
            matches!(&**name, "tostring" | "ipairs" | "pairs" | "next" | "unpack" | "select")
        }
        _ => false,
    }
}
