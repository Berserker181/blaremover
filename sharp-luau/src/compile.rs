//! Compiles the syntax tree to register bytecode.
//!
//! Locals live in registers. One that a nested function captures and that is
//! also reassigned lives in a shared cell instead; other captures are copied.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::ast::*;
use crate::code::*;
use crate::diag::{Diagnostic, Severity, Span};
use crate::heap::Heap;
use crate::value::Value;
use crate::vm::arithmetic;

/// As many as official Luau has.
const MAX_REGISTERS: usize = 255;
/// Values of a table constructor stored per instruction.
const LIST_BATCH: usize = 32;

type Res<T> = Result<T, Box<Diagnostic>>;

pub fn compile(ast: &Ast, source: Rc<Source>, heap: &mut Heap, optimize: bool) -> Res<Rc<Proto>> {
    let mut compiler = Compiler {
        locals: &ast.locals,
        homes: vec![(usize::MAX, 0); ast.locals.len()],
        known: HashMap::new(),
        written_in: HashSet::new(),
        optimize,
        functions: Vec::new(),
        source,
        heap,
        position: 0,
        line_from: 0,
        last_line: (0, 1),
    };
    let (proto, _) = compiler.function(&ast.main)?;
    Ok(Rc::new(proto))
}

/// Compiles single functions of a script, without the script around them. What comes out takes the values of `known`,
/// the variables from outside that the functions use, and gives back the last one of the functions.
///
/// Each function comes with the variable that it has, if it is a "local function", and after all those that it uses.
pub(crate) fn compile_piece(
    locals: &[Local],
    known: &[LocalId],
    functions: &[(Option<LocalId>, &Function)],
    source: Rc<Source>,
    heap: &mut Heap,
) -> Res<Rc<Proto>> {
    let mut compiler = Compiler {
        locals,
        homes: vec![(usize::MAX, 0); locals.len()],
        known: HashMap::new(),
        written_in: HashSet::new(),
        optimize: true,
        functions: vec![FunctionState::default()],
        source: source.clone(),
        heap,
        position: 0,
        line_from: 0,
        last_line: (0, 1),
    };
    for id in known {
        let register = compiler.allocate(1)?;
        compiler.bind(*id, register);
    }
    let mut last = 0;
    for (id, function) in functions {
        last = compiler.allocate(1)?;
        if let Some(id) = id {
            compiler.bind(*id, last);
        }
        compiler.closure(function, last, id.is_some())?;
    }
    compiler.emit(Op::Return { a: last, n: 1 });
    let state = compiler.functions.pop().expect("the one from above");
    Ok(Rc::new(Proto {
        name: None,
        code: state.code,
        positions: state.positions,
        lines: state.lines,
        live: state.live,
        constants: state.constants,
        protos: state.protos,
        captures: Vec::new(),
        params: known.len() as u8,
        is_vararg: false,
        registers: state.most as u8,
        defined_at: 0,
        source,
        visited: Default::default(),
    }))
}

#[derive(PartialEq, Eq, Hash)]
enum ConstantKey {
    Number(u64),
    Str(Rc<[u8]>),
}

/// A value that is known before the script runs.
#[derive(Clone, PartialEq)]
enum Known {
    Nil,
    Bool(bool),
    Number(f64),
    Str(Rc<[u8]>),
}

/// Luau doesn't work out longer texts in advance.
const LONGEST_KNOWN_TEXT: usize = 4096;

#[derive(Default)]
struct FunctionState {
    code: Vec<Op>,
    positions: Vec<u32>,
    lines: Vec<u32>,
    live: Vec<u8>,
    constants: Vec<Value>,
    constant_ids: HashMap<ConstantKey, u32>,
    protos: Vec<Rc<Proto>>,
    captures: Vec<Capture>,
    captured: HashMap<LocalId, u8>,
    /// Registers below this are in use.
    top: usize,
    most: usize,
    loops: Vec<LoopState>,
}

#[derive(Default)]
struct LoopState {
    breaks: Vec<usize>,
    continues: Vec<usize>,
}

struct Compiler<'a> {
    locals: &'a [Local],
    /// The function depth and register each local was given.
    homes: Vec<(usize, u8)>,
    /// Locals that never change and whose value is known already. Empty without `optimize`.
    known: HashMap<LocalId, Known>,
    /// Those that Luau has in no register. It writes the value wherever one is used.
    written_in: HashSet<LocalId>,
    optimize: bool,
    functions: Vec<FunctionState>,
    source: Rc<Source>,
    heap: &'a mut Heap,
    /// What an error in the next instruction points at.
    position: u32,
    /// The place whose line the next instruction gets, as error messages name it. Like in official Luau, that is the part
    /// that was compiled last, which can be on another line than `position`.
    line_from: u32,
    /// The last place whose line was looked up, and its line.
    last_line: (u32, u32),
}

/// A value for an instruction that comes later.
#[derive(Clone, Copy)]
struct Operand {
    register: u8,
    /// Set for a variable of this function that is in a cell. Luau reads those only in the instruction itself, so a
    /// function that runs before it can still change what it gets. [`Compiler::fetch`] does the reading.
    cell: Option<u8>,
}

/// Where a variable is, seen from the function being compiled.
enum Place {
    Register(u8),
    Cell(u8),
    Upvalue(u8),
    UpvalueCell(u8),
}

