//! Object storage and the mark-and-sweep garbage collector.
//!
//! Collection finds objects that nothing can reach, including ones that refer
//! to each other, which plain reference counting would leak.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use crate::table::Table;
use crate::value::*;

pub struct Arena<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
}

struct Slot<T> {
    marked: bool,
    value: Option<T>,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self { slots: Vec::new(), free: Vec::new() }
    }
}

impl<T> Arena<T> {
    fn add(&mut self, value: T) -> Id<T> {
        let slot = Slot { marked: false, value: Some(value) };
        if let Some(index) = self.free.pop() {
            self.slots[index as usize] = slot;
            return Id::new(index);
        }
        let index = u32::try_from(self.slots.len()).expect("more than 4 billion objects");
        self.slots.push(slot);
        Id::new(index)
    }

    #[inline]
    pub fn get(&self, id: Id<T>) -> &T {
        self.slots[id.index as usize].value.as_ref().expect("object was collected while in use")
    }

    #[inline]
    pub fn get_mut(&mut self, id: Id<T>) -> &mut T {
        self.slots[id.index as usize].value.as_mut().expect("object was collected while in use")
    }

    /// Marks an object and says whether this was the first time.
    fn mark(&mut self, id: Id<T>) -> bool {
        !std::mem::replace(&mut self.slots[id.index as usize].marked, true)
    }

    fn is_marked(&self, id: Id<T>) -> bool {
        self.slots[id.index as usize].marked
    }

    /// Frees unmarked objects and adds up the size of the rest.
    fn sweep(&mut self, size: impl Fn(&T) -> usize) -> usize {
        let mut total = 0;
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if slot.marked {
                slot.marked = false;
                total += slot.value.as_ref().map_or(0, &size);
            } else if slot.value.take().is_some() {
                self.free.push(index as u32);
            }
        }
        total
    }
}

#[derive(Default)]
pub struct Heap {
    pub strings: Arena<LuaStr>,
    pub tables: Arena<Table>,
    pub functions: Arena<Function>,
    pub(crate) cells: Arena<Shared>,
    pub threads: Arena<Thread>,
    pub buffers: Arena<Buffer>,
    pub userdata: Arena<Userdata>,
    interned: Interner,
    /// Bytes in use after the last collection.
    live: usize,
    /// Bytes allocated since then.
    pub(crate) debt: usize,
    gray: Vec<Value>,
    weak: Vec<TableId>,
    epoch: u32,
    pub(crate) mode_name: Option<StrId>,
}

/// Finds the string object for some bytes, so that equal strings share an id.
struct Interner {
    slots: Vec<u32>,
    count: usize,
    /// Random, so that scripts cannot construct colliding strings on purpose.
    seed: u64,
}

impl Default for Interner {
    fn default() -> Self {
        Self { slots: vec![u32::MAX; 1024], count: 0, seed: RandomState::new().build_hasher().finish() }
    }
}

const MINIMUM_DEBT: usize = 1 << 20;

impl Heap {
    pub fn string(&mut self, bytes: &[u8]) -> StrId {
        let hash = self.interned.hash(bytes);
        let mask = self.interned.slots.len() - 1;
        let mut slot = hash as usize & mask;
        loop {
            let index = self.interned.slots[slot];
            if index == u32::MAX {
                break;
            }
            let id = Id::new(index);
            let existing = self.strings.get(id);
            if existing.hash == hash && *existing.bytes == *bytes {
                return id;
            }
            slot = (slot + 1) & mask;
        }
        let id = self.strings.add(LuaStr { bytes: bytes.into(), hash });
        self.debt += bytes.len() + 48;
        self.interned.slots[slot] = id.index;
        self.interned.count += 1;
        if self.interned.count * 2 > self.interned.slots.len() {
            self.rebuild_interner();
        }
        id
    }

