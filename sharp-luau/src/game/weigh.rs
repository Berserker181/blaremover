//! How many bytes things take, for `--timings`. What malloc needs for itself isn't in it.
//!
//! Each of these takes the whole thing apart, as in `shape`, so that a new field can't be forgotten.

use std::mem::size_of;
use std::sync::{Arc, OnceLock};

use super::facts::{
    Asked, Back, Call, Checks, Dispatch, Does, End, File, Given, How, Id, Key, Listener, Pass, Reader, Record,
    Requires, Store, Target, Which,
};
use super::learn::Learned;
use super::links::{self, Def, Heard, Module, Typed};
use super::util::{Map, Ordered, Set};
use super::{Cause, Edit, Finding, Mistake, Place};
use crate::remotes::Reach;

/// What is shared counts for the first one that has it. These are the places of what was seen.
pub type Seen = Set<usize>;

pub trait Weigh {
    /// The bytes that this has somewhere else in memory, apart from its own size.
    fn inside(&self, seen: &mut Seen) -> usize;
}

macro_rules! weighs_nothing {
    ($($kind:ty),*) => { $(impl Weigh for $kind { fn inside(&self, _: &mut Seen) -> usize { 0 } })* };
}
weighs_nothing!(&str, usize, isize, u8, u32, u64, bool, Id, Target<'_>, Which, Reach);

impl Weigh for String {
    fn inside(&self, _: &mut Seen) -> usize {
        self.capacity()
    }
}
impl<T: Weigh> Weigh for Option<T> {
    fn inside(&self, seen: &mut Seen) -> usize {
        self.as_ref().map_or(0, |thing| thing.inside(seen))
    }
}
impl<T: Weigh> Weigh for Vec<T> {
    fn inside(&self, seen: &mut Seen) -> usize {
        self.capacity() * size_of::<T>() + self.iter().map(|thing| thing.inside(seen)).sum::<usize>()
    }
}
impl<T: Weigh> Weigh for OnceLock<T> {
    fn inside(&self, seen: &mut Seen) -> usize {
        self.get().map_or(0, |thing| thing.inside(seen))
    }
}
impl<T: Weigh> Weigh for Box<[T]> {
    fn inside(&self, seen: &mut Seen) -> usize {
        size_of_val(&**self) + self.iter().map(|thing| thing.inside(seen)).sum::<usize>()
    }
}
/// An `Arc` has two counters in front of what it holds.
const COUNTERS: usize = 2 * size_of::<usize>();

impl<T: Weigh> Weigh for Arc<T> {
    fn inside(&self, seen: &mut Seen) -> usize {
        if !seen.insert(Arc::as_ptr(self) as usize) {
            return 0;
        }
        COUNTERS + size_of::<T>() + (**self).inside(seen)
    }
}
impl<T: Weigh> Weigh for Arc<[T]> {
    fn inside(&self, seen: &mut Seen) -> usize {
        if !seen.insert(Arc::as_ptr(self).cast::<u8>() as usize) {
            return 0;
        }
        COUNTERS + size_of_val(&**self) + self.iter().map(|thing| thing.inside(seen)).sum::<usize>()
    }
}
impl Weigh for Key {
    fn inside(&self, seen: &mut Seen) -> usize {
        if seen.insert(self.as_ptr() as usize) {
            COUNTERS + self.len()
        } else {
            0
        }
    }
}
/// A hash table has a power of two places, of which it fills 7 of 8, and one more byte for each place.
fn table<T>(capacity: usize) -> usize {
    if capacity == 0 {
        return 0;
    }
    (capacity * 8 / 7).next_power_of_two() * (size_of::<T>() + 1) + 16
}
impl<K: Weigh, V: Weigh> Weigh for Map<K, V> {
    fn inside(&self, seen: &mut Seen) -> usize {
        let items: usize = self.iter().map(|(key, value)| key.inside(seen) + value.inside(seen)).sum();
        table::<(K, V)>(self.capacity()) + items
    }
}
impl<K: Weigh> Weigh for Set<K> {
    fn inside(&self, seen: &mut Seen) -> usize {
        table::<K>(self.capacity()) + self.iter().map(|key| key.inside(seen)).sum::<usize>()
    }
}
impl<K: Weigh, V: Weigh> Weigh for Ordered<K, V> {
    fn inside(&self, seen: &mut Seen) -> usize {
        let Self { places, items } = self;
        places.inside(seen) + items.inside(seen)
    }
}
impl Weigh for Box<str> {
    fn inside(&self, _: &mut Seen) -> usize {
        self.len()
    }
}
impl<A: Weigh, B: Weigh, C: Weigh> Weigh for (A, B, C) {
    fn inside(&self, seen: &mut Seen) -> usize {
        self.0.inside(seen) + self.1.inside(seen) + self.2.inside(seen)
    }
}
impl<A: Weigh, B: Weigh> Weigh for (A, B) {
    fn inside(&self, seen: &mut Seen) -> usize {
        self.0.inside(seen) + self.1.inside(seen)
    }
}

/// The parts of a thing that have something elsewhere in memory, and `_` for the rest.
macro_rules! weigh {
    ($kind:ty { $($part:ident),* $(,)? } $($rest:ident),*) => {
        impl Weigh for $kind {
            fn inside(&self, seen: &mut Seen) -> usize {
                let Self { $($part,)* $($rest: _,)* } = self;
                0 $(+ $part.inside(seen))*
            }
        }
    };
}
pub(super) use {weigh, weighs_nothing};

weigh!(Call<'_> { key, options, strings } name, module, receiver, colon, own, root, guess, money, shift, line, any, argument, certain);
weigh!(Checks<'_> { open } bits);
weigh!(Asked<'_> { call } argument, is_result);
weigh!(End<'_> { through, fields, proven } harm, param, need, line, keyed, maybe);
weigh!(Pass<'_> { call, checks, through, fields, cleaned, proven } argument, param, harm, line, certain);
weigh!(Store<'_> { key, checks, through, fields, proven } key_param, param, harm, line, unsure);
weigh!(Reader<'_> { through, does, proven } line);
weigh!(Back<'_> { stored, parts } text, amount, done);
weigh!(Record<'_> { params, calls, ends, passes, stores, registers, weak_close, weak_paid, back, accepts, typed }
    name, owner, line, method, rest, own, leak_line, stack_line, raw_line, save_line, slice, gives, returns, makes);
weigh!(File<'_> { records, siblings, twins, requires, extends, cleans, listeners, readers }
    module, number, script, reduces, watches, whole, hears_players, limited, side);
weigh!(Given<'_> { to, what });
weigh!(Dispatch<'_> { names } any, limited, checked, field);
impl Weigh for Typed<'_> {
    fn inside(&self, seen: &mut Seen) -> usize {
        if let Self::Of(_, name) = self {
            name.inside(seen)
        } else {
            0
        }
    }
}
weigh!(Module<'_> { defs, loads, holds, makes, extends, types } open, is);

weigh!(Def<'_> { params } method);
weigh!(Heard<'_> { params, call });
weigh!(links::Learned<'_> { module, patched, heard, mentioned, hears });
weigh!(Learned<'_> { file, protected, handed, before, dispatch, links } closes);
weigh!(Place { code, says } script, line);
weigh!(Edit { text, old } start, end, line);
weigh!(Finding { why, todo, place, note, path, edits } rule);
weigh!(Mistake { message, because } line, rule);
weigh!(Cause { says } script, line);

impl Weigh for Requires<'_> {
    fn inside(&self, seen: &mut Seen) -> usize {
        self.0.inside(seen)
    }
}
impl Weigh for How<'_> {
    fn inside(&self, seen: &mut Seen) -> usize {
        match self {
            Self::Certain => 0,
            Self::By(calls) => calls.inside(seen),
        }
    }
}
impl Weigh for Listener<'_> {
    fn inside(&self, seen: &mut Seen) -> usize {
        match self {
            Self::Here(_) => 0,
            Self::There(call) => call.inside(seen),
        }
    }
}
impl Weigh for Does<'_> {
    fn inside(&self, seen: &mut Seen) -> usize {
        match self {
            Self::Harm { harm: _, need: _, record: _ } => 0,
            Self::Pass { call, argument: _, text: _, certain: _, amount: _, checks } => {
                call.inside(seen) + checks.inside(seen)
            }
            Self::Return { key } => key.inside(seen),
        }
    }
}
