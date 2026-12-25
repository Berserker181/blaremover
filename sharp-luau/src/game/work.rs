//! Counts how much a check does, for the test that notices when it becomes more. Not for other programs.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Work {
    /// Scripts that were read.
    pub scripts: u64,
    /// Functions whose lines were followed.
    pub functions: u64,
    /// Questions about where a value goes, or which function a call means.
    pub steps: u64,
}

// Each thread counts for itself, and adds its numbers at the end. Counting together would make them wait.
static ALL: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
thread_local!(static OWN: Cell<Work> = const { Cell::new(Work { scripts: 0, functions: 0, steps: 0 }) });

pub(super) fn count(add: impl FnOnce(&mut Work)) {
    let mut work = OWN.get();
    add(&mut work);
    OWN.set(work);
}

/// Every thread calls this when it is done.
pub(super) fn hand_in() {
    let own = OWN.take();
    for (all, own) in ALL.iter().zip([own.scripts, own.functions, own.steps]) {
        all.fetch_add(own, Relaxed);
    }
}

/// The work since the last time.
pub fn take() -> Work {
    hand_in();
    let [scripts, functions, steps] = [0, 1, 2].map(|index: usize| ALL[index].swap(0, Relaxed));
    Work { scripts, functions, steps }
}
