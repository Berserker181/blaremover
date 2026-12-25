use super::pattern::{find_plain, is_plain, Capture, Failure, Matcher};
use super::{format, library, pack, set};
use crate::number;
use crate::table::Table;
use crate::value::*;
use crate::vm::{Args, LuaError, Res, Vm};

/// The largest string that can be made.
const MAX_LENGTH: usize = 1 << 30;

pub(super) fn install(vm: &mut Vm) {
    let table = library(
        vm,
        "string",
        &[
            ("byte", byte),
            ("char", char_),
            ("find", find),
            ("format", format::format),
            ("gmatch", gmatch),
            ("gsub", gsub),
            ("len", len),
            ("lower", lower),
            ("match", match_),
            ("pack", pack::pack),
            ("packsize", pack::packsize),
            ("rep", rep),
            ("reverse", reverse),
            ("split", split),
            ("sub", sub),
            ("unpack", pack::unpack),
            ("upper", upper),
        ],
    );
    let meta = vm.heap.table(Table::default());
    set(vm, meta, "__index", Value::Table(table));
    vm.heap.tables.get_mut(meta).readonly = true;
    vm.string_meta = Some(meta);
}

/// A position that counts from the end if it is negative.
pub(super) fn position(position: i32, length: usize) -> i64 {
    let position = i64::from(position);
    if position < 0 {
        (length as i64 + position + 1).max(0)
    } else {
        position
    }
}

fn len(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    vm.ret_number(vm.heap.bytes(text).len() as f64);
    Ok(())
}

fn sub(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let length = vm.heap.bytes(text).len();
    let start = position(vm.check_int(args, 1)?, length).max(1) as usize;
    let end = position(vm.opt_int(args, 2, -1)?, length).min(length as i64) as usize;
    if start == 1 && end == length {
        vm.ret(Value::Str(text));
        return Ok(());
    }
    let part = vm.heap.bytes(text).get(start - 1..end).unwrap_or_default().to_vec();
    vm.ret_str(&part);
    Ok(())
}

fn mapped(vm: &mut Vm, args: Args, change: fn(&mut [u8])) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let mut bytes = vm.heap.bytes(text).to_vec();
    change(&mut bytes);
    vm.ret_str(&bytes);
    Ok(())
}

fn lower(vm: &mut Vm, args: Args) -> Res<()> {
    mapped(vm, args, <[u8]>::make_ascii_lowercase)
}

fn upper(vm: &mut Vm, args: Args) -> Res<()> {
    mapped(vm, args, <[u8]>::make_ascii_uppercase)
}

fn reverse(vm: &mut Vm, args: Args) -> Res<()> {
    mapped(vm, args, <[u8]>::reverse)
}

fn rep(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let count = vm.check_int(args, 1)?.max(0) as usize;
    let length = vm.heap.bytes(text).len();
    if length.saturating_mul(count) > MAX_LENGTH {
        return Err(vm.error("resulting string too large"));
    }
    vm.check_allocation(length * count)?;
    let result = vm.heap.bytes(text).repeat(count);
    vm.ret_str(&result);
    Ok(())
}

fn byte(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let length = vm.heap.bytes(text).len();
    let start = position(vm.opt_int(args, 1, 1)?, length);
    let end = position(vm.opt_int(args, 2, start as i32)?, length).min(length as i64);
    if !vm.can_return(end - start.max(1) + 1) {
        return Err(vm.error("string slice too long"));
    }
    for index in start.max(1)..=end {
        vm.ret_number(vm.heap.bytes(text)[index as usize - 1]);
    }
    Ok(())
}

fn char_(vm: &mut Vm, args: Args) -> Res<()> {
    let mut out = Vec::with_capacity(args.count);
    for index in 0..args.count {
        match u8::try_from(vm.check_int(args, index)?) {
            Ok(byte) => out.push(byte),
            Err(_) => return Err(vm.arg_error(index, "invalid value")),
        }
    }
    vm.ret_str(&out);
    Ok(())
}

fn split(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let separator = vm.opt_str(args, 1)?;
    let text = vm.heap.bytes(text).to_vec();
    let separator = separator.map_or(b",".to_vec(), |id| vm.heap.bytes(id).to_vec());
    let mut parts = Vec::new();
    if separator.is_empty() {
        for byte in &text {
            parts.push(Value::Str(vm.heap.string(&[*byte])));
        }
    } else {
        let mut rest = text.as_slice();
        while let Some(at) = find_plain(rest, &separator) {
            parts.push(Value::Str(vm.heap.string(&rest[..at])));
            rest = &rest[at + separator.len()..];
        }
        parts.push(Value::Str(vm.heap.string(rest)));
    }
    let table = vm.heap.table(Table::from_array(parts));
    vm.ret(Value::Table(table));
    Ok(())
}

// ----------------------------------------------------------------- patterns

fn failed(vm: &mut Vm, failure: Failure) -> Box<LuaError> {
    match failure {
        Failure::Pattern(message) => vm.error(message),
        Failure::Budget => vm.out_of_steps(),
    }
}

