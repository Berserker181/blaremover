//! What each function of a script does with tables and with the functions of the script, in the order in which it
//! happens. [`crate::flow`] goes along this list to know what is in a table, and what a function gets.

use std::collections::HashSet;

use crate::ast::*;
use crate::gives::Imports;
use crate::possible::{Key, Shape, Value, NIL, TABLE};

/// What is in larger tables isn't looked at.
const MANY: usize = 250;

/// One step of a function.
#[derive(Clone, Copy, Debug)]
pub enum Act<'t> {
    /// A field is read.
    Look(&'t Expr),
    /// The value goes to somebody who isn't followed, and who can change it at any time from here on.
    Leak(&'t Expr),
    /// The same, unless this call of a function of the script leaves it alone.
    Lend(&'t Expr, &'t Expr),
    /// The same for everything in it.
    Spread(&'t Expr),
    Call(&'t Call),
    /// A field gets this value, if it is known which.
    Write(&'t Expr, Option<&'t Expr>),
    Compound(&'t Expr, BinOp, &'t Expr),
    /// A module gives this value to other scripts.
    Give(&'t Expr),
}

/// How the value of an expression is used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Use {
    /// Only looked at.
    Looked,
    Spread,
    Leaks,
    /// It becomes the value of something that is followed.
    Kept,
    Written,
}

/// A use of something in a table: the variable, and the fields on the way. No name means that it isn't known.
type Path = (LocalId, Vec<Option<Key>>, Use);

pub struct Acts<'t> {
    /// For each function of the tree, with the places.
    pub of: Vec<Vec<(u32, Act<'t>)>>,
    /// The function that each variable always stands for, if it is only ever called. So all calls of it are known.
    pub callee: Vec<Option<FunctionId>>,
    /// Which functions such a variable stands for.
    pub direct: Vec<bool>,
    /// The parameters of each function.
    pub params: Vec<&'t [LocalId]>,
    /// The globals that the script gives a new meaning.
    pub replaced: HashSet<&'t str>,
    /// Variables that can have a table which somebody here makes.
    holds: Vec<bool>,
    paths: Vec<Path>,
    /// The script changes something that this relies on, such as "pairs". Then no table is followed.
    is_strange: bool,
    /// How often each variable is called.
    called: Vec<u32>,
    /// The functions that each variable gets as a value.
    bound: Vec<(LocalId, FunctionId)>,
    ast: &'t Ast,
    /// Somebody wants to know what calls give.
    has_calls: bool,
    /// Something is known about the modules that the script requires.
    has_modules: bool,
    /// The call of a function of the script whose arguments are looked at.
    lends_to: Option<&'t Expr>,
}

/// Whether this may be a call of a function that a closed room has.
fn is_library(call: &Call) -> bool {
    match (&call.method, &call.func.kind) {
        (Some((name, _)), _) => crate::room::allowed("string", name).is_some(),
        (None, ExprKind::Global(name)) => crate::room::allowed("", name).is_some(),
        (None, ExprKind::Field(library, name, _)) => {
            matches!(&library.kind, ExprKind::Global(library) if crate::room::allowed(library, name).is_some())
        }
        _ => false,
    }
}

/// Whether the tables that this variable has can be followed: nobody else can reach them through it.
pub fn is_followed(local: &Local) -> bool {
    !local.captured && !local.is_exported
}

impl<'t> Acts<'t> {
    /// With `has_calls`, the calls whose results can be worked out are in the list too.
    pub fn new(ast: &'t Ast, changes: &[(LocalId, &'t Expr)], has_calls: bool, imports: Option<&Imports>) -> Self {
        let count = ast.parents.len();
        let mut acts = Self {
            of: vec![Vec::new(); count],
            callee: vec![None; ast.locals.len()],
            direct: vec![false; count],
            params: vec![&[]; count],
            replaced: HashSet::new(),
            holds: vec![false; ast.locals.len()],
            paths: Vec::new(),
            is_strange: false,
            called: vec![0; ast.locals.len()],
            bound: Vec::new(),
            ast,
            has_calls,
            has_modules: imports.is_some_and(|imports| !imports.is_empty()),
            lends_to: None,
        };
        // In a loop, a variable can have what it only gets further down.
        let mut is_new = true;
        while is_new {
            is_new = false;
            for (id, value) in changes {
                if !acts.holds[*id] && acts.can_hold(value) {
                    acts.holds[*id] = true;
                    is_new = true;
                }
            }
        }
        acts.function(&ast.main);
        acts.bound.sort_unstable();
        for (at, (variable, function)) in acts.bound.iter().enumerate() {
            let local = &ast.locals[*variable];
            let reads = local.reads.iter().filter(|place| !place.in_type).count();
            // Sorted, so another function of the same variable is next to this one.
            let is_only_one = [at.wrapping_sub(1), at + 1]
                .iter()
                .all(|next| acts.bound.get(*next).is_none_or(|(other, _)| other != variable));
            if is_only_one && !local.is_exported && reads == acts.called[*variable] as usize {
                acts.direct[*function] = true;
                acts.callee[*variable] = Some(*function);
            }
        }
        if imports.is_some() {
            let all = crate::gives::leaves(ast);
            acts.of[MAIN].extend(all.into_iter().map(|expr| (expr.span.end.saturating_sub(1), Act::Give(expr))));
        }
        const NEEDED: [&str; 14] = [
            "type", "typeof", "tostring", "tonumber", "print", "warn", "rawlen", "pairs", "ipairs", "next", "unpack",
            "table", "math", "string",
        ];
        acts.is_strange = NEEDED.iter().any(|name| acts.replaced.contains(name));
        if acts.is_strange {
            acts.of.iter_mut().for_each(|list| list.retain(|(_, act)| matches!(act, Act::Call(_) | Act::Give(_))));
        }
        for list in &mut acts.of {
            list.sort_by_key(|(at, _)| *at);
        }
        acts.paths.sort_by_key(|(id, ..)| *id);
        acts
    }

    fn function(&mut self, func: &'t Function) {
        self.params[func.id] = &func.params;
        self.block(&func.body, func.id);
    }

    fn block(&mut self, block: &'t Block, f: FunctionId) {
        block.stats.iter().for_each(|stat| self.stat(stat, f));
    }

    /// Whether a value can be a table that is followed.
    fn can_hold(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Table(_) => true,
            ExprKind::Local(id) => self.holds[*id],
            ExprKind::Field(object, ..) | ExprKind::Index(object, _) => self.can_hold(object),
            ExprKind::Group(inner) | ExprKind::Let(_, inner) => self.can_hold(inner),
            ExprKind::Binary(BinOp::And | BinOp::Or, a, b) => self.can_hold(a) || self.can_hold(b),
            ExprKind::IfElse(parts) => self.can_hold(&parts[1]) || self.can_hold(&parts[2]),
            ExprKind::Call(call) => {
                let is_own = call.method.is_none() && matches!(call.func.kind, ExprKind::Local(_));
                is_own || self.has_calls && (is_library(call) || self.is_foreign(call))
            }
            _ => false,
        }
    }

    /// Whether this may be a call of a function that a module gives.
    fn is_foreign(&self, call: &Call) -> bool {
        self.has_modules
            && call.method.is_none()
            && match &call.func.kind {
                ExprKind::Field(..) | ExprKind::Index(..) => true,
                ExprKind::Global(name) => &**name == "require",
                _ => false,
            }
    }

    /// A variable gets a value.
    fn give(&mut self, id: LocalId, value: &'t Expr, f: FunctionId, end: u32) {
        if let ExprKind::Function(func) = &value.ungrouped().kind {
            self.bound.push((id, func.id));
        }
        self.value(value, if is_followed(&self.ast.locals[id]) { Use::Kept } else { Use::Leaks }, f, end);
    }

    fn values(&mut self, values: &'t [Expr], how: Use, f: FunctionId, end: u32) {
        values.iter().for_each(|value| self.value(value, how, f, end));
    }

    fn stat(&mut self, stat: &'t Stat, f: FunctionId) {
        let end = stat.span.end;
        // Leaks happen before the variables of the same statement change.
        let before = end.saturating_sub(1);
        match &stat.kind {
            StatKind::Local { vars, values } => {
                for (at, value) in values.iter().enumerate() {
                    match vars.get(at) {
                        Some(id) => self.give(*id, value, f, before),
                        None => self.value(value, Use::Looked, f, before),
                    }
                }
            }
            StatKind::LocalFunction { var, func } => {
                self.bound.push((*var, func.id));
                self.function(func);
            }
            StatKind::Function { target, func } => {
                if let ExprKind::Local(id) = target.kind {
                    self.bound.push((id, func.id));
                }
                self.target(target, f, end);
                self.of[f].push((end, Act::Write(target, None)));
                self.function(func);
            }
            StatKind::Assign { targets, values } => {
                targets.iter().for_each(|target| self.target(target, f, end));
                let is_single = targets.len() == 1 && values.len() == 1;
                for (at, value) in values.iter().enumerate() {
                    match targets.get(at).map(|target| &target.kind) {
                        Some(ExprKind::Local(id)) => self.give(*id, value, f, before),
                        Some(ExprKind::Field(object, ..) | ExprKind::Index(object, _))
                            if is_single && self.can_hold(object) =>
                        {
                            self.value(value, Use::Kept, f, before);
                        }
                        Some(_) => self.value(value, Use::Leaks, f, before),
                        None => self.value(value, Use::Looked, f, before),
                    }
                }
                for target in targets.iter().filter(|target| !matches!(target.kind, ExprKind::Local(_))) {
                    self.of[f].push((end, Act::Write(target, values.first().filter(|_| is_single))));
                }
            }
            StatKind::Compound { target, op, value } => {
                self.target(target, f, end);
                self.value(value, Use::Looked, f, before);
                if !matches!(target.kind, ExprKind::Local(_)) {
                    self.of[f].push((end, Act::Compound(target, *op, value)));
                }
            }
            StatKind::Call(call) => self.value(call, Use::Looked, f, end),
            StatKind::Do(block) => self.block(block, f),
            StatKind::While { cond, body } => {
                self.value(cond, Use::Looked, f, end);
                self.block(body, f);
            }
            StatKind::Repeat { body, cond } => {
                self.block(body, f);
                self.value(cond, Use::Looked, f, end);
            }
            StatKind::If { arms, otherwise } => {
                for (cond, block) in arms {
                    self.value(cond, Use::Looked, f, end);
                    self.block(block, f);
                }
                otherwise.iter().for_each(|block| self.block(block, f));
            }
            StatKind::NumericFor { from, to, step, body, .. } => {
                for value in [Some(from), Some(to), step.as_ref()].into_iter().flatten() {
                    self.value(value, Use::Looked, f, end);
                }
                self.block(body, f);
            }
            StatKind::GenericFor { values, body, .. } => {
                values.iter().for_each(|value| self.value(value, Use::Spread, f, value.span.end.saturating_sub(1)));
                self.block(body, f);
            }
            StatKind::Return(values) => self.values(values, Use::Leaks, f, u32::MAX),
            StatKind::Break | StatKind::Continue | StatKind::Type(_) | StatKind::Error => {}
        }
    }

    /// Something that gets a value.
    fn target(&mut self, target: &'t Expr, f: FunctionId, end: u32) {
        match &target.kind {
            ExprKind::Global(name) => _ = self.replaced.insert(name),
            ExprKind::Field(..) | ExprKind::Index(..) => self.chain(target, Use::Written, f, end),
            _ => {}
        }
    }

    /// `at` is where the value gets to whoever uses it.
    fn value(&mut self, expr: &'t Expr, how: Use, f: FunctionId, at: u32) {
        match &expr.kind {
            ExprKind::Local(_) | ExprKind::Field(..) | ExprKind::Index(..) => self.chain(expr, how, f, at),
            ExprKind::Group(inner) => self.value(inner, how, f, at),
            ExprKind::Let(id, inner) => {
                let is_followed = is_followed(&self.ast.locals[*id]);
                self.value(inner, if is_followed { Use::Kept } else { Use::Leaks }, f, inner.span.end - 1);
            }
            ExprKind::Table(items) => {
                // What is in a table that nobody follows can't be followed either.
                let inner = if how == Use::Kept { Use::Kept } else { Use::Leaks };
                let at = expr.span.end.saturating_sub(1);
                for item in items {
                    match item {
                        TableItem::Positional(value) | TableItem::Named(_, _, value) => self.value(value, inner, f, at),
                        TableItem::Keyed(key, value) => {
                            self.value(key, Use::Leaks, f, at);
                            self.value(value, inner, f, at);
                        }
                    }
                }
            }
            ExprKind::Binary(op, a, b) => {
                let how = if matches!(op, BinOp::And | BinOp::Or) { how } else { Use::Looked };
                // A table that is written down here can't be followed, because it may not be the one that comes out.
                let how = if how == Use::Kept && self.has_table(expr) { Use::Leaks } else { how };
                self.value(a, how, f, at);
                self.value(b, how, f, at);
            }
            ExprKind::IfElse(parts) => {
                let [cond, yes, no] = &**parts;
                let how = if how == Use::Kept && self.has_table(expr) { Use::Leaks } else { how };
                self.value(cond, Use::Looked, f, at);
                self.value(yes, how, f, at);
                self.value(no, how, f, at);
            }
            ExprKind::Unary(_, inner) => self.value(inner, Use::Looked, f, at),
            ExprKind::Interp(_, values) => self.values(values, Use::Looked, f, at),
            ExprKind::Call(call) => {
                let at = expr.span.end.saturating_sub(1);
                let is_own = call.method.is_none() && matches!(call.func.kind, ExprKind::Local(_));
                if self.has_calls && (is_own || is_library(call) || self.is_foreign(call)) {
                    self.of[f].push((at, Act::Look(expr)));
                }
                let around = std::mem::replace(&mut self.lends_to, (self.has_calls && is_own).then_some(expr));
                self.call(call, how == Use::Spread, f, at);
                self.lends_to = around;
            }
            ExprKind::Function(func) => {
                let around = self.lends_to.take();
                self.function(func);
                self.lends_to = around;
            }
            ExprKind::Nil
            | ExprKind::Bool(_)
            | ExprKind::Number(_)
            | ExprKind::Str(_)
            | ExprKind::Vararg
            | ExprKind::Global(_)
            | ExprKind::Error => {}
        }
    }

    fn has_table(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Table(items) => !items.is_empty(),
            ExprKind::Group(inner) => self.has_table(inner),
            ExprKind::Binary(BinOp::And | BinOp::Or, a, b) => self.has_table(a) || self.has_table(b),
            ExprKind::IfElse(parts) => self.has_table(&parts[1]) || self.has_table(&parts[2]),
            _ => false,
        }
    }

    fn call(&mut self, call: &'t Call, is_loop: bool, f: FunctionId, at: u32) {
        let how = match &call.func.kind {
            _ if call.method.is_some() => Use::Leaks,
            ExprKind::Global(name) => match &**name {
                "type" | "typeof" | "tostring" | "tonumber" | "print" | "warn" | "rawlen" => Use::Looked,
                "next" | "unpack" => Use::Spread,
                // They give back the table itself. In front of a loop, only the loop gets that.
                "pairs" | "ipairs" if is_loop => Use::Spread,
                _ => Use::Leaks,
            },
            ExprKind::Field(library, name, _) => match &library.kind {
                ExprKind::Global(library) if &**library == "table" => match &**name {
                    "find" | "concat" | "maxn" => Use::Looked,
                    "unpack" | "clone" => Use::Spread,
                    _ => Use::Leaks,
                },
                ExprKind::Global(library) if matches!(&**library, "math" | "string") => Use::Looked,
                _ => Use::Leaks,
            },
            _ => Use::Leaks,
        };
        match (&call.method, &call.func.kind) {
            (Some(_), _) => self.value(&call.func, Use::Leaks, f, at),
            (None, ExprKind::Local(id)) => {
                self.called[*id] += 1;
                self.of[f].push((at, Act::Call(call)));
            }
            (None, _) => self.value(&call.func, Use::Looked, f, at),
        }
        self.values(&call.args, how, f, at);
    }

    /// A variable, or a field of a field of one.
    fn chain(&mut self, expr: &'t Expr, how: Use, f: FunctionId, at: u32) {
        let mut names = Vec::new();
        let mut object = expr;
        let root = loop {
            match &object.kind {
                ExprKind::Field(inner, name, _) => {
                    names.push(Some(Key::Text(name.as_bytes().into())));
                    object = inner;
                }
                ExprKind::Index(inner, key) => {
                    names.push(match &key.kind {
                        ExprKind::Str(text) => Some(Key::Text(text.clone())),
                        ExprKind::Number(number) => Key::number(*number),
                        _ => None,
                    });
                    self.value(key, Use::Leaks, f, object.span.end.saturating_sub(1));
                    object = inner;
                }
                ExprKind::Group(inner) => object = inner,
                ExprKind::Local(id) => break *id,
                _ => {
                    if matches!(&object.kind, ExprKind::Call(call) if self.is_foreign(call)) {
                        self.look_at(expr, how, f);
                    }
                    return self.value(object, Use::Looked, f, at);
                }
            }
        };
        if !self.holds[root] {
            return;
        }
        self.look_at(expr, how, f);
        match how {
            Use::Leaks if at != u32::MAX => {
                let act = self.lends_to.map_or(Act::Leak(expr), |call| Act::Lend(expr, call));
                self.of[f].push((at, act));
            }
            Use::Spread => self.of[f].push((at, Act::Spread(expr))),
            _ => {}
        }
        if how != Use::Looked || names.is_empty() {
            names.reverse();
            self.paths.push((root, names, how));
        }
    }

    /// Somebody wants to know each part of `a.b.c`.
    fn look_at(&mut self, expr: &'t Expr, how: Use, f: FunctionId) {
        let mut one = expr;
        while let ExprKind::Field(inner, ..) | ExprKind::Index(inner, _) | ExprKind::Group(inner) = &one.kind {
            let is_read = !matches!(one.kind, ExprKind::Group(_)) && (how != Use::Written || !std::ptr::eq(one, expr));
            if is_read {
                self.of[f].push((one.span.end.saturating_sub(1), Act::Look(one)));
            }
            one = inner;
        }
    }

    /// Whether the tables of this variable can be followed: nobody else can reach them through it.
    pub fn is_followed(&self, id: LocalId) -> bool {
        !self.is_strange && is_followed(&self.ast.locals[id])
    }

    /// What is always in the table that a variable has from the beginning, if only this variable leads to it. `value`
    /// works out what somebody wrote down.
    pub fn fixed(&self, id: LocalId, table: &'t Expr, value: &dyn Fn(&'t Expr) -> Value) -> Option<Shape> {
        if self.is_strange {
            return None;
        }
        let mut tree = Tree::new(table);
        let first = self.paths.partition_point(|(other, ..)| *other < id);
        for (_, names, how) in self.paths[first..].iter().take_while(|(other, ..)| *other == id) {
            tree.use_it(names, *how);
        }
        tree.shape(value)
    }
}

