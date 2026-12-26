//! The virtual machine: calls, errors, coroutines and the execution loop.

use std::cell::Cell;
use std::io::Write;
use std::rc::Rc;

use crate::code::*;
use crate::compile::compile;
use crate::diag::{Diagnostic, LineMap, Severity};
use crate::heap::Heap;
use crate::number;
use crate::parser::parse;
use crate::table::Table;
use crate::value::*;

const MAX_FRAMES: usize = 19_999;
/// The same for small pieces of code.
const CLOSED_FRAMES: usize = 200;
const MAX_STACK: usize = 1_000_000;

/// The most values that a built-in function may return.
const MAX_RESULTS: usize = 8000;

const OUT_OF_MEMORY: &[u8] = b"not enough memory";
/// Nested calls from built-in functions back into scripts, which use the
/// native stack.
const MAX_NATIVE_DEPTH: u32 = 200;
/// Marks a frame whose caller takes any number of results.
const ANY: i32 = -1;

pub type Res<T> = Result<T, Box<LuaError>>;

#[derive(Debug, Clone)]
pub struct LuaError {
    pub value: Value,
    /// Set for errors that scripts cannot catch, such as reaching a limit.
    pub fatal: bool,
    /// Whether an `xpcall` handler has already seen the error.
    handled: bool,
    /// The call stack when the error was raised, if nothing caught it.
    pub traceback: Vec<TraceEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceEntry {
    pub source: String,
    pub line: u32,
    /// Where the part that failed starts, on its own line. In an expression over several lines, that can be another one.
    pub column: u32,
    pub function: Option<String>,
}

/// Limits for scripts that are not trusted to finish.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Loop iterations and calls before the script is stopped. Work on much
    /// memory counts as well, so this bounds the time, if only roughly.
    pub steps: u64,
    /// Bytes that values may use.
    pub memory: usize,
    /// Collects garbage at every opportunity, to find mistakes in this
    /// interpreter. Very slow.
    pub stress: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self { steps: u64::MAX, memory: 1 << 30, stress: false }
    }
}

/// Why the answer of a closed interpreter can't be used, although nothing is wrong with the code that it ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// It ran out of steps, or calls went too deep.
    Steps,
    Memory,
    /// It did something whose result isn't known to be the same in every Luau.
    Unsure,
}

/// The arguments of a built-in function: a range of the stack.
#[derive(Clone, Copy)]
pub struct Args {
    base: usize,
    pub count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameKind {
    Lua,
    Native,
    /// `pcall`. Its error is delivered here.
    Pcall,
    /// `xpcall`. The handler is stored in the frame's `dest` register.
    Xpcall,
    /// `coroutine.resume` or `coroutine.close`, while it runs the callbacks of [`Finalization`]. An error of one is
    /// delivered here. Its registers: whether the coroutine succeeded, the word for how it ended, the number of callbacks
    /// that are left, the number of results, the results, and the callbacks.
    Finalize,
}

/// A coroutine has ended that has callbacks of `coroutine.finally`, which run before `coroutine.resume` or
/// `coroutine.close` gives back its results. They run in the coroutine that called it, and can yield.
pub(crate) struct Finalization {
    pub succeeded: bool,
    pub ending: &'static str,
    pub results: Vec<Value>,
    pub callbacks: Vec<Value>,
}

#[derive(Clone)]
struct Frame {
    kind: FrameKind,
    /// The function that is running.
    function: Value,
    proto: Option<Rc<Proto>>,
    /// Where the caller expects the results.
    dest: usize,
    /// How many results the caller expects, or `ANY`.
    results: i32,
    base: usize,
    /// One past the last register in use.
    top: usize,
    pc: usize,
    varargs: usize,
    /// Returning from this frame leaves the execution loop.
    boundary: bool,
}

/// The execution state of one coroutine.
#[derive(Default)]
pub(crate) struct Exec {
    stack: Vec<Value>,
    frames: Vec<Frame>,
    /// End of the values that the last multi-value instruction produced.
    top: usize,
    /// While above zero, a yield would have to cross a built-in function.
    unyieldable: u32,
}

/// The longest message that Luau gives an error of its own.
const LONGEST_MESSAGE: usize = 511;

/// The part of a text that Luau's messages show: they end at a zero byte.
pub(crate) fn c_text(bytes: &[u8]) -> &[u8] {
    bytes.split(|&b| b == 0).next().unwrap_or_default()
}

impl Exec {
    fn live_top(&self) -> usize {
        self.frames.last().map_or(self.top, |f| f.top)
    }

    pub(crate) fn live_values(&self) -> &[Value] {
        let end = self.live_top().min(self.stack.len());
        &self.stack[..end]
    }

    /// Clears registers that are out of use. They may hold objects that are
    /// about to be collected, and must not be seen again later.
    pub(crate) fn clear_dead(&mut self) {
        let live = self.live_values().len();
        // A caller can have more registers than its callee reaches.
        let needed = self.frames.iter().map(|f| f.top).fold(live, usize::max);
        self.stack.truncate((needed * 2).max(64));
        self.stack[live..].fill(Value::Nil);
        for (index, frame) in self.frames.iter().enumerate() {
            let Some(proto) = &frame.proto else { continue };
            let used = match frame.pc.checked_sub(1) {
                Some(pc) => proto.live[pc],
                None => proto.params,
            };
            let start = frame.base + used as usize;
            let end = self.frames.get(index + 1).map_or(live, |next| next.dest);
            if start < end {
                self.stack[start..end].fill(Value::Nil);
            }
        }
    }

    /// Everything the collector must keep for this coroutine.
    pub(crate) fn roots(&self) -> impl Iterator<Item = Value> + '_ {
        self.live_values().iter().copied().chain(self.frames.iter().map(|f| f.function))
    }

    pub(crate) fn size(&self) -> usize {
        self.stack.capacity() * 16 + self.frames.capacity() * 120
    }
}

enum Outcome {
    /// A script function was entered; the loop has to load its frame.
    Enter,
    /// The call is complete and its results are in place.
    Done,
    /// The call is complete and it was the one that entered the loop.
    Boundary,
    Yield,
    /// The top frame is one of [`FrameKind::Finalize`] and goes on with [`Vm::next_callback`].
    Finalize,
}

enum Exit {
    Return,
    Yield,
}

/// Strings the VM looks up often.
pub(crate) struct Names {
    pub index: StrId,
    pub newindex: StrId,
    pub call: StrId,
    pub concat: StrId,
    pub len: StrId,
    pub eq: StrId,
    pub lt: StrId,
    pub le: StrId,
    pub unm: StrId,
    pub iter: StrId,
    pub tostring: StrId,
    pub metatable: StrId,
    arith: [StrId; 7],
}

pub struct Vm {
    pub heap: Heap,
    pub(crate) x: Exec,
    /// The running coroutine, or `None` for the main script.
    pub(crate) current: Option<ThreadId>,
    /// The states of the coroutines (and main script) waiting for `current`.
    waiting: Vec<(Exec, Option<ThreadId>)>,
    /// Results of the built-in function that is returning.
    results: Vec<Value>,
    /// Set by a built-in function whose results have to wait for callbacks.
    pub(crate) finalization: Option<Finalization>,
    /// Values that built-in functions need kept alive.
    pub(crate) pinned: Vec<Value>,
    pub(crate) names: Names,
    pub globals: TableId,
    pub(crate) string_meta: Option<TableId>,
    pub(crate) next_function: Option<FunctionId>,
    /// Does the same as `next`, but is another function and has no name.
    pub(crate) pairs_step: Option<FunctionId>,
    pub(crate) ipairs_step: Option<FunctionId>,
    native_depth: u32,
    /// How many `xpcall` handlers are running. They get room beyond the
    /// stack limits, so that they can report a stack overflow.
    handling_errors: usize,
    limits: Limits,
    pub(crate) steps_left: u64,
    pub(crate) random: u64,
    optimize: bool,
    /// A closed interpreter has no clock. Asking for the time would also stop the program in a browser.
    pub(crate) started: Option<std::time::Instant>,
    output: Box<dyn Write>,
    /// It only knows the functions of [`crate::room::ALLOWED`], and nothing can be loaded into it.
    closed: bool,
    doubt: Cell<Option<Doubt>>,
    /// How often a function was called from outside.
    entered: u64,
}

impl Vm {
    pub fn new() -> Self {
        Self::with_limits(Limits::default())
    }

    pub fn with_limits(limits: Limits) -> Self {
        Self::made(limits, false)
    }

    /// One for small pieces of code that somebody else checked before. See [`crate::room`].
    pub(crate) fn closed(limits: Limits) -> Self {
        Self::made(limits, true)
    }

