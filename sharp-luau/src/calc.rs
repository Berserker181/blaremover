//! The only door to calculating with values that are known before anything runs.
//!
//! There are no formulas here. A constant that is worked out is worked out by the interpreter's own code, so it can't
//! differ from what a run gives. Tests put something else behind the door to show that nobody goes around it.

use crate::ast::BinOp;
use crate::code::Arith;

#[derive(Clone, Copy, Debug)]
pub struct Calc {
    arithmetic: fn(Arith, f64, f64) -> f64,
    text: fn(f64) -> String,
    is_wrong: bool,
}

impl Default for Calc {
    fn default() -> Self {
        Self { arithmetic: crate::vm::arithmetic, text: crate::number::format, is_wrong: false }
    }
}

impl Calc {
    /// Says 42 to everything. Only for tests.
    pub fn wrong() -> Self {
        Self { arithmetic: |_, _, _| 42.0, text: |_| "42".into(), is_wrong: true }
    }

    pub(crate) fn is_wrong(&self) -> bool {
        self.is_wrong
    }

    /// What `a op b` is for two numbers, unless the operator doesn't calculate.
    pub fn number(&self, op: BinOp, a: f64, b: f64) -> Option<f64> {
        let op = match op {
            BinOp::Add => Arith::Add,
            BinOp::Sub => Arith::Sub,
            BinOp::Mul => Arith::Mul,
            BinOp::Div => Arith::Div,
            BinOp::FloorDiv => Arith::FloorDiv,
            BinOp::Mod => Arith::Mod,
            // The interpreter has two ways for it, and which one it takes depends on how the code is compiled.
            _ => return None,
        };
        Some((self.arithmetic)(op, a, b))
    }

    /// The text of a number, as `..` and `tostring` give it.
    pub fn text(&self, number: f64) -> String {
        (self.text)(number)
    }
}
