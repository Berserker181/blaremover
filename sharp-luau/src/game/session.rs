//! Checks one game again and again while it changes, and does only what each change needs.
//!
//! For every script the session keeps what was learned about it, its findings, and which facts about the rest of the
//! game they came from. When something changes:
//!
//! 1. Only scripts with another text, name or place to run are read and learned again.
//! 2. What they told before is compared with what they tell now ([`whole::changed`]). Lines don't count.
//! 3. If nothing is different, the game as a whole stays what it was. Otherwise it is put together again.
//! 4. A script is checked again if it changed itself, or asked for a fact that is different now.
//!
//! If more than half of the scripts changed, everything is checked, because comparing would cost more than it saves.
//!
//! What is kept points into the texts, so these have to stay for as long as it does. They are in [`Texts`], on the stack
//! of a thread that belongs to the session: Rust then makes sure that nothing points to a text that is gone. Old texts
//! can't leave one by one, so when there are too many of them, everything is thrown away and made again.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use super::facts::{Call, End, Pass, Record, Store};
use super::given::{self, Giver, Slot};
use super::learn::{learn, Learned};
use super::places::{Aims, Places};
use super::side::Runs;
use super::timings::{self, Part};
use super::util::Set;
use super::weigh::{Seen, Weigh};
use super::whole::{
    changed, has_same_functions, has_same_names, kinds, number_cell, text_cell, Asker, Cell, Game, Old, CHECK, FOLLOWS,
};
use super::{
    check_fix, check_one, look, may_stay, mistakes, offer, on_all_cores, parse, picture, read, tree, Finding, Mistake,
    Read, Reading, Script, STACK,
};
use crate::budget::{self, within, Budget, Over};
use crate::gives::Offer;
use crate::picture::Picture;
use crate::room::Mode;
use crate::ways::Need;

#[cfg(test)]
mod each_kind;

/// A script of the game, as it is now.
#[derive(Clone, Debug)]
pub struct Item {
    /// Stays the same for as long as the script exists. The scripts are in the order of their numbers.
    pub number: usize,
    pub name: Arc<str>,
    pub path: Arc<str>,
    pub source: Arc<str>,
    pub runs: Runs,
}

/// What a check did, and what it could leave alone.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Counts {
    pub scripts: usize,
    /// Scripts that are new, gone, or have another text, name or setting.
    pub changed: usize,
    /// How often a script was read.
    pub parsed: usize,
    /// Scripts that were looked at again, because their modules give them something else than before.
    pub linked: usize,
    pub checked: usize,
    /// Scripts that didn't change, but were checked again because of others.
    pub invalidated: usize,
    /// Scripts for which nothing was done.
    pub reused: usize,
    /// The findings of these.
    pub kept_findings: usize,
    /// Everything was checked, because it was the first time, too much changed, or old texts had to go.
    pub is_complete: bool,
    /// What follows from the calls between all scripts was worked out again.
    pub is_connected: bool,
    /// How many bytes are kept for the next time, roughly.
    pub memory: usize,
    pub took: Duration,
}

pub struct Answer {
    /// In the order of the scripts. Each `script` in them is the number of an [`Item`].
    pub findings: Vec<Finding>,
    /// The scripts that took more than the budget allowed. Nothing is known about their problems.
    pub unfinished: Vec<usize>,
    pub counts: Counts,
}

/// Why there is no answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stopped {
    Cancelled,
    /// A mistake in this program. The session starts from the beginning the next time.
    Broken,
}

enum Job {
    Check { items: Vec<Item>, numbers: Vec<String>, budget: Arc<Budget>, reply: Sender<Result<Answer, Stopped>> },
    Fix { findings: Vec<Finding>, budget: Arc<Budget>, reply: Sender<Result<Vec<bool>, Stopped>> },
}

/// One game that is checked again and again.
#[derive(Default)]
pub struct Session {
    /// To its thread, which ends when nobody can ask any more.
    jobs: Option<Sender<Job>>,
}

impl Session {
    /// Checks the game as it is now. `numbers` are the names of value objects that hold an asset number.
    pub fn check(&mut self, items: Vec<Item>, numbers: Vec<String>, budget: Arc<Budget>) -> Result<Answer, Stopped> {
        self.ask(|reply| Job::Check { items, numbers, budget, reply })
    }

    /// The same as [`check_fixes`](super::check_fixes), for findings of the last check.
    pub fn check_fixes(&mut self, findings: Vec<Finding>, budget: Arc<Budget>) -> Result<Vec<bool>, Stopped> {
        self.ask(|reply| Job::Fix { findings, budget, reply })
    }

