//! The syntax tree. Names are already resolved to locals or globals.

use std::collections::HashMap;
use std::rc::Rc;

use crate::diag::Span;
pub use crate::notes::*;

/// Index into [`Ast::locals`].
pub type LocalId = usize;

/// Index into [`Ast::parents`].
pub type FunctionId = usize;

/// The script itself, which is a function too.
pub const MAIN: FunctionId = 0;

pub struct Ast {
    pub main: Function,
    pub locals: Vec<Local>,
    /// For each function, the one that it is written in. The script is in itself.
    pub parents: Vec<FunctionId>,
    /// `value :: Type`: the types, by where the value is. The values stand in the tree as if there were no type.
    pub casts: HashMap<Span, TypeNote>,
    /// Every place in the text that only says something about types, with the ":" in front of it. From top to bottom.
    pub types: Vec<Span>,
}

impl Ast {
    /// By their numbers. Those in types aren't in the tree.
    pub fn functions(&self) -> Vec<Option<&Function>> {
        let mut functions = vec![None; self.parents.len()];
        functions[MAIN] = Some(&self.main);
        let mut inner: Vec<&Function> = Vec::new();
        self.main.body.each_stat(&mut |stat| {
            if let StatKind::LocalFunction { func, .. } | StatKind::Function { func, .. } = &stat.kind {
                inner.push(func);
            }
        });
        self.main.body.each_expr(&mut |expr| {
            if let ExprKind::Function(func) = &expr.kind {
                inner.push(func);
            }
        });
        inner.into_iter().for_each(|func| functions[func.id] = Some(func));
        functions
    }
}

#[derive(Debug)]
pub struct Local {
    pub name: Rc<str>,
    pub span: Span,
    pub kind: LocalKind,
    /// The type that is written behind its name.
    pub note: Option<Box<TypeNote>>,
    /// The function that declares it.
    pub home: FunctionId,
    /// Where it is assigned to after its declaration, from top to bottom. `x += 1` both reads and writes.
    pub writes: Vec<Use>,
    pub reads: Vec<Use>,
    /// Used by a function nested in the one that declares it. Then there is something in `inner_uses`.
    pub captured: bool,
    /// `export local x`: other scripts get what it has once this one is loaded, and nobody can change it from then on.
    pub is_exported: bool,
}

/// A place where a local is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Use {
    pub span: Span,
    /// The function that the place is in, which can be one inside the function that declares the local.
    pub function: FunctionId,
    /// Only the type checker sees it, as in `type T = typeof(x)`. It isn't in the tree.
    pub in_type: bool,
}

impl Local {
    /// Assigned to after its declaration.
    pub fn assigned(&self) -> bool {
        !self.writes.is_empty()
    }

