//! Tables: an array part for 1..n and an insertion-ordered hash part.

use std::cell::Cell;

use crate::value::{TableId, Value};

const EMPTY: u32 = u32::MAX;

#[derive(Default)]
pub struct Table {
    array: Vec<Value>,
    /// Hash entries in insertion order. Removal only clears the value, so a
    /// traversal can remove entries safely; growth drops cleared ones.
    entries: Vec<(Value, Value)>,
    /// Open-addressed positions into `entries`.
    slots: Vec<u32>,
    /// Where `len` found the end last time, or zero.
    last_len: Cell<u32>,
    pub meta: Option<TableId>,
    pub readonly: bool,
}

/// Returned when a key given to `next` is not in the table.
#[derive(Debug)]
pub struct InvalidKey;

fn hash(key: Value) -> u32 {
    let mix = |x: u64| (x.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) as u32;
    let tagged = |tag: u64, index: u32| mix(tag << 32 | u64::from(index));
    match key {
        Value::Str(id) => mix(u64::from(id.index)),
        // -0 and 0 are the same key.
        Value::Number(n) => mix((n + 0.0).to_bits() ^ ((n + 0.0).to_bits() >> 29)),
        Value::Bool(b) => 1 + u32::from(b),
        Value::Table(id) => tagged(1, id.index),
        Value::Function(id) => tagged(2, id.index),
        Value::Thread(id) => tagged(3, id.index),
        Value::Buffer(id) => tagged(4, id.index),
        Value::Userdata(id) => tagged(5, id.index),
        Value::Vector(v) => v.iter().fold(7, |h, c| mix(u64::from(h) << 32 | u64::from((c + 0.0).to_bits()))),
        Value::Nil | Value::Cell(_) | Value::Dead => 0,
    }
}

/// The position in the array part that `n` would have, if it is a valid one.
fn array_index(n: f64) -> Option<usize> {
    let index = n as u32;
    (f64::from(index) == n && index > 0).then(|| index as usize - 1)
}

impl Table {
    pub fn with_capacity(array: usize, hash: usize) -> Self {
        let mut table = Self { array: Vec::with_capacity(array), ..Self::default() };
        if hash > 0 {
            table.entries.reserve(hash);
            table.rebuild_slots(hash);
        }
        table
    }

    pub fn from_array(array: Vec<Value>) -> Self {
        Self { array, ..Self::default() }
    }

    /// Approximate memory use in bytes.
    pub fn size(&self) -> usize {
        96 + self.array.capacity() * 16 + self.entries.capacity() * 32 + self.slots.capacity() * 4
    }

    pub fn array(&self) -> &[Value] {
        &self.array
    }

    pub(crate) fn array_mut(&mut self) -> &mut [Value] {
        &mut self.array
    }

    pub(crate) fn entries(&self) -> &[(Value, Value)] {
        &self.entries
    }

    pub(crate) fn entries_mut(&mut self) -> &mut [(Value, Value)] {
        &mut self.entries
    }

    fn find(&self, key: Value) -> Option<usize> {
        if self.slots.is_empty() {
            return None;
        }
        let mask = self.slots.len() - 1;
        let mut slot = hash(key) as usize & mask;
        loop {
            let entry = self.slots[slot];
            if entry == EMPTY {
                return None;
            }
            if self.entries[entry as usize].0 == key {
                return Some(entry as usize);
            }
            slot = (slot + 1) & mask;
        }
    }

    pub fn get(&self, key: Value) -> Value {
        if let Value::Number(n) = key {
            if let Some(value) = array_index(n).and_then(|i| self.array.get(i)) {
                return *value;
            }
        }
        self.find(key).map_or(Value::Nil, |i| self.entries[i].1)
    }

    pub fn get_index(&self, index: usize) -> Value {
        match index.checked_sub(1).and_then(|i| self.array.get(i)) {
            Some(value) => *value,
            None => self.find(Value::Number(index as f64)).map_or(Value::Nil, |i| self.entries[i].1),
        }
    }

