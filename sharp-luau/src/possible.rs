//! What a value can be, as far as that is known without running anything.
//!
//! A [`Value`] is a set of values: its kinds, and for one of them something more exact, such as the limits of a number.
//! It may hold too much, but never too little. So whatever is unknown is simply every value, and nobody has to ask first
//! whether something is known.

use std::rc::Rc;
use std::sync::Arc;

use crate::ast::BinOp;
use crate::calc::Calc;
use crate::gives::{Gifts, Name};
use crate::room::Foreign;

/// Each bit is a kind that a value can have. No bit at all means that there is no value.
pub type Kinds = u16;

/// Nil, because nothing was given to the variable yet.
pub const UNSET: Kinds = 1;
pub const NIL: Kinds = 1 << 1;
pub const FALSE: Kinds = 1 << 2;
pub const TRUE: Kinds = 1 << 3;
pub const NUMBER: Kinds = 1 << 4;
pub const TEXT: Kinds = 1 << 5;
pub const TABLE: Kinds = 1 << 6;
pub const FUNCTION: Kinds = 1 << 7;
/// Something else, such as an object of Roblox.
pub const OTHER: Kinds = 1 << 8;
pub const ANY: Kinds = (1 << 9) - 1;
/// Both are nil for the script.
pub const NILS: Kinds = NIL | UNSET;
/// What counts as "no" in a condition.
pub const NO: Kinds = NILS | FALSE;

/// More texts than this are just "text".
const TEXTS: usize = 8;
/// Longer ones aren't put together.
pub(crate) const LONGEST: usize = 1000;
/// With more fields than this, a table can have any.
pub const FIELDS: usize = 64;

/// The numbers from `lo` to `hi`, and maybe "not a number". Minus zero comes before zero.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub lo: f64,
    pub hi: f64,
    pub nan: bool,
}

impl PartialEq for Range {
    fn eq(&self, other: &Self) -> bool {
        self.lo.to_bits() == other.lo.to_bits() && self.hi.to_bits() == other.hi.to_bits() && self.nan == other.nan
    }
}

fn least(a: f64, b: f64) -> f64 {
    if a.total_cmp(&b).is_le() {
        a
    } else {
        b
    }
}
fn most(a: f64, b: f64) -> f64 {
    if a.total_cmp(&b).is_ge() {
        a
    } else {
        b
    }
}

impl Range {
    pub const ALL: Self = Self { lo: f64::NEG_INFINITY, hi: f64::INFINITY, nan: true };
    const NONE: Self = Self { lo: f64::INFINITY, hi: f64::NEG_INFINITY, nan: false };

    pub fn one(number: f64) -> Self {
        if number.is_nan() {
            Self { nan: true, ..Self::NONE }
        } else {
            Self { lo: number, hi: number, nan: false }
        }
    }
    /// Has nothing but maybe "not a number".
    fn is_empty(&self) -> bool {
        self.lo > self.hi
    }
    pub fn single(&self) -> Option<f64> {
        if self.is_empty() && self.nan {
            return Some(f64::NAN);
        }
        (self.lo.to_bits() == self.hi.to_bits() && !self.nan).then_some(self.lo)
    }
    fn join(&self, other: &Self) -> Self {
        Self { lo: least(self.lo, other.lo), hi: most(self.hi, other.hi), nan: self.nan || other.nan }
    }
    /// What is in both, or nothing.
    fn meet(&self, other: &Self) -> Option<Self> {
        let both = Self { lo: most(self.lo, other.lo), hi: least(self.hi, other.hi), nan: self.nan && other.nan };
        let both = if both.is_empty() { Self { nan: both.nan, ..Self::NONE } } else { both };
        (!both.is_empty() || both.nan).then_some(both)
    }
    /// With both zeros, if one of them is an end. They are equal for a comparison.
    fn with_zeros(self) -> Self {
        let lo = if self.lo == 0.0 { -0.0 } else { self.lo };
        let hi = if self.hi == 0.0 { 0.0 } else { self.hi };
        Self { lo, hi, ..self }
    }

