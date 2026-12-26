use super::library;
use crate::number;
use crate::table::Table;
use crate::value::*;
use crate::vm::{Args, Res, Vm};

/// The largest list that can be made.
const MAX_SIZE: usize = 1 << 26;

pub(super) fn install(vm: &mut Vm) {
    library(
        vm,
        "table",
        &[
            ("clear", clear),
            ("clone", clone),
            ("concat", concat),
            ("create", create),
            ("find", find),
            ("foreach", foreach),
            ("foreachi", foreachi),
            ("freeze", freeze),
            ("getn", getn),
            ("insert", insert),
            ("isfrozen", isfrozen),
            ("maxn", maxn),
            ("move", move_),
            ("pack", pack),
            ("remove", remove),
            ("sort", sort),
            ("unpack", unpack),
        ],
    );
}

fn check_writable(vm: &mut Vm, table: TableId) -> Res<()> {
    if vm.heap.tables.get(table).readonly {
        vm.doubt(crate::vm::Doubt::Unsure);
        return Err(vm.engine_error("attempt to modify a readonly table"));
    }
    Ok(())
}

fn length(vm: &mut Vm, table: TableId) -> usize {
    vm.list_length(table)
}

fn at(vm: &Vm, table: TableId, index: i64) -> Value {
    vm.raw_get(table, Value::Number(index as f64))
}

fn put(vm: &mut Vm, table: TableId, index: i64, value: Value) {
    vm.raw_set(table, Value::Number(index as f64), value);
}

fn getn(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let count = length(vm, table);
    vm.ret_number(count as f64);
    Ok(())
}

fn maxn(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let table = vm.heap.tables.get(table);
    let array = table.array().iter().rposition(|v| !v.is_nil()).map_or(0, |i| i + 1) as f64;
    let largest = table
        .entries()
        .iter()
        .filter(|(_, value)| !value.is_nil())
        .filter_map(|(key, _)| if let Value::Number(n) = key { Some(*n) } else { None })
        .fold(array, f64::max);
    vm.ret_number(largest);
    Ok(())
}

fn foreach(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let function = vm.check_function(args, 1)?;
    let mut position = 0;
    while let Some((next, key, value)) = vm.heap.tables.get(table).entry_from(position) {
        let result = vm.call_one(function, &[key, value])?;
        if !result.is_nil() {
            vm.ret(result);
            return Ok(());
        }
        position = next;
    }
    Ok(())
}

fn foreachi(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let function = vm.check_function(args, 1)?;
    for index in 1..=length(vm, table) as i64 {
        let value = at(vm, table, index);
        let result = vm.call_one(function, &[Value::Number(index as f64), value])?;
        if !result.is_nil() {
            vm.ret(result);
            return Ok(());
        }
    }
    Ok(())
}

fn insert(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let count = length(vm, table);
    let (position, value) = match args.count {
        2 => (count as i64 + 1, vm.arg(args, 1)),
        3 => (i64::from(vm.check_int(args, 1)?), vm.arg(args, 2)),
        _ => return Err(vm.error("wrong number of arguments to 'insert'")),
    };
    check_writable(vm, table)?;
    if position < 1 || position > count as i64 {
        put(vm, table, position, value);
        return Ok(());
    }
    let last = at(vm, table, count as i64);
    put(vm, table, count as i64 + 1, last);
    let position = position as usize;
    if vm.heap.tables.get(table).array().len() > count {
        let array = vm.heap.tables.get_mut(table).array_mut();
        array.copy_within(position - 1..count, position);
        array[position - 1] = value;
    } else {
        for index in (position..count).rev() {
            let moved = at(vm, table, index as i64);
            put(vm, table, index as i64 + 1, moved);
        }
        put(vm, table, position as i64, value);
    }
    Ok(())
}

fn remove(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let count = length(vm, table);
    let position = i64::from(vm.opt_int(args, 1, count as i32)?);
    if position < 1 || position > count as i64 {
        return Ok(());
    }
    check_writable(vm, table)?;
    let removed = at(vm, table, position);
    if vm.heap.tables.get(table).array().len() >= count {
        vm.heap.tables.get_mut(table).array_mut().copy_within(position as usize..count, position as usize - 1);
    } else {
        for index in position..count as i64 {
            let moved = at(vm, table, index + 1);
            put(vm, table, index, moved);
        }
    }
    put(vm, table, count as i64, Value::Nil);
    vm.ret(removed);
    Ok(())
}

