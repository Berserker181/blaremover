//! What a script means, in a form that is small and can go to another thread: the syntax tree can't.
//!
//! It is made from the one tree that we have ([`crate::ast`]), once for each script. It says which variable each name in
//! the text stands for, and what is known about its value. The checks of a game walk through words ([`crate::game`]), and this is what tells them
//! two variables with the same name apart.

use std::cell::RefCell;
use std::sync::Arc;

use crate::ast::{Ast, BinOp, Call, Expr, ExprKind, Function, LocalId, Stat, StatKind};
use crate::budget;
use crate::diag::Span;
use crate::flow::Flow;
use crate::lint::roblox;
use crate::notes::TypeNote;
use crate::paths::Paths;
use crate::proofs::Proofs;
use crate::remotes::Remotes;
use crate::types::{Meant, Thing, Types};
use crate::ways::{self, Need, Ways};

/// Why a call, a module or a value can't be followed any further. There are no other reasons: what isn't followed has
/// one of these, so nobody has to guess what "unknown" means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Why {
    /// Whoever calls the function decides.
    Parameter,
    /// A global that neither Roblox nor this script made.
    Global,
    /// A method of an object, and nothing says what kind of object it is.
    Method,
    /// It can be one of several things.
    Several,
    /// No script of the game has the name.
    NoModule,
    /// Only running the code gives it.
    Running,
    /// Finding out would take too long.
    Budget,
}

impl Why {
    pub const ALL: [Self; 7] =
        [Self::Parameter, Self::Global, Self::Method, Self::Several, Self::NoModule, Self::Running, Self::Budget];

    pub fn words(self) -> &'static str {
        match self {
            Self::Parameter => "parameter",
            Self::Global => "global",
            Self::Method => "method",
            Self::Several => "several candidates",
            Self::NoModule => "module not found",
            Self::Running => "code made while running",
            Self::Budget => "budget used up",
        }
    }
}

/// Where a value comes from, as far as its own script says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Root {
    /// The script writes it down: a function, a table, a number.
    Known,
    /// What another script gives to "require", or a part of it.
    Module,
    /// Luau or Roblox made it: a function such as "print", a text, or an object that is reached from "game".
    BuiltIn,
    Unclear(Why),
}

impl Default for Root {
    fn default() -> Self {
        Self::Unclear(Why::Global)
    }
}

/// A call, with what its function is taken out of: the "a" of "a.b:c()", if that is all there is to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Called {
    /// Where the last name in front of the arguments starts, in bytes, or the last sign if there is no name.
    pub at: u32,
    pub root: Root,
}

/// A place in the text where a local variable is declared, read or written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mention {
    /// Where the name starts, in bytes.
    pub at: u32,
    pub variable: u32,
}

#[derive(Default)]
pub struct Picture {
    /// From top to bottom.
    pub mentions: Vec<Mention>,
    /// For each variable, by its number.
    pub roots: Vec<Root>,
    /// From top to bottom.
    pub calls: Vec<Called>,
    pub paths: Arc<Paths>,
    /// Which texts have to be one of the names that the game knows.
    pub proofs: Arc<Proofs>,
    /// The places in the text that only say something about types, from top to bottom. Nothing if nobody knows them.
    pub types: Option<Arc<[Span]>>,
    /// For each variable, what its type says.
    pub sorts: Vec<Sort>,
    /// The types of other scripts that [`Sort::Elsewhere`] means.
    pub elsewhere: Arc<[Elsewhere]>,
    /// The types that the script exports, by their names. Without the ones that say nothing here.
    pub exports: Vec<(Arc<str>, Sort)>,
    /// The modules that the script requires, as far as it says which ones.
    pub needs: Vec<Need>,
    /// Which remotes it listens to without their names, and which ones it sends something through.
    pub remotes: Arc<Remotes>,
    /// Where each function starts, in bytes, that always gives back nothing or something that it has just made.
    pub makers: Vec<u32>,
}

/// What the type of a variable says, as far as the checks of a game want to know. Nobody checks it while the game runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sort {
    #[default]
    Unknown,
    Number,
    Text,
    /// What a chat hands to its functions: a `TextChatMessage`.
    Message,
    /// True or false, or anything else that Roblox makes, such as a Player or a Vector3. It's neither text nor an amount.
    Other,
    /// What a type of another script says. It is in [`Picture::elsewhere`], at this place.
    Elsewhere(u32),
}

/// A type that another script exports: `Shop.Item`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elsewhere {
    /// The one that holds the module.
    pub variable: u32,
    pub name: Arc<str>,
}

impl Sort {
    /// For a script with a mistake, by the first word of the type.
    pub fn of_word(word: &str) -> Self {
        match word {
            "number" => Self::Number,
            "string" => Self::Text,
            "TextChatMessage" => Self::Message,
            "boolean" | "Instance" | "Player" => Self::Other,
            _ => Self::Unknown,
        }
    }

