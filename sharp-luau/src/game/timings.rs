//! Where the time and the memory of a check go, for `--timings`. Nothing is measured before somebody turns it on.
//!
//! A part inside another one only counts for itself, so the times of all parts add up to what all threads did. A thread
//! that waits for another one counts too.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A part of the work, and the rules that it finds problems for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Part {
    Tree,
    Read,
    Learn,
    Compare,
    Join,
    Connect,
    Lint,
    Link,
    Follow,
    Players,
    Limits,
    Hidden,
    Saves,
    Loops,
    Sides,
    Links,
    Old,
    Tell,
}

/// In the order of the work.
const PARTS: [(Part, &str, &[&str]); 18] = [
    (Part::Tree, "read a script as Luau does", &[]),
    (Part::Read, "read it for the checks", &["unread-script"]),
    (Part::Learn, "learn what it does", &[]),
    (Part::Compare, "compare with the last check", &[]),
    (Part::Join, "put all scripts together", &[]),
    (Part::Connect, "follow calls between scripts", &[]),
    (Part::Lint, "look for errors", &["broken-script", "failing-line", "dead-branch", "piling-connections"]),
    (Part::Link, "find out what modules give", &[]),
    (Part::Follow, "follow values", &[]),
    (
        Part::Players,
        "what players send",
        &["unfiltered-text", "client-amount", "client-delete", "client-hit", "client-kick", "free-item"],
    ),
    (Part::Limits, "how often players send", &["no-minute-limit", "short-limit"]),
    (Part::Hidden, "hidden code", &["hidden-code", "self-copy", "off-screen-code", "scrambled-code", "sends-data"]),
    (Part::Saves, "saving", &["unprotected-save", "ignored-load-error", "no-shutdown-save"]),
    (Part::Loops, "loops", &["freezing-loop", "stacking-loop"]),
    (Part::Sides, "client and server", &["client-stats", "invoke-client", "wrong-receipt"]),
    (
        Part::Links,
        "modules and remotes",
        &["missing-function", "wrong-call", "load-loop", "unheard-remote", "player-sent-twice"],
    ),
    (Part::Old, "old features", &["blank-filter", "old-chat-call", "feb-2027", "may-2027"]),
    (Part::Tell, "write the findings", &[]),
];

/// So many of the slowest scripts are shown.
const SLOWEST: usize = 10;

static IS_ON: AtomicBool = AtomicBool::new(false);
static SPENT: Mutex<Option<Spent>> = Mutex::new(None);

thread_local! {
    /// How long the parts inside the current one took.
    static INSIDE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

#[derive(Default)]
struct Spent {
    parts: HashMap<Part, (u64, Duration)>,
    scripts: HashMap<String, Duration>,
    stores: Vec<(&'static str, usize)>,
}

/// From now on, everything is measured.
pub fn turn_on() {
    IS_ON.store(true, Relaxed);
}
pub fn is_on() -> bool {
    IS_ON.load(Relaxed)
}

fn spent(add: impl FnOnce(&mut Spent)) {
    // Somebody who stopped in the middle of adding a number left nothing half done.
    let mut spent = SPENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    add(spent.get_or_insert_default());
}

/// Measures until it is dropped, also when the check is stopped.
pub struct Timer<'n> {
    what: What<'n>,
    started: Instant,
    outer: Duration,
}
enum What<'n> {
    Part(Part),
    Script(&'n str),
}

#[must_use = "it measures until it is dropped"]
pub(super) fn part(part: Part) -> Option<Timer<'static>> {
    is_on().then(|| Timer { what: What::Part(part), started: Instant::now(), outer: INSIDE.take() })
}
/// All work on one script. The parts inside count as well.
#[must_use = "it measures until it is dropped"]
pub(super) fn script(name: Option<&str>) -> Option<Timer<'_>> {
    let name = name.unwrap_or("a script without a name");
    is_on().then(|| Timer { what: What::Script(name), started: Instant::now(), outer: INSIDE.take() })
}

impl Drop for Timer<'_> {
    fn drop(&mut self) {
        let (all, inside) = (self.started.elapsed(), INSIDE.get());
        match self.what {
            What::Part(part) => {
                INSIDE.set(self.outer + all);
                spent(|spent| {
                    let (count, time) = spent.parts.entry(part).or_default();
                    *count += 1;
                    *time += all.saturating_sub(inside);
                });
            }
            What::Script(name) => {
                INSIDE.set(self.outer + inside);
                spent(|spent| *spent.scripts.entry(name.to_owned()).or_default() += all);
            }
        }
    }
}

/// How many bytes each store takes now.
pub(super) fn stores(stores: Vec<(&'static str, usize)>) {
    spent(|spent| spent.stores = stores);
}

/// How many bytes each store took after the last check.
pub fn memory() -> Vec<(&'static str, usize)> {
    let mut all = Vec::new();
    spent(|spent| all.clone_from(&spent.stores));
    all
}

/// What was measured since the last time, as a table.
pub fn take() -> String {
    let Spent { parts, scripts, stores } =
        SPENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take().unwrap_or_default();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    let all: Duration = parts.values().map(|(_, time)| *time).sum();
    let mut out = format!("{:30}{:>9}{:>11}{:>7}  rules\n", "part", "times", "ms", "%");
    for (part, name, rules) in PARTS {
        let Some((count, time)) = parts.get(&part) else { continue };
        let share = ms(*time) * 100.0 / ms(all).max(f64::MIN_POSITIVE);
        let _ = writeln!(
            out,
            "{}",
            format!("{name:30}{count:>9}{:>11.1}{share:>7.1}  {}", ms(*time), rules.join(", ")).trim_end()
        );
    }
    let _ = writeln!(out, "{:30}{:>9}{:>11.1}  on all cores together", "all", "", ms(all));
    let mut scripts: Vec<(Duration, String)> = scripts.into_iter().map(|(name, time)| (time, name)).collect();
    scripts.sort_unstable_by(|one, other| other.cmp(one));
    let _ = writeln!(out, "\nslowest scripts{:>35}", "ms");
    for (time, name) in scripts.iter().take(SLOWEST) {
        let _ = writeln!(out, "{:>50.1}  {name}", ms(*time));
    }
    if !stores.is_empty() {
        let _ = writeln!(out, "\nmemory{:>44}", "MB");
        let mb = |bytes: usize| bytes as f64 / f64::from(1 << 20);
        for (name, bytes) in &stores {
            let _ = writeln!(out, "{name:30}{:>20.1}", mb(*bytes));
        }
        let _ = writeln!(out, "{:30}{:>20.1}", "all", mb(stores.iter().map(|(_, bytes)| bytes).sum()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::PARTS;
    use crate::game::rules::RULES;

    /// Rules about how a playtest went, or about the settings of the game, are checked by the plugin.
    #[test]
    fn every_rule_about_scripts_has_a_part() {
        let named: Vec<&str> = PARTS.iter().flat_map(|(_, _, rules)| rules.iter().copied()).collect();
        for name in &named {
            assert!(RULES.iter().any(|rule| rule.name == *name), "{name} is not a rule");
            assert_eq!(named.iter().filter(|other| *other == name).count(), 1, "{name} is there twice");
        }
        let code: String = ["bugs", "checker", "hidden", "links", "mod"]
            .iter()
            .map(|file| std::fs::read_to_string(format!("{}/src/game/{file}.rs", env!("CARGO_MANIFEST_DIR"))).unwrap())
            .collect();
        for rule in RULES.iter().filter(|rule| code.contains(&format!("\"{}\"", rule.name))) {
            assert!(named.contains(&rule.name), "no part says that it looks for {}", rule.name);
        }
    }
}
