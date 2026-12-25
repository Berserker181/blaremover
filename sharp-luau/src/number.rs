//! Number parsing and printing, matching Luau's formats.

/// Parses a number written in source code, where `_` may separate digits.
pub fn parse_literal(text: &[u8]) -> Option<f64> {
    let digits: String = text.iter().filter(|b| **b != b'_').map(|b| char::from(*b)).collect();
    let lower = digits.to_ascii_lowercase();
    if let Some(binary) = lower.strip_prefix("0b") {
        return radix(binary, 2);
    }
    if let Some(hex) = lower.strip_prefix("0x") {
        return radix(hex, 16);
    }
    decimal(&digits)
}

fn radix(digits: &str, base: u32) -> Option<f64> {
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(base)) {
        return None;
    }
    // Values past 64 bits saturate, as they do in Luau.
    Some(u64::from_str_radix(digits, base).unwrap_or(u64::MAX) as f64)
}

/// Parses plain decimal notation. Rust also accepts "inf" and "nan" here, so
/// the characters are checked first.
fn decimal(text: &str) -> Option<f64> {
    let valid = text.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
    if valid {
        text.parse().ok()
    } else {
        None
    }
}

/// Converts a string to a number at run time, as `tonumber` does.
///
/// Luau gives the text to C's `strtod` and allows only spaces after what that has read. So this follows `strtod`, which
/// also reads fractions and exponents of hexadecimal numbers, and stops at a zero byte.
pub fn parse_runtime(text: &[u8]) -> Option<f64> {
    let (negative, body) = start_of_number(text);
    let (value, rest) = if let Some(digits) = strip_hex_prefix(body) {
        hexadecimal(digits)?
    } else if let Some(rest) = strip_word(body, b"infinity").or_else(|| strip_word(body, b"inf")) {
        (f64::INFINITY, rest)
    } else if let Some(rest) = strip_word(body, b"nan") {
        // Some computers put extra information in brackets behind it.
        let end = rest
            .iter()
            .position(|b| *b == b')')
            .filter(|end| rest[0] == b'(' && rest[1..*end].iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_'));
        (f64::NAN, end.map_or(rest, |end| &rest[end + 1..]))
    } else {
        let end = decimal_length(body);
        (decimal(std::str::from_utf8(&body[..end]).ok()?)?, &body[end..])
    };
    rest.iter().all(is_space).then_some(if negative { -value } else { value })
}

/// Converts a string to a whole number in another base, as `tonumber` does with its second argument. That is C's
/// `strtoull`: too large numbers become the largest one, and negative ones wrap around.
pub fn parse_in_base(text: &[u8], base: u32) -> Option<f64> {
    let (negative, body) = start_of_number(text);
    let digits = if base == 16 { strip_hex_prefix(body).unwrap_or(body) } else { body };
    let digit = |b: &u8| char::from(*b).to_digit(base);
    let end = digits.iter().position(|b| digit(b).is_none()).unwrap_or(digits.len());
    if end == 0 || !digits[end..].iter().all(is_space) {
        return None;
    }
    let value = digits[..end]
        .iter()
        .filter_map(digit)
        .try_fold(0u64, |value, digit| value.checked_mul(base.into())?.checked_add(digit.into()));
    Some(match value {
        Some(value) if negative => value.wrapping_neg(),
        Some(value) => value,
        None => u64::MAX,
    } as f64)
}

/// What C's `isspace` takes for a space.
fn is_space(byte: &u8) -> bool {
    byte.is_ascii_whitespace() || *byte == 0x0b
}

/// Leaves out the spaces and the sign, and what comes after a zero byte. Says whether the sign was a minus.
fn start_of_number(text: &[u8]) -> (bool, &[u8]) {
    let text = &text[..text.iter().position(|b| *b == 0).unwrap_or(text.len())];
    let text = &text[text.iter().position(|b| !is_space(b)).unwrap_or(text.len())..];
    match text {
        [b'-', rest @ ..] => (true, rest),
        [b'+', rest @ ..] => (false, rest),
        _ => (false, text),
    }
}

fn strip_word<'a>(text: &'a [u8], word: &[u8]) -> Option<&'a [u8]> {
    let (start, rest) = text.split_at_checked(word.len())?;
    start.eq_ignore_ascii_case(word).then_some(rest)
}

/// What follows `0x`, if that is a digit or a point.
fn strip_hex_prefix(text: &[u8]) -> Option<&[u8]> {
    strip_word(text, b"0x").filter(|rest| rest.first().is_some_and(|b| b.is_ascii_hexdigit() || *b == b'.'))
}

/// How much of the text is a decimal number.
fn decimal_length(text: &[u8]) -> usize {
    let digits = |from: usize| from + text[from..].iter().take_while(|b| b.is_ascii_digit()).count();
    let mut end = digits(0);
    if text.get(end) == Some(&b'.') {
        end = digits(end + 1);
    }
    end + exponent_length(&text[end..], b'e')
}

