use super::library;
use crate::value::*;
use crate::vm::{Args, Res, Vm};

pub(super) fn install(vm: &mut Vm) {
    library(
        vm,
        "buffer",
        &[
            ("copy", copy),
            ("create", create),
            ("fill", fill),
            ("fromstring", fromstring),
            ("len", len),
            ("readbits", readbits),
            ("readf32", |vm, args| read(vm, args, |b| f64::from(f32::from_le_bytes(b)))),
            ("readf64", |vm, args| read(vm, args, f64::from_le_bytes)),
            ("readi16", |vm, args| read(vm, args, |b| f64::from(i16::from_le_bytes(b)))),
            ("readi32", |vm, args| read(vm, args, |b| f64::from(i32::from_le_bytes(b)))),
            ("readi8", |vm, args| read(vm, args, |b| f64::from(i8::from_le_bytes(b)))),
            ("readstring", readstring),
            ("readu16", |vm, args| read(vm, args, |b| f64::from(u16::from_le_bytes(b)))),
            ("readu32", |vm, args| read(vm, args, |b| f64::from(u32::from_le_bytes(b)))),
            ("readu8", |vm, args| read(vm, args, |b| f64::from(u8::from_le_bytes(b)))),
            ("readvectorf32x2", |vm, args| read_vector(vm, args, 2)),
            ("readvectorf32x3", |vm, args| read_vector(vm, args, 3)),
            ("tostring", tostring),
            ("writebits", writebits),
            ("writef32", |vm, args| write_float(vm, args, |n| (n as f32).to_le_bytes())),
            ("writef64", |vm, args| write_float(vm, args, f64::to_le_bytes)),
            ("writei16", |vm, args| write_int(vm, args, |n| (n as u16).to_le_bytes())),
            ("writei32", |vm, args| write_int(vm, args, u32::to_le_bytes)),
            ("writei8", |vm, args| write_int(vm, args, |n| [n as u8])),
            ("writestring", writestring),
            ("writeu16", |vm, args| write_int(vm, args, |n| (n as u16).to_le_bytes())),
            ("writeu32", |vm, args| write_int(vm, args, u32::to_le_bytes)),
            ("writeu8", |vm, args| write_int(vm, args, |n| [n as u8])),
            ("writevectorf32x2", |vm, args| write_vector(vm, args, 2)),
            ("writevectorf32x3", |vm, args| write_vector(vm, args, 3)),
        ],
    );
}

fn check_buffer(vm: &mut Vm, args: Args, index: usize) -> Res<BufferId> {
    match vm.arg(args, index) {
        Value::Buffer(id) => Ok(id),
        _ => Err(vm.type_error(args, index, "buffer")),
    }
}

/// The part of the buffer that an access touches, or an error outside it.
fn part(vm: &mut Vm, id: BufferId, offset: i32, size: i64) -> Res<&mut [u8]> {
    let range = usize::try_from(offset).ok().zip(usize::try_from(size).ok()).map(|(start, size)| start..start + size);
    let length = vm.heap.buffers.get(id).0.len();
    match range {
        Some(range) if range.end <= length => Ok(&mut vm.heap.buffers.get_mut(id).0[range]),
        _ => Err(vm.error("buffer access out of bounds")),
    }
}

fn create(vm: &mut Vm, args: Args) -> Res<()> {
    let Ok(size) = usize::try_from(vm.check_int(args, 0)?) else {
        return Err(vm.arg_error(0, "size"));
    };
    if size > 1 << 30 {
        return Err(vm.engine_error("memory allocation error: buffer too big (exceeds maximum of 1073741824 bytes)"));
    }
    vm.check_allocation(size)?;
    let id = vm.heap.buffer(vec![0; size]);
    vm.ret(Value::Buffer(id));
    Ok(())
}

fn fromstring(vm: &mut Vm, args: Args) -> Res<()> {
    let text = vm.check_str(args, 0)?;
    let bytes = vm.heap.bytes(text).to_vec();
    let id = vm.heap.buffer(bytes);
    vm.ret(Value::Buffer(id));
    Ok(())
}

fn tostring(vm: &mut Vm, args: Args) -> Res<()> {
    let id = check_buffer(vm, args, 0)?;
    let bytes = vm.heap.buffers.get(id).0.clone();
    vm.ret_str(&bytes);
    Ok(())
}

fn len(vm: &mut Vm, args: Args) -> Res<()> {
    let id = check_buffer(vm, args, 0)?;
    vm.ret_number(vm.heap.buffers.get(id).0.len() as f64);
    Ok(())
}

fn read<const N: usize>(vm: &mut Vm, args: Args, decode: fn([u8; N]) -> f64) -> Res<()> {
    let id = check_buffer(vm, args, 0)?;
    let offset = vm.check_int(args, 1)?;
    let mut bytes = [0; N];
    bytes.copy_from_slice(part(vm, id, offset, N as i64)?);
    vm.ret_number(decode(bytes));
    Ok(())
}

fn write_int<const N: usize>(vm: &mut Vm, args: Args, encode: fn(u32) -> [u8; N]) -> Res<()> {
    let id = check_buffer(vm, args, 0)?;
    let (offset, value) = (vm.check_int(args, 1)?, vm.check_u32(args, 2)?);
    part(vm, id, offset, N as i64)?.copy_from_slice(&encode(value));
    Ok(())
}

