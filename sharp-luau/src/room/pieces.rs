//! What a function of a script is made of, and whether that is all something a closed room can do.

use std::collections::HashSet;

use super::{is_allowed, Operator, Piece};
use crate::ast::*;

/// Functions that call each other further than this are nothing small any more.
const DEEP: usize = 8;

/// The functions of a script, by who has them.
pub struct Functions<'t> {
    ast: &'t Ast,
    all: Vec<Option<&'t Function>>,
    /// The function that a variable always stands for.
    named: Vec<Option<FunctionId>>,
    /// The variable of each function that has only one.
    names: Vec<Option<LocalId>>,
    /// Globals that the script gives another meaning, and libraries that it changes.
    replaced: HashSet<&'t str>,
    /// The script can change what every name means.
    is_open: bool,
}

impl<'t> Functions<'t> {
    pub fn new(ast: &'t Ast) -> Self {
        let mut found = Self {
            ast,
            all: ast.functions(),
            named: vec![None; ast.locals.len()],
            names: vec![None; ast.parents.len()],
            replaced: HashSet::new(),
            is_open: false,
        };
        let mut pairs = Vec::new();
        let mut replaced = HashSet::new();
        let mut replace = |target: &'t Expr| {
            let mut object = target;
            while let ExprKind::Field(inner, ..) | ExprKind::Index(inner, _) | ExprKind::Group(inner) = &object.kind {
                object = inner;
            }
            if let ExprKind::Global(name) = &object.kind {
                replaced.insert(&**name);
            }
        };
        let mut is_open = false;
        ast.main.body.walk(
            &mut |stat| match &stat.kind {
                StatKind::LocalFunction { var, func } => pairs.push((*var, func.id)),
                StatKind::Local { vars, values } => {
                    for (var, value) in vars.iter().zip(values) {
                        if let ExprKind::Function(func) = &value.ungrouped().kind {
                            pairs.push((*var, func.id));
                        }
                    }
                }
                StatKind::Function { target, .. } | StatKind::Compound { target, .. } => replace(target),
                StatKind::Assign { targets, .. } => targets.iter().for_each(&mut replace),
                _ => {}
            },
            &mut |expr| {
                is_open |= matches!(&expr.kind, ExprKind::Global(name) if matches!(&**name, "getfenv" | "setfenv" | "loadstring"));
            },
        );
        for (var, function) in pairs.into_iter().filter(|(var, _)| !ast.locals[*var].assigned()) {
            found.named[var] = Some(function);
            found.names[function] = Some(var);
        }
        found.replaced = replaced;
        found.is_open = is_open;
        found
    }

    /// Whether a global is certainly what Luau made it. For "math.floor", ask about "math".
    pub fn is_builtin(&self, name: &str) -> bool {
        !self.is_open && !self.replaced.contains(name)
    }

    /// What one of the functions is made of.
    pub fn piece(&self, id: FunctionId) -> Option<Piece<'t>> {
        let mut look = Look {
            of: self,
            piece: Piece { id, known: Vec::new(), functions: Vec::new(), operations: Vec::new() },
            around: Vec::new(),
        };
        look.function(id, self.all.get(id).copied().flatten()?);
        look.piece.operations.sort_unstable();
        look.piece.operations.dedup();
        Some(look.piece)
    }
}

impl<'t> Piece<'t> {
    /// The fields that it reads of a table from outside, if it does nothing else with that table.
    pub fn fields_of(&self, table: LocalId) -> Option<Vec<&'t str>> {
        let (mut uses, mut names) = (0, Vec::new());
        for (_, function) in &self.functions {
            function.body.walk(&mut |_| {}, &mut |expr| match &expr.kind {
                ExprKind::Local(id) if *id == table => uses += 1,
                ExprKind::Field(object, name, _) if matches!(object.kind, ExprKind::Local(id) if id == table) => {
                    names.push(&**name);
                }
                _ => {}
            });
        }
        let is_all = uses == names.len();
        names.sort_unstable();
        names.dedup();
        is_all.then_some(names)
    }
}

struct Look<'t, 'f> {
    of: &'f Functions<'t>,
    piece: Piece<'t>,
    /// The functions that are looked at right now, from the outside to the inside.
    around: Vec<FunctionId>,
}

