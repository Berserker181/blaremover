//! What a function can do besides giving back a value: change something from outside, stop with an error, wait, or call
//! something that nobody can look into.
//!
//! Each of these is "it may", so a function without an effect certainly doesn't have it. Whatever isn't known counts as an
//! effect. Like the reasons in [`crate::because`], this is only worked out when somebody asks.
//!
//! Two things aren't effects, because any code can meet them: running out of time or memory, and never ending.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::because::Reason;
use crate::flow::{Details, Flow};
use crate::lint::roblox::api;
use crate::parser::Parsed;
use crate::possible::*;

/// One bit for each kind of effect.
pub type Effects = u16;
/// A variable of a function around it gets another value, or a table changes that such a variable has.
pub const CHANGES_CAPTURED: Effects = 1;
/// The same for a global.
pub const CHANGES_GLOBAL: Effects = 1 << 1;
/// It changes a table that was given to it.
pub const CHANGES_ARGUMENT: Effects = 1 << 2;
/// It changes an object of the game, writes to the output, or changes a table of which nobody can say whose it is.
pub const CHANGES_OBJECT: Effects = 1 << 3;
/// Others can run before it goes on.
pub const PAUSES: Effects = 1 << 4;
pub const FAILS: Effects = 1 << 5;
/// An operation may run a function of a metatable, such as `__add` or `__index`.
pub const HIDDEN: Effects = 1 << 6;
/// It calls something that isn't known. That can do everything, so this never stands alone.
pub const UNKNOWN: Effects = 1 << 7;
pub const EVERYTHING: Effects = (1 << 8) - 1;

pub const NAMES: [(Effects, &str); 8] = [
    (CHANGES_CAPTURED, "changes a captured variable"),
    (CHANGES_GLOBAL, "changes a global"),
    (CHANGES_ARGUMENT, "changes an argument"),
    (CHANGES_OBJECT, "changes an object"),
    (PAUSES, "may wait"),
    (FAILS, "may fail"),
    (HIDDEN, "may call a metamethod"),
    (UNKNOWN, "calls something unknown"),
];

/// Whether a function with this name lets others run before it goes on.
pub fn pauses(name: &str) -> bool {
    matches!(name, "wait" | "Wait" | "WaitForChild" | "yield" | "InvokeServer" | "InvokeClient")
        || name.ends_with("Async")
}

/// Why something has an effect.
#[derive(Clone, Copy)]
enum Why {
    /// It does it here.
    Here(u32),
    /// The function that it calls here does it.
    Calls(u32, FunctionId),
}

/// What a function does, or an expression.
#[derive(Clone, Default)]
struct Summary {
    effects: Effects,
    /// The first place for each effect.
    why: [Option<Why>; Effects::BITS as usize],
}

impl Summary {
    fn add(&mut self, effects: Effects, why: Why) {
        let new = effects & !self.effects;
        self.effects |= new;
        for (bit, first) in self.why.iter_mut().enumerate() {
            if new & 1 << bit != 0 {
                *first = Some(why);
            }
        }
    }
}

/// A call of a function of this script.
struct Edge {
    at: u32,
    callee: FunctionId,
    /// The effects that a change of its arguments is for the one who calls.
    arguments: Effects,
    /// "pcall" keeps errors away.
    is_caught: bool,
}

#[derive(Default)]
struct Own {
    summary: Summary,
    calls: Vec<Edge>,
}

/// What each function of a script does, together with everything that it calls.
pub struct Doing<'t> {
    look: Look<'t>,
    functions: Vec<Summary>,
}

struct Look<'t> {
    ast: &'t Ast,
    flow: &'t Flow,
    details: Details<'t>,
    /// The function of each variable that never stands for anything else.
    named: HashMap<LocalId, FunctionId>,
    /// All that a variable gets. Nothing for a part of what a call returns, or for what a loop gives.
    gets: HashMap<LocalId, Vec<Option<&'t Expr>>>,
    /// Globals that the script gives a new meaning.
    replaced: HashSet<&'t str>,
    /// The tables of this script have no metatable, and none of them is frozen.
    is_plain: bool,
}