fn move_(vm: &mut Vm, args: Args) -> Res<()> {
    let source = vm.check_table(args, 0)?;
    let from = i64::from(vm.check_int(args, 1)?);
    let to = i64::from(vm.check_int(args, 2)?);
    let start = i64::from(vm.check_int(args, 3)?);
    let target = if vm.arg(args, 4).is_nil() { source } else { vm.check_table(args, 4)? };
    if to >= from {
        const MAX: i64 = i32::MAX as i64;
        if from <= 0 && to >= MAX + from {
            return Err(vm.arg_error(2, "too many elements to move"));
        }
        let count = to - from + 1;
        if start > MAX - count + 1 {
            return Err(vm.arg_error(3, "destination wrap around"));
        }
        check_writable(vm, target)?;
        let array = vm.heap.tables.get(target).array().len() as i64;
        if start > 0 && start - 1 <= array && start - 1 + count > MAX_SIZE as i64 {
            return Err(vm.engine_error("table overflow"));
        }
        // Luau makes room for all of them at once, which `#` can notice.
        let end = (start - 1 + count) as usize;
        let grows = start > 0 && start - 1 <= array && end as i64 > array;
        let size = vm.heap.tables.get(source).size().max(vm.heap.tables.get(target).size());
        if grows {
            vm.check_allocation(end * size_of::<Value>())?;
            vm.heap.tables.get_mut(target).grow_list(end);
        }
        if count > 32 && count / 2 > size as i64 {
            move_sparse(vm, source, target, from..=to, start);
        } else if start > to || start <= from || source != target {
            for offset in 0..count {
                let value = at(vm, source, from + offset);
                put(vm, target, start + offset, value);
            }
        } else {
            for offset in (0..count).rev() {
                let value = at(vm, source, from + offset);
                put(vm, target, start + offset, value);
            }
        }
    }
    vm.ret(Value::Table(target));
    Ok(())
}

/// Moves a range that is much larger than the tables, by looking only at the
/// keys that exist.
fn move_sparse(vm: &mut Vm, source: TableId, target: TableId, range: std::ops::RangeInclusive<i64>, start: i64) {
    let shift = start - range.start();
    let inside = |vm: &Vm, table: TableId, first: i64, last: i64| {
        let table = vm.heap.tables.get(table);
        let mut found = Vec::new();
        let mut position = 0;
        while let Some((next, key, value)) = table.entry_from(position) {
            if let Value::Number(n) = key {
                if n.fract() == 0.0 && n >= first as f64 && n <= last as f64 {
                    found.push((n as i64, value));
                }
            }
            position = next;
        }
        found
    };
    let moved = inside(vm, source, *range.start(), *range.end());
    for (index, _) in inside(vm, target, start, range.end() + shift) {
        put(vm, target, index, Value::Nil);
    }
    for (index, value) in moved {
        put(vm, target, index + shift, value);
    }
}

fn concat(vm: &mut Vm, args: Args) -> Res<()> {
    let separator = vm.opt_str(args, 1)?;
    let table = vm.check_table(args, 0)?;
    let first = i64::from(vm.opt_int(args, 2, 1)?);
    let count = length(vm, table) as i32;
    let last = i64::from(vm.opt_int(args, 3, count)?);
    let mut out = Vec::new();
    for index in first..=last {
        match at(vm, table, index) {
            Value::Str(id) => out.extend_from_slice(vm.heap.bytes(id)),
            Value::Number(n) => out.extend(number::format(n).into_bytes()),
            value => {
                let kind = vm.describe_type(value);
                return Err(vm.error(format!("invalid value ({kind}) at index {index} in table for 'concat'")));
            }
        }
        if let (Some(separator), true) = (separator, index < last) {
            out.extend_from_slice(vm.heap.bytes(separator));
        }
        if out.len() > 1 << 20 {
            vm.check_allocation(out.len())?;
        }
    }
    vm.ret_str(&out);
    Ok(())
}