    /// Overwrites the value of a key that already has one. This is the fast
    /// path for assignments, which then need no metamethod check.
    pub fn replace(&mut self, key: Value, value: Value) -> bool {
        if let Value::Number(n) = key {
            if let Some(slot) = array_index(n).and_then(|i| self.array.get_mut(i)) {
                let present = !slot.is_nil();
                if present {
                    *slot = value;
                }
                return present;
            }
        }
        match self.find(key) {
            Some(i) if !self.entries[i].1.is_nil() => {
                self.entries[i].1 = value;
                true
            }
            _ => false,
        }
    }

    /// Stores a value. The key must not be `nil` or NaN. Returns roughly how
    /// many bytes the table grew by.
    pub fn set(&mut self, key: Value, value: Value) -> usize {
        if let Value::Number(n) = key {
            if let Some(index) = array_index(n) {
                if let Some(slot) = self.array.get_mut(index) {
                    *slot = value;
                    return 0;
                }
                if index == self.array.len() && !value.is_nil() {
                    return self.push(value);
                }
            }
        }
        if let Some(i) = self.find(key) {
            self.entries[i].1 = value;
            return 0;
        }
        if value.is_nil() {
            return 0;
        }
        self.insert(key, value);
        40
    }

    /// Appends to the array part, then moves over any keys that follow on.
    /// So the key after the array part is never live in the hash part.
    fn push(&mut self, value: Value) -> usize {
        if self.array.len() == self.array.capacity() && self.array.len() >= 64 && self.is_mostly_cleared() {
            let key = Value::Number(self.array.len() as f64 + 1.0);
            self.move_array_to_hash();
            return self.set(key, value);
        }
        self.array.push(value);
        self.absorb_following();
        16
    }

    /// Moves hash entries that continue the array part into it.
    fn absorb_following(&mut self) {
        if self.entries.is_empty() {
            return;
        }
        while let Some(i) = self.find(Value::Number(self.array.len() as f64 + 1.0)) {
            let value = std::mem::replace(&mut self.entries[i].1, Value::Nil);
            if value.is_nil() {
                break;
            }
            self.array.push(value);
        }
    }

    /// Stores the next batch of a table constructor's list.
    pub fn extend_list(&mut self, start: usize, values: &[Value]) {
        if start != self.array.len() + 1 {
            for (offset, value) in values.iter().enumerate() {
                self.set(Value::Number((start + offset) as f64), *value);
            }
            return;
        }
        self.array.extend_from_slice(values);
        if !self.entries.is_empty() {
            for key in start..start + values.len() {
                if let Some(i) = self.find(Value::Number(key as f64)) {
                    self.entries[i].1 = Value::Nil;
                }
            }
            self.absorb_following();
        }
    }

    /// Makes the list part at least `size` long, with `nil` where nothing is.
    pub(crate) fn grow_list(&mut self, size: usize) {
        let old = self.array.len();
        if size <= old {
            return;
        }
        self.array.resize(size, Value::Nil);
        for entry in 0..self.entries.len() {
            if let (Value::Number(n), value) = self.entries[entry] {
                if let Some(index) = array_index(n).filter(|index| (old..size).contains(index)) {
                    self.array[index] = value;
                    self.entries[entry].1 = Value::Nil;
                }
            }
        }
        self.absorb_following();
    }

    fn is_mostly_cleared(&self) -> bool {
        self.array.iter().filter(|v| !v.is_nil()).count() * 4 < self.array.len()
    }

    /// A queue that clears old positions would otherwise grow forever. Keeps
    /// the leading run of values, so the rule stated at `push` still holds.
    fn move_array_to_hash(&mut self) {
        let keep = self.array.iter().position(|v| v.is_nil()).unwrap_or(self.array.len());
        let rest = self.array.split_off(keep);
        self.array.shrink_to_fit();
        for (offset, value) in rest.into_iter().enumerate() {
            if !value.is_nil() {
                self.set(Value::Number((keep + offset + 1) as f64), value);
            }
        }
    }

    fn insert(&mut self, key: Value, value: Value) {
        if (self.entries.len() + 1) * 4 > self.slots.len() * 3 {
            self.entries.retain(|(_, value)| !value.is_nil());
            self.rebuild_slots(self.entries.len() + 1);
        }
        let entry = self.entries.len() as u32;
        self.entries.push((key, value));
        self.link(key, entry);
    }

