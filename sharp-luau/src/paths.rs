//! The paths through each function of a script: where a run can go from each place, and where it ends.
//!
//! A [`Spot`] is a piece of code that runs from its beginning to its end. A [`Way`] leads from one spot to another, or
//! out of the function, and may depend on the answer to a question. All of it is made from the tree in one walk
//! ([`Paths::new`]), and is small and without references, so it can go to another thread as a part of the
//! [`crate::picture::Picture`].
//!
//! Luau has no "goto". So the spots are in the order of the text, and only the end of a loop leads back. A walk from
//! the first spot to
//! the last one sees every spot after those that lead to it, except for these ways back.
//!
//! What isn't followed: an error that any call can raise, and a coroutine that nobody wakes up again.

use crate::ast::*;
use crate::diag::Span;

/// Where a way goes that returns, or comes to the end of the function.
pub const ENDS: u32 = u32::MAX;
/// Where a way goes that stops with an error.
pub const FAILS: u32 = u32::MAX - 1;
/// The way doesn't depend on anything.
const ALWAYS: u32 = u32::MAX;
/// The way from the first spot of a loop to what comes after it. No run goes there, but if a loop never ends, that is a
/// mistake that somebody will correct. So what comes after it is looked at as well.
const PAST: u32 = u32::MAX - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    pub from: u32,
    /// A spot, [`ENDS`] or [`FAILS`].
    pub to: u32,
    /// Twice the number of the test, and one more if the answer is yes.
    test: u32,
}