/// The captures of a match, copied out of the matched string.
enum Copied {
    Text(Vec<u8>),
    Position(usize),
}

impl Copied {
    fn into_value(self, vm: &mut Vm) -> Value {
        match self {
            Copied::Text(bytes) => Value::Str(vm.heap.string(&bytes)),
            Copied::Position(at) => Value::Number(at as f64),
        }
    }
}

impl From<Capture<'_>> for Copied {
    fn from(capture: Capture) -> Self {
        match capture {
            Capture::Text(text) => Copied::Text(text.to_vec()),
            Capture::Position(at) => Copied::Position(at),
        }
    }
}

struct Found {
    start: usize,
    end: usize,
    captures: Vec<Copied>,
}

/// Finds the first match at or after `start`. `whole` adds the match itself
/// as a capture if the pattern has none.
fn search(vm: &mut Vm, text: StrId, pattern: StrId, start: usize, whole: bool) -> Res<Option<Found>> {
    let (source, full) = (vm.heap.bytes(text), vm.heap.bytes(pattern));
    let anchored = full.strip_prefix(b"^");
    let mut matcher = Matcher::new(source, anchored.unwrap_or(full), vm.steps_left);
    let last = if anchored.is_some() { start } else { source.len() };
    let mut run = || {
        for at in start..=last {
            if let Some(end) = matcher.match_at(at)? {
                let count = matcher.capture_count().max(usize::from(whole));
                let captures = (0..count).map(|i| matcher.capture(i, at, end).map(Copied::from));
                return Ok(Some(Found { start: at, end, captures: captures.collect::<Result<_, _>>()? }));
            }
        }
        Ok(None)
    };
    let result = run();
    vm.steps_left = matcher.budget;
    result.map_err(|failure| failed(vm, failure))
}

fn start_of_search(vm: &mut Vm, args: Args, text: StrId) -> Res<Option<usize>> {
    let length = vm.heap.bytes(text).len();
    let start = position(vm.opt_int(args, 2, 1)?, length).max(1) as usize - 1;
    Ok((start <= length).then_some(start))
}

fn find(vm: &mut Vm, args: Args) -> Res<()> {
    let (text, pattern) = (vm.check_str(args, 0)?, vm.check_str(args, 1)?);
    let Some(start) = start_of_search(vm, args, text)? else {
        vm.ret(Value::Nil);
        return Ok(());
    };
    let needle = vm.heap.bytes(pattern);
    let found = if vm.arg(args, 3).is_truthy() || is_plain(needle) {
        find_plain(&vm.heap.bytes(text)[start..], needle).map(|at| Found {
            start: start + at,
            end: start + at + needle.len(),
            captures: Vec::new(),
        })
    } else {
        search(vm, text, pattern, start, false)?
    };
    let Some(found) = found else {
        vm.ret(Value::Nil);
        return Ok(());
    };
    vm.ret_number(found.start as f64 + 1.0);
    vm.ret_number(found.end as f64);
    for capture in found.captures {
        let value = capture.into_value(vm);
        vm.ret(value);
    }
    Ok(())
}

fn match_(vm: &mut Vm, args: Args) -> Res<()> {
    let (text, pattern) = (vm.check_str(args, 0)?, vm.check_str(args, 1)?);
    let found = match start_of_search(vm, args, text)? {
        Some(start) => search(vm, text, pattern, start, true)?,
        None => None,
    };
    let Some(found) = found else {
        vm.ret(Value::Nil);
        return Ok(());
    };
    for capture in found.captures {
        let value = capture.into_value(vm);
        vm.ret(value);
    }
    Ok(())
}

fn gmatch(vm: &mut Vm, args: Args) -> Res<()> {
    let (text, pattern) = (vm.check_str(args, 0)?, vm.check_str(args, 1)?);
    let step = Function::Native {
        native: Native::Plain(next_match),
        name: "gmatch",
        upvalues: Box::new([Value::Str(text), Value::Str(pattern), Value::Number(0.0)]),
    };
    let step = vm.heap.function(step);
    vm.ret(Value::Function(step));
    Ok(())
}

fn next_match(vm: &mut Vm, _: Args) -> Res<()> {
    let state = vm.callee().and_then(|id| match vm.heap.functions.get(id) {
        Function::Native { upvalues, .. } => Some((id, upvalues.clone())),
        Function::Lua { .. } => None,
    });
    let Some((id, state)) = state else { return Ok(()) };
    let [Value::Str(text), Value::Str(pattern), Value::Number(start)] = *state else { return Ok(()) };
    // Unlike the other functions, `gmatch` gives `^` no special meaning.
    let (source, pattern) = (vm.heap.bytes(text), vm.heap.bytes(pattern));
    let mut matcher = Matcher::new(source, pattern, vm.steps_left);
    let mut run = || {
        for at in start as usize..=source.len() {
            if let Some(end) = matcher.match_at(at)? {
                let captures =
                    (0..matcher.capture_count().max(1)).map(|i| matcher.capture(i, at, end).map(Copied::from));
                return Ok(Some(Found { start: at, end, captures: captures.collect::<Result<_, _>>()? }));
            }
        }
        Ok(None)
    };
    let result = run();
    vm.steps_left = matcher.budget;
    let Some(found) = result.map_err(|failure| failed(vm, failure))? else { return Ok(()) };
    let next = if found.end == found.start { found.end + 1 } else { found.end };
    if let Function::Native { upvalues, .. } = vm.heap.functions.get_mut(id) {
        upvalues[2] = Value::Number(next as f64);
    }
    for capture in found.captures {
        let value = capture.into_value(vm);
        vm.ret(value);
    }
    Ok(())
}