    /// The limits of a calculation. All of these only grow or only shrink with each side, so the ends say it all.
    fn calculate(&self, op: BinOp, other: &Self, calc: &Calc) -> Self {
        if let (Some(a), Some(b)) = (self.single(), other.single()) {
            return calc.number(op, a, b).map_or(Self::ALL, Self::one);
        }
        let has_zero = other.lo <= 0.0 && other.hi >= 0.0;
        let is_simple = matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) || op == BinOp::Div && !has_zero;
        if !is_simple || self.is_empty() || other.is_empty() {
            return Self::ALL;
        }
        let mut found = Self { nan: self.nan || other.nan, ..Self::NONE };
        for a in [self.lo, self.hi] {
            for b in [other.lo, other.hi] {
                match calc.number(op, a, b) {
                    Some(number) if !number.is_nan() => found = found.join(&Self::one(number)),
                    _ => return Self::ALL,
                }
            }
        }
        // Infinity times zero in the middle.
        let endless = |one: &Self| one.lo.is_infinite() || one.hi.is_infinite();
        let zero = |one: &Self| one.lo <= 0.0 && one.hi >= 0.0;
        found.nan |= op == BinOp::Mul && (endless(self) && zero(other) || endless(other) && zero(self));
        found.nan |= op == BinOp::Div && endless(self) && endless(other);
        found
    }

    fn describe(&self) -> String {
        let calc = Calc::default();
        let show = |number: f64| calc.text(number);
        // "above 5" is kept as the first number after 5.
        let short = |number: f64, near: f64| near.is_finite() && show(near).len() < show(number).len();
        let least = match self.lo {
            f64::NEG_INFINITY => None,
            lo if short(lo, lo.next_down()) => Some((format!("above {}", show(lo.next_down())), false)),
            lo => Some((format!("at least {}", show(lo)), true)),
        };
        let most = match self.hi {
            f64::INFINITY => None,
            hi if short(hi, hi.next_up()) => Some((format!("below {}", show(hi.next_up())), false)),
            hi => Some((format!("at most {}", show(hi)), true)),
        };
        let number = match (least, most) {
            _ if self.is_empty() => return "not a number (nan)".into(),
            _ if self.lo == self.hi => show(self.lo + 0.0),
            (Some((_, true)), Some((_, true))) => format!("between {} and {}", show(self.lo), show(self.hi)),
            (Some((least, _)), Some((most, _))) => format!("{least} and {most}"),
            (Some((one, _)), None) | (None, Some((one, _))) => one,
            (None, None) => return "a number".into(),
        };
        if self.nan {
            format!("{number}, or not a number (nan)")
        } else {
            number
        }
    }
}

/// The name of a field.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Text(Rc<[u8]>),
    /// As its bits.
    Number(u64),
}

impl Key {
    pub fn number(number: f64) -> Option<Self> {
        // Zero and minus zero are the same field.
        (!number.is_nan()).then(|| Self::Number((number + 0.0).to_bits()))
    }
    pub(crate) fn of(name: &Name) -> Self {
        match name {
            Name::Text(text) => Self::Text(text.as_bytes().into()),
            Name::Number(bits) => Self::Number(*bits),
        }
    }
    pub(crate) fn name(&self) -> Option<Name> {
        Some(match self {
            Self::Text(text) => Name::Text(std::str::from_utf8(text).ok()?.into()),
            Self::Number(bits) => Name::Number(*bits),
        })
    }
    fn value(&self) -> Value {
        match self {
            Self::Text(text) => Value::text(text.clone()),
            Self::Number(bits) => Value::number(f64::from_bits(*bits)),
        }
    }
}

/// What is in a table.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Sorted by their names.
    pub fields: Vec<(Key, Value)>,
    /// What every other field can be.
    pub rest: Value,
}

