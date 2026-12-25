//! Global functions.

use std::path::Path;

use super::set_native;
use crate::table::Table;
use crate::value::*;
use crate::vm::{Args, Res, Vm};

pub(super) fn install(vm: &mut Vm) {
    let functions: [(&'static str, NativeFn); 24] = [
        ("assert", assert),
        ("collectgarbage", collectgarbage),
        ("error", error),
        ("gcinfo", gcinfo),
        ("getfenv", getfenv),
        ("getmetatable", getmetatable),
        ("ipairs", ipairs),
        ("loadstring", loadstring),
        ("newproxy", newproxy),
        ("pairs", pairs),
        ("print", print),
        ("rawequal", rawequal),
        ("rawget", rawget),
        ("rawlen", rawlen),
        ("rawset", rawset),
        ("select", select),
        ("setfenv", setfenv),
        ("setmetatable", setmetatable),
        ("tonumber", tonumber),
        ("tostring", tostring),
        ("type", type_),
        ("typeof", type_of),
        ("unpack", super::table::unpack),
        ("warn", print),
    ];
    let globals = vm.globals;
    for (name, function) in functions {
        set_native(vm, globals, name, Native::Plain(function));
    }
    let next = set_native(vm, globals, "next", Native::Plain(next));
    vm.next_function = Some(next);
    set_native(vm, globals, "pcall", Native::Pcall);
    set_native(vm, globals, "xpcall", Native::Xpcall);
    let step = Function::Native { native: Native::Plain(ipairs_step), name: "ipairs", upvalues: Box::default() };
    vm.ipairs_step = Some(vm.heap.function(step));
    super::set(vm, globals, "_G", Value::Table(globals));
    let version = Value::Str(vm.heap.string(b"Luau"));
    super::set(vm, globals, "_VERSION", version);
}

fn assert(vm: &mut Vm, args: Args) -> Res<()> {
    if vm.check_any(args, 0)?.is_truthy() {
        for index in 0..args.count {
            vm.ret(vm.arg(args, index));
        }
        return Ok(());
    }
    let message = match vm.opt_str(args, 1)? {
        Some(id) => String::from_utf8_lossy(vm.heap.bytes(id)).into_owned(),
        None => "assertion failed!".into(),
    };
    Err(vm.error(message))
}

fn error(vm: &mut Vm, args: Args) -> Res<()> {
    let level = vm.opt_int(args, 1, 1)?;
    let mut value = vm.arg(args, 0);
    if let (Value::Str(id), 1..) = (value, level) {
        let mut text = vm.where_(level as usize).into_bytes();
        text.extend_from_slice(vm.heap.bytes(id));
        value = Value::Str(vm.heap.string(&text));
    }
    Err(vm.error_value(value))
}

fn collectgarbage(vm: &mut Vm, args: Args) -> Res<()> {
    let option = match vm.opt_str(args, 0)? {
        Some(id) => vm.heap.bytes(id).to_vec(),
        None => b"collect".to_vec(),
    };
    match option.as_slice() {
        b"collect" => {
            vm.collect();
            vm.ret_number(0);
        }
        b"step" => {
            vm.collect();
            vm.ret(Value::Bool(true));
        }
        b"count" => vm.ret_number((vm.heap.used() >> 10) as f64),
        b"isrunning" => vm.ret(Value::Bool(true)),
        b"stop" | b"restart" | b"setgoal" | b"setstepmul" | b"setstepsize" => vm.ret_number(0),
        other => {
            let message = format!("invalid option '{}'", String::from_utf8_lossy(other));
            return Err(vm.arg_error(0, &message));
        }
    }
    Ok(())
}

fn gcinfo(vm: &mut Vm, _: Args) -> Res<()> {
    vm.ret_number((vm.heap.used() >> 10) as f64);
    Ok(())
}

/// The function that `getfenv` and `setfenv` are about.
fn env_subject(vm: &mut Vm, args: Args) -> Res<Option<FunctionId>> {
    if let Value::Function(id) = vm.arg(args, 0) {
        return Ok(Some(id));
    }
    let level = vm.opt_int(args, 0, 1)?;
    if level < 0 {
        return Err(vm.arg_error(0, "level must be non-negative"));
    }
    if level == 0 {
        return Ok(None);
    }
    match Vm::frame_info(&vm.x, level as usize) {
        Some((Value::Function(id), _)) => Ok(Some(id)),
        _ => Err(vm.arg_error(0, "invalid level")),
    }
}

fn getfenv(vm: &mut Vm, args: Args) -> Res<()> {
    let env = match env_subject(vm, args)? {
        Some(function) => vm.env(function),
        None => vm.globals,
    };
    vm.ret(Value::Table(env));
    Ok(())
}

fn setfenv(vm: &mut Vm, args: Args) -> Res<()> {
    let new_env = vm.check_table(args, 1)?;
    let subject = env_subject(vm, args)?;
    let Some(function) = subject else {
        vm.globals = new_env;
        return Ok(());
    };
    match vm.heap.functions.get_mut(function) {
        Function::Lua { env, .. } => *env = new_env,
        Function::Native { .. } => {
            return Err(vm.error("'setfenv' cannot change environment of given object"));
        }
    }
    vm.ret(Value::Function(function));
    Ok(())
}

fn getmetatable(vm: &mut Vm, args: Args) -> Res<()> {
    let value = vm.check_any(args, 0)?;
    let Some(meta) = vm.metatable(value) else {
        vm.ret(Value::Nil);
        return Ok(());
    };
    let protected = vm.raw_get(meta, Value::Str(vm.names.metatable));
    vm.ret(if protected.is_nil() { Value::Table(meta) } else { protected });
    Ok(())
}

fn setmetatable(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let meta = match vm.arg(args, 1) {
        Value::Table(id) => Some(id),
        Value::Nil if args.count > 1 => None,
        _ => return Err(vm.type_error(args, 1, "nil or table")),
    };
    if !vm.metamethod(Value::Table(table), vm.names.metatable).is_nil() {
        return Err(vm.error("cannot change a protected metatable"));
    }
    let object = vm.heap.tables.get_mut(table);
    if object.readonly {
        return Err(vm.error("attempt to modify a readonly table"));
    }
    object.meta = meta;
    vm.ret(Value::Table(table));
    Ok(())
}

fn newproxy(vm: &mut Vm, args: Args) -> Res<()> {
    let wants_meta = match vm.arg(args, 0) {
        Value::Nil => false,
        Value::Bool(b) => b,
        _ => return Err(vm.type_error(args, 0, "nil or boolean")),
    };
    let meta = wants_meta.then(|| vm.heap.table(Table::default()));
    let proxy = vm.heap.proxy(meta);
    vm.ret(Value::Userdata(proxy));
    Ok(())
}

pub(super) fn next(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let key = vm.arg(args, 1);
    let table = vm.heap.tables.get(table);
    let Ok(position) = table.position_after(key) else {
        return Err(vm.error("invalid key to 'next'"));
    };
    match table.entry_from(position) {
        Some((_, key, value)) => {
            vm.ret(key);
            vm.ret(value);
        }
        None => vm.ret(Value::Nil),
    }
    Ok(())
}

fn pairs(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_any(args, 0)?;
    if !matches!(table, Value::Table(_)) {
        return Err(vm.type_error(args, 0, "table"));
    }
    let next = vm.next_function.map_or(Value::Nil, Value::Function);
    vm.ret(next);
    vm.ret(table);
    vm.ret(Value::Nil);
    Ok(())
}

fn ipairs(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_any(args, 0)?;
    if !matches!(table, Value::Table(_) | Value::Userdata(_)) {
        return Err(vm.type_error(args, 0, "table"));
    }
    let step = vm.ipairs_step.map_or(Value::Nil, Value::Function);
    vm.ret(step);
    vm.ret(table);
    vm.ret_number(0);
    Ok(())
}

fn ipairs_step(vm: &mut Vm, args: Args) -> Res<()> {
    let index = vm.check_number(args, 1)? + 1.0;
    let value = vm.index(vm.arg(args, 0), Value::Number(index))?;
    if value.is_nil() {
        vm.ret(Value::Nil);
    } else {
        vm.ret_number(index);
        vm.ret(value);
    }
    Ok(())
}

fn print(vm: &mut Vm, args: Args) -> Res<()> {
    let mut line = Vec::new();
    for index in 0..args.count {
        if index > 0 {
            line.push(b'\t');
        }
        line.extend(vm.to_bytes(vm.arg(args, index))?);
    }
    line.push(b'\n');
    vm.print(&line);
    Ok(())
}

fn rawequal(vm: &mut Vm, args: Args) -> Res<()> {
    let equal = vm.check_any(args, 0)? == vm.check_any(args, 1)?;
    vm.ret(Value::Bool(equal));
    Ok(())
}

fn rawget(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let key = vm.check_any(args, 1)?;
    vm.ret(vm.raw_get(table, key));
    Ok(())
}

fn rawset(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let key = vm.check_any(args, 1)?;
    let value = vm.check_any(args, 2)?;
    vm.checked_raw_set(table, key, value)?;
    vm.ret(Value::Table(table));
    Ok(())
}

fn rawlen(vm: &mut Vm, args: Args) -> Res<()> {
    let length = match vm.arg(args, 0) {
        Value::Table(id) => vm.heap.tables.get(id).len(),
        Value::Str(id) => vm.heap.bytes(id).len(),
        _ => return Err(vm.type_error(args, 0, "table or string")),
    };
    vm.ret_number(length as f64);
    Ok(())
}

fn select(vm: &mut Vm, args: Args) -> Res<()> {
    if let Value::Str(id) = vm.arg(args, 0) {
        if vm.heap.bytes(id).starts_with(b"#") {
            vm.ret_number(args.count as f64 - 1.0);
            return Ok(());
        }
    }
    let index = i64::from(vm.check_int(args, 0)?);
    let count = args.count as i64;
    let start = if index < 0 { count + index } else { index };
    if start < 1 {
        return Err(vm.arg_error(0, "index out of range"));
    }
    for at in start.min(count)..count {
        vm.ret(vm.arg(args, at as usize));
    }
    Ok(())
}

fn tonumber(vm: &mut Vm, args: Args) -> Res<()> {
    let base = vm.opt_int(args, 1, 10)?;
    if base == 10 {
        let value = vm.check_any(args, 0)?;
        let result = vm.to_number(value).map_or(Value::Nil, Value::Number);
        vm.ret(result);
        return Ok(());
    }
    let text = vm.check_str(args, 0)?;
    if !(2..=36).contains(&base) {
        return Err(vm.arg_error(1, "base out of range"));
    }
    let text = String::from_utf8_lossy(vm.heap.bytes(text)).trim().to_ascii_lowercase();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(&text)),
    };
    let digits = if base == 16 { digits.strip_prefix("0x").unwrap_or(digits) } else { digits };
    let valid = !digits.is_empty() && digits.chars().all(|c| c.is_digit(base as u32));
    let value = valid.then(|| {
        let n = u64::from_str_radix(digits, base as u32).unwrap_or(u64::MAX);
        // Like C's strtoull, which wraps negative numbers around.
        (if negative { n.wrapping_neg() } else { n }) as f64
    });
    vm.ret(value.map_or(Value::Nil, Value::Number));
    Ok(())
}

