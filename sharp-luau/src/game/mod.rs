//! Checks the scripts of a whole Roblox game: rule breaking, hacks, hidden code and bugs.
//!
//! First every script is learned, then each one is checked with what is known about all of them, because a
//! problem often starts in one script and ends in another. Both steps use every core of the computer.
//!
//! [`check`] does all of it once. A [`session::Session`] keeps what it learned, and does only what a change needs.

mod bugs;
mod checker;
mod checks;
mod facts;
mod follow;
mod given;
mod hidden;
mod known;
mod learn;
mod links;
mod parse;
pub(crate) use parse::is_frame_event;
mod passed;
mod places;
pub mod reasons;
pub mod rules;
pub mod session;
mod shape;
pub mod side;
pub mod timings;
mod token;
mod trace;
mod util;
mod weigh;
mod whole;
#[doc(hidden)]
pub mod work;

use std::cell::OnceCell;
use std::num::NonZero;
use std::panic::resume_unwind;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::budget::{self, within, Budget, Over, Steps};
pub use checker::Edit;
use checker::Problem;
use facts::{File, OWN};
use given::{Giver, Linked, Look, Slot};
use learn::Learned;
use parse::Parsed;
use places::{Aims, Places};
use rules::{rule, Rule};
use side::Runs;
use timings::Part;
use util::{Map, Set};
use whole::{Asker, Game, Old, CHECK};

use crate::because::Reason;
use crate::diag::LineMap;
use crate::gives::{self, Imports, Offer};
use crate::lexer;
use crate::lint;
use crate::parser;
use crate::picture::Picture;
use crate::room::Mode;
use crate::ways::Need;

#[derive(Clone, Copy, Default, Debug)]
pub struct Script<'a> {
    /// The script's own name, which other scripts use to require it.
    pub name: Option<&'a str>,
    /// Its full place in the game.
    pub path: Option<&'a str>,
    pub source: &'a str,
    /// Where and whether it runs. The default says nothing, for scripts that aren't in a game.
    pub runs: Runs,
}

/// A place that a problem goes through.
#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    /// Which of the scripts it is.
    pub script: usize,
    pub line: u32,
    /// The line of code itself, shortened.
    pub code: String,
    /// Why the problem is there, if this place only explains it: "'price' is nil from here on".
    pub says: Option<String>,
}

#[derive(Clone)]
pub struct Finding {
    pub rule: &'static Rule,
    pub why: String,
    pub todo: String,
    pub place: Place,
    /// What exactly is wrong on this line, when the rule covers many mistakes.
    pub note: Option<String>,
    /// The way the problem travels, when it goes through more than one place.
    pub path: Vec<Place>,
    /// Only there when `fix` can solve it.
    pub edits: Vec<Edit>,
}

/// Runs `work` on every item, on all cores, and gives the results in the same order.
pub(crate) fn on_all_cores<T: Send, R: Send>(items: Vec<T>, work: impl Fn(T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, NonZero::get).min(items.len());
    if threads <= 1 {
        return items.into_iter().map(work).collect();
    }
    let slots: Vec<Mutex<(Option<T>, Option<R>)>> =
        items.into_iter().map(|item| Mutex::new((Some(item), None))).collect();
    let next = AtomicUsize::new(0);
    let budget = budget::current();
    let run = || {
        while let Some(slot) = slots.get(next.fetch_add(1, Ordering::Relaxed)) {
            // Nobody else uses this slot, so the lock is never contended.
            let mut slot = slot.lock().expect("no other thread uses this slot");
            slot.1 = slot.0.take().map(&work);
        }
        work::hand_in();
    };
    std::thread::scope(|scope| {
        let help = || {
            budget::share(budget.clone());
            run();
        };
        let start = |_| {
            // Deeply nested code needs a deep stack.
            let thread = std::thread::Builder::new().stack_size(STACK);
            // With fewer threads the rest of them do the work.
            thread.spawn_scoped(scope, help).ok()
        };
        let helpers: Vec<_> = (1..threads).filter_map(start).collect();
        run();
        // Letting go of a thread in the moment in which it ends can crash in the C library of Linux, so wait for each.
        for helper in helpers {
            if let Err(mistake) = helper.join() {
                resume_unwind(mistake);
            }
        }
    });
    let result = |slot: Mutex<(Option<T>, Option<R>)>| slot.into_inner().expect("no thread stopped").1;
    slots.into_iter().map(|slot| result(slot).expect("every item was done")).collect()
}
/// Enough for the most deeply nested code that the parsers accept.
pub(crate) const STACK: usize = 64 << 20;

