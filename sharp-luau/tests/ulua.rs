//! The optional second parser: `cargo test --release --features ulua --test ulua`.
#![cfg(feature = "ulua")]

use sharp_luau::game::{check, Script};
use sharp_luau::ulua::{ask, Answer};

/// Why the script is called broken, if it is.
fn broken(source: &str) -> Option<String> {
    let script = Script { name: Some("Main"), path: Some("Main"), source, ..Script::default() };
    let found = check(&[script], &[]).into_iter().find(|finding| finding.rule.name == "broken-script");
    found.map(|finding| finding.note.expect("it says why"))
}

#[test]
fn a_mistake_is_described_as_in_studio() {
    let expected = "Expected type, got <eof>";
    assert_eq!(broken("local x:").as_deref(), Some(expected));
    assert_eq!(ask(b"local x:"), Answer::Mistake { line: 1, message: expected.into() });
}

/// Ulua 0.1.7 doesn't know `if local` yet, and Studio does.
#[test]
fn syntax_that_only_ulua_refuses_does_no_harm() {
    let source = "if local part = workspace:FindFirstChild('Part') then print(part) end\n";
    assert_ne!(ask(source.as_bytes()), Answer::Readable, "Ulua knows it now: update the text in src/ulua.rs");
    assert_eq!(broken(source), None);
    // A real mistake after it is still described, and not the syntax before it.
    let note = broken(&format!("{source}x = = 1")).expect("it is broken");
    assert!(note.contains("'='"), "{note}");
}

/// Ulua's parser reads this script, but Studio can't compile it.
#[test]
fn a_script_with_too_many_locals_stays_broken() {
    let make = |line: fn(usize) -> String| (0..250).map(line).collect::<String>();
    let source = make(|n| format!("local a{n} = f()\n")) + &make(|n| format!("f(a{n})\n"));
    assert_eq!(ask(source.as_bytes()), Answer::Readable);
    assert!(broken(&source).expect("it is broken").contains("local registers"));
}

#[test]
fn unusual_scripts_do_not_stop_the_check() {
    assert_eq!(ask(b"local x = '\xff'"), Answer::Unknown);
    assert_eq!(ask(b""), Answer::Readable);
    // Deeply nested code, on a thread as small as the ones that check a game.
    std::thread::scope(|scope| {
        for open in ["(", "{", "x = {", "local x: {", "local function f() ", "x = -", "x = `{", "if a then "] {
            let deep =
                move || assert!(matches!(ask(open.repeat(100_000).as_bytes()), Answer::Mistake { .. }), "{open}");
            std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(scope, deep).expect("a thread");
        }
    });
}