impl Shape {
    pub fn empty() -> Self {
        Self { fields: Vec::new(), rest: Value::kinds(NIL) }
    }
    pub fn field(&self, key: &Key) -> &Value {
        self.fields.binary_search_by(|(name, _)| name.cmp(key)).map_or(&self.rest, |at| &self.fields[at].1)
    }
    pub fn set(&mut self, key: Key, value: Value) {
        match self.fields.binary_search_by(|(name, _)| name.cmp(&key)) {
            Ok(at) => self.fields[at].1 = value,
            Err(at) => self.fields.insert(at, (key, value)),
        }
    }
    /// What a field can be whose name isn't known.
    pub fn some_field(&self, lost: &mut Vec<u32>) -> Value {
        self.fields.iter().fold(self.rest.join(&Value::kinds(NIL), lost), |all, (_, value)| all.join(value, lost))
    }
    fn with(&self, other: &Self, both: &mut dyn FnMut(&Value, &Value) -> Value) -> Self {
        let mut fields = Vec::with_capacity(self.fields.len().max(other.fields.len()));
        fields.extend(self.fields.iter().map(|(key, value)| (key.clone(), both(value, other.field(key)))));
        let is_new = |key: &Key| self.fields.binary_search_by(|(name, _)| name.cmp(key)).is_err();
        let more = other.fields.iter().filter(|(key, _)| is_new(key));
        let before = fields.len();
        fields.extend(more.map(|(key, value)| (key.clone(), both(&self.rest, value))));
        if fields.len() > before {
            fields.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        }
        Self { fields, rest: both(&self.rest, &other.rest) }
    }
    pub fn join(&self, other: &Self, lost: &mut Vec<u32>) -> Self {
        self.with(other, &mut |a, b| a.join(b, lost))
    }
    pub fn widen(&self, next: &Self, lost: &mut Vec<u32>) -> Self {
        self.with(next, &mut |a, b| a.widen(b, lost))
    }
    /// The names that can be looked up here with a result, or else the values that are in this list.
    pub fn members(&self, is_name: bool) -> Option<Value> {
        if is_name {
            return self.keys();
        }
        let all = self.some_field(&mut Vec::new()).only(!NILS);
        (!all.can(TABLE | FUNCTION | OTHER)).then_some(all)
    }
    /// The names of all fields that can be there, unless there can be others.
    fn keys(&self) -> Option<Value> {
        if self.rest.can(!NILS) {
            return None;
        }
        let mut there = self.fields.iter().filter(|(_, value)| value.can(!NILS)).map(|(key, _)| key.value());
        let first = there.next().unwrap_or(Value::NONE);
        Some(there.fold(first, |all, key| all.join(&key, &mut Vec::new())))
    }
}

/// Something more exact about one of the kinds.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Open,
    Numbers(Range),
    /// Sorted.
    Texts(Rc<[Rc<[u8]>]>),
    /// The last table that was made at this place. What is in it changes from place to place, so the state has that.
    Site(u32),
    /// A table that a function just made, and that nobody else has.
    Fresh(Rc<Shape>),
    /// This holds for the table at any time, because the script never does anything else with it.
    Fixed(Rc<Shape>),
    /// The number of a function in the tree.
    Function(u32),
    /// An object of this class, or also of a class that is made from it.
    Object(Rc<str>, bool),
    /// What the module of this name returns. That can be of any kind.
    Module(Rc<str>),
    /// A table of another script, and nobody in the whole game ever changes what is known of it.
    Import(Rc<Import>),
    /// A function of another script that the interpreter can run.
    Foreign(Rc<Foreign>),
}

/// See [`What::Import`]. Each table of a module is only made once for a check.
#[derive(Debug)]
pub struct Import {
    pub shape: Rc<Shape>,
    pub gifts: Arc<Gifts>,
}

impl PartialEq for Import {
    fn eq(&self, other: &Self) -> bool {
        self.gifts.print == other.gifts.print
    }
}

impl What {
    fn kind(&self) -> Kinds {
        match self {
            Self::Open => 0,
            Self::Numbers(_) => NUMBER,
            Self::Texts(_) => TEXT,
            Self::Site(_) | Self::Fresh(_) | Self::Fixed(_) => TABLE,
            Self::Import(_) => TABLE,
            Self::Function(_) | Self::Foreign(_) => FUNCTION,
            Self::Object(..) => OTHER,
            Self::Module(_) => ANY,
        }
    }
    /// For two of the same kind.
    fn join(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Numbers(a), Self::Numbers(b)) => Self::Numbers(a.join(b)),
            (Self::Texts(a), Self::Texts(b)) => {
                let mut all: Vec<_> = a.iter().chain(b.iter()).cloned().collect();
                all.sort_unstable();
                all.dedup();
                if all.len() > TEXTS {
                    Self::Open
                } else {
                    Self::Texts(all.into())
                }
            }
            (Self::Object(a, x), Self::Object(b, y)) if a == b => Self::Object(a.clone(), *x && *y),
            _ if self == other => self.clone(),
            _ => Self::Open,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub kinds: Kinds,
    pub what: What,
}