    /// Each use of it by a function nested in the one that declares it.
    pub fn inner_uses(&self) -> impl Iterator<Item = &Use> {
        self.writes.iter().chain(&self.reads).filter(|place| place.function != self.home)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKind {
    Variable,
    Constant,
    Parameter,
    LoopVariable,
    Function,
}

#[derive(Debug, Default)]
pub struct Function {
    pub id: FunctionId,
    pub name: Option<Rc<str>>,
    pub params: Vec<LocalId>,
    /// The method form `function a:b()` declares a hidden `self`.
    pub is_method: bool,
    pub is_vararg: bool,
    pub generics: Vec<Generic>,
    /// The type of each value in `...`
    pub rest: Option<Box<TypeNote>>,
    pub returns: Option<Box<TypeNote>>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Default)]
pub struct Block {
    pub stats: Vec<Stat>,
    /// Where the block ends, for errors about missing code.
    pub end: Span,
}

#[derive(Debug)]
pub struct Stat {
    pub kind: StatKind,
    pub span: Span,
}

#[derive(Debug)]
pub enum StatKind {
    Local {
        vars: Vec<LocalId>,
        values: Vec<Expr>,
    },
    LocalFunction {
        var: LocalId,
        func: Function,
    },
    /// `function a.b.c()`; the target is an assignable expression.
    Function {
        target: Expr,
        func: Function,
    },
    Assign {
        targets: Vec<Expr>,
        values: Vec<Expr>,
    },
    Compound {
        target: Expr,
        op: BinOp,
        value: Expr,
    },
    Call(Expr),
    Do(Block),
    While {
        cond: Expr,
        body: Block,
    },
    Repeat {
        body: Block,
        cond: Expr,
    },
    If {
        arms: Vec<(Expr, Block)>,
        otherwise: Option<Block>,
    },
    NumericFor {
        var: LocalId,
        from: Expr,
        to: Expr,
        step: Option<Expr>,
        body: Block,
    },
    GenericFor {
        vars: Vec<LocalId>,
        values: Vec<Expr>,
        body: Block,
    },
    Return(Vec<Expr>),
    Break,
    Continue,
    /// A type declaration, which does nothing at run time.
    Type(Box<Alias>),
    Error,
}

#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug)]
pub enum ExprKind {
    Nil,
    Bool(bool),
    Number(f64),
    Str(Rc<[u8]>),
    Vararg,
    Local(LocalId),
    Global(Rc<str>),
    /// `a.b`
    Field(Box<Expr>, Rc<str>, Span),
    /// `a[b]`
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Call>),
    Function(Box<Function>),
    Table(Vec<TableItem>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    IfElse(Box<[Expr; 3]>),
    /// `local x = value` as the condition of an `if` or `while`. Only what runs when it is true sees the local.
    Let(LocalId, Box<Expr>),
    /// One more string than expressions.
    Interp(Vec<Rc<[u8]>>, Vec<Expr>),
    /// Parentheses cut multiple values to one.
    Group(Box<Expr>),
    Error,
}

#[derive(Debug)]
pub struct Call {
    pub func: Expr,
    pub method: Option<(Rc<str>, Span)>,
    pub args: Vec<Expr>,
}

impl Call {
    /// Whether a name or a path stands in front of the arguments, and not "a[1]" or another call.
    pub fn has_name(&self) -> bool {
        self.method.is_some()
            || matches!(self.func.kind, ExprKind::Local(_) | ExprKind::Global(_) | ExprKind::Field(..))
    }

