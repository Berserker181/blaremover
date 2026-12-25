//! `string.pack`, `string.unpack` and `string.packsize`.

use crate::vm::{Args, Res, Vm};

const MAX_INTEGER_SIZE: usize = 16;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Signed,
    Unsigned,
    Float,
    /// A string of fixed length.
    Chars,
    /// A string with its length in front.
    Prefixed,
    /// A string that ends with a zero.
    Terminated,
    Padding,
    Align,
    Nothing,
}

struct Item {
    kind: Kind,
    size: usize,
    /// How many bytes of padding come first.
    padding: usize,
}

struct Reader<'a> {
    format: &'a [u8],
    little: bool,
    max_align: usize,
}

impl<'a> Reader<'a> {
    fn new(format: &'a [u8]) -> Self {
        Self { format, little: true, max_align: 1 }
    }

    fn number(&mut self, vm: &mut Vm) -> Res<Option<usize>> {
        let count = self.format.iter().take_while(|b| b.is_ascii_digit()).count();
        if count == 0 {
            return Ok(None);
        }
        let (digits, rest) = self.format.split_at(count);
        self.format = rest;
        let value = digits.iter().fold(0usize, |n, d| n.saturating_mul(10).saturating_add(usize::from(d - b'0')));
        if value > 1 << 30 {
            return Err(vm.error("size specifier is too large"));
        }
        Ok(Some(value))
    }

    fn integer_size(&mut self, vm: &mut Vm, default: usize) -> Res<usize> {
        let size = self.number(vm)?.unwrap_or(default);
        if size == 0 || size > MAX_INTEGER_SIZE {
            return Err(vm.error(format!("integral size ({size}) out of limits [1,{MAX_INTEGER_SIZE}]")));
        }
        Ok(size)
    }

    fn option(&mut self, vm: &mut Vm) -> Res<(Kind, usize)> {
        let Some((option, rest)) = self.format.split_first() else { return Ok((Kind::Nothing, 0)) };
        self.format = rest;
        Ok(match option {
            b'b' => (Kind::Signed, 1),
            b'B' => (Kind::Unsigned, 1),
            b'h' => (Kind::Signed, 2),
            b'H' => (Kind::Unsigned, 2),
            b'l' => (Kind::Signed, 8),
            b'L' => (Kind::Unsigned, 8),
            b'j' => (Kind::Signed, 4),
            b'J' | b'T' => (Kind::Unsigned, 4),
            b'f' => (Kind::Float, 4),
            b'd' | b'n' => (Kind::Float, 8),
            b'i' => (Kind::Signed, self.integer_size(vm, 4)?),
            b'I' => (Kind::Unsigned, self.integer_size(vm, 4)?),
            b's' => (Kind::Prefixed, self.integer_size(vm, 4)?),
            b'c' => match self.number(vm)? {
                Some(size) => (Kind::Chars, size),
                None => return Err(vm.error("missing size for format option 'c'")),
            },
            b'z' => (Kind::Terminated, 0),
            b'x' => (Kind::Padding, 1),
            b'X' => (Kind::Align, 0),
            b' ' => (Kind::Nothing, 0),
            b'<' | b'=' => {
                self.little = true;
                (Kind::Nothing, 0)
            }
            b'>' => {
                self.little = false;
                (Kind::Nothing, 0)
            }
            b'!' => {
                self.max_align = self.integer_size(vm, 8)?;
                (Kind::Nothing, 0)
            }
            other => {
                return Err(vm.error(format!("invalid format option '{}'", char::from(*other))));
            }
        })
    }

