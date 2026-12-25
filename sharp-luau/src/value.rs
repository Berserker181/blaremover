//! Values and the heap objects they refer to.
//!
//! Objects are named by index, never by pointer. A stale index can at worst
//! name the wrong object or panic; it can never touch freed memory.

use std::cell::Cell;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::rc::Rc;

use crate::code::Proto;
use crate::table::Table;
use crate::vm::{Args, Exec, Res, Vm};

/// The index of an object in its arena.
pub struct Id<T> {
    pub(crate) index: u32,
    kind: PhantomData<fn() -> T>,
}

impl<T> Id<T> {
    pub(crate) fn new(index: u32) -> Self {
        Self { index, kind: PhantomData }
    }
}

impl<T> Clone for Id<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Id<T> {}
impl<T> PartialEq for Id<T> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index
    }
}
impl<T> Eq for Id<T> {}
impl<T> Hash for Id<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.index.hash(state);
    }
}
impl<T> fmt::Debug for Id<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.index)
    }
}

pub type StrId = Id<LuaStr>;
pub type TableId = Id<Table>;
pub type FunctionId = Id<Function>;
pub type ThreadId = Id<Thread>;
pub type BufferId = Id<Buffer>;
pub type UserdataId = Id<Userdata>;
pub(crate) type CellId = Id<Shared>;

#[derive(Clone, Copy, Debug)]
pub enum Value {
    Nil,
    Bool(bool),
    Number(f64),
    Vector([f32; 3]),
    Str(StrId),
    Table(TableId),
    Function(FunctionId),
    Thread(ThreadId),
    Buffer(BufferId),
    Userdata(UserdataId),
    /// A variable shared between closures. Never visible to scripts.
    #[doc(hidden)]
    Cell(CellIdPublic),
    /// The key of a table entry whose key was collected. Never visible.
    #[doc(hidden)]
    Dead,
}

/// Wraps the internal cell index so that it can appear in [`Value`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellIdPublic(pub(crate) CellId);

impl Value {
    pub fn is_nil(self) -> bool {
        matches!(self, Value::Nil)
    }

    /// Everything except `nil` and `false` counts as true.
    pub fn is_truthy(self) -> bool {
        !matches!(self, Value::Nil | Value::Bool(false))
    }

    pub fn type_name(self) -> &'static str {
        match self {
            Value::Nil => "nil",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::Vector(_) => "vector",
            Value::Str(_) => "string",
            Value::Table(_) => "table",
            Value::Function(_) => "function",
            Value::Thread(_) => "thread",
            Value::Buffer(_) => "buffer",
            Value::Userdata(_) => "userdata",
            Value::Cell(_) | Value::Dead => "internal",
        }
    }
}

/// Equality without metamethods. Strings are interned, so ids suffice.
impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Value::Nil, Value::Nil) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Number(a), Value::Number(b)) => a == b,
            (Value::Vector(a), Value::Vector(b)) => a == b,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Table(a), Value::Table(b)) => a == b,
            (Value::Function(a), Value::Function(b)) => a == b,
            (Value::Thread(a), Value::Thread(b)) => a == b,
            (Value::Buffer(a), Value::Buffer(b)) => a == b,
            (Value::Userdata(a), Value::Userdata(b)) => a == b,
            _ => false,
        }
    }
}

pub struct LuaStr {
    pub bytes: Box<[u8]>,
    pub(crate) hash: u32,
}

/// A variable that several closures share.
pub struct Shared(pub(crate) Value);

pub struct Buffer(pub Vec<u8>);

/// What `newproxy` creates: an object with only a metatable.
pub struct Userdata {
    pub meta: Option<TableId>,
}

pub type NativeFn = fn(&mut Vm, Args) -> Res<()>;

/// How the VM runs a built-in function.
#[derive(Clone, Copy)]
pub enum Native {
    /// An ordinary function.
    Plain(NativeFn),
    // These change the flow of control, so the VM handles them itself. That
    // is what lets a coroutine yield from inside `pcall`.
    Pcall,
    Xpcall,
    Yield,
}

pub enum Function {
    Lua { proto: Rc<Proto>, upvalues: Box<[Value]>, env: TableId },
    Native { native: Native, name: &'static str, upvalues: Box<[Value]> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Suspended,
    Running,
    /// Has resumed another coroutine and is waiting for it.
    Normal,
    Dead,
}

pub struct Thread {
    pub(crate) status: Status,
    pub(crate) exec: Exec,
    /// The error that ended it.
    pub(crate) error: Option<Value>,
    /// Callbacks from `coroutine.finally`.
    pub(crate) finalizers: Vec<Value>,
}

/// Marks prototypes already visited in a collection.
#[derive(Default)]
pub struct Epoch(pub(crate) Cell<u32>);
