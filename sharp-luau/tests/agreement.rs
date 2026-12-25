//! Checks our interpreter against what official Luau gave for the examples in tests/agreement/edges.luau. Official Luau
//! isn't needed for this; `node tests/run.mjs agreement` compares with the program itself, and with random cases.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;

use sharp_luau::vm::{Limits, Vm};

const PRELUDE: &str = include_str!("../../tests/agreement/prelude.luau");
const EXAMPLES: &str = include_str!("../../tests/agreement/edges.luau");
const KNOWN: &str = include_str!("../../tests/agreement/edges.known.txt");

#[derive(Clone, Default)]
struct Output(Rc<RefCell<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn check(optimize: bool, stress: bool, official: &str) {
    let known: HashMap<&str, &str> = KNOWN
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let mut parts = line.splitn(4, '\t');
            let name = parts.next().expect("a name");
            (name, parts.nth(2).expect("a kind, a reason, and what ours gives"))
        })
        .collect();
    let output = Output::default();
    let mut vm = Vm::with_limits(Limits { stress, ..Limits::default() });
    vm.set_output(output.clone());
    vm.set_optimize(optimize);
    let source = format!("{PRELUDE}{EXAMPLES}");
    let script = vm.load(source.as_bytes(), "./edges.luau").unwrap_or_else(|errors| panic!("{}", errors[0].message));
    if let Err(error) = vm.call(script, &[]) {
        panic!("{}", String::from_utf8_lossy(&vm.to_bytes(error.value).expect("text")));
    }
    vm.flush();
    let ours = String::from_utf8(output.0.take()).expect("only plain characters");
    assert_eq!(ours.lines().count(), official.lines().count());
    let wrong: Vec<String> = ours
        .lines()
        .zip(official.lines())
        .filter(|(ours, official)| {
            let (name, result) = ours.split_once('\t').expect("a name and a result");
            ours != official && known.get(name) != Some(&result)
        })
        .map(|(ours, official)| format!("ours:     {ours}\nofficial: {official}\n"))
        .collect();
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn examples_agree_with_official_luau_at_level_1() {
    check(true, false, include_str!("../../tests/agreement/edges.level1.txt"));
}

#[test]
fn examples_agree_with_official_luau_at_level_0() {
    check(false, false, include_str!("../../tests/agreement/edges.level0.txt"));
}

/// Collecting garbage at every chance shows values that are let go of too early.
#[test]
fn examples_agree_while_garbage_is_collected() {
    check(true, true, include_str!("../../tests/agreement/edges.level1.txt"));
}