    fn made(limits: Limits, closed: bool) -> Self {
        let mut heap = Heap::default();
        let globals = heap.table(Table::default());
        let mut name = |s: &str| heap.string(s.as_bytes());
        let names = Names {
            index: name("__index"),
            newindex: name("__newindex"),
            call: name("__call"),
            concat: name("__concat"),
            len: name("__len"),
            eq: name("__eq"),
            lt: name("__lt"),
            le: name("__le"),
            unm: name("__unm"),
            iter: name("__iter"),
            tostring: name("__tostring"),
            metatable: name("__metatable"),
            arith: ["__add", "__sub", "__mul", "__div", "__idiv", "__mod", "__pow"].map(&mut name),
        };
        heap.mode_name = Some(heap.string(b"__mode"));
        let mut vm = Self {
            heap,
            x: Exec::default(),
            current: None,
            waiting: Vec::new(),
            results: Vec::new(),
            finalization: None,
            pinned: Vec::new(),
            names,
            globals,
            string_meta: None,
            next_function: None,
            pairs_step: None,
            ipairs_step: None,
            native_depth: 0,
            handling_errors: 0,
            steps_left: limits.steps,
            limits,
            random: 0,
            optimize: true,
            started: (!closed).then(std::time::Instant::now),
            output: if closed { Box::new(std::io::sink()) } else { Box::new(std::io::stdout()) },
            closed,
            doubt: Cell::new(None),
            entered: 0,
        };
        crate::stdlib::install(&mut vm);
        vm
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed
    }

    /// How often a function was called from outside.
    pub fn entered(&self) -> u64 {
        self.entered
    }

    /// Notes that the answer can't be used. Only a closed interpreter cares.
    pub(crate) fn doubt(&self, why: Doubt) {
        if self.closed && self.doubt.get().is_none() {
            self.doubt.set(Some(why));
        }
    }

    /// Gives a closed interpreter new limits, and forgets what was wrong before.
    pub(crate) fn begin(&mut self, steps: u64) {
        self.steps_left = steps;
        self.doubt.set(None);
    }

    pub(crate) fn doubted(&self) -> Option<Doubt> {
        self.doubt.get()
    }

    /// The length of a list. If something is missing in it, each Luau may give another one.
    pub(crate) fn list_length(&mut self, table: TableId) -> usize {
        let table = self.heap.tables.get(table);
        if self.closed {
            // Looking for what is missing takes time too.
            self.steps_left = self.steps_left.saturating_sub(table.size() as u64 / 256);
            if table.has_holes() {
                self.doubt(Doubt::Unsure);
            }
        }
        table.len()
    }

    /// Whether scripts that are loaded from now on are compiled like Luau's levels 1 and 2 do it (the normal way), or
    /// like level 0. The only difference is in powers, where Luau itself gives other results without this.
    pub fn set_optimize(&mut self, optimize: bool) {
        self.optimize = optimize;
    }

    /// Sends what scripts print somewhere other than standard output.
    pub fn set_output(&mut self, output: impl Write + 'static) {
        self.output = Box::new(output);
    }

    pub(crate) fn print(&mut self, bytes: &[u8]) {
        // A closed pipe is no reason to fail the script.
        let _ = self.output.write_all(bytes);
    }

    pub fn flush(&mut self) {
        let _ = self.output.flush();
    }

    // --------------------------------------------------------------- loading

    /// Compiles a script to a function without running it. `name` is used in
    /// error messages.
    pub fn load(&mut self, source: &[u8], name: &str) -> Result<Value, Vec<Diagnostic>> {
        self.load_with_env(source, name, self.globals)
    }

    pub(crate) fn load_with_env(&mut self, source: &[u8], name: &str, env: TableId) -> Result<Value, Vec<Diagnostic>> {
        assert!(!self.closed, "a closed interpreter runs no scripts");
        let parsed = parse(source);
        if !parsed.errors.is_empty() {
            return Err(parsed.errors);
        }
        // Running it as if the word weren't there would leave the module without its values.
        if let Some(local) = parsed.ast.locals.iter().find(|local| local.is_exported) {
            let message = "Exported values can't be run here yet; return a table instead".into();
            let because = Vec::new();
            return Err(vec![Diagnostic {
                severity: Severity::Error,
                rule: "Syntax",
                message,
                span: local.span,
                because,
            }]);
        }
        let source = Rc::new(Source { name: name.into(), lines: LineMap::new(source) });
        let proto = compile(&parsed.ast, source, &mut self.heap, self.optimize).map_err(|e| vec![*e])?;
        let function = Function::Lua { proto, upvalues: Box::default(), env };
        Ok(Value::Function(self.heap.function(function)))
    }

    /// Calls a function from Rust and returns all of its results.
    pub fn call(&mut self, function: Value, args: &[Value]) -> Res<Vec<Value>> {
        self.entered += 1;
        let (start, saved) = self.call_raw(function, args)?;
        let results = self.x.stack[start..self.x.top].to_vec();
        self.x.top = saved;
        Ok(results)
    }

    /// A function without anything from outside.
    pub(crate) fn function_of(&mut self, proto: Rc<Proto>) -> Value {
        let function = Function::Lua { proto, upvalues: Box::default(), env: self.globals };
        Value::Function(self.heap.function(function))
    }

    /// Calls a function that only gives back another one, without counting it.
    pub(crate) fn call_quietly(&mut self, function: Value, args: &[Value]) -> Option<Value> {
        self.call_one(function, args).ok().filter(|value| matches!(value, Value::Function(_)))
    }

    /// Calls a function and returns its first result.
    pub(crate) fn call_one(&mut self, function: Value, args: &[Value]) -> Res<Value> {
        let (start, saved) = self.call_raw(function, args)?;
        let result = if self.x.top > start { self.x.stack[start] } else { Value::Nil };
        self.x.top = saved;
        Ok(result)
    }

    fn call_raw(&mut self, function: Value, args: &[Value]) -> Res<(usize, usize)> {
        if self.native_depth >= MAX_NATIVE_DEPTH {
            // The first error handler gets some room to work with.
            if self.handling_errors == 0 {
                self.doubt(Doubt::Steps);
                return Err(self.engine_error("C stack overflow"));
            }
            if self.native_depth >= MAX_NATIVE_DEPTH + MAX_NATIVE_DEPTH / 8 {
                let message = Value::Str(self.heap.string(b"error in error handling"));
                return Err(self.error_value(message));
            }
        }
        let saved = self.x.top;
        let start = self.x.live_top();
        self.reserve_stack(start + args.len() + 1)?;
        self.x.stack[start] = function;
        self.x.stack[start + 1..=start + args.len()].copy_from_slice(args);
        let floor = self.x.frames.len();
        self.native_depth += 1;
        // The outermost call has nothing below it that a yield could cut off.
        let nested = u32::from(floor > 0);
        self.x.unyieldable += nested;
        let started = self.call_value(start, args.len(), ANY, true);
        let result = self.settle(started, floor).and_then(|outcome| match outcome {
            Outcome::Boundary => Ok(()),
            _ => self.execute(floor).map(|_| ()),
        });
        self.x.unyieldable -= nested;
        self.native_depth -= 1;
        if result.is_err() {
            self.x.top = saved;
        }
        result.map(|()| (start, saved))
    }

    // ---------------------------------------------------------------- errors

    pub(crate) fn error_value(&self, value: Value) -> Box<LuaError> {
        Box::new(LuaError { value, fatal: false, handled: false, traceback: Vec::new() })
    }

    /// An error of Luau's own, such as a wrong operand. If a library function
    /// caused it, as `table.sort` does with `<`, it has no place.
    pub(crate) fn engine_error(&mut self, message: impl AsRef<[u8]>) -> Box<LuaError> {
        match self.x.frames.last() {
            Some(frame) if frame.kind != FrameKind::Lua => {
                let message = message.as_ref();
                let value = self.heap.string(&message[..message.len().min(LONGEST_MESSAGE)]);
                self.error_value(Value::Str(value))
            }
            _ => self.error(message),
        }
    }

    /// An error message, prefixed with the script position it arose at.
    pub(crate) fn error(&mut self, message: impl AsRef<[u8]>) -> Box<LuaError> {
        let native = self.x.frames.last().is_some_and(|frame| frame.kind != FrameKind::Lua);
        let mut text = self.where_(usize::from(native)).into_bytes();
        let message = message.as_ref();
        // Luau writes a message into a buffer of this size. The place shares
        // the buffer unless a library function made the message.
        let room = LONGEST_MESSAGE - if native { 0 } else { text.len().min(LONGEST_MESSAGE) };
        text.extend_from_slice(&message[..message.len().min(room)]);
        let value = Value::Str(self.heap.string(&text));
        self.error_value(value)
    }

    fn fatal(&mut self, message: &str) -> Box<LuaError> {
        let mut error = self.error(message);
        error.fatal = true;
        error
    }

    fn out_of_memory(&mut self) -> Box<LuaError> {
        self.doubt(Doubt::Memory);
        let message = Value::Str(self.heap.string(OUT_OF_MEMORY));
        self.error_value(message)
    }

    pub(crate) fn out_of_steps(&mut self) -> Box<LuaError> {
        self.doubt(Doubt::Steps);
        self.fatal("script exceeded its step limit")
    }

    /// `"file:line: "` for the script function `level` frames up, if it is one.
    pub(crate) fn where_(&self, level: usize) -> String {
        match self.x.frames.iter().rev().nth(level) {
            Some(Frame { proto: Some(proto), pc, .. }) => {
                format!("{}:{}: ", proto.source.name, proto.line_at(pc.saturating_sub(1)))
            }
            _ => String::new(),
        }
    }

