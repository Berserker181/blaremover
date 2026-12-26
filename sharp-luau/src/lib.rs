//! A Luau interpreter and error finder without unsafe code.
//!
//! ```
//! use sharp_luau::{lint, value::Value, vm::{Limits, Vm}};
//!
//! let source = b"local price = ... return price * 2";
//! assert!(lint::check(source).is_empty());
//!
//! let limits = Limits { steps: 1_000_000, memory: 64 << 20, ..Limits::default() };
//! let mut vm = Vm::with_limits(limits);
//! let function = vm.load(source, "price").expect("no syntax errors");
//! let results = vm.call(function, &[Value::Number(21.0)]).expect("no error");
//! assert!(matches!(results[..], [Value::Number(n)] if n == 42.0));
//! ```

mod acts;
pub mod ast;
pub mod because;
pub mod budget;
pub mod calc;
mod code;
mod compile;
pub mod diag;
pub mod effects;
pub mod flow;
pub mod game;
pub mod gives;
pub mod heap;
pub mod json;
pub mod lexer;
pub mod lint;
pub mod lookups;
pub mod loops;
pub mod notes;
mod number;
pub mod parser;
pub mod paths;
pub mod picture;
pub mod possible;
pub mod proofs;
pub mod remotes;
pub mod room;
pub mod server;
pub mod stdlib;
pub mod studio;
pub mod table;
pub mod told;
pub mod types;
#[cfg(feature = "ulua")]
pub mod ulua;
pub mod value;
pub mod vm;
pub mod ways;