    /// Where the last name in front of the arguments starts, or else the last sign there.
    pub fn name_at(&self) -> u32 {
        match (&self.method, &self.func.kind) {
            (Some((_, span)), _) | (None, ExprKind::Field(_, _, span)) => span.start,
            (None, ExprKind::Local(_) | ExprKind::Global(_)) => self.func.span.start,
            _ => self.func.span.end.saturating_sub(1),
        }
    }
}

#[derive(Debug)]
pub enum TableItem {
    Positional(Expr),
    Named(Rc<str>, Span, Expr),
    Keyed(Expr, Expr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Not,
    Neg,
    Len,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Mod,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl Expr {
    pub fn is_multi(&self) -> bool {
        matches!(self.kind, ExprKind::Call(_) | ExprKind::Vararg)
    }

    /// The expression inside any parentheses.
    pub fn ungrouped(&self) -> &Expr {
        match &self.kind {
            ExprKind::Group(inner) => inner.ungrouped(),
            _ => self,
        }
    }
}

/// A piece of what a statement or an expression does. [`Stat::parts`] and [`Expr::parts`] give them in the order in which
/// they happen.
#[derive(Clone, Copy, Debug)]
pub enum Part<'t> {
    /// Its value is needed. It has parts of its own.
    Expr(&'t Expr),
    /// The same, but it may be left out, such as `b` in `a and b`.
    Maybe(&'t Expr),
    /// It gets a value later on, and only what is needed to find it runs now. See [`Expr::target_parts`].
    Target(&'t Expr),
    /// It may run once, many times or never. Which of these it is depends on the statement. What it declares ends with
    /// it, except that the condition of `repeat` can still use that.
    Block(&'t Block),
    /// It is made, not called.
    Function(&'t Function),
    Reads(Place<'t>),
    Writes(Place<'t>),
    /// The local starts to exist, with its first value.
    Declares(LocalId),
    Calls(&'t Call),
}

/// What can be read and written.
#[derive(Clone, Copy, Debug)]
pub enum Place<'t> {
    Local(LocalId),
    Global(&'t Rc<str>),
    /// The object, and the name of the field.
    Field(&'t Expr, &'t Rc<str>),
    /// The object, and the key.
    Index(&'t Expr, &'t Expr),
}

impl Stat {
    /// What the statement does. This is the only list of what each kind of statement reads, writes and calls: whoever
    /// wants to know it asks here, so that nothing is forgotten in one of many places.
    ///
    /// Not in it are calls that nobody wrote: metamethods, and the function that a loop asks for the next value.
    pub fn parts<'t>(&'t self, tell: &mut dyn FnMut(Part<'t>)) {
        let each = |values: &'t [Expr], tell: &mut dyn FnMut(Part<'t>)| {
            values.iter().for_each(|value| tell(Part::Expr(value)));
        };
        match &self.kind {
            StatKind::Local { vars, values } => {
                each(values, tell);
                vars.iter().for_each(|var| tell(Part::Declares(*var)));
            }
            StatKind::LocalFunction { var, func } => {
                tell(Part::Declares(*var));
                tell(Part::Function(func));
            }
            StatKind::Function { target, func } => {
                tell(Part::Target(target));
                tell(Part::Function(func));
                target.place().into_iter().for_each(|place| tell(Part::Writes(place)));
            }
            StatKind::Assign { targets, values } => {
                targets.iter().for_each(|target| tell(Part::Target(target)));
                each(values, tell);
                targets.iter().filter_map(Expr::place).for_each(|place| tell(Part::Writes(place)));
            }
            StatKind::Compound { target, value, .. } => {
                tell(Part::Target(target));
                target.place().into_iter().for_each(|place| tell(Part::Reads(place)));
                tell(Part::Expr(value));
                target.place().into_iter().for_each(|place| tell(Part::Writes(place)));
            }
            StatKind::Call(call) => tell(Part::Expr(call)),
            StatKind::Do(block) => tell(Part::Block(block)),
            StatKind::While { cond, body } => {
                tell(Part::Expr(cond));
                tell(Part::Block(body));
            }
            StatKind::Repeat { body, cond } => {
                tell(Part::Block(body));
                tell(Part::Expr(cond));
            }
            StatKind::If { arms, otherwise } => {
                for (cond, block) in arms {
                    tell(Part::Expr(cond));
                    tell(Part::Block(block));
                }
                otherwise.iter().for_each(|block| tell(Part::Block(block)));
            }
            StatKind::NumericFor { var, from, to, step, body } => {
                [Some(from), Some(to), step.as_ref()].into_iter().flatten().for_each(|value| tell(Part::Expr(value)));
                tell(Part::Declares(*var));
                tell(Part::Block(body));
            }
            StatKind::GenericFor { vars, values, body } => {
                each(values, tell);
                vars.iter().for_each(|var| tell(Part::Declares(*var)));
                tell(Part::Block(body));
            }
            StatKind::Return(values) => each(values, tell),
            StatKind::Break | StatKind::Continue | StatKind::Type(_) | StatKind::Error => {}
        }
    }
}

impl Expr {
    /// What the expression does. Like [`Stat::parts`], this is the only list of it.
    pub fn parts<'t>(&'t self, tell: &mut dyn FnMut(Part<'t>)) {
        match &self.kind {
            ExprKind::Local(_) | ExprKind::Global(_) | ExprKind::Field(..) | ExprKind::Index(..) => {
                self.target_parts(tell);
                self.place().into_iter().for_each(|place| tell(Part::Reads(place)));
            }
            ExprKind::Call(call) => {
                tell(Part::Expr(&call.func));
                call.args.iter().for_each(|arg| tell(Part::Expr(arg)));
                tell(Part::Calls(call));
            }
            ExprKind::Function(func) => tell(Part::Function(func)),
            ExprKind::Table(items) => {
                for item in items {
                    match item {
                        TableItem::Positional(value) | TableItem::Named(_, _, value) => tell(Part::Expr(value)),
                        TableItem::Keyed(key, value) => {
                            tell(Part::Expr(key));
                            tell(Part::Expr(value));
                        }
                    }
                }
            }
            ExprKind::Unary(_, inner) | ExprKind::Group(inner) => tell(Part::Expr(inner)),
            ExprKind::Binary(op, a, b) => {
                tell(Part::Expr(a));
                tell(if matches!(op, BinOp::And | BinOp::Or) { Part::Maybe(b) } else { Part::Expr(b) });
            }
            ExprKind::IfElse(parts) => {
                let [cond, yes, no] = &**parts;
                tell(Part::Expr(cond));
                tell(Part::Maybe(yes));
                tell(Part::Maybe(no));
            }
            ExprKind::Let(var, value) => {
                tell(Part::Expr(value));
                tell(Part::Declares(*var));
            }
            ExprKind::Interp(_, values) => values.iter().for_each(|value| tell(Part::Expr(value))),
            ExprKind::Nil
            | ExprKind::Bool(_)
            | ExprKind::Number(_)
            | ExprKind::Str(_)
            | ExprKind::Vararg
            | ExprKind::Error => {}
        }
    }

    /// What has to run before a value can be put here: `a` and `b` of `a[b]`, but not reading what is there now.
    pub fn target_parts<'t>(&'t self, tell: &mut dyn FnMut(Part<'t>)) {
        match &self.kind {
            ExprKind::Field(object, ..) => tell(Part::Expr(object)),
            ExprKind::Index(object, key) => {
                tell(Part::Expr(object));
                tell(Part::Expr(key));
            }
            _ => {}
        }
    }

    /// Visits this and every expression in it, including those of nested functions.
    pub fn walk<'t>(&'t self, visit: &mut dyn FnMut(&'t Expr)) {
        Part::Expr(self).walk(&mut |_| {}, visit);
    }

    /// What this names, if it is something that can be read and written.
    pub fn place(&self) -> Option<Place<'_>> {
        Some(match &self.kind {
            ExprKind::Local(id) => Place::Local(*id),
            ExprKind::Global(name) => Place::Global(name),
            ExprKind::Field(object, name, _) => Place::Field(object, name),
            ExprKind::Index(object, key) => Place::Index(object, key),
            _ => return None,
        })
    }
}

impl Stat {
    /// Visits every expression in it, including those of nested functions.
    pub fn each_expr<'t>(&'t self, visit: &mut dyn FnMut(&'t Expr)) {
        self.parts(&mut |part| part.walk(&mut |_| {}, visit));
    }
}

impl Block {
    /// Visits every statement, including those of nested functions.
    pub fn each_stat<'t>(&'t self, visit: &mut dyn FnMut(&'t Stat)) {
        self.walk(&mut |stat| visit(stat), &mut |_| {});
    }

    /// Visits what is given back at each "return", but not at those of nested functions.
    pub fn each_return<'t>(&'t self, visit: &mut dyn FnMut(&'t [Expr])) {
        for stat in &self.stats {
            if let StatKind::Return(values) = &stat.kind {
                visit(values);
            }
            stat.parts(&mut |part| {
                if let Part::Block(block) = part {
                    block.each_return(visit);
                }
            });
        }
    }

    /// Visits every expression, including those of nested functions.
    pub fn each_expr<'t>(&'t self, visit: &mut dyn FnMut(&'t Expr)) {
        self.walk(&mut |_| {}, visit);
    }

    /// Visits every statement and every expression, each one before what is inside it.
    pub fn walk<'t>(&'t self, on_stat: &mut dyn FnMut(&'t Stat), on_expr: &mut dyn FnMut(&'t Expr)) {
        for stat in &self.stats {
            on_stat(stat);
            stat.parts(&mut |part| part.walk(on_stat, on_expr));
        }
    }
}

impl<'t> Part<'t> {
    fn walk(self, on_stat: &mut dyn FnMut(&'t Stat), on_expr: &mut dyn FnMut(&'t Expr)) {
        match self {
            Part::Expr(expr) | Part::Maybe(expr) => {
                on_expr(expr);
                expr.parts(&mut |part| part.walk(on_stat, on_expr));
            }
            Part::Target(expr) => {
                on_expr(expr);
                expr.target_parts(&mut |part| part.walk(on_stat, on_expr));
            }
            Part::Block(block) => block.walk(on_stat, on_expr),
            Part::Function(func) => func.body.walk(on_stat, on_expr),
            Part::Reads(_) | Part::Writes(_) | Part::Declares(_) | Part::Calls(_) => {}
        }
    }
}
