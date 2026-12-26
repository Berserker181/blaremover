use super::library;
use crate::value::*;
use crate::vm::{Args, Res, Vm};

pub(super) fn install(vm: &mut Vm) {
    library(
        vm,
        "bit32",
        &[
            ("arshift", arshift),
            ("band", band),
            ("bnot", bnot),
            ("bor", bor),
            ("btest", btest),
            ("bxor", bxor),
            ("byteswap", byteswap),
            ("countlz", countlz),
            ("countrz", countrz),
            ("extract", extract),
            ("lrotate", lrotate),
            ("lshift", lshift),
            ("replace", replace),
            ("rrotate", rrotate),
            ("rshift", rshift),
        ],
    );
}

fn fold(vm: &mut Vm, args: Args, start: u32, combine: fn(u32, u32) -> u32) -> Res<u32> {
    let mut result = start;
    for index in 0..args.count {
        result = combine(result, vm.check_u32(args, index)?);
    }
    Ok(result)
}

fn band(vm: &mut Vm, args: Args) -> Res<()> {
    let result = fold(vm, args, u32::MAX, |a, b| a & b)?;
    vm.ret_number(result);
    Ok(())
}

fn btest(vm: &mut Vm, args: Args) -> Res<()> {
    let result = fold(vm, args, u32::MAX, |a, b| a & b)?;
    vm.ret(Value::Bool(result != 0));
    Ok(())
}

fn bor(vm: &mut Vm, args: Args) -> Res<()> {
    let result = fold(vm, args, 0, |a, b| a | b)?;
    vm.ret_number(result);
    Ok(())
}

fn bxor(vm: &mut Vm, args: Args) -> Res<()> {
    let result = fold(vm, args, 0, |a, b| a ^ b)?;
    vm.ret_number(result);
    Ok(())
}

fn unary(vm: &mut Vm, args: Args, apply: fn(u32) -> u32) -> Res<()> {
    let value = vm.check_u32(args, 0)?;
    vm.ret_number(apply(value));
    Ok(())
}

fn bnot(vm: &mut Vm, args: Args) -> Res<()> {
    unary(vm, args, |n| !n)
}

fn byteswap(vm: &mut Vm, args: Args) -> Res<()> {
    unary(vm, args, u32::swap_bytes)
}

fn countlz(vm: &mut Vm, args: Args) -> Res<()> {
    unary(vm, args, u32::leading_zeros)
}

fn countrz(vm: &mut Vm, args: Args) -> Res<()> {
    unary(vm, args, u32::trailing_zeros)
}

/// Shifts left, or right for a negative distance.
fn shift(value: u32, distance: i64) -> u32 {
    let amount = u32::try_from(distance.unsigned_abs()).unwrap_or(u32::MAX);
    let shifted = if distance < 0 { value.checked_shr(amount) } else { value.checked_shl(amount) };
    shifted.unwrap_or(0)
}

fn lshift(vm: &mut Vm, args: Args) -> Res<()> {
    let (value, distance) = (vm.check_u32(args, 0)?, vm.check_int(args, 1)?);
    vm.ret_number(shift(value, i64::from(distance)));
    Ok(())
}

fn rshift(vm: &mut Vm, args: Args) -> Res<()> {
    let (value, distance) = (vm.check_u32(args, 0)?, vm.check_int(args, 1)?);
    vm.ret_number(shift(value, -i64::from(distance)));
    Ok(())
}

fn arshift(vm: &mut Vm, args: Args) -> Res<()> {
    let (value, distance) = (vm.check_u32(args, 0)?, vm.check_int(args, 1)?);
    let result =
        if distance < 0 { shift(value, -i64::from(distance)) } else { ((value as i32) >> distance.min(31)) as u32 };
    vm.ret_number(result);
    Ok(())
}

fn lrotate(vm: &mut Vm, args: Args) -> Res<()> {
    let (distance, value) = (vm.check_int(args, 1)?, vm.check_u32(args, 0)?);
    vm.ret_number(value.rotate_left(distance.rem_euclid(32) as u32));
    Ok(())
}

fn rrotate(vm: &mut Vm, args: Args) -> Res<()> {
    let (distance, value) = (vm.check_int(args, 1)?, vm.check_u32(args, 0)?);
    vm.ret_number(value.rotate_right(distance.rem_euclid(32) as u32));
    Ok(())
}

/// Reads the field position at `index` and the optional width after it.
/// Returns the position and a mask of that width.
fn field(vm: &mut Vm, args: Args, index: usize) -> Res<(u32, u32)> {
    let position = i64::from(vm.check_int(args, index)?);
    let width = i64::from(vm.opt_int(args, index + 1, 1)?);
    if position < 0 {
        return Err(vm.arg_error(index, "field cannot be negative"));
    }
    if width <= 0 {
        return Err(vm.arg_error(index + 1, "width must be positive"));
    }
    if position + width > 32 {
        return Err(vm.error("trying to access non-existent bits"));
    }
    Ok((position as u32, u32::MAX >> (32 - width)))
}

fn extract(vm: &mut Vm, args: Args) -> Res<()> {
    let value = vm.check_u32(args, 0)?;
    let (position, mask) = field(vm, args, 1)?;
    vm.ret_number((value >> position) & mask);
    Ok(())
}

fn replace(vm: &mut Vm, args: Args) -> Res<()> {
    let (value, new) = (vm.check_u32(args, 0)?, vm.check_u32(args, 1)?);
    let (position, mask) = field(vm, args, 2)?;
    vm.ret_number((value & !(mask << position)) | ((new & mask) << position));
    Ok(())
}