/// The text of a line, without the space around it and not too long.
fn shorten(text: &str) -> String {
    let text = text.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\u{b}');
    if text.len() <= 90 {
        return text.to_owned();
    }
    // Don't cut a letter such as "é" in half.
    let last = (0..=90).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
    format!("{}...", &text[..last])
}

/// Such a script is often left over. It can still be turned on or copied, so its problems are not hidden.
const SWITCHED_OFF: &str = "This script is switched off (Enabled), so nothing happens until something turns it on.";

/// Where the lines of the scripts begin, for those that were needed so far.
type Lines = Map<usize, LineMap>;

fn place(scripts: &[Script], lines: &mut Lines, script: usize, line: u32, says: Option<String>) -> Place {
    let source = scripts[script].source;
    let lines = lines.entry(script).or_insert_with(|| LineMap::new(source.as_bytes()));
    Place { script, line, code: shorten(lines.text(source, line)), says }
}

fn finding(scripts: &[Script], lines: &mut Lines, script: usize, problem: Problem) -> Finding {
    let mut place = |script: usize, line: u32| place(scripts, lines, script, line, None);
    let rule = rule(problem.rule);
    let mut path: Vec<Place> = Vec::new();
    for step in &problem.trail {
        let from = if step.file == OWN { script } else { step.file as usize };
        // The same line twice says nothing new.
        if path.last().is_none_or(|before| before.line != step.line || before.script != from) {
            path.push(place(from, step.line));
        }
    }
    Finding {
        rule,
        why: problem.why.unwrap_or_else(|| rule.why.into()),
        todo: problem.todo.unwrap_or_else(|| rule.todo.into()),
        place: place(script, problem.line),
        note: scripts[script].runs.is_off.then(|| SWITCHED_OFF.into()),
        path: if path.len() > 1 { path } else { Vec::new() },
        edits: problem.edits,
    }
}

type Read<'a> = (Parsed<'a>, File<'a>);

/// How the names in a script are understood.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reading {
    /// Each one stands for the variable that Luau would take. Only in a script with a mistake, which has no variables,
    /// the word decides.
    ByMeaning,
    /// Only the word decides, as it was before there was a [`Picture`]. For comparing the two in tests.
    ByWord,
}

/// Reads a script as Luau does. Both the picture and the mistakes come from this one tree.
fn tree(source: &str) -> parser::Parsed {
    let _timer = timings::part(Part::Tree);
    tree_with(source, Imports::new())
}

/// The same with what is known about the modules that it requires.
fn tree_with(source: &str, imports: Imports) -> parser::Parsed {
    let tree = parser::parse(source.as_bytes());
    if tree.errors.is_empty() {
        tree.flow_in_game(imports);
    }
    tree
}

/// What a script says about modules, if the interpreter may help that much. `number` is the script's own.
fn offer(source: &str, tree: &parser::Parsed, number: usize) -> Offer {
    if budget::mode() < Mode::Balanced {
        return Offer::default();
    }
    let _timer = timings::part(Part::Link);
    gives::offer(source.as_bytes(), tree, number)
}

/// Looks at some scripts again with what their modules give them.
fn look<'s>(looks: Vec<Look>, source: impl Fn(usize) -> (&'s str, usize) + Sync, budget: &Arc<Budget>) -> Vec<Linked> {
    on_all_cores(looks, |Look { at, print, imports }| {
        let (source, number) = source(at);
        let result = within(budget, || {
            let tree = tree_with(source, imports);
            let gift = offer(source, &tree, number).gift;
            given::Result { mistakes: mistakes(source, &tree), gift }
        });
        // Only the same number of steps ends at the same place again.
        let is_final = !matches!(result, Err(Over::Cancelled | Over::Time));
        Linked { print: if is_final { print } else { 0 }, result: result.ok() }
    })
}

/// What the tree means. The tree itself takes far more room, so it goes before the script is read for the checks: with
/// both there, the program for Windows took a third longer.
fn picture(tree: &parser::Parsed, reading: Reading) -> Picture {
    let _timer = timings::part(Part::Read);
    if !tree.errors.is_empty() {
        return Picture::default();
    }
    match reading {
        Reading::ByMeaning => Picture::new(&tree.ast, tree.flow()),
        Reading::ByWord => Picture { paths: tree.flow().paths.clone(), ..Picture::default() },
    }
}

