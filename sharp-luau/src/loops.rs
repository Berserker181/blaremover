//! What keeps a loop from freezing the game: whether it waits, and whether it can end.
//!
//! A script that never waits stops everything else in Roblox. "This loop freezes" is only said if every round goes by
//! without waiting, without leaving, and without a call that could do either.

use std::collections::{HashMap, HashSet};

use crate::paths::{Loop, Paths, Way, FAILS};

/// What a call does to the loop around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// It always waits, such as `task.wait()`.
    Waits,
    /// Nobody can say. It may wait, or stop with an error.
    MayWait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// No round waits, and nothing in it can leave the loop.
    Freezes,
    /// Every round waits before the next one begins.
    WaitsAlways,
    /// Some rounds wait. Whether the game freezes depends on the values, so nobody can say.
    WaitsSometimes,
    /// Not every round waits, but the loop has a way out.
    CanEnd,
    /// Whether it waits is up to a function that isn't known.
    CallsUnknown,
}

impl Kind {
    pub const ALL: [Self; 5] =
        [Self::Freezes, Self::WaitsAlways, Self::WaitsSometimes, Self::CanEnd, Self::CallsUnknown];

    pub fn words(self) -> &'static str {
        match self {
            Self::Freezes => "never waits or ends",
            Self::WaitsAlways => "waits in every round",
            Self::WaitsSometimes => "waits in some rounds",
            Self::CanEnd => "can end",
            Self::CallsUnknown => "calls unknown functions",
        }
    }
}

/// Which kind of loop this is. `acts` are the calls that are not known to come back at once, wherever they are.
pub fn kind(paths: &Paths, one: &Loop, acts: &[(u32, Act)]) -> Kind {
    let acts = settle(paths, one.function, (one.start, one.end), acts);
    let has = |wanted: Act, spots: &HashSet<u32>| acts.iter().any(|(spot, act)| *act == wanted && spots.contains(spot));
    let (goes_around, seen) = rounds(paths, one, &|_| false);
    let (is_quiet, _) = rounds(paths, one, &|spot| acts.get(&spot) == Some(&Act::Waits));
    if goes_around && !is_quiet {
        Kind::WaitsAlways
    } else if !goes_around || paths.can_leave(one) {
        Kind::CanEnd
    } else if has(Act::MayWait, &seen) {
        Kind::CallsUnknown
    } else if has(Act::Waits, &seen) {
        Kind::WaitsSometimes
    } else {
        Kind::Freezes
    }
}

/// Whether every run of a function waits before it comes to an end.
pub fn always_waits(paths: &Paths, function: u32, acts: &[(u32, Act)]) -> bool {
    let route = &paths.functions[function as usize];
    let acts = settle(paths, function, (route.start, route.end), acts);
    let is_wait = |spot: u32| acts.get(&spot) == Some(&Act::Waits);
    let mut quiet = vec![false; (route.last - route.first) as usize];
    quiet[0] = !is_wait(route.first);
    // Sorted by goal. A way back only leads to where a quiet run has been already.
    for (_, way) in paths.numbered_ways(function).filter(|(number, way)| paths.open[*number] && !way.is_past()) {
        if quiet[(way.from - route.first) as usize] {
            if way.to >= FAILS {
                return false;
            }
            quiet[(way.to - route.first) as usize] |= !is_wait(way.to);
        }
    }
    true
}

/// What happens in each spot of a function. "pcall" runs its function right there, so that counts too: it always waits if
/// each of its runs does.
fn settle(paths: &Paths, function: u32, (start, end): (u32, u32), acts: &[(u32, Act)]) -> HashMap<u32, Act> {
    let mut spots: HashMap<u32, Act> = HashMap::new();
    let mut add = |at: u32, act: Act| {
        let known = spots.entry(paths.spot_at(at, function)).or_insert(act);
        if act == Act::Waits {
            *known = act;
        }
    };
    for (at, act) in acts.iter().filter(|(at, _)| start <= *at && *at < end) {
        if paths.function_at(*at) == function {
            add(*at, *act);
        }
    }
    let first = paths.functions.partition_point(|route| route.start < start).max(function as usize + 1);
    for (number, route) in (first as u32..).zip(&paths.functions[first..]).take_while(|(_, route)| route.start < end) {
        if route.in_place && route.parent == function {
            let inside: Vec<_> = acts.iter().filter(|(at, _)| route.start <= *at && *at < route.end).copied().collect();
            if !inside.is_empty() {
                add(route.start, if always_waits(paths, number, &inside) { Act::Waits } else { Act::MayWait });
            }
        }
    }
    spots
}

/// Whether a run can go around the loop without coming to one of the spots to avoid, and which spots it comes to.
fn rounds(paths: &Paths, one: &Loop, avoid: &dyn Fn(u32) -> bool) -> (bool, HashSet<u32>) {
    let mut seen = HashSet::new();
    let mut goes_around = false;
    if avoid(one.first) {
        return (false, seen);
    }
    let inside = one.first..one.last;
    let ways = paths
        .numbered_ways(one.function)
        .filter(|(number, way)| paths.open[*number] && !way.is_past())
        .map(|(_, way)| *way);
    let ways: Vec<Way> = ways.filter(|way| inside.contains(&way.from) && inside.contains(&way.to)).collect();
    seen.insert(one.first);
    // Sorted by goal, so all but the ways back come after what leads to them. Those need another turn.
    loop {
        let before = seen.len();
        for way in &ways {
            if seen.contains(&way.from) {
                goes_around |= way.to == one.first;
                if !avoid(way.to) {
                    seen.insert(way.to);
                }
            }
        }
        if seen.len() == before {
            return (goes_around, seen);
        }
    }
}