impl Value {
    /// No value at all: whoever should give it never did so far.
    pub const NONE: Self = Self { kinds: 0, what: What::Open };
    pub const ALL: Self = Self { kinds: ANY, what: What::Open };

    pub fn kinds(kinds: Kinds) -> Self {
        Self { kinds, what: What::Open }
    }
    pub fn new(what: What) -> Self {
        Self { kinds: what.kind(), what }.simple()
    }
    pub fn number(number: f64) -> Self {
        Self::new(What::Numbers(Range::one(number)))
    }
    pub fn range(range: Range) -> Self {
        Self::new(What::Numbers(range))
    }
    pub fn text(text: Rc<[u8]>) -> Self {
        Self::new(What::Texts([text].into()))
    }
    pub fn bool(is: bool) -> Self {
        Self::kinds(if is { TRUE } else { FALSE })
    }
    pub fn answer(is: Option<bool>) -> Self {
        is.map_or(Self::kinds(TRUE | FALSE), Self::bool)
    }
    fn simple(mut self) -> Self {
        let says_nothing = matches!(&self.what, What::Numbers(range) if *range == Range::ALL);
        if says_nothing || self.what.kind() & self.kinds == 0 {
            self.what = What::Open;
        }
        self
    }

    pub fn is_any(&self) -> bool {
        self.kinds == ANY && self.what == What::Open
    }
    pub fn is_none(&self) -> bool {
        self.kinds == 0
    }
    pub fn can(&self, kinds: Kinds) -> bool {
        self.kinds & kinds != 0
    }
    /// It has one of these kinds for sure.
    pub fn is(&self, kinds: Kinds) -> bool {
        self.kinds != 0 && self.kinds & !kinds == 0
    }
    /// Whether all of these count as true, or none of them.
    pub fn holds(&self) -> Option<bool> {
        match (self.can(NO), self.can(!NO)) {
            (false, true) => Some(true),
            (true, false) => Some(false),
            _ => None,
        }
    }
    pub fn only(mut self, kinds: Kinds) -> Self {
        self.kinds &= kinds;
        self.simple()
    }
    pub fn site(&self) -> Option<u32> {
        if let What::Site(site) = self.what {
            Some(site)
        } else {
            None
        }
    }
    /// From here on, somebody gave it.
    pub fn given(mut self) -> Self {
        if self.can(UNSET) && self.kinds != ANY {
            self.kinds = self.kinds & !UNSET | NIL;
        }
        self
    }
    /// The number, if there is only one.
    pub fn single_number(&self) -> Option<f64> {
        match &self.what {
            What::Numbers(range) if self.kinds == NUMBER => range.single(),
            _ => None,
        }
    }
    pub fn single_text(&self) -> Option<&Rc<[u8]>> {
        match &self.what {
            What::Texts(texts) if self.kinds == TEXT && texts.len() == 1 => texts.first(),
            _ => None,
        }
    }
    /// There is only one such value, and it is one that a script can write down.
    pub fn is_constant(&self) -> bool {
        self.is(NILS)
            || self.is(TRUE)
            || self.is(FALSE)
            || self.single_number().is_some()
            || self.single_text().is_some()
    }
    pub fn key(&self) -> Option<Key> {
        self.single_text().map(|text| Key::Text(text.clone())).or_else(|| Key::number(self.single_number()?))
    }
    fn numbers(&self) -> Range {
        match &self.what {
            What::Numbers(range) => *range,
            _ => Range::ALL,
        }
    }

    /// What is possible if it can be either of these. Tables that aren't followed any more after this are in `lost`.
    pub fn join(&self, other: &Self, lost: &mut Vec<u32>) -> Self {
        if self == other {
            return self.clone();
        }
        // What is left of one side's exact part, next to all that the other side can be.
        let left = |one: &Self, other: &Self| match one.what.kind() {
            kind if !other.can(kind) => one.what.clone(),
            kind if other.what.kind() == kind => one.what.join(&other.what),
            _ => What::Open,
        };
        let what = match (left(self, other), left(other, self)) {
            (What::Open, what) | (what, What::Open) => what,
            (a, b) if a.kind() == b.kind() => a,
            // There is room for one of them. A table has to be followed, or nothing is known about it from here on.
            (What::Site(site), _) | (_, What::Site(site)) => What::Site(site),
            _ => What::Open,
        };
        let both = Self { kinds: self.kinds | other.kinds, what }.simple();
        lost.extend([self, other].iter().filter_map(|one| one.site()).filter(|site| both.site() != Some(*site)));
        both
    }