/// Reads a script for the checks. `aims` says which modules it requires.
fn parse<'a>(script: &Script<'a>, picture: &Picture, aims: Aims<'a>) -> Read<'a> {
    let _timer = timings::part(Part::Read);
    let (parsed, file) = Parsed::new(script.source, script.name, picture, aims);
    (parsed, File { side: script.runs.side, ..file })
}

fn read<'a>(script: &Script<'a>, picture: &Picture, aims: Aims<'a>) -> Read<'a> {
    work::count(|work| work.scripts += 1);
    parse(script, picture, aims)
}

/// Where the scripts of a complete check are. Their numbers are their positions.
fn places<'a>(scripts: &[Script<'a>]) -> Places<'a> {
    let all = scripts.iter().enumerate();
    Places::new(all.filter_map(|(number, script)| Some((number, script.name?, script.path?))))
}

/// What was read takes about 20 times as much room as the text. The check needs it again after everything is learned,
/// but in a very large game reading a script twice is better than running out of memory: only the first ones are kept.
/// With a smaller number here, the program for Windows got slower.
const KEPT_TEXT: usize = 16 << 20;

/// For each text, in order, whether what is read of it can stay.
fn may_stay(kept: &mut usize, source: &str) -> bool {
    *kept += source.len();
    *kept <= KEPT_TEXT
}