    /// Reads the next item, given how many bytes precede it.
    fn next(&mut self, vm: &mut Vm, total: usize) -> Res<Option<Item>> {
        if self.format.is_empty() {
            return Ok(None);
        }
        let (kind, size) = self.option(vm)?;
        let mut align = size;
        if kind == Kind::Align {
            let following = if self.format.is_empty() { (Kind::Nothing, 0) } else { self.option(vm)? };
            if following.0 == Kind::Chars || following.1 == 0 {
                return Err(vm.arg_error(0, "invalid next option for option 'X'"));
            }
            align = following.1;
        }
        let mut padding = 0;
        if align > 1 && kind != Kind::Chars {
            align = align.min(self.max_align);
            if !align.is_power_of_two() {
                return Err(vm.arg_error(0, "format asks for alignment not power of 2"));
            }
            padding = total.wrapping_neg() & (align - 1);
        }
        Ok(Some(Item { kind, size, padding }))
    }
}

/// Appends an integer of any size, repeating the sign past 64 bits.
fn push_integer(out: &mut Vec<u8>, n: i128, size: usize, little: bool) {
    let bytes = n.to_le_bytes();
    if little {
        out.extend_from_slice(&bytes[..size]);
    } else {
        out.extend(bytes[..size].iter().rev());
    }
}

fn read_integer(vm: &mut Vm, bytes: &[u8], little: bool, signed: bool) -> Res<i128> {
    let mut wide = [0u8; MAX_INTEGER_SIZE];
    for (index, byte) in bytes.iter().enumerate() {
        wide[if little { index } else { bytes.len() - 1 - index }] = *byte;
    }
    let shift = 128 - bytes.len() as u32 * 8;
    let unsigned = u128::from_le_bytes(wide);
    let signed_value = ((unsigned << shift) as i128) >> shift;
    let fits = if signed { i64::try_from(signed_value).is_ok() } else { u64::try_from(unsigned).is_ok() };
    if !fits {
        return Err(vm.error(format!("{}-byte integer does not fit into Lua Integer", bytes.len())));
    }
    Ok(if signed { signed_value } else { unsigned as i128 })
}

pub(super) fn pack(vm: &mut Vm, args: Args) -> Res<()> {
    let format = vm.check_str(args, 0)?;
    let format = vm.heap.bytes(format).to_vec();
    let mut reader = Reader::new(&format);
    let mut out = Vec::new();
    let mut arg = 0;
    while let Some(item) = reader.next(vm, out.len())? {
        let size = item.size;
        vm.check_allocation(out.len() + size)?;
        out.resize(out.len() + item.padding, 0);
        arg += 1;
        if arg == args.count && !matches!(item.kind, Kind::Padding | Kind::Align | Kind::Nothing) {
            // Luau puts a nil of its own after the arguments, and reads it.
            let is_text = matches!(item.kind, Kind::Chars | Kind::Prefixed | Kind::Terminated);
            let expected = if is_text { "string" } else { "number" };
            return Err(vm.arg_error(arg, &format!("{expected} expected, got nil")));
        }
        match item.kind {
            Kind::Signed => {
                let n = vm.check_number(args, arg)? as i64;
                if size < 8 && !(-(1i64 << (size * 8 - 1))..1i64 << (size * 8 - 1)).contains(&n) {
                    return Err(vm.arg_error(arg, "integer overflow"));
                }
                push_integer(&mut out, i128::from(n), size, reader.little);
            }
            Kind::Unsigned => {
                let n = vm.check_number(args, arg)?;
                let n = if n < 0.0 { n as i64 as u64 } else { n as u64 };
                if size < 8 && n >= 1 << (size * 8) {
                    return Err(vm.arg_error(arg, "unsigned overflow"));
                }
                push_integer(&mut out, i128::from(n), size, reader.little);
            }
            Kind::Float => {
                let n = vm.check_number(args, arg)?;
                let start = out.len();
                if size == 4 {
                    out.extend((n as f32).to_le_bytes());
                } else {
                    out.extend(n.to_le_bytes());
                }
                if !reader.little {
                    out[start..].reverse();
                }
            }
            Kind::Chars | Kind::Prefixed | Kind::Terminated => {
                let text = vm.check_str(args, arg)?;
                let length = vm.heap.bytes(text).len();
                match item.kind {
                    Kind::Chars if length > size => {
                        return Err(vm.arg_error(arg, "string longer than given size"));
                    }
                    Kind::Prefixed if size < 8 && length >= 1 << (size * 8) => {
                        return Err(vm.arg_error(arg, "string length does not fit in given size"));
                    }
                    Kind::Prefixed => push_integer(&mut out, length as i128, size, reader.little),
                    Kind::Terminated if vm.heap.bytes(text).contains(&0) => {
                        return Err(vm.arg_error(arg, "string contains zeros"));
                    }
                    _ => {}
                }
                out.extend_from_slice(vm.heap.bytes(text));
                match item.kind {
                    Kind::Chars => out.resize(out.len() + size - length, 0),
                    Kind::Terminated => out.push(0),
                    _ => {}
                }
            }
            Kind::Padding => {
                out.push(0);
                arg -= 1;
            }
            Kind::Align | Kind::Nothing => arg -= 1,
        }
    }
    vm.ret_str(&out);
    Ok(())
}

