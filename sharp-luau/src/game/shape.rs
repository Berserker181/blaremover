//! What makes two facts the same for other scripts: everything except the lines.
//!
//! A new line at the top of a script moves everything below it. Nothing that other scripts rely on is different then,
//! so they aren't checked again for it. Whoever tells a line to the person says so with `Ask::shows`.
//!
//! Each of these takes the whole thing apart, so that a new field can't be forgotten: it doesn't compile.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::facts::{
    Asked, Back, Call, Checks, Dispatch, Does, End, File, Given, How, Listener, Pass, Reader, Record, Store,
};
use super::links::Module;
use super::util::{Map, Set};

/// A number for a thing. Two different things practically never have the same one.
pub fn print(thing: &(impl Hash + ?Sized)) -> u64 {
    let mut hasher = DefaultHasher::new();
    thing.hash(&mut hasher);
    hasher.finish()
}

/// A set has no order, so it gets one.
fn sorted<'s, 'a>(set: &'s Set<&'a str>) -> Vec<&'s &'a str> {
    let mut all: Vec<_> = set.iter().collect();
    all.sort_unstable();
    all
}

impl Hash for Checks<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self { bits, open } = self;
        (bits, open.as_ref().map(|open| sorted(open))).hash(state);
    }
}

impl Hash for Call<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self {
            name,
            module,
            receiver,
            colon,
            own,
            root,
            guess,
            money,
            key,
            shift,
            line: _,
            any,
            options,
            strings,
            argument,
            certain,
        } = self;
        (name, module, receiver, colon, own, root, guess, money, key).hash(state);
        (shift, any, options, strings, argument, certain).hash(state);
    }
}

impl Hash for Asked<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self { call, argument, is_result } = self;
        (call, argument, is_result).hash(state);
    }
}

impl Hash for How<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Self::Certain => 0u8.hash(state),
            Self::By(calls) => (1u8, calls).hash(state),
        }
    }
}

impl Hash for End<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self { harm, param, need, line: _, keyed, through, maybe, fields, proven } = self;
        (harm, param, need, keyed, through, maybe, fields, proven).hash(state);
    }
}

impl Hash for Pass<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self { call, argument, param, harm, line: _, checks, through, certain, fields, cleaned, proven } = self;
        (call, argument, param, harm, checks, through, certain, fields, cleaned, proven).hash(state);
    }
}

impl Hash for Store<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self { key, key_param, param, harm, line: _, checks, through, unsure, fields, proven } = self;
        (key, key_param, param, harm, checks, through, unsure, fields, proven).hash(state);
    }
}

impl Hash for Reader<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self { line: _, through, does, proven } = self;
        (through, proven).hash(state);
        match does {
            // The record is a position in its script. Whoever needs it adds the function itself.
            Does::Harm { harm, need, record } => (0u8, harm, need, record.is_some()).hash(state),
            Does::Pass { call, argument, text, certain, amount, checks } => {
                (1u8, call, argument, text, certain, amount, checks).hash(state);
            }
            Does::Return { key } => (2u8, key).hash(state),
        }
    }
}

impl Hash for Back<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self { text, amount, done, stored, parts } = self;
        (text, amount, done, stored, parts).hash(state);
    }
}

impl Hash for Record<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self {
            name,
            owner,
            params,
            line: _,
            method,
            rest,
            own,
            calls,
            ends,
            passes,
            stores,
            registers,
            leak_line,
            stack_line,
            raw_line,
            save_line,
            weak_close,
            weak_paid,
            slice,
            back,
            gives,
            accepts,
            returns,
            makes,
            typed,
        } = self;
        (name, owner, params, method, rest, own).hash(state);
        (calls, ends, passes, stores, registers).hash(state);
        [leak_line, stack_line, raw_line, save_line].map(|line| line.is_some()).hash(state);
        (weak_close, weak_paid, slice, back, gives, accepts, returns, makes, typed).hash(state);
    }
}

/// What a script says about itself as a whole. Its functions, listeners and readers are asked for one by one.
pub fn head(file: &File) -> u64 {
    let File {
        module,
        number: _,
        script: _,
        records: _,
        siblings: _,
        twins: _,
        requires,
        extends: _, // The bases are asked for their children.
        cleans: _,
        reduces,
        watches,
        listeners: _,
        readers: _,
        whole: _,
        hears_players: _, // Only the script itself uses it, and where it runs.
        limited,
        side: _,
    } = file;
    print(&(module, requires, reduces, watches, limited))
}

/// Without the lines, and without a function that is only a position. `function` makes a number for it.
pub fn listener(listener: &Listener, function: impl Fn(usize) -> u64) -> u64 {
    match listener {
        Listener::Here(index) => print(&(0u8, function(*index))),
        Listener::There(call) => print(&(1u8, call)),
    }
}

pub fn given(given: &Given, function: impl Fn(usize) -> u64) -> u64 {
    let Given { to, what } = given;
    print(&(to, listener(what, function)))
}

pub fn dispatch(dispatch: &Dispatch) -> u64 {
    let Dispatch { names, any, limited, checked, field } = dispatch;
    print(&(sorted(names), any, limited, checked, field))
}

/// A map has no order, so it gets one.
pub fn by_name<'m, 'a, V>(all: &'m Map<&'a str, V>) -> Vec<(&'m &'a str, &'m V)> {
    let mut all: Vec<_> = all.iter().collect();
    all.sort_unstable_by_key(|(name, _)| **name);
    all
}

/// The functions that a module gives to others.
pub fn module(module: &Module) -> u64 {
    let Module { open, defs, loads: _, is, holds, makes, extends, types } = module;
    print(&(open, by_name(defs), is, by_name(holds), by_name(makes), extends, types))
}