/// How long `e+10` at the start is, or 0 if there is no such exponent.
fn exponent_length(text: &[u8], letter: u8) -> usize {
    let start = match text {
        [e, b'+' | b'-', ..] if e.eq_ignore_ascii_case(&letter) => 2,
        [e, ..] if e.eq_ignore_ascii_case(&letter) => 1,
        _ => return 0,
    };
    match text[start..].iter().take_while(|b| b.is_ascii_digit()).count() {
        0 => 0,
        digits => start + digits,
    }
}

/// Reads hexadecimal digits with an optional fraction and an optional power of two, such as `1F.8p-3`.
fn hexadecimal(text: &[u8]) -> Option<(f64, &[u8])> {
    let (mut kept, mut lost, mut exponent) = (0u64, false, 0i64);
    let (mut at, mut point, mut found) = (0, false, false);
    while let Some(byte) = text.get(at) {
        if let Some(digit) = char::from(*byte).to_digit(16) {
            found = true;
            // Digits that no longer fit only matter for the rounding.
            if kept >> 60 == 0 {
                kept = kept << 4 | u64::from(digit);
                exponent -= if point { 4 } else { 0 };
            } else {
                lost |= digit != 0;
                exponent += if point { 0 } else { 4 };
            }
        } else if *byte == b'.' && !point {
            point = true;
        } else {
            break;
        }
        at += 1;
    }
    let power = exponent_length(&text[at..], b'p');
    if power > 0 {
        let digits = &text[at + 1..at + power];
        let size = digits
            .iter()
            .filter(|b| b.is_ascii_digit())
            .fold(0i64, |size, b| (size * 10 + i64::from(b - b'0')).min(1 << 40));
        exponent += if digits[0] == b'-' { -size } else { size };
    }
    found.then(|| (round_to_double(kept, lost, exponent), &text[at + power..]))
}

/// The double closest to `kept * 2^exponent`, and the even one of two that are equally close. `lost` says that the exact
/// number is a little larger.
fn round_to_double(kept: u64, lost: bool, exponent: i64) -> f64 {
    if kept == 0 {
        return 0.0;
    }
    let shift = i64::from(kept.leading_zeros());
    let (kept, exponent) = (kept << shift, exponent - shift);
    // A double has 53 bits, and fewer below 2^-1022, because its last bit is never worth less than 2^-1074.
    let surplus = (-1074 - exponent).max(11);
    if exponent > 960 {
        return f64::INFINITY;
    }
    if surplus > 64 {
        return 0.0;
    }
    let (whole, part) = ((u128::from(kept) >> surplus) as u64, u128::from(kept) & ((1 << surplus) - 1));
    let half = 1 << (surplus - 1);
    let up = part > half || part == half && (lost || whole & 1 == 1);
    (whole + u64::from(up)) as f64 * power_of_two(exponent + surplus)
}

/// 2 to a power between -1074 and 1023.
fn power_of_two(exponent: i64) -> f64 {
    f64::from_bits(if exponent < -1022 { 1 << (exponent + 1074) } else { ((exponent + 1023) as u64) << 52 })
}

/// Whether a number can be exactly between two texts of 17 digits. Then it has at most 18 digits itself. A number whose
/// last bit is worth 2^-k has at least as many digits as 5^k, so k is at most 25.
fn can_be_halfway(n: f64) -> bool {
    let bits = n.to_bits();
    let exponent = (bits >> 52 & 0x7ff) as i32 - 1075;
    exponent + bits.trailing_zeros().min(52) as i32 >= -25
}

/// Formats a number with the fewest digits that read back as the same value. If two texts of that length are possible,
/// it takes the closest one, and the even one if both are equally close.
pub fn format(n: f64) -> String {
    if n.is_nan() {
        return "nan".into();
    }
    if n.is_infinite() {
        return if n < 0.0 { "-inf" } else { "inf" }.into();
    }
    if n == 0.0 {
        return if n.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let mut scientific = format!("{:e}", n.abs());
    // Rust takes the larger one if both are equally close. That needs at least 16 digits: with fewer, the texts lie so
    // far apart that only one of them can read back as the same number.
    let digits = scientific.find('e').unwrap_or(0).saturating_sub(1);
    if digits >= 16 && can_be_halfway(n) {
        let rounded = format!("{:.*e}", digits - 1, n.abs());
        if rounded != scientific && rounded.parse() == Ok(n.abs()) {
            scientific = rounded;
        }
    }
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let dot = exponent.parse::<i32>().unwrap_or(0) + 1;
    let count = digits.len() as i32;
    let body = if !(-5..=21).contains(&dot) {
        let fraction = if count > 1 { format!(".{}", &digits[1..]) } else { String::new() };
        let sign = if dot > 0 { '+' } else { '-' };
        format!("{}{fraction}e{sign}{:02}", &digits[..1], (dot - 1).abs())
    } else if dot <= 0 {
        format!("0.{}{digits}", "0".repeat(-dot as usize))
    } else if dot < count {
        format!("{}.{}", &digits[..dot as usize], &digits[dot as usize..])
    } else {
        format!("{digits}{}", "0".repeat((dot - count) as usize))
    };
    if n < 0.0 {
        format!("-{body}")
    } else {
        body
    }
}
