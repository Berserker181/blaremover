//! What the tests with random scripts share.

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use sharp_luau::possible::*;

pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % limit as u64) as usize
    }
    pub fn one<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
}

/// What a script prints.
#[derive(Clone, Default)]
pub struct Output(pub Rc<RefCell<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Whether a value that turned up is one of these.
pub fn is_in(kind: &str, text: &str, value: &Value) -> bool {
    let bit = match (kind, text) {
        ("nil", _) => NILS,
        ("boolean", "true") => TRUE,
        ("boolean", _) => FALSE,
        ("number", _) => NUMBER,
        ("string", _) => TEXT,
        ("table", _) => TABLE,
        ("function", _) => FUNCTION,
        _ => OTHER,
    };
    if !value.can(bit) {
        return false;
    }
    match &value.what {
        What::Numbers(range) if bit == NUMBER => {
            let number: f64 = text.parse().unwrap_or(f64::NAN);
            if number.is_nan() {
                range.nan
            } else {
                range.lo.total_cmp(&number).is_le() && number.total_cmp(&range.hi).is_le()
            }
        }
        What::Texts(texts) if bit == TEXT => texts.iter().any(|one| &**one == text.as_bytes()),
        _ => true,
    }
}