    fn ask<T>(&mut self, job: impl FnOnce(Sender<Result<T, Stopped>>) -> Job) -> Result<T, Stopped> {
        if self.jobs.is_none() {
            let (jobs, received) = channel();
            let thread = std::thread::Builder::new().name("session".into()).stack_size(STACK);
            thread.spawn(move || serve(&received)).map_err(|_| Stopped::Broken)?;
            self.jobs = Some(jobs);
        }
        let (reply, answer) = channel();
        let sent = self.jobs.as_ref().and_then(|jobs| jobs.send(job(reply)).ok());
        sent.and_then(|()| answer.recv().ok()).unwrap_or_else(|| {
            self.jobs = None;
            Err(Stopped::Broken)
        })
    }
}

fn serve(jobs: &Receiver<Job>) {
    let mut next = jobs.recv().ok();
    while let Some(job) = next {
        let scripts = if let Job::Check { items, .. } = &job { items.len() } else { 0 };
        let texts = Texts::new(4 * scripts + 4096);
        next = Index::new(&texts).work(job, jobs);
    }
}

/// The texts that everything else points into.
struct Texts {
    slots: Box<[OnceLock<Arc<str>>]>,
    used: AtomicUsize,
    bytes: AtomicUsize,
}

impl Texts {
    fn new(room: usize) -> Self {
        let slots = (0..room).map(|_| OnceLock::new()).collect();
        Self { slots, used: AtomicUsize::new(0), bytes: AtomicUsize::new(0) }
    }
    fn keep(&self, text: &Arc<str>) -> &str {
        self.bytes.fetch_add(text.len(), Ordering::Relaxed);
        let slot = &self.slots[self.used.fetch_add(1, Ordering::Relaxed)];
        slot.get_or_init(|| text.clone())
    }
    fn used(&self) -> usize {
        self.used.load(Ordering::Relaxed)
    }
    fn bytes(&self) -> usize {
        self.bytes.load(Ordering::Relaxed)
    }
}

/// So many bytes of old texts can always stay.
const FEW_OLD_BYTES: usize = 16 << 20;

/// What is kept about one script.
struct Entry<'a> {
    item: Item,
    name: &'a str,
    source: &'a str,
    learned: Arc<Learned<'a>>,
    /// It took too long to learn, so `learned` is empty.
    is_unread: bool,
    /// This many steps weren't enough for it. The same ones would end at the same place, so it isn't tried again before
    /// something is different.
    gave_up: Option<u64>,
    mistakes: Option<Vec<Mistake>>,
    /// What it says about modules, its own and others.
    offer: Offer,
    /// The ways to the modules that it requires, and where they lead.
    needs: Vec<Need>,
    aims: Aims<'a>,
    /// What came out when it was looked at with what its modules give. Its mistakes take the place of those above.
    slot: Slot,
    findings: Vec<Finding>,
    /// The facts about the game that the findings came from, also those that weren't there.
    asked: Box<[Cell]>,
    /// The findings aren't true any more, or were never made.
    is_due: bool,
    bytes: usize,
}

impl<'a> Entry<'a> {
    fn script(&self) -> Script<'_> {
        Script { path: Some(&self.item.path), ..self.text() }
    }
    fn text(&self) -> Script<'a> {
        Script { name: Some(self.name), path: None, source: self.source, runs: self.item.runs }
    }
    /// The mistakes, if they are known.
    fn known(&self) -> Option<&[Mistake]> {
        let linked = self.slot.linked.as_ref().and_then(|linked| linked.result.as_ref());
        linked.map(|result| &result.mistakes).or(self.mistakes.as_ref()).map(Vec::as_slice)
    }
    fn is_unfinished(&self) -> bool {
        self.is_due || self.gave_up.is_some()
    }
    /// Does it still say the same about itself? With more steps than before it might say more.
    fn is_same(&self, item: &Item, steps: u64) -> bool {
        let is_same = |old: &Arc<str>, new: &Arc<str>| Arc::ptr_eq(old, new) || old == new;
        !(self.is_unread && self.gave_up.is_none_or(|before| before < steps))
            && self.item.runs.side == item.runs.side
            && is_same(&self.item.name, &item.name)
            && is_same(&self.item.source, &item.source)
    }
}

