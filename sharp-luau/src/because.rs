//! Why a value is what it is, as a list of places with one short sentence each: "'b' is 20 from here on".
//!
//! Nothing of this is kept while a script is looked at. Only once there is something to report, this goes back from the
//! place to wherever the value comes from. So it costs nothing for all the scripts that are fine.

use std::collections::HashSet;

use crate::ast::*;
use crate::flow::{Details, Flow};
use crate::gives::{Field, Gift, Name};
use crate::parser::Parsed;
use crate::paths::{Given, Paths};
use crate::possible::*;
use crate::told::tells;

/// One place that says something about a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    /// In bytes.
    pub at: u32,
    pub says: String,
    /// The number of the script and the line, if it is in another script. Then `at` is where this one uses it.
    pub there: Option<(usize, u32)>,
}

/// So many of the last reasons are shown, and the first one.
const LAST: usize = 5;
/// More than this isn't looked for.
const MOST: usize = 60;
/// So many calls of a function, or places where it returns, are shown.
const EACH: usize = 3;

/// Looks for the reasons in one script.
pub struct Because<'t> {
    ast: &'t Ast,
    flow: &'t Flow,
    paths: &'t Paths,
    details: Details<'t>,
    /// By the number in the tree.
    functions: Vec<Option<&'t Function>>,
    calls: Vec<(LocalId, &'t Expr)>,
    /// Fields that get a value, with the names and the places after the statement.
    writes: Vec<(&'t Expr, u32)>,
}

/// The reasons for what a variable, a field or something that is made of them can be.
pub fn because(parsed: &Parsed, expr: &Expr) -> Vec<Reason> {
    Because::new(parsed).of(expr)
}

#[derive(Default)]
struct Found {
    reasons: Vec<Reason>,
    /// Some of it is only so because of what the calls of a function give to it.
    is_from_calls: bool,
    /// The functions with a check that it is only so because of.
    checked_in: Vec<u32>,
    seen: HashSet<(u8, u32)>,
}

impl Found {
    fn add(&mut self, at: u32, says: String) {
        let reason = Reason { at, says, there: None };
        if !self.reasons.contains(&reason) {
            self.reasons.push(reason);
        }
    }
    /// Whether this is new. What was already looked at has its reasons in the list, or gets them.
    fn is_new(&mut self, kind: u8, at: u32) -> bool {
        self.seen.len() < MOST && self.seen.insert((kind, at))
    }
}

impl<'t> Because<'t> {
    pub fn new(parsed: &'t Parsed) -> Self {
        let (ast, flow) = (&parsed.ast, parsed.flow());
        let functions = ast.functions();
        let (mut calls, mut writes) = (Vec::new(), Vec::new());
        ast.main.body.walk(
            &mut |stat| match &stat.kind {
                StatKind::Function { target, .. } => writes.push((target, stat.span.end)),
                StatKind::Assign { targets, .. } => {
                    writes.extend(targets.iter().map(|target| (target, stat.span.end)));
                }
                StatKind::Compound { target, .. } => writes.push((target, stat.span.end)),
                _ => {}
            },
            &mut |expr| match &expr.kind {
                ExprKind::Call(call) if call.method.is_none() => {
                    if let ExprKind::Local(id) = call.func.kind {
                        calls.push((id, expr));
                    }
                }
                _ => {}
            },
        );
        writes.retain(|(target, _)| matches!(target.kind, ExprKind::Field(..) | ExprKind::Index(..)));
        Self { ast, flow, paths: &flow.paths, details: flow.details(ast), functions, calls, writes }
    }

    /// Whether it is so whatever the calls of this function give to it and whatever it checked before.
    pub fn is_by_itself(&self, expr: &Expr) -> bool {
        let mut found = Found::default();
        self.value(expr, &mut found);
        !found.is_from_calls && !found.checked_in.contains(&self.paths.function_at(expr.span.start))
    }

    pub fn of(&self, expr: &Expr) -> Vec<Reason> {
        let mut found = Found::default();
        self.value(expr, &mut found);
        let mut reasons = found.reasons;
        if reasons.len() > LAST + 1 {
            reasons.drain(1..reasons.len() - LAST);
        }
        reasons
    }

    fn name(&self, id: LocalId) -> &str {
        &self.ast.locals[id].name
    }

    /// What is known about an expression by itself.
    fn known(&self, expr: &Expr) -> Option<Value> {
        Some(match &expr.kind {
            ExprKind::Nil => Value::kinds(NIL),
            ExprKind::Bool(is) => Value::bool(*is),
            ExprKind::Number(number) => Value::number(*number),
            ExprKind::Str(text) => Value::text(text.clone()),
            ExprKind::Group(inner) => return self.known(inner),
            _ => return self.flow.value(expr).filter(|value| !value.is_any()).cloned(),
        })
    }

    fn value(&self, expr: &Expr, found: &mut Found) {
        match &expr.kind {
            ExprKind::Local(id) => self.variable(*id, expr.span.start, found),
            ExprKind::Field(..) | ExprKind::Index(..) => self.field(expr, found),
            ExprKind::Group(inner) | ExprKind::Let(_, inner) | ExprKind::Unary(_, inner) => self.value(inner, found),
            ExprKind::Binary(_, a, b) => {
                self.value(a, found);
                self.value(b, found);
            }
            ExprKind::IfElse(parts) => parts.iter().for_each(|part| self.value(part, found)),
            ExprKind::Interp(_, values) => values.iter().for_each(|value| self.value(value, found)),
            ExprKind::Call(call) if self.flow.is_worked_out(expr) => self.worked_out(expr, call, found),
            ExprKind::Call(call) => self.result(call, 0, found),
            _ => {}
        }
    }

    /// A call that the interpreter tried with these very arguments.
    fn worked_out(&self, expr: &Expr, call: &Call, found: &mut Found) {
        let gives = self.flow.value(expr).unwrap_or(&Value::ALL).clone().given();
        call.args.iter().for_each(|arg| self.value(arg, found));
        let name = match (&call.method, &call.func.kind) {
            (Some((name, _)), _) => {
                self.value(&call.func, found);
                format!(":{name}")
            }
            (None, ExprKind::Local(id)) => {
                // If it only ever returns one thing, the place of that says more than the call.
                let returns = self.function_of(*id).map(|function| self.returns_of(function.id).take(2).count());
                if returns.is_some_and(|count| count < 2) {
                    self.result(call, 0, found);
                }
                if returns == Some(0) && gives.is(NIL) {
                    return;
                }
                self.name(*id).into()
            }
            (None, ExprKind::Global(name)) => name.to_string(),
            (None, ExprKind::Field(object, name, _)) if !matches!(object.kind, ExprKind::Global(_)) => {
                self.value(&call.func, found);
                name.to_string()
            }
            (None, ExprKind::Field(library, name, _)) => match &library.kind {
                ExprKind::Global(library) => format!("{library}.{name}"),
                _ => name.to_string(),
            },
            _ => "it".into(),
        };
        found.add(expr.span.start, format!("'{name}' gives {} in this call", gives.describe()));
    }

    /// The changes after which the variable can be read here, and whether it can also be read before any of them.
    fn changes(&self, id: LocalId, at: u32) -> (Vec<usize>, bool) {
        let function = self.paths.function_at(at);
        let is_it = |number: &usize| self.paths.changes[*number].variable as usize == id;
        let all: Vec<usize> = (0..self.paths.changes.len()).filter(is_it).collect();
        if all.iter().any(|number| self.paths.changes[*number].function != function) {
            return (all, false);
        }
        let route = &self.paths.functions[function as usize];
        let spot_of = |number: usize| self.paths.spot_at(self.paths.changes[number].end, function);
        let last_in = |spot: u32, before: u32| {
            all.iter().rev().find(|one| spot_of(**one) == spot && self.paths.changes[**one].end <= before).copied()
        };
        let start = self.paths.spot_at(at, function);
        if let Some(change) = last_in(start, at) {
            return (vec![change], false);
        }
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let mut left = vec![start];
        let mut is_first = false;
        while let Some(spot) = left.pop() {
            is_first |= spot == route.first;
            for (number, way) in self.paths.numbered_ways(function) {
                if way.to == spot && self.paths.open[number] && seen.insert(way.from) {
                    match last_in(way.from, u32::MAX) {
                        Some(change) => found.push(change),
                        None => left.push(way.from),
                    }
                }
            }
        }
        found.sort_unstable();
        (found, is_first)
    }

    fn variable(&self, id: LocalId, at: u32, found: &mut Found) {
        let Some(value) = self.flow.known_at(at).filter(|value| !value.is_any()) else { return };
        if !found.is_new(0, at) {
            return;
        }
        let (changes, is_first) = self.changes(id, at);
        let mut before = Value::NONE;
        for number in &changes {
            let known = self.details.changes.get(&(*number as u32)).unwrap_or(&Value::ALL);
            before = before.join(known, &mut Vec::new());
            self.change(*number, known, found);
        }
        if is_first && self.ast.locals[id].kind == LocalKind::Parameter {
            before = Value::ALL;
            if let Some(got) = self.args(id, found) {
                before = got;
                found.is_from_calls = true;
            }
        }
        if before != *value {
            self.checks(id, at, value, &changes, found);
        }
    }

    fn change(&self, number: usize, value: &Value, found: &mut Found) {
        let change = &self.paths.changes[number];
        if !found.is_new(1, number as u32) {
            return;
        }
        let name = self.name(change.variable as usize);
        match self.details.given[number] {
            Given::Value(value) => self.value(value, found),
            Given::Adds(_, value) => {
                self.variable(change.variable as usize, change.start, found);
                self.value(value, found);
            }
            Given::Further(value, number) => {
                if let ExprKind::Call(call) = &value.kind {
                    self.result(call, number, found);
                }
            }
            Given::Counted(from, to, _) => {
                self.value(from, found);
                self.value(to, found);
                return found.add(change.start, format!("'{name}' is {} in this loop", value.describe()));
            }
            Given::Nothing => return found.add(change.start, format!("'{name}' has no value yet")),
            _ => {}
        }
        let says = if value.is_any() {
            format!("'{name}' changes here")
        } else {
            format!("'{name}' is {} from here on", value.clone().given().describe())
        };
        found.add(change.start, says);
    }

    /// What all calls of a function give to one of its parameters.
    fn args(&self, id: LocalId, found: &mut Found) -> Option<Value> {
        let function = self.functions[self.ast.locals[id].home]?;
        let place = function.params.iter().position(|param| *param == id)?;
        if !self.details.direct[function.id] || !found.is_new(2, id as u32) {
            return None;
        }
        let calls = self.calls.iter().filter(|(variable, call)| {
            self.details.callee[*variable] == Some(function.id) && self.paths.is_reached(call.span.start)
        });
        let mut calls: Vec<_> = calls
            .filter_map(|(_, expr)| match &expr.kind {
                ExprKind::Call(call) => Some((expr, call)),
                _ => None,
            })
            .collect();
        // Only some of them are shown. Those that give a value say more.
        calls.sort_by_key(|(_, call)| call.args.len() <= place);
        let mut all = Some(Value::NONE);
        for (count, (expr, call)) in calls.into_iter().enumerate() {
            let known = match call.args.get(place) {
                Some(arg) => self.known(arg),
                None if call.args.last().is_some_and(Expr::is_multi) => None,
                None => Some(Value::kinds(NIL)),
            };
            if count < EACH {
                let name = self.name(id);
                let says = match (call.args.get(place), &known) {
                    (None, Some(_)) => format!("This call gives nothing for '{name}'"),
                    (_, Some(value)) => format!("'{name}' is {} in this call", value.describe()),
                    (_, None) => format!("'{name}' gets this"),
                };
                if let Some(arg) = call.args.get(place) {
                    self.value(arg, found);
                }
                found.add(expr.span.start, says);
            }
            all = all.zip(known).map(|(all, known)| all.join(&known, &mut Vec::new()));
        }
        all
    }

    /// The conditions that every run went through on its way, with the same answer.
    fn checks(&self, id: LocalId, at: u32, value: &Value, changes: &[usize], found: &mut Found) {
        let function = self.paths.function_at(at);
        let spot = self.paths.spot_at(at, function);
        let since = changes.iter().map(|number| self.paths.changes[*number].end).filter(|end| *end <= at).max();
        let mut checks: Vec<u32> = Vec::new();
        for way in self.paths.ways_of(function) {
            let Some((test, answer)) = way.when() else { continue };
            let asked = &self.paths.tests[test];
            if asked.end > at || since.is_some_and(|since| asked.start < since) || checks.contains(&asked.start) {
                continue;
            }
            let mut is_about = false;
            for number in self.paths.said_after(test, answer) {
                tells(self.details.said[number], self.paths.said[number].is, &mut |subject, _| {
                    is_about |= matches!(subject.kind, ExprKind::Local(other) if other == id);
                });
            }
            if is_about && !self.comes_without(function, spot, test, answer) {
                checks.push(asked.start);
            }
        }
        checks.sort_unstable();
        let Some(last) = checks.pop() else { return };
        found.checked_in.push(function);
        checks.iter().for_each(|at| found.add(*at, format!("'{}' is checked here", self.name(id))));
        found.add(last, format!("'{}' is {} after this check", self.name(id), value.describe()));
    }

    /// Whether a run can come to a spot without this answer.
    fn comes_without(&self, function: u32, spot: u32, test: usize, answer: bool) -> bool {
        let route = &self.paths.functions[function as usize];
        let mut comes = vec![false; (route.last - route.first) as usize];
        let mut left = vec![route.first];
        comes[0] = true;
        while let Some(from) = left.pop() {
            for (number, way) in self.paths.numbered_ways(function) {
                let is_free = way.from == from && self.paths.open[number] && way.when() != Some((test, answer));
                if is_free
                    && way.to < route.last
                    && !std::mem::replace(&mut comes[(way.to - route.first) as usize], true)
                {
                    left.push(way.to);
                }
            }
        }
        comes[(spot - route.first) as usize]
    }

    /// What a function of the script returns.
    fn result(&self, call: &Call, number: usize, found: &mut Found) {
        let ExprKind::Local(id) = call.func.kind else { return };
        let Some(function) = self.function_of(id).filter(|_| call.method.is_none()) else { return };
        if !found.is_new(3, (function.id * 8 + number.min(7)) as u32) {
            return;
        }
        let name = self.name(id);
        let mut count = 0;
        for (spot, values) in self.returns_of(function.id) {
            count += 1;
            if !self.paths.reached[spot as usize] || count > EACH {
                continue;
            }
            let at = values.first().map_or(self.paths.spots[spot as usize].at, |value| value.span.start);
            let says = match values.get(number) {
                Some(value) => {
                    self.value(value, found);
                    self.known(value).map_or("this".into(), |value| value.describe())
                }
                None if values.last().is_some_and(Expr::is_multi) => "this".into(),
                None => "nothing".into(),
            };
            found.add(at, format!("'{name}' returns {says}"));
        }
        let route = self.paths.functions.iter().position(|route| route.id as usize == function.id);
        if route.is_some_and(|route| self.paths.ends_by_itself(route as u32)) {
            let says = if count == 0 { "returns nothing" } else { "can end without returning anything" };
            found.add(function.span.start, format!("'{name}' {says}"));
        }
    }

    fn returns_of(&self, function: FunctionId) -> impl Iterator<Item = (u32, &'t [Expr])> + '_ {
        let route = self.paths.functions.iter().find(|route| route.id as usize == function);
        let spots = route.map_or(0..0, |route| route.first..route.last);
        self.details.returns.iter().filter(move |(spot, _)| spots.contains(spot)).copied()
    }

    /// The function that a variable always stands for.
    fn function_of(&self, id: LocalId) -> Option<&'t Function> {
        let mut only = None;
        for (change, given) in self.paths.changes.iter().zip(&self.details.given) {
            if change.variable as usize != id || matches!(given, Given::Nothing) {
                continue;
            }
            let function = match given {
                Given::Function(function) => *function,
                Given::Value(value) => match &value.ungrouped().kind {
                    ExprKind::Function(func) => func.id,
                    _ => return None,
                },
                _ => return None,
            };
            if only.replace(function).is_some() {
                return None;
            }
        }
        self.functions[only?]
    }

    /// Where the table is written down that an expression stands for.
    fn table(&self, expr: &Expr, far: usize) -> Option<&'t Expr> {
        if far == 0 {
            return None;
        }
        let from = |value: &'t Expr| match value.ungrouped().kind {
            ExprKind::Table(_) => Some(value.ungrouped()),
            _ => self.table(value, far - 1),
        };
        match &expr.kind {
            ExprKind::Group(inner) => self.table(inner, far),
            ExprKind::Local(id) => match &self.changes(*id, expr.span.start) {
                (changes, false) if changes.len() == 1 => match self.details.given[changes[0]] {
                    Given::Value(value) => from(value),
                    _ => None,
                },
                _ => None,
            },
            ExprKind::Field(..) | ExprKind::Index(..) => {
                let (object, name) = named(expr)?;
                from(item(self.table(object, far - 1)?, &name)?)
            }
            ExprKind::Call(call) => {
                let ExprKind::Local(id) = call.func.kind else { return None };
                let function = self.function_of(id).filter(|_| call.method.is_none())?;
                let mut returns = self.returns_of(function.id);
                let (_, values) = returns.next().filter(|_| returns.next().is_none())?;
                from(values.first()?)
            }
            _ => None,
        }
    }

    fn field(&self, expr: &Expr, found: &mut Found) {
        if self.flow.value(expr).is_none_or(Value::is_any) || !found.is_new(4, expr.span.end) {
            return;
        }
        let Some((object, name)) = named(expr) else { return };
        if let Some(What::Import(import)) = self.flow.value(object).map(|value| &value.what) {
            return self.given_by_module(expr, &name, import, found);
        }
        let Some(table) = self.table(object, 10) else { return self.value(object, found) };
        let shown = match &name {
            Key::Text(name) => String::from_utf8_lossy(name).into_owned(),
            Key::Number(bits) => f64::from_bits(*bits).to_string(),
        };
        let writes = self.writes.iter().filter(|(target, end)| {
            let is_before = *end <= expr.span.start
                || self.paths.loops.iter().any(|one| {
                    one.start < target.span.start
                        && *end <= one.end
                        && one.start < expr.span.start
                        && expr.span.end <= one.end
                });
            is_before
                && named(target).is_some_and(|(object, other)| {
                    other == name && self.table(object, 10).is_some_and(|other| std::ptr::eq(other, table))
                })
        });
        let writes: Vec<_> = writes.collect();
        if !writes.is_empty() {
            for (target, _) in &writes[writes.len().saturating_sub(EACH)..] {
                found.add(target.span.start, format!("'{shown}' is set here"));
            }
            return;
        }
        match item(table, &name) {
            Some(value) => {
                self.value(value, found);
                let says = self.known(value).or_else(|| self.flow.value(expr).cloned()).unwrap_or(Value::ALL);
                found.add(value.span.start, format!("'{shown}' is {} in this table", says.describe()));
            }
            None => found.add(table.span.start, format!("This table has no '{shown}'")),
        }
    }
}

