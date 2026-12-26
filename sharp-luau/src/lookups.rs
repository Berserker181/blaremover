//! The fixed ways to things in the game that scripts write, such as `workspace.Door.Handle`. This program doesn't know
//! what is in the game besides the scripts, so the plugin looks whether each way leads somewhere.
//!
//! What may be missing is left out: what is asked for with `FindFirstChild`, what is inside of `pcall`, and every name
//! that some script gives to a thing.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::ast::{Ast, BinOp, Call, Expr, ExprKind, LocalId, StatKind};
use crate::budget::{self, Budget, Over};
use crate::diag::LineMap;
use crate::game::{on_all_cores, STACK};
use crate::parser;
use crate::ways::{self, Base};

/// Names for names further than this aren't followed.
const DEEP: usize = 8;
/// A beginning such as "Door" of `"Door" .. number` has to be this long to say anything.
const SHORTEST: usize = 2;

/// The places whose contents don't come from the running game.
const PLACES: [&str; 11] = [
    "Workspace",
    "ReplicatedStorage",
    "ReplicatedFirst",
    "ServerStorage",
    "ServerScriptService",
    "StarterGui",
    "StarterPack",
    "StarterPlayer",
    "Lighting",
    "SoundService",
    "Teams",
];

/// A name on a way.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub name: Arc<str>,
    /// It can only be a child, and no property: `WaitForChild("Door")`.
    pub is_child: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub base: Base,
    pub steps: Vec<Step>,
    /// So many of them are behind a variable, and are asked for where it gets its value.
    pub before: usize,
    pub line: u32,
}

/// What one script says.
#[derive(Default, Debug, PartialEq)]
pub struct Found {
    pub paths: Vec<Path>,
    /// Names that may be missing, or that a thing may get here: all texts that aren't on a way themselves.
    named: HashSet<Arc<str>>,
    /// The same, for names that begin like this.
    begins: HashSet<Arc<str>>,
}

/// A way that has to lead somewhere.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub script: usize,
    pub line: u32,
    /// The steps as a text: "game" or "script", and then each name with "." or ":" in front.
    pub way: String,
    pub steps: Vec<Step>,
    pub base: Base,
    pub before: usize,
}

/// What is known about each script, so that only those that changed are read again.
#[derive(Default)]
pub struct Lookups {
    known: HashMap<usize, (Arc<str>, Arc<Found>)>,
}

impl Lookups {
    /// The ways in these scripts. Each script has a number, and its text.
    pub fn ask(&mut self, scripts: &[(usize, Arc<str>)], budget: &Arc<Budget>) -> Vec<Asked> {
        self.read(scripts, budget);
        let all = || self.known.values().map(|(_, found)| found);
        let named: HashSet<&str> = all().flat_map(|found| &found.named).map(|name| &**name).collect();
        let begins: HashSet<&str> = all().flat_map(|found| &found.begins).map(|name| &**name).collect();
        let may_miss = |name: &str| {
            let ends = name.char_indices().map(|(at, _)| at).filter(|at| *at >= SHORTEST);
            named.contains(name)
                || !begins.is_empty() && ends.chain([name.len()]).any(|at| begins.contains(&name[..at]))
        };
        let mut asked: Vec<Asked> = Vec::new();
        for (number, _) in scripts {
            // A script often writes the same way in many lines. The first one is enough.
            let mut seen = HashSet::new();
            for path in &self.known.get(number).map(|(_, found)| found.clone()).unwrap_or_default().paths {
                let sure = path.steps.iter().take_while(|step| !may_miss(&step.name)).count();
                if sure <= path.before {
                    continue;
                }
                let steps = path.steps[..sure].to_vec();
                let way = steps
                    .iter()
                    .fold(if path.base == Base::Game { "game" } else { "script" }.to_owned(), |way, step| {
                        way + if step.is_child { ":" } else { "." } + &step.name
                    });
                if !seen.insert((way.clone(), path.before)) {
                    continue;
                }
                asked.push(Asked {
                    script: *number,
                    line: path.line,
                    way,
                    steps,
                    base: path.base,
                    before: path.before,
                });
            }
        }
        asked
    }