    pub(crate) fn frame_info(exec: &Exec, level: usize) -> Option<(Value, u32)> {
        let frame = exec.frames.iter().rev().nth(level)?;
        let line = frame.proto.as_ref().map_or(0, |p| p.line_at(frame.pc.saturating_sub(1)));
        Some((frame.function, line))
    }

    pub(crate) fn trace(exec: &Exec, level: usize) -> Vec<TraceEntry> {
        exec.frames
            .iter()
            .rev()
            .skip(level)
            .filter_map(|frame| {
                let proto = frame.proto.as_ref()?;
                let pc = frame.pc.saturating_sub(1);
                let (_, column) = proto.source.lines.position(proto.positions.get(pc).copied().unwrap_or(0));
                Some(TraceEntry {
                    source: proto.source.name.clone(),
                    line: proto.line_at(pc),
                    column,
                    function: proto.name.as_ref().map(|n| n.to_string()),
                })
            })
            .collect()
    }

    /// The type of a value as error messages show it.
    pub(crate) fn describe_type(&self, value: Value) -> String {
        value.type_name().into()
    }

    fn arith_error(&mut self, op: &str, a: Value, b: Value) -> Box<LuaError> {
        let (a, b) = (self.describe_type(a), self.describe_type(b));
        if a == b {
            self.engine_error(format!("attempt to perform arithmetic ({op}) on {a}"))
        } else {
            self.engine_error(format!("attempt to perform arithmetic ({op}) on {a} and {b}"))
        }
    }

    /// Like `index`, but keeps the values from `start` to the end of the last
    /// multi-value instruction, which a metamethod could overwrite.
    fn index_beside(&mut self, object: Value, key: Value, start: usize) -> Res<Value> {
        let (kept, end) = (self.pinned.len(), self.x.top);
        self.pinned.extend_from_slice(&self.x.stack[start..end]);
        let value = self.index(object, key);
        self.x.stack[start..end].copy_from_slice(&self.pinned[kept..]);
        self.pinned.truncate(kept);
        value
    }

    fn index_error(&mut self, object: Value, key: Value) -> Box<LuaError> {
        let object = self.describe_type(object);
        match key {
            Value::Str(id) if self.heap.bytes(id).len() <= 64 => {
                let key = c_text(self.heap.bytes(id));
                let message = [b"attempt to index ", object.as_bytes(), b" with '", key, b"'"].concat();
                self.engine_error(message)
            }
            _ => {
                let key = self.describe_type(key);
                self.engine_error(format!("attempt to index {object} with {key}"))
            }
        }
    }

    // ------------------------------------------------------------- memory

    fn reserve_stack(&mut self, size: usize) -> Res<()> {
        if size > self.x.stack.len() {
            if size > MAX_STACK + self.handling_errors * 10_000 {
                self.doubt(Doubt::Steps);
                return Err(self.engine_error("stack overflow"));
            }
            self.x.stack.resize((size + 64).max(self.x.stack.len() * 3 / 2).min(size + MAX_STACK / 8), Value::Nil);
        }
        Ok(())
    }

    /// Collects garbage if enough was allocated. Only called where every live
    /// value is on a stack, in a table or pinned.
    #[inline]
    fn safepoint(&mut self) -> Res<()> {
        if self.heap.wants_collection() || self.limits.stress {
            if !self.limits.stress {
                // Making and tracing values takes time too, not only steps.
                self.steps_left = self.steps_left.saturating_sub(self.heap.used() as u64 / 64);
            }
            self.collect();
            if self.heap.used() > self.limits.memory {
                return Err(self.out_of_memory());
            }
        }
        Ok(())
    }

    /// Makes a string for use as an argument of [`Vm::call`].
    pub fn string_value(&mut self, text: &[u8]) -> Value {
        Value::Str(self.heap.string(text))
    }

    pub fn collect(&mut self) {
        self.x.clear_dead();
        let mut roots: Vec<Value> = self.x.roots().collect();
        for (exec, thread) in &mut self.waiting {
            exec.clear_dead();
            roots.extend(exec.roots());
            roots.extend(thread.map(Value::Thread));
        }
        roots.extend(self.current.map(Value::Thread));
        roots.extend_from_slice(&self.pinned);
        roots.extend_from_slice(&self.results);
        roots.push(Value::Table(self.globals));
        roots.extend(self.string_meta.map(Value::Table));
        roots
            .extend([self.next_function, self.pairs_step, self.ipairs_step].into_iter().flatten().map(Value::Function));
        let n = &self.names;
        let named =
            [n.index, n.newindex, n.call, n.concat, n.len, n.eq, n.lt, n.le, n.unm, n.iter, n.tostring, n.metatable];
        roots.extend(named.into_iter().chain(n.arith).chain(self.heap.mode_name).map(Value::Str));
        self.heap.collect(roots);
    }

    /// Refuses a large allocation before it is made.
    pub(crate) fn check_allocation(&mut self, bytes: usize) -> Res<()> {
        if bytes > self.limits.memory || self.heap.used() + bytes > self.limits.memory {
            return Err(self.out_of_memory());
        }
        Ok(())
    }

    // ----------------------------------------------------- built-in functions

    pub(crate) fn arg(&self, args: Args, index: usize) -> Value {
        if index < args.count {
            self.x.stack[args.base + index]
        } else {
            Value::Nil
        }
    }

    pub(crate) fn args(&self, args: Args) -> &[Value] {
        &self.x.stack[args.base..args.base + args.count]
    }

    /// Whether a built-in function may return this many values.
    pub(crate) fn can_return(&self, count: i64) -> bool {
        count < MAX_RESULTS as i64 && self.x.live_top() as i64 + count < MAX_STACK as i64
    }

    /// Adds a result of the built-in function that is running. Must not be
    /// followed by a call back into a script.
    pub(crate) fn ret(&mut self, value: Value) {
        self.results.push(value);
    }

    pub(crate) fn ret_str(&mut self, bytes: &[u8]) {
        let id = self.heap.string(bytes);
        self.results.push(Value::Str(id));
    }

    /// The built-in function that is running.
    pub(crate) fn callee(&self) -> Option<FunctionId> {
        match self.x.frames.last()?.function {
            Value::Function(id) => Some(id),
            _ => None,
        }
    }

    // ---------------------------------------------------------- metamethods

    pub(crate) fn metatable(&self, value: Value) -> Option<TableId> {
        match value {
            Value::Table(id) => self.heap.tables.get(id).meta,
            Value::Userdata(id) => self.heap.userdata.get(id).meta,
            Value::Str(_) => self.string_meta,
            _ => None,
        }
    }

    pub(crate) fn metamethod(&self, value: Value, name: StrId) -> Value {
        self.metatable(value).map_or(Value::Nil, |meta| self.raw_get(meta, Value::Str(name)))
    }

    pub(crate) fn raw_get(&self, table: TableId, key: Value) -> Value {
        self.heap.tables.get(table).get(key)
    }

    pub fn raw_set(&mut self, table: TableId, key: Value, value: Value) {
        self.heap.debt += self.heap.tables.get_mut(table).set(key, value);
    }

    /// `object[key]`, with `__index`.
    pub fn index(&mut self, object: Value, key: Value) -> Res<Value> {
        let mut object = object;
        for _ in 0..100 {
            let handler = match object {
                Value::Table(id) => {
                    let table = self.heap.tables.get(id);
                    let value = table.get(key);
                    if !value.is_nil() || table.meta.is_none() {
                        return Ok(value);
                    }
                    let handler = self.metamethod(object, self.names.index);
                    if handler.is_nil() {
                        return Ok(Value::Nil);
                    }
                    handler
                }
                Value::Vector(v) => {
                    if let Value::Str(id) = key {
                        let component = match self.heap.bytes(id) {
                            b"x" | b"X" => Some(v[0]),
                            b"y" | b"Y" => Some(v[1]),
                            b"z" | b"Z" => Some(v[2]),
                            _ => None,
                        };
                        if let Some(component) = component {
                            return Ok(Value::Number(f64::from(component)));
                        }
                    }
                    return Err(self.index_error(object, key));
                }
                _ => {
                    let handler = self.metamethod(object, self.names.index);
                    if handler.is_nil() {
                        return Err(self.index_error(object, key));
                    }
                    handler
                }
            };
            if let Value::Function(_) = handler {
                return self.call_one(handler, &[object, key]);
            }
            object = handler;
        }
        Err(self.engine_error("'__index' chain too long; possible loop"))
    }

    /// `object[key] = value`, with `__newindex`.
    pub fn set_index(&mut self, object: Value, key: Value, value: Value) -> Res<()> {
        let mut object = object;
        for _ in 0..100 {
            let handler = match object {
                Value::Table(id) => {
                    let table = self.heap.tables.get_mut(id);
                    if !table.readonly && table.replace(key, value) {
                        return Ok(());
                    }
                    let handler = if table.meta.is_some() && table.get(key).is_nil() {
                        self.metamethod(object, self.names.newindex)
                    } else {
                        Value::Nil
                    };
                    if handler.is_nil() {
                        return self.checked_raw_set(id, key, value);
                    }
                    handler
                }
                _ => {
                    let handler = self.metamethod(object, self.names.newindex);
                    if handler.is_nil() {
                        return Err(self.index_error(object, key));
                    }
                    handler
                }
            };
            if let Value::Function(_) = handler {
                return self.call_one(handler, &[object, key, value]).map(|_| ());
            }
            object = handler;
        }
        Err(self.engine_error("'__newindex' chain too long; possible loop"))
    }

