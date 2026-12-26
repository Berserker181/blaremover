//! Recursive-descent parser. It recovers after a mistake and keeps going, so
//! one run reports every syntax error it can find.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::ast::*;
use crate::budget::Steps;
use crate::diag::{Diagnostic, LineMap, Severity, Span};
use crate::flow::Flow;
use crate::gives::Imports;
use crate::lexer::{lex, Tok, Token};

pub struct Parsed {
    pub ast: Ast,
    pub errors: Vec<Diagnostic>,
    flow: OnceCell<Flow>,
}

impl Parsed {
    /// Which paths a run can take, and what the variables are there. Worked out once, for all who ask.
    pub fn flow(&self) -> &Flow {
        self.flow.get_or_init(|| Flow::new(&self.ast))
    }

    /// The same as one script of a game, with what is known about the modules that it requires. This has to come first.
    pub fn flow_in_game(&self, imports: Imports) -> &Flow {
        self.flow.get_or_init(|| Flow::in_game(&self.ast, imports))
    }
}

/// Raised after a problem has been reported, to unwind to a recovery point.
struct Unwind;
type Res<T> = Result<T, Unwind>;

const MAX_DEPTH: u32 = 1000;
const MAX_LOCALS: usize = 200;

pub fn parse(source: &[u8]) -> Parsed {
    let lexed = lex(source);
    let mut parser = Parser {
        steps: Steps::default(),
        tokens: lexed.tokens,
        index: 0,
        errors: lexed.errors,
        lines: LineMap::new(source),
        locals: Vec::new(),
        scope: Vec::new(),
        functions: vec![FunctionState { id: MAIN, first_local: 0, vararg: true, loops: 0 }],
        parents: vec![MAIN],
        types: 0,
        notes: 0,
        type_places: Vec::new(),
        casts: HashMap::new(),
        depth: 0,
        suspect: None,
        constant_functions: HashSet::new(),
        exports: HashSet::new(),
        module_returns: false,
    };
    let mut body = Block::default();
    loop {
        parser.statements(&mut body);
        if parser.peek() == &Tok::Eof {
            break;
        }
        // A stray `end` or `until`: report it and carry on with what follows.
        let found = parser.describe();
        parser.report(format!("Expected a statement, got {found}"));
        parser.advance();
    }
    body.end = parser.span();
    let span = Span { start: 0, end: body.end.end };
    let main = Function { is_vararg: true, body, span, ..Function::default() };
    let mut errors = parser.errors;
    errors.sort_by_key(|e| e.span.start);
    let Parser { locals, parents, casts, type_places: types, .. } = parser;
    Parsed { ast: Ast { main, locals, parents, casts, types }, errors, flow: OnceCell::new() }
}

struct FunctionState {
    id: FunctionId,
    /// Locals from this index in `scope` on belong to the function.
    first_local: usize,
    vararg: bool,
    loops: u32,
}

/// A name that gets a value, with the type behind it.
struct Binding {
    name: Rc<str>,
    span: Span,
    note: Option<Box<TypeNote>>,
}

/// The local that the condition of an `if` or `while` makes.
struct Bound {
    name: Binding,
    kind: LocalKind,
    /// The word "local" or "const".
    start: Span,
}

/// The token that opened a block, kept for "to close ..." messages.
#[derive(Clone, Copy)]
struct Opener {
    word: &'static str,
    span: Span,
}

struct Parser {
    steps: Steps,
    tokens: Vec<Token>,
    index: usize,
    errors: Vec<Diagnostic>,
    lines: LineMap,
    locals: Vec<Local>,
    scope: Vec<LocalId>,
    functions: Vec<FunctionState>,
    parents: Vec<FunctionId>,
    /// How many types surround the current position.
    types: u32,
    /// The same, but also counting type arguments and the names of generic types.
    notes: u32,
    type_places: Vec<Span>,
    casts: HashMap<Span, TypeNote>,
    depth: u32,
    /// The first block whose `end` was indented less than its opening line,
    /// which usually means that the block lost its own `end`.
    suspect: Option<Opener>,
    /// From `const function` and `export function`.
    constant_functions: HashSet<LocalId>,
    /// The names behind `export local`, `export const` and `export function`.
    exports: HashSet<Rc<str>>,
    /// There was a `return` outside of all functions.
    module_returns: bool,
}

const EXPORTS_AND_RETURNS: &str = "A script that exports values can't have a 'return' outside of its functions";

impl Parser {
    // ---------------------------------------------------------------- tokens

    fn peek(&self) -> &Tok {
        &self.tokens[self.index].tok
    }

    fn peek_at(&self, ahead: usize) -> &Tok {
        &self.tokens[(self.index + ahead).min(self.tokens.len() - 1)].tok
    }

    fn span(&self) -> Span {
        self.tokens[self.index].span
    }

    fn previous(&self) -> Span {
        self.tokens[self.index.saturating_sub(1)].span
    }

    fn advance(&mut self) {
        self.steps.tick();
        if self.index + 1 < self.tokens.len() {
            self.index += 1;
        }
    }

    fn at(&self, symbol: &str) -> bool {
        matches!(self.peek(), Tok::Sym(s) if *s == symbol)
    }

    fn at_ahead(&self, ahead: usize, symbol: &str) -> bool {
        matches!(self.peek_at(ahead), Tok::Sym(s) if *s == symbol)
    }

    fn at_name(&self, name: &str) -> bool {
        matches!(self.peek(), Tok::Name(n) if &**n == name)
    }

    fn accept(&mut self, symbol: &str) -> bool {
        let found = self.at(symbol);
        if found {
            self.advance();
        }
        found
    }

    fn on_new_line(&self) -> bool {
        self.index == 0 || self.lines.line(self.span().start) != self.lines.line(self.previous().start)
    }

    // ---------------------------------------------------------------- errors

    fn report_at(&mut self, span: Span, message: impl Into<String>) {
        // A second complaint about the same place is only noise.
        if !self.errors.iter().any(|e| e.span.start == span.start) {
            self.errors.push(Diagnostic {
                severity: Severity::Error,
                rule: "Syntax",
                message: message.into(),
                span,
                because: Vec::new(),
            });
        }
    }

    fn report(&mut self, message: impl Into<String>) {
        self.report_at(self.span(), message);
    }

    fn describe(&self) -> String {
        match self.peek() {
            Tok::Eof => "<eof>".into(),
            Tok::Name(name) => format!("'{name}'"),
            Tok::Sym(symbol) => format!("'{symbol}'"),
            Tok::Str(s) => format!("\"{}\"", String::from_utf8_lossy(s)),
            Tok::Number(n) => format!("'{}'", crate::number::format(*n)),
            Tok::Attribute(name) => format!("'@{name}'"),
            Tok::InterpSimple(_) | Tok::InterpBegin(_) => "an interpolated string".into(),
            Tok::InterpMid(_) | Tok::InterpEnd(_) => "'}'".into(),
            Tok::Error => "malformed text".into(),
        }
    }

