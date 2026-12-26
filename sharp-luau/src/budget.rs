//! How much a check may cost, and the one way to stop it early.
//!
//! Everything that can take long calls [`tick`]. When the check should end, that call doesn't come back: it goes
//! straight to [`within`], so nothing that was only half looked at can turn into a finding.

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use crate::room::{Counts, Mode};

/// The limits of one check. Without any, it takes as long as it takes.
#[derive(Debug)]
pub struct Budget {
    cancelled: AtomicBool,
    /// When all of it has to be over.
    pub until: Option<Instant>,
    /// For each script. The same game always takes the same steps, so this doesn't depend on the computer.
    pub steps: u64,
    /// How many bytes may be kept for the next check, roughly. With more, the next check does everything again.
    pub memory: usize,
    /// How much the interpreter may help.
    pub mode: Mode,
    /// What it did.
    counts: Mutex<Counts>,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            until: None,
            steps: u64::MAX,
            memory: usize::MAX,
            mode: Mode::default(),
            counts: Mutex::default(),
        }
    }
}

impl Budget {
    pub fn with_mode(mode: Mode) -> Self {
        Self { mode, ..Self::default() }
    }
    /// What the interpreter did for all checks with this budget so far.
    pub fn counts(&self) -> Counts {
        *self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Stops the check, for example because the game changed again.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// Why something wasn't finished.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Over {
    Cancelled,
    Time,
    Steps,
}

/// How many steps may pass between two looks at the clock.
const LOOK: u64 = 128;

/// How many small steps are told at once. They take some nanoseconds each.
const TOGETHER: u32 = 1024;

thread_local! {
    static BUDGET: RefCell<Option<Arc<Budget>>> = const { RefCell::new(None) };
    static STEPS: Cell<u64> = const { Cell::new(0) };
}

/// Does some work, or as much of it as the budget allows.
pub fn within<R>(budget: &Arc<Budget>, work: impl FnOnce() -> R) -> Result<R, Over> {
    let before = BUDGET.replace(Some(budget.clone()));
    let steps = STEPS.replace(0);
    let result = over().map_or_else(|| Ok(catch_unwind(AssertUnwindSafe(work))), Err);
    BUDGET.set(before);
    STEPS.set(steps);
    result?.map_err(|panic| match panic.downcast::<Over>() {
        Ok(over) => *over,
        Err(mistake) => resume_unwind(mistake),
    })
}

/// Work that many scripts share. It can be stopped, but doesn't count for the one that happens to need it first.
pub fn shared<R>(work: impl FnOnce() -> R) -> R {
    let steps = STEPS.get();
    let result = work();
    STEPS.set(steps);
    result
}

/// One step of a check. For what happens thousands of times in a script, use [`Steps`].
pub fn tick() {
    add(1);
}

/// Ends the check here if it should end, without counting a step. It belongs between the parts of a long job that don't
/// count: each of them may take a while in a script with tens of thousands of lines.
pub fn between() {
    look();
}

/// The limits of the check that runs now, for other threads that help with it.
pub fn current() -> Option<Arc<Budget>> {
    BUDGET.with_borrow(Clone::clone)
}

/// The same limits as another thread has.
pub fn share(budget: Option<Arc<Budget>>) {
    BUDGET.set(budget);
}

/// How much the interpreter may help the check that runs now.
pub fn mode() -> Mode {
    BUDGET.with_borrow(|budget| budget.as_ref().map_or(Mode::default(), |budget| budget.mode))
}

/// Tells the check what the interpreter did for a script.
pub fn note(counts: &Counts) {
    BUDGET.with_borrow(|budget| {
        if let Some(budget) = budget {
            budget.counts.lock().unwrap_or_else(PoisonError::into_inner).add(counts);
        }
    });
}

/// Whether the check should end, for whoever can't end right here.
pub fn is_over() -> bool {
    over().is_some()
}

/// Counts the small steps of one reader or walker, and tells the check about many at once: a value that belongs to a
/// thread is slow to reach in the program for Windows.
#[derive(Clone, Debug, Default)]
pub struct Steps(Cell<u32>);

impl Steps {
    #[inline]
    pub fn tick(&self) {
        let steps = self.0.get() + 1;
        if steps == TOGETHER {
            self.0.set(0);
            add(TOGETHER.into());
        } else {
            self.0.set(steps);
        }
    }
}

fn add(more: u64) {
    #[cfg(test)]
    tests::TOUCHED.set(tests::TOUCHED.get() + 1);
    let before = STEPS.get();
    STEPS.set(before + more);
    if before / LOOK != (before + more) / LOOK {
        look();
    }
}

fn look() {
    if let Some(over) = over() {
        #[cfg(test)]
        tests::UNWOUND.set(tests::UNWOUND.get() + 1);
        // This isn't a mistake, so nothing is printed.
        resume_unwind(Box::new(over));
    }
}

fn over() -> Option<Over> {
    BUDGET.with_borrow(|budget| {
        let budget = budget.as_ref()?;
        if budget.is_cancelled() {
            Some(Over::Cancelled)
        } else if STEPS.get() > budget.steps {
            Some(Over::Steps)
        } else {
            budget.until.filter(|until| Instant::now() >= *until).map(|_| Over::Time)
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;
    use std::sync::Arc;

    use super::{between, within, Budget, Over};

    thread_local! {
        pub static TOUCHED: Cell<u64> = const { Cell::new(0) };
        pub static UNWOUND: Cell<u64> = const { Cell::new(0) };
    }

    /// Unwinding takes long, above all on a Mac. A game has thousands of scripts, and after a stop each of those that
    /// are left would do it once.
    #[test]
    fn what_did_not_begin_needs_no_unwinding() {
        let budget = Arc::new(Budget::default());
        budget.cancel();
        assert_eq!(within(&budget, || panic!("nobody needs this")), Err::<(), _>(Over::Cancelled));
        assert_eq!(UNWOUND.get(), 0);
        // What is inside of something else still ends that too.
        let budget = Arc::new(Budget::default());
        let ended = within(&budget, || {
            budget.cancel();
            between();
        });
        assert_eq!((ended, UNWOUND.get()), (Err(Over::Cancelled), 1));
    }

    /// In the program for Windows, each look at a value of a thread takes so long that a check took 12 times as long
    /// when every small step did it. On Linux nobody would notice.
    #[test]
    fn small_steps_are_counted_together() {
        let lines = 2000;
        let source = "local part = script.Parent\npart.Touched:Connect(function(hit)\n\tprint(hit.Name)\nend)\n"
            .repeat(lines / 4);
        let script = crate::game::Script { name: Some("A"), path: Some("A"), source: &source, ..Default::default() };
        TOUCHED.set(0);
        crate::game::check(&[script], &[]);
        let touched = TOUCHED.get();
        assert!(touched > 0, "nothing was counted");
        assert!(touched < 10 * lines as u64, "{touched} times for {lines} lines");
    }
}