    /// Stores without metamethods, but refuses bad keys and frozen tables.
    pub(crate) fn checked_raw_set(&mut self, table: TableId, key: Value, value: Value) -> Res<()> {
        if self.heap.tables.get(table).readonly {
            // What goes into a closed interpreter belongs to somebody else.
            self.doubt(Doubt::Unsure);
            return Err(self.engine_error("attempt to modify a readonly table"));
        }
        match key {
            Value::Nil => return Err(self.engine_error("table index is nil")),
            Value::Number(n) if n.is_nan() => return Err(self.engine_error("table index is NaN")),
            Value::Vector(v) if v.iter().any(|c| c.is_nan()) => {
                return Err(self.engine_error("table index contains NaN"));
            }
            _ => {}
        }
        self.raw_set(table, key, value);
        Ok(())
    }

    pub(crate) fn to_number(&self, value: Value) -> Option<f64> {
        match value {
            Value::Number(n) => Some(n),
            Value::Str(id) => number::parse_runtime(self.heap.bytes(id)),
            _ => None,
        }
    }

    fn arith(&mut self, op: Arith, a: Value, b: Value) -> Res<Value> {
        if let (Value::Number(x), Value::Number(y)) = (a, b) {
            return Ok(Value::Number(self.calculate(op, x, y)));
        }
        if matches!(a, Value::Vector(_)) || matches!(b, Value::Vector(_)) {
            let as_vector = |v: Value| match v {
                Value::Vector(v) => Some(v),
                _ if matches!(op, Arith::Mul | Arith::Div | Arith::FloorDiv) => {
                    self.to_number(v).map(|n| [n as f32; 3])
                }
                _ => None,
            };
            if let (Some(x), Some(y)) = (as_vector(a), as_vector(b)) {
                let apply: Option<fn(f32, f32) -> f32> = match op {
                    Arith::Add => Some(|x, y| x + y),
                    Arith::Sub => Some(|x, y| x - y),
                    Arith::Mul => Some(|x, y| x * y),
                    Arith::Div => Some(|x, y| x / y),
                    // Luau works this one out with doubles.
                    Arith::FloorDiv => Some(|x, y| (f64::from(x) / f64::from(y)).floor() as f32),
                    _ => None,
                };
                if let Some(apply) = apply {
                    return Ok(Value::Vector([apply(x[0], y[0]), apply(x[1], y[1]), apply(x[2], y[2])]));
                }
            }
        }
        if let (Some(x), Some(y)) = (self.to_number(a), self.to_number(b)) {
            return Ok(Value::Number(self.calculate(op, x, y)));
        }
        let name = self.names.arith[op as usize];
        let mut handler = self.metamethod(a, name);
        if handler.is_nil() {
            handler = self.metamethod(b, name);
        }
        if handler.is_nil() {
            let op = ["add", "sub", "mul", "div", "idiv", "mod", "pow"][op as usize];
            return Err(self.arith_error(op, a, b));
        }
        self.call_one(handler, &[a, b])
    }

    #[inline]
    fn calculate(&self, op: Arith, a: f64, b: f64) -> f64 {
        let result = arithmetic(op, a, b);
        if op == Arith::Pow {
            self.look_at_power(a, b, result);
        }
        result
    }

    /// Only where the result is a whole number that isn't too large, every computer gives the same.
    fn look_at_power(&self, a: f64, b: f64, result: f64) {
        let is_exact = |number: f64| number.fract() == 0.0 && number.abs() <= LARGEST_EXACT;
        if self.closed && ![a, b, result].into_iter().all(is_exact) {
            self.doubt(Doubt::Unsure);
        }
    }

    fn negate(&mut self, value: Value) -> Res<Value> {
        if let Value::Vector(v) = value {
            return Ok(Value::Vector(v.map(|c| -c)));
        }
        if let Some(n) = self.to_number(value) {
            return Ok(Value::Number(-n));
        }
        let handler = self.metamethod(value, self.names.unm);
        if handler.is_nil() {
            return Err(self.arith_error("unm", value, value));
        }
        self.call_one(handler, &[value, value])
    }

    pub(crate) fn length(&mut self, value: Value) -> Res<Value> {
        if let Value::Str(id) = value {
            return Ok(Value::Number(self.heap.bytes(id).len() as f64));
        }
        let handler = self.metamethod(value, self.names.len);
        if !handler.is_nil() {
            let result = self.call_one(handler, &[value, Value::Nil])?;
            if !matches!(result, Value::Number(_)) {
                return Err(self.engine_error("'__len' must return a number"));
            }
            return Ok(result);
        }
        match value {
            Value::Table(id) => Ok(Value::Number(self.list_length(id) as f64)),
            _ => {
                let kind = self.describe_type(value);
                Err(self.engine_error(format!("attempt to get length of a {kind} value")))
            }
        }
    }

    /// `a == b`, with `__eq`.
    pub fn equals(&mut self, a: Value, b: Value) -> Res<bool> {
        if !matches!((a, b), (Value::Table(_), Value::Table(_)) | (Value::Userdata(_), Value::Userdata(_))) {
            return Ok(a == b);
        }
        // Both must agree on the metamethod. It is even asked whether a table
        // equals itself.
        let handler = self.metamethod(a, self.names.eq);
        if handler.is_nil() || handler != self.metamethod(b, self.names.eq) {
            return Ok(a == b);
        }
        Ok(self.call_one(handler, &[a, b])?.is_truthy())
    }

    pub(crate) fn less_than(&mut self, a: Value, b: Value) -> Res<bool> {
        match (a, b) {
            (Value::Number(a), Value::Number(b)) => Ok(a < b),
            (Value::Str(a), Value::Str(b)) => Ok(self.heap.bytes(a) < self.heap.bytes(b)),
            _ => self.order(a, b, self.names.lt, "<"),
        }
    }

    fn less_equal(&mut self, a: Value, b: Value) -> Res<bool> {
        match (a, b) {
            (Value::Number(a), Value::Number(b)) => Ok(a <= b),
            (Value::Str(a), Value::Str(b)) => Ok(self.heap.bytes(a) <= self.heap.bytes(b)),
            _ => {
                // Without `__le`, `a <= b` is taken to mean `not (b < a)`.
                let comparable = a.type_name() == b.type_name();
                if comparable && self.metamethod(a, self.names.le).is_nil() {
                    let handler = self.metamethod(b, self.names.lt);
                    if !handler.is_nil() && handler == self.metamethod(a, self.names.lt) {
                        return Ok(!self.call_one(handler, &[b, a])?.is_truthy());
                    }
                }
                self.order(a, b, self.names.le, "<=")
            }
        }
    }

    fn order(&mut self, a: Value, b: Value, name: StrId, symbol: &str) -> Res<bool> {
        if a.type_name() == b.type_name() {
            let handler = self.metamethod(a, name);
            if !handler.is_nil() && handler == self.metamethod(b, name) {
                return Ok(self.call_one(handler, &[a, b])?.is_truthy());
            }
        }
        let (a, b) = (self.describe_type(a), self.describe_type(b));
        Err(self.engine_error(format!("attempt to compare {a} {symbol} {b}")))
    }

    fn compare(&mut self, op: Cmp, a: Value, b: Value) -> Res<bool> {
        Ok(match op {
            Cmp::Eq => self.equals(a, b)?,
            Cmp::Ne => !self.equals(a, b)?,
            Cmp::Lt => self.less_than(a, b)?,
            Cmp::Le => self.less_equal(a, b)?,
            Cmp::Nlt => !self.less_than(a, b)?,
            Cmp::Nle => !self.less_equal(a, b)?,
        })
    }

    /// The bytes of a string or number, for concatenation.
    fn append_text(&self, out: &mut Vec<u8>, value: Value) -> bool {
        match value {
            Value::Str(id) => out.extend_from_slice(self.heap.bytes(id)),
            Value::Number(n) => out.extend_from_slice(number::format(n).as_bytes()),
            _ => return false,
        }
        true
    }

    /// Joins `count` registers from right to left.
    fn concat(&mut self, first: usize, count: usize) -> Res<Value> {
        let mut out = Vec::new();
        if (first..first + count).all(|at| self.append_text(&mut out, self.x.stack[at])) {
            self.check_allocation(out.len())?;
            return Ok(Value::Str(self.heap.string(&out)));
        }
        let mut right = self.x.stack[first + count - 1];
        for at in (first..first + count - 1).rev() {
            let left = self.x.stack[at];
            out.clear();
            if self.append_text(&mut out, left) && self.append_text(&mut out, right) {
                right = Value::Str(self.heap.string(&out));
            } else {
                let mut handler = self.metamethod(left, self.names.concat);
                if handler.is_nil() {
                    handler = self.metamethod(right, self.names.concat);
                }
                if handler.is_nil() {
                    let (a, b) = (self.describe_type(left), self.describe_type(right));
                    return Err(self.engine_error(format!("attempt to concatenate {a} with {b}")));
                }
                right = self.call_one(handler, &[left, right])?;
            }
            // Keeps the partial result alive during the next metamethod.
            self.x.stack[at] = right;
        }
        Ok(right)
    }