    /// Like [`Self::join`] with what comes next, but whatever still grows gets no limit at all, so this comes to an end.
    pub fn widen(&self, next: &Self, lost: &mut Vec<u32>) -> Self {
        let both = self.join(next, lost);
        let what = match (&self.what, &both.what) {
            _ if !self.can(both.what.kind()) => return both,
            (What::Numbers(before), What::Numbers(after)) => What::Numbers(Range {
                lo: if after.lo < before.lo { f64::NEG_INFINITY } else { after.lo },
                hi: if after.hi > before.hi { f64::INFINITY } else { after.hi },
                nan: after.nan,
            }),
            (What::Texts(before), What::Texts(after)) if before != after => What::Open,
            _ => return both,
        };
        Self { what, ..both }.simple()
    }

    /// What is in both, for example what was known before and what a condition says.
    pub fn meet(&self, other: &Self) -> Self {
        let kinds = self.kinds & other.kinds;
        let what = match (&self.what, &other.what) {
            (What::Numbers(a), What::Numbers(b)) => match a.meet(b) {
                Some(range) => What::Numbers(range),
                None => return Self::kinds(kinds & !NUMBER),
            },
            (What::Texts(a), What::Texts(b)) => {
                let both: Vec<_> = a.iter().filter(|text| b.contains(text)).cloned().collect();
                if both.is_empty() {
                    return Self::kinds(kinds & !TEXT);
                }
                What::Texts(both.into())
            }
            (What::Open, what) => what.clone(),
            (what, What::Open) => what.clone(),
            (one, other) if one.kind() & kinds == 0 => other.clone(),
            (one, _) => one.clone(),
        };
        Self { kinds, what }.simple()
    }

    /// Without one certain value, if that can be said.
    pub fn without(self, other: &Self) -> Self {
        let kinds = self.kinds;
        if let (What::Texts(texts), Some(text)) = (&self.what, other.single_text()) {
            let left: Vec<_> = texts.iter().filter(|one| *one != text).cloned().collect();
            if left.is_empty() {
                return Self::kinds(kinds & !TEXT);
            }
            return Self { kinds, what: What::Texts(left.into()) };
        }
        if let (What::Numbers(range), Some(number)) = (&self.what, other.single_number()) {
            let lo = if range.lo == number { number.next_up() } else { range.lo };
            let hi = if range.hi == number { number.next_down() } else { range.hi };
            if range.lo == number && range.hi == number || lo > hi {
                let left = kinds & if range.nan { ANY } else { !NUMBER };
                return Self { kinds: left, what: What::Numbers(Range { nan: true, ..Range::NONE }) }.simple();
            }
            return Self { kinds, what: What::Numbers(Range { lo, hi, nan: range.nan }) };
        }
        match other.kinds {
            kind if other.is(NILS) => self.only(!(kind | NILS)),
            TRUE | FALSE => self.only(!other.kinds),
            _ => self,
        }
    }

    /// What it can be if it is below this limit, or above it. "Not a number" gives a no to every such question.
    pub fn beside(self, limit: &Self, is_below: bool, or_equal: bool, or_nan: bool) -> Self {
        if limit.is(TEXT) {
            return self.only(TEXT);
        }
        // Comparing the size of these stops with an error.
        let left = self.only(!(NO | TRUE | FUNCTION));
        if !limit.is(NUMBER) {
            return left;
        }
        // Every other kind next to a number stops as well.
        let left = left.only(NUMBER);
        let limit = limit.numbers();
        if or_nan && limit.nan || limit.is_empty() {
            return left;
        }
        let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
        match (is_below, or_equal) {
            (true, true) => hi = limit.hi,
            (true, false) => hi = limit.hi.next_down(),
            (false, true) => lo = limit.lo,
            (false, false) => lo = limit.lo.next_up(),
        }
        if is_below && !or_equal && limit.hi == f64::NEG_INFINITY || !is_below && !or_equal && limit.lo == f64::INFINITY
        {
            return if or_nan { left.meet(&Self::number(f64::NAN)) } else { Self::NONE };
        }
        left.meet(&Self::range(Range { lo, hi, nan: or_nan }.with_zeros()))
    }

