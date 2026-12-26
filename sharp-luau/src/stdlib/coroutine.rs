use super::{library, set_native};
use crate::value::*;
use crate::vm::{Args, Finalization, Res, Vm};

pub(super) fn install(vm: &mut Vm) {
    let table = library(
        vm,
        "coroutine",
        &[
            ("close", close),
            ("create", create),
            ("finally", finally),
            ("isyieldable", isyieldable),
            ("resume", resume),
            ("running", running),
            ("status", status),
            ("wrap", wrap),
        ],
    );
    set_native(vm, table, "yield", Native::Yield);
}

fn check_thread(vm: &mut Vm, args: Args) -> Res<ThreadId> {
    match vm.arg(args, 0) {
        Value::Thread(id) => Ok(id),
        _ => Err(vm.type_error(args, 0, "thread")),
    }
}

fn create(vm: &mut Vm, args: Args) -> Res<()> {
    let function = vm.check_function(args, 0)?;
    let thread = vm.new_thread(function);
    vm.ret(Value::Thread(thread));
    Ok(())
}

fn resume(vm: &mut Vm, args: Args) -> Res<()> {
    let thread = check_thread(vm, args)?;
    let values = vm.args(args)[1..].to_vec();
    let result = vm.resume(thread, &values)?;
    if vm.heap.threads.get(thread).status == Status::Dead {
        let waits = match &result {
            Ok(values) => finalizes(vm, thread, true, "finished", values),
            Err(error) => finalizes(vm, thread, false, "error", &[*error]),
        };
        if waits {
            return Ok(());
        }
    }
    match result {
        Ok(values) if !vm.can_return(values.len() as i64 + 1) => return Err(vm.error("too many results to resume")),
        Ok(values) => {
            vm.ret(Value::Bool(true));
            values.into_iter().for_each(|v| vm.ret(v));
        }
        Err(error) => {
            vm.ret(Value::Bool(false));
            vm.ret(error);
        }
    }
    Ok(())
}

fn wrap(vm: &mut Vm, args: Args) -> Res<()> {
    let function = vm.check_function(args, 0)?;
    let thread = Value::Thread(vm.new_thread(function));
    let wrapper = Function::Native { native: Native::Plain(resume_wrapped), name: "", upvalues: Box::new([thread]) };
    let wrapper = vm.heap.function(wrapper);
    vm.ret(Value::Function(wrapper));
    Ok(())
}

fn resume_wrapped(vm: &mut Vm, args: Args) -> Res<()> {
    let upvalue = vm.callee().and_then(|id| match vm.heap.functions.get(id) {
        Function::Native { upvalues, .. } => upvalues.first().copied(),
        Function::Lua { .. } => None,
    });
    let Some(Value::Thread(thread)) = upvalue else {
        return Err(vm.error("not a wrapped coroutine"));
    };
    let values = vm.args(args).to_vec();
    let result = vm.resume(thread, &values)?;
    let state = vm.heap.threads.get_mut(thread);
    if state.status == Status::Dead && !std::mem::take(&mut state.finalizers).is_empty() {
        return Err(vm.error("cannot run finalizers from a wrapped coroutine"));
    }
    match result {
        Ok(values) if !vm.can_return(values.len() as i64 + 1) => Err(vm.error("too many results to resume")),
        Ok(values) => {
            values.into_iter().for_each(|v| vm.ret(v));
            Ok(())
        }
        // Like all of Luau's functions that want a text, this takes a number for one.
        Err(value @ (Value::Str(_) | Value::Number(_))) => {
            let mut text = vm.where_(1).into_bytes();
            text.extend_from_slice(&vm.to_bytes(value)?);
            let id = vm.heap.string(&text);
            Err(vm.error_value(Value::Str(id)))
        }
        Err(value) => Err(vm.error_value(value)),
    }
}

fn status(vm: &mut Vm, args: Args) -> Res<()> {
    let thread = check_thread(vm, args)?;
    let name = status_name(vm.heap.threads.get(thread).status);
    vm.ret_str(name.as_bytes());
    Ok(())
}

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Suspended => "suspended",
        Status::Running => "running",
        Status::Normal => "normal",
        Status::Dead => "dead",
    }
}

fn running(vm: &mut Vm, _: Args) -> Res<()> {
    vm.ret(vm.current.map_or(Value::Nil, Value::Thread));
    Ok(())
}

fn isyieldable(vm: &mut Vm, _: Args) -> Res<()> {
    vm.ret(Value::Bool(vm.is_yieldable()));
    Ok(())
}

fn close(vm: &mut Vm, args: Args) -> Res<()> {
    let id = check_thread(vm, args)?;
    let thread = vm.heap.threads.get_mut(id);
    if !matches!(thread.status, Status::Suspended | Status::Dead) {
        let name = status_name(thread.status);
        return Err(vm.error(format!("cannot close {name} coroutine")));
    }
    thread.status = Status::Dead;
    thread.exec = Default::default();
    let error = match thread.error.take() {
        Some(error) => Some(error),
        None if finalizes(vm, id, true, "cancelled", &[]) => return Ok(()),
        None => None,
    };
    vm.ret(Value::Bool(error.is_none()));
    if let Some(error) = error {
        vm.ret(error);
    }
    Ok(())
}

fn finally(vm: &mut Vm, args: Args) -> Res<()> {
    let id = check_thread(vm, args)?;
    let callback = vm.arg(args, 1);
    if callback == Value::Nil {
        return Err(vm.error("missing argument #2"));
    }
    let thread = vm.heap.threads.get_mut(id);
    if thread.status == Status::Dead {
        return Err(vm.engine_error("cannot register a finalizer on dead coroutine"));
    }
    thread.finalizers.push(callback);
    Ok(())
}

/// Takes the callbacks of a coroutine that has ended. If there are any, they run before the results are given back.
fn finalizes(vm: &mut Vm, id: ThreadId, succeeded: bool, ending: &'static str, results: &[Value]) -> bool {
    let callbacks = std::mem::take(&mut vm.heap.threads.get_mut(id).finalizers);
    if callbacks.is_empty() {
        return false;
    }
    vm.finalization = Some(Finalization { succeeded, ending, results: results.to_vec(), callbacks });
    true
}
