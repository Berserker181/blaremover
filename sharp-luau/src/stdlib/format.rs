//! `string.format`, with the conversions of C's `printf`.

use crate::value::Value;
use crate::vm::{c_text, Args, Res, Vm};

#[derive(Default)]
struct Spec {
    left: bool,
    plus: bool,
    space: bool,
    alternate: bool,
    zero: bool,
    width: usize,
    precision: Option<usize>,
}

pub(super) fn format(vm: &mut Vm, args: Args) -> Res<()> {
    let template = vm.check_str(args, 0)?;
    let template = vm.heap.bytes(template).to_vec();
    let mut out = Vec::with_capacity(template.len());
    let mut arg = 0;
    let mut at = 0;
    while let Some(byte) = template.get(at) {
        at += 1;
        if *byte != b'%' {
            out.push(*byte);
            continue;
        }
        match template.get(at) {
            Some(b'%') => {
                at += 1;
                out.push(b'%');
                continue;
            }
            Some(b'*') => {
                at += 1;
                arg += 1;
                let value = vm.check_any(args, arg)?;
                out.extend(vm.to_bytes(value)?);
                continue;
            }
            _ => {}
        }
        arg += 1;
        if arg >= args.count {
            vm.check_any(args, arg)?;
        }
        let spec = match Spec::parse(&template, &mut at) {
            Ok(spec) => spec,
            Err(message) => return Err(vm.error(message)),
        };
        let conversion = template.get(at).copied().unwrap_or(0);
        at += 1;
        match conversion {
            b'c' => {
                let n = vm.check_number(args, arg)?;
                spec.pad(&mut out, "", &[n as i64 as u8], false);
            }
            b'd' | b'i' => {
                let n = vm.check_number(args, arg)? as i64;
                spec.integer(&mut out, spec.sign(n < 0), n.unsigned_abs().to_string());
            }
            b'o' | b'u' | b'x' | b'X' => {
                let n = vm.check_number(args, arg)?;
                let n = if n < 0.0 { n as i64 as u64 } else { n as u64 };
                let (prefix, digits) = match conversion {
                    b'o' => ("", format!("{}{n:o}", if spec.alternate && n != 0 { "0" } else { "" })),
                    b'u' => ("", n.to_string()),
                    b'x' => ("0x", format!("{n:x}")),
                    _ => ("0X", format!("{n:X}")),
                };
                spec.integer(&mut out, if spec.alternate && n != 0 { prefix } else { "" }, digits);
            }
            b'e' | b'E' | b'f' | b'g' | b'G' => {
                let n = vm.check_number(args, arg)?;
                let mut text = spec.float(n.abs(), conversion.to_ascii_lowercase());
                if conversion.is_ascii_uppercase() {
                    text.make_ascii_uppercase();
                }
                spec.pad(&mut out, spec.sign(n.is_sign_negative()), text.as_bytes(), n.is_finite());
            }
            b'q' => {
                let text = vm.check_str(args, arg)?;
                quote(&mut out, vm.heap.bytes(text));
            }
            b's' => {
                let text = vm.check_str(args, arg)?;
                let mut text = vm.heap.bytes(text);
                // Luau hands a text that has to be changed on to C, where it ends at a zero byte.
                if spec.precision.is_some() || (!spec.is_plain() && text.len() < 100) {
                    text = c_text(text);
                }
                let text = &text[..text.len().min(spec.precision.unwrap_or(usize::MAX))];
                spec.pad(&mut out, "", text, false);
            }
            b'*' => return Err(vm.error("'%*' does not take a form")),
            other => {
                return Err(vm.error([b"invalid option '%", c_text(&[other]), b"' to 'format'"].concat()));
            }
        }
    }
    let id = vm.heap.string(&out);
    vm.ret(Value::Str(id));
    Ok(())
}

/// How many values a format string takes, or what is wrong with it.
pub(crate) fn count_values(template: &[u8]) -> Result<usize, String> {
    let mut count = 0;
    let mut at = 0;
    while let Some(offset) = template.get(at..).and_then(|rest| rest.iter().position(|b| *b == b'%')) {
        at += offset + 1;
        if let Some(b'%' | b'*') = template.get(at) {
            count += usize::from(template[at] == b'*');
            at += 1;
            continue;
        }
        let spec = &template[at..];
        Spec::parse(template, &mut at)?;
        match template.get(at) {
            Some(conversion) if b"cdiouxXeEfgGqs".contains(conversion) => count += 1,
            Some(_) => {
                let text = String::from_utf8_lossy(&spec[..=at + spec.len() - template.len()]).into_owned();
                return Err(format!("invalid option '%{text}'"));
            }
            None => return Err("it ends in the middle of an option; write '%%' for a percent sign".into()),
        }
        at += 1;
    }
    Ok(count)
}