/// A table as it is written down, with what the script does to it.
enum Tree<'t> {
    Value(&'t Expr),
    Table(Vec<(Key, Tree<'t>)>, bool),
    /// Anybody can do anything with it.
    Open(bool),
}

impl<'t> Tree<'t> {
    fn new(expr: &'t Expr) -> Self {
        let ExprKind::Table(items) = &expr.ungrouped().kind else { return Self::Value(expr) };
        if items.len() > MANY {
            return Self::Open(true);
        }
        let (mut fields, mut is_whole, mut count) = (Vec::<(Key, Tree)>::new(), true, 0.0);
        for (at, item) in items.iter().enumerate() {
            let (key, value) = match item {
                TableItem::Positional(value) => {
                    count += 1.0;
                    is_whole &= at + 1 < items.len() || !value.is_multi();
                    (Key::number(count), value)
                }
                TableItem::Named(name, _, value) => (Some(Key::Text(name.as_bytes().into())), value),
                TableItem::Keyed(key, value) => match &key.kind {
                    ExprKind::Str(text) => (Some(Key::Text(text.clone())), value),
                    ExprKind::Number(number) => (Key::number(*number), value),
                    _ => (None, value),
                },
            };
            match key {
                Some(key) => {
                    fields.retain(|(name, _)| *name != key);
                    fields.push((key, Self::new(value)));
                }
                None => is_whole = false,
            }
        }
        if !is_whole {
            // The field without a known name may be any of them.
            fields.clear();
        }
        Self::Table(fields, is_whole)
    }

    fn use_it(&mut self, names: &[Option<Key>], how: Use) {
        let Self::Table(fields, is_whole) = self else { return };
        match (names, how) {
            (_, Use::Looked) => {}
            ([], Use::Spread) => fields.iter_mut().for_each(|(_, one)| one.use_it(&[], Use::Leaks)),
            ([], _) => *self = Self::Open(true),
            ([name], Use::Written) => match name {
                Some(name) => {
                    fields.retain(|(key, _)| key != name);
                    fields.push((name.clone(), Self::Open(false)));
                }
                None => {
                    fields.clear();
                    *is_whole = false;
                }
            },
            ([name, rest @ ..], _) => {
                let is_it = |key: &Key| name.as_ref().is_none_or(|name| name == key);
                fields.iter_mut().filter(|(key, _)| is_it(key)).for_each(|(_, one)| one.use_it(rest, how));
            }
        }
    }

    fn shape(&self, value: &dyn Fn(&'t Expr) -> Value) -> Option<Shape> {
        let Self::Table(fields, is_whole) = self else { return None };
        let mut shape = Shape { rest: if *is_whole { Value::kinds(NIL) } else { Value::ALL }, ..Shape::empty() };
        for (key, tree) in fields {
            let value = match tree {
                Self::Value(expr) => value(expr),
                Self::Open(is_table) => {
                    if *is_table {
                        Value::kinds(TABLE)
                    } else {
                        Value::ALL
                    }
                }
                Self::Table(..) => {
                    let shape = tree.shape(value).expect("it is a table");
                    Value::new(crate::possible::What::Fixed(shape.into()))
                }
            };
            shape.set(key.clone(), value);
        }
        Some(shape)
    }
}
