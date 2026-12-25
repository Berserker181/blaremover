//! Compiles the syntax tree to register bytecode.
//!
//! Locals live in registers. One that a nested function captures and that is
//! also reassigned lives in a shared cell instead; other captures are copied.

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::*;
use crate::code::*;
use crate::diag::{Diagnostic, Severity, Span};
use crate::heap::Heap;
use crate::value::Value;

const MAX_REGISTERS: usize = 250;
/// Values of a table constructor stored per instruction.
const LIST_BATCH: usize = 32;

type Res<T> = Result<T, Box<Diagnostic>>;

pub fn compile(ast: &Ast, source: Rc<Source>, heap: &mut Heap) -> Res<Rc<Proto>> {
    let mut compiler = Compiler {
        locals: &ast.locals,
        homes: vec![(usize::MAX, 0); ast.locals.len()],
        functions: Vec::new(),
        source,
        heap,
        position: 0,
    };
    let (proto, _) = compiler.function(&ast.main)?;
    Ok(Rc::new(proto))
}

#[derive(PartialEq, Eq, Hash)]
enum ConstantKey {
    Number(u64),
    Str(Rc<[u8]>),
}

#[derive(Default)]
struct FunctionState {
    code: Vec<Op>,
    positions: Vec<u32>,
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
    functions: Vec<FunctionState>,
    source: Rc<Source>,
    heap: &'a mut Heap,
    position: u32,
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
        let f = self.f();
        f.code.push(op);
        f.positions.push(position);
        f.live.push(f.top as u8);
        f.code.len() - 1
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
        Err(Box::new(Diagnostic { severity: Severity::Error, rule: "Limit", message, span }))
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
        self.locals[id].captured && self.locals[id].assigned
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
        let outer_position = self.position;
        self.functions.push(FunctionState::default());
        self.position = function.span.start;
        for param in &function.params {
            let register = self.allocate(1)?;
            self.homes[*param] = (self.functions.len() - 1, register);
        }
        for param in &function.params {
            self.bind(*param, self.homes[*param].1);
        }
        self.block(&function.body)?;
        self.position = function.body.end.start;
        self.emit(Op::Return { a: 0, n: 0 });
        self.position = outer_position;
        let state = self.functions.pop().expect("pushed above");
        let proto = Proto {
            name: function.name.clone(),
            code: state.code,
            positions: state.positions,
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
            self.position = stat.span.start;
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
                let target = self.target(target, false)?;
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
                self.position = body.end.start;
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
                self.position = cond.span.start;
                let exits = self.branch(cond, true)?;
                self.f().top = top;
                self.end_loop(start, test, exits);
            }
            StatKind::If { arms, otherwise } => {
                let mut ends = Vec::new();
                for (index, (cond, body)) in arms.iter().enumerate() {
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
                self.position = stat.span.start;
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
            StatKind::Type | StatKind::Error => {}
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
                self.multi(value, wanted as u8)?;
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
            if count != MULTI {
                let top = self.top();
                self.allocate(count as usize)?;
                self.f().top = top;
            }
            self.position = expr.span.start;
            self.emit(Op::Vararg { a, n: count });
            return Ok(());
        }
        self.call(expr, None, count)
    }

    // ----------------------------------------------------------- assignments

    fn assign(&mut self, targets: &[Expr], values: &[Expr]) -> Res<()> {
        let top = self.top();
        if let ([target], [value]) = (targets, values) {
            if let ExprKind::Local(id) = target.kind {
                if let Place::Register(register) = self.place(id)? {
                    // Written directly only if the old value is not needed
                    // after the first instruction that writes the register.
                    if is_single_step(value) {
                        self.expr_to(value, register)?;
                    } else {
                        let temp = self.allocate(1)?;
                        self.expr_to(value, temp)?;
                        self.emit(Op::Move { a: register, b: temp });
                    }
                    self.f().top = top;
                    return Ok(());
                }
            }
            let target = self.target(target, false)?;
            let from = self.any(value)?;
            self.store(&target, from)?;
            self.f().top = top;
            return Ok(());
        }
        let places = targets.iter().map(|t| self.target(t, true)).collect::<Res<Vec<_>>>()?;
        let first = self.values_to(values, targets.len())?;
        for (offset, place) in places.iter().enumerate().rev() {
            self.store(place, first + offset as u8)?;
        }
        self.f().top = top;
        Ok(())
    }

    /// Evaluates the parts of an assignment target. `copy` protects them from
    /// being changed by the same statement, as in `t, t.x = a, b`.
    fn target(&mut self, expr: &Expr, copy: bool) -> Res<Target> {
        let part = |c: &mut Self, e: &Expr| {
            if copy {
                let register = c.allocate(1)?;
                c.expr_to(e, register)?;
                Ok(register)
            } else {
                c.any(e)
            }
        };
        let kind = match &expr.kind {
            ExprKind::Local(id) => TargetKind::Local(*id),
            ExprKind::Global(name) => TargetKind::Global(self.string(name.as_bytes())),
            ExprKind::Field(object, name, _) => {
                let object = part(self, object)?;
                TargetKind::Field(object, self.string(name.as_bytes()))
            }
            ExprKind::Index(object, key) => {
                let object = part(self, object)?;
                TargetKind::Index(object, part(self, key)?)
            }
            _ => return self.error(expr.span, "Assigned expression must be a variable or a field".into()),
        };
        Ok(Target { kind, position: focus(expr).start })
    }