impl Way {
    /// The test that it depends on, and the answer.
    pub fn when(&self) -> Option<(usize, bool)> {
        (self.test < PAST).then_some(((self.test / 2) as usize, self.test % 2 == 1))
    }
    /// Leads past a loop that never ends. It is only open if there is no other way out of that loop.
    pub fn is_past(&self) -> bool {
        self.test == PAST
    }
    /// Goes around a loop once more.
    pub fn is_back(&self) -> bool {
        self.to <= self.from
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// Where it begins, in bytes. It goes on until the next spot of its function.
    pub at: u32,
}

/// A question that decides where to go. "and", "or" and "not" are ways, so they are never in it at the top.
#[derive(Clone, Copy, Debug)]
pub struct Test {
    pub start: u32,
    pub end: u32,
    /// What follows from the answers, as a part of [`Paths::said`].
    first: u32,
    last: u32,
}

/// Another question whose answer is known too: after "local ok = a and b", a yes to `ok` is a yes to both.
#[derive(Clone, Copy, Debug)]
pub struct Said {
    pub start: u32,
    pub end: u32,
    /// The answer to the test, and the one to this question that follows from it.
    pub when: bool,
    pub is: bool,
}

/// A local variable gets a value.
#[derive(Clone, Copy, Debug)]
pub struct Change {
    /// The statement. The variable has the new value after it.
    pub start: u32,
    pub end: u32,
    pub variable: u32,
    pub function: u32,
    /// The script writes the value down, such as `5`.
    pub is_fixed: bool,
    /// The variables in the new value, as a part of [`Paths::sources`].
    first: u32,
    last: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Loop {
    /// The first word of it, and the end.
    pub start: u32,
    pub end: u32,
    pub function: u32,
    /// Its spots, from the one that every round begins with. The next one after them is behind the loop.
    pub first: u32,
    pub last: u32,
}

/// Where the parts of one function are.
#[derive(Clone, Copy, Debug, Default)]
pub struct Route {
    pub start: u32,
    pub end: u32,
    /// Its number in the tree. That counts functions in types too, so it can be higher than the one here.
    pub id: u32,
    /// The function around it.
    pub parent: u32,
    /// Its spots. The first one is where it begins.
    pub first: u32,
    pub last: u32,
    ways: (u32, u32),
    /// It runs right where it is written, because it is given to "pcall".
    pub in_place: bool,
}

#[derive(Clone, Default, Debug)]
pub struct Paths {
    /// From top to bottom. The first one is the script itself.
    pub functions: Vec<Route>,
    pub spots: Vec<Spot>,
    /// Whether a run can come to each spot. The only conditions that count for this are fixed values, until
    /// [`crate::flow::Flow`] has looked at the variables.
    pub reached: Vec<bool>,
    /// For each function, sorted by where they go.
    pub ways: Vec<Way>,
    /// Whether a run can go each way.
    pub open: Vec<bool>,
    pub tests: Vec<Test>,
    pub said: Vec<Said>,
    /// From top to bottom, by their ends.
    pub changes: Vec<Change>,
    /// For each variable, where it gets a value for the last time.
    pub lasts: Vec<u32>,
    pub sources: Vec<u32>,
    /// From top to bottom.
    pub loops: Vec<Loop>,
}

/// What a change gives to its variable.
#[derive(Clone, Copy, Debug)]
pub enum Given<'t> {
    Value(&'t Expr),
    /// Nothing is written there, as in `local x`.
    Nothing,
    /// There are more variables than values, so this one is nil.
    Missing,
    Function(FunctionId),
    /// A further result of the last value, which can have several. The first one is number 0.
    Further(&'t Expr, usize),
    /// `x += value`
    Adds(BinOp, &'t Expr),
    /// What a loop counts through: the first and the last number, and the step.
    Counted(&'t Expr, &'t Expr, Option<&'t Expr>),
    /// The first thing that a loop gives, which is never nil inside the loop.
    Looped,
    Unknown,
}

/// What the parts of [`Paths`] stand for in the tree. It stays with whoever has the tree.
#[derive(Default)]
pub struct Code<'t> {
    /// For each of [`Paths::said`].
    pub said: Vec<&'t Expr>,
    /// For each of [`Paths::changes`].
    pub given: Vec<Given<'t>>,
    /// For each of [`Paths::tests`], the new variable of "if local x = f() then".
    pub lets: Vec<Option<LocalId>>,
    /// The values of each "return", and the spot where they are given. Sorted by the spots.
    pub returns: Vec<(u32, &'t [Expr])>,
}

impl Paths {
    pub fn new(ast: &Ast) -> Self {
        Self::with_code(ast).0
    }

    /// The same, with what the parts of it stand for in the tree.
    pub fn with_code(ast: &Ast) -> (Self, Code<'_>) {
        let mut builder = Builder {
            ast,
            all: Self::default(),
            values: vec![None; ast.locals.len()],
            replaced: Vec::new(),
            code: Code::default(),
        };
        let end = ast.main.body.end.end.max(ast.main.span.end);
        builder.function(&ast.main, 0, (0, end), false);
        let (mut all, mut code) = (builder.all, builder.code);
        // Most are in order already. Only a function in a value comes before the end of its statement.
        let mut order: Vec<(Change, Given)> = all.changes.into_iter().zip(code.given).collect();
        order.sort_by_key(|(change, _)| change.end);
        (all.changes, code.given) = order.into_iter().unzip();
        all.lasts = vec![0; ast.locals.len()];
        for change in &all.changes {
            all.lasts[change.variable as usize] = change.end;
        }
        (all, code)
    }

    /// Which function a place is in.
    pub fn function_at(&self, at: u32) -> u32 {
        let mut number = self.functions.partition_point(|route| route.start <= at).saturating_sub(1);
        while number > 0 && self.functions[number].end <= at {
            number = self.functions[number].parent as usize;
        }
        number as u32
    }

    pub fn ways_of(&self, function: u32) -> &[Way] {
        let (first, last) = self.functions[function as usize].ways;
        &self.ways[(first as usize).min(self.ways.len())..(last as usize).min(self.ways.len())]
    }

    /// The ways of a function with their numbers.
    pub fn numbered_ways(&self, function: u32) -> impl Iterator<Item = (usize, &Way)> {
        let first = self.functions[function as usize].ways.0 as usize;
        self.ways_of(function).iter().enumerate().map(move |(at, way)| (first + at, way))
    }

    /// The spot of this function that a place is in.
    pub fn spot_at(&self, at: u32, function: u32) -> u32 {
        let route = &self.functions[function as usize];
        let spots = &self.spots[route.first as usize..route.last as usize];
        route.first + spots.partition_point(|spot| spot.at <= at).saturating_sub(1) as u32
    }

    /// Where a spot of this function ends.
    pub fn end_of(&self, spot: u32, function: u32) -> u32 {
        let route = &self.functions[function as usize];
        if spot + 1 < route.last {
            self.spots[spot as usize + 1].at
        } else {
            route.end
        }
    }

    /// Whether a run of the function around this place can come to it.
    pub fn is_reached(&self, at: u32) -> bool {
        self.functions.is_empty() || self.reached[self.spot_at(at, self.function_at(at)) as usize]
    }

    /// Whether a run of a function can stop with "error" or "assert".
    pub fn can_fail(&self, function: u32) -> bool {
        self.numbered_ways(function).any(|(number, way)| way.to == FAILS && self.open[number])
    }

    /// Whether a run can come to the end of a function without a "return".
    pub fn ends_by_itself(&self, function: u32) -> bool {
        let route = &self.functions[function as usize];
        let mut comes = vec![false; (route.last - route.first) as usize];
        comes[0] = self.reached[route.first as usize];
        // Sorted by goal, so whatever leads forward to a spot is known when its turn comes.
        for (number, way) in self.numbered_ways(function) {
            if way.to < FAILS && self.open[number] && !way.is_past() && comes[(way.from - route.first) as usize] {
                comes[(way.to - route.first) as usize] = true;
            }
        }
        comes[comes.len() - 1]
    }

    /// The other questions that an answer to a test also answers.
    pub fn follows(&self, test: usize, answer: bool) -> impl Iterator<Item = &Said> {
        self.said_after(test, answer).map(|number| &self.said[number])
    }

    /// The same, as numbers in [`Self::said`].
    pub fn said_after(&self, test: usize, answer: bool) -> impl Iterator<Item = usize> + '_ {
        let test = &self.tests[test];
        (test.first as usize..test.last as usize).filter(move |number| self.said[*number].when == answer)
    }

    pub fn sources_of(&self, change: &Change) -> &[u32] {
        &self.sources[change.first as usize..change.last as usize]
    }

    /// The loop that begins at this place.
    pub fn loop_at(&self, start: u32) -> Option<&Loop> {
        self.loops.binary_search_by_key(&start, |one| one.start).ok().map(|at| &self.loops[at])
    }

    /// The loops in a function, but not those in functions inside it.
    pub fn loops_of(&self, function: u32) -> impl Iterator<Item = &Loop> {
        let route = &self.functions[function as usize];
        let since = self.loops.partition_point(|one| one.start < route.start);
        let inside = self.loops[since..].iter().take_while(|one| one.start < route.end);
        inside.filter(move |one| one.function == function)
    }

    /// The ways that lead out of a loop, as numbers in [`Self::ways`]: its condition, "break", "return" and errors.
    pub fn ways_out<'p>(&'p self, one: &Loop) -> impl Iterator<Item = usize> + 'p {
        let inside = one.first..one.last;
        let leaves = move |way: &Way| inside.contains(&way.from) && !inside.contains(&way.to) && !way.is_past();
        self.numbered_ways(one.function).filter(move |(_, way)| leaves(way)).map(|(number, _)| number)
    }

    /// Whether a run that is in the loop can leave it.
    pub fn can_leave(&self, one: &Loop) -> bool {
        self.ways_out(one).any(|way| self.open[way])
    }

    /// Whether a variable can get another value after `from`, before a run comes to `to` further down.
    pub fn is_changed(&self, variable: u32, from: u32, to: u32) -> bool {
        let between = |from: u32, to: u32| {
            let since = self.changes.partition_point(|change| change.end <= from);
            let mut changes = self.changes[since..].iter().take_while(|change| change.end <= to);
            changes.any(|change| change.variable == variable)
        };
        // In a loop that begins in between, what is below was there in the round before.
        let since = self.loops.partition_point(|one| one.start < from);
        let around = self.loops[since..].iter().take_while(|one| one.start < to).find(|one| to < one.end);
        between(from, around.map_or(to, |one| one.end))
    }
}

/// Ways that don't have a goal yet: the spot that they come from, and the test.
type Loose = Vec<(u32, u32)>;

struct Builder<'t> {
    ast: &'t Ast,
    all: Paths,
    /// For each variable, its value if it never gets another one.
    values: Vec<Option<&'t Expr>>,
    /// Globals that the script gives a new meaning.
    replaced: Vec<&'t str>,
    code: Code<'t>,
}

/// The function that is being walked through.
struct Walk<'t> {
    number: u32,
    spots: Vec<Spot>,
    ways: Vec<Way>,
    /// The loops around the current place, with what leaves them and what goes on with the next round.
    loops: Vec<(Loose, Loose)>,
    returns: Vec<(u32, &'t [Expr])>,
}

impl<'t> Walk<'t> {
    fn here(&self) -> u32 {
        self.spots.len() as u32 - 1
    }
    /// Begins a spot that these ways lead to.
    fn open(&mut self, at: u32, ways: Loose) {
        // Around a mistake, the places in the tree are only guesses.
        let at = at.max(self.spots.last().map_or(0, |spot| spot.at));
        self.spots.push(Spot { at });
        let here = self.here();
        self.lead(ways, here);
    }
    fn lead(&mut self, ways: Loose, to: u32) {
        self.ways.extend(ways.into_iter().map(|(from, test)| Way { from, to, test }));
    }
    /// The way from here to whatever comes next.
    fn on(&self) -> (u32, u32) {
        (self.here(), ALWAYS)
    }
    /// Goes away from here, so that nothing leads to what comes after it.
    fn leave(&mut self, to: u32, at: u32) {
        let on = self.on();
        self.lead(vec![on], to);
        self.open(at, Vec::new());
    }
}

/// How far "local a = b", "local b = c" and so on is followed.
const FAR: u32 = 10;

impl<'t> Builder<'t> {
    fn function(&mut self, func: &'t Function, parent: u32, (start, end): (u32, u32), in_place: bool) {
        let number = self.all.functions.len() as u32;
        self.all.functions.push(Route { start, end, id: func.id as u32, parent, in_place, ..Route::default() });
        let loops = self.all.loops.len();
        let mut walk =
            Walk { number, spots: vec![Spot { at: start }], ways: Vec::new(), loops: Vec::new(), returns: Vec::new() };
        self.block(&mut walk, &func.body);
        let on = walk.on();
        walk.lead(vec![on], ENDS);
        walk.ways.sort_by_key(|way| way.to);
        let first = self.all.spots.len() as u32;
        let mut reached = vec![false; walk.spots.len()];
        reached[0] = true;
        for way in &walk.ways {
            // Sorted by goal, so whatever leads forward to a spot is known when its turn comes.
            if way.to < FAILS && !way.is_back() && !way.is_past() && reached[way.from as usize] {
                reached[way.to as usize] = true;
            }
        }
        for way in &mut walk.ways {
            way.from += first;
            way.to = if way.to < FAILS { way.to + first } else { way.to };
        }
        let ways = self.all.ways.len() as u32;
        let route = &mut self.all.functions[number as usize];
        (route.first, route.last) = (first, first + walk.spots.len() as u32);
        route.ways = (ways, ways + walk.ways.len() as u32);
        for one in self.all.loops[loops..].iter_mut().filter(|one| one.function == number) {
            (one.first, one.last) = (one.first + first, one.last + first);
        }
        self.all.open.extend(walk.ways.iter().map(|way| reached[(way.from - first) as usize] && !way.is_past()));
        self.code.returns.extend(walk.returns.iter().map(|(spot, values)| (first + spot, *values)));
        self.all.spots.append(&mut walk.spots);
        self.all.reached.append(&mut reached);
        self.all.ways.append(&mut walk.ways);
    }