struct Index<'a> {
    texts: &'a Texts,
    entries: Vec<Entry<'a>>,
    game: Option<Game<'a>>,
    /// Where the scripts are. Has to be made again when any of them comes, goes or moves.
    places: Places<'a>,
    /// How much the interpreter helped so far. Another one says other things about every script.
    mode: Option<Mode>,
    asset_numbers: Arc<Set<String>>,
    /// What modules give has to be put together again.
    is_unlinked: bool,
    /// Scripts came, went or got another place.
    has_moved: bool,
    /// More is kept than was allowed, and more than a new start would need.
    is_over: bool,
    /// How much was kept after the first check. A new start can't do with less.
    least: Option<usize>,
    /// What the last change was, for the tests.
    #[cfg(test)]
    last: each_kind::Last,
}

/// What an update finds out about one script before anything is changed.
enum Plan<'a> {
    Keep(Item),
    /// And whether its text has to be looked at for mistakes.
    Learn(Item, Script<'a>, bool),
}

/// What was read, if it can stay, the mistakes, if they weren't known, and what was learned.
struct Lesson<'a> {
    read: Option<Read<'a>>,
    mistakes: Option<Vec<Mistake>>,
    offer: Offer,
    needs: Vec<Need>,
    aims: Aims<'a>,
    learned: Learned<'a>,
}

impl<'a> Index<'a> {
    fn new(texts: &'a Texts) -> Self {
        Self {
            texts,
            entries: Vec::new(),
            game: None,
            places: Places::default(),
            mode: None,
            asset_numbers: Arc::default(),
            is_unlinked: true,
            has_moved: true,
            is_over: false,
            least: None,
            #[cfg(test)]
            last: each_kind::Last::default(),
        }
    }

    /// Does one job after the other. Gives back the one for which everything has to be made again.
    fn work(mut self, mut job: Job, jobs: &Receiver<Job>) -> Option<Job> {
        loop {
            // If nobody waits for an answer any more, it isn't needed.
            match job {
                Job::Check { ref items, ref budget, .. } if self.is_worn(items, budget) => return Some(job),
                Job::Check { items, numbers, budget, reply } => _ = reply.send(self.check(items, numbers, &budget)),
                Job::Fix { findings, budget, reply } => _ = reply.send(self.check_fixes(&findings, &budget)),
            }
            job = jobs.recv().ok()?;
        }
    }

    /// Is there no more room for these, or too much that nobody needs?
    fn is_worn(&self, items: &[Item], budget: &Budget) -> bool {
        // Also before the first check is through: each one that was stopped left its texts here.
        let live: usize = self.entries.iter().map(|entry| entry.source.len()).sum();
        // Each script needs at most two texts, and only new ones need any.
        let new = items.len().saturating_sub(self.entries.len()) + self.changed(items, budget.steps);
        self.is_over
            || self.mode.is_some_and(|mode| mode != budget.mode)
            || self.texts.used() + 2 * new > self.texts.slots.len()
            || self.texts.bytes() - live > live.max(FEW_OLD_BYTES)
    }

    fn position(&self, number: usize) -> Option<usize> {
        self.entries.binary_search_by_key(&number, |entry| entry.item.number).ok()
    }

    fn changed(&self, items: &[Item], steps: u64) -> usize {
        let is_same = |item: &&Item| self.position(item.number).is_some_and(|at| self.entries[at].is_same(item, steps));
        items.len() - items.iter().filter(is_same).count()
    }

    fn check(&mut self, mut items: Vec<Item>, numbers: Vec<String>, budget: &Arc<Budget>) -> Result<Answer, Stopped> {
        let started = Instant::now();
        self.mode = Some(budget.mode);
        items.sort_by_key(|item| item.number);
        items.dedup_by_key(|item| item.number);
        let mut counts = Counts { scripts: items.len(), ..Counts::default() };
        let reads = self.update(items, numbers.into_iter().collect(), budget, &mut counts)?;
        self.link(budget, &mut counts)?;
        self.check_due(reads, budget, &mut counts)?;
        counts.memory = self.memory();
        // A game that is too large for the limit is as large after a new start. Without this, each edit in such a game
        // would be a complete check.
        let least = *self.least.get_or_insert(counts.memory);
        self.is_over = counts.memory > budget.memory.max(least + least / 4);
        counts.took = started.elapsed();
        if timings::is_on() {
            timings::stores(self.stores());
        }
        Ok(Answer {
            findings: self.entries.iter().flat_map(|entry| &entry.findings).cloned().collect(),
            unfinished: self
                .entries
                .iter()
                .filter(|entry| entry.is_unfinished())
                .map(|entry| entry.item.number)
                .collect(),
            counts,
        })
    }

    // Learning ---------------------------------------------------------------------------------

