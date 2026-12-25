//! The paths through each function of a script: where a run can go from each place, and where it ends.
//!
//! A [`Spot`] is a piece of code that runs from its beginning to its end. A [`Way`] leads from one spot to another, or
//! out of the function, and may depend on the answer to a question. All of it is made from the tree in one walk
//! ([`Paths::new`]), and is small and without references, so it can go to another thread as a part of the
//! [`crate::picture::Picture`].
//!
//! Luau has no "goto". So the spots are in the order of the text, and only the end of a loop leads back. A walk from the first spot to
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
        (self.test != ALWAYS).then_some(((self.test / 2) as usize, self.test % 2 == 1))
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
    /// The function around it.
    pub parent: u32,
    /// Its spots. The first one is where it begins.
    pub first: u32,
    pub last: u32,
    ways: (u32, u32),
    /// It runs right where it is written, because it is given to "pcall".
    pub in_place: bool,
}

#[derive(Default, Debug)]
pub struct Paths {
    /// From top to bottom. The first one is the script itself.
    pub functions: Vec<Route>,
    pub spots: Vec<Spot>,
    /// Whether a run can come to each spot. The conditions that are looked at for this are only fixed values.
    pub reached: Vec<bool>,
    /// For each function, sorted by where they go.
    pub ways: Vec<Way>,
    pub tests: Vec<Test>,
    pub said: Vec<Said>,
    /// From top to bottom, by their ends.
    pub changes: Vec<Change>,
    pub sources: Vec<u32>,
    /// From top to bottom.
    pub loops: Vec<Loop>,
}

impl Paths {
    pub fn new(ast: &Ast) -> Self {
        let mut builder =
            Builder { ast, all: Self::default(), values: vec![None; ast.locals.len()], replaced: Vec::new() };
        let end = ast.main.body.end.end.max(ast.main.span.end);
        builder.function(&ast.main, 0, (0, end), false);
        let mut all = builder.all;
        all.changes.sort_by_key(|change| change.end);
        all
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

    /// The other questions that an answer to a test also answers.
    pub fn follows(&self, test: usize, answer: bool) -> impl Iterator<Item = &Said> {
        let test = &self.tests[test];
        self.said[test.first as usize..test.last as usize].iter().filter(move |said| said.when == answer)
    }

    pub fn sources_of(&self, change: &Change) -> &[u32] {
        &self.sources[change.first as usize..change.last as usize]
    }

    /// The loop that begins at this place.
    pub fn loop_at(&self, start: u32) -> Option<&Loop> {
        self.loops.binary_search_by_key(&start, |one| one.start).ok().map(|at| &self.loops[at])
    }

    /// Whether a run that is in the loop can leave it: at its condition, or with "break", "return" or an error.
    pub fn can_leave(&self, one: &Loop) -> bool {
        let inside = one.first..one.last;
        self.ways_of(one.function)
            .iter()
            .any(|way| inside.contains(&way.from) && !inside.contains(&way.to) && self.reached[way.from as usize])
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
}

/// The function that is being walked through.
struct Walk {
    number: u32,
    spots: Vec<Spot>,
    ways: Vec<Way>,
    /// The loops around the current place, with what leaves them and what goes on with the next round.
    loops: Vec<(Loose, Loose)>,
}

impl Walk {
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
        self.all.functions.push(Route { start, end, parent, in_place, ..Route::default() });
        let loops = self.all.loops.len();
        let mut walk = Walk { number, spots: vec![Spot { at: start }], ways: Vec::new(), loops: Vec::new() };
        self.block(&mut walk, &func.body);
        let on = walk.on();
        walk.lead(vec![on], ENDS);
        walk.ways.sort_by_key(|way| way.to);
        let first = self.all.spots.len() as u32;
        let mut reached = vec![false; walk.spots.len()];
        reached[0] = true;
        for way in &walk.ways {
            // Sorted by goal, so whatever leads forward to a spot is known when its turn comes.
            if way.to < FAILS && !way.is_back() && reached[way.from as usize] {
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
        self.all.spots.append(&mut walk.spots);
        self.all.reached.append(&mut reached);
        self.all.ways.append(&mut walk.ways);
    }

    fn block(&mut self, walk: &mut Walk, block: &'t Block) {
        block.stats.iter().for_each(|stat| self.stat(walk, stat));
    }

    fn stat(&mut self, walk: &mut Walk, stat: &'t Stat) {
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
                stat.parts(&mut |part| match part {
                    Part::Expr(value) => values.push(value),
                    Part::Declares(id) => self.change(walk, Span { start, end: begins }, id, &values, false),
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
                walk.leave(ENDS, end);
            }
            StatKind::Break | StatKind::Continue => {
                let on = walk.on();
                if let Some((after, again)) = walk.loops.last_mut() {
                    if matches!(stat.kind, StatKind::Break) { after } else { again }.push(on);
                }
                walk.open(end, Vec::new());
            }
            _ => self.plain(walk, stat),
        }
    }

    /// Begins a loop. Gives its number, and the spot that every round begins with.
    fn enter(&mut self, walk: &mut Walk, span: Span, at: u32) -> (usize, u32) {
        let on = walk.on();
        walk.open(at, vec![on]);
        walk.loops.push(Default::default());
        let first = walk.here();
        self.all.loops.push(Loop { start: span.start, end: span.end, function: walk.number, first, last: first });
        (self.all.loops.len() - 1, first)
    }
    fn close(&mut self, walk: &mut Walk, one: usize, at: u32, after: Loose) {
        walk.open(at, after);
        self.all.loops[one].last = walk.here();
    }

    /// A statement that goes on with the next one.
    fn plain(&mut self, walk: &mut Walk, stat: &'t Stat) {
        // The value for each target. The last one can be a call that gives several.
        let (values, count): (&[Expr], usize) = match &stat.kind {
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
            let value = values.get(place).or(values.last().filter(|last| last.is_multi()));
            if let (true, Some(value), false) = (is_new, values.get(place), self.ast.locals[id].assigned()) {
                self.values[id] = Some(value);
            }
            let is_function = matches!(stat.kind, StatKind::LocalFunction { .. } | StatKind::Function { .. });
            let is_fixed = is_function || value.is_none_or(is_fixed);
            let adds = matches!(stat.kind, StatKind::Compound { .. });
            let values: Vec<&Expr> = value.into_iter().collect();
            self.change(walk, stat.span, id, &values, is_fixed && !adds);
            if adds {
                // What was known about "x" still says something after "x += 1".
                let change = self.all.changes.last_mut().expect("the one from above");
                self.all.sources.push(id as u32);
                change.last += 1;
            }
        }
    }

    fn change(&mut self, walk: &Walk, span: Span, id: LocalId, values: &[&'t Expr], is_fixed: bool) {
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

    fn part(&mut self, walk: &mut Walk, part: Part<'t>) {
        match part {
            Part::Expr(value) => self.value(walk, value),
            Part::Function(func) => self.function(func, walk.number, (func.span.start, func.span.end), false),
            _ => {}
        }
    }

    /// Works out a value that decides nothing.
    fn value(&mut self, walk: &mut Walk, expr: &'t Expr) {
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
                self.change(walk, value.span, *var, &[value], is_fixed(value));
            }
            ExprKind::Call(call) => self.call(walk, call, expr.span.end),
            _ => expr.parts(&mut |part| self.part(walk, part)),
        }
    }

    fn call(&mut self, walk: &mut Walk, call: &'t Call, end: u32) {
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
    fn test(&mut self, walk: &mut Walk, cond: &'t Expr) -> (Loose, Loose) {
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
