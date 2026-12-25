//! How long a check goes on after nobody needs it any more. This is a program of its own, so that no other test uses
//! the computer at the same time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use sharp_luau::budget::Budget;
use sharp_luau::game::session::{Item, Session, Stopped};

fn item(number: usize, source: &str) -> Item {
    let name = format!("M{number}");
    Item { number, name: name.as_str().into(), path: name.into(), source: source.into(), runs: Default::default() }
}

#[test]
fn a_newer_change_stops_a_long_check_quickly() {
    let handler = |n| format!("r{n}.OnServerEvent:Connect(function(p, a)\n\tfirst.send(p, a)\n\tt[a](p)\nend)\n");
    let long: String = (0..6000).map(handler).collect();
    let module = "local M = {}\nfunction M.add(a, b)\n\treturn a + b\nend\nreturn M";
    let mut items: Vec<Item> = (1..2000).map(|number| item(number, if number == 1 { &long } else { module })).collect();
    let mut session = Session::default();
    // In the middle of reading, of putting the game together, and of the checks.
    for wait in [5, 60, 400, 1200] {
        let budget = Arc::new(Budget::default());
        let stop = budget.clone();
        let clock = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(wait));
            stop.cancel();
            Instant::now()
        });
        items[0].source = format!("{long}--{wait}").into();
        let answer = session.check(items.clone(), Vec::new(), budget);
        let took = clock.join().expect("a time").elapsed();
        assert!(matches!(answer, Err(Stopped::Cancelled)), "it was over before {wait} ms");
        assert!(took < Duration::from_millis(50), "it went on for {took:?} after {wait} ms");
        println!("stopped {took:?} after it was told to, at {wait} ms");
    }
    // What was stopped is done the next time.
    items[0].source = "while true do end".into();
    let answer = session.check(items, Vec::new(), Arc::default()).expect("nobody stopped it");
    let found: Vec<_> = answer.findings.iter().map(|finding| (finding.place.script, finding.rule.name)).collect();
    assert_eq!(found, [(1, "freezing-loop")]);
    assert_eq!(answer.unfinished, []);
}