impl<'t> Doing<'t> {
    pub fn new(parsed: &'t Parsed) -> Self {
        Self::with(&parsed.ast, parsed.flow())
    }

    pub(crate) fn with(ast: &'t Ast, flow: &'t Flow) -> Self {
        let look = Look::new(ast, flow);
        let mut own: Vec<Own> = Vec::new();
        own.resize_with(look.ast.parents.len(), Own::default);
        let mut bodies = vec![&look.ast.main];
        let collect = |block: &'t Block, bodies: &mut Vec<&'t Function>| {
            let found = Cell::new(Vec::new());
            let add = |func| {
                let mut all = found.take();
                all.push(func);
                found.set(all);
            };
            block.walk(
                &mut |stat| match &stat.kind {
                    StatKind::LocalFunction { func, .. } | StatKind::Function { func, .. } => add(func),
                    _ => {}
                },
                &mut |expr| {
                    if let ExprKind::Function(func) = &expr.kind {
                        add(func);
                    }
                },
            );
            bodies.extend(found.take());
        };
        collect(&look.ast.main.body, &mut bodies);
        for func in bodies {
            look.block(&func.body, func.id, &mut own[func.id]);
        }
        // Whoever calls a function hears about each effect of it once, so this ends, however they call each other.
        let mut callers: Vec<Vec<(FunctionId, usize)>> = vec![Vec::new(); own.len()];
        for (caller, one) in own.iter().enumerate() {
            for (number, edge) in one.calls.iter().enumerate() {
                callers[edge.callee].push((caller, number));
            }
        }
        let mut functions: Vec<Summary> = own.iter_mut().map(|one| std::mem::take(&mut one.summary)).collect();
        let mut news: Vec<FunctionId> = (0..functions.len()).rev().collect();
        while let Some(callee) = news.pop() {
            for (caller, number) in &callers[callee] {
                let edge = &own[*caller].calls[*number];
                let effects = edge.pass(functions[callee].effects);
                if effects & !functions[*caller].effects != 0 {
                    functions[*caller].add(effects, Why::Calls(edge.at, callee));
                    news.push(*caller);
                }
            }
        }
        Self { look, functions }
    }

    /// What a function does when it is called. [`MAIN`] is the script itself.
    pub fn function(&self, function: FunctionId) -> Effects {
        self.functions[function].effects
    }

    /// What it does to work out an expression that is somewhere in this function.
    pub fn expr(&self, expr: &'t Expr, function: FunctionId) -> Effects {
        self.summary(expr, function).effects
    }

    /// Why a function has this effect: the calls that lead to it, and the place at the end.
    pub fn because(&self, function: FunctionId, effect: Effects) -> Vec<Reason> {
        self.follow(&self.functions[function], effect)
    }

    /// The same for an expression.
    pub fn because_expr(&self, expr: &'t Expr, function: FunctionId, effect: Effects) -> Vec<Reason> {
        self.follow(&self.summary(expr, function), effect)
    }

    fn summary(&self, expr: &'t Expr, function: FunctionId) -> Summary {
        let mut own = Own::default();
        self.look.expr(expr, function, &mut own);
        for edge in &own.calls {
            own.summary.add(edge.pass(self.functions[edge.callee].effects), Why::Calls(edge.at, edge.callee));
        }
        own.summary
    }

