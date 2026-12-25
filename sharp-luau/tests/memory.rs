//! What `--timings` says about memory must be nearly all of it. This is alone in its file, because it counts what the
//! whole program asks for.

use std::sync::Arc;

use cap::Cap;
use sharp_luau::budget::Budget;
use sharp_luau::game::session::{Item, Session};
use sharp_luau::game::side::Runs;
use sharp_luau::game::timings;

#[global_allocator]
static ALL: Cap<std::alloc::System> = Cap::new(std::alloc::System, usize::MAX);

fn script(number: usize) -> String {
    let next = number + 1;
    let functions: String = (1..=12)
        .map(|step| {
            format!(
                "function M.step{step}(player, value)\n\tlocal total = value * {step}\n\tOther.step{step}(player, total)\n\
                 \tplayer.leaderstats.Coins.Value += total\n\treturn {{ total = total }}\nend\n"
            )
        })
        .collect();
    format!(
        "local M = {{}}\nlocal Other = require(script.Parent.Module{next})\n{functions}\
         script.Buy{number}.OnServerEvent:Connect(function(player, id)\n\tM.step1(player, id)\nend)\nreturn M"
    )
}

fn check(session: &mut Session, scripts: usize) -> usize {
    let items = (1..=scripts).map(|number| {
        let name: Arc<str> = format!("Module{number}").into();
        Item { number, path: name.clone(), name, source: script(number).into(), runs: Runs::default() }
    });
    session.check(items.collect(), Vec::new(), Arc::new(Budget::default())).ok().expect("an answer").findings.len()
}

#[test]
fn the_parts_are_nearly_all_of_the_memory() {
    timings::turn_on();
    // What the program needs once, for any game.
    check(&mut Session::default(), 1);
    let before = ALL.allocated();
    let mut session = Session::default();
    assert!(check(&mut session, 300) > 0, "findings take memory too");
    let grown = ALL.allocated() - before;
    let parts = timings::memory();
    let known: usize = parts.iter().map(|(_, bytes)| bytes).sum();
    println!("{known} of {grown} bytes: {parts:?}");
    assert!(known * 10 >= grown * 9, "only {known} of {grown} bytes are known: {parts:?}");
    assert!(known * 10 <= grown * 11, "{known} bytes are more than the {grown} that it took: {parts:?}");
}