    fn store(&mut self, target: &Target, from: u8) -> Res<()> {
        let outer = std::mem::replace(&mut self.position, target.position);
        match target.kind {
            TargetKind::Local(id) => self.store_local(id, from)?,
            TargetKind::Global(k) => {
                self.emit(Op::SetGlobal { a: from, k });
            }
            TargetKind::Field(a, k) => {
                self.emit(Op::SetField { a, b: from, k });
            }
            TargetKind::Index(a, b) => {
                self.emit(Op::SetIndex { a, b, c: from });
            }
        }
        self.position = outer;
        Ok(())
    }

    fn compound(&mut self, target: &Expr, op: BinOp, value: &Expr) -> Res<()> {
        let top = self.top();
        let place = self.target(target, false)?;
        self.position = place.position;
        let old = match place.kind {
            TargetKind::Local(_) if op != BinOp::Concat => self.any(target)?,
            TargetKind::Local(_) => {
                let a = self.allocate(1)?;
                self.expr_to(target, a)?;
                a
            }
            TargetKind::Global(k) => {
                let a = self.allocate(1)?;
                self.emit(Op::GetGlobal { a, k });
                a
            }
            TargetKind::Field(b, k) => {
                let a = self.allocate(1)?;
                self.emit(Op::GetField { a, b, k });
                a
            }
            TargetKind::Index(b, c) => {
                let a = self.allocate(1)?;
                self.emit(Op::GetIndex { a, b, c });
                a
            }
        };
        if op == BinOp::Concat {
            // `old` is in the newest register, so the value goes right after.
            let right = self.allocate(1)?;
            self.expr_to(value, right)?;
            self.position = place.position;
            self.emit(Op::Concat { a: old, b: old, n: 2 });
            self.store(&place, old)?;
        } else {
            let direct = match place.kind {
                TargetKind::Local(id) => match self.place(id)? {
                    Place::Register(register) => Some(register),
                    _ => None,
                },
                _ => None,
            };
            let a = match direct {
                Some(register) => register,
                None => self.allocate(1)?,
            };
            self.arith(op, a, old, value, target.span.start)?;
            if direct.is_none() {
                self.store(&place, a)?;
            }
        }
        self.f().top = top;
        Ok(())
    }

    // ----------------------------------------------------------- expressions

    /// Evaluates to some register: a local's own, or a new temporary.
    fn any(&mut self, expr: &Expr) -> Res<u8> {
        if let ExprKind::Local(id) = expr.kind {
            if let Place::Register(register) = self.place(id)? {
                return Ok(register);
            }
        }
        let register = self.allocate(1)?;
        self.expr_to(expr, register)?;
        Ok(register)
    }

    fn arith(&mut self, op: BinOp, a: u8, b: u8, right: &Expr, position: u32) -> Res<()> {
        let op = match op {
            BinOp::Add => Arith::Add,
            BinOp::Sub => Arith::Sub,
            BinOp::Mul => Arith::Mul,
            BinOp::Div => Arith::Div,
            BinOp::FloorDiv => Arith::FloorDiv,
            BinOp::Mod => Arith::Mod,
            BinOp::Pow => Arith::Pow,
            _ => unreachable!("{op:?} is not arithmetic"),
        };
        let compiled = match right.kind {
            ExprKind::Number(n) => {
                let k = self.constant(ConstantKey::Number(n.to_bits()));
                Op::ArithK { op, a, b, k }
            }
            _ => Op::Arith { op, a, b, c: self.any(right)? },
        };
        self.position = position;
        self.emit(compiled);
        Ok(())
    }