pub(super) fn packsize(vm: &mut Vm, args: Args) -> Res<()> {
    let format = vm.check_str(args, 0)?;
    let format = vm.heap.bytes(format).to_vec();
    let mut reader = Reader::new(&format);
    let mut total = 0;
    while let Some(item) = reader.next(vm, total)? {
        if matches!(item.kind, Kind::Prefixed | Kind::Terminated) {
            return Err(vm.arg_error(0, "variable-length format"));
        }
        total += item.size + item.padding;
        if total > 1 << 30 {
            return Err(vm.arg_error(0, "format result too large"));
        }
    }
    vm.ret_number(total as f64);
    Ok(())
}

pub(super) fn unpack(vm: &mut Vm, args: Args) -> Res<()> {
    let format = vm.check_str(args, 0)?;
    let format = vm.heap.bytes(format).to_vec();
    let data = vm.check_str(args, 1)?;
    let data = vm.heap.bytes(data).to_vec();
    let start = super::string::position(vm.opt_int(args, 2, 1)?, data.len());
    let mut at = (start - 1).max(0) as usize;
    if at > data.len() {
        return Err(vm.arg_error(2, "initial position out of string"));
    }
    let mut reader = Reader::new(&format);
    while let Some(item) = reader.next(vm, at)? {
        if item.padding + item.size > data.len() - at {
            return Err(vm.arg_error(1, "data string too short"));
        }
        at += item.padding;
        let field = &data[at..at + item.size];
        at += item.size;
        match item.kind {
            Kind::Signed | Kind::Unsigned => {
                let n = read_integer(vm, field, reader.little, item.kind == Kind::Signed)?;
                vm.ret_number(n as f64);
            }
            Kind::Float => {
                let mut wide = [0u8; 8];
                wide[..field.len()].copy_from_slice(field);
                if !reader.little {
                    wide[..field.len()].reverse();
                }
                let single = f32::from_le_bytes([wide[0], wide[1], wide[2], wide[3]]);
                vm.ret_number(if field.len() == 4 { f64::from(single) } else { f64::from_le_bytes(wide) });
            }
            Kind::Chars => vm.ret_str(field),
            Kind::Prefixed => {
                let length = read_integer(vm, field, reader.little, false)?;
                let text = usize::try_from(length).ok().and_then(|length| data[at..].get(..length));
                let Some(text) = text else {
                    return Err(vm.arg_error(1, "data string too short"));
                };
                vm.ret_str(text);
                at += text.len();
            }
            Kind::Terminated => {
                let Some(length) = data[at..].iter().position(|b| *b == 0) else {
                    return Err(vm.arg_error(1, "unfinished string for format 'z'"));
                };
                vm.ret_str(&data[at..at + length]);
                at += length + 1;
            }
            Kind::Padding | Kind::Align | Kind::Nothing => {}
        }
    }
    vm.ret_number(at as f64 + 1.0);
    Ok(())
}
