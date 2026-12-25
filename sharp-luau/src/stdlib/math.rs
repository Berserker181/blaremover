use std::f64::consts;

use super::{library, set};
use crate::value::*;
use crate::vm::{Args, Res, Vm};

pub(super) fn install(vm: &mut Vm) {
    let table = library(
        vm,
        "math",
        &[
            ("abs", |vm, args| unary(vm, args, f64::abs)),
            ("acos", |vm, args| unary(vm, args, f64::acos)),
            ("asin", |vm, args| unary(vm, args, f64::asin)),
            ("atan", |vm, args| unary(vm, args, f64::atan)),
            ("atan2", |vm, args| binary(vm, args, f64::atan2)),
            ("ceil", |vm, args| unary(vm, args, f64::ceil)),
            ("clamp", clamp),
            ("cos", |vm, args| unary(vm, args, f64::cos)),
            ("cosh", |vm, args| unary(vm, args, f64::cosh)),
            ("deg", |vm, args| unary(vm, args, |n| n * (180.0 / consts::PI))),
            ("exp", |vm, args| unary(vm, args, f64::exp)),
            ("floor", |vm, args| unary(vm, args, f64::floor)),
            ("fmod", |vm, args| binary(vm, args, |a, b| a % b)),
            ("frexp", frexp),
            ("isfinite", |vm, args| test(vm, args, f64::is_finite)),
            ("isinf", |vm, args| test(vm, args, f64::is_infinite)),
            ("isnan", |vm, args| test(vm, args, f64::is_nan)),
            ("ldexp", ldexp),
            ("lerp", lerp),
            ("log", log),
            ("log10", |vm, args| unary(vm, args, f64::log10)),
            ("map", map),
            ("max", |vm, args| extreme(vm, args, |a, b| a > b)),
            ("min", |vm, args| extreme(vm, args, |a, b| a < b)),
            ("modf", modf),
            ("noise", noise),
            ("pow", |vm, args| binary(vm, args, f64::powf)),
            ("rad", |vm, args| unary(vm, args, |n| n * (consts::PI / 180.0))),
            ("random", random),
            ("randomseed", randomseed),
            ("round", |vm, args| unary(vm, args, f64::round)),
            ("sign", |vm, args| unary(vm, args, sign)),
            ("sin", |vm, args| unary(vm, args, f64::sin)),
            ("sinh", |vm, args| unary(vm, args, f64::sinh)),
            ("sqrt", |vm, args| unary(vm, args, f64::sqrt)),
            ("tan", |vm, args| unary(vm, args, f64::tan)),
            ("tanh", |vm, args| unary(vm, args, f64::tanh)),
        ],
    );
    let constants = [
        ("e", consts::E),
        ("huge", f64::INFINITY),
        ("nan", f64::NAN),
        ("phi", 1.618_033_988_749_895),
        ("pi", consts::PI),
        ("sqrt2", consts::SQRT_2),
        ("tau", consts::TAU),
    ];
    for (name, value) in constants {
        set(vm, table, name, Value::Number(value));
    }
    let seed = std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), 0);
    vm.random = seeded(seed);
}

fn unary(vm: &mut Vm, args: Args, apply: fn(f64) -> f64) -> Res<()> {
    let n = vm.check_number(args, 0)?;
    vm.ret_number(apply(n));
    Ok(())
}

fn binary(vm: &mut Vm, args: Args, apply: fn(f64, f64) -> f64) -> Res<()> {
    let (a, b) = (vm.check_number(args, 0)?, vm.check_number(args, 1)?);
    vm.ret_number(apply(a, b));
    Ok(())
}

fn test(vm: &mut Vm, args: Args, check: fn(f64) -> bool) -> Res<()> {
    let n = vm.check_number(args, 0)?;
    vm.ret(Value::Bool(check(n)));
    Ok(())
}

fn sign(n: f64) -> f64 {
    if n > 0.0 {
        1.0
    } else if n < 0.0 {
        -1.0
    } else {
        0.0
    }
}

fn extreme(vm: &mut Vm, args: Args, beats: fn(&f64, &f64) -> bool) -> Res<()> {
    let mut best = vm.check_number(args, 0)?;
    for index in 1..args.count {
        let n = vm.check_number(args, index)?;
        if beats(&n, &best) {
            best = n;
        }
    }
    vm.ret_number(best);
    Ok(())
}