    fn block(&mut self, walk: &mut Walk<'t>, block: &'t Block) {
        block.stats.iter().for_each(|stat| self.stat(walk, stat));
    }

    fn stat(&mut self, walk: &mut Walk<'t>, stat: &'t Stat) {
        let Span { start, end } = stat.span;
        match &stat.kind {
            StatKind::If { arms, otherwise } => {
                let mut after = Vec::new();
                for (cond, block) in arms {
                    let (yes, no) = self.test(walk, cond);
                    walk.open(cond.span.end, yes);
                    self.block(walk, block);
                    after.push(walk.on());
                    walk.open(block.end.start.max(cond.span.end), no);
                }
                otherwise.iter().for_each(|block| self.block(walk, block));
                after.push(walk.on());
                walk.open(end, after);
            }
            StatKind::While { cond, body } => {
                let (one, first) = self.enter(walk, stat.span, start);
                let (yes, no) = self.test(walk, cond);
                walk.open(cond.span.end, yes);
                self.block(walk, body);
                let (mut after, mut again) = walk.loops.pop().expect("this loop");
                again.push(walk.on());
                walk.lead(again, first);
                after.extend(no);
                self.close(walk, one, end, after);
            }
            StatKind::Repeat { body, cond } => {
                let (one, first) = self.enter(walk, stat.span, start);
                self.block(walk, body);
                let (mut after, mut again) = walk.loops.pop().expect("this loop");
                again.push(walk.on());
                walk.open(cond.span.start, again);
                let (yes, no) = self.test(walk, cond);
                walk.lead(no, first);
                after.extend(yes);
                self.close(walk, one, end, after);
            }
            StatKind::NumericFor { body, .. } | StatKind::GenericFor { body, .. } => {
                let is_count = matches!(stat.kind, StatKind::NumericFor { .. });
                let mut begins = start;
                stat.parts(&mut |part| {
                    if let Part::Expr(value) = part {
                        self.value(walk, value);
                        begins = value.span.end;
                    }
                });
                // Each round begins with looking whether there is one.
                let (one, first) = self.enter(walk, stat.span, begins);
                let mut values = Vec::new();
                let mut is_first = true;
                stat.parts(&mut |part| match part {
                    Part::Expr(value) => values.push(value),
                    Part::Declares(id) => {
                        let given = match values[..] {
                            [from, to, ..] if is_count => Given::Counted(from, to, values.get(2).copied()),
                            _ if is_first => Given::Looped,
                            _ => Given::Unknown,
                        };
                        is_first = false;
                        self.change(walk, Span { start, end: begins }, id, &values, given, false);
                    }
                    _ => {}
                });
                let round = walk.on();
                walk.open(begins, vec![round]);
                self.block(walk, body);
                let (mut after, mut again) = walk.loops.pop().expect("this loop");
                again.push(walk.on());
                walk.lead(again, first);
                after.push(round);
                self.close(walk, one, end, after);
            }
            StatKind::Return(values) => {
                values.iter().for_each(|value| self.value(walk, value));
                walk.returns.push((walk.here(), values));
                walk.leave(ENDS, end);
            }
            StatKind::Break | StatKind::Continue => {
                let on = walk.on();
                if let Some((after, again)) = walk.loops.last_mut() {
                    if matches!(stat.kind, StatKind::Break) { after } else { again }.push(on);
                    walk.open(end, Vec::new());
                }
            }
            _ => self.plain(walk, stat),
        }
    }