fn pack(vm: &mut Vm, args: Args) -> Res<()> {
    let values = vm.args(args).to_vec();
    let table = vm.heap.table(Table::from_array(values));
    super::set(vm, table, "n", Value::Number(args.count as f64));
    vm.ret(Value::Table(table));
    Ok(())
}

pub(super) fn unpack(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let first = i64::from(vm.opt_int(args, 1, 1)?);
    let count = length(vm, table) as i32;
    let last = i64::from(vm.opt_int(args, 2, count)?);
    if !vm.can_return(last - first + 1) {
        return Err(vm.error("too many results to unpack"));
    }
    for index in first..=last {
        vm.ret(at(vm, table, index));
    }
    Ok(())
}

fn create(vm: &mut Vm, args: Args) -> Res<()> {
    let Ok(size) = usize::try_from(vm.check_int(args, 0)?) else {
        return Err(vm.arg_error(0, "size out of range"));
    };
    if size > MAX_SIZE {
        return Err(vm.engine_error("table overflow"));
    }
    vm.check_allocation(size * size_of::<Value>())?;
    let table = vm.heap.table(Table::from_array(vec![vm.arg(args, 1); size]));
    vm.ret(Value::Table(table));
    Ok(())
}

fn find(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    let wanted = vm.check_any(args, 1)?;
    let start = i64::from(vm.opt_int(args, 2, 1)?);
    if start < 1 {
        return Err(vm.arg_error(2, "index out of range"));
    }
    let has_equality = !vm.metamethod(wanted, vm.names.eq).is_nil();
    for index in start..=i64::from(i32::MAX) {
        let value = at(vm, table, index);
        if value.is_nil() {
            break;
        }
        if value == wanted || (has_equality && vm.equals(wanted, value)?) {
            vm.ret_number(index as f64);
            return Ok(());
        }
    }
    vm.ret(Value::Nil);
    Ok(())
}

fn clear(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    check_writable(vm, table)?;
    vm.heap.tables.get_mut(table).clear();
    Ok(())
}

fn check_unprotected(vm: &mut Vm, table: TableId) -> Res<()> {
    if !vm.metamethod(Value::Table(table), vm.names.metatable).is_nil() {
        return Err(vm.arg_error(0, "table has a protected metatable"));
    }
    Ok(())
}

fn freeze(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    if vm.heap.tables.get(table).readonly {
        return Err(vm.arg_error(0, "table is already frozen"));
    }
    check_unprotected(vm, table)?;
    vm.heap.tables.get_mut(table).readonly = true;
    vm.ret(Value::Table(table));
    Ok(())
}

fn isfrozen(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    vm.ret(Value::Bool(vm.heap.tables.get(table).readonly));
    Ok(())
}

fn clone(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    check_unprotected(vm, table)?;
    let copy = vm.heap.tables.get(table).duplicate();
    let copy = vm.heap.table(copy);
    vm.ret(Value::Table(copy));
    Ok(())
}

// ------------------------------------------------------------------ sorting

/// A sort in progress. The values are kept in `Vm::pinned`, so that they stay
/// alive whatever the order function does to the table.
struct Sort {
    base: usize,
    less: Value,
    table: TableId,
    size: usize,
}

fn sort(vm: &mut Vm, args: Args) -> Res<()> {
    let table = vm.check_table(args, 0)?;
    check_writable(vm, table)?;
    let less = if vm.arg(args, 1).is_nil() { Value::Nil } else { vm.check_function(args, 1)? };
    let count = length(vm, table);
    if count < 2 {
        return Ok(());
    }
    let base = vm.pinned.len();
    for index in 1..=count as i64 {
        let value = at(vm, table, index);
        vm.pinned.push(value);
    }
    let size = vm.heap.tables.get(table).size();
    let sort = Sort { base, less, table, size };
    let result = if less.is_nil() && sort_plain(vm, base) { Ok(()) } else { sort.range(vm, 0, count - 1, count) };
    for index in 0..count {
        let value = vm.pinned[base + index];
        put(vm, table, index as i64 + 1, value);
    }
    vm.pinned.truncate(base);
    result
}

