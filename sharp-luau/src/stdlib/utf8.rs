use super::{library, set};
use crate::lexer::push_utf8;
use crate::value::*;
use crate::vm::{Args, Res, Vm};

pub(super) fn install(vm: &mut Vm) {
    let table = library(
        vm,
        "utf8",
        &[("char", char_), ("codepoint", codepoint), ("codes", codes), ("len", len), ("offset", offset)],
    );
    let pattern = Value::Str(vm.heap.string(b"[\0-\x7F\xC2-\xF4][\x80-\xBF]*"));
    set(vm, table, "charpattern", pattern);
}

/// A position that counts from the end if it is negative.
fn position(position: i32, length: usize) -> i64 {
    let position = i64::from(position);
    if position >= 0 {
        position
    } else {
        (length as i64 + position + 1).max(0)
    }
}

/// Reads the character at the start of `bytes`: its code and its length.
fn decode(bytes: &[u8]) -> Option<(u32, usize)> {
    let size = match *bytes.first()? {
        0..=0x7f => 1,
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return None,
    };
    let text = std::str::from_utf8(bytes.get(..size)?).ok()?;
    text.chars().next().map(|c| (c as u32, size))
}

fn is_continuation(bytes: &[u8], at: i64) -> bool {
    usize::try_from(at).ok().and_then(|at| bytes.get(at)).is_some_and(|b| b & 0xc0 == 0x80)
}

fn len(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let size = vm.heap.bytes(text).len();
    let start = position(vm.opt_int(args, 1, 1)?, size) - 1;
    let end = position(vm.opt_int(args, 2, -1)?, size) - 1;
    if start < 0 || start > size as i64 {
        return Err(vm.arg_error(1, "initial position out of string"));
    }
    if end >= size as i64 {
        return Err(vm.arg_error(2, "final position out of string"));
    }
    let bytes = vm.heap.bytes(text);
    let mut at = start as usize;
    let mut count = 0;
    while at as i64 <= end {
        let Some((_, size)) = decode(&bytes[at..]) else {
            vm.ret(Value::Nil);
            vm.ret_number(at as f64 + 1.0);
            return Ok(());
        };
        at += size;
        count += 1;
    }
    vm.ret_number(count);
    Ok(())
}

fn codepoint(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let size = vm.heap.bytes(text).len();
    let start = position(vm.opt_int(args, 1, 1)?, size);
    let end = position(vm.opt_int(args, 2, start as i32)?, size);
    if start < 1 {
        return Err(vm.arg_error(1, "out of range"));
    }
    if end > size as i64 {
        return Err(vm.arg_error(2, "out of range"));
    }
    if !vm.can_return(end - start + 1) {
        return Err(vm.error("string slice too long"));
    }
    let mut at = start as usize - 1;
    let mut found = Vec::new();
    while (at as i64) < end {
        let Some((code, size)) = decode(&vm.heap.bytes(text)[at..]) else {
            return Err(vm.error("invalid UTF-8 code"));
        };
        found.push(code);
        at += size;
    }
    found.into_iter().for_each(|code| vm.ret_number(code));
    Ok(())
}

fn char_(vm: &mut Vm, args: Args) -> Res<()> {
    let mut out = Vec::new();
    for index in 0..args.count {
        let code = vm.check_int(args, index)?;
        if !(0..=0x10_ffff).contains(&code) {
            return Err(vm.arg_error(index, "value out of range"));
        }
        push_utf8(&mut out, code as u32);
    }
    vm.ret_str(&out);
    Ok(())
}

fn offset(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let mut n = vm.check_int(args, 1)?;
    let size = vm.heap.bytes(text).len();
    let default = if n >= 0 { 1 } else { size as i32 + 1 };
    let mut at = position(vm.opt_int(args, 2, default)?, size) - 1;
    if at < 0 || at > size as i64 {
        return Err(vm.arg_error(2, "position out of range"));
    }
    let bytes = vm.heap.bytes(text);
    if n == 0 {
        while at > 0 && is_continuation(bytes, at) {
            at -= 1;
        }
    } else if is_continuation(bytes, at) {
        return Err(vm.error("initial position is a continuation byte"));
    } else if n < 0 {
        while n < 0 && at > 0 {
            at -= 1;
            while at > 0 && is_continuation(bytes, at) {
                at -= 1;
            }
            n += 1;
        }
    } else {
        n -= 1;
        while n > 0 && at < size as i64 {
            at += 1;
            while is_continuation(bytes, at) {
                at += 1;
            }
            n -= 1;
        }
    }
    vm.ret(if n == 0 { Value::Number(at as f64 + 1.0) } else { Value::Nil });
    Ok(())
}

fn codes(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let step = Function::Native { native: Native::Plain(next_code), name: "codes", upvalues: Box::default() };
    let step = vm.heap.function(step);
    vm.ret(Value::Function(step));
    vm.ret(Value::Str(text));
    vm.ret_number(0);
    Ok(())
}

fn next_code(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let mut at = vm.to_number(vm.arg(args, 1)).map_or(0, |n| n as i64) - 1;
    let bytes = vm.heap.bytes(text);
    if at < 0 {
        at = 0;
    } else {
        at += 1;
        while is_continuation(bytes, at) {
            at += 1;
        }
    }
    if at >= bytes.len() as i64 {
        return Ok(());
    }
    match decode(&bytes[at as usize..]) {
        Some((code, size)) if !is_continuation(bytes, at + size as i64) => {
            vm.ret_number(at as f64 + 1.0);
            vm.ret_number(code);
            Ok(())
        }
        _ => Err(vm.error("invalid UTF-8 code")),
    }
}