    /// Takes over what changed, and marks what has to be checked. Until everything is learned, nothing is different,
    /// so this can be stopped. Gives what was read, for each script, because the checks need it again.
    fn update(
        &mut self,
        items: Vec<Item>,
        asset_numbers: Set<String>,
        budget: &Arc<Budget>,
        counts: &mut Counts,
    ) -> Result<Vec<Option<Read<'a>>>, Stopped> {
        // Another place for one script can be another meaning for a name in all others.
        let has_moved = items.len() != self.entries.len()
            || items.iter().zip(&self.entries).any(|(new, entry)| {
                let old = &entry.item;
                (new.number, &new.name, &new.path) != (old.number, &old.name, &old.path)
            });
        let mut plans: Vec<Plan> = items
            .into_iter()
            .map(|item| match self.position(item.number).map(|at| &self.entries[at]) {
                Some(entry) if entry.is_same(&item, budget.steps) => Plan::Keep(item),
                old => {
                    let name = old.filter(|old| old.item.name == item.name);
                    let source = old.filter(|old| old.item.source == item.source);
                    let script = Script {
                        name: Some(name.map_or_else(|| self.texts.keep(&item.name), |old| old.name)),
                        source: source.map_or_else(|| self.texts.keep(&item.source), |old| old.source),
                        path: None,
                        runs: item.runs,
                    };
                    let is_text_new = old.is_none_or(|old| old.source != script.source || old.mistakes.is_none());
                    Plan::Learn(item, script, is_text_new)
                }
            })
            .collect();
        let new_places = has_moved.then(|| self.places_of(&plans));
        if let Some(places) = &new_places {
            plans = plans.into_iter().map(|plan| self.with_new_aims(plan, places)).collect();
        }
        let places = new_places.as_ref().unwrap_or(&self.places);
        let scripts = plans.iter().filter_map(|plan| {
            if let Plan::Learn(item, script, is_new) = plan {
                Some((item, *script, *is_new))
            } else {
                None
            }
        });
        // As in a complete check, no tree is left when the rest starts.
        let work = scripts.clone().collect();
        let known = on_all_cores(work, |(item, script, is_new): (&Item, Script<'a>, bool)| {
            let _timer = timings::script(Some(&item.path));
            within(budget, || {
                let tree = tree(script.source);
                // Counted apart: a script that takes too long for this can still tell others what it does.
                let mistakes = if is_new { within(budget, || mistakes(script.source, &tree)).ok() } else { None };
                budget::between();
                let offer = within(budget, || offer(script.source, &tree, item.number)).unwrap_or_default();
                budget::between();
                (mistakes, offer, picture(&tree, Reading::ByMeaning))
            })
        });
        let mut kept = 0;
        let work = scripts
            .zip(known)
            .map(|((item, script, _), known)| {
                (item.number, &*item.path, script, known, may_stay(&mut kept, script.source))
            })
            .collect();
        type Work<'w, 'a> = (usize, &'w str, Script<'a>, Result<(Option<Vec<Mistake>>, Offer, Picture), Over>, bool);
        let learned = on_all_cores(work, |(number, path, script, known, stays): Work<'_, 'a>| {
            let _timer = timings::script(Some(path));
            let (mistakes, offer, picture) = known?;
            within(budget, || {
                let aims = places.aims(&picture.needs, number, Some(path));
                let (parsed, file) = read(&script, &picture, aims.clone());
                let learned = learn(&parsed, file.clone());
                let read = stays.then_some((parsed, file));
                Lesson { read, mistakes, offer, needs: picture.needs, aims, learned }
            })
        });
        if budget.is_cancelled() {
            // Somebody waits for this to be over, and in a large game it takes long to free what was learned.
            on_all_cores(learned, drop);
            return Err(Stopped::Cancelled);
        }
        counts.parsed += learned.len();
        if let Some(places) = new_places {
            self.places = places;
        }
        let (news, reads) = self.take_over(plans, budget.steps, learned.into_iter(), counts);
        self.join(news, asset_numbers, counts);
        Ok(reads)
    }

    fn places_of(&self, plans: &[Plan<'a>]) -> Places<'a> {
        Places::new(plans.iter().map(|plan| match plan {
            Plan::Learn(item, script, _) => (item.number, script.name.unwrap_or_default(), &*item.path),
            Plan::Keep(item) => {
                let at = self.position(item.number).expect("what is kept was there");
                (item.number, self.entries[at].name, &*item.path)
            }
        }))
    }

    /// A script that means other modules than before has to be read again.
    fn with_new_aims(&self, plan: Plan<'a>, places: &Places<'a>) -> Plan<'a> {
        let Plan::Keep(item) = plan else { return plan };
        let entry = &self.entries[self.position(item.number).expect("what is kept was there")];
        if places.aims(&entry.needs, item.number, Some(&item.path)) == entry.aims {
            return Plan::Keep(item);
        }
        let script = Script { runs: item.runs, ..entry.text() };
        Plan::Learn(item, script, entry.mistakes.is_none())
    }

    /// Puts the new scripts next to the ones that stay. Says what is different, and gives what was read.
    fn take_over(
        &mut self,
        plans: Vec<Plan<'a>>,
        steps: u64,
        mut learned: impl Iterator<Item = Result<Lesson<'a>, Over>>,
        counts: &mut Counts,
    ) -> (News<'a>, Vec<Option<Read<'a>>>) {
        let mut old = std::mem::take(&mut self.entries).into_iter().enumerate().peekable();
        let mut reads = Vec::with_capacity(plans.len());
        let mut news = News::default();
        for plan in plans {
            let (item, script) = match plan {
                Plan::Keep(item) => (item, None),
                Plan::Learn(item, script, _) => (item, Some(script)),
            };
            while let Some((at, gone)) = old.next_if(|(_, entry)| entry.item.number < item.number) {
                news.leave(at, &gone);
            }
            let (at, before) = old.next_if(|(_, entry)| entry.item.number == item.number).unzip();
            news.was_at.push(at);
            let is_moved = before.as_ref().is_none_or(|before| before.item.path != item.path);
            let is_text_new =
                script.is_some_and(|script| before.as_ref().is_none_or(|old| old.source != script.source));
            self.has_moved |= is_moved;
            if is_moved || is_text_new {
                news.cells.insert(text_cell(item.number));
            }
            let Some(script) = script else {
                let mut entry = before.expect("what is kept was there");
                let is_switched = entry.item.runs != item.runs;
                counts.changed += usize::from(is_switched || is_moved);
                entry.is_due |= is_switched;
                entry.item = item;
                self.entries.push(entry);
                reads.push(None);
                continue;
            };
            // Another script moved, and now this one means another module.
            let is_same = before.as_ref().is_some_and(|old| old.is_same(&item, steps) && old.item.runs == item.runs);
            let is_changed = is_moved || !is_same;
            counts.changed += usize::from(is_changed);
            counts.invalidated += usize::from(!is_changed);
            let (mut is_unread, mut gave_up) = (false, None);
            let lesson = match learned.next().expect("one for each") {
                Ok(done) => done,
                // The others see an empty script for now.
                Err(over) => {
                    (is_unread, gave_up) = (true, (over == Over::Steps).then_some(steps));
                    let nothing = Script { source: "", ..script };
                    let aims = Aims::nothing(item.number);
                    let (parsed, file) = parse(&nothing, &Picture::default(), aims.clone());
                    let learned = learn(&parsed, file);
                    Lesson { read: None, mistakes: None, offer: Offer::default(), needs: Vec::new(), aims, learned }
                }
            };
            let Lesson { read, mistakes: new_mistakes, offer, needs, aims, learned: new } = lesson;
            self.is_unlinked |= before.as_ref().is_none_or(|before| before.offer != offer);
            let (told, mistakes, slot) = before.map_or((None, None, Slot::default()), |before| {
                // The mistakes only depend on the text, and on what modules give.
                let mistakes = if is_text_new { None } else { before.mistakes };
                let slot = if is_text_new || before.offer != offer {
                    let meant = before.slot.meant.filter(|_| before.offer.needs == offer.needs);
                    Slot { meant, ..Slot::default() }
                } else {
                    before.slot
                };
                (Some(before.learned), mistakes, slot)
            });
            // Without its old look it needs a new one.
            self.is_unlinked |= is_text_new && !offer.reads.is_empty();
            let mistakes = new_mistakes.or(mistakes);
            // If it says exactly the same as before, the game as a whole stays as it is.
            let learned = match &told {
                Some(told) if **told == new => told.clone(),
                _ => {
                    news.told.push(Told { number: item.number, was: at.zip(told), is: self.entries.len() });
                    Arc::new(new)
                }
            };
            self.entries.push(Entry {
                name: script.name.unwrap_or_default(),
                source: script.source,
                bytes: size(&learned) + offer.inside(&mut Seen::default()),
                learned,
                is_unread,
                mistakes,
                offer,
                needs,
                aims,
                slot,
                findings: Vec::new(),
                asked: Box::default(),
                is_due: gave_up.is_none(),
                gave_up,
                item,
            });
            reads.push(read);
        }
        old.for_each(|(at, gone)| news.leave(at, &gone));
        self.has_moved |= !news.gone.is_empty();
        self.is_unlinked |= self.has_moved;
        counts.changed += news.gone.len();
        (news, reads)
    }

    /// Makes the game as a whole new, if that is needed, and marks which scripts have to be checked again for it.
    fn join(&mut self, news: News<'a>, asset_numbers: Set<String>, counts: &mut Counts) {
        let _timer = timings::part(Part::Compare);
        let News { told, gone, was_at, mut cells } = news;
        let has_numbers = asset_numbers != *self.asset_numbers;
        if has_numbers {
            cells.extend(asset_numbers.symmetric_difference(&self.asset_numbers).map(|name| number_cell(name)));
            self.asset_numbers = asset_numbers.into();
        }
        let old = self.game.take();
        let make = |old| {
            let scripts = self.entries.iter().map(|entry| entry.learned.clone()).collect();
            let numbers = self.entries.iter().map(|entry| entry.item.number).collect();
            Game::new(scripts, numbers, self.asset_numbers.clone(), old)
        };
        let old = match old {
            Some(old) if (told.len() + gone.len()) * 2 <= self.entries.len() => old,
            old => {
                drop(old);
                self.game = Some(make(Old::Nothing));
                (counts.is_complete, counts.is_connected) = (true, true);
                self.entries.iter_mut().for_each(|entry| entry.is_due = true);
                return;
            }
        };
        let game = if told.is_empty() && gone.is_empty() {
            let mut old = old;
            old.set_asset_numbers(self.asset_numbers.clone());
            old
        } else {
            // First without what follows from the whole game.
            let mut own: Set<Cell> = Set::default();
            for Told { number, was, is } in &told {
                let is = &self.entries[*is].learned;
                let marks =
                    vec![0; is.file.records.len().max(was.as_ref().map_or(0, |(_, was)| was.file.records.len()))];
                let was = was.as_ref().map(|(_, was)| (&**was, &marks[..was.file.records.len()]));
                changed(was, Some((is, &marks[..is.file.records.len()])), *number, &mut own);
            }
            let has_same_scripts = gone.is_empty() && was_at.iter().all(Option::is_some);
            // What follows from the game is kept by the position of each function.
            let has_same = |what: fn(&Learned, &Learned) -> bool| {
                let is_same = |told: &Told| {
                    let was = told.was.as_ref().map(|(_, was)| was);
                    was.is_some_and(|was| what(was, &self.entries[told.is].learned))
                };
                has_same_scripts && told.iter().all(is_same)
            };
            if kinds(&own) & FOLLOWS == 0 && has_same(has_same_functions) {
                cells.extend(own);
                make(Old::All(old.into_derived()))
            } else {
                counts.is_connected = true;
                let solved = old.solved();
                let before = old.marks(solved);
                let game = make(if has_same(has_same_names) {
                    Old::Functions(old.into_derived(), told.iter().map(|told| told.is).collect())
                } else {
                    drop(old);
                    Old::Nothing
                });
                let after = game.marks(solved);
                let mut told = told.into_iter().peekable();
                for (is, was_at) in was_at.iter().enumerate() {
                    let entry = &self.entries[is];
                    let was = match told.next_if(|told| told.is == is) {
                        Some(told) => told.was,
                        None => {
                            was_at.filter(|at| before.of(*at) != after.of(is)).map(|at| (at, entry.learned.clone()))
                        }
                    };
                    let is_new = was_at.is_none();
                    if is_new || was.is_some() {
                        let was = was.as_ref().map(|(at, was)| (&**was, before.of(*at)));
                        changed(was, Some((&entry.learned, after.of(is))), entry.item.number, &mut cells);
                    }
                }
                for (number, at, was) in &gone {
                    changed(Some((was, before.of(*at))), None, *number, &mut cells);
                }
                after.retied(&before, &mut cells);
                game
            }
        };
        self.game = Some(game);
        #[cfg(test)]
        self.note(&cells);
        for entry in self.entries.iter_mut().filter(|entry| !entry.is_due) {
            entry.is_due = asks_any(&entry.asked, &cells);
            counts.invalidated += usize::from(entry.is_due);
        }
    }

    /// Finds out what modules give, and looks again at the scripts for which that is different now.
    fn link(&mut self, budget: &Arc<Budget>, counts: &mut Counts) -> Result<(), Stopped> {
        if !self.is_unlinked {
            return Ok(());
        }
        let _timer = timings::part(Part::Link);
        let mut slots: Vec<Slot> = self.entries.iter_mut().map(|entry| std::mem::take(&mut entry.slot)).collect();
        if std::mem::take(&mut self.has_moved) {
            slots.iter_mut().for_each(|slot| slot.meant = None);
        }
        let entries = &self.entries;
        let givers: Vec<Giver> = entries
            .iter()
            .map(|entry| Giver { number: entry.item.number, path: Some(&entry.item.path), offer: &entry.offer })
            .collect();
        let mut changed = Vec::new();
        let done = given::link(&givers, &self.places, &mut slots, &mut changed, budget, |looks| {
            let made = look(looks, |at| (entries[at].source, entries[at].item.number), budget);
            (!budget.is_cancelled()).then_some(made)
        });
        drop(givers);
        counts.linked = changed.len();
        for (entry, slot) in self.entries.iter_mut().zip(slots) {
            entry.slot = slot;
        }
        for at in changed {
            let entry = &mut self.entries[at];
            counts.invalidated += usize::from(!entry.is_due);
            entry.is_due = true;
        }
        done.ok_or(Stopped::Cancelled)?;
        self.is_unlinked =
            self.entries.iter().any(|entry| entry.slot.linked.as_ref().is_some_and(|linked| linked.print == 0));
        Ok(())
    }

    // Checking ---------------------------------------------------------------------------------

    /// Checks every script that is due. What is finished stays, also if the rest is stopped.
    fn check_due(
        &mut self,
        mut reads: Vec<Option<Read<'a>>>,
        budget: &Arc<Budget>,
        counts: &mut Counts,
    ) -> Result<(), Stopped> {
        let Self { entries, game, .. } = &mut *self;
        let game = game.as_ref().expect("it was just put together");
        for entry in entries.iter_mut() {
            // One that couldn't be read is tried when it is learned, and never here.
            let is_worth_it = entry.gave_up.is_none_or(|before| before < budget.steps);
            entry.is_due =
                if entry.is_unread { is_worth_it } else { entry.is_due || is_worth_it && entry.gave_up.is_some() };
        }
        let due: Vec<usize> = (0..entries.len()).filter(|at| entries[*at].is_due && !entries[*at].is_unread).collect();
        counts.reused = entries.len() - entries.iter().filter(|entry| entry.is_due).count();
        counts.kept_findings = entries.iter().filter(|entry| !entry.is_due).map(|entry| entry.findings.len()).sum();
        let scripts: Vec<Script> = entries.iter().map(Entry::script).collect();
        let work = due.iter().map(|at| (*at, reads[*at].take())).collect();
        let checked = on_all_cores(work, |(at, given): (usize, Option<Read<'a>>)| {
            let entry = &entries[at];
            let _timer = timings::script(Some(&entry.item.path));
            let is_given = given.is_some();
            let asker = Asker::noting(&CHECK);
            let result = within(budget, || {
                // Most scripts have both already. Then nobody needs the tree.
                let is_needed = given.is_none() || entry.known().is_none();
                let tree = if is_needed { Some(tree(entry.source)) } else { None };
                let made = tree.as_ref().filter(|_| entry.known().is_none()).map(|tree| mistakes(entry.source, tree));
                let again = || {
                    let picture = picture(tree.as_ref().expect("it is needed"), Reading::ByMeaning);
                    read(&entry.text(), &picture, entry.aims.clone())
                };
                let read = given.unwrap_or_else(again);
                let known = entry.known().or(made.as_deref()).unwrap_or_default();
                let position = |number| entries.binary_search_by_key(&number, |entry| entry.item.number).ok();
                (check_one(&scripts, at, read, known, position, game, &asker), made)
            });
            (result, asker.asked(), is_given)
        });
        drop(scripts);
        for (at, (result, asked, is_given)) in due.into_iter().zip(checked) {
            counts.parsed += usize::from(!is_given);
            let entry = &mut entries[at];
            entry.findings.clear();
            entry.asked = asked;
            entry.gave_up = matches!(result, Err(Over::Steps)).then_some(budget.steps);
            entry.is_due = result.is_err() && entry.gave_up.is_none();
            let Ok((mut findings, mistakes)) = result else { continue };
            counts.checked += 1;
            findings.retain(|finding| finding.rule.on);
            for finding in &mut findings {
                for place in std::iter::once(&mut finding.place).chain(&mut finding.path) {
                    place.script = entries[place.script].item.number;
                }
            }
            let entry = &mut entries[at];
            entry.findings = findings;
            entry.mistakes = mistakes.or(entry.mistakes.take());
        }
        if budget.is_cancelled() && entries.iter().any(|entry| entry.is_due) {
            return Err(Stopped::Cancelled);
        }
        Ok(())
    }

    fn check_fixes(&self, findings: &[Finding], budget: &Arc<Budget>) -> Result<Vec<bool>, Stopped> {
        let good = on_all_cores(findings.iter().collect(), |finding: &Finding| {
            let (Some(at), Some(game)) = (self.position(finding.place.script), &self.game) else { return false };
            let entry = &self.entries[at];
            let aims = |needs: &[Need]| self.places.aims(needs, entry.item.number, Some(&entry.item.path));
            within(budget, || check_fix(&entry.text(), at, finding, game, aims)).unwrap_or(false)
        });
        if budget.is_cancelled() {
            Err(Stopped::Cancelled)
        } else {
            Ok(good)
        }
    }

    /// How many bytes each kind of thing takes that stays until the next check.
    fn stores(&self) -> Vec<(&'static str, usize)> {
        let seen = &mut Seen::default();
        let of = |seen: &mut Seen, what: &dyn Fn(&Entry<'a>, &mut Seen) -> usize| -> usize {
            self.entries.iter().map(|entry| what(entry, seen)).sum()
        };
        // The texts belong to the texts, also where a script points to one.
        let texts = size_of_val(&*self.texts.slots) + self.texts.bytes() + self.texts.used() * 2 * size_of::<usize>();
        let facts = of(seen, &|entry, seen| entry.learned.inside(seen));
        let game = self.game.inside(seen) + self.asset_numbers.inside(seen);
        let results = of(seen, &|entry, seen| {
            let paths = entry.item.path.inside(seen);
            size_of::<Entry>() + paths + entry.findings.inside(seen) + entry.mistakes.inside(seen)
        });
        let given =
            of(seen, &|entry, seen| entry.offer.inside(seen) + entry.needs.inside(seen) + entry.slot.inside(seen));
        let asked = of(seen, &|entry, seen| entry.asked.inside(seen));
        vec![
            ("texts", texts),
            ("facts about each script", facts),
            ("all scripts together", game),
            ("findings", results),
            ("what modules give", given),
            ("what each finding depends on", asked),
        ]
    }

    /// How many bytes all of it takes, roughly.
    fn memory(&self) -> usize {
        let of = |entry: &Entry| {
            let findings = entry.findings.len() * 2 * size_of::<Finding>();
            size_of::<Entry>() + entry.bytes + findings + size_of_val(&*entry.asked)
        };
        self.texts.bytes() + self.entries.iter().map(of).sum::<usize>()
    }
}