    fn rebuild_interner(&mut self) {
        let live = self.strings.slots.iter().filter(|s| s.value.is_some()).count();
        let size = (live * 4).next_power_of_two().max(1024);
        self.interned.slots.clear();
        self.interned.slots.resize(size, u32::MAX);
        self.interned.count = live;
        for (index, slot) in self.strings.slots.iter().enumerate() {
            if let Some(string) = &slot.value {
                let mut at = string.hash as usize & (size - 1);
                while self.interned.slots[at] != u32::MAX {
                    at = (at + 1) & (size - 1);
                }
                self.interned.slots[at] = index as u32;
            }
        }
    }

    pub fn table(&mut self, table: Table) -> TableId {
        self.debt += table.size();
        self.tables.add(table)
    }

    pub fn function(&mut self, function: Function) -> FunctionId {
        self.debt += 96;
        self.functions.add(function)
    }

    pub(crate) fn cell(&mut self, value: Value) -> CellId {
        self.debt += 32;
        self.cells.add(Shared(value))
    }

    pub fn thread(&mut self, thread: Thread) -> ThreadId {
        self.debt += 512;
        self.threads.add(thread)
    }

    pub fn buffer(&mut self, bytes: Vec<u8>) -> BufferId {
        self.debt += bytes.len() + 48;
        self.buffers.add(Buffer(bytes))
    }

    pub fn proxy(&mut self, meta: Option<TableId>) -> UserdataId {
        self.debt += 32;
        self.userdata.add(Userdata { meta })
    }

    pub fn bytes(&self, id: StrId) -> &[u8] {
        &self.strings.get(id).bytes
    }

    pub fn used(&self) -> usize {
        self.live + self.debt
    }

    pub(crate) fn wants_collection(&self) -> bool {
        self.debt > self.live.max(MINIMUM_DEBT)
    }

    // ------------------------------------------------------------ collection

    /// Frees everything that cannot be reached from `roots`.
    pub(crate) fn collect(&mut self, roots: impl IntoIterator<Item = Value>) {
        self.epoch = self.epoch.wrapping_add(1).max(1);
        for root in roots {
            self.mark(root);
        }
        self.trace();
        self.clear_weak_tables();

        self.live = self.strings.sweep(|s| s.bytes.len() + 48)
            + self.tables.sweep(Table::size)
            + self.functions.sweep(|_| 96)
            + self.cells.sweep(|_| 32)
            + self.threads.sweep(|t| 512 + t.exec.size() + size_of_val(t.finalizers.as_slice()))
            + self.buffers.sweep(|b| b.0.len() + 48)
            + self.userdata.sweep(|_| 32);
        self.debt = 0;
        self.rebuild_interner();
    }

    pub(crate) fn mark(&mut self, value: Value) {
        let first = match value {
            Value::Str(id) => {
                self.strings.mark(id);
                false
            }
            Value::Buffer(id) => {
                self.buffers.mark(id);
                false
            }
            Value::Table(id) => self.tables.mark(id),
            Value::Function(id) => self.functions.mark(id),
            Value::Thread(id) => self.threads.mark(id),
            Value::Userdata(id) => self.userdata.mark(id),
            Value::Cell(id) => self.cells.mark(id.0),
            Value::Nil | Value::Bool(_) | Value::Number(_) | Value::Vector(_) | Value::Dead => false,
        };
        if first {
            self.gray.push(value);
        }
    }

    fn mark_all(&mut self, values: impl IntoIterator<Item = Value>) {
        for value in values {
            self.mark(value);
        }
    }