/// Learns every script. `numbers` are the names of value objects that hold an asset number.
fn learn<'a>(
    scripts: &[Script<'a>],
    numbers: &[&str],
    keeps: bool,
    reading: Reading,
) -> (Vec<Option<Read<'a>>>, Vec<Vec<Mistake>>, Game<'a>) {
    let budget = budget::current().unwrap_or_default();
    // Every tree is gone before the rest starts: next to what stays, they made the program for Windows a third slower.
    let known = on_all_cores(scripts.iter().enumerate().collect(), |(number, script)| {
        let _timer = timings::script(script.path);
        let tree = tree(script.source);
        let (mistakes, offer) = if keeps {
            (mistakes(script.source, &tree), offer(script.source, &tree, number))
        } else {
            Default::default()
        };
        ((mistakes, offer), picture(&tree, reading))
    });
    let (known, pictures): (Vec<_>, Vec<_>) = known.into_iter().unzip();
    let (mut mistakes, offers): (Vec<_>, Vec<_>) = known.into_iter().unzip();
    let places = places(scripts);
    if keeps {
        let giver = |(number, (script, offer)): (usize, (&Script<'a>, _))| Giver { number, path: script.path, offer };
        let givers: Vec<Giver> = scripts.iter().zip(&offers).enumerate().map(giver).collect();
        let mut slots: Vec<Slot> = scripts.iter().map(|_| Slot::default()).collect();
        given::link(&givers, &places, &mut slots, &mut Vec::new(), &budget, |looks| {
            Some(look(looks, |at| (scripts[at].source, at), &budget))
        });
        for (mistakes, slot) in mistakes.iter_mut().zip(slots) {
            if let Some(result) = slot.linked.and_then(|linked| linked.result) {
                *mistakes = result.mistakes;
            }
        }
    }
    let mut kept = 0;
    let stays = |script: &Script| keeps && may_stay(&mut kept, script.source);
    let work = scripts.iter().enumerate().zip(scripts.iter().map(stays)).zip(pictures).collect();
    let all = on_all_cores(work, |(((number, script), stays), picture)| {
        let _timer = timings::script(script.path);
        let aims = places.aims(&picture.needs, number, script.path);
        let (parsed, file) = read(script, &picture, aims);
        let learned = Arc::new(learn::learn(&parsed, file.clone()));
        (stays.then_some((parsed, file)), learned)
    });
    let (reads, learned): (Vec<_>, Vec<Arc<Learned>>) = all.into_iter().unzip();
    let numbers: Set<String> = numbers.iter().map(|name| (*name).to_owned()).collect();
    (reads, mistakes, Game::new(learned, (0..scripts.len()).collect(), numbers.into(), Old::Nothing))
}

/// What each script gets from the modules that it requires, for the tests that really run them.
#[doc(hidden)]
pub fn imports<'a>(scripts: &[Script<'a>]) -> Vec<Imports> {
    let budget = budget::current().unwrap_or_default();
    let offers: Vec<Offer> =
        scripts.iter().enumerate().map(|(number, script)| offer(script.source, &tree(script.source), number)).collect();
    let giver = |(number, (script, offer)): (usize, (&Script<'a>, _))| Giver { number, path: script.path, offer };
    let givers: Vec<Giver> = scripts.iter().zip(&offers).enumerate().map(giver).collect();
    let mut slots: Vec<Slot> = scripts.iter().map(|_| Slot::default()).collect();
    let mut given = vec![Imports::new(); scripts.len()];
    given::link(&givers, &places(scripts), &mut slots, &mut Vec::new(), &budget, |looks| {
        for one in &looks {
            given[one.at].clone_from(&one.imports);
        }
        Some(look(looks, |at| (scripts[at].source, at), &budget))
    });
    given
}

/// A mistake that stops a script. It only depends on the text of that script.
struct Mistake {
    line: u32,
    rule: &'static str,
    message: String,
    /// The lines that lead to it, with what each of them says.
    because: Vec<Cause>,
}

struct Cause {
    /// The number of the script, if it is another one.
    script: Option<usize>,
    line: u32,
    says: String,
}

/// Where the code of a script ends: its last sign, and where nothing but empty lines and notes are left.
fn end_of_code(source: &str) -> Option<(u32, u32)> {
    match &lexer::lex(source.as_bytes()).tokens[..] {
        [.., last, end] if end.tok == lexer::Tok::Eof => Some((last.span.end.saturating_sub(1), last.span.end)),
        _ => None,
    }
}

fn mistakes(source: &str, tree: &parser::Parsed) -> Vec<Mistake> {
    let _timer = timings::part(Part::Lint);
    let lines = LineMap::new(source.as_bytes());
    let mut found: Vec<Mistake> = Vec::new();
    // Read once, and only for a script with a mistake: there can be thousands of them.
    let end = OnceCell::new();
    for error in lint::mistakes_in(source.as_bytes(), tree) {
        let unreadable = error.rule == "Syntax";
        // A script that stops in the middle of something is shown where its code ends. Otherwise one more empty line
        // or note at the end would look like another problem.
        let start = match end.get_or_init(|| end_of_code(source)) {
            Some((last, rest)) if unreadable && error.span.start >= *rest => *last,
            _ => error.span.start,
        };
        let line = lines.line(start);
        let rule = match error.rule {
            "Syntax" => "broken-script",
            "ImpossibleCondition" => "dead-branch",
            "PilingConnections" => "piling-connections",
            _ => "failing-line",
        };
        let cause = |reason: Reason| match reason.there {
            Some((script, line)) => Cause { script: Some(script), line, says: reason.says },
            None => Cause { script: None, line: lines.line(reason.at), says: reason.says },
        };
        let because = error.because.into_iter().map(cause).collect();
        found.push(Mistake { line, rule, message: error.message, because });
    }
    found
}

/// Checks one script of a game, once all of them were learned.
fn check_one<'a>(
    scripts: &[Script],
    index: usize,
    (parsed, file): Read<'a>,
    mistakes: &[Mistake],
    position: impl Fn(usize) -> Option<usize>,
    game: &Game<'a>,
    asker: &Asker,
) -> Vec<Finding> {
    let file = File { script: index, ..file };
    let problems = checker::check(&parsed, file, Some(game.ask(asker)));
    let _timer = timings::part(Part::Tell);
    let (mut lines, mut lines_of) = (Lines::default(), Lines::default());
    let steps = Steps::default();
    let mut tell = |problem| {
        steps.tick();
        finding(scripts, &mut lines, index, problem)
    };
    let mut found: Vec<Finding> = problems.into_iter().map(&mut tell).collect();
    // What stops the script, unless there is already something about that line.
    let mut lines_told: Set<u32> = found.iter().map(|other| other.place.line).collect();
    for mistake in mistakes {
        // As long as a rule is only tried out, it doesn't take the place of another one.
        let is_new = if rule(mistake.rule).on { lines_told.insert(mistake.line) } else { true };
        if !is_new {
            continue;
        }
        let mut here = tell(Problem::new(mistake.rule, mistake.line));
        if !mistake.because.is_empty() {
            // The way begins at the problem, like every other way.
            here.path = vec![here.place.clone()];
            for cause in &mistake.because {
                let script = match cause.script {
                    Some(number) => position(number),
                    None => Some(index),
                };
                let Some(script) = script else { continue };
                here.path.push(place(scripts, &mut lines_of, script, cause.line, Some(cause.says.clone())));
            }
        }
        let message = &mistake.message;
        let note = here.note.map_or_else(|| message.clone(), |off| format!("{message}. {off}"));
        found.push(Finding { note: Some(note), ..here });
        if mistake.rule == "broken-script" {
            break; // One mistake often causes more of these further down.
        }
    }
    found
}

/// Checks a whole game. The findings are in the order of the scripts.
pub fn check(scripts: &[Script], numbers: &[&str]) -> Vec<Finding> {
    let mut found = check_with_all(scripts, numbers);
    found.retain(|finding| finding.rule.on);
    found
}

/// The same with the rules that are still being tried out, to measure them.
pub fn check_with_all(scripts: &[Script], numbers: &[&str]) -> Vec<Finding> {
    check_all(scripts, numbers, Reading::ByMeaning)
}

/// The same with only words, as it was before there was a [`Picture`]. The tests compare the two.
#[doc(hidden)]
pub fn check_by_words(scripts: &[Script], numbers: &[&str]) -> Vec<Finding> {
    let mut found = check_all(scripts, numbers, Reading::ByWord);
    found.retain(|finding| finding.rule.on);
    found
}

fn check_all(scripts: &[Script], numbers: &[&str], reading: Reading) -> Vec<Finding> {
    let (reads, mistakes, game) = learn(scripts, numbers, true, reading);
    let places = places(scripts);
    let checked = on_all_cores(reads.into_iter().enumerate().collect(), |(index, read)| {
        let script = &scripts[index];
        let _timer = timings::script(script.path);
        let read = read.unwrap_or_else(|| {
            let picture = picture(&tree(script.source), reading);
            self::read(script, &picture, places.aims(&picture.needs, index, script.path))
        });
        check_one(scripts, index, read, &mistakes[index], Some, &game, &Asker::new(&CHECK))
    });
    checked.into_iter().flatten().collect()
}

/// The script with the fix of a finding, or nothing if the fix doesn't fit it.
fn apply(source: &str, finding: &Finding) -> Option<String> {
    let mut edits: Vec<&Edit> = finding.edits.iter().collect();
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.start));
    let mut fixed = source.to_owned();
    for edit in &edits {
        if source.get(edit.start..edit.end)? != edit.old {
            return None; // The script changed since the check.
        }
        fixed.replace_range(edit.start..edit.end, &edit.text);
    }
    (!edits.is_empty()).then_some(fixed)
}