    /// Begins a loop. Gives its number, and the spot that every round begins with.
    fn enter(&mut self, walk: &mut Walk<'t>, span: Span, at: u32) -> (usize, u32) {
        let on = walk.on();
        walk.open(at, vec![on]);
        walk.loops.push(Default::default());
        let first = walk.here();
        self.all.loops.push(Loop { start: span.start, end: span.end, function: walk.number, first, last: first });
        (self.all.loops.len() - 1, first)
    }
    fn close(&mut self, walk: &mut Walk<'t>, one: usize, at: u32, after: Loose) {
        walk.open(at, after);
        let here = walk.here();
        walk.lead(vec![(self.all.loops[one].first, PAST)], here);
        self.all.loops[one].last = here;
    }

    /// A statement that goes on with the next one.
    fn plain(&mut self, walk: &mut Walk<'t>, stat: &'t Stat) {
        // The value for each target. The last one can be a call that gives several.
        let (values_of, count): (&[Expr], usize) = match &stat.kind {
            StatKind::Local { vars, values } => (values, vars.len()),
            StatKind::Assign { targets, values } => (values, targets.len()),
            StatKind::Compound { value, .. } => (std::slice::from_ref(value), 1),
            _ => (&[], 0),
        };
        let mut given = 0;
        let mut changed = Vec::new();
        stat.parts(&mut |part| match part {
            Part::Expr(value) => self.value(walk, value),
            Part::Target(target) => target.target_parts(&mut |part| self.part(walk, part)),
            Part::Block(block) => self.block(walk, block),
            Part::Function(func) => self.function(func, walk.number, (func.span.start, func.span.end), false),
            Part::Declares(id) | Part::Writes(Place::Local(id)) => {
                changed.push((id, given, matches!(part, Part::Declares(_))));
                given += 1;
            }
            Part::Writes(place) => {
                if let Place::Global(name) = place {
                    if matches!(&**name, "error" | "assert") {
                        self.replaced.push(name);
                    }
                }
                given += 1;
            }
            Part::Maybe(_) | Part::Reads(_) | Part::Calls(_) => {}
        });
        debug_assert!(count == 0 || given == count);
        for (id, place, is_new) in changed {
            let value = values_of.get(place).or(values_of.last().filter(|last| last.is_multi()));
            if let (true, Some(value), false) = (is_new, values_of.get(place), self.ast.locals[id].assigned()) {
                self.values[id] = Some(value);
            }
            let function = match &stat.kind {
                StatKind::LocalFunction { func, .. } | StatKind::Function { func, .. } => Some(func.id),
                _ => None,
            };
            let is_fixed = function.is_some() || value.is_none_or(is_fixed);
            let adds = if let StatKind::Compound { op, .. } = &stat.kind { Some(*op) } else { None };
            let values: Vec<&Expr> = value.into_iter().collect();
            let given = match (function, value, adds) {
                (Some(function), ..) => Given::Function(function),
                (_, Some(value), Some(op)) => Given::Adds(op, value),
                (_, Some(value), _) if place < values_of.len() => Given::Value(value),
                (_, Some(value), _) => Given::Further(value, place + 1 - values_of.len()),
                (_, None, _) if values_of.is_empty() => Given::Nothing,
                _ => Given::Missing,
            };
            self.change(walk, stat.span, id, &values, given, is_fixed && adds.is_none());
            if adds.is_some() {
                // What was known about "x" still says something after "x += 1".
                let change = self.all.changes.last_mut().expect("the one from above");
                self.all.sources.push(id as u32);
                change.last += 1;
            }
        }
    }