    /// What `tostring` returns, as bytes.
    pub fn to_bytes(&mut self, value: Value) -> Res<Vec<u8>> {
        let handler = self.metamethod(value, self.names.tostring);
        if !handler.is_nil() {
            return match self.call_one(handler, &[value])? {
                Value::Str(id) => Ok(self.heap.bytes(id).to_vec()),
                Value::Number(n) => Ok(number::format(n).into_bytes()),
                _ => Err(self.error("'__tostring' must return a string")),
            };
        }
        if matches!(value, Value::Table(_) | Value::Function(_) | Value::Thread(_) | Value::Buffer(_)) {
            // Where it is in the memory.
            self.doubt(Doubt::Unsure);
        }
        let address = |kind: u64, index: u32| 0x5000_0000_0000 + (kind << 36) + u64::from(index) * 64;
        let text = match value {
            Value::Nil => "nil".into(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => number::format(n),
            Value::Vector(v) => v.map(|c| number::format(f64::from(c))).join(", "),
            Value::Str(id) => return Ok(self.heap.bytes(id).to_vec()),
            Value::Table(id) => format!("table: {:#018x}", address(1, id.index)),
            Value::Function(id) => format!("function: {:#018x}", address(2, id.index)),
            Value::Thread(id) => format!("thread: {:#018x}", address(3, id.index)),
            Value::Buffer(id) => format!("buffer: {:#018x}", address(4, id.index)),
            Value::Userdata(id) => format!("{}: {:#018x}", self.describe_type(value), address(5, id.index)),
            Value::Cell(_) | Value::Dead => "internal".into(),
        };
        Ok(text.into_bytes())
    }

    // ----------------------------------------------------------------- calls

    /// Starts a call of the value at `at`, whose arguments follow it.
    fn call_value(&mut self, at: usize, args: usize, results: i32, boundary: bool) -> Res<Outcome> {
        let mut args = args;
        let mut results = results;
        let mut boundary = boundary;
        let mut at = at;
        loop {
            if self.x.frames.len()
                >= (if self.closed { CLOSED_FRAMES } else { MAX_FRAMES }) + self.handling_errors * 200
            {
                self.doubt(Doubt::Steps);
                return Err(self.engine_error("stack overflow"));
            }
            self.steps_left = match self.steps_left.checked_sub(1) {
                Some(left) => left,
                None => return Err(self.out_of_steps()),
            };
            let function = self.x.stack[at];
            let Value::Function(id) = function else {
                let handler = self.metamethod(function, self.names.call);
                if !matches!(handler, Value::Function(_)) {
                    return Err(self.call_error(at, function));
                }
                self.reserve_stack(at + args + 2)?;
                self.x.stack.copy_within(at..=at + args, at + 1);
                self.x.stack[at] = handler;
                args += 1;
                continue;
            };
            let frame = Frame {
                kind: FrameKind::Native,
                function,
                proto: None,
                dest: at,
                results,
                base: at + 1,
                top: at + 1 + args,
                pc: 0,
                varargs: 0,
                boundary,
            };
            let native = match self.heap.functions.get(id) {
                Function::Lua { proto, .. } => {
                    let proto = proto.clone();
                    self.enter(frame, proto, args)?;
                    return Ok(Outcome::Enter);
                }
                Function::Native { native, .. } => *native,
            };
            match native {
                Native::Plain(run) => {
                    self.x.frames.push(frame);
                    self.safepoint()?;
                    let mark = self.results.len();
                    if let Err(error) = run(self, Args { base: at + 1, count: args }) {
                        self.results.truncate(mark);
                        return Err(error);
                    }
                    if let Some(finalization) = self.finalization.take() {
                        self.results.truncate(mark);
                        self.start_callbacks(finalization)?;
                        return Ok(Outcome::Finalize);
                    }
                    let count = self.results.len() - mark;
                    self.reserve_stack(at + count)?;
                    self.x.stack[at..at + count].copy_from_slice(&self.results[mark..]);
                    self.results.truncate(mark);
                    return Ok(self.complete(count));
                }
                Native::Yield => {
                    self.x.frames.push(frame);
                    if self.current.is_none() {
                        return Err(self.engine_error("attempt to yield from outside a coroutine"));
                    }
                    if self.x.unyieldable > 0 {
                        return Err(self.engine_error("attempt to yield across metamethod/C-call boundary"));
                    }
                    let values = &self.x.stack[at + 1..at + 1 + args];
                    self.results.extend_from_slice(values);
                    return Ok(Outcome::Yield);
                }
                Native::Pcall | Native::Xpcall => {
                    let is_xpcall = matches!(native, Native::Xpcall);
                    self.x
                        .frames
                        .push(Frame { kind: if is_xpcall { FrameKind::Xpcall } else { FrameKind::Pcall }, ..frame });
                    // `xpcall` looks at its handler first.
                    if args == 0 && !is_xpcall {
                        // Not for this call itself to catch.
                        self.x.frames.last_mut().expect("just pushed").kind = FrameKind::Native;
                        return Err(self.error("missing argument #1"));
                    }
                    args = args.saturating_sub(1);
                    if is_xpcall {
                        let handler = if args == 0 { Value::Nil } else { self.x.stack[at + 2] };
                        if !matches!(handler, Value::Function(_)) {
                            let error = if args == 0 {
                                "missing argument #2 to 'xpcall' (function expected)".into()
                            } else {
                                let kind = self.describe_type(handler);
                                format!("invalid argument #2 to 'xpcall' (function expected, got {kind})")
                            };
                            // An error in the arguments is not xpcall's to catch.
                            self.x.frames.last_mut().expect("just pushed").kind = FrameKind::Native;
                            return Err(self.error(error));
                        }
                        self.x.stack[at] = handler;
                        self.x.stack.copy_within(at + 3..at + 2 + args, at + 2);
                        args -= 1;
                    }
                    at += 1;
                    results = ANY;
                    boundary = false;
                }
            }
        }
    }

    fn call_error(&mut self, at: usize, function: Value) -> Box<LuaError> {
        // If the function was looked up as a method, name it.
        let method = self.x.frames.last().and_then(|frame| {
            let proto = frame.proto.as_ref()?;
            let register = at.checked_sub(frame.base)?;
            let code = &proto.code[..frame.pc.saturating_sub(1).min(proto.code.len())];
            let k = code.iter().rev().find_map(|op| match op {
                Op::Method { a, k, .. } if *a as usize == register => Some(Some(*k)),
                Op::Call { a, .. } if *a as usize <= register => Some(None),
                _ => None,
            })??;
            Some(proto.constants[k as usize])
        });
        if let (Some(Value::Str(name)), Value::Nil) = (method, function) {
            let object = self.describe_type(self.x.stack[at + 1]);
            let name = c_text(self.heap.bytes(name));
            let message = [b"attempt to call missing method '", name, b"' of ", object.as_bytes()].concat();
            return self.engine_error(message);
        }
        let kind = self.describe_type(function);
        let message = format!("attempt to call a {kind} value");
        self.engine_error(message)
    }

    fn enter(&mut self, mut frame: Frame, proto: Rc<Proto>, args: usize) -> Res<()> {
        let params = proto.params as usize;
        let given = frame.base;
        frame.kind = FrameKind::Lua;
        if proto.is_vararg {
            // The arguments stay below the registers.
            frame.base = given + args;
            frame.varargs = args.saturating_sub(params);
        }
        frame.top = frame.base + (proto.registers as usize).max(params);
        self.reserve_stack(frame.top.max(given + args))?;
        if proto.is_vararg {
            for index in 0..params {
                self.x.stack[frame.base + index] = if index < args { self.x.stack[given + index] } else { Value::Nil };
            }
        } else if args < params {
            self.x.stack[given + args..given + params].fill(Value::Nil);
        }
        frame.proto = Some(proto);
        self.x.frames.push(frame);
        self.safepoint()
    }

    /// Finishes the top frame, whose `count` results are at its destination.
    fn complete(&mut self, count: usize) -> Outcome {
        let mut count = count;
        loop {
            let frame = self.x.frames.pop().expect("a frame is returning");
            let dest = frame.dest;
            if frame.results == ANY {
                self.x.top = dest + count;
            } else {
                let wanted = frame.results as usize;
                if count < wanted {
                    // The caller has registers for what it asked for, but a
                    // coroutine's first stack may still be small.
                    if self.x.stack.len() < dest + wanted {
                        self.x.stack.resize(dest + wanted, Value::Nil);
                    }
                    self.x.stack[dest + count..dest + wanted].fill(Value::Nil);
                }
            }
            if frame.boundary {
                return Outcome::Boundary;
            }
            match self.x.frames.last() {
                Some(outer) if matches!(outer.kind, FrameKind::Pcall | FrameKind::Xpcall) => {
                    self.x.stack[outer.dest] = Value::Bool(true);
                    count = self.x.top - outer.dest;
                }
                Some(outer) if outer.kind == FrameKind::Finalize => return Outcome::Finalize,
                _ => return Outcome::Done,
            }
        }
    }

    /// Lays out the registers of a frame of [`FrameKind::Finalize`], which so far is that of the built-in function.
    fn start_callbacks(&mut self, finalization: Finalization) -> Res<()> {
        let Finalization { succeeded, ending, results, callbacks } = finalization;
        // Luau has the results on its stack twice then.
        if results.len() * 2 + 6 > MAX_RESULTS {
            return Err(self.engine_error("too many results to invoke finalizer"));
        }
        let base = self.x.frames.last().expect("the built-in function").base;
        let ending = Value::Str(self.heap.string(ending.as_bytes()));
        let numbers = [callbacks.len(), results.len()].map(|n| Value::Number(n as f64));
        let registers = [Value::Bool(succeeded), ending].into_iter().chain(numbers).chain(results).chain(callbacks);
        let registers: Vec<Value> = registers.collect();
        let top = base + registers.len();
        self.reserve_stack(top)?;
        self.x.stack[base..top].copy_from_slice(&registers);
        let frame = self.x.frames.last_mut().expect("as above");
        frame.kind = FrameKind::Finalize;
        frame.top = top;
        Ok(())
    }

    /// Starts the next callback of the top frame, the latest one first, or finishes the frame if none is left.
    fn next_callback(&mut self) -> Res<Outcome> {
        let Frame { base, top, dest, .. } = *self.x.frames.last().expect("a frame that finalizes");
        let count = |value| if let Value::Number(n) = value { n as usize } else { 0 };
        let (left, results) = (count(self.x.stack[base + 2]), count(self.x.stack[base + 3]));
        let first = base + 4;
        if left == 0 {
            self.x.stack[dest] = self.x.stack[base];
            self.x.stack.copy_within(first..first + results, dest + 1);
            return Ok(self.complete(1 + results));
        }
        self.x.stack[base + 2] = Value::Number(left as f64 - 1.0);
        self.reserve_stack(top + 2 + results)?;
        self.x.stack[top] = self.x.stack[first + results + left - 1];
        self.x.stack[top + 1] = self.x.stack[base + 1];
        self.x.stack.copy_within(first..first + results, top + 2);
        self.call_value(top, 1 + results, ANY, false)
    }

    /// Goes on until there is something else to do than callbacks and errors that a frame from `floor` on catches.
    fn settle(&mut self, outcome: Res<Outcome>, floor: usize) -> Res<Outcome> {
        let mut outcome = outcome;
        loop {
            outcome = match outcome {
                Ok(Outcome::Finalize) => self.next_callback(),
                Err(error) => Ok(self.recover_or_unwind(error, floor)?),
                settled => return settled,
            };
        }
    }

    /// Like [`Vm::settle`], but leaves errors to the caller.
    fn run_callbacks(&mut self) -> Res<Outcome> {
        loop {
            match self.next_callback()? {
                Outcome::Finalize => {}
                outcome => return Ok(outcome),
            }
        }
    }

    /// Delivers an error to the closest `pcall` among the frames from `floor`
    /// on. Returns how to go on, or the error if there is none.
    fn recover_or_unwind(&mut self, mut error: Box<LuaError>, floor: usize) -> Res<Outcome> {
        let catches = |f: &Frame| matches!(f.kind, FrameKind::Pcall | FrameKind::Xpcall | FrameKind::Finalize);
        // Something further out may catch the error. Its handler has to run
        // now, while all the frames are still there for it to look at.
        let found = if error.fatal { None } else { self.x.frames.iter().rposition(catches) };
        match found {
            Some(index) if self.x.frames[index].kind == FrameKind::Xpcall && !error.handled => {
                // An error in the handler itself must not start it again.
                self.x.frames[index].kind = FrameKind::Pcall;
                error.value = self.handle_error(self.x.stack[self.x.frames[index].dest], error.value)?;
                error.handled = true;
            }
            None if error.traceback.is_empty() => error.traceback = Self::trace(&self.x, 0),
            _ => {}
        }
        let Some(index) = found.filter(|index| *index >= floor) else {
            // A failed coroutine keeps its frames, so that its traceback can
            // still be asked for.
            if self.current.is_none() || floor > 0 {
                self.x.frames.truncate(floor);
            }
            return Err(error);
        };
        let dest = self.x.frames[index].dest;
        self.x.frames.truncate(index + 1);
        self.reserve_stack(dest + 2)?;
        self.x.stack[dest] = Value::Bool(false);
        self.x.stack[dest + 1] = error.value;
        Ok(self.complete(2))
    }

    /// Calls an `xpcall` handler with an error value.
    fn handle_error(&mut self, handler: Value, value: Value) -> Res<Value> {
        self.pinned.push(value);
        self.handling_errors += 1;
        let handled = self.call_one(handler, &[value]);
        self.handling_errors -= 1;
        self.pinned.pop();
        match handled {
            Ok(value) => Ok(value),
            Err(inner) if inner.fatal => Err(inner),
            Err(_) if matches!(value, Value::Str(id) if self.heap.bytes(id) == OUT_OF_MEMORY) => Ok(value),
            Err(_) => Ok(Value::Str(self.heap.string(b"error in error handling"))),
        }
    }

    // ------------------------------------------------------------ coroutines

    pub(crate) fn new_thread(&mut self, function: Value) -> ThreadId {
        let exec = Exec { stack: vec![function], top: 1, ..Exec::default() };
        self.heap.thread(Thread { status: Status::Suspended, exec, error: None, finalizers: Vec::new() })
    }

    pub(crate) fn is_yieldable(&self) -> bool {
        self.x.unyieldable == 0
    }

    /// Runs a coroutine until it yields, returns or fails. The inner result
    /// is the coroutine's; the outer error is a fatal one.
    pub(crate) fn resume(&mut self, id: ThreadId, args: &[Value]) -> Res<Result<Vec<Value>, Value>> {
        let thread = self.heap.threads.get_mut(id);
        let problem = match thread.status {
            Status::Suspended if self.native_depth >= MAX_NATIVE_DEPTH => Some("C stack overflow"),
            Status::Suspended => None,
            Status::Dead => Some("cannot resume dead coroutine"),
            Status::Running => Some("cannot resume running coroutine"),
            Status::Normal => Some("cannot resume normal coroutine"),
        };
        if let Some(problem) = problem {
            return Ok(Err(Value::Str(self.heap.string(problem.as_bytes()))));
        }
        thread.status = Status::Running;
        let exec = std::mem::take(&mut thread.exec);
        if let Some(current) = self.current {
            self.heap.threads.get_mut(current).status = Status::Normal;
        }
        let caller = std::mem::replace(&mut self.x, exec);
        self.waiting.push((caller, self.current.replace(id)));
        self.native_depth += 1;

        let result = self.run_thread(args);

        self.native_depth -= 1;
        let (caller, outer) = self.waiting.pop().expect("pushed above");
        let exec = std::mem::replace(&mut self.x, caller);
        self.current = outer;
        if let Some(outer) = outer {
            self.heap.threads.get_mut(outer).status = Status::Running;
        }
        let thread = self.heap.threads.get_mut(id);
        let (status, outcome) = match result {
            Ok((Exit::Yield, values)) => (Status::Suspended, Ok(Ok(values))),
            Ok((Exit::Return, values)) => (Status::Dead, Ok(Ok(values))),
            Err(error) => {
                thread.error = Some(error.value);
                (Status::Dead, if error.fatal { Err(error) } else { Ok(Err(error.value)) })
            }
        };
        thread.status = status;
        thread.exec = exec;
        if status == Status::Dead {
            // Only the frames are of further use, for tracebacks.
            thread.exec.stack = Vec::new();
            thread.exec.top = 0;
        }
        outcome
    }

    fn run_thread(&mut self, args: &[Value]) -> Res<(Exit, Vec<Value>)> {
        let started = match self.x.frames.last() {
            None => {
                self.reserve_stack(1 + args.len())?;
                self.x.stack[1..=args.len()].copy_from_slice(args);
                self.call_value(0, args.len(), ANY, true)
            }
            Some(frame) => {
                // The arguments are what the pending `yield` returns.
                let dest = frame.dest;
                self.reserve_stack(dest + args.len())?;
                self.x.stack[dest..dest + args.len()].copy_from_slice(args);
                Ok(self.complete(args.len()))
            }
        };
        let exit = match self.settle(started, 0)? {
            Outcome::Boundary => Exit::Return,
            Outcome::Yield => Exit::Yield,
            _ => self.execute(0)?,
        };
        let values = match exit {
            Exit::Return => self.x.stack[0..self.x.top].to_vec(),
            Exit::Yield => std::mem::take(&mut self.results),
        };
        Ok((exit, values))
    }

    // -------------------------------------------------------- execution loop

    /// Runs the top frame until the boundary frame at index `floor` returns.
    fn execute(&mut self, floor: usize) -> Res<Exit> {
        loop {
            match self.run() {
                Ok(exit) => return Ok(exit),
                Err(error) => match self.settle(Err(error), floor)? {
                    Outcome::Boundary => return Ok(Exit::Return),
                    Outcome::Yield => return Ok(Exit::Yield),
                    _ => {}
                },
            }
        }
    }

    fn run(&mut self) -> Res<Exit> {
        'frame: loop {
            let index = self.x.frames.len() - 1;
            let frame = &self.x.frames[index];
            let base = frame.base;
            let mut pc = frame.pc;
            let proto = frame.proto.clone().expect("only script functions run here");
            let Value::Function(function) = frame.function else {
                unreachable!("script frames have a function");
            };
            macro_rules! reg {
                ($r:expr) => {
                    self.x.stack[base + $r as usize]
                };
            }
            macro_rules! constant {
                ($k:expr) => {
                    proto.constants[$k as usize]
                };
            }
            // Records the position before anything that can fail or call.
            macro_rules! save {
                () => {
                    self.x.frames[index].pc = pc
                };
            }
            loop {
                let op = proto.code[pc];
                pc += 1;
                match op {
                    Op::LoadNil { a, n } => {
                        let start = base + a as usize;
                        self.x.stack[start..start + n as usize].fill(Value::Nil);
                    }
                    Op::LoadBool { a, value } => reg!(a) = Value::Bool(value),
                    Op::LoadK { a, k } => reg!(a) = constant!(k),
                    Op::Move { a, b } => reg!(a) = reg!(b),
                    Op::NewCell { a } => {
                        let cell = self.heap.cell(reg!(a));
                        reg!(a) = Value::Cell(CellIdPublic(cell));
                    }
                    Op::GetCell { a, b } => reg!(a) = self.read_cell(reg!(b)),
                    Op::SetCell { a, b } => self.write_cell(reg!(a), reg!(b)),
                    Op::GetUpvalue { a, index } => reg!(a) = self.upvalue(function, index),
                    Op::GetUpvalueCell { a, index } => {
                        reg!(a) = self.read_cell(self.upvalue(function, index));
                    }
                    Op::SetUpvalueCell { index, b } => {
                        self.write_cell(self.upvalue(function, index), reg!(b));
                    }
                    Op::GetGlobal { a, k } => {
                        let env = self.env(function);
                        let key = constant!(k);
                        let value = self.raw_get(env, key);
                        reg!(a) = if value.is_nil() {
                            save!();
                            self.index(Value::Table(env), key)?
                        } else {
                            value
                        };
                    }
                    Op::SetGlobal { a, k } => {
                        save!();
                        let env = self.env(function);
                        self.set_index(Value::Table(env), constant!(k), reg!(a))?;
                    }
                    Op::GetField { a, b, k } => {
                        let (object, key) = (reg!(b), constant!(k));
                        if let Value::Table(id) = object {
                            let value = self.heap.tables.get(id).get(key);
                            if !value.is_nil() {
                                reg!(a) = value;
                                continue;
                            }
                        }
                        save!();
                        reg!(a) = self.index(object, key)?;
                    }
                    Op::GetIndex { a, b, c } => {
                        let (object, key) = (reg!(b), reg!(c));
                        if let Value::Table(id) = object {
                            let value = self.heap.tables.get(id).get(key);
                            if !value.is_nil() {
                                reg!(a) = value;
                                continue;
                            }
                        }
                        save!();
                        reg!(a) = self.index(object, key)?;
                    }
                    Op::SetField { a, b, k } => {
                        save!();
                        self.set_index(reg!(a), constant!(k), reg!(b))?;
                    }
                    Op::SetIndex { a, b, c } => {
                        save!();
                        self.set_index(reg!(a), reg!(b), reg!(c))?;
                    }
                    Op::Method { a, b, multi, k } => {
                        save!();
                        let object = reg!(b);
                        let method = if multi {
                            self.index_beside(object, constant!(k), base + a as usize + 2)?
                        } else {
                            self.index(object, constant!(k))?
                        };
                        reg!(a) = method;
                        reg!(a + 1) = object;
                    }
                    Op::Arith { op, a, b, c } => {
                        let (x, y) = (reg!(b), reg!(c));
                        if let (Value::Number(x), Value::Number(y)) = (x, y) {
                            reg!(a) = Value::Number(self.calculate(op, x, y));
                        } else {
                            save!();
                            reg!(a) = self.arith(op, x, y)?;
                        }
                    }
                    Op::ArithK { op, a, b, k } => {
                        let (x, y) = (reg!(b), constant!(k));
                        if let (Value::Number(x), Value::Number(y)) = (x, y) {
                            let result = match op {
                                Arith::Pow => {
                                    let result = power_by_constant(x, y);
                                    // For these, Luau multiplies or takes the root, as here.
                                    if ![2.0, 3.0, 0.5].contains(&y) {
                                        self.look_at_power(x, y, result);
                                    }
                                    result
                                }
                                _ => arithmetic(op, x, y),
                            };
                            reg!(a) = Value::Number(result);
                        } else {
                            save!();
                            reg!(a) = self.arith(op, x, y)?;
                        }
                    }
                    Op::Concat { a, b, n } => {
                        save!();
                        // Collecting only now lets go of what was in `a`.
                        reg!(a) = self.concat(base + b as usize, n as usize)?;
                        self.safepoint()?;
                    }
                    Op::ToString { a } => {
                        if !matches!(reg!(a), Value::Str(_)) {
                            save!();
                            let bytes = self.to_bytes(reg!(a))?;
                            reg!(a) = Value::Str(self.heap.string(&bytes));
                        }
                    }
                    Op::Not { a, b } => reg!(a) = Value::Bool(!reg!(b).is_truthy()),
                    Op::Neg { a, b } => {
                        reg!(a) = if let Value::Number(n) = reg!(b) {
                            Value::Number(-n)
                        } else {
                            save!();
                            self.negate(reg!(b))?
                        }
                    }
                    Op::Len { a, b } => {
                        save!();
                        reg!(a) = self.length(reg!(b))?;
                    }
                    Op::Jump { to } => pc = to as usize,
                    Op::Loop { to } => {
                        save!();
                        self.step()?;
                        pc = to as usize;
                    }
                    Op::JumpIf { a, to } => {
                        if reg!(a).is_truthy() {
                            pc = to as usize;
                        }
                    }
                    Op::JumpIfNot { a, to } => {
                        if !reg!(a).is_truthy() {
                            pc = to as usize;
                        }
                    }
                    Op::Compare { op, a, b, to } => {
                        let (x, y) = (reg!(a), reg!(b));
                        let holds = if let (Value::Number(x), Value::Number(y)) = (x, y) {
                            match op {
                                Cmp::Eq => x == y,
                                Cmp::Ne => x != y,
                                Cmp::Lt => x < y,
                                Cmp::Le => x <= y,
                                Cmp::Nlt => !(x < y),
                                Cmp::Nle => !(x <= y),
                            }
                        } else {
                            save!();
                            self.compare(op, x, y)?
                        };
                        if holds {
                            pc = to as usize;
                        }
                    }
                    Op::Call { a, args, results } => {
                        save!();
                        let at = base + a as usize;
                        let args = if args == MULTI { self.x.top - at - 1 } else { args as usize };
                        let results = if results == MULTI { ANY } else { i32::from(results) };
                        let mut outcome = self.call_value(at, args, results, false)?;
                        if let Outcome::Finalize = outcome {
                            outcome = self.run_callbacks()?;
                        }
                        match outcome {
                            Outcome::Enter => continue 'frame,
                            Outcome::Done | Outcome::Finalize => {}
                            Outcome::Boundary => return Ok(Exit::Return),
                            Outcome::Yield => return Ok(Exit::Yield),
                        }
                    }
                    Op::Return { a, n } => {
                        let from = base + a as usize;
                        let count = if n == MULTI { self.x.top - from } else { n as usize };
                        let dest = self.x.frames[index].dest;
                        if count == 1 {
                            self.x.stack[dest] = self.x.stack[from];
                        } else {
                            self.x.stack.copy_within(from..from + count, dest);
                        }
                        let mut outcome = self.complete(count);
                        if let Outcome::Finalize = outcome {
                            outcome = self.run_callbacks()?;
                        }
                        match outcome {
                            Outcome::Boundary => return Ok(Exit::Return),
                            Outcome::Yield => return Ok(Exit::Yield),
                            _ => continue 'frame,
                        }
                    }
                    Op::Closure { a, proto: child } => {
                        save!();
                        self.safepoint()?;
                        let child = proto.protos[child as usize].clone();
                        let env = self.env(function);
                        let upvalues = child
                            .captures
                            .iter()
                            .map(|capture| match capture {
                                Capture::Register(r) => reg!(*r),
                                Capture::Upvalue(index) => self.upvalue(function, *index),
                                Capture::This => Value::Nil,
                            })
                            .collect();
                        let itself = child.captures.iter().position(|c| matches!(c, Capture::This));
                        let id = self.heap.function(Function::Lua { proto: child, upvalues, env });
                        if let Some(slot) = itself {
                            if let Function::Lua { upvalues, .. } = self.heap.functions.get_mut(id) {
                                upvalues[slot] = Value::Function(id);
                            }
                        }
                        reg!(a) = Value::Function(id);
                    }
                    Op::Vararg { a, n } => {
                        let available = self.x.frames[index].varargs;
                        let from = base - available;
                        let to = base + a as usize;
                        let count = if n == MULTI { available } else { n as usize };
                        if n == MULTI {
                            save!();
                            self.reserve_stack(to + count)?;
                            self.x.top = to + count;
                        }
                        let copied = count.min(available);
                        self.x.stack.copy_within(from..from + copied, to);
                        self.x.stack[to + copied..to + count].fill(Value::Nil);
                    }
                    Op::NewTable { a, hash, array } => {
                        save!();
                        let table = Table::with_capacity(array as usize, hash as usize);
                        reg!(a) = Value::Table(self.heap.table(table));
                        self.safepoint()?;
                    }
                    Op::SetList { a, b, n, start } => {
                        let from = base + b as usize;
                        let count = if n == MULTI { self.x.top - from } else { n as usize };
                        let Value::Table(id) = reg!(a) else {
                            unreachable!("lists are stored to new tables");
                        };
                        let table = self.heap.tables.get_mut(id);
                        let values = &self.x.stack[from..from + count];
                        table.extend_list(start as usize, values);
                        self.heap.debt += count * 16;
                    }
                    Op::ForPrep { a, to } => {
                        save!();
                        let mut range = [0.0; 3];
                        // Checked in the order that Luau reports them.
                        for (offset, what) in [(0, "initial value"), (1, "limit"), (2, "step")] {
                            let value = reg!(a + offset);
                            let Some(n) = self.to_number(value) else {
                                let kind = self.describe_type(value);
                                return Err(
                                    self.engine_error(format!("invalid 'for' {what} (number expected, got {kind})"))
                                );
                            };
                            range[offset as usize] = n;
                            reg!(a + offset) = Value::Number(n);
                        }
                        reg!(a + 3) = Value::Number(range[0]);
                        if !in_range(range[0], range[1], range[2]) {
                            pc = to as usize;
                        }
                    }
                    Op::ForLoop { a, to } => {
                        if let (Value::Number(i), Value::Number(limit), Value::Number(step)) =
                            (reg!(a), reg!(a + 1), reg!(a + 2))
                        {
                            let next = i + step;
                            if in_range(next, limit, step) {
                                reg!(a) = Value::Number(next);
                                reg!(a + 3) = Value::Number(next);
                                if self.steps_left == 0 {
                                    save!();
                                }
                                self.step()?;
                                pc = to as usize;
                            }
                        }
                    }
                    Op::IterPrep { a } => {
                        save!();
                        self.prepare_iteration(base + a as usize)?;
                    }
                    Op::IterNext { a, n, to } => {
                        save!();
                        self.step()?;
                        let at = base + a as usize;
                        match self.next_in_table(at) {
                            Some(Some((key, value))) => {
                                self.x.stack[at + 3] = key;
                                if n > 1 {
                                    self.x.stack[at + 4] = value;
                                    self.x.stack[at + 5..at + 3 + (n as usize).max(2)].fill(Value::Nil);
                                }
                                pc = to as usize;
                            }
                            // Skips the `IterTest` that follows.
                            Some(None) => pc += 1,
                            None => {
                                self.x.stack.copy_within(at..at + 3, at + 3);
                                let mut outcome = self.call_value(at + 3, 2, i32::from(n), false)?;
                                if let Outcome::Finalize = outcome {
                                    outcome = self.run_callbacks()?;
                                }
                                match outcome {
                                    Outcome::Enter => continue 'frame,
                                    Outcome::Done | Outcome::Finalize => {}
                                    Outcome::Boundary => return Ok(Exit::Return),
                                    Outcome::Yield => return Ok(Exit::Yield),
                                }
                            }
                        }
                    }
                    Op::IterTest { a, to } => {
                        let first = reg!(a + 3);
                        if !first.is_nil() {
                            reg!(a + 2) = first;
                            pc = to as usize;
                        }
                    }
                }
            }
        }
    }

