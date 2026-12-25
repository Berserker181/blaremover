//! How much a check may cost, and the one way to stop it early.
//!
//! Everything that can take long calls [`tick`]. When the check should end, that call doesn't come back: it goes
//! straight to [`within`], so nothing that was only half looked at can turn into a finding.

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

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
}

impl Default for Budget {
    fn default() -> Self {
        Self { cancelled: AtomicBool::new(false), until: None, steps: u64::MAX, memory: usize::MAX }
    }
}

impl Budget {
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

thread_local! {
    static BUDGET: RefCell<Option<Arc<Budget>>> = const { RefCell::new(None) };
    static STEPS: Cell<u64> = const { Cell::new(0) };
}

/// Does some work, or as much of it as the budget allows.
pub fn within<R>(budget: &Arc<Budget>, work: impl FnOnce() -> R) -> Result<R, Over> {
    let before = BUDGET.replace(Some(budget.clone()));
    let steps = STEPS.replace(0);
    let result = catch_unwind(AssertUnwindSafe(|| {
        look();
        work()
    }));
    BUDGET.set(before);
    STEPS.set(steps);
    result.map_err(|panic| match panic.downcast::<Over>() {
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

/// One small step of a check.
pub fn tick() {
    let steps = STEPS.get() + 1;
    STEPS.set(steps);
    if steps.is_multiple_of(LOOK) {
        look();
    }
}

fn look() {
    let over = BUDGET.with_borrow(|budget| {
        let budget = budget.as_ref()?;
        if budget.is_cancelled() {
            Some(Over::Cancelled)
        } else if STEPS.get() > budget.steps {
            Some(Over::Steps)
        } else {
            budget.until.filter(|until| Instant::now() >= *until).map(|_| Over::Time)
        }
    });
    if let Some(over) = over {
        // This isn't a mistake, so nothing is printed.
        resume_unwind(Box::new(over));
    }
}