impl Spec {
    /// Whether nothing stands between the `%` and the conversion.
    fn is_plain(&self) -> bool {
        !(self.left || self.plus || self.space || self.alternate || self.zero) && self.width == 0
    }

    /// Parses the flags, width and precision between `%` and the conversion.
    fn parse(template: &[u8], at: &mut usize) -> Result<Self, &'static str> {
        let mut spec = Spec::default();
        let start = *at;
        while let Some(flag) = template.get(*at) {
            match flag {
                b'-' => spec.left = true,
                b'+' => spec.plus = true,
                b' ' => spec.space = true,
                b'#' => spec.alternate = true,
                b'0' => spec.zero = true,
                _ => break,
            }
            *at += 1;
        }
        if *at - start > 5 {
            return Err("invalid format (repeated flags)");
        }
        let digits = |at: &mut usize| {
            let mut n = 0;
            for _ in 0..2 {
                match template.get(*at) {
                    Some(digit) if digit.is_ascii_digit() => n = n * 10 + usize::from(digit - b'0'),
                    _ => break,
                }
                *at += 1;
            }
            n
        };
        spec.width = digits(at);
        if template.get(*at) == Some(&b'.') {
            *at += 1;
            spec.precision = Some(digits(at));
        }
        if template.get(*at).is_some_and(u8::is_ascii_digit) {
            return Err("invalid format (width or precision too long)");
        }
        Ok(spec)
    }

    fn sign(&self, negative: bool) -> &'static str {
        if negative {
            "-"
        } else if self.plus {
            "+"
        } else if self.space {
            " "
        } else {
            ""
        }
    }

    /// Writes a field, filled up to the width. `zeros` allows zeros between
    /// the prefix and the body.
    fn pad(&self, out: &mut Vec<u8>, prefix: &str, body: &[u8], zeros: bool) {
        let fill = self.width.saturating_sub(prefix.len() + body.len());
        let zeros = zeros && self.zero && !self.left;
        if !self.left && !zeros {
            out.resize(out.len() + fill, b' ');
        }
        out.extend_from_slice(prefix.as_bytes());
        if zeros {
            out.resize(out.len() + fill, b'0');
        }
        out.extend_from_slice(body);
        if self.left {
            out.resize(out.len() + fill, b' ');
        }
    }

    fn integer(&self, out: &mut Vec<u8>, prefix: &str, digits: String) {
        let body = match self.precision {
            Some(0) if digits == "0" => String::new(),
            Some(precision) => format!("{digits:0>precision$}"),
            None => digits,
        };
        self.pad(out, prefix, body.as_bytes(), self.precision.is_none());
    }

    /// Formats a number that is not negative.
    fn float(&self, n: f64, conversion: u8) -> String {
        if n.is_nan() {
            return "nan".into();
        }
        if n.is_infinite() {
            return "inf".into();
        }
        let precision = self.precision.unwrap_or(6);
        match conversion {
            b'f' => self.with_point(format!("{n:.precision$}")),
            b'e' => {
                let (mantissa, exponent) = scientific(n, precision);
                format!("{}{}", self.with_point(mantissa), show_exponent(exponent))
            }
            _ => {
                let precision = precision.max(1);
                let (mantissa, exponent) = scientific(n, precision - 1);
                let small = (-4..precision as i32).contains(&exponent);
                let digits =
                    if small { format!("{n:.*}", (precision as i32 - 1 - exponent) as usize) } else { mantissa };
                let digits = if self.alternate {
                    self.with_point(digits)
                } else if digits.contains('.') {
                    digits.trim_end_matches('0').trim_end_matches('.').into()
                } else {
                    digits
                };
                if small {
                    digits
                } else {
                    digits + &show_exponent(exponent)
                }
            }
        }
    }

    /// The `#` flag keeps the decimal point even without a fraction.
    fn with_point(&self, digits: String) -> String {
        if self.alternate && !digits.contains('.') {
            digits + "."
        } else {
            digits
        }
    }
}

/// The digits and the exponent of a number in scientific notation.
fn scientific(n: f64, precision: usize) -> (String, i32) {
    let text = format!("{n:.precision$e}");
    match text.split_once('e') {
        Some((mantissa, exponent)) => (mantissa.into(), exponent.parse().unwrap_or(0)),
        None => (text, 0),
    }
}

fn show_exponent(exponent: i32) -> String {
    format!("e{}{:02}", if exponent < 0 { '-' } else { '+' }, exponent.abs())
}

fn quote(out: &mut Vec<u8>, text: &[u8]) {
    out.push(b'"');
    for byte in text {
        match byte {
            b'"' | b'\\' | b'\n' => out.extend([b'\\', *byte]),
            b'\r' => out.extend_from_slice(b"\\r"),
            0 => out.extend_from_slice(b"\\000"),
            _ => out.push(*byte),
        }
    }
    out.push(b'"');
}