/// Sorts numbers and strings without an order function. Returns whether the
/// values were all of one of these types.
fn sort_plain(vm: &mut Vm, base: usize) -> bool {
    let values = &mut vm.pinned[base..];
    let numbers: Option<Vec<f64>> = values
        .iter()
        .map(|v| match v {
            // Minus zero equals zero, but `total_cmp` would put it first.
            Value::Number(n) if !n.is_nan() && n.to_bits() != (-0.0f64).to_bits() => Some(*n),
            _ => None,
        })
        .collect();
    if let Some(mut numbers) = numbers {
        numbers.sort_unstable_by(f64::total_cmp);
        for (value, n) in values.iter_mut().zip(numbers) {
            *value = Value::Number(n);
        }
        return true;
    }
    let strings: Option<Vec<StrId>> =
        values.iter().map(|v| if let Value::Str(id) = v { Some(*id) } else { None }).collect();
    let Some(mut strings) = strings else { return false };
    let heap = &vm.heap;
    strings.sort_unstable_by(|a, b| heap.bytes(*a).cmp(heap.bytes(*b)));
    for (value, id) in values.iter_mut().zip(strings) {
        *value = Value::Str(id);
    }
    true
}

impl Sort {
    fn less(&self, vm: &mut Vm, a: usize, b: usize) -> Res<bool> {
        let (a, b) = (vm.pinned[self.base + a], vm.pinned[self.base + b]);
        if self.less.is_nil() {
            return vm.less_than(a, b);
        }
        let result = vm.call_one(self.less, &[a, b])?.is_truthy();
        if vm.heap.tables.get(self.table).size() != self.size {
            return Err(vm.error("table modified during sorting"));
        }
        Ok(result)
    }

    fn swap(&self, vm: &mut Vm, a: usize, b: usize) {
        vm.pinned.swap(self.base + a, self.base + b);
    }

    /// Quicksort with a median of three, the same as in Luau, so that equal
    /// elements end up in the same places. Turns to heapsort when `limit`
    /// shows that the partitions are too uneven.
    fn range(&self, vm: &mut Vm, mut low: usize, mut high: usize, mut limit: usize) -> Res<()> {
        while low < high {
            if limit == 0 {
                return self.heap(vm, low, high);
            }
            if self.less(vm, high, low)? {
                self.swap(vm, high, low);
            }
            if high - low == 1 {
                break;
            }
            let middle = low + (high - low) / 2;
            if self.less(vm, middle, low)? {
                self.swap(vm, middle, low);
            } else if self.less(vm, high, middle)? {
                self.swap(vm, middle, high);
            }
            if high - low == 2 {
                break;
            }
            let pivot = high - 1;
            self.swap(vm, middle, pivot);
            let (mut i, mut j) = (low, pivot);
            loop {
                i += 1;
                while self.less(vm, i, pivot)? {
                    if i >= high {
                        return Err(vm.error("invalid order function for sorting"));
                    }
                    i += 1;
                }
                j -= 1;
                while self.less(vm, pivot, j)? {
                    if j <= low {
                        return Err(vm.error("invalid order function for sorting"));
                    }
                    j -= 1;
                }
                if j < i {
                    break;
                }
                self.swap(vm, i, j);
            }
            self.swap(vm, pivot, i);
            limit = (limit >> 1) + (limit >> 2);
            if i - low < high - i {
                if i > low {
                    self.range(vm, low, i - 1, limit)?;
                }
                low = i + 1;
            } else {
                self.range(vm, i + 1, high, limit)?;
                high = i - 1;
            }
        }
        Ok(())
    }

    fn heap(&self, vm: &mut Vm, low: usize, high: usize) -> Res<()> {
        let count = high - low + 1;
        for root in (0..count / 2).rev() {
            self.sift(vm, low, count, root)?;
        }
        for last in (1..count).rev() {
            self.swap(vm, low, low + last);
            self.sift(vm, low, last, 0)?;
        }
        Ok(())
    }

    fn sift(&self, vm: &mut Vm, low: usize, count: usize, mut root: usize) -> Res<()> {
        loop {
            let mut next = root;
            for child in [root * 2 + 1, root * 2 + 2] {
                if child < count && self.less(vm, low + next, low + child)? {
                    next = child;
                }
            }
            if next == root {
                return Ok(());
            }
            self.swap(vm, low + root, low + next);
            root = next;
        }
    }
}