    fn change(
        &mut self,
        walk: &Walk<'t>,
        span: Span,
        id: LocalId,
        values: &[&'t Expr],
        given: Given<'t>,
        is_fixed: bool,
    ) {
        self.code.given.push(given);
        let first = self.all.sources.len();
        for value in values {
            sources(value, &mut |id| {
                if !self.all.sources[first..].contains(&(id as u32)) {
                    self.all.sources.push(id as u32);
                }
            });
        }
        self.all.changes.push(Change {
            start: span.start,
            end: span.end,
            variable: id as u32,
            function: walk.number,
            is_fixed,
            first: first as u32,
            last: self.all.sources.len() as u32,
        });
    }

    fn part(&mut self, walk: &mut Walk<'t>, part: Part<'t>) {
        match part {
            Part::Expr(value) => self.value(walk, value),
            Part::Function(func) => self.function(func, walk.number, (func.span.start, func.span.end), false),
            _ => {}
        }
    }

    /// Works out a value that decides nothing.
    fn value(&mut self, walk: &mut Walk<'t>, expr: &'t Expr) {
        match &expr.kind {
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                let (yes, no) = self.test(walk, a);
                let (goes_on, mut after) = if *op == BinOp::And { (yes, no) } else { (no, yes) };
                walk.open(b.span.start, goes_on);
                self.value(walk, b);
                after.push(walk.on());
                walk.open(expr.span.end, after);
            }
            ExprKind::IfElse(parts) => {
                let [cond, one, other] = &**parts;
                let (yes, no) = self.test(walk, cond);
                walk.open(cond.span.end, yes);
                self.value(walk, one);
                let after = walk.on();
                walk.open(one.span.end, no);
                self.value(walk, other);
                let after = vec![after, walk.on()];
                walk.open(expr.span.end, after);
            }
            ExprKind::Let(var, value) => {
                self.value(walk, value);
                self.change(walk, value.span, *var, &[value], Given::Value(value), is_fixed(value));
            }
            ExprKind::Call(call) => self.call(walk, call, expr.span.end),
            _ => expr.parts(&mut |part| self.part(walk, part)),
        }
    }