    /// Those of the variables, and of the types that the script exports.
    fn all(ast: &Ast) -> Sorts {
        let mut all = Sorts::default();
        if ast.types.is_empty() {
            return all;
        }
        let types = Types::new(ast);
        let mut elsewhere: Vec<Elsewhere> = Vec::new();
        let mut sort = |note: &TypeNote| match types.one(&Meant::from(note)) {
            Some(Thing::Number) => Self::Number,
            Some(Thing::Text) => Self::Text,
            Some(Thing::Object("TextChatMessage")) => Self::Message,
            Some(Thing::Bool | Thing::Object(_)) => Self::Other,
            Some(Thing::Elsewhere(module, name)) => {
                let mut same = (0..).zip(&ast.locals).filter(|(_, local)| &*local.name == module);
                // Of two variables with this name, nobody says here which one it is.
                let (Some((variable, _)), None) = (same.next(), same.next()) else { return Self::Unknown };
                let one = Elsewhere { variable, name: name.into() };
                let at = elsewhere.iter().position(|other| *other == one).unwrap_or_else(|| {
                    elsewhere.push(one);
                    elsewhere.len() - 1
                });
                Self::Elsewhere(at as u32)
            }
            _ => Self::Unknown,
        };
        all.variables = ast.locals.iter().map(|local| local.note.as_deref().map_or(Self::Unknown, &mut sort)).collect();
        ast.main.body.each_stat(&mut |stat| {
            let StatKind::Type(alias) = &stat.kind else { return };
            let value = alias.value.as_ref().filter(|_| alias.is_exported && alias.generics.is_empty());
            let sort = value.map_or(Self::Unknown, &mut sort);
            if sort != Self::Unknown {
                all.exports.push((alias.name.as_ref().into(), sort));
            }
        });
        all.elsewhere = elsewhere.into();
        all
    }
}

#[derive(Default)]
struct Sorts {
    variables: Vec<Sort>,
    exports: Vec<(Arc<str>, Sort)>,
    elsewhere: Arc<[Elsewhere]>,
}

impl Picture {
    pub fn new(ast: &Ast, flow: &Flow) -> Self {
        let paths = flow.paths.clone();
        let mut mentions = Vec::with_capacity(ast.locals.iter().map(|local| 1 + local.reads.len()).sum());
        for (id, local) in ast.locals.iter().enumerate() {
            let mut add = |at: u32| mentions.push(Mention { at, variable: number(id) });
            // Nobody wrote the "self" of "function a:b()".
            if (local.span.end - local.span.start) as usize == local.name.len() {
                add(local.span.start);
            }
            local.reads.iter().chain(&local.writes).for_each(|place| add(place.span.start));
        }
        budget::between();
        mentions.sort_unstable();
        mentions.dedup(); // "x += 1" reads and writes.
        budget::between();
        let mut origins =
            Origins { of: vec![Origin::Nothing; ast.locals.len()], calls: Vec::new(), makers: Vec::new() };
        {
            // Both visitors add to the same lists, one after the other.
            let shared = RefCell::new(&mut origins);
            ast.main
                .body
                .walk(&mut |stat| shared.borrow_mut().see_stat(stat), &mut |expr| shared.borrow_mut().see_expr(expr));
        }
        budget::between();
        let Origins { of, calls, makers } = origins;
        let needs = needs(&calls, &of, flow);
        let value = |id: LocalId| if let Origin::Value(value) = of[id] { Some(value) } else { None };
        let remotes = Arc::new(Remotes::new(ast, flow, &value));
        let mut makers: Vec<u32> =
            makers.into_iter().filter(|func| only_makes(func, &of)).map(|func| func.span.start).collect();
        makers.sort_unstable();
        let mut roots = Roots { of: &of, known: vec![None; of.len()], steps: 0 };
        let mut calls: Vec<Called> =
            calls.into_iter().map(|call| Called { at: call.name_at(), root: roots.of_function(call) }).collect();
        calls.sort_unstable_by_key(|call| call.at);
        let all = (0..of.len()).map(|id| roots.of_variable(id)).collect();
        let proofs = Arc::new(Proofs::new(ast, &paths));
        budget::between();
        let types = Some(ast.types.as_slice().into());
        let Sorts { variables: sorts, exports, elsewhere } = Sort::all(ast);
        Self { mentions, roots: all, calls, paths, proofs, types, sorts, elsewhere, exports, needs, remotes, makers }
    }
}