    fn trace(&mut self) {
        while let Some(value) = self.gray.pop() {
            match value {
                Value::Table(id) => self.trace_table(id),
                Value::Function(id) => {
                    let mut found = Vec::new();
                    match self.functions.get(id) {
                        Function::Lua { proto, upvalues, env } => {
                            found.extend_from_slice(upvalues);
                            found.push(Value::Table(*env));
                            proto.constants_since(self.epoch, &mut found);
                        }
                        Function::Native { upvalues, .. } => found.extend_from_slice(upvalues),
                    }
                    self.mark_all(found);
                }
                Value::Thread(id) => {
                    let thread = self.threads.get_mut(id);
                    thread.exec.clear_dead();
                    let mut found: Vec<Value> = thread.exec.roots().collect();
                    found.extend(thread.error);
                    found.extend(&thread.finalizers);
                    self.mark_all(found);
                }
                Value::Userdata(id) => {
                    if let Some(meta) = self.userdata.get(id).meta {
                        self.mark(Value::Table(meta));
                    }
                }
                Value::Cell(id) => self.mark(self.cells.get(id.0).0),
                _ => {}
            }
        }
    }

    /// Whether the table's metatable makes its keys or values weak.
    fn weakness(&self, table: &Table) -> (bool, bool) {
        let mode = match (table.meta, self.mode_name) {
            (Some(meta), Some(name)) => self.tables.get(meta).get(Value::Str(name)),
            _ => Value::Nil,
        };
        match mode {
            Value::Str(mode) => {
                let mode = self.bytes(mode);
                (mode.contains(&b'k'), mode.contains(&b'v'))
            }
            _ => (false, false),
        }
    }

    fn trace_table(&mut self, id: TableId) {
        // Taken out while its contents are marked, to keep the borrows apart.
        let table = std::mem::take(self.tables.get_mut(id));
        if let Some(meta) = table.meta {
            self.mark(Value::Table(meta));
        }
        let (weak_keys, weak_values) = self.weakness(&table);
        if weak_keys || weak_values {
            self.weak.push(id);
        }
        if !weak_values {
            for value in table.array() {
                self.mark(*value);
            }
        }
        let mut has_removed_objects = false;
        for (key, value) in table.entries() {
            if value.is_nil() && !matches!(key, Value::Str(_)) {
                // What is left of a removed key only keeps its place, and not the object.
                has_removed_objects = true;
            } else if !weak_keys {
                self.mark(*key);
            }
            // As in Luau, a value that refers to its own weak key keeps it.
            if !weak_values {
                self.mark(*value);
            }
        }
        if has_removed_objects && !weak_keys && !weak_values {
            self.weak.push(id);
        }
        *self.tables.get_mut(id) = table;
    }

    fn survives(&self, value: Value) -> bool {
        match value {
            Value::Table(id) => self.tables.is_marked(id),
            Value::Function(id) => self.functions.is_marked(id),
            Value::Thread(id) => self.threads.is_marked(id),
            Value::Buffer(id) => self.buffers.is_marked(id),
            Value::Userdata(id) => self.userdata.is_marked(id),
            // Strings are values, not objects, so they are never "gone".
            _ => true,
        }
    }

    fn clear_weak_tables(&mut self) {
        for id in std::mem::take(&mut self.weak) {
            let mut table = std::mem::take(self.tables.get_mut(id));
            for value in table.array_mut() {
                if !self.survives(*value) {
                    *value = Value::Nil;
                }
            }
            for (key, value) in table.entries_mut() {
                if value.is_nil() || !self.survives(*key) || !self.survives(*value) {
                    *value = Value::Nil;
                }
                if !self.survives(*key) {
                    *key = Value::Dead;
                }
                self.mark(*key);
                self.mark(*value);
            }
            for value in table.array() {
                self.mark(*value);
            }
            *self.tables.get_mut(id) = table;
        }
        // Only strings can have been marked here, and they need no tracing.
        self.gray.clear();
    }
}

impl Interner {
    fn hash(&self, bytes: &[u8]) -> u32 {
        let mut hash = self.seed ^ bytes.len() as u64;
        let (chunks, rest) = bytes.as_chunks::<8>();
        for chunk in chunks {
            let word = chunk.iter().fold(0u64, |word, b| word << 8 | u64::from(*b));
            hash = (hash ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23);
        }
        for byte in rest {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
        hash = (hash ^ (hash >> 32)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        (hash >> 32) as u32
    }
}
