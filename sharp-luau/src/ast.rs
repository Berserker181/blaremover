//! The syntax tree. Names are already resolved to locals or globals.

use std::rc::Rc;

use crate::diag::Span;

/// Index into [`Ast::locals`].
pub type LocalId = usize;

pub struct Ast {
    pub main: Function,
    pub locals: Vec<Local>,
}

#[derive(Debug)]
pub struct Local {
    pub name: Rc<str>,
    pub span: Span,
    /// Assigned to after its declaration.
    pub assigned: bool,
    /// Used by a function nested in the one that declares it.
    pub captured: bool,
    pub reads: u32,
    pub kind: LocalKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKind {
    Variable,
    Constant,
    Parameter,
    LoopVariable,
    Function,
}

#[derive(Debug)]
pub struct Function {
    pub name: Option<Rc<str>>,
    pub params: Vec<LocalId>,
    /// The method form `function a:b()` declares a hidden `self`.
    pub is_method: bool,
    pub is_vararg: bool,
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
    Type,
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

impl Block {
    /// Visits every statement, including those of nested functions.
    pub fn each_stat(&self, visit: &mut dyn FnMut(&Stat)) {
        self.walk(&mut |stat| visit(stat), &mut |_| {});
    }

    /// Visits every expression, including those of nested functions.
    pub fn each_expr(&self, visit: &mut dyn FnMut(&Expr)) {
        self.walk(&mut |_| {}, visit);
    }

    fn walk(&self, on_stat: &mut dyn FnMut(&Stat), on_expr: &mut dyn FnMut(&Expr)) {
        for stat in &self.stats {
            on_stat(stat);
            match &stat.kind {
                StatKind::Local { values, .. } | StatKind::Return(values) => {
                    values.iter().for_each(|e| e.walk(on_stat, on_expr))
                }
                StatKind::LocalFunction { func, .. } => func.body.walk(on_stat, on_expr),
                StatKind::Function { target, func } => {
                    target.walk(on_stat, on_expr);
                    func.body.walk(on_stat, on_expr);
                }
                StatKind::Assign { targets, values } => {
                    targets.iter().for_each(|e| e.walk(on_stat, on_expr));
                    values.iter().for_each(|e| e.walk(on_stat, on_expr));
                }
                StatKind::Compound { target, value, .. } => {
                    target.walk(on_stat, on_expr);
                    value.walk(on_stat, on_expr);
                }
                StatKind::Call(call) => call.walk(on_stat, on_expr),
                StatKind::Do(block) => block.walk(on_stat, on_expr),
                StatKind::While { cond, body } | StatKind::Repeat { body, cond } => {
                    cond.walk(on_stat, on_expr);
                    body.walk(on_stat, on_expr);
                }
                StatKind::If { arms, otherwise } => {
                    for (cond, block) in arms {
                        cond.walk(on_stat, on_expr);
                        block.walk(on_stat, on_expr);
                    }
                    if let Some(block) = otherwise {
                        block.walk(on_stat, on_expr);
                    }
                }
                StatKind::NumericFor { from, to, step, body, .. } => {
                    [Some(from), Some(to), step.as_ref()].into_iter().flatten().for_each(|e| e.walk(on_stat, on_expr));
                    body.walk(on_stat, on_expr);
                }
                StatKind::GenericFor { values, body, .. } => {
                    values.iter().for_each(|e| e.walk(on_stat, on_expr));
                    body.walk(on_stat, on_expr);
                }
                StatKind::Break | StatKind::Continue | StatKind::Type | StatKind::Error => {}
            }
        }
    }
}

impl Expr {
    fn walk(&self, on_stat: &mut dyn FnMut(&Stat), on_expr: &mut dyn FnMut(&Expr)) {
        on_expr(self);
        match &self.kind {
            ExprKind::Field(object, ..) => object.walk(on_stat, on_expr),
            ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => {
                a.walk(on_stat, on_expr);
                b.walk(on_stat, on_expr);
            }
            ExprKind::Call(call) => {
                call.func.walk(on_stat, on_expr);
                call.args.iter().for_each(|arg| arg.walk(on_stat, on_expr));
            }
            ExprKind::Function(func) => func.body.walk(on_stat, on_expr),
            ExprKind::Table(items) => {
                for item in items {
                    match item {
                        TableItem::Positional(value) | TableItem::Named(_, _, value) => value.walk(on_stat, on_expr),
                        TableItem::Keyed(key, value) => {
                            key.walk(on_stat, on_expr);
                            value.walk(on_stat, on_expr);
                        }
                    }
                }
            }
            ExprKind::Unary(_, inner) | ExprKind::Group(inner) | ExprKind::Let(_, inner) => {
                inner.walk(on_stat, on_expr)
            }
            ExprKind::IfElse(parts) => parts.iter().for_each(|part| part.walk(on_stat, on_expr)),
            ExprKind::Interp(_, values) => values.iter().for_each(|value| value.walk(on_stat, on_expr)),
            ExprKind::Nil
            | ExprKind::Bool(_)
            | ExprKind::Number(_)
            | ExprKind::Str(_)
            | ExprKind::Vararg
            | ExprKind::Local(_)
            | ExprKind::Global(_)
            | ExprKind::Error => {}
        }
    }
}
