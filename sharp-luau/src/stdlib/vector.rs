use super::{library, set};
use crate::value::*;
use crate::vm::{Args, Res, Vm};

type Vector = [f32; 3];

pub(super) fn install(vm: &mut Vm) {
    let table = library(
        vm,
        "vector",
        &[
            ("abs", |vm, args| each(vm, args, f32::abs)),
            ("angle", angle),
            ("ceil", |vm, args| each(vm, args, f32::ceil)),
            ("clamp", clamp),
            ("create", create),
            ("cross", |vm, args| {
                let (a, b) = pair(vm, args)?;
                vm.ret(Value::Vector(cross(a, b)));
                Ok(())
            }),
            ("dot", |vm, args| {
                let (a, b) = pair(vm, args)?;
                vm.ret_number(dot(a, b));
                Ok(())
            }),
            ("floor", |vm, args| each(vm, args, f32::floor)),
            ("lerp", lerp),
            ("magnitude", |vm, args| {
                let v = check(vm, args, 0)?;
                vm.ret_number(dot(v, v).sqrt());
                Ok(())
            }),
            ("max", |vm, args| extreme(vm, args, |a, b| a > b)),
            ("min", |vm, args| extreme(vm, args, |a, b| a < b)),
            ("normalize", |vm, args| {
                let v = check(vm, args, 0)?;
                let scale = 1.0 / dot(v, v).sqrt();
                vm.ret(Value::Vector(v.map(|c| c * scale)));
                Ok(())
            }),
            ("sign", |vm, args| each(vm, args, |c| f32::from(i8::from(c > 0.0) - i8::from(c < 0.0)))),
        ],
    );
    set(vm, table, "one", Value::Vector([1.0; 3]));
    set(vm, table, "zero", Value::Vector([0.0; 3]));
}

pub(super) fn check(vm: &mut Vm, args: Args, index: usize) -> Res<Vector> {
    match vm.arg(args, index) {
        Value::Vector(v) => Ok(v),
        _ => Err(vm.type_error(args, index, "vector")),
    }
}

fn pair(vm: &mut Vm, args: Args) -> Res<(Vector, Vector)> {
    Ok((check(vm, args, 0)?, check(vm, args, 1)?))
}

fn dot(a: Vector, b: Vector) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn create(vm: &mut Vm, args: Args) -> Res<()> {
    let (x, y) = (vm.check_number(args, 0)?, vm.check_number(args, 1)?);
    let z = if args.count > 2 { vm.check_number(args, 2)? } else { 0.0 };
    vm.ret(Value::Vector([x as f32, y as f32, z as f32]));
    Ok(())
}

fn each(vm: &mut Vm, args: Args, apply: fn(f32) -> f32) -> Res<()> {
    let v = check(vm, args, 0)?;
    vm.ret(Value::Vector(v.map(apply)));
    Ok(())
}

fn extreme(vm: &mut Vm, args: Args, beats: fn(&f32, &f32) -> bool) -> Res<()> {
    let mut best = check(vm, args, 0)?;
    for index in 1..args.count {
        let v = check(vm, args, index)?;
        for (best, c) in best.iter_mut().zip(v) {
            if beats(&c, best) {
                *best = c;
            }
        }
    }
    vm.ret(Value::Vector(best));
    Ok(())
}

fn clamp(vm: &mut Vm, args: Args) -> Res<()> {
    let (mut v, min) = pair(vm, args)?;
    let max = check(vm, args, 2)?;
    for (index, axis) in ["x", "y", "z"].into_iter().enumerate() {
        if min[index].partial_cmp(&max[index]).is_none_or(|order| order.is_gt()) {
            return Err(vm.arg_error(2, &format!("max.{axis} must be greater than or equal to min.{axis}")));
        }
        v[index] = v[index].clamp(min[index], max[index]);
    }
    vm.ret(Value::Vector(v));
    Ok(())
}

fn lerp(vm: &mut Vm, args: Args) -> Res<()> {
    let (a, b) = pair(vm, args)?;
    let t = vm.check_number(args, 2)? as f32;
    let axis = |i: usize| if t == 1.0 { b[i] } else { a[i] + (b[i] - a[i]) * t };
    vm.ret(Value::Vector([axis(0), axis(1), axis(2)]));
    Ok(())
}

fn angle(vm: &mut Vm, args: Args) -> Res<()> {
    let (a, b) = pair(vm, args)?;
    let axis = if vm.arg(args, 2).is_nil() { None } else { Some(check(vm, args, 2)?) };
    let normal = cross(a, b);
    let angle = f64::from(dot(normal, normal)).sqrt().atan2(f64::from(dot(a, b)));
    let is_negative = axis.is_some_and(|axis| dot(normal, axis) < 0.0);
    vm.ret_number(if is_negative { -angle } else { angle });
    Ok(())
}
