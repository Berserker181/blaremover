//! Bytecode: what the compiler produces and the VM runs.

use std::rc::Rc;

use crate::diag::LineMap;
use crate::value::{Epoch, Value};

/// Stands for "all values up to the top" in argument and result counts.
pub const MULTI: u8 = 255;

/// The operands `a`, `b`, `c` are registers and `k` is a constant.
#[derive(Clone, Copy, Debug)]
pub enum Op {
    LoadNil {
        a: u8,
        n: u8,
    },
    LoadBool {
        a: u8,
        value: bool,
    },
    LoadK {
        a: u8,
        k: u32,
    },
    Move {
        a: u8,
        b: u8,
    },
    /// Moves the value in `a` into a new shared cell.
    NewCell {
        a: u8,
    },
    GetCell {
        a: u8,
        b: u8,
    },
    SetCell {
        a: u8,
        b: u8,
    },
    GetUpvalue {
        a: u8,
        index: u8,
    },
    GetUpvalueCell {
        a: u8,
        index: u8,
    },
    SetUpvalueCell {
        index: u8,
        b: u8,
    },
    GetGlobal {
        a: u8,
        k: u32,
    },
    SetGlobal {
        a: u8,
        k: u32,
    },
    GetField {
        a: u8,
        b: u8,
        k: u32,
    },
    SetField {
        a: u8,
        b: u8,
        k: u32,
    },
    GetIndex {
        a: u8,
        b: u8,
        c: u8,
    },
    /// `a[b] = c`
    SetIndex {
        a: u8,
        b: u8,
        c: u8,
    },
    /// Prepares `b:k()`, whose arguments are already in place: the function
    /// goes to `a` and the object after it. With `multi`, the arguments end
    /// where the last multi-value instruction left them.
    Method {
        a: u8,
        b: u8,
        multi: bool,
        k: u32,
    },
    Arith {
        op: Arith,
        a: u8,
        b: u8,
        c: u8,
    },
    ArithK {
        op: Arith,
        a: u8,
        b: u8,
        k: u32,
    },
    Concat {
        a: u8,
        b: u8,
        n: u8,
    },
    ToString {
        a: u8,
    },
    Not {
        a: u8,
        b: u8,
    },
    Neg {
        a: u8,
        b: u8,
    },
    Len {
        a: u8,
        b: u8,
    },
    Jump {
        to: u32,
    },
    /// A jump backwards, where long-running code is checked on.
    Loop {
        to: u32,
    },
    JumpIf {
        a: u8,
        to: u32,
    },
    JumpIfNot {
        a: u8,
        to: u32,
    },
    Compare {
        op: Cmp,
        a: u8,
        b: u8,
        to: u32,
    },
    Call {
        a: u8,
        args: u8,
        results: u8,
    },
    Return {
        a: u8,
        n: u8,
    },
    Closure {
        a: u8,
        proto: u32,
    },
    Vararg {
        a: u8,
        n: u8,
    },
    NewTable {
        a: u8,
        hash: u16,
        array: u32,
    },
    /// Stores `n` values from `b` on as `a[start]`, `a[start + 1]`, ...
    SetList {
        a: u8,
        b: u8,
        n: u8,
        start: u32,
    },
    ForPrep {
        a: u8,
        to: u32,
    },
    ForLoop {
        a: u8,
        to: u32,
    },
    IterPrep {
        a: u8,
    },
    /// Fetches the next values. Tables are walked directly.
    IterNext {
        a: u8,
        n: u8,
        to: u32,
    },
    /// Continues at `to` if an iterator function returned something.
    IterTest {
        a: u8,
        to: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arith {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Mod,
    Pow,
}

/// `Nlt` and `Nle` are "not less"; with NaN that differs from "greater".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Nlt,
    Nle,
}

/// Where a new closure finds the value of an upvalue.
#[derive(Clone, Copy, Debug)]
pub enum Capture {
    Register(u8),
    Upvalue(u8),
    /// The new closure itself: a local function that calls itself.
    This,
}

pub struct Source {
    /// As shown in messages.
    pub name: String,
    pub lines: LineMap,
}

pub struct Proto {
    pub name: Option<Rc<str>>,
    pub code: Vec<Op>,
    /// Source offset of each instruction.
    pub positions: Vec<u32>,
    /// The line that error messages name for each instruction. Not always the one of its position.
    pub lines: Vec<u32>,
    /// How many registers each instruction and the ones after it may still
    /// read. The rest hold leftovers, which must not keep objects alive.
    pub live: Vec<u8>,
    pub constants: Vec<Value>,
    pub protos: Vec<Rc<Proto>>,
    pub captures: Vec<Capture>,
    pub params: u8,
    pub is_vararg: bool,
    pub registers: u8,
    pub defined_at: u32,
    pub source: Rc<Source>,
    pub(crate) visited: Epoch,
}

impl Proto {
    pub fn line_at(&self, pc: usize) -> u32 {
        self.lines.get(pc).copied().unwrap_or(1)
    }

    pub fn line_defined(&self) -> u32 {
        self.source.lines.line(self.defined_at)
    }

    /// Adds the constants of this function and those inside it, once per epoch.
    pub(crate) fn constants_since(&self, epoch: u32, out: &mut Vec<Value>) {
        if self.visited.0.replace(epoch) != epoch {
            out.extend_from_slice(&self.constants);
            for proto in &self.protos {
                proto.constants_since(epoch, out);
            }
        }
    }
}
