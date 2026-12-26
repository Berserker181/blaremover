//! The built-in functions.

mod base;
mod bit32;
mod buffer;
mod coroutine;
mod debug;
pub(crate) mod format;
mod math;
mod os;
mod pack;
pub(crate) mod pattern;
mod string;
mod table;
mod utf8;
mod vector;

pub use base::enable_require;

use crate::table::Table;
use crate::value::*;
use crate::vm::{Args, LuaError, Res, Vm};

pub(crate) fn install(vm: &mut Vm) {
    base::install(vm);
    bit32::install(vm);
    math::install(vm);
    string::install(vm);
    table::install(vm);
    utf8::install(vm);
    if vm.is_closed() {
        return;
    }
    buffer::install(vm);
    coroutine::install(vm);
    debug::install(vm);
    os::install(vm);
    vector::install(vm);
}

/// Creates a read-only library table and makes it a global.
fn library(vm: &mut Vm, name: &str, functions: &[(&'static str, NativeFn)]) -> TableId {
    let table = vm.heap.table(Table::with_capacity(0, functions.len()));
    let is_closed = vm.is_closed();
    let is_allowed = |function: &str| !is_closed || crate::room::is_allowed(&format!("{name}.{function}"));
    for (name, function) in functions.iter().filter(|(function, _)| is_allowed(function)) {
        set_native(vm, table, name, Native::Plain(*function));
    }
    set(vm, vm.globals, name, Value::Table(table));
    vm.heap.tables.get_mut(table).readonly = true;
    table
}

fn set(vm: &mut Vm, table: TableId, name: &str, value: Value) {
    let key = Value::Str(vm.heap.string(name.as_bytes()));
    vm.raw_set(table, key, value);
}

fn set_native(vm: &mut Vm, table: TableId, name: &'static str, native: Native) -> FunctionId {
    let id = vm.heap.function(Function::Native { native, name, upvalues: Box::default() });
    set(vm, table, name, Value::Function(id));
    id
}

/// Reading arguments. Positions count from 0 here and from 1 in messages.
impl Vm {
    /// " to 'name'", or nothing for a function that has no name in Luau, such as the iterator of `ipairs`.
    fn to_function(&self) -> String {
        match self.callee().map(|id| self.heap.functions.get(id)) {
            Some(Function::Native { name, .. }) if !name.is_empty() => format!(" to '{name}'"),
            _ => String::new(),
        }
    }

    pub(crate) fn arg_error(&mut self, index: usize, message: &str) -> Box<LuaError> {
        let to = self.to_function();
        self.error(format!("invalid argument #{}{to} ({message})", index + 1))
    }

    pub(crate) fn type_error(&mut self, args: Args, index: usize, expected: &str) -> Box<LuaError> {
        if index >= args.count {
            let to = self.to_function();
            return self.error(format!("missing argument #{}{to} ({expected} expected)", index + 1));
        }
        let got = self.describe_type(self.arg(args, index));
        self.arg_error(index, &format!("{expected} expected, got {got}"))
    }

    fn check_any(&mut self, args: Args, index: usize) -> Res<Value> {
        if index >= args.count {
            let message = format!("missing argument #{}", index + 1);
            return Err(self.error(message));
        }
        Ok(self.arg(args, index))
    }

    fn check_number(&mut self, args: Args, index: usize) -> Res<f64> {
        if let Value::Number(n) = self.arg(args, index) {
            return Ok(n);
        }
        match self.to_number(self.arg(args, index)) {
            Some(n) => Ok(n),
            None => Err(self.type_error(args, index, "number")),
        }
    }

    fn check_int(&mut self, args: Args, index: usize) -> Res<i32> {
        let number = self.check_number(args, index)?;
        self.look_at_whole(number);
        Ok(number as i32)
    }

    fn check_u32(&mut self, args: Args, index: usize) -> Res<u32> {
        let number = self.check_number(args, index)?;
        self.look_at_whole(number);
        Ok(number as i64 as u32)
    }

    /// What becomes of a number that has no room in 32 bits depends on the computer.
    fn look_at_whole(&self, number: f64) {
        if !(-2_147_483_648.0..=4_294_967_295.0).contains(&number) {
            self.doubt(crate::vm::Doubt::Unsure);
        }
    }

    fn check_table(&mut self, args: Args, index: usize) -> Res<TableId> {
        match self.arg(args, index) {
            Value::Table(id) => Ok(id),
            _ => Err(self.type_error(args, index, "table")),
        }
    }

    fn check_function(&mut self, args: Args, index: usize) -> Res<Value> {
        match self.arg(args, index) {
            value @ Value::Function(_) => Ok(value),
            _ => Err(self.type_error(args, index, "function")),
        }
    }

    fn check_str(&mut self, args: Args, index: usize) -> Res<StrId> {
        match self.arg(args, index) {
            Value::Str(id) => Ok(id),
            Value::Number(n) => Ok(self.heap.string(crate::number::format(n).as_bytes())),
            _ => Err(self.type_error(args, index, "string")),
        }
    }

    fn opt_number(&mut self, args: Args, index: usize, default: f64) -> Res<f64> {
        if self.arg(args, index).is_nil() {
            Ok(default)
        } else {
            self.check_number(args, index)
        }
    }

    fn opt_int(&mut self, args: Args, index: usize, default: i32) -> Res<i32> {
        if self.arg(args, index).is_nil() {
            Ok(default)
        } else {
            self.check_int(args, index)
        }
    }

    fn opt_str(&mut self, args: Args, index: usize) -> Res<Option<StrId>> {
        if self.arg(args, index).is_nil() {
            Ok(None)
        } else {
            self.check_str(args, index).map(Some)
        }
    }

    fn ret_number(&mut self, n: impl Into<f64>) {
        self.ret(Value::Number(n.into()));
    }
}