    /// Reads the scripts that are new or have another text, and forgets those that are gone.
    fn read(&mut self, scripts: &[(usize, Arc<str>)], budget: &Arc<Budget>) {
        let mut before = std::mem::take(&mut self.known);
        let mut new = Vec::new();
        for (number, source) in scripts {
            match before.remove(number) {
                Some((text, found)) if text == *source => _ = self.known.insert(*number, (text, found)),
                _ => new.push((*number, source.clone())),
            }
        }
        // Deeply nested code needs a deep stack, on this thread too.
        let work = || on_all_cores(new, |(number, source)| (number, budget::within(budget, || read(&source)), source));
        let all = std::thread::scope(|scope| {
            let thread = std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work);
            thread.ok().and_then(|thread| thread.join().ok())
        });
        for (number, found, source) in all.into_iter().flatten() {
            // One that takes too long asks nothing. If the whole check was stopped, the next one reads it again.
            let source = if matches!(found, Err(Over::Cancelled | Over::Time)) { "".into() } else { source };
            self.known.insert(number, (source, Arc::new(found.unwrap_or_default())));
        }
    }
}

/// Reads the ways in a script. One with a mistake has none.
pub fn read(source: &str) -> Found {
    let parsed = parser::parse(source.as_bytes());
    if !parsed.errors.is_empty() {
        return Found::default();
    }
    let ast = &parsed.ast;
    let mut reader = Reader {
        values: values(ast),
        found: Found::default(),
        quiet: 0,
        on_way: HashSet::new(),
        texts: Vec::new(),
        keys: HashMap::new(),
    };
    let lines = LineMap::new(source.as_bytes());
    ast.main.body.each_expr(&mut |expr| reader.see(expr, &lines));
    reader.finish(ast)
}

/// The value of each variable that only gets one.
fn values(ast: &Ast) -> HashMap<LocalId, &Expr> {
    let mut all = HashMap::new();
    ast.main.body.each_stat(&mut |stat| {
        if let StatKind::Local { vars, values } = &stat.kind {
            let once = |id: &LocalId| ast.locals[*id].writes.is_empty();
            all.extend(vars.iter().copied().zip(values).filter(|(id, _)| once(id)));
        }
    });
    all
}

struct Reader<'t> {
    values: HashMap<LocalId, &'t Expr>,
    found: Found,
    /// Up to here in the text, errors are caught.
    quiet: u32,
    /// Where parts of a way start and end that was seen already.
    on_way: HashSet<(u32, u32)>,
    /// Texts, with where they are and whether they are only the beginning of a name.
    texts: Vec<(u32, bool, Arc<str>)>,
    /// How often each variable is a name on a way.
    keys: HashMap<LocalId, usize>,
}