    fn follow(&self, summary: &Summary, mut effect: Effects) -> Vec<Reason> {
        let (mut reasons, mut summary) = (Vec::new(), summary);
        let mut seen = HashSet::new();
        loop {
            // A change of an argument can be something else for the one who calls.
            let changes = CHANGES_CAPTURED | CHANGES_GLOBAL | CHANGES_ARGUMENT | CHANGES_OBJECT;
            if summary.effects & effect == 0 && effect & changes != 0 {
                effect = CHANGES_ARGUMENT;
            }
            let bit = effect.trailing_zeros() as usize;
            let (Some(Some(why)), Some((_, name))) = (summary.why.get(bit), NAMES.get(bit)) else { return reasons };
            match *why {
                Why::Here(at) => {
                    reasons.push(Reason { at, says: format!("This {name}") });
                    return reasons;
                }
                Why::Calls(at, callee) => {
                    if !seen.insert(callee) {
                        return reasons;
                    }
                    reasons.push(Reason { at, says: format!("What is called here {name}") });
                    summary = &self.functions[callee];
                }
            }
        }
    }
}

impl Edge {
    fn pass(&self, mut effects: Effects) -> Effects {
        if effects & CHANGES_ARGUMENT != 0 {
            effects = effects & !CHANGES_ARGUMENT | self.arguments;
        }
        if self.is_caught && effects & UNKNOWN == 0 {
            effects &= !FAILS;
        }
        effects
    }
}

impl<'t> Look<'t> {
    fn new(ast: &'t Ast, flow: &'t Flow) -> Self {
        let mut look = Self {
            ast,
            flow,
            details: flow.details(ast),
            named: HashMap::new(),
            gets: HashMap::new(),
            replaced: HashSet::new(),
            is_plain: true,
        };
        let mut functions: Vec<(LocalId, FunctionId)> = Vec::new();
        ast.main.body.each_stat(&mut |stat| match &stat.kind {
            StatKind::Local { vars, values } => look.assign(vars.iter().map(|id| Some(*id)), values),
            StatKind::Assign { targets, values } => {
                let locals = targets.iter().map(|target| match target.kind {
                    ExprKind::Local(id) => Some(id),
                    _ => None,
                });
                look.assign(locals, values);
                targets.iter().for_each(|target| look.replace(target));
            }
            StatKind::Function { target, .. } => {
                if let ExprKind::Local(id) = target.kind {
                    look.gets.entry(id).or_default().push(None);
                }
                look.replace(target);
            }
            StatKind::Compound { target, .. } => {
                if let ExprKind::Local(id) = target.kind {
                    look.gets.entry(id).or_default().push(None);
                }
                look.replace(target);
            }
            StatKind::LocalFunction { var, func } => functions.push((*var, func.id)),
            StatKind::GenericFor { vars, values, .. } => {
                // What is in a list belongs to whoever has the list.
                let list = match &values[..] {
                    [Expr { kind: ExprKind::Call(call), .. }] => call.args.first(),
                    [list, ..] => Some(list),
                    [] => None,
                };
                vars.iter().for_each(|id| look.gets.entry(*id).or_default().push(list));
            }
            _ => {}
        });
        for (id, local) in ast.locals.iter().enumerate() {
            if let ([Some(Expr { kind: ExprKind::Function(func), .. })], false) =
                (look.gets.get(&id).map_or(&[][..], Vec::as_slice), local.assigned())
            {
                functions.push((id, func.id));
            }
        }
        look.named = functions.into_iter().filter(|(id, _)| !ast.locals[*id].assigned()).collect();
        let mut is_plain = true;
        ast.main.body.each_expr(&mut |expr| {
            is_plain &= match &expr.kind {
                ExprKind::Global(name) => !matches!(&**name, "setmetatable" | "getfenv" | "setfenv" | "loadstring"),
                ExprKind::Field(_, name, _) => &**name != "freeze",
                _ => true,
            };
        });
        look.is_plain = is_plain;
        look
    }