/// The modules that these calls require.
fn needs<'t>(calls: &[&'t Call], of: &[Origin<'t>], flow: &Flow) -> Vec<Need> {
    let value = |id: LocalId| if let Origin::Value(value) = of[id] { Some(value) } else { None };
    let ways = Ways { value: &value, name: &|expr| ways::name(expr, flow) };
    let mut all = Vec::new();
    for call in calls {
        let is_require = matches!(&call.func.kind, ExprKind::Global(name) if &**name == "require");
        let (true, Some(module)) = (is_require && call.method.is_none(), call.args.first()) else { continue };
        let mut steps = Vec::new();
        let base = ways.to(module, &mut steps, 0);
        if !ways::is_nobody(&steps) {
            ways::add_need(&mut all, Need { base, steps, is_certain: true, at: vec![call.func.span.start] });
        }
    }
    all
}

/// Whether a function always gives back nothing or something that it has just made.
fn only_makes(func: &Function, of: &[Origin]) -> bool {
    let mut all = true;
    func.body.each_return(&mut |values| all &= values.iter().all(|value| is_new(value, of, 0)));
    all
}

/// Whether a value is nothing, or an object that nobody else has yet.
fn is_new(value: &Expr, of: &[Origin], depth: u32) -> bool {
    let inner = |value| depth < NEAR && is_new(value, of, depth + 1);
    match &value.kind {
        ExprKind::Nil => true,
        ExprKind::Group(value) | ExprKind::Let(_, value) => inner(value),
        ExprKind::Local(id) => matches!(of[*id], Origin::Value(value) if inner(value)),
        ExprKind::Binary(BinOp::Or, one, other) => inner(one) && inner(other),
        ExprKind::IfElse(parts) => inner(&parts[1]) && inner(&parts[2]),
        ExprKind::Call(call) => match (&call.method, &call.func.kind) {
            (Some((name, _)), _) => &**name == "Clone" && call.args.is_empty(),
            (None, ExprKind::Field(class, name, _)) => {
                &**name == "new" && matches!(&class.kind, ExprKind::Global(class) if &**class == "Instance")
            }
            _ => false,
        },
        _ => false,
    }
}

/// No script has 4,000,000,000 variables, because it can't have that many letters.
fn number(id: LocalId) -> u32 {
    id as u32
}

/// How a variable gets its value.
#[derive(Clone, Copy)]
enum Origin<'t> {
    /// Nobody gave it one so far.
    Nothing,
    Parameter,
    Known,
    /// Something new each time, as in a loop.
    Running,
    Value(&'t Expr),
    /// It is written in more than one place.
    Several,
}

/// Collects how each variable gets its value, the calls and the functions.
struct Origins<'t> {
    of: Vec<Origin<'t>>,
    calls: Vec<&'t Call>,
    /// All functions. Those that make something are sought when all variables are known.
    makers: Vec<&'t Function>,
}

impl<'t> Origins<'t> {
    fn add(&mut self, id: LocalId, origin: Origin<'t>) {
        self.of[id] = if matches!(self.of[id], Origin::Nothing) { origin } else { Origin::Several };
    }

    /// The value at a place of a list. The last call of the list can give more than one.
    fn value(values: &'t [Expr], at: usize) -> Origin<'t> {
        match (values.get(at), values.last()) {
            (Some(value), _) => Origin::Value(value),
            (None, Some(last)) if last.is_multi() => Origin::Value(last),
            _ => Origin::Nothing,
        }
    }

    fn see_function(&mut self, func: &'t Function) {
        self.makers.push(func);
        func.params.iter().for_each(|param| self.add(*param, Origin::Parameter));
    }

    fn see_stat(&mut self, stat: &'t Stat) {
        match &stat.kind {
            StatKind::Local { vars, values } => {
                for (at, var) in vars.iter().enumerate() {
                    self.add(*var, Self::value(values, at));
                }
            }
            StatKind::LocalFunction { var, func } => {
                self.add(*var, Origin::Known);
                self.see_function(func);
            }
            StatKind::Function { target, func } => {
                if let ExprKind::Local(id) = target.kind {
                    self.add(id, Origin::Known);
                }
                self.see_function(func);
            }
            StatKind::Assign { targets, values } => {
                for (at, target) in targets.iter().enumerate() {
                    if let ExprKind::Local(id) = target.kind {
                        self.add(id, Self::value(values, at));
                    }
                }
            }
            StatKind::Compound { target: Expr { kind: ExprKind::Local(id), .. }, .. } => self.add(*id, Origin::Running),
            StatKind::NumericFor { var, .. } => self.add(*var, Origin::Running),
            StatKind::GenericFor { vars, .. } => vars.iter().for_each(|var| self.add(*var, Origin::Running)),
            _ => {}
        }
    }

    fn see_expr(&mut self, expr: &'t Expr) {
        match &expr.kind {
            ExprKind::Call(call) => self.calls.push(call),
            ExprKind::Function(func) => self.see_function(func),
            ExprKind::Let(var, value) => self.add(*var, Origin::Value(value)),
            _ => {}
        }
    }
}

/// Names for names further than this aren't followed to something new.
const NEAR: u32 = 8;

/// How many steps are worth it to find out where one value comes from.
const FAR: u32 = 100;

/// Works out where values come from. Every answer for a variable is kept.
struct Roots<'t> {
    of: &'t [Origin<'t>],
    known: Vec<Option<Root>>,
    /// The steps from the value that somebody asked for.
    steps: u32,
}