    /// What a loop counts through.
    pub fn counted(from: &Self, to: &Self, step: &Self) -> Self {
        if from.is_none() || to.is_none() || step.is_none() {
            return Self::NONE;
        }
        let (from, to, step) = (from.numbers(), to.numbers(), step.numbers());
        let (lo, hi) = if step.lo > 0.0 {
            (from.lo, to.hi)
        } else if step.hi < 0.0 {
            (to.lo, from.hi)
        } else {
            (least(from.lo, to.lo), most(from.hi, to.hi))
        };
        if lo > hi {
            // There is no round at all.
            return Self::kinds(NUMBER);
        }
        Self::range(Range { lo, hi, nan: false })
    }

    /// `-a`
    pub fn negated(value: &Self, calc: &Calc) -> Self {
        // Zero would lose its sign if it was taken away from zero.
        Self::calculate(BinOp::Mul, value, &Self::number(-1.0), calc)
    }

    /// What something can be that equals this. Zero equals minus zero, but that isn't the same.
    pub fn equals(mut self) -> Self {
        if self.can(NILS) {
            self.kinds |= NILS;
        }
        self.what = match self.what {
            What::Numbers(range) if !range.is_empty() => What::Numbers(Range { nan: false, ..range }.with_zeros()),
            What::Texts(texts) => What::Texts(texts),
            _ => What::Open,
        };
        self
    }

    /// `a + b` and the like.
    pub fn calculate(op: BinOp, a: &Self, b: &Self, calc: &Calc) -> Self {
        if a.is_none() || b.is_none() {
            return Self::NONE;
        }
        if op == BinOp::Concat {
            return Self::joined(a, b, calc);
        }
        // What a table or an object does here, only its maker knows.
        if a.can(TABLE | OTHER) || b.can(TABLE | OTHER) {
            return Self::ALL;
        }
        // Nil, yes, no and functions stop here with an error. A text may be a number.
        if a.can(TEXT) || b.can(TEXT) {
            return Self::kinds(NUMBER);
        }
        Self { kinds: NUMBER, what: What::Numbers(a.numbers().calculate(op, &b.numbers(), calc)) }.simple()
    }

    fn joined(a: &Self, b: &Self, calc: &Calc) -> Self {
        if a.can(TABLE | OTHER) || b.can(TABLE | OTHER) {
            return Self::ALL;
        }
        let (Some(one), Some(other)) = (a.texts(calc), b.texts(calc)) else { return Self::kinds(TEXT) };
        let too_long = |a: &Rc<[u8]>, b: &Rc<[u8]>| a.len() + b.len() > LONGEST;
        if one.len() * other.len() > TEXTS || one.iter().any(|a| other.iter().any(|b| too_long(a, b))) {
            return Self::kinds(TEXT);
        }
        let mut all: Vec<Rc<[u8]>> = Vec::new();
        for a in &one {
            all.extend(other.iter().map(|b| [&a[..], &b[..]].concat().into()));
        }
        all.sort_unstable();
        all.dedup();
        Self { kinds: TEXT, what: What::Texts(all.into()) }
    }

    /// All texts that joining can take from it.
    fn texts(&self, calc: &Calc) -> Option<Vec<Rc<[u8]>>> {
        match &self.what {
            What::Texts(texts) if !self.can(NUMBER) => Some(texts.to_vec()),
            What::Numbers(range) if !self.can(TEXT) => Some(vec![calc.text(range.single()?).into_bytes().into()]),
            _ => None,
        }
    }

    /// What `tostring` gives.
    pub fn shown(&self, calc: &Calc) -> Self {
        let word = |word: &str| Self::text(word.as_bytes().into());
        match self.kinds {
            0 => Self::NONE,
            kinds if kinds & !NILS == 0 => word("nil"),
            TRUE => word("true"),
            FALSE => word("false"),
            _ if self.is(NUMBER | TEXT) => self.texts(calc).map_or(Self::kinds(TEXT), |mut texts| {
                texts.dedup();
                Self { kinds: TEXT, what: What::Texts(texts.into()) }
            }),
            _ => Self::kinds(TEXT),
        }
    }