    #[inline]
    fn step(&mut self) -> Res<()> {
        match self.steps_left.checked_sub(1) {
            Some(left) => {
                self.steps_left = left;
                Ok(())
            }
            None => Err(self.out_of_steps()),
        }
    }

    /// Turns the values after `in` into an iterator. Tables become a walk that
    /// the loop does itself: `nil`, the table, and the position.
    fn prepare_iteration(&mut self, at: usize) -> Res<()> {
        let subject = self.x.stack[at];
        if self.closed {
            // "in t" and "in pairs(t)". Named fields come in an order that nobody can rely on.
            let is_pairs = self.pairs_step.map(Value::Function) == Some(subject);
            let list = if is_pairs { self.x.stack[at + 1] } else { subject };
            if matches!(list, Value::Table(id) if !self.heap.tables.get(id).is_list()) {
                self.doubt(Doubt::Unsure);
            }
        }
        match subject {
            Value::Function(id) => {
                let state = self.x.stack[at + 1];
                let start = self.x.stack[at + 2];
                if (Some(id) == self.pairs_step || Some(id) == self.next_function) && start.is_nil() {
                    if let Value::Table(_) = state {
                        self.x.stack[at] = Value::Nil;
                        self.x.stack[at + 2] = Value::Number(0.0);
                    }
                }
                return Ok(());
            }
            Value::Table(_) | Value::Userdata(_) => {
                let handler = self.metamethod(subject, self.names.iter);
                if !handler.is_nil() {
                    let results = self.call(handler, &[subject])?;
                    for offset in 0..3 {
                        self.x.stack[at + offset] = results.get(offset).copied().unwrap_or(Value::Nil);
                    }
                    if self.x.stack[at].is_nil() {
                        return Err(self.engine_error("attempt to call a nil value"));
                    }
                    return Ok(());
                }
                if !self.metamethod(subject, self.names.call).is_nil() {
                    return Ok(());
                }
                if let Value::Table(_) = subject {
                    self.x.stack[at] = Value::Nil;
                    self.x.stack[at + 1] = subject;
                    self.x.stack[at + 2] = Value::Number(0.0);
                    return Ok(());
                }
            }
            _ => {}
        }
        let kind = self.describe_type(subject);
        Err(self.engine_error(format!("attempt to iterate over a {kind} value")))
    }

