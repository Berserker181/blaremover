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
    // The quickest of some, because the first one often takes longer.
    let whole = (0..3).map(|_| {
        let started = Instant::now();
        Session::default().check(items.clone(), Vec::new(), Arc::default()).expect("nobody stopped it");
        started.elapsed()
    });
    let whole = whole.min().expect("three of them");
    let mut session = Session::default();
    // In the middle of reading, of learning, and of the checks, however quick this computer is.
    for percent in [1, 10, 20, 30, 40, 50, 60] {
        let wait = whole * percent / 100;
        // The quickest of some again. What the check itself still does takes as long every time, but a busy computer can
        // also stop this program for a while, and then nobody is to blame.
        let tries = (0..3).map(|round| {
            let budget = Arc::new(Budget::default());
            let stop = budget.clone();
            let clock = std::thread::spawn(move || {
                std::thread::sleep(wait);
                stop.cancel();
                Instant::now()
            });
            items[0].source = format!("{long}--{percent} {round}").into();
            let answer = session.check(items.clone(), Vec::new(), budget);
            let took = clock.join().expect("a time").elapsed();
            assert!(matches!(answer, Err(Stopped::Cancelled)), "it was over before {wait:?} of {whole:?}");
            took
        });
        let tries: Vec<Duration> = tries.collect();
        let took = tries.iter().min().expect("three of them");
        assert!(*took < Duration::from_millis(50), "it went on for {tries:?} after {wait:?} of {whole:?}");
        println!("stopped {tries:?} after it was told to, at {wait:?} of {whole:?}");
    }
    // What was stopped is done the next time.
    items[0].source = "while true do end".into();
    let answer = session.check(items, Vec::new(), Arc::default()).expect("nobody stopped it");
    let found: Vec<_> = answer.findings.iter().map(|finding| (finding.place.script, finding.rule.name)).collect();
    assert_eq!(found, [(1, "freezing-loop")]);
    assert_eq!(answer.unfinished, []);
}