    pub fn is_equal(&self, other: &Self) -> Option<bool> {
        if self.is_none() || other.is_none() {
            return None;
        }
        let same = |kinds: Kinds| if kinds & NILS != 0 { kinds | NILS } else { kinds };
        if same(self.kinds) & same(other.kinds) == 0 {
            return Some(false);
        }
        if self.is(NILS) && other.is(NILS) || self.kinds == other.kinds && matches!(self.kinds, TRUE | FALSE) {
            return Some(true);
        }
        let (what, is_one) = match (&self.what, &other.what) {
            (What::Numbers(a), What::Numbers(b)) => {
                let is_apart = a.is_empty() || b.is_empty() || a.hi < b.lo || b.hi < a.lo;
                (is_apart, a.single().is_some() && b.single().is_some())
            }
            (What::Texts(a), What::Texts(b)) => (!a.iter().any(|text| b.contains(text)), a.len() == 1 && b.len() == 1),
            (What::Site(a), What::Site(b)) => (a != b, a == b),
            _ => return None,
        };
        // Everything else that they can be differs anyway.
        let kind = self.what.kind();
        if what {
            return (same(self.kinds) & same(other.kinds) & !kind == 0).then_some(false);
        }
        (is_one && self.kinds == kind && other.kinds == kind).then_some(true)
    }

    /// `a < b`, or `a <= b`.
    pub fn is_below(&self, other: &Self, or_equal: bool) -> Option<bool> {
        if let (Some(a), Some(b)) = (self.single_text(), other.single_text()) {
            return Some(if or_equal { a <= b } else { a < b });
        }
        // Comparing a number with anything else stops with an error.
        let is_number = self.is(NUMBER) && other.can(NUMBER) || self.can(NUMBER) && other.is(NUMBER);
        if !is_number {
            return None;
        }
        let (a, b) = (self.numbers(), other.numbers());
        let below = |a: f64, b: f64| if or_equal { a <= b } else { a < b };
        if a.is_empty() || b.is_empty() || !below(a.lo, b.hi) {
            return Some(false);
        }
        (!a.nan && !b.nan && below(a.hi, b.lo)).then_some(true)
    }

    /// In words, such as "between 1 and 10".
    pub fn describe(&self) -> String {
        if self.is_none() {
            return "nothing".into();
        }
        if let What::Module(name) = &self.what {
            return format!("what the module {name} returns");
        }
        let all = [
            (NILS, "nil"),
            (TRUE, "true"),
            (FALSE, "false"),
            (NUMBER, "a number"),
            (TEXT, "text"),
            (TABLE, "a table"),
            (FUNCTION, "a function"),
            (OTHER, "an object"),
        ];
        let missing: Vec<&str> = all.iter().filter(|(kind, _)| !self.can(*kind)).map(|(_, name)| *name).collect();
        if self.what == What::Open && missing.len() <= 2 {
            return match missing.as_slice() {
                [] => "anything".into(),
                ["nil", "false"] => "neither nil nor false".into(),
                _ => format!("anything but {}", missing.join(" or ")),
            };
        }
        let mut words: Vec<String> = Vec::new();
        for (kind, name) in all.into_iter().filter(|(kind, _)| self.can(*kind)) {
            match &self.what {
                What::Numbers(range) if kind == NUMBER => words.push(range.describe()),
                What::Texts(texts) if kind == TEXT => {
                    words.extend(texts.iter().map(|text| {
                        let text = String::from_utf8_lossy(text);
                        let short: String = text.chars().take(40).collect();
                        format!("\"{short}{}\"", if short.len() < text.len() { "..." } else { "" })
                    }));
                }
                What::Object(class, _) if kind == OTHER => {
                    let article = if class.starts_with(['A', 'E', 'I', 'O']) { "an" } else { "a" };
                    words.push(format!("{article} {class}"));
                }
                _ => words.push(name.to_owned()),
            }
        }
        words.join(" or ")
    }
}