impl Because<'_> {
    /// A field of a table that another script gives.
    fn given_by_module(&self, expr: &Expr, key: &Key, import: &Import, found: &mut Found) {
        let Some(name) = key.name() else { return };
        let shown = match &name {
            Name::Text(name) => name.to_string(),
            Name::Number(bits) => f64::from_bits(*bits).to_string(),
        };
        let (place, says) = match import.gifts.get(&name) {
            Some(Field { gift: Gift::Function(_), place }) => (*place, format!("'{shown}' is this function")),
            Some(field) => {
                let value = self.flow.value(expr).unwrap_or(&Value::ALL).describe();
                (field.place, format!("'{shown}' is {value} in this module"))
            }
            None => (import.gifts.place, format!("This table has no '{shown}'")),
        };
        let reason = Reason { at: expr.span.start, says, there: Some((place.script, place.line)) };
        if !found.reasons.contains(&reason) {
            found.reasons.push(reason);
        }
    }
}

/// The object and the name of a field, if the script writes it down.
fn named(expr: &Expr) -> Option<(&Expr, Key)> {
    match &expr.kind {
        ExprKind::Field(object, name, _) => Some((object, Key::Text(name.as_bytes().into()))),
        ExprKind::Index(object, key) => match &key.kind {
            ExprKind::Str(text) => Some((object, Key::Text(text.clone()))),
            ExprKind::Number(number) => Some((object, Key::number(*number)?)),
            _ => None,
        },
        _ => None,
    }
}

/// The value that a table has under this name from the beginning.
fn item<'t>(table: &'t Expr, name: &Key) -> Option<&'t Expr> {
    let ExprKind::Table(items) = &table.kind else { return None };
    let mut count = 0.0;
    let mut found = None;
    for item in items {
        let (key, value) = match item {
            TableItem::Positional(value) => {
                count += 1.0;
                (Key::number(count), value)
            }
            TableItem::Named(name, _, value) => (Some(Key::Text(name.as_bytes().into())), value),
            TableItem::Keyed(key, value) => match &key.kind {
                ExprKind::Str(text) => (Some(Key::Text(text.clone())), value),
                ExprKind::Number(number) => (Key::number(*number), value),
                _ => continue,
            },
        };
        if key.as_ref() == Some(name) {
            found = Some(value);
        }
    }
    found
}