    fn call(&mut self, walk: &mut Walk<'t>, call: &'t Call, end: u32) {
        let name = match (&call.method, &call.func.kind) {
            (None, ExprKind::Global(name)) if !self.replaced.contains(&&**name) => &**name,
            _ => "",
        };
        if let ("assert", [first, rest @ ..]) = (name, &call.args[..]) {
            let (yes, no) = self.test(walk, first);
            walk.lead(no, FAILS);
            walk.open(first.span.end, yes);
            return rest.iter().for_each(|arg| self.value(walk, arg));
        }
        self.value(walk, &call.func);
        for (place, arg) in call.args.iter().enumerate() {
            match &arg.kind {
                ExprKind::Function(func) if place == 0 && matches!(name, "pcall" | "xpcall") => {
                    self.function(func, walk.number, (func.span.start, func.span.end), true);
                }
                _ => self.value(walk, arg),
            }
        }
        if name == "error" {
            walk.leave(FAILS, end);
        }
    }

    /// Asks a question. Gives the ways to go on with a yes and with a no.
    fn test(&mut self, walk: &mut Walk<'t>, cond: &'t Expr) -> (Loose, Loose) {
        match &cond.kind {
            ExprKind::Group(inner) => self.test(walk, inner),
            ExprKind::Unary(UnOp::Not, inner) => {
                let (yes, no) = self.test(walk, inner);
                (no, yes)
            }
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                let (mut yes, mut no) = self.test(walk, a);
                let is_and = *op == BinOp::And;
                walk.open(b.span.start, std::mem::take(if is_and { &mut yes } else { &mut no }));
                let (more_yes, more_no) = self.test(walk, b);
                yes.extend(more_yes);
                no.extend(more_no);
                (yes, no)
            }
            _ => {
                self.value(walk, cond);
                let here = walk.here();
                if let Some(holds) = truth(cond) {
                    let on = vec![(here, ALWAYS)];
                    return if holds { (on, Vec::new()) } else { (Vec::new(), on) };
                }
                let first = self.all.said.len() as u32;
                for answer in [true, false] {
                    self.says(cond, answer, answer, 0);
                }
                let span = if let ExprKind::Let(_, value) = &cond.kind { value.span } else { cond.span };
                let test = self.all.tests.len() as u32 * 2;
                let last = self.all.said.len() as u32;
                self.all.tests.push(Test { start: span.start, end: span.end, first, last });
                self.code.lets.push(if let ExprKind::Let(var, _) = &cond.kind { Some(*var) } else { None });
                (vec![(here, test + 1)], vec![(here, test)])
            }
        }
    }

