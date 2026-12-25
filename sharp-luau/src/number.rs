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
pub fn parse_runtime(text: &[u8]) -> Option<f64> {
    let is_space = |b: &u8| b.is_ascii_whitespace() || *b == 0x0b;
    let start = text.iter().position(|b| !is_space(b))?;
    let end = text.iter().rposition(|b| !is_space(b))? + 1;
    let text = std::str::from_utf8(&text[start..end]).ok()?;
    let (negative, body) = match text.as_bytes()[0] {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    if body.starts_with(['+', '-']) {
        return None;
    }
    let lower = body.to_ascii_lowercase();
    let value = if let Some(hex) = lower.strip_prefix("0x") {
        radix(hex, 16)?
    } else if lower == "inf" || lower == "infinity" {
        f64::INFINITY
    } else if lower == "nan" {
        f64::NAN
    } else {
        decimal(body)?
    };
    Some(if negative { -value } else { value })
}

/// Formats a number with the fewest digits that read back as the same value.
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
    let scientific = format!("{:e}", n.abs());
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