    fn unexpected<T>(&mut self, expected: &str, context: &str) -> Res<T> {
        let found = self.describe();
        self.report(format!("Expected {expected} when parsing {context}, got {found}"));
        Err(Unwind)
    }

    fn expect(&mut self, symbol: &'static str, context: &str) -> Res<()> {
        if self.accept(symbol) {
            return Ok(());
        }
        self.unexpected(&format!("'{symbol}'"), context)
    }

    /// Like `expect`, but a missing `then` or `do` does not lose the block.
    fn expect_soft(&mut self, symbol: &'static str, context: &str) {
        if self.expect(symbol, context).is_err() && !self.on_new_line() {
            // Drop a misspelt keyword or leftovers of the condition.
            while !self.on_new_line() && self.peek() != &Tok::Eof && !self.starts_statement() && !self.at(symbol) {
                self.advance();
            }
            self.accept(symbol);
        }
    }

    fn expect_closing(&mut self, symbol: &'static str, opener: Opener) -> Res<()> {
        if self.accept(symbol) {
            return Ok(());
        }
        let place = self.place(opener);
        let found = self.describe();
        self.report(format!("Expected '{symbol}' (to close '{}' at {place}), got {found}", opener.word));
        Err(Unwind)
    }

    fn place(&self, opener: Opener) -> String {
        let (line, column) = self.lines.position(opener.span.start);
        if line == self.lines.line(self.span().start) {
            format!("column {column}")
        } else {
            format!("line {line}")
        }
    }

    /// Closes a block with `end`, noticing when the indentation disagrees.
    fn expect_end(&mut self, opener: Opener) -> Span {
        let end = self.span();
        if self.at("end") {
            if self.on_new_line() && self.suspect.is_none() && self.indent(end) < self.indent(opener.span) {
                self.suspect = Some(opener);
            }
            self.advance();
            return end;
        }
        let place = self.place(opener);
        let found = self.describe();
        let hint = match self.suspect.take() {
            Some(s) if s.span != opener.span => {
                format!("; did you forget to close '{}' at line {}?", s.word, self.lines.line(s.span.start))
            }
            _ => String::new(),
        };
        self.report(format!("Expected 'end' (to close '{}' at {place}), got {found}{hint}", opener.word));
        end
    }

    /// Column of the first token on the line that `span` is on.
    fn indent(&self, span: Span) -> u32 {
        let line = self.lines.line(span.start);
        let first = self.tokens.partition_point(|t| self.lines.line(t.span.start) < line);
        self.lines.position(self.tokens[first.min(self.tokens.len() - 1)].span.start).1
    }

    fn starts_statement(&self) -> bool {
        matches!(
            self.peek(),
            Tok::Sym(
                "local"
                    | "if"
                    | "while"
                    | "for"
                    | "function"
                    | "return"
                    | "repeat"
                    | "do"
                    | "break"
                    | "end"
                    | "until"
                    | "else"
                    | "elseif"
            )
        )
    }