fn write_float<const N: usize>(vm: &mut Vm, args: Args, encode: fn(f64) -> [u8; N]) -> Res<()> {
    let id = check_buffer(vm, args, 0)?;
    let (offset, value) = (vm.check_int(args, 1)?, vm.check_number(args, 2)?);
    part(vm, id, offset, N as i64)?.copy_from_slice(&encode(value));
    Ok(())
}

fn read_vector(vm: &mut Vm, args: Args, size: usize) -> Res<()> {
    let id = check_buffer(vm, args, 0)?;
    let offset = vm.check_int(args, 1)?;
    let mut vector = [0.0; 3];
    for (c, bytes) in vector.iter_mut().zip(part(vm, id, offset, size as i64 * 4)?.as_chunks().0) {
        *c = f32::from_le_bytes(*bytes);
    }
    vm.ret(Value::Vector(vector));
    Ok(())
}

fn write_vector(vm: &mut Vm, args: Args, size: usize) -> Res<()> {
    let id = check_buffer(vm, args, 0)?;
    let offset = vm.check_int(args, 1)?;
    let vector = super::vector::check(vm, args, 2)?;
    for (bytes, c) in part(vm, id, offset, size as i64 * 4)?.as_chunks_mut().0.iter_mut().zip(vector) {
        *bytes = c.to_le_bytes();
    }
    Ok(())
}

fn readstring(vm: &mut Vm, args: Args) -> Res<()> {
    let id = check_buffer(vm, args, 0)?;
    let (offset, size) = (vm.check_int(args, 1)?, vm.check_int(args, 2)?);
    if size < 0 {
        return Err(vm.arg_error(2, "size"));
    }
    let bytes = part(vm, id, offset, i64::from(size))?.to_vec();
    vm.ret_str(&bytes);
    Ok(())
}

fn writestring(vm: &mut Vm, args: Args) -> Res<()> {
    let id = check_buffer(vm, args, 0)?;
    let (offset, text) = (vm.check_int(args, 1)?, vm.check_str(args, 2)?);
    let bytes = vm.heap.bytes(text).to_vec();
    let count = vm.opt_int(args, 3, bytes.len() as i32)?;
    if count < 0 {
        return Err(vm.arg_error(3, "count"));
    }
    let Some(bytes) = bytes.get(..count as usize) else {
        return Err(vm.error("string length overflow"));
    };
    part(vm, id, offset, i64::from(count))?.copy_from_slice(bytes);
    Ok(())
}

fn copy(vm: &mut Vm, args: Args) -> Res<()> {
    let (target, target_offset) = (check_buffer(vm, args, 0)?, vm.check_int(args, 1)?);
    let (source, source_offset) = (check_buffer(vm, args, 2)?, vm.opt_int(args, 3, 0)?);
    let rest = vm.heap.buffers.get(source).0.len() as i64 - i64::from(source_offset);
    let size = i64::from(vm.opt_int(args, 4, rest as i32)?);
    let bytes = part(vm, source, source_offset, size)?.to_vec();
    part(vm, target, target_offset, size)?.copy_from_slice(&bytes);
    Ok(())
}

fn fill(vm: &mut Vm, args: Args) -> Res<()> {
    let id = check_buffer(vm, args, 0)?;
    let (offset, value) = (vm.check_int(args, 1)?, vm.check_u32(args, 2)?);
    let rest = vm.heap.buffers.get(id).0.len() as i64 - i64::from(offset);
    let size = vm.opt_int(args, 3, rest as i32)?;
    part(vm, id, offset, i64::from(size))?.fill(value as u8);
    Ok(())
}

/// The bytes that hold a bit field, the field's shift inside them and a mask.
fn bits(vm: &mut Vm, args: Args) -> Res<(BufferId, i32, i64, u32, u64)> {
    let id = check_buffer(vm, args, 0)?;
    let offset = vm.check_number(args, 1)? as i64;
    let count = i64::from(vm.check_int(args, 2)?);
    if offset < 0 {
        return Err(vm.error("buffer access out of bounds"));
    }
    if !(0..=32).contains(&count) {
        return Err(vm.error("bit count is out of range of [0; 32]"));
    }
    if offset.saturating_add(count) > vm.heap.buffers.get(id).0.len() as i64 * 8 {
        return Err(vm.error("buffer access out of bounds"));
    }
    let start = offset / 8;
    let size = (offset + count + 7) / 8 - start;
    let shift = (offset % 8) as u32;
    Ok((id, start as i32, size, shift, ((1 << count) - 1) << shift))
}

fn little_endian(bytes: &[u8]) -> u64 {
    bytes.iter().rev().fold(0, |n, byte| (n << 8) | u64::from(*byte))
}

fn readbits(vm: &mut Vm, args: Args) -> Res<()> {
    let (id, start, size, shift, mask) = bits(vm, args)?;
    let data = little_endian(part(vm, id, start, size)?);
    vm.ret_number(((data & mask) >> shift) as f64);
    Ok(())
}

fn writebits(vm: &mut Vm, args: Args) -> Res<()> {
    let (id, start, size, shift, mask) = bits(vm, args)?;
    let value = u64::from(vm.check_u32(args, 3)?);
    let bytes = part(vm, id, start, size)?;
    let data = (little_endian(bytes) & !mask) | ((value << shift) & mask);
    for (byte, new) in bytes.iter_mut().zip(data.to_le_bytes()) {
        *byte = new;
    }
    Ok(())
}