impl Compiler<'_> {
    fn f(&mut self) -> &mut FunctionState {
        self.functions.last_mut().expect("compiling a function")
    }

    fn top(&self) -> usize {
        self.functions.last().map_or(0, |f| f.top)
    }

    fn emit(&mut self, op: Op) -> usize {
        let position = self.position;
        if self.last_line.0 != self.line_from {
            self.last_line = (self.line_from, self.source.lines.line(self.line_from));
        }
        let line = self.last_line.1;
        let f = self.f();
        f.code.push(op);
        f.positions.push(position);
        f.lines.push(line);
        f.live.push(f.top as u8);
        f.code.len() - 1
    }

    /// The next instructions belong to this place, both what an error points at and the line it names.
    fn go_to(&mut self, position: u32) {
        self.position = position;
        self.line_from = position;
    }

    fn here(&mut self) -> usize {
        self.f().code.len()
    }

    fn patch(&mut self, jumps: Vec<usize>, target: usize) {
        for at in jumps {
            match &mut self.f().code[at] {
                Op::Jump { to }
                | Op::JumpIf { to, .. }
                | Op::JumpIfNot { to, .. }
                | Op::Compare { to, .. }
                | Op::ForPrep { to, .. } => *to = target as u32,
                other => unreachable!("{other:?} is not a jump"),
            }
        }
    }

    fn patch_here(&mut self, jumps: Vec<usize>) {
        let target = self.here();
        self.patch(jumps, target);
    }

    fn error<T>(&self, span: Span, message: String) -> Res<T> {
        Err(Box::new(Diagnostic { severity: Severity::Error, rule: "Limit", message, span, because: Vec::new() }))
    }

    /// Takes the next `count` registers.
    fn allocate(&mut self, count: usize) -> Res<u8> {
        let first = self.top();
        if first + count > MAX_REGISTERS {
            let start = self.position;
            return self.error(
                Span { start, end: start + 1 },
                format!("Out of registers when trying to allocate {count} registers: exceeded limit {MAX_REGISTERS}"),
            );
        }
        let f = self.f();
        f.top += count;
        f.most = f.most.max(f.top);
        Ok(first as u8)
    }

    fn constant(&mut self, key: ConstantKey) -> u32 {
        if let Some(id) = self.f().constant_ids.get(&key) {
            return *id;
        }
        let value = match &key {
            ConstantKey::Number(bits) => Value::Number(f64::from_bits(*bits)),
            ConstantKey::Str(bytes) => Value::Str(self.heap.string(bytes)),
        };
        let f = self.f();
        let id = f.constants.len() as u32;
        f.constants.push(value);
        f.constant_ids.insert(key, id);
        id
    }

    fn string(&mut self, bytes: &[u8]) -> u32 {
        self.constant(ConstantKey::Str(bytes.into()))
    }

    // ------------------------------------------------------------- variables

    fn is_cell(&self, id: LocalId) -> bool {
        self.locals[id].captured && self.locals[id].assigned()
    }

    /// Records that `id` now lives in `register`, whose value is ready.
    fn bind(&mut self, id: LocalId, register: u8) {
        self.homes[id] = (self.functions.len() - 1, register);
        if self.is_cell(id) {
            self.emit(Op::NewCell { a: register });
        }
    }

    fn place(&mut self, id: LocalId) -> Res<Place> {
        let depth = self.functions.len() - 1;
        let (home, register) = self.homes[id];
        let cell = self.is_cell(id);
        if home == depth {
            return Ok(if cell { Place::Cell(register) } else { Place::Register(register) });
        }
        let index = self.capture(depth, id)?;
        Ok(if cell { Place::UpvalueCell(index) } else { Place::Upvalue(index) })
    }

    fn capture(&mut self, depth: usize, id: LocalId) -> Res<u8> {
        if let Some(index) = self.functions[depth].captured.get(&id) {
            return Ok(*index);
        }
        let (home, register) = self.homes[id];
        let capture = if home + 1 == depth {
            Capture::Register(register)
        } else {
            Capture::Upvalue(self.capture(depth - 1, id)?)
        };
        let f = &mut self.functions[depth];
        if f.captures.len() >= 200 {
            return self.error(self.locals[id].span, "Out of upvalue registers: exceeded limit 200".into());
        }
        let index = f.captures.len() as u8;
        f.captures.push(capture);
        f.captured.insert(id, index);
        Ok(index)
    }

    fn store_local(&mut self, id: LocalId, from: u8) -> Res<()> {
        match self.place(id)? {
            Place::Register(a) => {
                if a != from {
                    self.emit(Op::Move { a, b: from });
                }
            }
            Place::Cell(a) => {
                self.emit(Op::SetCell { a, b: from });
            }
            Place::UpvalueCell(index) => {
                self.emit(Op::SetUpvalueCell { index, b: from });
            }
            Place::Upvalue(_) => unreachable!("assigned captures are cells"),
        }
        Ok(())
    }

    // ------------------------------------------------------------- functions

    fn function(&mut self, function: &Function) -> Res<(Proto, Vec<Capture>)> {
        let outer = (self.position, self.line_from);
        self.functions.push(FunctionState::default());
        self.go_to(function.span.start);
        for param in &function.params {
            let register = self.allocate(1)?;
            self.homes[*param] = (self.functions.len() - 1, register);
        }
        for param in &function.params {
            self.bind(*param, self.homes[*param].1);
        }
        self.block(&function.body)?;
        self.go_to(function.body.end.start);
        self.emit(Op::Return { a: 0, n: 0 });
        (self.position, self.line_from) = outer;
        let state = self.functions.pop().expect("pushed above");
        let proto = Proto {
            name: function.name.clone(),
            code: state.code,
            positions: state.positions,
            lines: state.lines,
            live: state.live,
            constants: state.constants,
            protos: state.protos,
            captures: Vec::new(),
            params: function.params.len() as u8,
            is_vararg: function.is_vararg,
            registers: state.most as u8,
            defined_at: function.span.start,
            source: self.source.clone(),
            visited: Default::default(),
        };
        Ok((proto, state.captures))
    }

    fn closure(&mut self, function: &Function, dst: u8, is_local_function: bool) -> Res<()> {
        let (mut proto, mut captures) = self.function(function)?;
        if is_local_function {
            for capture in &mut captures {
                if matches!(capture, Capture::Register(r) if *r == dst) {
                    *capture = Capture::This;
                }
            }
        }
        proto.captures = captures;
        let f = self.f();
        let index = f.protos.len() as u32;
        f.protos.push(Rc::new(proto));
        self.emit(Op::Closure { a: dst, proto: index });
        Ok(())
    }

    // ------------------------------------------------------------ statements

    fn block(&mut self, block: &Block) -> Res<()> {
        let top = self.top();
        self.unscoped_block(block)?;
        self.f().top = top;
        Ok(())
    }

    fn unscoped_block(&mut self, block: &Block) -> Res<()> {
        for stat in &block.stats {
            self.go_to(stat.span.start);
            self.statement(stat)?;
        }
        Ok(())
    }

    fn statement(&mut self, stat: &Stat) -> Res<()> {
        match &stat.kind {
            StatKind::Local { vars, values } => {
                let first = self.values_to(values, vars.len())?;
                for (offset, var) in vars.iter().enumerate() {
                    self.bind(*var, first + offset as u8);
                    if self.optimize && !self.locals[*var].assigned() {
                        let value = match values.get(offset) {
                            Some(value) => self.known(value),
                            None if values.last().is_some_and(Expr::is_multi) => None,
                            None => Some(Known::Nil),
                        };
                        self.known.extend(value.map(|value| (*var, value)));
                    }
                }
                if values.len() <= vars.len() && vars.iter().all(|var| self.known.contains_key(var)) {
                    self.written_in.extend(vars);
                }
            }
            StatKind::LocalFunction { var, func } => {
                let register = self.allocate(1)?;
                if self.is_cell(*var) {
                    self.emit(Op::LoadNil { a: register, n: 1 });
                    self.bind(*var, register);
                    let top = self.top();
                    let temp = self.allocate(1)?;
                    self.closure(func, temp, false)?;
                    self.emit(Op::SetCell { a: register, b: temp });
                    self.f().top = top;
                } else {
                    self.bind(*var, register);
                    self.closure(func, register, true)?;
                }
            }
            StatKind::Function { target, func } => {
                let top = self.top();
                let target = self.target(target)?;
                let temp = self.allocate(1)?;
                self.closure(func, temp, false)?;
                self.store(&target, temp)?;
                self.f().top = top;
            }
            StatKind::Assign { targets, values } => self.assign(targets, values)?,
            StatKind::Compound { target, op, value } => self.compound(target, *op, value)?,
            StatKind::Call(call) => {
                let top = self.top();
                self.call(call, None, 0)?;
                self.f().top = top;
            }
            StatKind::Do(body) => self.block(body)?,
            StatKind::While { cond, body } => {
                let start = self.here();
                let top = self.top();
                let exits = self.condition(cond)?;
                self.f().loops.push(LoopState::default());
                self.block(body)?;
                self.f().top = top;
                self.go_to(body.end.start);
                // `continue` goes to the jump back, which counts the steps, and not straight to the start.
                let back = self.here();
                self.end_loop(start, back, exits);
            }
            StatKind::Repeat { body, cond } => {
                let start = self.here();
                let top = self.top();
                self.f().loops.push(LoopState::default());
                self.unscoped_block(body)?;
                let test = self.here();
                self.go_to(cond.span.start);
                let exits = self.branch(cond, true, None)?;
                self.f().top = top;
                self.end_loop(start, test, exits);
            }
            StatKind::If { arms, otherwise } => {
                let mut ends = Vec::new();
                for (index, (cond, body)) in arms.iter().enumerate() {
                    if index > 0 {
                        self.go_to(cond.span.start);
                    }
                    self.position = cond.span.start;
                    let top = self.top();
                    let skip = self.condition(cond)?;
                    self.block(body)?;
                    self.f().top = top;
                    if index + 1 < arms.len() || otherwise.is_some() {
                        ends.push(self.emit(Op::Jump { to: 0 }));
                    }
                    self.patch_here(skip);
                }
                if let Some(body) = otherwise {
                    self.block(body)?;
                }
                self.patch_here(ends);
            }
            StatKind::NumericFor { var, from, to, step, body } => {
                let top = self.top();
                // The counter, limit and step, then the visible variable.
                let base = self.allocate(4)?;
                self.expr_to(from, base)?;
                self.expr_to(to, base + 1)?;
                match step {
                    Some(step) => self.expr_to(step, base + 2)?,
                    None => {
                        let k = self.constant(ConstantKey::Number(1f64.to_bits()));
                        self.emit(Op::LoadK { a: base + 2, k });
                    }
                }
                self.position = stat.span.start;
                let prep = self.emit(Op::ForPrep { a: base, to: 0 });
                let start = self.here();
                self.f().loops.push(LoopState::default());
                self.bind(*var, base + 3);
                self.block(body)?;
                self.go_to(stat.span.start);
                let state = self.f().loops.pop().unwrap_or_default();
                self.patch_here(state.continues);
                self.emit(Op::ForLoop { a: base, to: start as u32 });
                self.patch_here(vec![prep]);
                self.patch_here(state.breaks);
                self.f().top = top;
            }
            StatKind::GenericFor { vars, values, body } => {
                let top = self.top();
                self.values_to(values, 3)?;
                let base = top as u8;
                self.position = values.first().map_or(stat.span, |v| v.span).start;
                self.emit(Op::IterPrep { a: base });
                let enter = self.emit(Op::Jump { to: 0 });
                let first = self.allocate(vars.len().max(3))?;
                let start = self.here();
                self.f().loops.push(LoopState::default());
                for (offset, var) in vars.iter().enumerate() {
                    self.bind(*var, first + offset as u8);
                }
                self.block(body)?;
                self.go_to(stat.span.start);
                self.position = values.first().map_or(stat.span, |v| v.span).start;
                let state = self.f().loops.pop().unwrap_or_default();
                self.patch_here(state.continues);
                self.patch_here(vec![enter]);
                self.emit(Op::IterNext { a: base, n: vars.len() as u8, to: start as u32 });
                self.emit(Op::IterTest { a: base, to: start as u32 });
                self.patch_here(state.breaks);
                self.f().top = top;
            }
            StatKind::Return(values) => {
                let top = self.top();
                match values.as_slice() {
                    [] => {
                        self.emit(Op::Return { a: 0, n: 0 });
                    }
                    [single] if !single.is_multi() => {
                        let a = self.any(single)?;
                        self.emit(Op::Return { a, n: 1 });
                    }
                    _ => {
                        if values.len() >= MULTI as usize {
                            return self
                                .error(stat.span, "Exceeded return count limit; simplify the code to compile".into());
                        }
                        let n = self.list(values)?;
                        self.emit(Op::Return { a: top as u8, n });
                    }
                }
                self.f().top = top;
            }
            StatKind::Break => {
                let jump = self.emit(Op::Jump { to: 0 });
                if let Some(state) = self.f().loops.last_mut() {
                    state.breaks.push(jump);
                }
            }
            StatKind::Continue => {
                let jump = self.emit(Op::Jump { to: 0 });
                if let Some(state) = self.f().loops.last_mut() {
                    state.continues.push(jump);
                }
            }
            StatKind::Type(_) | StatKind::Error => {}
        }
        Ok(())
    }

    fn end_loop(&mut self, start: usize, continue_at: usize, exits: Vec<usize>) {
        let state = self.f().loops.pop().unwrap_or_default();
        self.emit(Op::Loop { to: start as u32 });
        self.patch(state.continues, continue_at);
        self.patch_here(exits);
        self.patch_here(state.breaks);
    }

    /// Evaluates `values` into exactly `count` new consecutive registers.
    fn values_to(&mut self, values: &[Expr], count: usize) -> Res<u8> {
        let first = self.top() as u8;
        for (index, value) in values.iter().enumerate() {
            let is_last = index + 1 == values.len();
            if index >= count {
                let top = self.top();
                let temp = self.allocate(1)?;
                self.expr_to(value, temp)?;
                self.f().top = top;
            } else if is_last && value.is_multi() && index + 1 < count {
                let wanted = count - index;
                let at = self.top();
                // One less than all registers, as the number for all of them stands for "any number".
                let fixed = u8::try_from(wanted).ok().filter(|n| *n != MULTI);
                let Some(fixed) = fixed else {
                    return self.error(value.span, format!("Out of registers when trying to allocate {wanted} registers: exceeded limit {MAX_REGISTERS}"));
                };
                self.multi(value, fixed)?;
                self.f().top = at;
                self.allocate(wanted)?;
            } else {
                let register = self.allocate(1)?;
                self.expr_to(value, register)?;
            }
        }
        let have = self.top() - first as usize;
        if have < count {
            let a = self.allocate(count - have)?;
            self.emit(Op::LoadNil { a, n: (count - have) as u8 });
        }
        Ok(first)
    }

    /// Evaluates a list at the top of the stack. Returns the count, or
    /// `MULTI` if the last expression can produce any number of values.
    fn list(&mut self, values: &[Expr]) -> Res<u8> {
        for (index, value) in values.iter().enumerate() {
            if index + 1 == values.len() && value.is_multi() {
                self.multi(value, MULTI)?;
                return Ok(MULTI);
            }
            let register = self.allocate(1)?;
            self.expr_to(value, register)?;
        }
        Ok(values.len() as u8)
    }

    /// Puts `count` results of a call or `...` at the top of the stack.
    fn multi(&mut self, expr: &Expr, count: u8) -> Res<()> {
        if let ExprKind::Vararg = expr.kind {
            let a = self.top() as u8;
            let top = self.top();
            self.allocate(if count == MULTI { 1 } else { count as usize })?;
            self.f().top = top;
            self.go_to(expr.span.start);
            self.emit(Op::Vararg { a, n: count });
            return Ok(());
        }
        self.call(expr, None, count)
    }

    // ----------------------------------------------------------- assignments

    fn assign(&mut self, targets: &[Expr], values: &[Expr]) -> Res<()> {
        let top = self.top();
        if let ([target], [value]) = (targets, values) {
            let place = self.target(target)?;
            match self.own_register(&place)? {
                Some(register) => self.expr_to_local(value, register)?,
                None => {
                    let from = self.operand(value)?;
                    let from = self.fetch(from);
                    self.store(&place, from)?;
                }
            }
        } else {
            self.assign_many(targets, values)?;
        }
        self.f().top = top;
        Ok(())
    }

    /// `a, t.x = 1, 2`. In Luau's order: a variable of this function gets its value at once, unless another part of the
    /// statement still needs the old one. Then come all other targets from left to right, and last the variables that waited.
    fn assign_many(&mut self, targets: &[Expr], values: &[Expr]) -> Res<()> {
        let places = targets.iter().map(|target| self.target(target)).collect::<Res<Vec<_>>>()?;
        let waiting = self.needed_later(targets, &places, values);
        let mut from = Vec::with_capacity(places.len());
        for (index, value) in values.iter().enumerate() {
            let Some(place) = places.get(index) else {
                let top = self.top();
                let unused = self.allocate(1)?;
                self.expr_to(value, unused)?;
                self.f().top = top;
                continue;
            };
            if index + 1 == values.len() && values.len() < places.len() {
                let first = self.values_to(&values[index..], places.len() - index)?;
                from.extend(
                    (first..).take(places.len() - index).map(|register| Some(Operand { register, cell: None })),
                );
            } else if !self.is_own(place) {
                from.push(Some(self.operand(value)?));
            } else if waiting[index] {
                let register = self.allocate(1)?;
                self.expr_to(value, register)?;
                from.push(Some(Operand { register, cell: None }));
            } else {
                match self.own_register(place)? {
                    Some(register) => self.expr_to_local(value, register)?,
                    None => {
                        let top = self.top();
                        let register = self.allocate(1)?;
                        self.expr_to(value, register)?;
                        self.store(place, register)?;
                        self.f().top = top;
                    }
                }
                from.push(None);
            }
        }
        for own in [false, true] {
            for (place, from) in places.iter().zip(&from) {
                if let (true, Some(from)) = (self.is_own(place) == own, *from) {
                    let from = self.fetch(from);
                    self.store(place, from)?;
                }
            }
        }
        Ok(())
    }

    /// For each target, whether it is a variable of this function whose old value the statement reads after Luau would
    /// have written the new one. Only what is written in the statement counts, not what a function in it does.
    fn needed_later(&self, targets: &[Expr], places: &[Target], values: &[Expr]) -> Vec<bool> {
        let own = |index: usize| match places[index].kind {
            TargetKind::Local(id) if self.is_own(&places[index]) => Some(id),
            _ => None,
        };
        let mut assigned: Vec<LocalId> = Vec::new();
        let mut needed: Vec<LocalId> = Vec::new();
        let used_in = |value: &Expr, id: LocalId| {
            let local = &self.locals[id];
            local
                .reads
                .iter()
                .chain(&local.writes)
                .any(|r| !r.in_type && value.span.start <= r.span.start && r.span.end <= value.span.end)
        };
        for (index, _) in targets.iter().enumerate() {
            if let Some(id) = own(index) {
                needed.extend(
                    values.get(index).into_iter().flat_map(|value| assigned.iter().filter(|id| used_in(value, **id))),
                );
                assigned.push(id);
            }
        }
        for (index, value) in values.iter().enumerate() {
            if index >= targets.len() || own(index).is_none() {
                needed.extend(assigned.iter().filter(|id| used_in(value, **id)));
            }
        }
        for target in targets {
            let parts = match &target.kind {
                ExprKind::Field(object, ..) => [Some(&**object), None],
                ExprKind::Index(object, key) => [Some(&**object), Some(&**key)],
                _ => [None, None],
            };
            needed.extend(parts.into_iter().flatten().filter_map(|part| match part.ungrouped().kind {
                ExprKind::Local(id) => Some(id),
                _ => None,
            }));
        }
        (0..targets.len()).map(|index| own(index).is_some_and(|id| needed.contains(&id))).collect()
    }

    /// Whether the target is a variable of the function that is being compiled.
    fn is_own(&self, target: &Target) -> bool {
        matches!(target.kind, TargetKind::Local(id) if self.homes[id].0 == self.functions.len() - 1)
    }

    /// The register of a target that is a variable without a cell.
    fn own_register(&mut self, target: &Target) -> Res<Option<u8>> {
        let TargetKind::Local(id) = target.kind else { return Ok(None) };
        Ok(match self.place(id)? {
            Place::Register(register) => Some(register),
            _ => None,
        })
    }

    /// Evaluates into the register of a variable, which the expression may use.
    fn expr_to_local(&mut self, value: &Expr, register: u8) -> Res<()> {
        // Written directly only if the old value is not needed after the first instruction that writes the register.
        if is_single_step(value) {
            return self.expr_to(value, register);
        }
        let top = self.top();
        let temp = self.allocate(1)?;
        self.expr_to(value, temp)?;
        self.emit(Op::Move { a: register, b: temp });
        self.f().top = top;
        Ok(())
    }

    /// Evaluates the parts of an assignment target.
    fn target(&mut self, expr: &Expr) -> Res<Target> {
        self.go_to(expr.span.start);
        let mut line_from = expr.span.start;
        let kind = match &expr.kind {
            ExprKind::Local(id) => TargetKind::Local(*id),
            ExprKind::Global(name) => TargetKind::Global(self.string(name.as_bytes())),
            ExprKind::Field(object, name, _) => {
                let object = self.operand(object)?;
                TargetKind::Field(object, self.string(name.as_bytes()))
            }
            ExprKind::Index(object, key) => {
                line_from = key.span.start;
                let object = self.operand(object)?;
                TargetKind::Index(object, self.operand(key)?)
            }
            _ => return self.error(expr.span, "Assigned expression must be a variable or a field".into()),
        };
        Ok(Target { kind, position: focus(expr).start, line_from })
    }

    fn at_target(&mut self, target: &Target) {
        self.position = target.position;
        self.line_from = target.line_from;
    }

    fn store(&mut self, target: &Target, from: u8) -> Res<()> {
        self.at_target(target);
        match target.kind {
            TargetKind::Local(id) => self.store_local(id, from)?,
            TargetKind::Global(k) => {
                self.emit(Op::SetGlobal { a: from, k });
            }
            TargetKind::Field(object, k) => {
                let a = self.fetch(object);
                self.emit(Op::SetField { a, b: from, k });
            }
            TargetKind::Index(object, key) => {
                let (a, b) = (self.fetch(object), self.fetch(key));
                self.emit(Op::SetIndex { a, b, c: from });
            }
        }
        Ok(())
    }

    /// Reads the value that a target has now into `a`.
    fn load(&mut self, target: &Target, expr: &Expr, a: u8) -> Res<()> {
        self.at_target(target);
        match target.kind {
            TargetKind::Local(_) => self.expr_to(expr, a)?,
            TargetKind::Global(k) => {
                self.emit(Op::GetGlobal { a, k });
            }
            TargetKind::Field(object, k) => {
                let b = self.fetch(object);
                self.emit(Op::GetField { a, b, k });
            }
            TargetKind::Index(object, key) => {
                let (b, c) = (self.fetch(object), self.fetch(key));
                self.emit(Op::GetIndex { a, b, c });
            }
        }
        Ok(())
    }

    fn compound(&mut self, target: &Expr, op: BinOp, value: &Expr) -> Res<()> {
        let top = self.top();
        let place = self.target(target)?;
        if op == BinOp::Concat {
            // The old value is in the newest register, so the new one goes right after.
            let old = self.allocate(1)?;
            self.load(&place, target, old)?;
            let right = self.allocate(1)?;
            self.expr_to(value, right)?;
            self.position = place.position;
            self.emit(Op::Concat { a: old, b: old, n: 2 });
            self.store(&place, old)?;
        } else {
            let direct = self.own_register(&place)?;
            // A variable of this function is only read when the new value is there.
            let old = if self.is_own(&place) {
                self.operand(target)?
            } else {
                let register = self.allocate(1)?;
                self.load(&place, target, register)?;
                Operand { register, cell: None }
            };
            let a = direct.unwrap_or(old.register);
            self.arith(op, a, old, value, target.span.start)?;
            if direct.is_none() {
                self.store(&place, a)?;
            }
        }
        self.f().top = top;
        Ok(())
    }

    // --------------------------------------------------------- known values

    /// The value of an expression, if Luau's compiler knows it at level 1. A power can give something else when its values
    /// are known, and an expression whose value is known needs only one register. Not covered: fields of constant tables.
    fn known(&self, expr: &Expr) -> Option<Known> {
        let truthy = |value: &Known| !matches!(value, Known::Nil | Known::Bool(false));
        Some(match &expr.kind {
            ExprKind::Nil => Known::Nil,
            ExprKind::Bool(value) => Known::Bool(*value),
            ExprKind::Number(n) => Known::Number(*n),
            ExprKind::Str(text) => Known::Str(text.clone()),
            ExprKind::Local(id) => self.known.get(id)?.clone(),
            ExprKind::Group(inner) => self.known(inner)?,
            ExprKind::Unary(op, operand) => match (op, self.known(operand)?) {
                (UnOp::Not, value) => Known::Bool(!truthy(&value)),
                (UnOp::Neg, Known::Number(n)) => Known::Number(-n),
                (UnOp::Len, Known::Str(text)) => Known::Number(text.len() as f64),
                _ => return None,
            },
            ExprKind::Binary(op, left, right) => {
                let left = self.known(left)?;
                match op {
                    BinOp::And if !truthy(&left) => return Some(left),
                    BinOp::Or if truthy(&left) => return Some(left),
                    _ => {}
                }
                let right = self.known(right)?;
                match (op, &left, &right) {
                    (BinOp::And | BinOp::Or, ..) => right,
                    (BinOp::Eq, ..) => Known::Bool(left == right),
                    (BinOp::Ne, ..) => Known::Bool(left != right),
                    (BinOp::Concat, Known::Str(a), Known::Str(b)) if a.len() + b.len() <= LONGEST_KNOWN_TEXT => {
                        Known::Str([&**a, &**b].concat().into())
                    }
                    (_, Known::Number(a), Known::Number(b)) => match op {
                        BinOp::Lt => Known::Bool(a < b),
                        BinOp::Le => Known::Bool(a <= b),
                        BinOp::Gt => Known::Bool(a > b),
                        BinOp::Ge => Known::Bool(a >= b),
                        _ => Known::Number(arithmetic(arithmetic_op(*op)?, *a, *b)),
                    },
                    _ => return None,
                }
            }
            ExprKind::IfElse(parts) => {
                let [cond, yes, no] = &**parts;
                self.known(if truthy(&self.known(cond)?) { yes } else { no })?
            }
            ExprKind::Interp(strings, values) => {
                let mut text = strings.first()?.to_vec();
                for (value, after) in values.iter().zip(&strings[1..]) {
                    let Known::Str(value) = self.known(value)? else { return None };
                    text.extend_from_slice(&value);
                    text.extend_from_slice(after);
                }
                if text.len() > LONGEST_KNOWN_TEXT {
                    return None;
                }
                Known::Str(text.into())
            }
            _ => return None,
        })
    }

    /// Whether a value that Luau's compiler knows counts as true.
    fn known_truth(&self, expr: &Expr) -> Option<bool> {
        if !self.optimize {
            return None;
        }
        self.known(expr).map(|value| !matches!(value, Known::Nil | Known::Bool(false)))
    }

    fn known_number(&self, expr: &Expr) -> Option<f64> {
        match self.known(expr) {
            Some(Known::Number(n)) if self.optimize => Some(n),
            _ => None,
        }
    }

    // ----------------------------------------------------------- expressions

    /// Evaluates to some register: a local's own, or a new temporary.
    fn any(&mut self, expr: &Expr) -> Res<u8> {
        let operand = self.operand(expr)?;
        Ok(self.fetch(operand))
    }

    /// Like `any`, for a value that isn't used at once: whatever the code in between changes, it changes too.
    fn operand(&mut self, expr: &Expr) -> Res<Operand> {
        if let ExprKind::Local(id) = expr.ungrouped().kind {
            if self.written_in.contains(&id) {
                // The value is loaded on this line.
                self.line_from = expr.span.start;
            }
            match self.place(id)? {
                Place::Register(register) => return Ok(Operand { register, cell: None }),
                Place::Cell(cell) => return Ok(Operand { register: self.allocate(1)?, cell: Some(cell) }),
                _ => {}
            }
        }
        let register = self.allocate(1)?;
        self.expr_to(expr, register)?;
        Ok(Operand { register, cell: None })
    }

    fn fetch(&mut self, operand: Operand) -> u8 {
        if let Some(b) = operand.cell {
            self.emit(Op::GetCell { a: operand.register, b });
        }
        operand.register
    }

    /// Whether Luau has an own instruction for this key, which then is a part of it.
    fn is_short_key(&self, key: &Expr) -> bool {
        if !self.optimize {
            return matches!(key.kind, ExprKind::Str(_));
        }
        match self.known(key) {
            Some(Known::Str(_)) => true,
            Some(Known::Number(n)) => (1.0..=256.0).contains(&n) && n.fract() == 0.0,
            _ => false,
        }
    }

    fn arith(&mut self, op: BinOp, a: u8, left: Operand, right: &Expr, position: u32) -> Res<()> {
        let op = arithmetic_op(op).expect("only arithmetic is compiled here");
        let constant = match right.kind {
            // A known exponent can change the result, so it has to be known exactly where Luau knows it.
            _ if self.optimize || op == Arith::Pow => self.known_number(right),
            ExprKind::Number(n) => {
                self.line_from = right.span.start;
                Some(n)
            }
            _ => None,
        };
        let compiled = match constant {
            Some(n) => {
                let k = self.constant(ConstantKey::Number(n.to_bits()));
                Op::ArithK { op, a, b: self.fetch(left), k }
            }
            _ => {
                let right = self.operand(right)?;
                Op::Arith { op, a, b: self.fetch(left), c: self.fetch(right) }
            }
        };
        self.position = position;
        self.emit(compiled);
        Ok(())
    }

    /// Evaluates into `dst`, whose old value must no longer be needed unless
    /// `is_single_step` holds for the expression.
    fn expr_to(&mut self, expr: &Expr, dst: u8) -> Res<()> {
        self.go_to(expr.span.start);
        let has_parts = matches!(
            expr.kind,
            ExprKind::Group(_)
                | ExprKind::Unary(..)
                | ExprKind::Binary(..)
                | ExprKind::IfElse(_)
                | ExprKind::Interp(..)
        );
        if let Some(known) = if has_parts && self.optimize { self.known(expr) } else { None } {
            let op = match known {
                Known::Nil => Op::LoadNil { a: dst, n: 1 },
                Known::Bool(value) => Op::LoadBool { a: dst, value },
                Known::Number(n) => Op::LoadK { a: dst, k: self.constant(ConstantKey::Number(n.to_bits())) },
                Known::Str(text) => Op::LoadK { a: dst, k: self.constant(ConstantKey::Str(text)) },
            };
            self.emit(op);
            return Ok(());
        }
        let top = self.top();
        match &expr.kind {
            ExprKind::Nil | ExprKind::Error => {
                self.emit(Op::LoadNil { a: dst, n: 1 });
            }
            ExprKind::Bool(value) => {
                self.emit(Op::LoadBool { a: dst, value: *value });
            }
            ExprKind::Number(n) => {
                let k = self.constant(ConstantKey::Number(n.to_bits()));
                self.emit(Op::LoadK { a: dst, k });
            }
            ExprKind::Str(s) => {
                let k = self.constant(ConstantKey::Str(s.clone()));
                self.emit(Op::LoadK { a: dst, k });
            }
            ExprKind::Vararg => {
                self.emit(Op::Vararg { a: dst, n: 1 });
            }
            ExprKind::Local(id) => match self.place(*id)? {
                Place::Register(b) => {
                    if b != dst {
                        self.emit(Op::Move { a: dst, b });
                    }
                }
                Place::Cell(b) => {
                    self.emit(Op::GetCell { a: dst, b });
                }
                Place::Upvalue(index) => {
                    self.emit(Op::GetUpvalue { a: dst, index });
                }
                Place::UpvalueCell(index) => {
                    self.emit(Op::GetUpvalueCell { a: dst, index });
                }
            },
            ExprKind::Global(name) => {
                let k = self.string(name.as_bytes());
                self.emit(Op::GetGlobal { a: dst, k });
            }
            ExprKind::Field(object, name, span) => {
                let b = self.any(object)?;
                let k = self.string(name.as_bytes());
                self.go_to(span.start);
                self.emit(Op::GetField { a: dst, b, k });
            }
            ExprKind::Index(object, key) => {
                let object = self.operand(object)?;
                let op = if let ExprKind::Str(s) = &key.kind {
                    Op::GetField { a: dst, b: self.fetch(object), k: self.constant(ConstantKey::Str(s.clone())) }
                } else {
                    let key = self.operand(key)?;
                    Op::GetIndex { a: dst, b: self.fetch(object), c: self.fetch(key) }
                };
                self.position = key.span.start;
                if self.is_short_key(key) {
                    self.line_from = key.span.start;
                }
                self.emit(op);
            }
            ExprKind::Call(_) => self.call(expr, Some(dst), 1)?,
            ExprKind::Function(function) => self.closure(function, dst, false)?,
            ExprKind::Table(items) => self.table(items, dst)?,
            ExprKind::Unary(op, operand) => {
                if let (UnOp::Neg, ExprKind::Number(n)) = (op, &operand.kind) {
                    let k = self.constant(ConstantKey::Number((-n).to_bits()));
                    self.emit(Op::LoadK { a: dst, k });
                } else {
                    let b = self.any(operand)?;
                    self.position = expr.span.start;
                    self.emit(match op {
                        UnOp::Not => Op::Not { a: dst, b },
                        UnOp::Neg => Op::Neg { a: dst, b },
                        UnOp::Len => Op::Len { a: dst, b },
                    });
                }
            }
            ExprKind::Binary(op, left, right) => match op {
                BinOp::And | BinOp::Or => {
                    let when = *op == BinOp::Or;
                    if let Some(left) = self.known_truth(left) {
                        // The other case is a known value as a whole.
                        debug_assert_ne!(left, when);
                        self.expr_to(right, dst)?;
                    } else {
                        let is_part =
                            !is_condition(left) && (self.is_in_register(right) || self.known_truth(right).is_some());
                        let jumps = self.branch(left, when, Some(dst))?;
                        let line_from = self.line_from;
                        self.expr_to(right, dst)?;
                        if is_part {
                            self.line_from = line_from;
                        }
                        self.patch_here(jumps);
                    }
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    let yes = self.branch(expr, true, None)?;
                    self.emit(Op::LoadBool { a: dst, value: false });
                    let end = self.emit(Op::Jump { to: 0 });
                    self.patch_here(yes);
                    self.emit(Op::LoadBool { a: dst, value: true });
                    self.patch_here(vec![end]);
                }
                BinOp::Concat => {
                    let mut parts = vec![&**left];
                    let mut rest = &**right;
                    while let ExprKind::Binary(BinOp::Concat, left, right) = &rest.kind {
                        parts.push(left);
                        rest = right;
                    }
                    parts.push(rest);
                    self.concat(&parts, dst, expr.span.start)?;
                }
                _ => {
                    let left = self.operand(left)?;
                    self.arith(*op, dst, left, right, expr.span.start)?;
                }
            },
            ExprKind::IfElse(parts) => {
                let [cond, yes, no] = &**parts;
                if let Some(cond) = self.known_truth(cond) {
                    self.expr_to(if cond { yes } else { no }, dst)?;
                } else {
                    let line_from = self.line_from;
                    let skip = self.condition(cond)?;
                    self.expr_to(yes, dst)?;
                    let end = self.emit(Op::Jump { to: 0 });
                    self.patch_here(skip);
                    self.expr_to(no, dst)?;
                    self.patch_here(vec![end]);
                    // Luau makes "x or y" out of "if x then x else y", and "x and y" out of "if x then y else x".
                    let is_cheap = |other: &Expr| self.is_in_register(other) || self.known_truth(other).is_some();
                    let is_cond = |other: &Expr| match (&cond.ungrouped().kind, &other.ungrouped().kind) {
                        (ExprKind::Local(a), ExprKind::Local(b)) => a == b && self.is_in_register(cond),
                        _ => false,
                    };
                    if is_cond(yes) && is_cheap(no) || is_cond(no) && is_cheap(yes) {
                        self.line_from = line_from;
                    }
                }
            }
            ExprKind::Interp(strings, values) => {
                let first = self.top() as u8;
                let mut parts = Vec::with_capacity(values.len());
                for (index, text) in strings.iter().enumerate() {
                    if !text.is_empty() || index == 0 {
                        let a = self.allocate(1)?;
                        let k = self.constant(ConstantKey::Str(text.clone()));
                        self.emit(Op::LoadK { a, k });
                    }
                    if let Some(value) = values.get(index) {
                        let a = self.allocate(1)?;
                        self.expr_to(value, a)?;
                        parts.push((a, value.span.start));
                    }
                }
                // Only once all values are there does any `__tostring` run.
                for (a, position) in parts {
                    self.position = position;
                    self.emit(Op::ToString { a });
                }
                let n = self.top() as u8 - first;
                self.emit(Op::Concat { a: dst, b: first, n });
            }
            // The parser only makes a local in a condition, which `condition` compiles.
            ExprKind::Group(inner) | ExprKind::Let(_, inner) => self.expr_to(inner, dst)?,
        }
        self.f().top = top;
        Ok(())
    }

    /// Joins any number of parts, in batches that fit the registers.
    fn concat(&mut self, parts: &[&Expr], dst: u8, position: u32) -> Res<()> {
        let first = self.top() as u8;
        const BATCH: usize = 64;
        let (head, tail) = if parts.len() > BATCH { parts.split_at(BATCH) } else { (parts, &[][..]) };
        for part in head {
            let register = self.allocate(1)?;
            self.expr_to(part, register)?;
        }
        if !tail.is_empty() {
            let register = self.allocate(1)?;
            let top = self.top();
            match tail {
                [single] => self.expr_to(single, register)?,
                _ => self.concat(tail, register, position)?,
            }
            self.f().top = top;
        }
        self.position = position;
        let n = self.top() as u8 - first;
        self.emit(Op::Concat { a: dst, b: first, n });
        Ok(())
    }

    fn table(&mut self, items: &[TableItem], dst: u8) -> Res<()> {
        let array = items.iter().filter(|i| matches!(i, TableItem::Positional(_))).count();
        let hash = (items.len() - array).min(u16::MAX as usize) as u16;
        self.emit(Op::NewTable { a: dst, hash, array: array as u32 });
        let top = self.top();
        let mut stored = 0;
        for (index, item) in items.iter().enumerate() {
            // A later item wins over an earlier one with the same key, so the positional ones can't wait any longer.
            if !matches!(item, TableItem::Positional(_)) || self.top() - top == LIST_BATCH {
                stored += self.store_list(dst, top, stored);
            }
            match item {
                TableItem::Positional(value) => {
                    if index + 1 == items.len() && value.is_multi() {
                        self.multi(value, MULTI)?;
                        self.emit(Op::SetList { a: dst, b: top as u8, n: MULTI, start: stored + 1 });
                        self.f().top = top;
                        return Ok(());
                    }
                    let register = self.allocate(1)?;
                    self.expr_to(value, register)?;
                }
                TableItem::Named(name, span, value) => {
                    let temps = self.top();
                    let b = self.any(value)?;
                    let k = self.string(name.as_bytes());
                    self.go_to(span.start);
                    self.emit(Op::SetField { a: dst, b, k });
                    self.f().top = temps;
                }
                TableItem::Keyed(key, value) => {
                    let temps = self.top();
                    let position = key.span.start;
                    let (key, value) = (self.operand(key)?, self.operand(value)?);
                    self.go_to(position);
                    let (b, c) = (self.fetch(key), self.fetch(value));
                    self.emit(Op::SetIndex { a: dst, b, c });
                    self.f().top = temps;
                }
            }
        }
        self.store_list(dst, top, stored);
        Ok(())
    }

    /// Stores the values from register `first` on, after the `stored` ones that the list already has.
    fn store_list(&mut self, list: u8, first: usize, stored: u32) -> u32 {
        let waiting = self.top() - first;
        if waiting > 0 {
            self.emit(Op::SetList { a: list, b: first as u8, n: waiting as u8, start: stored + 1 });
            self.f().top = first;
        }
        waiting as u32
    }

    /// Compiles a call. Results go to the top of the stack, and the first one
    /// to `dst` if that is given.
    fn call(&mut self, expr: &Expr, dst: Option<u8>, results: u8) -> Res<()> {
        let ExprKind::Call(call) = &expr.kind else {
            unreachable!("only calls are compiled as calls");
        };
        let top = self.top();
        // A register that was just allocated for the result can hold the
        // function as well.
        let base = match dst {
            Some(dst) if dst as usize + 1 == top => {
                self.f().top = top - 1;
                top - 1
            }
            _ => top,
        };
        let a = self.allocate(1)?;
        let object = match &call.method {
            Some(_) => {
                let object = self.operand(&call.func)?;
                self.f().top = base + 1;
                self.allocate(1)?;
                object
            }
            None => {
                self.expr_to(&call.func, a)?;
                Operand { register: a, cell: None }
            }
        };
        let first_arg = self.top();
        let mut args = self.list(&call.args)?;
        if args != MULTI {
            args += (first_arg - base - 1) as u8;
        }
        let position = match &call.method {
            // The arguments come first, so an object without the method is noticed only after them.
            Some((name, span)) => {
                let k = self.string(name.as_bytes());
                self.go_to(span.start);
                let object = self.fetch(object);
                self.emit(Op::Method { a, b: object, multi: args == MULTI, k });
                span.start
            }
            None => {
                self.line_from = call.func.span.end;
                focus(&call.func).start
            }
        };
        // Room for the results.
        if results != MULTI {
            self.f().top = base;
            self.allocate((results as usize).max(1))?;
        }
        self.position = position;
        self.emit(Op::Call { a, args, results });
        self.f().top = top;
        if let Some(dst) = dst {
            if dst != a {
                self.emit(Op::Move { a: dst, b: a });
            }
        }
        Ok(())
    }

    /// Jumps away if the condition isn't true. A local that it makes keeps its register, so the caller has to
    /// put back `top` after the code that can use it.
    fn condition(&mut self, expr: &Expr) -> Res<Vec<usize>> {
        let ExprKind::Let(id, value) = &expr.kind else { return self.branch(expr, false, None) };
        let a = self.allocate(1)?;
        self.expr_to(value, a)?;
        let jump = self.emit(Op::JumpIfNot { a, to: 0 });
        self.bind(*id, a);
        Ok(vec![jump])
    }

    /// Emits jumps that are taken when the truth of `expr` equals `when`. If they are, the value is in `target`.
    /// The lines of errors depend on the order of the parts here, so it is that of Luau's compiler.
    fn branch(&mut self, expr: &Expr, when: bool, target: Option<u8>) -> Res<Vec<usize>> {
        if let Some(truth) = self.known_truth(expr) {
            if truth != when {
                return Ok(Vec::new());
            }
            if let Some(target) = target {
                self.expr_to(expr, target)?;
            }
            return Ok(vec![self.emit(Op::Jump { to: 0 })]);
        }
        let top = self.top();
        let jumps = match &expr.kind {
            ExprKind::Group(inner) => self.branch(inner, when, target)?,
            ExprKind::Unary(UnOp::Not, inner) if target.is_none() => self.branch(inner, !when, None)?,
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), left, right) => {
                // The value that decides the result without the right side.
                let decisive = *op == BinOp::Or;
                if decisive == when {
                    let mut jumps = self.branch(left, when, target)?;
                    jumps.extend(self.branch(right, when, target)?);
                    jumps
                } else {
                    let skip = self.branch(left, decisive, None)?;
                    let jumps = self.branch(right, when, target)?;
                    self.patch_here(skip);
                    jumps
                }
            }
            ExprKind::Binary(
                op @ (BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge),
                left,
                right,
            ) => {
                if let Some(target) = target {
                    self.emit(Op::LoadBool { a: target, value: when });
                }
                // A known value is a part of the instruction that compares.
                let is_equality = matches!(op, BinOp::Eq | BinOp::Ne);
                let is_right_part = is_equality && self.known_truth(right).is_some();
                let is_left_part = is_equality && !is_right_part && self.known_truth(left).is_some();
                let l = self.compared(left, is_left_part)?;
                let r = self.compared(right, is_right_part)?;
                let (l, r) = (self.fetch(l), self.fetch(r));
                let (cmp, a, b) = match (op, when) {
                    (BinOp::Eq, true) | (BinOp::Ne, false) => (Cmp::Eq, l, r),
                    (BinOp::Eq | BinOp::Ne, _) => (Cmp::Ne, l, r),
                    (BinOp::Lt, true) => (Cmp::Lt, l, r),
                    (BinOp::Lt, false) => (Cmp::Nlt, l, r),
                    (BinOp::Le, true) => (Cmp::Le, l, r),
                    (BinOp::Le, false) => (Cmp::Nle, l, r),
                    (BinOp::Gt, true) => (Cmp::Lt, r, l),
                    (BinOp::Gt, false) => (Cmp::Nlt, r, l),
                    (_, true) => (Cmp::Le, r, l),
                    (_, false) => (Cmp::Nle, r, l),
                };
                self.position = expr.span.start;
                vec![self.emit(Op::Compare { op: cmp, a, b, to: 0 })]
            }
            _ => {
                let a = match target {
                    Some(target) => {
                        self.expr_to(expr, target)?;
                        target
                    }
                    None => self.any(expr)?,
                };
                vec![self.emit(if when { Op::JumpIf { a, to: 0 } } else { Op::JumpIfNot { a, to: 0 } })]
            }
        };
        self.f().top = top;
        Ok(jumps)
    }

    fn compared(&mut self, expr: &Expr, is_part: bool) -> Res<Operand> {
        let line_from = self.line_from;
        let operand = self.operand(expr)?;
        if is_part {
            self.line_from = line_from;
        }
        Ok(operand)
    }

    /// Whether this is a variable of the running function that Luau has in a register.
    fn is_in_register(&self, expr: &Expr) -> bool {
        let ExprKind::Local(id) = expr.ungrouped().kind else { return false };
        self.homes[id].0 == self.functions.len() - 1 && !self.written_in.contains(&id)
    }
}