    /// `None` if the loop has to call an iterator function.
    #[inline]
    fn next_in_table(&mut self, at: usize) -> Option<Option<(Value, Value)>> {
        let (Value::Table(id), Value::Number(position)) = (self.x.stack[at + 1], self.x.stack[at + 2]) else {
            return None;
        };
        match self.x.stack[at] {
            Value::Nil => {
                let found = self.heap.tables.get(id).entry_from(position as usize);
                Some(found.map(|(next, key, value)| {
                    self.x.stack[at + 2] = Value::Number(next as f64);
                    (key, value)
                }))
            }
            Value::Function(f) if Some(f) == self.ipairs_step => {
                let table = self.heap.tables.get(id);
                let value = table.get(Value::Number(position + 1.0));
                if value.is_nil() {
                    // `__index` may still provide it.
                    return if table.meta.is_some() { None } else { Some(None) };
                }
                self.x.stack[at + 2] = Value::Number(position + 1.0);
                Some(Some((Value::Number(position + 1.0), value)))
            }
            _ => None,
        }
    }

    fn read_cell(&self, cell: Value) -> Value {
        match cell {
            Value::Cell(id) => self.heap.cells.get(id.0).0,
            _ => unreachable!("the compiler tracks which registers hold cells"),
        }
    }

    fn write_cell(&mut self, cell: Value, value: Value) {
        match cell {
            Value::Cell(id) => self.heap.cells.get_mut(id.0).0 = value,
            _ => unreachable!("the compiler tracks which registers hold cells"),
        }
    }