fn clamp(vm: &mut Vm, args: Args) -> Res<()> {
    let n = vm.check_number(args, 0)?;
    let (min, max) = (vm.check_number(args, 1)?, vm.check_number(args, 2)?);
    if min.partial_cmp(&max).is_none_or(|order| order.is_gt()) {
        return Err(vm.arg_error(2, "max must be greater than or equal to min"));
    }
    vm.ret_number(n.clamp(min, max));
    Ok(())
}

fn lerp(vm: &mut Vm, args: Args) -> Res<()> {
    let (a, b, t) = (vm.check_number(args, 0)?, vm.check_number(args, 1)?, vm.check_number(args, 2)?);
    vm.ret_number(if t == 1.0 { b } else { a + (b - a) * t });
    Ok(())
}

fn map(vm: &mut Vm, args: Args) -> Res<()> {
    let mut n = [0.0; 5];
    for (index, n) in n.iter_mut().enumerate() {
        *n = vm.check_number(args, index)?;
    }
    let [x, in_min, in_max, out_min, out_max] = n;
    vm.ret_number(out_min + (x - in_min) * (out_max - out_min) / (in_max - in_min));
    Ok(())
}

fn log(vm: &mut Vm, args: Args) -> Res<()> {
    let n = vm.check_number(args, 0)?;
    let result = if vm.arg(args, 1).is_nil() {
        n.ln()
    } else {
        match vm.check_number(args, 1)? {
            2.0 => n.log2(),
            10.0 => n.log10(),
            base => n.ln() / base.ln(),
        }
    };
    vm.ret_number(result);
    Ok(())
}

fn modf(vm: &mut Vm, args: Args) -> Res<()> {
    let n = vm.check_number(args, 0)?;
    vm.ret_number(n.trunc());
    vm.ret_number(if n.is_infinite() { 0f64.copysign(n) } else { (n - n.trunc()).copysign(n) });
    Ok(())
}

/// Splits a number into a fraction in `[0.5, 1)` and a power of two.
fn split(n: f64) -> (f64, i32) {
    if n == 0.0 || !n.is_finite() {
        return (n, 0);
    }
    // Subnormal numbers are scaled up first, to give them a full exponent.
    let (n, offset) = if n.is_normal() { (n, 0) } else { (n * 2f64.powi(64), 64) };
    let bits = n.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1022;
    (f64::from_bits((bits & !(0x7ff << 52)) | (1022 << 52)), exponent - offset)
}

fn frexp(vm: &mut Vm, args: Args) -> Res<()> {
    let n = vm.check_number(args, 0)?;
    let (fraction, exponent) = split(n);
    vm.ret_number(fraction);
    vm.ret_number(exponent);
    Ok(())
}

fn ldexp(vm: &mut Vm, args: Args) -> Res<()> {
    let (mut n, exponent) = (vm.check_number(args, 0)?, vm.check_int(args, 1)?);
    // In steps, since 2^exponent alone may be out of range.
    let mut left = exponent.clamp(-2200, 2200);
    while left != 0 {
        let step = left.clamp(-1000, 1000);
        n *= 2f64.powi(step);
        left -= step;
    }
    vm.ret_number(n);
    Ok(())
}

// The generator is PCG32, as in Luau, so that a seed gives the same numbers.

fn step(state: &mut u64) -> u32 {
    let old = *state;
    *state = old.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(105);
    ((((old >> 18) ^ old) >> 27) as u32).rotate_right((old >> 59) as u32)
}

fn seeded(seed: u64) -> u64 {
    let mut state = 0;
    step(&mut state);
    state = state.wrapping_add(seed);
    step(&mut state);
    state
}

fn randomseed(vm: &mut Vm, args: Args) -> Res<()> {
    vm.random = seeded(i64::from(vm.check_int(args, 0)?) as u64);
    Ok(())
}

fn random(vm: &mut Vm, args: Args) -> Res<()> {
    let (low, high) = match args.count {
        0 => {
            let low = u64::from(step(&mut vm.random));
            let bits = low | u64::from(step(&mut vm.random)) << 32;
            vm.ret_number(bits as f64 / 2f64.powi(64));
            return Ok(());
        }
        1 => (1, vm.check_int(args, 0)?),
        2 => (vm.check_int(args, 0)?, vm.check_int(args, 1)?),
        _ => return Err(vm.error("wrong number of arguments")),
    };
    if low > high {
        return Err(vm.arg_error(args.count - 1, "interval is empty"));
    }
    let size = i64::from(high) - i64::from(low) + 1;
    if size > i64::from(u32::MAX) {
        return Err(vm.arg_error(args.count - 1, "interval is too large"));
    }
    let picked = (size as u64 * u64::from(step(&mut vm.random))) >> 32;
    vm.ret_number((i64::from(low) + picked as i64) as f64);
    Ok(())
}