impl<'t> Roots<'t> {
    fn of_variable(&mut self, id: LocalId) -> Root {
        if let Some(root) = self.known[id] {
            return root;
        }
        // Until there is an answer: "a = a.next" goes round in a circle.
        self.known[id] = Some(Root::Unclear(Why::Running));
        let root = match self.of[id] {
            Origin::Nothing | Origin::Known => Root::Known,
            Origin::Parameter => Root::Unclear(Why::Parameter),
            Origin::Running => Root::Unclear(Why::Running),
            Origin::Several => Root::Unclear(Why::Several),
            Origin::Value(value) => self.of_value(value),
        };
        // From another place it may be near enough.
        self.known[id] = (root != Root::Unclear(Why::Budget)).then_some(root);
        root
    }

    fn step<R>(&mut self, work: impl FnOnce(&mut Self) -> R) -> Option<R> {
        if self.steps == FAR {
            return None;
        }
        self.steps += 1;
        let result = work(self);
        self.steps -= 1;
        Some(result)
    }

    fn of_value(&mut self, value: &'t Expr) -> Root {
        self.step(|roots| roots.of_near_value(value)).unwrap_or(Root::Unclear(Why::Budget))
    }

    fn of_near_value(&mut self, value: &'t Expr) -> Root {
        match &value.kind {
            ExprKind::Nil | ExprKind::Bool(_) | ExprKind::Number(_) | ExprKind::Function(_) | ExprKind::Table(_) => {
                Root::Known
            }
            ExprKind::Str(_) | ExprKind::Interp(..) => Root::BuiltIn,
            // The script itself gets "..." from nobody that we know, and a function from its caller.
            ExprKind::Vararg => Root::Unclear(Why::Parameter),
            ExprKind::Local(id) => self.of_variable(*id),
            ExprKind::Global(name) => of_global(name),
            ExprKind::Field(object, ..) | ExprKind::Index(object, _) => inside(self.of_value(object)),
            ExprKind::Call(call) => self.of_result(call),
            ExprKind::Group(inner) => self.of_value(inner),
            ExprKind::Let(_, value) => self.of_value(value),
            ExprKind::IfElse(_) | ExprKind::Binary(BinOp::And | BinOp::Or, ..) => Root::Unclear(Why::Several),
            ExprKind::Unary(..) | ExprKind::Binary(..) | ExprKind::Error => Root::Unclear(Why::Running),
        }
    }

    /// What a call hands back.
    fn of_result(&mut self, call: &'t Call) -> Root {
        if let (None, ExprKind::Global(name)) = (&call.method, &call.func.kind) {
            return if &**name == "require" { Root::Module } else { Root::Unclear(Why::Running) };
        }
        if let (None, ExprKind::Field(object, ..)) = (&call.method, &call.func.kind) {
            if matches!(&object.kind, ExprKind::Global(library) if LUAU.contains(&&**library)) {
                return Root::Unclear(Why::Running);
            }
        }
        match self.of_function(call) {
            Root::BuiltIn => Root::BuiltIn,
            Root::Known | Root::Module => Root::Unclear(Why::Running),
            unclear @ Root::Unclear(_) => unclear,
        }
    }

    /// The function that a call calls. "a.b()" and "a:b()" are followed from "a", because the function is one of its own.
    fn of_function(&mut self, call: &'t Call) -> Root {
        match (&call.method, &call.func.kind) {
            (Some(_), _) => self.of_value(&call.func),
            (None, ExprKind::Field(object, ..)) => self.of_value(object),
            _ => self.of_value(&call.func),
        }
    }
}

/// The libraries whose functions give plain Luau values, not something that Roblox made.
const LUAU: [&str; 7] = ["table", "math", "coroutine", "debug", "bit32", "buffer", "utf8"];

fn of_global(name: &str) -> Root {
    if roblox::api().globals.contains_key(name) {
        Root::BuiltIn
    } else {
        Root::default()
    }
}

/// A part of a value. Which one a table has at that moment is not followed.
fn inside(root: Root) -> Root {
    match root {
        Root::Known => Root::Unclear(Why::Running),
        other => other,
    }
}