fn gsub(vm: &mut Vm, args: Args) -> Res<()> {
    let (text, pattern) = (vm.check_str(args, 0)?, vm.check_str(args, 1)?);
    let replacement = match vm.arg(args, 2) {
        value @ (Value::Str(_) | Value::Number(_) | Value::Function(_) | Value::Table(_)) => value,
        _ => return Err(vm.type_error(args, 2, "string/function/table")),
    };
    let source = vm.heap.bytes(text).to_vec();
    let limit = vm.opt_int(args, 3, source.len() as i32 + 1)?;
    let full = vm.heap.bytes(pattern).to_vec();
    let anchored = full.strip_prefix(b"^");
    let template = match replacement {
        Value::Str(id) => Some(vm.heap.bytes(id).to_vec()),
        Value::Number(n) => Some(number::format(n).into_bytes()),
        _ => None,
    };
    let mut matcher = Matcher::new(&source, anchored.unwrap_or(&full), 0);
    let mut out = Vec::with_capacity(source.len());
    let mut count = 0;
    let mut at = 0;
    while count < limit {
        matcher.budget = vm.steps_left;
        let result = matcher.match_at(at);
        vm.steps_left = matcher.budget;
        let end = result.map_err(|failure| failed(vm, failure))?;
        if let Some(end) = end {
            count += 1;
            match &template {
                Some(template) => expand(vm, &matcher, template, at, end, &mut out)?,
                None => replaced(vm, &matcher, replacement, (at, end), &source, &mut out)?,
            }
            if out.len() > 1 << 20 {
                vm.check_allocation(out.len())?;
            }
        }
        match end {
            Some(end) if end > at => at = end,
            _ if at < source.len() => {
                out.push(source[at]);
                at += 1;
            }
            _ => break,
        }
        if anchored.is_some() {
            break;
        }
    }
    out.extend_from_slice(source.get(at..).unwrap_or_default());
    vm.ret_str(&out);
    vm.ret_number(count);
    Ok(())
}

/// Adds a replacement string, with `%0` to `%9` filled in.
fn expand(vm: &mut Vm, matcher: &Matcher, template: &[u8], start: usize, end: usize, out: &mut Vec<u8>) -> Res<()> {
    let mut bytes = template.iter();
    while let Some(byte) = bytes.next() {
        if *byte != b'%' {
            out.push(*byte);
            continue;
        }
        let capture = match bytes.next() {
            Some(b'%') => {
                out.push(b'%');
                continue;
            }
            // `%0` is the whole match, which is not among the captures.
            Some(b'0') => matcher.whole(start, end),
            Some(digit @ b'1'..=b'9') => {
                matcher.capture(usize::from(digit - b'1'), start, end).map_err(|failure| failed(vm, failure))?
            }
            _ => return Err(vm.error("invalid use of '%' in replacement string")),
        };
        match capture {
            Capture::Text(text) => out.extend_from_slice(text),
            Capture::Position(at) => out.extend(at.to_string().into_bytes()),
        }
    }
    Ok(())
}

/// Adds what a function or table gives for a match.
fn replaced(
    vm: &mut Vm,
    matcher: &Matcher,
    replacement: Value,
    (start, end): (usize, usize),
    source: &[u8],
    out: &mut Vec<u8>,
) -> Res<()> {
    let count = if matches!(replacement, Value::Table(_)) { 1 } else { matcher.capture_count().max(1) };
    let mut captures = Vec::with_capacity(count);
    for index in 0..count {
        let capture = matcher.capture(index, start, end).map_err(|failure| failed(vm, failure))?;
        captures.push(Copied::from(capture).into_value(vm));
    }
    let value = match replacement {
        Value::Table(_) => vm.index(replacement, captures[0])?,
        _ => vm.call_one(replacement, &captures)?,
    };
    match value {
        Value::Nil | Value::Bool(false) => out.extend_from_slice(&source[start..end]),
        Value::Str(id) => out.extend_from_slice(vm.heap.bytes(id)),
        Value::Number(n) => out.extend(number::format(n).into_bytes()),
        _ => {
            let kind = vm.describe_type(value);
            return Err(vm.error(format!("invalid replacement value (a {kind})")));
        }
    }
    Ok(())
}