    #[inline]
    fn upvalue(&self, function: FunctionId, index: u8) -> Value {
        match self.heap.functions.get(function) {
            Function::Lua { upvalues, .. } | Function::Native { upvalues, .. } => upvalues[index as usize],
        }
    }

    pub(crate) fn env(&self, function: FunctionId) -> TableId {
        match self.heap.functions.get(function) {
            Function::Lua { env, .. } => *env,
            Function::Native { .. } => self.globals,
        }
    }
}

impl Default for Vm {
    fn default() -> Self {
        Self::new()
    }
}

/// Up to here, a number can be every whole number.
pub(crate) const LARGEST_EXACT: f64 = 9_007_199_254_740_992.0;

fn in_range(i: f64, limit: f64, step: f64) -> bool {
    if step > 0.0 {
        i <= limit
    } else {
        limit <= i
    }
}

/// Every calculation of the interpreter and of its compiler is done here.
#[inline]
pub(crate) fn arithmetic(op: Arith, a: f64, b: f64) -> f64 {
    match op {
        Arith::Add => a + b,
        Arith::Sub => a - b,
        Arith::Mul => a * b,
        Arith::Div => a / b,
        Arith::FloorDiv => (a / b).floor(),
        // Not the exact remainder, which `a % b` is in Rust. This is how Luau defines it. When `a / b` is rounded or
        // infinite, the two are far apart.
        Arith::Mod => a - (a / b).floor() * b,
        Arith::Pow => a.powf(b),
    }
}

/// `a ^ exponent` for an exponent that the compiler knew. Luau takes shortcuts there, and they don't always give what
/// `powf` gives: the square root of minus infinity is NaN, but minus infinity to the power 0.5 is infinity.
fn power_by_constant(a: f64, exponent: f64) -> f64 {
    if exponent == 2.0 {
        a * a
    } else if exponent == 0.5 {
        a.sqrt()
    } else if exponent == 3.0 {
        a * a * a
    } else {
        a.powf(exponent)
    }
}