/// What a link of a way is.
enum Link<'t> {
    Step(&'t Expr, Step),
    /// It can be missing, so only what is taken out of it is a way.
    Maybe(&'t Expr, Arc<str>),
}

impl<'t> Reader<'t> {
    fn see(&mut self, expr: &'t Expr, lines: &LineMap) {
        let place = (expr.span.start, expr.span.end);
        match &expr.kind {
            ExprKind::Str(_) if !self.on_way.contains(&place) => {
                self.texts.extend(ways::written(expr).map(|text| (place.0, false, text)));
            }
            ExprKind::Interp(parts, _) => {
                self.texts.extend(parts.first().and_then(|part| beginning(part)).map(|text| (place.0, true, text)));
            }
            ExprKind::Binary(BinOp::Concat, first, _) => {
                let text = ways::written(first).and_then(|text| beginning(text.as_bytes()));
                self.texts.extend(text.map(|text| (place.0, true, text)));
            }
            ExprKind::Call(call) if catches(call) => {
                self.quiet = self.quiet.max(call.args.iter().map(|arg| arg.span.end).max().unwrap_or(0));
            }
            _ => {}
        }
        let Some(link) = self.link(expr) else { return };
        let key = match &expr.kind {
            ExprKind::Index(_, key) => Some(&**key),
            ExprKind::Call(call) => call.args.first(),
            _ => None,
        };
        if let Some(key) = key {
            self.on_way.insert((key.span.start, key.span.end));
            if let ExprKind::Local(id) = key.kind {
                *self.keys.entry(id).or_default() += 1;
            }
        }
        let object = match &link {
            Link::Step(object, _) => object,
            Link::Maybe(object, name) => {
                if !self.on_way.contains(&place) {
                    self.found.named.insert(name.clone());
                }
                object
            }
        };
        self.on_way.insert((object.span.start, object.span.end));
        if self.on_way.contains(&place) || matches!(link, Link::Maybe(..)) || place.0 < self.quiet {
            return;
        }
        let mut steps = Vec::new();
        let (base, before) = self.follow(expr, &mut steps, 0);
        let is_fixed = match base {
            Base::Game => steps.first().is_some_and(|place| PLACES.contains(&&*place.name)) && steps.len() > 1,
            Base::Script => true,
            Base::Unknown => false,
        };
        if is_fixed && steps.len() > before {
            self.found.paths.push(Path { base, steps, before, line: lines.line(place.0) });
        }
    }

    fn finish(mut self, ast: &Ast) -> Found {
        // "local NAME = 'Door'" gives nothing that name if NAME is only there to look for it.
        let is_only_key = |(id, count): (&LocalId, &usize)| (ast.locals[*id].reads.len() == *count).then_some(*id);
        let keys = self.keys.iter().filter_map(is_only_key);
        let places: Vec<_> = keys.filter_map(|id| self.values.get(&id)).map(|value| value.span).collect();
        for (at, is_beginning, text) in self.texts {
            if !places.iter().any(|place| (place.start..place.end).contains(&at)) {
                (if is_beginning { &mut self.found.begins } else { &mut self.found.named }).insert(text);
            }
        }
        self.found
    }

    /// A text that is written down, or put together from such texts.
    fn text(&self, expr: &'t Expr, depth: usize) -> Option<Arc<str>> {
        let part = |expr| if depth < DEEP { self.text(expr, depth + 1) } else { None };
        match &expr.kind {
            ExprKind::Str(_) => ways::written(expr),
            ExprKind::Group(inner) => part(inner),
            ExprKind::Local(id) => part(self.values.get(id)?),
            ExprKind::Binary(BinOp::Concat, first, second) => Some((part(first)?.to_string() + &part(second)?).into()),
            ExprKind::Interp(texts, values) => {
                let mut whole = String::new();
                for (at, text) in texts.iter().enumerate() {
                    whole += std::str::from_utf8(text).ok()?;
                    if let Some(value) = values.get(at) {
                        whole += &part(value)?;
                    }
                }
                Some(whole.into())
            }
            _ => None,
        }
    }

    fn link(&self, expr: &'t Expr) -> Option<Link<'t>> {
        Some(match &expr.kind {
            ExprKind::Field(object, name, _) => Link::Step(object, Step { name: (&**name).into(), is_child: false }),
            ExprKind::Index(object, key) => Link::Step(object, Step { name: self.text(key, 0)?, is_child: false }),
            ExprKind::Call(call) => {
                let (method, _) = call.method.as_ref()?;
                let name = self.text(call.args.first()?, 0)?;
                match (&**method, call.args.len()) {
                    ("GetService", 1) => Link::Step(&call.func, Step { name, is_child: false }),
                    ("WaitForChild", 1) => Link::Step(&call.func, Step { name, is_child: true }),
                    ("WaitForChild" | "FindFirstChild", _) => Link::Maybe(&call.func, name),
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    /// Adds the names on the way, and says where it begins and how many of them are behind a variable.
    fn follow(&self, expr: &'t Expr, steps: &mut Vec<Step>, depth: usize) -> (Base, usize) {
        match &expr.kind {
            ExprKind::Group(inner) => self.follow(inner, steps, depth),
            ExprKind::Global(name) => match &**name {
                "game" => (Base::Game, 0),
                "script" => (Base::Script, 0),
                "workspace" => {
                    steps.push(Step { name: "Workspace".into(), is_child: false });
                    (Base::Game, 1)
                }
                _ => (Base::Unknown, 0),
            },
            ExprKind::Local(id) => match self.values.get(id) {
                Some(value) if depth < DEEP => {
                    let (base, _) = self.follow(value, steps, depth + 1);
                    (base, steps.len())
                }
                _ => (Base::Unknown, 0),
            },
            _ => {
                let (object, step) = match self.link(expr) {
                    Some(Link::Step(object, step)) => (object, step),
                    Some(Link::Maybe(object, name)) => (object, Step { name, is_child: true }),
                    None => return (Base::Unknown, 0),
                };
                let result = self.follow(object, steps, depth);
                steps.push(step);
                result
            }
        }
    }
}

/// `pcall(function() ... end)`
fn catches(call: &Call) -> bool {
    call.method.is_none() && matches!(&call.func.kind, ExprKind::Global(name) if matches!(&**name, "pcall" | "xpcall"))
}

fn beginning(text: &[u8]) -> Option<Arc<str>> {
    std::str::from_utf8(text).ok().filter(|text| text.len() >= SHORTEST).map(Into::into)
}