fn noise(vm: &mut Vm, args: Args) -> Res<()> {
    let mut point = [0f32; 3];
    for (index, axis) in point.iter_mut().enumerate() {
        let n = if index == 0 { vm.check_number(args, 0)? } else { vm.opt_number(args, index, 0.0)? };
        *axis = (n % 256.0) as f32;
    }
    vm.ret_number(perlin(point));
    Ok(())
}

fn perlin(point: [f32; 3]) -> f32 {
    let hash = |n: usize| usize::from(PERLIN_HASH[n & 255]);
    let gradient = |n: usize, [x, y, z]: [f32; 3]| {
        let g = PERLIN_GRADIENTS[usize::from(PERLIN_HASH[n]) & 15];
        f32::from(g[0]) * x + f32::from(g[1]) * y + f32::from(g[2]) * z
    };
    let lerp = |t: f32, a: f32, b: f32| a + t * (b - a);
    let cell = point.map(|n| (n.floor() as i32 & 255) as usize);
    let [x, y, z] = point.map(|n| n - n.floor());
    let [u, v, w] = [x, y, z].map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));

    let a = (hash(cell[0]) + cell[1]) & 255;
    let b = (hash(cell[0] + 1) + cell[1]) & 255;
    let corner = |n: usize| (hash(n) + cell[2]) & 255;
    let (aa, ab, ba, bb) = (corner(a), corner(a + 1), corner(b), corner(b + 1));

    let layer = |dz: usize| {
        let z = z - dz as f32;
        let near = lerp(u, gradient(aa + dz, [x, y, z]), gradient(ba + dz, [x - 1.0, y, z]));
        let far = lerp(u, gradient(ab + dz, [x, y - 1.0, z]), gradient(bb + dz, [x - 1.0, y - 1.0, z]));
        lerp(v, near, far)
    };
    lerp(w, layer(0), layer(1))
}

/// Ken Perlin's permutation, with the first entry repeated at the end.
const PERLIN_HASH: [u8; 257] = [
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69, 142, 8, 99, 37, 240,
    21, 10, 23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219, 203, 117, 35, 11, 32, 57, 177, 33, 88,
    237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175, 74, 165, 71, 134, 139, 48, 27, 166, 77, 146, 158, 231, 83,
    111, 229, 122, 60, 211, 133, 230, 220, 105, 92, 41, 55, 46, 245, 40, 244, 102, 143, 54, 65, 25, 63, 161, 1, 216,
    80, 73, 209, 76, 132, 187, 208, 89, 18, 169, 200, 196, 135, 130, 116, 188, 159, 86, 164, 100, 109, 198, 173, 186,
    3, 64, 52, 217, 226, 250, 124, 123, 5, 202, 38, 147, 118, 126, 255, 82, 85, 212, 207, 206, 59, 227, 47, 16, 58, 17,
    182, 189, 28, 42, 223, 183, 170, 213, 119, 248, 152, 2, 44, 154, 163, 70, 221, 153, 101, 155, 167, 43, 172, 9, 129,
    22, 39, 253, 19, 98, 108, 110, 79, 113, 224, 232, 178, 185, 112, 104, 218, 246, 97, 228, 251, 34, 242, 193, 238,
    210, 144, 12, 191, 179, 162, 241, 81, 51, 145, 235, 249, 14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157, 184,
    84, 204, 176, 115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205, 93, 222, 114, 67, 29, 24, 72, 243, 141, 128, 195,
    78, 66, 215, 61, 156, 180, 151,
];

const PERLIN_GRADIENTS: [[i8; 3]; 16] = [
    [1, 1, 0],
    [-1, 1, 0],
    [1, -1, 0],
    [-1, -1, 0],
    [1, 0, 1],
    [-1, 0, 1],
    [1, 0, -1],
    [-1, 0, -1],
    [0, 1, 1],
    [0, -1, 1],
    [0, 1, -1],
    [0, -1, -1],
    [1, 1, 0],
    [0, -1, 1],
    [-1, 1, 0],
    [0, -1, -1],
];