/// Whether each finding can be fixed with its edits: the problem must be gone, nothing new may appear, and the
/// script must still be readable. Each one is tried apart from the others.
pub fn check_fixes(scripts: &[Script], numbers: &[&str], findings: &[&Finding]) -> Vec<bool> {
    let (_, _, game) = learn(scripts, numbers, false, Reading::ByMeaning);
    let places = places(scripts);
    on_all_cores(findings.to_vec(), |finding| {
        let index = finding.place.script;
        scripts.get(index).is_some_and(|script| {
            let aims = |needs: &[Need]| places.aims(needs, index, script.path);
            check_fix(script, index, finding, &game, aims)
        })
    })
}

fn check_fix<'a>(
    script: &Script,
    index: usize,
    finding: &Finding,
    game: &Game,
    aims: impl Fn(&[Need]) -> Aims<'a>,
) -> bool {
    let Some(fixed) = apply(script.source, finding) else { return false };
    let count = |source: &str| {
        let tree = tree(source);
        let picture = picture(&tree, Reading::ByMeaning);
        let (parsed, file) = parse(&Script { source, ..*script }, &picture, aims(&picture.needs));
        let asker = Asker::new(&CHECK);
        let problems = checker::check(&parsed, File { script: index, ..file }, Some(game.ask(&asker)));
        let errors = lint::errors_in(source.as_bytes(), &tree);
        // An unreadable script shows no other errors, so the two are counted apart.
        let unreadable = errors.iter().filter(|error| error.rule == "Syntax").count();
        let same = problems.iter().filter(|problem| problem.rule == finding.rule.name).count();
        [same, problems.len(), unreadable, errors.len() - unreadable]
    };
    let (before, after) = (count(script.source), count(&fixed));
    after[0] < before[0] && after[1] < before[1] && after[2] <= before[2] && after[3] <= before[3]
}