    /// Evaluates into `dst`, whose old value must no longer be needed unless
    /// `is_single_step` holds for the expression.
    fn expr_to(&mut self, expr: &Expr, dst: u8) -> Res<()> {
        self.position = expr.span.start;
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
                self.position = span.start;
                self.emit(Op::GetField { a: dst, b, k });
            }
            ExprKind::Index(object, key) => {
                let b = self.any(object)?;
                let op = if let ExprKind::Str(s) = &key.kind {
                    Op::GetField { a: dst, b, k: self.constant(ConstantKey::Str(s.clone())) }
                } else {
                    Op::GetIndex { a: dst, b, c: self.any(key)? }
                };
                self.position = key.span.start;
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
                    self.expr_to(left, dst)?;
                    let jump = self.emit(if *op == BinOp::And {
                        Op::JumpIfNot { a: dst, to: 0 }
                    } else {
                        Op::JumpIf { a: dst, to: 0 }
                    });
                    self.expr_to(right, dst)?;
                    self.patch_here(vec![jump]);
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    let yes = self.branch(expr, true)?;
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
                    let b = self.any(left)?;
                    self.arith(*op, dst, b, right, expr.span.start)?;
                }
            },
            ExprKind::IfElse(parts) => {
                let [cond, yes, no] = &**parts;
                let skip = self.condition(cond)?;
                self.expr_to(yes, dst)?;
                let end = self.emit(Op::Jump { to: 0 });
                self.patch_here(skip);
                self.expr_to(no, dst)?;
                self.patch_here(vec![end]);
            }
            ExprKind::Interp(strings, values) => {
                let first = self.top() as u8;
                for (index, text) in strings.iter().enumerate() {
                    if !text.is_empty() || index == 0 {
                        let a = self.allocate(1)?;
                        let k = self.constant(ConstantKey::Str(text.clone()));
                        self.emit(Op::LoadK { a, k });
                    }
                    if let Some(value) = values.get(index) {
                        let a = self.allocate(1)?;
                        self.expr_to(value, a)?;
                        self.position = value.span.start;
                        self.emit(Op::ToString { a });
                    }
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
                    let waiting = self.top() - top;
                    if waiting == LIST_BATCH {
                        self.emit(Op::SetList { a: dst, b: top as u8, n: waiting as u8, start: stored + 1 });
                        stored += waiting as u32;
                        self.f().top = top;
                    }
                }
                TableItem::Named(name, span, value) => {
                    let temps = self.top();
                    let b = self.any(value)?;
                    let k = self.string(name.as_bytes());
                    self.position = span.start;
                    self.emit(Op::SetField { a: dst, b, k });
                    self.f().top = temps;
                }
                TableItem::Keyed(key, value) => {
                    let temps = self.top();
                    let b = self.any(key)?;
                    let c = self.any(value)?;
                    self.position = key.span.start;
                    self.emit(Op::SetIndex { a: dst, b, c });
                    self.f().top = temps;
                }
            }
        }
        let waiting = self.top() - top;
        if waiting > 0 {
            self.emit(Op::SetList { a: dst, b: top as u8, n: waiting as u8, start: stored + 1 });
        }
        self.f().top = top;
        Ok(())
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
        let position = match &call.method {
            Some((name, span)) => {
                let object = self.any(&call.func)?;
                let k = self.string(name.as_bytes());
                self.f().top = base + 1;
                self.allocate(1)?;
                self.position = span.start;
                self.emit(Op::Method { a, b: object, k });
                span.start
            }
            None => {
                self.expr_to(&call.func, a)?;
                focus(&call.func).start
            }
        };
        let first_arg = self.top();
        let mut args = self.list(&call.args)?;
        if args != MULTI {
            args += (first_arg - base - 1) as u8;
        }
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
        let ExprKind::Let(id, value) = &expr.kind else { return self.branch(expr, false) };
        let a = self.allocate(1)?;
        self.expr_to(value, a)?;
        let jump = self.emit(Op::JumpIfNot { a, to: 0 });
        self.bind(*id, a);
        Ok(vec![jump])
    }

    /// Emits jumps that are taken when the truth of `expr` equals `when`.
    fn branch(&mut self, expr: &Expr, when: bool) -> Res<Vec<usize>> {
        let top = self.top();
        let jumps = match &expr.kind {
            ExprKind::Group(inner) => self.branch(inner, when)?,
            ExprKind::Unary(UnOp::Not, inner) => self.branch(inner, !when)?,
            ExprKind::Bool(_) | ExprKind::Nil | ExprKind::Number(_) | ExprKind::Str(_) => {
                let truth = !matches!(expr.kind, ExprKind::Nil | ExprKind::Bool(false));
                if truth == when {
                    vec![self.emit(Op::Jump { to: 0 })]
                } else {
                    Vec::new()
                }
            }
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), left, right) => {
                // The value that decides the result without the right side.
                let decisive = *op == BinOp::Or;
                if decisive == when {
                    let mut jumps = self.branch(left, when)?;
                    jumps.extend(self.branch(right, when)?);
                    jumps
                } else {
                    let skip = self.branch(left, decisive)?;
                    let jumps = self.branch(right, when)?;
                    self.patch_here(skip);
                    jumps
                }
            }
            ExprKind::Binary(
                op @ (BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge),
                left,
                right,
            ) => {
                let l = self.any(left)?;
                let r = self.any(right)?;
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
                let a = self.any(expr)?;
                vec![self.emit(if when { Op::JumpIf { a, to: 0 } } else { Op::JumpIfNot { a, to: 0 } })]
            }
        };
        self.f().top = top;
        Ok(jumps)
    }
}

struct Target {
    kind: TargetKind,
    position: u32,
}

enum TargetKind {
    Local(LocalId),
    Global(u32),
    Field(u8, u32),
    Index(u8, u8),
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