impl<'t> Look<'t, '_> {
    /// Every name that isn't on the list of a room makes it refuse the whole piece.
    fn has(&mut self, name: &str) {
        self.piece.operations.push(name.to_owned());
    }

    fn function(&mut self, id: FunctionId, function: &'t Function) {
        if function.is_vararg {
            self.has("any number of arguments");
        }
        if self.around.len() >= DEEP {
            return self.has("too many functions");
        }
        self.around.push(id);
        self.block(&function.body);
        self.around.pop();
        self.piece.functions.push((self.of.names[id], function));
    }

    fn block(&mut self, block: &'t Block) {
        block.stats.iter().for_each(|stat| self.stat(stat));
    }

    fn stat(&mut self, stat: &'t Stat) {
        match &stat.kind {
            StatKind::Local { .. } => self.has("locals"),
            StatKind::Assign { targets, .. } => {
                self.has("assignment");
                targets.iter().for_each(|target| self.target(target));
            }
            StatKind::Compound { target, op, .. } => {
                self.has("compound");
                self.has(Operator::Two(*op).name());
                self.target(target);
            }
            StatKind::While { .. } => self.has("while"),
            StatKind::Repeat { .. } => self.has("repeat"),
            StatKind::NumericFor { .. } => self.has("for"),
            StatKind::GenericFor { .. } => self.has("generic-for"),
            StatKind::Return(_) => self.has("return"),
            StatKind::Break => self.has("break"),
            StatKind::Continue => self.has("continue"),
            StatKind::Call(_) | StatKind::Do(_) | StatKind::If { .. } | StatKind::Type(_) => {}
            StatKind::LocalFunction { .. } | StatKind::Function { .. } => self.has("a function in a function"),
            StatKind::Error => self.has("something that isn't Luau"),
        }
        stat.parts(&mut |part| match part {
            Part::Expr(expr) | Part::Maybe(expr) => self.expr(expr),
            Part::Target(target) => target.target_parts(&mut |part| {
                if let Part::Expr(expr) | Part::Maybe(expr) = part {
                    self.expr(expr);
                }
            }),
            Part::Block(block) => self.block(block),
            _ => {}
        });
    }

    fn target(&mut self, target: &Expr) {
        match &target.kind {
            ExprKind::Local(id) if Some(&self.of.ast.locals[*id].home) == self.around.last() => {}
            ExprKind::Field(..) | ExprKind::Index(..) => self.has("index"),
            _ => self.has("a variable from outside that changes"),
        }
    }

    fn expr(&mut self, expr: &'t Expr) {
        match &expr.kind {
            ExprKind::Nil | ExprKind::Bool(_) | ExprKind::Number(_) | ExprKind::Str(_) | ExprKind::Group(_) => {}
            ExprKind::Local(id) => return self.variable(*id),
            ExprKind::Field(library, name, _) if matches!(library.kind, ExprKind::Global(_)) => {
                let is_number = matches!(&library.kind, ExprKind::Global(library) if &**library == "math" && self.of.is_builtin("math"))
                    && matches!(&**name, "huge" | "pi");
                return if !is_number {
                    self.has("a global")
                };
            }
            ExprKind::Field(..) | ExprKind::Index(..) => self.has("index"),
            ExprKind::Call(call) => return self.call(call),
            ExprKind::Table(_) => self.has("table"),
            ExprKind::Unary(UnOp::Len, _) => {
                self.has("#table");
                self.has("#text");
            }
            ExprKind::Unary(op, _) => self.has(Operator::One(*op).name()),
            ExprKind::Binary(op, ..) => self.has(Operator::Two(*op).name()),
            ExprKind::IfElse(_) => self.has("if-else"),
            ExprKind::Interp(..) => self.has("interpolation"),
            ExprKind::Global(_) => self.has("a global"),
            ExprKind::Function(_) => return self.has("a function in a function"),
            ExprKind::Vararg => self.has("any number of arguments"),
            ExprKind::Let(..) => self.has("a variable in a condition"),
            ExprKind::Error => self.has("something that isn't Luau"),
        }
        self.parts(expr);
    }

    fn parts(&mut self, expr: &'t Expr) {
        expr.parts(&mut |part| {
            if let Part::Expr(inner) | Part::Maybe(inner) = part {
                self.expr(inner);
            }
        });
    }

    fn variable(&mut self, id: LocalId) {
        let local = &self.of.ast.locals[id];
        if Some(&local.home) == self.around.last() {
            return;
        }
        self.has("upvalue");
        if local.assigned() {
            self.has("a variable from outside that changes");
        } else if self.of.named[id].is_some() {
            self.has("a function as a value");
        } else if !self.piece.known.contains(&id) {
            self.piece.known.push(id);
        }
    }

    fn call(&mut self, call: &'t Call) {
        let library = match (&call.method, &call.func.kind) {
            (Some((name, _)), _) => {
                self.expr(&call.func);
                Some(format!("string.{name}"))
            }
            (None, ExprKind::Global(name)) if self.of.is_builtin(name) => Some(name.to_string()),
            (None, ExprKind::Field(library, name, _)) => match &library.kind {
                ExprKind::Global(library) if self.of.is_builtin(library) => Some(format!("{library}.{name}")),
                _ => None,
            },
            _ => None,
        };
        match (&call.func.kind, library) {
            // It would call a function that it gets, and the order in which it does that is its own matter.
            (_, Some(name)) if name == "table.sort" && call.args.len() > 1 => self.has("a call of something unknown"),
            (_, Some(name)) => self.has(if is_allowed(&name) { &name } else { "a call of something unknown" }),
            (ExprKind::Local(id), None) => match self.of.named[*id] {
                Some(function) if self.around.last() == Some(&function) => self.has("function-call"),
                // It is in the list already, or calls the one that calls it.
                Some(function) if self.around.contains(&function) => self.has("functions that call each other"),
                Some(function) => {
                    self.has("function-call");
                    if !self.piece.functions.iter().any(|(_, other)| other.id == function) {
                        match self.of.all[function] {
                            Some(callee) => self.function(function, callee),
                            None => self.has("a call of something unknown"),
                        }
                    }
                }
                None => self.has("a call of something unknown"),
            },
            _ => self.has("a call of something unknown"),
        }
        call.args.iter().for_each(|arg| self.expr(arg));
    }
}