fn arithmetic_op(op: BinOp) -> Option<Arith> {
    Some(match op {
        BinOp::Add => Arith::Add,
        BinOp::Sub => Arith::Sub,
        BinOp::Mul => Arith::Mul,
        BinOp::Div => Arith::Div,
        BinOp::FloorDiv => Arith::FloorDiv,
        BinOp::Mod => Arith::Mod,
        BinOp::Pow => Arith::Pow,
        _ => return None,
    })
}

struct Target {
    kind: TargetKind,
    position: u32,
    line_from: u32,
}

enum TargetKind {
    Local(LocalId),
    Global(u32),
    Field(Operand, u32),
    Index(Operand, Operand),
}

/// The part of an expression that an error about it should point at.
fn focus(expr: &Expr) -> Span {
    match &expr.kind {
        ExprKind::Field(_, _, span) => *span,
        ExprKind::Index(_, key) => key.span,
        _ => expr.span,
    }
}

/// Whether the expression writes its destination only in its last step, after
/// reading every operand.
/// Whether the truth of this is found by jumps, without a value.
fn is_condition(expr: &Expr) -> bool {
    matches!(
        expr.ungrouped().kind,
        ExprKind::Binary(
            BinOp::And | BinOp::Or | BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge,
            ..
        )
    )
}

fn is_single_step(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Group(inner) => is_single_step(inner),
        ExprKind::Binary(op, ..) => matches!(
            op,
            BinOp::Add
                | BinOp::Sub
                | BinOp::Mul
                | BinOp::Div
                | BinOp::FloorDiv
                | BinOp::Mod
                | BinOp::Pow
                | BinOp::Concat
        ),
        ExprKind::Unary(..) | ExprKind::Field(..) | ExprKind::Index(..) => true,
        ExprKind::Nil
        | ExprKind::Bool(_)
        | ExprKind::Number(_)
        | ExprKind::Str(_)
        | ExprKind::Local(_)
        | ExprKind::Global(_)
        | ExprKind::Vararg => true,
        _ => false,
    }
}