fn tostring(vm: &mut Vm, args: Args) -> Res<()> {
    let value = vm.check_any(args, 0)?;
    let text = vm.to_bytes(value)?;
    vm.ret_str(&text);
    Ok(())
}

fn type_(vm: &mut Vm, args: Args) -> Res<()> {
    let name = vm.check_any(args, 0)?.type_name();
    vm.ret_str(name.as_bytes());
    Ok(())
}

fn type_of(vm: &mut Vm, args: Args) -> Res<()> {
    let value = vm.check_any(args, 0)?;
    let name = vm.describe_type(value);
    vm.ret_str(name.as_bytes());
    Ok(())
}

fn loadstring(vm: &mut Vm, args: Args) -> Res<()> {
    let source = vm.check_str(args, 0)?;
    let source = vm.heap.bytes(source).to_vec();
    let name = match vm.opt_str(args, 1)? {
        Some(id) => vm.heap.bytes(id).to_vec(),
        None => source.clone(),
    };
    let name = chunk_name(&String::from_utf8_lossy(&name));
    match vm.load(&source, &name) {
        Ok(function) => vm.ret(function),
        Err(errors) => {
            let lines = crate::diag::LineMap::new(&source);
            let message = match errors.first() {
                Some(first) => format!("{name}:{}: {}", lines.line(first.span.start), first.message),
                None => format!("{name}: could not be compiled"),
            };
            vm.ret(Value::Nil);
            vm.ret_str(message.as_bytes());
        }
    }
    Ok(())
}