    fn link(&mut self, key: Value, entry: u32) {
        let mask = self.slots.len() - 1;
        let mut slot = hash(key) as usize & mask;
        while self.slots[slot] != EMPTY {
            slot = (slot + 1) & mask;
        }
        self.slots[slot] = entry;
    }

    fn rebuild_slots(&mut self, wanted: usize) {
        let size = (wanted * 2).next_power_of_two().max(4);
        self.slots.clear();
        self.slots.resize(size, EMPTY);
        for entry in 0..self.entries.len() {
            self.link(self.entries[entry].0, entry as u32);
        }
    }

    /// The length: some `n` where `t[n]` is set and `t[n + 1]` is not. If there
    /// are several, this picks the same one as Luau, by looking first where
    /// the last length was.
    pub fn len(&self) -> usize {
        let array = &self.array;
        let set = |n: usize| array.get(n.wrapping_sub(1)).is_some_and(|v| !v.is_nil());
        if array.is_empty() || set(array.len()) {
            return array.len();
        }
        let last = match self.last_len.get() as usize {
            0 => array.len(),
            last => last.min(array.len()),
        };
        let nearby = [last, last - 1, last + 1];
        if let Some(n) = nearby.into_iter().find(|n| *n > 0 && set(*n) && !set(n + 1)) {
            self.last_len.set(n as u32);
            return n;
        }
        let mut low = 0;
        let mut rest = array.len();
        while rest > 1 {
            let half = rest / 2;
            if !array[low + half].is_nil() {
                low += half;
            }
            rest -= half;
        }
        let n = low + usize::from(!array[low].is_nil());
        self.last_len.set(n as u32);
        n
    }

    /// Whether one of the numbers before the last one that is used has no value. Then there are several lengths, and
    /// each of them is right.
    pub fn has_holes(&self) -> bool {
        let count = self.array.iter().rposition(|value| !value.is_nil()).map_or(0, |last| last + 1);
        let is_place = |key: &Value| matches!(key, Value::Number(n) if *n >= 1.0 && n.fract() == 0.0);
        self.array[..count].iter().any(|value| value.is_nil())
            || self.entries.iter().any(|(key, value)| is_place(key) && !value.is_nil())
    }

    /// Whether it only has the fields 1, 2, 3 and so on, and none is missing.
    pub fn is_list(&self) -> bool {
        !self.has_holes() && self.entries.iter().all(|(_, value)| value.is_nil())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The first entry at or after a traversal position, and the next position.
    pub fn entry_from(&self, position: usize) -> Option<(usize, Value, Value)> {
        for (index, value) in self.array.iter().enumerate().skip(position) {
            if !value.is_nil() {
                return Some((index + 1, Value::Number(index as f64 + 1.0), *value));
            }
        }
        let first = position.saturating_sub(self.array.len());
        for index in first..self.entries.len() {
            let (key, value) = self.entries[index];
            if !value.is_nil() {
                return Some((self.array.len() + index + 1, key, value));
            }
        }
        None
    }

    /// The traversal position just after `key`.
    pub fn position_after(&self, key: Value) -> Result<usize, InvalidKey> {
        if key.is_nil() {
            return Ok(0);
        }
        if let Value::Number(n) = key {
            if let Some(index) = array_index(n).filter(|i| *i < self.array.len()) {
                return Ok(index + 1);
            }
        }
        self.find(key).map(|i| self.array.len() + i + 1).ok_or(InvalidKey)
    }

    /// Removes all entries but keeps the memory for reuse.
    pub fn clear(&mut self) {
        self.array.fill(Value::Nil);
        self.last_len.set(0);
        self.entries.clear();
        self.slots.fill(EMPTY);
    }

    pub fn duplicate(&self) -> Self {
        Self {
            array: self.array.clone(),
            entries: self.entries.clone(),
            slots: self.slots.clone(),
            last_len: self.last_len.clone(),
            meta: self.meta,
            readonly: false,
        }
    }
}