    /// Notes what follows when the answer to a test is `when`, and so the one to `cond` is `is`.
    fn says(&mut self, cond: &'t Expr, when: bool, is: bool, far: u32) {
        match &cond.kind {
            ExprKind::Group(inner) => self.says(inner, when, is, far),
            ExprKind::Unary(UnOp::Not, inner) => self.says(inner, when, !is, far),
            // A yes to "a and b" is a yes to both, and a no to "a or b" is a no to both.
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                if is == (*op == BinOp::And) {
                    self.says(a, when, is, far);
                    self.says(b, when, is, far);
                }
            }
            ExprKind::Let(_, value) => self.says(value, when, is, far),
            _ => {
                self.code.said.push(cond);
                self.all.said.push(Said { start: cond.span.start, end: cond.span.end, when, is });
                if let (ExprKind::Local(id), true) = (&cond.kind, far < FAR) {
                    if let Some(value) = self.values[*id] {
                        self.says(value, when, is, far + 1);
                    }
                }
            }
        }
    }
}

/// Whether a value counts as true, if the script writes it down.
fn truth(expr: &Expr) -> Option<bool> {
    match &expr.ungrouped().kind {
        ExprKind::Nil | ExprKind::Bool(false) => Some(false),
        ExprKind::Bool(true) | ExprKind::Number(_) | ExprKind::Str(_) | ExprKind::Table(_) | ExprKind::Function(_) => {
            Some(true)
        }
        // while 1 == 1 do
        ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) => match (&a.ungrouped().kind, &b.ungrouped().kind) {
            (ExprKind::Number(a), ExprKind::Number(b)) => Some((a == b) == (*op == BinOp::Eq)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether nobody else can decide what the value is: a number, a text, or something made of them.
fn is_fixed(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Nil | ExprKind::Bool(_) | ExprKind::Number(_) | ExprKind::Str(_) | ExprKind::Function(_) => true,
        ExprKind::Group(inner) | ExprKind::Unary(_, inner) => is_fixed(inner),
        ExprKind::Binary(_, a, b) => is_fixed(a) && is_fixed(b),
        _ => false,
    }
}

/// The variables that a value is made of, but not those that only a function in it uses.
fn sources(expr: &Expr, tell: &mut dyn FnMut(LocalId)) {
    expr.parts(&mut |part| match part {
        Part::Expr(inner) | Part::Maybe(inner) => sources(inner, tell),
        Part::Reads(Place::Local(id)) => tell(id),
        _ => {}
    });
}