/// Did a script ask for one of these?
fn asks_any(asked: &[Cell], cells: &Set<Cell>) -> bool {
    !cells.is_empty() && asked.iter().any(|cell| cells.contains(cell))
}

/// A script that tells something else than before.
struct Told<'a> {
    number: usize,
    /// Its position and what it told before, if it was there.
    was: Option<(usize, Arc<Learned<'a>>)>,
    /// Its position now.
    is: usize,
}

/// What is different from the last time.
#[derive(Default)]
struct News<'a> {
    told: Vec<Told<'a>>,
    /// The scripts that aren't there any more: number, position, and what they told.
    gone: Vec<(usize, usize, Arc<Learned<'a>>)>,
    /// For each script now, its position before.
    was_at: Vec<Option<usize>>,
    /// The facts that are different. Texts and full names are already in here.
    cells: Set<Cell>,
}

impl<'a> News<'a> {
    fn leave(&mut self, at: usize, entry: &Entry<'a>) {
        self.cells.insert(text_cell(entry.item.number));
        self.gone.push((entry.item.number, at, entry.learned.clone()));
    }
}

/// How many bytes one script's facts take, roughly.
fn size(learned: &Learned) -> usize {
    let file = &learned.file;
    let of = |record: &Record| {
        size_of::<Record>()
            + record.calls.len() * size_of::<Call>()
            + record.ends.len() * size_of::<End>()
            + record.passes.len() * size_of::<Pass>()
            + record.stores.len() * size_of::<Store>()
            + record.params.len() * size_of::<&str>()
    };
    let names = learned.links.mentioned.len() + file.siblings.len() + file.requires.0.len();
    // A set keeps some room free.
    size_of::<Learned>() + file.records.iter().map(of).sum::<usize>() + names * 2 * size_of::<&str>()
}