    /// Skips to a place where a new statement can plausibly start.
    fn synchronize(&mut self, failed_at: usize) {
        // Even a keyword that starts a statement has to go, if it was refused for being too deep.
        if self.index == failed_at {
            self.advance();
        }
        while self.peek() != &Tok::Eof
            && !self.starts_statement()
            && !(self.on_new_line() && matches!(self.peek(), Tok::Name(_)))
        {
            self.advance();
        }
    }

    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        if self.depth >= MAX_DEPTH {
            self.report("Exceeded allowed recursion depth; simplify your expression to make the code compile");
            return Err(Unwind);
        }
        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;
        result
    }

    // ---------------------------------------------------------------- scopes

    fn declare(&mut self, name: Rc<str>, span: Span, kind: LocalKind) -> LocalId {
        self.declare_as(Binding { name, span, note: None }, kind)
    }

    fn declare_as(&mut self, Binding { name, span, note }: Binding, kind: LocalKind) -> LocalId {
        let id = self.locals.len();
        let home = self.function();
        let (writes, reads) = (Vec::new(), Vec::new());
        self.locals.push(Local { name, span, kind, note, home, writes, reads, captured: false, is_exported: false });
        self.scope.push(id);
        let first = self.functions.last().map_or(0, |f| f.first_local);
        if self.scope.len() - first == MAX_LOCALS + 1 {
            self.report_at(span, format!("Out of local registers: a function can have {MAX_LOCALS} active locals"));
        }
        id
    }

    /// The function around the current position.
    fn function(&self) -> FunctionId {
        self.functions.last().map_or(MAIN, |function| function.id)
    }

    fn scoped<T>(&mut self, parse: impl FnOnce(&mut Self) -> T) -> T {
        let depth = self.scope.len();
        let result = parse(self);
        self.scope.truncate(depth);
        result
    }

    /// What a name at `span` stands for, which counts as reading it.
    fn resolve(&mut self, name: Rc<str>, span: Span) -> ExprKind {
        let found = self.scope.iter().rposition(|id| self.locals[*id].name == name);
        match found {
            Some(index) => {
                let id = self.scope[index];
                let place = Use { span, function: self.function(), in_type: self.types > 0 };
                self.locals[id].reads.push(place);
                if self.functions.last().is_some_and(|f| index < f.first_local) {
                    self.locals[id].captured = true;
                }
                ExprKind::Local(id)
            }
            None => ExprKind::Global(name),
        }
    }

    // ------------------------------------------------------------ statements

    fn block(&mut self) -> Block {
        self.scoped(Self::unscoped_block)
    }

    fn unscoped_block(&mut self) -> Block {
        let mut block = Block::default();
        self.statements(&mut block);
        block.end = self.span();
        block
    }

    fn at_block_end(&self) -> bool {
        matches!(self.peek(), Tok::Eof | Tok::Sym("end" | "else" | "elseif" | "until"))
    }

    fn statements(&mut self, block: &mut Block) {
        let mut returned = false;
        while !self.at_block_end() {
            if self.at(";") {
                self.report("Unexpected ';', there is no statement in front of it");
                self.accept(";");
                continue;
            }
            let start = self.span();
            let index = self.index;
            if returned {
                self.report("'return' and 'continue' must be the last statement in the block");
                returned = false;
            }
            let depth = self.depth;
            let kind = match self.nested(Self::statement) {
                Ok(kind) => kind,
                Err(Unwind) => {
                    self.depth = depth;
                    self.synchronize(index);
                    StatKind::Error
                }
            };
            returned |= matches!(kind, StatKind::Return(_) | StatKind::Break | StatKind::Continue);
            block.stats.push(Stat { kind, span: start.to(self.previous()) });
            self.accept(";");
        }
    }

    fn statement(&mut self) -> Res<StatKind> {
        let opener = |word| Opener { word, span: self.span() };
        match *self.peek() {
            Tok::Sym("if") => self.if_statement(),
            Tok::Sym("while") => {
                let opener = opener("while");
                self.advance();
                let (cond, local) = self.condition_with_local("do");
                self.expect_soft("do", "while loop");
                let (cond, body) = self.within(cond, local, Self::loop_body);
                self.expect_end(opener);
                Ok(StatKind::While { cond, body })
            }
            Tok::Sym("do") => {
                let opener = opener("do");
                self.advance();
                let body = self.block();
                self.expect_end(opener);
                Ok(StatKind::Do(body))
            }
            Tok::Sym("for") => self.for_statement(),
            Tok::Sym("repeat") => {
                let opener = opener("repeat");
                self.advance();
                self.scoped(|p| {
                    p.enter_loop(1);
                    let body = p.unscoped_block();
                    p.enter_loop(-1);
                    p.expect_closing("until", opener)?;
                    let cond = p.condition("");
                    Ok(StatKind::Repeat { body, cond })
                })
            }
            Tok::Sym("function") => self.function_statement(),
            Tok::Sym("local") => {
                self.advance();
                self.local(false)
            }
            Tok::Sym("return") => {
                if self.functions.len() == 1 {
                    self.module_returns = true;
                    if !self.exports.is_empty() {
                        self.report(EXPORTS_AND_RETURNS);
                    }
                }
                self.advance();
                let ends = self.at_block_end() || self.at(";");
                Ok(StatKind::Return(if ends { Vec::new() } else { self.expressions()? }))
            }
            Tok::Sym("break") => {
                self.check_in_loop("Break");
                self.advance();
                Ok(StatKind::Break)
            }
            Tok::Attribute(_) | Tok::Sym("@[") => {
                self.attributes()?;
                if self.at("function") {
                    self.function_statement()
                } else if self.at_ahead(1, "function") && (self.at("local") || self.at_name("const")) {
                    let constant = !self.at("local");
                    self.advance();
                    self.local(constant)
                } else if self.at_name("export") && self.at_ahead(1, "function") {
                    let start = self.span();
                    self.advance();
                    self.exported(start)
                } else {
                    self.unexpected("a function", "an attribute")
                }
            }
            _ => self.expression_statement(),
        }
    }

    fn check_in_loop(&mut self, what: &str) {
        if self.functions.last().is_none_or(|f| f.loops == 0) {
            self.report(format!("{what} statement must be inside a loop"));
        }
    }

    fn enter_loop(&mut self, change: i32) {
        if let Some(function) = self.functions.last_mut() {
            function.loops = function.loops.saturating_add_signed(change);
        }
    }

    fn loop_body(&mut self) -> Block {
        self.enter_loop(1);
        let body = self.block();
        self.enter_loop(-1);
        body
    }

    /// Parses an expression that must be followed by `stop`, skipping what
    /// cannot be understood so that the block after it is still parsed.
    fn condition(&mut self, stop: &str) -> Expr {
        let start = self.span();
        let depth = self.depth;
        match self.expression() {
            Ok(expr) => expr,
            Err(Unwind) => {
                self.depth = depth;
                self.skip_condition(stop);
                Expr { kind: ExprKind::Error, span: start }
            }
        }
    }

    fn skip_condition(&mut self, stop: &str) {
        while self.peek() != &Tok::Eof && !self.at(stop) && !self.starts_statement() && !self.on_new_line() {
            self.advance();
        }
    }

    /// The start of a condition such as `local x = f()`, up to the "=".
    #[inline(never)]
    fn condition_local(&mut self) -> Res<Option<Bound>> {
        let is_const = self.at_name("const") && matches!(self.peek_at(1), Tok::Name(_));
        if !is_const && !self.at("local") {
            return Ok(None);
        }
        let start = self.span();
        self.advance();
        let name = self.binding("variable name")?;
        if self.at(",") {
            self.report("Only one variable is allowed in the condition of 'if' and 'while'");
            return Err(Unwind);
        }
        self.expect("=", "the variable of a condition")?;
        let kind = if is_const { LocalKind::Constant } else { LocalKind::Variable };
        Ok(Some(Bound { name, kind, start }))
    }

    fn condition_with_local(&mut self, stop: &str) -> (Expr, Option<Bound>) {
        let start = self.span();
        match self.condition_local() {
            Ok(local) => (self.condition(stop), local),
            Err(Unwind) => {
                self.skip_condition(stop);
                (Expr { kind: ExprKind::Error, span: start }, None)
            }
        }
    }

    /// Parses what runs when the condition is true, which can use the local of the condition.
    fn within<T>(&mut self, cond: Expr, local: Option<Bound>, parse: impl FnOnce(&mut Self) -> T) -> (Expr, T) {
        let Some(Bound { name, kind, start }) = local else { return (cond, parse(self)) };
        self.scoped(|p| {
            let id = p.declare_as(name, kind);
            let result = parse(p);
            let span = start.to(cond.span);
            (Expr { kind: ExprKind::Let(id, Box::new(cond)), span }, result)
        })
    }

    fn if_statement(&mut self) -> Res<StatKind> {
        let mut opener = Opener { word: "if", span: self.span() };
        let mut arms = Vec::new();
        let mut otherwise = None;
        loop {
            self.advance();
            let (cond, local) = self.condition_with_local("then");
            self.expect_soft("then", "if statement");
            arms.push(self.within(cond, local, Self::block));
            if self.at("elseif") {
                opener = Opener { word: "elseif", span: self.span() };
                continue;
            }
            if self.at("else") {
                opener = Opener { word: "else", span: self.span() };
                self.advance();
                otherwise = Some(self.block());
            }
            break;
        }
        if self.at("elseif") || self.at("else") {
            let found = self.describe();
            self.report(format!("Expected 'end' after 'else' block, got {found}"));
            return Err(Unwind);
        }
        self.expect_end(opener);
        Ok(StatKind::If { arms, otherwise })
    }

    fn for_statement(&mut self) -> Res<StatKind> {
        let opener = Opener { word: "for", span: self.span() };
        self.advance();
        let name = self.binding("variable name")?;
        if self.accept("=") {
            let from = self.condition(",");
            if !self.accept(",") {
                let _ = self.unexpected::<()>("','", "index range");
            }
            let to = self.condition("do");
            let step = if self.accept(",") { Some(self.condition("do")) } else { None };
            self.expect_soft("do", "for loop");
            return self.scoped(|p| {
                let var = p.declare_as(name, LocalKind::LoopVariable);
                let body = p.loop_body();
                p.expect_end(opener);
                Ok(StatKind::NumericFor { var, from, to, step, body })
            });
        }
        let mut names = vec![name];
        while self.accept(",") {
            names.push(self.binding("variable name")?);
        }
        let depth = self.depth;
        let mut values = Vec::new();
        let parsed = self.expect("in", "for loop").and_then(|()| self.expressions());
        match parsed {
            Ok(list) => values = list,
            Err(Unwind) => {
                self.depth = depth;
                while self.peek() != &Tok::Eof && !self.starts_statement() && !self.on_new_line() {
                    self.advance();
                }
            }
        }
        self.expect_soft("do", "for loop");
        self.scoped(|p| {
            let vars = names.into_iter().map(|name| p.declare_as(name, LocalKind::LoopVariable)).collect();
            let body = p.loop_body();
            p.expect_end(opener);
            Ok(StatKind::GenericFor { vars, values, body })
        })
    }

    fn function_statement(&mut self) -> Res<StatKind> {
        let opener = Opener { word: "function", span: self.span() };
        self.advance();
        let start = self.span();
        let mut name = self.name("function name")?;
        let mut target = Expr { kind: self.resolve(name.clone(), start), span: start };
        let mut is_method = false;
        while !is_method && (self.at(".") || self.at(":")) {
            is_method = self.at(":");
            self.advance();
            let span = self.span();
            name = self.name("field name")?;
            target = Expr { kind: ExprKind::Field(Box::new(target), name.clone(), span), span: start.to(span) };
        }
        if let ExprKind::Local(id) = target.kind {
            self.assign_to(id, false);
        }
        let func = self.function_body(Some(name), is_method, opener)?;
        Ok(StatKind::Function { target, func })
    }

    fn local(&mut self, constant: bool) -> Res<StatKind> {
        let kind = if constant { LocalKind::Constant } else { LocalKind::Variable };
        if self.at("function") {
            let opener = Opener { word: "function", span: self.span() };
            self.advance();
            let span = self.span();
            let name = self.name("variable name")?;
            let var = self.declare(name.clone(), span, LocalKind::Function);
            if constant {
                self.constant_functions.insert(var);
            }
            let func = self.function_body(Some(name), false, opener)?;
            return Ok(StatKind::LocalFunction { var, func });
        }
        let start = self.previous();
        let mut names = vec![self.binding("variable name")?];
        while self.accept(",") {
            names.push(self.binding("variable name")?);
        }
        let depth = self.depth;
        let values = if self.accept("=") { self.expressions() } else { Ok(Vec::new()) };
        // The names are declared even if the values are broken, so that later
        // uses are not reported as unknown.
        let count = names.len();
        let vars = names.into_iter().map(|name| self.declare_as(name, kind)).collect();
        let values = values.inspect_err(|_| self.depth = depth)?;
        if constant && values.len() < count && !values.last().is_some_and(Expr::is_multi) {
            self.report_at(start, "Missing initializer in const declaration");
        }
        Ok(StatKind::Local { vars, values })
    }

    /// The name that was resolved last is assigned to. `x = 1` doesn't read it, but `x += 1` does.
    fn assign_to(&mut self, id: LocalId, reads: bool) {
        let local = &mut self.locals[id];
        let Some(place) = (if reads { local.reads.last().copied() } else { local.reads.pop() }) else { return };
        local.writes.push(place);
        if local.kind == LocalKind::Constant || self.constant_functions.contains(&id) {
            let name = local.name.clone();
            self.report_at(place.span, format!("Cannot assign to constant '{name}'"));
        }
    }

    /// Checks that `expr` can be assigned to and undoes its counting as a read.
    fn assignable(&mut self, expr: &Expr) {
        match expr.kind {
            ExprKind::Local(id) => {
                self.assign_to(id, false);
            }
            ExprKind::Global(_) | ExprKind::Field(..) | ExprKind::Index(..) => {}
            _ => self.report_at(expr.span, "Assigned expression must be a variable or a field"),
        }
    }

    fn expression_statement(&mut self) -> Res<StatKind> {
        let start = self.span();
        let contextual = match self.peek() {
            Tok::Name(name) => Some(name.clone()),
            _ => None,
        };
        let expr = self.suffixed(true)?;
        if matches!(expr.kind, ExprKind::Call(_)) {
            return Ok(StatKind::Call(expr));
        }
        if self.at("=") || self.at(",") {
            self.assignable(&expr);
            let mut targets = vec![expr];
            while self.accept(",") {
                let target = self.suffixed(false)?;
                self.assignable(&target);
                targets.push(target);
            }
            self.expect("=", "assignment")?;
            let values = self.expressions()?;
            return Ok(StatKind::Assign { targets, values });
        }
        if let Tok::Sym(symbol) = *self.peek() {
            let op = match symbol {
                "+=" => Some(BinOp::Add),
                "-=" => Some(BinOp::Sub),
                "*=" => Some(BinOp::Mul),
                "/=" => Some(BinOp::Div),
                "//=" => Some(BinOp::FloorDiv),
                "%=" => Some(BinOp::Mod),
                "^=" => Some(BinOp::Pow),
                "..=" => Some(BinOp::Concat),
                _ => None,
            };
            if let Some(op) = op {
                if let ExprKind::Local(id) = expr.kind {
                    self.assign_to(id, true);
                } else {
                    self.assignable(&expr);
                }
                self.advance();
                let value = self.expression()?;
                return Ok(StatKind::Compound { target: expr, op, value });
            }
        }

        // Not a call or an assignment, so it may be a contextual keyword.
        if let (Some(word), ExprKind::Local(_) | ExprKind::Global(_)) = (contextual, &expr.kind) {
            match &*word {
                "type" => return self.type_statement(start, false),
                "export" if self.at_name("type") => {
                    self.advance();
                    return self.type_statement(start, true);
                }
                "export" if self.at("local") || self.at("function") || self.at_name("const") => {
                    return self.exported(start)
                }
                "continue" => {
                    if self.functions.last().is_none_or(|f| f.loops == 0) {
                        self.report_at(start, "Continue statement must be inside a loop");
                    }
                    return Ok(StatKind::Continue);
                }
                "const" => return self.local(true),
                _ => {}
            }
        }
        self.report_at(expr.span, "Incomplete statement: expected assignment or a function call");
        Err(Unwind)
    }

    /// `export local x = 1`, `export const x = 1` or `export function f() ... end`, after the word `export`.
    fn exported(&mut self, start: Span) -> Res<StatKind> {
        if self.functions.len() != 1 || self.depth != 1 {
            self.report_at(start, "'export' is only allowed outside of functions and blocks");
        }
        if self.module_returns {
            self.report_at(start, EXPORTS_AND_RETURNS);
        }
        let is_function = self.at("function");
        let constant = is_function || self.at_name("const");
        if !is_function {
            self.advance();
            if self.at("function") {
                self.report_at(start, "Write 'export function' without a word between the two");
            }
        }
        let stat = self.local(constant)?;
        let ids = match &stat {
            StatKind::Local { vars, .. } => &vars[..],
            StatKind::LocalFunction { var, .. } => std::slice::from_ref(var),
            _ => &[],
        };
        for id in ids {
            let local = &mut self.locals[*id];
            local.is_exported = true;
            let (name, span) = (local.name.clone(), local.span);
            if !self.exports.insert(name.clone()) {
                self.report_at(span, format!("'{name}' is exported twice"));
            }
        }
        Ok(stat)
    }

    /// `type X = ...` or `type function f() ... end`, after the word `type`.
    fn type_statement(&mut self, start: Span, is_exported: bool) -> Res<StatKind> {
        let alias = self.note(start, |p| p.alias(is_exported))?;
        Ok(StatKind::Type(Box::new(alias)))
    }

    #[inline(never)]
    fn alias(&mut self, is_exported: bool) -> Res<Alias> {
        if self.at("function") {
            let opener = Opener { word: "type function", span: self.span() };
            self.advance();
            let name = self.name("type function name")?;
            // Runs only in the type checker; parsed here for its syntax.
            self.types += 1;
            let result = self.function_body(None, false, opener);
            self.types -= 1;
            return result.map(|_| Alias { name, generics: Vec::new(), value: None, is_exported });
        }
        let name = self.name("type name")?;
        let generics = self.generics(true)?;
        self.expect("=", "type alias")?;
        Ok(Alias { name, generics, value: Some(self.type_()?), is_exported })
    }

    /// `@native`, `@[a, b "text"]`
    fn attributes(&mut self) -> Res<()> {
        loop {
            if let Tok::Attribute(name) = self.peek().clone() {
                self.known_attribute(&name);
                self.advance();
            } else if self.accept("@[") {
                while !self.at("]") {
                    if let Tok::Name(name) = self.peek().clone() {
                        self.known_attribute(&name);
                    }
                    self.name("attribute name")?;
                    if self.at("(") {
                        self.arguments()?;
                    } else if self.at("{") || matches!(self.peek(), Tok::Str(_)) {
                        self.simple()?;
                    }
                    if !self.accept(",") {
                        break;
                    }
                }
                self.expect("]", "attribute")?;
            } else {
                return Ok(());
            }
        }
    }

    fn known_attribute(&mut self, name: &str) {
        if !["checked", "native", "deprecated"].contains(&name) {
            self.report(format!("Invalid attribute '@{name}'"));
        }
    }

    // ------------------------------------------------------------- functions

    fn function_body(&mut self, name: Option<Rc<str>>, is_method: bool, opener: Opener) -> Res<Function> {
        let id = self.parents.len();
        self.parents.push(self.function());
        self.functions.push(FunctionState { id, first_local: self.scope.len(), vararg: false, loops: 0 });
        let result = self.scoped(|p| p.function_parts(name, is_method, opener));
        self.functions.pop();
        result
    }

    fn function_parts(&mut self, name: Option<Rc<str>>, is_method: bool, opener: Opener) -> Res<Function> {
        let generics = self.generics(false)?;
        self.expect("(", "function")?;
        let mut params = Vec::new();
        let (mut is_vararg, mut rest) = (false, None);
        if is_method {
            let id = self.declare("self".into(), opener.span, LocalKind::Parameter);
            params.push(id);
        }
        while !self.at(")") {
            if self.accept("...") {
                is_vararg = true;
                rest = self.annotation(Self::type_pack_item)?;
                break;
            }
            let param = self.binding("parameter name")?;
            let id = self.declare_as(param, LocalKind::Parameter);
            params.push(id);
            if !self.accept(",") {
                break;
            }
            if self.at(")") {
                self.report("Expected a parameter name after ',', got ')'");
            }
        }
        self.expect(")", "function")?;
        let returns = self.annotation(Self::type_pack_item)?;
        if let Some(function) = self.functions.last_mut() {
            function.vararg = is_vararg;
        }
        let body = self.unscoped_block();
        let end = self.expect_end(opener);
        let (id, span) = (self.function(), opener.span.to(end));
        Ok(Function { id, name, params, is_method, is_vararg, generics, rest, returns, body, span })
    }

    fn name(&mut self, what: &str) -> Res<Rc<str>> {
        if let Tok::Name(name) = self.peek() {
            let name = name.clone();
            self.advance();
            return Ok(name);
        }
        let found = self.describe();
        self.report(format!("Expected {what}, got {found}"));
        Err(Unwind)
    }

    /// A name with an optional type annotation.
    #[inline(never)]
    fn binding(&mut self, what: &str) -> Res<Binding> {
        let span = self.span();
        let name = self.name(what)?;
        Ok(Binding { name, span, note: self.annotation(Self::type_)? })
    }

    /// A ":" with a type, if there is one.
    #[inline(never)]
    fn annotation(&mut self, parse: fn(&mut Self) -> Res<TypeNote>) -> Res<Option<Box<TypeNote>>> {
        let start = self.span();
        if !self.accept(":") {
            return Ok(None);
        }
        Ok(Some(Box::new(self.note(start, parse)?)))
    }

    // ----------------------------------------------------------- expressions

    fn expressions(&mut self) -> Res<Vec<Expr>> {
        let mut list = vec![self.expression()?];
        while self.accept(",") {
            list.push(self.expression()?);
        }
        Ok(list)
    }

    fn expression(&mut self) -> Res<Expr> {
        self.binary(0)
    }

    fn binary(&mut self, limit: u8) -> Res<Expr> {
        self.nested(|p| {
            let start = p.span();
            let unary = match p.peek() {
                Tok::Sym("not") => Some(UnOp::Not),
                Tok::Sym("-") => Some(UnOp::Neg),
                Tok::Sym("#") => Some(UnOp::Len),
                Tok::Sym("!") => {
                    p.report("Unexpected '!'; did you mean 'not'?");
                    Some(UnOp::Not)
                }
                _ => None,
            };
            let mut left = if let Some(op) = unary {
                p.advance();
                let operand = p.binary(8)?;
                let span = start.to(operand.span);
                Expr { kind: ExprKind::Unary(op, Box::new(operand)), span }
            } else {
                p.assertion()?
            };
            let entry_depth = p.depth;
            while let Some((op, left_power, right_power)) = p.binary_operator() {
                if left_power <= limit {
                    break;
                }
                p.advance();
                // Long chains nest to the left without recursion here, but
                // later passes recurse, so they count against the limit too.
                p.depth += 1;
                if p.depth >= MAX_DEPTH {
                    p.report("Exceeded allowed recursion depth; simplify your expression to make the code compile");
                    return Err(Unwind);
                }
                let right = p.binary(right_power)?;
                let span = left.span.to(right.span);
                left = Expr { kind: ExprKind::Binary(op, Box::new(left), Box::new(right)), span };
            }
            p.depth = entry_depth;
            Ok(left)
        })
    }

    /// The operator here, with its left and right binding power. Operators
    /// from other languages are reported and read as what they stand for.
    fn binary_operator(&mut self) -> Option<(BinOp, u8, u8)> {
        let Tok::Sym(symbol) = *self.peek() else {
            return None;
        };
        let foreign = match (symbol, self.peek_at(1)) {
            ("!", Tok::Sym("=")) => Some((BinOp::Ne, "!=", "~=")),
            ("&", Tok::Sym("&")) => Some((BinOp::And, "&&", "and")),
            ("|", Tok::Sym("|")) => Some((BinOp::Or, "||", "or")),
            _ => None,
        };
        if let Some((op, written, meant)) = foreign {
            self.report(format!("Unexpected '{written}'; did you mean '{meant}'?"));
            self.advance();
            let power = match op {
                BinOp::Or => 1,
                BinOp::And => 2,
                _ => 3,
            };
            return Some((op, power, power));
        }
        Some(match symbol {
            "or" => (BinOp::Or, 1, 1),
            "and" => (BinOp::And, 2, 2),
            "==" => (BinOp::Eq, 3, 3),
            "~=" => (BinOp::Ne, 3, 3),
            "<" => (BinOp::Lt, 3, 3),
            "<=" => (BinOp::Le, 3, 3),
            ">" => (BinOp::Gt, 3, 3),
            ">=" => (BinOp::Ge, 3, 3),
            ".." => (BinOp::Concat, 5, 4),
            "+" => (BinOp::Add, 6, 6),
            "-" => (BinOp::Sub, 6, 6),
            "*" => (BinOp::Mul, 7, 7),
            "/" => (BinOp::Div, 7, 7),
            "//" => (BinOp::FloorDiv, 7, 7),
            "%" => (BinOp::Mod, 7, 7),
            "^" => (BinOp::Pow, 10, 9),
            _ => return None,
        })
    }

    fn assertion(&mut self) -> Res<Expr> {
        let mut expr = self.simple()?;
        let start = self.span();
        if self.accept("::") {
            let note = self.note(start, Self::type_)?;
            // A cast has no effect at run time, except that it is one value.
            let span = expr.span.to(self.previous());
            if expr.is_multi() {
                expr = Expr { kind: ExprKind::Group(Box::new(expr)), span };
            }
            self.casts.insert(expr.span, note);
        }
        Ok(expr)
    }

    fn simple(&mut self) -> Res<Expr> {
        let span = self.span();
        let kind = match self.peek().clone() {
            Tok::Sym("nil") => ExprKind::Nil,
            Tok::Sym("true") => ExprKind::Bool(true),
            Tok::Sym("false") => ExprKind::Bool(false),
            Tok::Number(n) => ExprKind::Number(n),
            Tok::Str(s) | Tok::InterpSimple(s) => ExprKind::Str(s),
            Tok::Sym("...") => {
                if self.functions.last().is_some_and(|f| !f.vararg) {
                    self.report("Cannot use '...' outside of a vararg function");
                }
                ExprKind::Vararg
            }
            Tok::InterpBegin(first) => return self.interpolation(first),
            Tok::Sym("{") => return self.table(),
            Tok::Sym("if") => return self.if_expression(),
            Tok::Sym("function") => return self.function_expression(),
            Tok::Attribute(_) | Tok::Sym("@[") => {
                self.attributes()?;
                if !self.at("function") {
                    return self.unexpected("'function'", "an attribute");
                }
                return self.function_expression();
            }
            _ => return self.suffixed(false),
        };
        self.advance();
        Ok(Expr { kind, span })
    }

    fn function_expression(&mut self) -> Res<Expr> {
        let opener = Opener { word: "function", span: self.span() };
        self.advance();
        let func = self.function_body(None, false, opener)?;
        let span = func.span;
        Ok(Expr { kind: ExprKind::Function(Box::new(func)), span })
    }

    fn interpolation(&mut self, first: Rc<[u8]>) -> Res<Expr> {
        let start = self.span();
        let mut strings = vec![first];
        let mut values = Vec::new();
        self.advance();
        loop {
            if matches!(self.peek(), Tok::InterpMid(_) | Tok::InterpEnd(_)) {
                self.report("Expected an expression between '{' and '}' in an interpolated string");
            } else {
                values.push(self.expression()?);
            }
            let (text, done) = match self.peek() {
                Tok::InterpMid(text) => (text.clone(), false),
                Tok::InterpEnd(text) => (text.clone(), true),
                _ => return self.unexpected("'}'", "interpolated string"),
            };
            strings.push(text);
            self.advance();
            if done {
                let span = start.to(self.previous());
                return Ok(Expr { kind: ExprKind::Interp(strings, values), span });
            }
        }
    }

    fn if_expression(&mut self) -> Res<Expr> {
        self.nested(|p| {
            let start = p.span();
            p.advance();
            let local = p.condition_local()?;
            let cond = p.expression()?;
            p.expect("then", "if then else expression")?;
            let (cond, yes) = p.within(cond, local, Self::expression);
            let yes = yes?;
            let no = if p.at("elseif") {
                p.if_expression()?
            } else {
                p.expect("else", "if then else expression")?;
                p.expression()?
            };
            let span = start.to(no.span);
            Ok(Expr { kind: ExprKind::IfElse(Box::new([cond, yes, no])), span })
        })
    }

    fn table(&mut self) -> Res<Expr> {
        let opener = Opener { word: "{", span: self.span() };
        self.advance();
        let mut items = Vec::new();
        while !self.at("}") {
            let span = self.span();
            let named = match self.peek() {
                Tok::Name(name) if self.at_ahead(1, "=") => Some(name.clone()),
                _ => None,
            };
            if let Some(name) = named {
                self.advance();
                self.advance();
                let mut value = self.expression()?;
                if let ExprKind::Function(function) = &mut value.kind {
                    function.name = Some(name.clone());
                }
                items.push(TableItem::Named(name, span, value));
            } else if self.accept("[") {
                let key = self.expression()?;
                self.expect("]", "table field")?;
                self.expect("=", "table field")?;
                items.push(TableItem::Keyed(key, self.expression()?));
            } else {
                items.push(TableItem::Positional(self.expression()?));
            }
            if !self.accept(",") && !self.accept(";") {
                if matches!(self.peek(), Tok::Name(_) | Tok::Str(_) | Tok::Number(_) | Tok::Sym("[" | "{")) {
                    let found = self.describe();
                    self.report(format!(
                        "Expected '}}' or ',' after a table element, got {found}; did you forget a comma?"
                    ));
                    continue;
                }
                break;
            }
        }
        self.expect_closing("}", opener)?;
        Ok(Expr { kind: ExprKind::Table(items), span: opener.span.to(self.previous()) })
    }

    /// A name or parenthesised expression followed by any fields and calls.
    fn suffixed(&mut self, as_statement: bool) -> Res<Expr> {
        let start = self.span();
        let mut expr = match self.peek().clone() {
            Tok::Name(name) => {
                self.advance();
                Expr { kind: self.resolve(name, start), span: start }
            }
            Tok::Sym("(") => {
                self.advance();
                let inner = self.expression()?;
                self.expect_closing(")", Opener { word: "(", span: start })?;
                Expr { kind: ExprKind::Group(Box::new(inner)), span: start.to(self.previous()) }
            }
            Tok::Error => {
                // The lexer has already explained this one.
                self.advance();
                return Err(Unwind);
            }
            _ => {
                let found = self.describe();
                let what = if as_statement { "a statement" } else { "identifier when parsing expression" };
                self.report(format!("Expected {what}, got {found}"));
                return Err(Unwind);
            }
        };
        let entry_depth = self.depth;
        loop {
            self.depth += 1;
            if self.depth >= MAX_DEPTH {
                self.report("Exceeded allowed recursion depth; simplify your expression to make the code compile");
                return Err(Unwind);
            }
            let kind = match self.peek() {
                Tok::Sym(".") => {
                    self.advance();
                    let span = self.span();
                    let name = self.name("field name")?;
                    ExprKind::Field(Box::new(expr), name, span)
                }
                Tok::Sym("[") => {
                    let opener = Opener { word: "[", span: self.span() };
                    self.advance();
                    let key = self.expression()?;
                    self.expect_closing("]", opener)?;
                    ExprKind::Index(Box::new(expr), Box::new(key))
                }
                Tok::Sym(":") => {
                    self.advance();
                    let span = self.span();
                    let name = self.name("method name")?;
                    self.type_arguments()?;
                    let args = self.arguments()?;
                    ExprKind::Call(Box::new(Call { func: expr, method: Some((name, span)), args }))
                }
                Tok::Sym("<") if self.at_ahead(1, "<") => {
                    self.type_arguments()?;
                    continue;
                }
                Tok::Sym("(") => {
                    if self.on_new_line() {
                        self.report(
                            "Ambiguous syntax: this looks like an argument list for a function call, but could also \
                             be a start of new statement; use ';' to separate statements",
                        );
                        if !as_statement {
                            break;
                        }
                    }
                    let args = self.arguments()?;
                    ExprKind::Call(Box::new(Call { func: expr, method: None, args }))
                }
                Tok::Sym("{") | Tok::Str(_) | Tok::InterpSimple(_) | Tok::InterpBegin(_) => {
                    let args = self.arguments()?;
                    ExprKind::Call(Box::new(Call { func: expr, method: None, args }))
                }
                _ => break,
            };
            expr = Expr { kind, span: start.to(self.previous()) };
        }
        self.depth = entry_depth;
        Ok(expr)
    }

    fn arguments(&mut self) -> Res<Vec<Expr>> {
        match self.peek() {
            Tok::Sym("(") => {
                let opener = Opener { word: "(", span: self.span() };
                self.advance();
                let args = if self.at(")") { Vec::new() } else { self.expressions()? };
                self.expect_closing(")", opener)?;
                Ok(args)
            }
            Tok::Sym("{") | Tok::Str(_) | Tok::InterpSimple(_) => Ok(vec![self.simple()?]),
            _ => {
                let found = self.describe();
                self.report(format!("Expected '(', '{{' or a string when parsing function call, got {found}"));
                Err(Unwind)
            }
        }
    }

    // ----------------------------------------------------------------- types
    // Types have no effect at run time. They are kept next to the code, not in it.

    /// Something about types that starts at `from`. Only the place of the whole is noted, not of the types inside it.
    fn note<T>(&mut self, from: Span, parse: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        let place = (self.notes == 0).then_some(self.type_places.len());
        if place.is_some() {
            self.type_places.push(from);
        }
        self.notes += 1;
        let result = parse(self);
        self.notes -= 1;
        if let Some(place) = place {
            self.type_places[place] = from.to(self.previous());
        }
        result
    }

    fn type_arguments(&mut self) -> Res<()> {
        if self.at("<") && self.at_ahead(1, "<") {
            return self.note(self.span(), |p| {
                p.advance();
                p.type_parameters()?;
                p.expect(">", "type arguments")
            });
        }
        Ok(())
    }

    /// `<A, B...>` in a declaration, with `= default` where allowed.
    #[inline(never)]
    fn generics(&mut self, defaults: bool) -> Res<Vec<Generic>> {
        if !self.at("<") {
            return Ok(Vec::new());
        }
        self.note(self.span(), |p| {
            let (mut all, mut has_default) = (Vec::new(), false);
            p.advance();
            loop {
                let name = p.name("type name")?;
                let is_pack = p.accept("...");
                if !is_pack && all.last().is_some_and(|before: &Generic| before.is_pack) {
                    p.report_at(p.previous(), "Packs such as 'T...' come after all other generic types");
                }
                all.push(Generic { name, is_pack });
                if defaults && p.accept("=") {
                    p.type_pack_item()?;
                    has_default = true;
                } else if has_default {
                    p.report_at(p.previous(), "A generic type after one with a default needs a default too");
                }
                if !p.accept(",") {
                    break;
                }
            }
            p.expect(">", "generic type list")?;
            Ok(all)
        })
    }

    /// `<number, string>` where a generic type is used.
    fn type_parameters(&mut self) -> Res<Vec<TypeNote>> {
        self.expect("<", "type parameters")?;
        let mut all = Vec::new();
        while !all.is_empty() || !self.at(">") {
            all.push(self.type_pack_item()?);
            if !self.accept(",") {
                break;
            }
        }
        self.expect(">", "type parameters")?;
        Ok(all)
    }

    /// One type, a pack `(A, B)`, a variadic `...T` or a generic pack `T...`.
    fn type_pack_item(&mut self) -> Res<TypeNote> {
        let start = self.span();
        if self.accept("...") {
            let inner = self.type_()?;
            return Ok(TypeNote { span: start.to(inner.span), kind: TypeKind::Rest(Box::new(inner)) });
        }
        if let (Tok::Name(name), true) = (self.peek().clone(), self.at_ahead(1, "...")) {
            self.advance();
            self.advance();
            return Ok(TypeNote { kind: TypeKind::Generic(name), span: start.to(self.previous()) });
        }
        self.type_with(true)
    }

    fn type_(&mut self) -> Res<TypeNote> {
        self.type_with(false)
    }

    fn type_with(&mut self, allow_pack: bool) -> Res<TypeNote> {
        self.nested(|p| {
            let start = p.span();
            let mut has_either = p.accept("|");
            let mut has_both = !has_either && p.accept("&");
            let one = |mut all: Vec<TypeNote>, kind: fn(Vec<TypeNote>) -> TypeKind, end: Span| match all.len() {
                1 => all.remove(0),
                _ => TypeNote { span: all[0].span.to(end), kind: kind(all) },
            };
            // Luau doesn't allow both signs in one type. If somebody writes them anyway, "&" binds what is next to it, as
            // "*" does next to "+".
            let (mut either, mut both) = (Vec::new(), Vec::new());
            loop {
                let mut note = p.simple_type(allow_pack)?;
                while p.accept("?") {
                    has_either = true;
                    if !matches!(note.kind, TypeKind::Optional(_)) {
                        let span = note.span.to(p.previous());
                        note = TypeNote { kind: TypeKind::Optional(Box::new(note)), span };
                    }
                }
                both.push(note);
                if p.accept("&") {
                    has_both = true;
                    continue;
                }
                either.push(one(std::mem::take(&mut both), TypeKind::Both, p.previous()));
                if p.accept("|") {
                    has_either = true;
                } else {
                    if has_either && has_both {
                        p.report_at(
                            start.to(p.previous()),
                            "'&' next to '|' or '?' in a type needs brackets, as in '(A & B) | C'",
                        );
                    }
                    let mut note = one(either, TypeKind::Union, p.previous());
                    note.span.start = start.start;
                    return Ok(note);
                }
            }
        })
    }

    fn simple_type(&mut self, allow_pack: bool) -> Res<TypeNote> {
        let start = self.span();
        let kind = match self.peek().clone() {
            Tok::Sym("nil") => TypeKind::Nil,
            Tok::Sym(word @ ("true" | "false")) => TypeKind::Bool(word == "true"),
            Tok::Str(text) => TypeKind::Text(text),
            Tok::Name(name) => {
                self.advance();
                let kind = self.named_type(name)?;
                return Ok(TypeNote { kind, span: start.to(self.previous()) });
            }
            Tok::Sym("{") => return self.table_type(),
            Tok::Sym("<") => {
                let generics = self.generics(false)?;
                return self.function_type(false, generics);
            }
            Tok::Sym("(") => return self.function_type(allow_pack, Vec::new()),
            _ => return self.unexpected("type", "type annotation"),
        };
        self.advance();
        Ok(TypeNote { kind, span: start })
    }

    /// What follows the name of a type.
    fn named_type(&mut self, name: Rc<str>) -> Res<TypeKind> {
        if &*name == "typeof" && !self.at(".") {
            self.expect("(", "typeof type")?;
            self.types += 1;
            let result = self.expression();
            self.types -= 1;
            let inner = result?;
            self.expect(")", "typeof type")?;
            return Ok(TypeKind::Typeof(Box::new(inner)));
        }
        let (module, name) = if self.accept(".") { (Some(name), self.name("type name")?) } else { (None, name) };
        let args = if self.at("<") { self.type_parameters()? } else { Vec::new() };
        Ok(TypeKind::Name { module, name, args })
    }

    fn table_type(&mut self) -> Res<TypeNote> {
        let opener = Opener { word: "{", span: self.span() };
        self.advance();
        let (mut fields, mut has_index) = (Vec::new(), false);
        while !self.at("}") {
            let has_access = (self.at_name("read") || self.at_name("write")) && !self.at_ahead(1, ":");
            let access = if has_access { Some(self.name("access")?) } else { None };
            let start = self.span();
            let key = if self.accept("[") {
                // `["name"]` is a field like any other, and there can be many.
                let is_field = matches!(self.peek(), Tok::Str(_)) && self.at_ahead(1, "]");
                let key = self.type_()?;
                if !is_field && std::mem::replace(&mut has_index, true) {
                    self.report_at(start.to(self.span()), "A table type can have only one [key]");
                }
                self.expect("]", "table type")?;
                self.expect(":", "table type")?;
                TypeKey::Of(key)
            } else if self.at_ahead(1, ":") && matches!(self.peek(), Tok::Name(_)) {
                let name = self.name("field name")?;
                self.advance();
                TypeKey::Name(name)
            } else if fields.is_empty() {
                // `{ Part }` is a list, and has nothing else in it.
                fields.push(TypeField { access, key: TypeKey::List, value: self.type_()? });
                break;
            } else {
                return self.unexpected("a field with ':'", "table type");
            };
            let value = self.type_()?;
            fields.push(TypeField { access, key, value });
            if !self.accept(",") && !self.accept(";") {
                break;
            }
        }
        self.expect_closing("}", opener)?;
        Ok(TypeNote { kind: TypeKind::Table(fields), span: opener.span.to(self.previous()) })
    }

    /// `(A, name: B, ...C) -> D`, or a parenthesised type.
    fn function_type(&mut self, allow_pack: bool, generics: Vec<Generic>) -> Res<TypeNote> {
        let opener = Opener { word: "(", span: self.span() };
        self.expect("(", "function type")?;
        let mut params = Vec::new();
        let mut only_function = false;
        while !params.is_empty() || !self.at(")") {
            if matches!(self.peek(), Tok::Name(_)) && self.at_ahead(1, ":") {
                self.advance();
                self.advance();
                only_function = true;
            }
            let is_name = matches!(self.peek(), Tok::Name(_));
            let is_rest = self.at("...") || (is_name && self.at_ahead(1, "..."));
            only_function |= is_rest;
            params.push(self.type_pack_item()?);
            if is_rest || !self.accept(",") {
                break;
            }
        }
        self.expect_closing(")", opener)?;
        if self.accept("->") {
            let returns = Box::new(self.type_pack_item()?);
            let span = opener.span.to(returns.span);
            return Ok(TypeNote { kind: TypeKind::Function { generics, params, returns }, span });
        }
        if params.len() == 1 && !only_function {
            return Ok(params.remove(0));
        }
        if allow_pack {
            return Ok(TypeNote { kind: TypeKind::Pack(params), span: opener.span.to(self.previous()) });
        }
        self.unexpected("'->'", "function type")
    }
}