    fn assign(&mut self, locals: impl Iterator<Item = Option<LocalId>>, values: &'t [Expr]) {
        for (at, id) in locals.enumerate() {
            let Some(id) = id else { continue };
            let is_cut = values.last().is_some_and(Expr::is_multi) && at + 1 >= values.len();
            // Without a value it is nil, and nil can't be changed.
            match values.get(at) {
                Some(value) => self.gets.entry(id).or_default().push(Some(value)),
                None if is_cut => self.gets.entry(id).or_default().push(None),
                None => {}
            }
        }
    }

    fn replace(&mut self, target: &'t Expr) {
        match &target.kind {
            ExprKind::Global(name) => {
                self.replaced.insert(name);
            }
            // "math.floor = ..." or "string.trim = ..."
            ExprKind::Field(object, ..) | ExprKind::Index(object, _) => {
                if let ExprKind::Global(name) = &object.kind {
                    self.replaced.insert(name);
                }
            }
            _ => {}
        }
    }

    /// The kinds of values that this can have.
    fn kinds(&self, expr: &Expr) -> Kinds {
        match &expr.kind {
            ExprKind::Nil => NIL,
            ExprKind::Bool(is) => [FALSE, TRUE][usize::from(*is)],
            ExprKind::Number(_) => NUMBER,
            ExprKind::Str(_) | ExprKind::Interp(..) => TEXT,
            ExprKind::Table(_) => TABLE,
            ExprKind::Function(_) => FUNCTION,
            ExprKind::Group(inner) | ExprKind::Let(_, inner) => self.kinds(inner),
            ExprKind::Unary(UnOp::Not, _) => TRUE | FALSE,
            ExprKind::Unary(UnOp::Len, inner) if self.is_own_table(inner) || self.kinds(inner) == TEXT => NUMBER,
            ExprKind::Unary(UnOp::Neg, inner) if self.kinds(inner) == NUMBER => NUMBER,
            ExprKind::Binary(op, a, b) => match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => TRUE | FALSE,
                BinOp::And => self.kinds(a) & NO | self.kinds(b),
                BinOp::Or => self.kinds(a) & !NO | self.kinds(b),
                BinOp::Concat if (self.kinds(a) | self.kinds(b)) & !(TEXT | NUMBER) == 0 => TEXT,
                _ if self.kinds(a) | self.kinds(b) == NUMBER => NUMBER,
                _ => ANY,
            },
            ExprKind::IfElse(parts) => self.kinds(&parts[1]) | self.kinds(&parts[2]),
            _ => self.flow.value(expr).map_or(ANY, |value| value.kinds),
        }
    }

    /// A table that this function made, or one that the script only reads. So it has no metatable.
    fn is_own_table(&self, expr: &Expr) -> bool {
        let expr = expr.ungrouped();
        self.is_plain
            && (matches!(expr.kind, ExprKind::Table(_))
                || self.flow.value(expr).is_some_and(|value| {
                    value.is(TABLE) && matches!(value.what, What::Site(_) | What::Fresh(_) | What::Fixed(_))
                }))
    }

    /// Whose table or object this is: the effect that a change of it has.
    fn owner(&self, expr: &Expr, function: FunctionId, seen: &mut Vec<LocalId>) -> Effects {
        match &expr.kind {
            ExprKind::Local(id) => {
                let local = &self.ast.locals[*id];
                if local.home != function {
                    return CHANGES_CAPTURED;
                }
                if seen.contains(id) {
                    return 0;
                }
                seen.push(*id);
                let first = if local.kind == LocalKind::Parameter { CHANGES_ARGUMENT } else { 0 };
                let gets = self.gets.get(id).map_or(&[][..], Vec::as_slice);
                // Another function can give it a value too.
                let is_shared = local.writes.iter().any(|place| place.function != function);
                gets.iter().fold(if is_shared { first | CHANGES_CAPTURED } else { first }, |all, value| {
                    all | value.map_or(CHANGES_OBJECT, |value| self.owner(value, function, seen))
                })
            }
            ExprKind::Vararg => CHANGES_ARGUMENT,
            ExprKind::Global(_) => CHANGES_GLOBAL,
            // What is in a table can belong to somebody else.
            ExprKind::Table(items) => items.iter().fold(0, |all, item| {
                let (TableItem::Positional(value) | TableItem::Named(_, _, value) | TableItem::Keyed(_, value)) = item;
                all | self.owner(value, function, seen)
            }),
            ExprKind::Field(object, ..) | ExprKind::Index(object, _) => {
                self.owner(object, function, seen) | CHANGES_OBJECT
            }
            ExprKind::Group(inner) | ExprKind::Let(_, inner) => self.owner(inner, function, seen),
            ExprKind::Binary(BinOp::And | BinOp::Or, a, b) => {
                self.owner(a, function, seen) | self.owner(b, function, seen)
            }
            ExprKind::IfElse(parts) => self.owner(&parts[1], function, seen) | self.owner(&parts[2], function, seen),
            ExprKind::Nil
            | ExprKind::Bool(_)
            | ExprKind::Number(_)
            | ExprKind::Str(_)
            | ExprKind::Function(_)
            | ExprKind::Interp(..) => 0,
            _ => CHANGES_OBJECT,
        }
    }

    /// The effect of changing this very table, and not one that is in it.
    fn change(&self, expr: &Expr, function: FunctionId) -> Effects {
        match &expr.ungrouped().kind {
            ExprKind::Table(_) => 0,
            // Every value of this variable is a table that is made right there.
            ExprKind::Local(id) if self.is_own_variable(*id, function) => 0,
            _ => self.owner(expr, function, &mut Vec::new()),
        }
    }

    fn is_own_variable(&self, id: LocalId, function: FunctionId) -> bool {
        let local = &self.ast.locals[id];
        local.home == function
            && !matches!(local.kind, LocalKind::Parameter | LocalKind::LoopVariable)
            && local.writes.iter().all(|place| place.function == function)
            && self.gets.get(&id).is_some_and(|gets| {
                gets.iter().all(|value| value.is_some_and(|value| matches!(value.kind, ExprKind::Table(_))))
            })
    }

    fn block(&self, block: &'t Block, function: FunctionId, own: &mut Own) {
        for stat in block.stats.iter().filter(|stat| self.flow.paths.is_reached(stat.span.start)) {
            self.stat(stat, function, own);
        }
    }

    fn stat(&self, stat: &'t Stat, function: FunctionId, own: &mut Own) {
        let at = stat.span.start;
        match &stat.kind {
            StatKind::Compound { target, op, value } => {
                own.summary.add(self.operation(*op, self.of(target), self.of(value)), Why::Here(at));
                if !matches!(target.kind, ExprKind::Local(_) | ExprKind::Global(_)) {
                    self.expr(target, function, own);
                }
            }
            StatKind::NumericFor { from, to, step, .. } => {
                if [Some(from), Some(to), step.as_ref()].iter().flatten().any(|value| self.kinds(value) != NUMBER) {
                    own.summary.add(FAILS, Why::Here(at));
                }
                // A step of 0 is an error too, but not in Luau: that loop never ends.
            }
            StatKind::GenericFor { values, .. } => {
                let is_known = match &values[..] {
                    [Expr { kind: ExprKind::Call(call), .. }] => {
                        self.library(call).is_some_and(|name| matches!(name.as_str(), "pairs" | "ipairs"))
                    }
                    [list] => self.is_own_table(list),
                    _ => false,
                };
                if !is_known {
                    let is_table = matches!(&values[..], [list] if self.kinds(list) == TABLE);
                    let effects = if is_table { HIDDEN | FAILS } else { EVERYTHING };
                    own.summary.add(effects, Why::Here(at));
                }
            }
            StatKind::Error => own.summary.add(EVERYTHING, Why::Here(at)),
            _ => {}
        }
        stat.parts(&mut |part| match part {
            Part::Expr(expr) | Part::Maybe(expr) => self.expr(expr, function, own),
            Part::Target(target) => target.target_parts(&mut |part| {
                if let Part::Expr(expr) | Part::Maybe(expr) = part {
                    self.expr(expr, function, own);
                }
            }),
            Part::Block(block) => self.block(block, function, own),
            Part::Writes(place) => self.write(place, at, function, own),
            _ => {}
        });
    }

    fn write(&self, place: Place<'t>, at: u32, function: FunctionId, own: &mut Own) {
        let effects = match place {
            Place::Local(id) if self.ast.locals[id].home == function => 0,
            Place::Local(_) => CHANGES_CAPTURED,
            Place::Global(_) => CHANGES_GLOBAL,
            Place::Field(object, _) => self.change_field(object, function),
            Place::Index(object, key) => {
                let is_fine = match self.kinds(key) {
                    NUMBER => match self.flow.value(key).map(|value| &value.what) {
                        Some(What::Numbers(range)) => !range.nan,
                        _ => matches!(key.kind, ExprKind::Number(number) if !number.is_nan()),
                    },
                    // Neither nil nor "not a number", which can't be keys.
                    kinds => kinds & (NILS | NUMBER) == 0,
                };
                self.change_field(object, function) | if is_fine { 0 } else { FAILS }
            }
        };
        own.summary.add(effects, Why::Here(at));
    }

    fn change_field(&self, object: &Expr, function: FunctionId) -> Effects {
        let kinds = self.kinds(object);
        let fails = if self.is_own_table(object) {
            0
        } else if kinds == TABLE {
            // It can be frozen.
            FAILS | HIDDEN
        } else {
            FAILS | HIDDEN | if kinds & OTHER != 0 { CHANGES_OBJECT } else { 0 }
        };
        self.change(object, function) | fails
    }

    fn of(&self, expr: &Expr) -> (Kinds, bool) {
        (self.kinds(expr), self.is_own_table(expr))
    }

    fn operation(&self, op: BinOp, (a, _): (Kinds, bool), (b, _): (Kinds, bool)) -> Effects {
        let has_table = |kinds: Kinds| kinds & (TABLE | OTHER) != 0;
        let is_fine = match op {
            BinOp::And | BinOp::Or => return 0,
            // Only two tables or two objects are compared by a function.
            BinOp::Eq | BinOp::Ne => {
                let both = a & b & (TABLE | OTHER) != 0;
                return if both && !self.is_plain || a & b & OTHER != 0 { HIDDEN } else { 0 };
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => a | b == NUMBER || a | b == TEXT,
            BinOp::Concat => (a | b) & !(NUMBER | TEXT) == 0,
            _ => a | b == NUMBER,
        };
        match is_fine {
            true => 0,
            false if has_table(a) || has_table(b) => FAILS | HIDDEN,
            false => FAILS,
        }
    }

    fn expr(&self, expr: &'t Expr, function: FunctionId, own: &mut Own) {
        let here = Why::Here(expr.span.start);
        match &expr.kind {
            ExprKind::Binary(op, a, b) => own.summary.add(self.operation(*op, self.of(a), self.of(b)), here),
            ExprKind::Unary(UnOp::Neg, inner) => {
                own.summary.add(self.operation(BinOp::Sub, self.of(inner), self.of(inner)), here);
            }
            ExprKind::Unary(UnOp::Len, inner) => {
                if !self.is_own_table(inner) && self.kinds(inner) != TEXT {
                    let hidden = if self.kinds(inner) & (TABLE | OTHER) != 0 { HIDDEN } else { 0 };
                    own.summary.add(FAILS | hidden, here);
                }
            }
            ExprKind::Interp(_, values) => {
                if values.iter().any(|value| self.kinds(value) & (TABLE | OTHER) != 0 && !self.is_own_table(value)) {
                    own.summary.add(HIDDEN | FAILS, here);
                }
            }
            ExprKind::Field(object, ..) | ExprKind::Index(object, _) => {
                let is_library =
                    matches!(&object.kind, ExprKind::Global(name) if &**name != "Enum" && self.is_library(name));
                if !is_library && !self.is_own_table(object) && self.kinds(object) != TEXT {
                    let is_table = self.kinds(object) == TABLE;
                    own.summary.add(if is_table && self.is_plain { HIDDEN } else { HIDDEN | FAILS }, here);
                }
            }
            ExprKind::Call(call) => self.call(call, function, own),
            ExprKind::Table(items) => {
                let can_fail = |item: &TableItem| matches!(item, TableItem::Keyed(key, _) if self.kinds(key) & NILS != 0 || self.kinds(key) & NUMBER != 0 && !matches!(key.kind, ExprKind::Number(_)));
                if items.iter().any(can_fail) {
                    own.summary.add(FAILS, here);
                }
            }
            ExprKind::Error => own.summary.add(EVERYTHING, here),
            _ => {}
        }
        expr.parts(&mut |part| {
            if let Part::Expr(inner) | Part::Maybe(inner) = part {
                self.expr(inner, function, own);
            }
        });
    }

    fn is_library(&self, name: &str) -> bool {
        const KNOWN: [&str; 21] = [
            "math",
            "string",
            "table",
            "bit32",
            "buffer",
            "utf8",
            "os",
            "task",
            "coroutine",
            "Enum",
            "Vector3",
            "Vector2",
            "CFrame",
            "Color3",
            "UDim",
            "UDim2",
            "Instance",
            "TweenInfo",
            "BrickColor",
            "Random",
            "vector",
        ];
        KNOWN.contains(&name) && !self.replaced.contains(name)
    }

    /// The name of a function of Luau or Roblox: "math.floor" or "print".
    fn library(&self, call: &Call) -> Option<String> {
        if call.method.is_some() {
            return None;
        }
        match &call.func.kind {
            ExprKind::Global(name) if !self.replaced.contains(&**name) => Some(name.to_string()),
            ExprKind::Field(object, name, _) => match &object.kind {
                ExprKind::Global(library) if self.is_library(library) => Some(format!("{library}.{name}")),
                _ => None,
            },
            _ => None,
        }
    }

    /// The function of this script that an expression certainly is.
    fn known_function(&self, expr: &Expr) -> Option<FunctionId> {
        match &expr.ungrouped().kind {
            ExprKind::Local(id) => self.named.get(id).copied().or_else(|| self.details.callee[*id]),
            ExprKind::Function(func) => Some(func.id),
            _ => None,
        }
    }

    fn call(&self, call: &'t Call, function: FunctionId, own: &mut Own) {
        let at = call.name_at();
        let given = |args: &[Expr]| args.iter().fold(0, |all, arg| all | self.owner(arg, function, &mut Vec::new()));
        if let (None, Some(callee)) = (&call.method, self.known_function(&call.func)) {
            // It may be a variable that has no value yet.
            let is_there = match &call.func.kind {
                ExprKind::Local(id) => {
                    self.ast.locals[*id].kind == LocalKind::Function || self.kinds(&call.func) == FUNCTION
                }
                _ => true,
            };
            own.summary.add(if is_there { 0 } else { FAILS }, Why::Here(at));
            own.calls.push(Edge { at, callee, arguments: given(&call.args), is_caught: false });
            return;
        }
        if let Some((name, _)) = &call.method {
            let waits = if pauses(name) { PAUSES } else { 0 };
            let kinds = self.kinds(&call.func);
            let is_object = matches!(&call.func.kind, ExprKind::Global(name) if matches!(&**name, "game" | "workspace" | "script") && !self.replaced.contains(&**name))
                || self
                    .flow
                    .value(&call.func)
                    .is_some_and(|value| value.is(OTHER) && matches!(value.what, What::Object(..)));
            let effects = if kinds == TEXT {
                FAILS
            } else if is_object && api().methods.contains_key(&**name) {
                let only_looks = ["Get", "Find", "Is", "WaitFor"].iter().any(|start| name.starts_with(start));
                FAILS | waits | if only_looks { 0 } else { CHANGES_OBJECT }
            } else {
                EVERYTHING
            };
            return own.summary.add(effects, Why::Here(at));
        }
        let Some(name) = self.library(call) else { return own.summary.add(EVERYTHING, Why::Here(at)) };
        let first = call.args.first();
        let is_plain = |arg: &Expr| self.kinds(arg) & (TABLE | OTHER) == 0 || self.is_own_table(arg);
        let effects = match name.as_str() {
            "type" | "typeof" | "rawequal" | "tonumber" if first.is_some() => 0,
            "tostring" if first.is_some_and(is_plain) => 0,
            "tostring" => HIDDEN | FAILS,
            "os.clock" | "os.time" | "tick" | "time" if call.args.is_empty() => 0,
            "print" | "warn" => CHANGES_OBJECT | if call.args.iter().all(is_plain) { 0 } else { HIDDEN | FAILS },
            "math.abs" | "math.ceil" | "math.floor" | "math.max" | "math.min" | "math.sqrt" | "math.sin"
            | "math.cos" | "math.tan" | "math.exp" | "math.log" | "math.round" | "math.sign"
                if first.is_some() && call.args.iter().all(|arg| self.kinds(arg) == NUMBER) =>
            {
                0
            }
            "assert" if first.is_some_and(|arg| self.kinds(arg) & NO == 0) => 0,
            "error" | "assert" => FAILS,
            "select" | "rawget" | "rawlen" | "next" | "unpack" => FAILS,
            "pairs" | "ipairs" if first.is_some_and(|arg| self.is_own_table(arg)) => 0,
            "pairs" | "ipairs" => FAILS | HIDDEN,
            "setmetatable" | "rawset" => FAILS | first.map_or(0, |table| self.change(table, function)),
            "pcall" | "xpcall" => {
                let count = if name == "pcall" { 1 } else { 2 };
                let known: Vec<_> = call.args.iter().take(count).map(|arg| self.known_function(arg)).collect();
                if known.len() < count || known.contains(&None) {
                    EVERYTHING
                } else {
                    let arguments = given(call.args.get(count..).unwrap_or_default());
                    own.calls.extend(known.into_iter().flatten().map(|callee| Edge {
                        at,
                        callee,
                        arguments,
                        is_caught: true,
                    }));
                    0
                }
            }
            "table.sort" if call.args.len() > 1 => EVERYTHING,
            "table.insert" | "table.remove" | "table.sort" | "table.clear" | "table.freeze" => {
                FAILS | first.map_or(0, |table| self.change(table, function))
            }
            "table.move" => {
                FAILS
                    | call.args.last().map_or(0, |to| self.change(to, function))
                    | first.map_or(0, |from| self.change(from, function))
            }
            "table.foreach" | "table.foreachi" => EVERYTHING,
            // It can get a function that makes the new text.
            "string.gsub" if call.args.get(2).is_none_or(|new| self.kinds(new) & !(TEXT | NUMBER) != 0) => EVERYTHING,
            "wait" | "task.wait" => FAILS | PAUSES,
            "Instance.new" => FAILS,
            _ => match name.split_once('.') {
                Some(("buffer", what)) if what.starts_with("write") || matches!(what, "fill" | "copy") => {
                    FAILS | first.map_or(0, |buffer| self.owner(buffer, function, &mut Vec::new()))
                }
                Some(("task" | "coroutine", _)) | None => EVERYTHING,
                // They make a new value, and refuse what they can't use.
                Some(_) => FAILS | HIDDEN,
            },
        };
        own.summary.add(effects, Why::Here(at));
    }
}
