use super::library;
use crate::value::*;
use crate::vm::{c_text, Args, Res, TraceEntry, Vm};

pub(super) fn install(vm: &mut Vm) {
    library(vm, "debug", &[("info", info), ("traceback", traceback)]);
}

/// Handles the optional coroutine argument that both functions start with.
fn subject(vm: &Vm, args: Args) -> (Option<ThreadId>, usize) {
    match vm.arg(args, 0) {
        Value::Thread(id) if Some(id) != vm.current => (Some(id), 1),
        Value::Thread(_) => (None, 1),
        _ => (None, 0),
    }
}

fn info(vm: &mut Vm, args: Args) -> Res<()> {
    let (thread, skip) = subject(vm, args);
    let found = match vm.arg(args, skip) {
        Value::Number(level) => {
            if level < 0.0 {
                return Err(vm.arg_error(skip, "level can't be negative"));
            }
            let exec = match thread {
                Some(id) => &vm.heap.threads.get(id).exec,
                None => &vm.x,
            };
            Vm::frame_info(exec, level as usize)
        }
        function @ Value::Function(_) if skip == 0 => Some((function, 0)),
        _ => return Err(vm.arg_error(skip, "function or level expected")),
    };
    let options = vm.check_str(args, skip + 1)?;
    let options = vm.heap.bytes(options).to_vec();
    let Some((Value::Function(id), line)) = found else {
        return Ok(());
    };
    let is_function = matches!(vm.arg(args, skip), Value::Function(_));
    let (source, name, params, vararg, defined) = match vm.heap.functions.get(id) {
        Function::Lua { proto, .. } => (
            proto.source.name.clone(),
            proto.name.as_ref().map_or(String::new(), |n| n.to_string()),
            proto.params,
            proto.is_vararg,
            proto.line_defined() as i32,
        ),
        Function::Native { name, .. } => ("[C]".into(), (*name).into(), 0, true, -1),
    };
    let line = if is_function || defined < 0 { defined } else { line as i32 };
    let mut results = Vec::new();
    for (index, option) in options.iter().enumerate() {
        if options[..index].contains(option) {
            return Err(vm.arg_error(skip + 1, "duplicate option"));
        }
        match option {
            b's' => results.push(Value::Str(vm.heap.string(source.as_bytes()))),
            b'l' => results.push(Value::Number(f64::from(line))),
            b'n' => results.push(Value::Str(vm.heap.string(name.as_bytes()))),
            b'f' => results.push(Value::Function(id)),
            b'a' => results.extend([Value::Number(f64::from(params)), Value::Bool(vararg)]),
            _ => return Err(vm.arg_error(skip + 1, "invalid option")),
        }
    }
    results.into_iter().for_each(|v| vm.ret(v));
    Ok(())
}

pub(crate) fn describe(trace: &[TraceEntry]) -> String {
    let mut out = String::new();
    for entry in trace {
        out += &format!("{}:{}", entry.source, entry.line);
        if let Some(name) = &entry.function {
            out += &format!(" function {name}");
        }
        out.push('\n');
    }
    out
}

fn traceback(vm: &mut Vm, args: Args) -> Res<()> {
    let (thread, skip) = subject(vm, args);
    let message = vm.opt_str(args, skip)?;
    let level = vm.opt_int(args, skip + 1, if thread.is_some() { 0 } else { 1 })?;
    if level < 0 {
        return Err(vm.arg_error(skip + 1, "level can't be negative"));
    }
    let mut out = Vec::new();
    if let Some(id) = message {
        out.extend_from_slice(c_text(vm.heap.bytes(id)));
        out.push(b'\n');
    }
    let trace = match thread {
        Some(id) => Vm::trace(&vm.heap.threads.get(id).exec, level as usize),
        None => Vm::trace(&vm.x, level as usize),
    };
    out.extend(describe(&trace).into_bytes());
    vm.ret_str(&out);
    Ok(())
}