/// How messages show the name given to `loadstring`.
fn chunk_name(name: &str) -> String {
    if let Some(exact) = name.strip_prefix('=') {
        return exact.chars().take(255).collect();
    }
    if let Some(path) = name.strip_prefix('@') {
        // The end of a path tells more than its start.
        let length = path.chars().count();
        return if length < 256 {
            path.into()
        } else {
            format!("...{}", path.chars().skip(length - 252).collect::<String>())
        };
    }
    let line = name.split(['\n', '\r']).next().unwrap_or_default();
    let short: String = line.chars().take(241).collect();
    if short.len() < name.len() {
        format!("[string \"{short}...\"]")
    } else {
        format!("[string \"{name}\"]")
    }
}

/// Adds a `require` that loads files relative to the script that calls it.
/// Not installed by default, since it reads the file system.
pub fn enable_require(vm: &mut Vm) {
    let cache = vm.heap.table(Table::default());
    let function =
        Function::Native { native: Native::Plain(require), name: "require", upvalues: Box::new([Value::Table(cache)]) };
    let id = vm.heap.function(function);
    super::set(vm, vm.globals, "require", Value::Function(id));
}

fn require(vm: &mut Vm, args: Args) -> Res<()> {
    let name = vm.check_str(args, 0)?;
    let name = String::from_utf8_lossy(vm.heap.bytes(name)).into_owned();
    let cache = match vm.callee().map(|id| vm.heap.functions.get(id)) {
        Some(Function::Native { upvalues, .. }) => match upvalues.first() {
            Some(Value::Table(id)) => *id,
            _ => return Err(vm.error("require is not set up")),
        },
        _ => return Err(vm.error("require is not set up")),
    };
    let caller = Vm::trace(&vm.x, 1).into_iter().next().map(|t| t.source).unwrap_or_default();
    let folder = Path::new(&caller).parent().unwrap_or(Path::new("."));
    let wanted = folder.join(&name);
    let candidates = [
        wanted.clone(),
        wanted.with_added_extension("luau"),
        wanted.with_added_extension("lua"),
        wanted.join("init.luau"),
        wanted.join("init.lua"),
    ];
    let Some(path) = candidates.iter().find(|p| p.is_file()).and_then(|p| p.canonicalize().ok()) else {
        return Err(vm.error(format!("could not find module '{name}'")));
    };
    let shown = path.to_string_lossy().into_owned();
    let key = Value::Str(vm.heap.string(shown.as_bytes()));
    match vm.raw_get(cache, key) {
        Value::Nil => {}
        Value::Bool(false) => return Err(vm.error(format!("module '{name}' requires itself"))),
        value => {
            vm.ret(value);
            return Ok(());
        }
    }
    let source = match std::fs::read(&path) {
        Ok(source) => source,
        Err(error) => return Err(vm.error(format!("could not read module '{name}': {error}"))),
    };
    let function = match vm.load(&source, &shown) {
        Ok(function) => function,
        Err(errors) => {
            let lines = crate::diag::LineMap::new(&source);
            let first = errors.first().map(|e| format!("{shown}:{}: {}", lines.line(e.span.start), e.message));
            return Err(vm.error(first.unwrap_or_default()));
        }
    };
    vm.raw_set(cache, key, Value::Bool(false));
    let result = vm.call(function, &[]);
    vm.raw_set(cache, key, Value::Nil);
    match result?.as_slice() {
        [Value::Nil] | [] => Err(vm.error(format!("module '{name}' must return a value"))),
        [value] => {
            vm.raw_set(cache, key, *value);
            vm.ret(*value);
            Ok(())
        }
        _ => Err(vm.error(format!("module '{name}' must return a single value"))),
    }
}
