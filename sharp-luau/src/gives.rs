//! What a module gives to the scripts that require it, as far as that is certain without running the module, and what
//! each script does with the modules that it requires.
//!
//! [`offer`] looks at one script. [`crate::game`] puts the offers of all scripts together: a value in a module only
//! counts as known if no script anywhere can change it. What is left goes back into the check of the scripts that use
//! it, as [`Imports`].
//!
//! Nothing here can point into a tree, because offers go from one thread to another.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use crate::ast::*;
use crate::diag::LineMap;
use crate::effects::{self, Doing};
use crate::flow::Flow;
use crate::parser::Parsed;
use crate::possible::{Kinds, Value, What, ANY, FALSE, FUNCTION, NIL, NILS, TABLE, TRUE};
use crate::room::{is_known, Functions};

/// A table with more fields than this isn't looked at.
const MANY: usize = 250;
/// Longer texts aren't given to other scripts.
const LONG_TEXT: usize = 1000;
/// Functions that are longer than this aren't small any more, in bytes.
const LONG_FUNCTION: usize = 4000;
/// Tables in tables further than this.
const DEEP: usize = 8;

/// The name of a field.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Name {
    Text(Arc<str>),
    /// As its bits.
    Number(u64),
}

impl Name {
    fn of(expr: &Expr) -> Option<Self> {
        match &expr.ungrouped().kind {
            ExprKind::Str(text) => std::str::from_utf8(text).ok().map(|text| Self::Text(text.into())),
            ExprKind::Number(number) => Self::number(*number),
            _ => None,
        }
    }
    /// Two names that are the same have the same one. If two others have it too, a field counts as changed for nothing.
    pub fn print(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
    fn number(number: f64) -> Option<Self> {
        // Zero and minus zero are the same field.
        (!number.is_nan()).then(|| Self::Number((number + 0.0).to_bits()))
    }
}

/// Names on the way to something. One that isn't known can be any.
pub type Path = Vec<Option<Name>>;

/// Something that a module gives.
#[derive(Clone, Debug, PartialEq)]
pub enum Gift {
    /// Only the kinds are known, if at all.
    Some(Kinds),
    Number(f64),
    Text(Arc<[u8]>),
    Table(Arc<Gifts>),
    /// A function that the interpreter can run.
    Function(Arc<Snippet>),
    /// What another module gives: its number in [`Offer::needs`].
    Module(usize),
}

impl Gift {
    pub const ANYTHING: Self = Self::Some(ANY);

    /// Tells the functions of a module what is in its table. This is what the module gives in the end.
    pub fn with_own(self) -> Self {
        match &self {
            Self::Table(all) if all.has_readers => self.with(all),
            _ => self,
        }
    }

    fn with(&self, all: &Gifts) -> Self {
        match self {
            Self::Table(gifts) if gifts.has_readers => {
                let field = |(name, field): &(Name, Field)| {
                    (name.clone(), Field { gift: field.gift.with(all), place: field.place })
                };
                Self::Table(Gifts::new(gifts.fields.iter().map(field).collect(), gifts.is_open, gifts.place).into())
            }
            Self::Function(snippet) if snippet.own.is_some() => {
                snippet.with(all).map_or(Self::Some(FUNCTION), |snippet| Self::Function(snippet.into()))
            }
            _ => self.clone(),
        }
    }

    /// Whether it says more than "anything".
    pub fn is_known(&self) -> bool {
        !matches!(self, Self::Some(ANY) | Self::Module(_))
    }

    pub fn write(&self, to: &mut impl Hasher) {
        match self {
            Self::Some(kinds) => (0, kinds).hash(to),
            Self::Number(number) => (1, number.to_bits()).hash(to),
            Self::Text(text) => (2, text).hash(to),
            Self::Table(gifts) => (3, gifts.print).hash(to),
            Self::Function(snippet) => (4, snippet.print).hash(to),
            Self::Module(need) => (5, need).hash(to),
        }
    }
}

/// What is in a table.
#[derive(Debug, PartialEq)]
pub struct Gifts {
    /// Sorted by their names.
    pub fields: Vec<(Name, Field)>,
    /// There can be other fields.
    pub is_open: bool,
    pub place: Place,
    /// Another module is somewhere in there.
    pub has_modules: bool,
    /// So is a function that reads the table of its module.
    pub has_readers: bool,
    /// Two that are the same have the same one.
    pub print: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub gift: Gift,
    pub place: Place,
}

/// A line of a script in the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// The number that the script keeps for as long as it exists.
    pub script: usize,
    pub line: u32,
    /// Changes with what is written there, because the line is shown.
    pub text: u64,
}

impl Gifts {
    pub fn new(mut fields: Vec<(Name, Field)>, is_open: bool, place: Place) -> Self {
        fields.sort_by(|(a, _), (b, _)| a.cmp(b));
        let mut hasher = DefaultHasher::new();
        (is_open, place, fields.len()).hash(&mut hasher);
        for (name, field) in &fields {
            (name, field.place).hash(&mut hasher);
            field.gift.write(&mut hasher);
        }
        let is_module = |gift: &Gift| match gift {
            Gift::Module(_) => true,
            Gift::Table(gifts) => gifts.has_modules,
            _ => false,
        };
        let has_modules = fields.iter().any(|(_, field)| is_module(&field.gift));
        let has_readers = fields.iter().any(|(_, field)| match &field.gift {
            Gift::Function(snippet) => snippet.own.is_some(),
            Gift::Table(gifts) => gifts.has_readers,
            _ => false,
        });
        Self { fields, is_open, place, has_modules, has_readers, print: hasher.finish() }
    }
    pub fn get(&self, name: &Name) -> Option<&Field> {
        self.fields.binary_search_by(|(other, _)| other.cmp(name)).ok().map(|at| &self.fields[at].1)
    }
}

/// A small function of a module with all that it needs, cut out of the module. A room reads and looks at it anew.
#[derive(Debug, PartialEq)]
pub struct Snippet {
    /// Declares the constants, then the other functions that it calls, and returns the function.
    pub source: Box<str>,
    /// What the constants are.
    pub known: Vec<(Box<str>, Gift)>,
    /// The table that the module gives, if the function reads something in it, and the names of that. Others can change
    /// it, so what is in it is only known after a look at all scripts: see [`Gift::with_own`].
    pub own: Option<(Box<str>, Vec<Name>)>,
    pub script: usize,
    /// Where each part of the source begins, and in which line of the module that is.
    pub lines: Vec<(u32, u32)>,
    pub print: u64,
}

impl Snippet {
    fn with(&self, all: &Gifts) -> Option<Self> {
        let (table, names) = self.own.as_ref()?;
        // One that isn't there could be put there by somebody.
        let field = |name: &Name| Some((name.clone(), all.get(name).filter(|field| is_constant(&field.gift))?.clone()));
        let fields = Gifts::new(names.iter().map(field).collect::<Option<_>>()?, false, all.place);
        let mut hasher = DefaultHasher::new();
        (self.print, fields.print).hash(&mut hasher);
        let mut known = self.known.clone();
        known.push((table.clone(), Gift::Table(fields.into())));
        let (source, lines) = (self.source.clone(), self.lines.clone());
        Some(Self { source, known, own: None, script: self.script, lines, print: hasher.finish() })
    }

    /// The line of the module that this place of the source comes from.
    pub fn line(&self, at: u32) -> Option<u32> {
        let (start, line) = self.lines.iter().rev().find(|(start, _)| *start <= at)?;
        let between = self.source.as_bytes().get(*start as usize..at as usize)?;
        Some(line + between.iter().filter(|byte| **byte == b'\n').count() as u32)
    }
}

/// Where the way to a module begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Base {
    Game,
    /// The script that requires it.
    Script,
    /// Somewhere. Then only the last names are known.
    Unknown,
}

/// A module that a script requires.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Need {
    pub base: Base,
    /// The names on the way, or "Parent". Empty if nobody knows which module it is.
    pub steps: Vec<Arc<str>>,
    /// It is Luau's own "require", and not a function of the script with that name.
    pub is_certain: bool,
    /// The places of the calls that require it.
    pub at: Vec<u32>,
}

/// What a script does with something of a module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    /// The field gets another value.
    Writes,
    /// The table goes to somebody who can change it.
    Leaks,
    /// Not the table, but the tables in it.
    Spreads,
}

/// What one script says about modules, its own and those that it requires.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offer {
    /// What it gives, if it is a module and there is something to say.
    pub gift: Option<Gift>,
    pub needs: Vec<Need>,
    /// What it does with them.
    pub touches: Vec<(usize, Path, Act)>,
    /// What it reads of them.
    pub reads: Vec<(usize, Path)>,
    /// The names of all fields that it writes, of whatever table, as [`Name::print`] and sorted.
    pub writes: Box<[u64]>,
    /// It has a module without knowing which, and changes it or gives it to somebody.
    pub is_loader: bool,
    /// It writes fields with any names into a module, and nobody knows into which.
    pub is_wild: bool,
}

/// What is known about the modules that a script requires, by the places of the calls.
pub type Imports = HashMap<u32, Arc<Field>>;

/// What a variable of the script always has, if that is a module, or something in one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Root {
    Need(usize),
    /// The table that this script gives to others.
    Own,
}

/// A value as it is written in the module.
#[derive(Debug)]
enum Node<'t> {
    Value(&'t Expr),
    Function(&'t Function),
    Table(Vec<(Name, u32, Node<'t>)>, bool, u32),
    Module(usize),
    /// It can be anything.
    Open,
}

/// How a value is used.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Reads,
    Spreads,
    Leaks,
}

/// What the main function of a module gives back at its end, if that is the only way out.
fn returned(ast: &Ast) -> Option<&Expr> {
    let StatKind::Return(values) = &ast.main.body.stats.last()?.kind else { return None };
    let [value] = &values[..] else { return None };
    let mut count = 0;
    count_returns(&ast.main.body, &mut count);
    (count == 1).then(|| unfrozen(value))
}

/// The same table without what only stops others from changing it.
fn unfrozen(expr: &Expr) -> &Expr {
    match &expr.kind {
        ExprKind::Group(inner) => unfrozen(inner),
        ExprKind::Call(call) if call.method.is_none() && call.args.len() == 1 => match &call.func.kind {
            ExprKind::Field(library, name, _)
                if &**name == "freeze"
                    && matches!(&library.kind, ExprKind::Global(library) if &**library == "table") =>
            {
                unfrozen(&call.args[0])
            }
            _ => expr,
        },
        _ => expr,
    }
}

fn count_returns(block: &Block, count: &mut usize) {
    for stat in &block.stats {
        *count += usize::from(matches!(stat.kind, StatKind::Return(_)));
        stat.parts(&mut |part| {
            if let Part::Block(inner) = part {
                count_returns(inner, count);
            }
        });
    }
}

/// The values that a module gives, and the names of modules, that have to be worked out where they are written.
pub fn leaves(ast: &Ast) -> Vec<&Expr> {
    if !is_worth_it(ast) {
        return Vec::new();
    }
    let mut look = Look::new(ast, None);
    look.all();
    let mut all = look.names.take();
    if let Some(node) = look.own_node() {
        node.each_value(&mut |expr| all.push(expr));
    }
    all
}

/// Whether there is anything to say about the modules of a script at all.
fn is_worth_it(ast: &Ast) -> bool {
    let mut requires = false;
    ast.main.body.each_expr(&mut |expr| requires |= is_name(expr, ast, "require"));
    requires || returned(ast).is_some()
}

fn is_name(expr: &Expr, ast: &Ast, wanted: &str) -> bool {
    match &expr.kind {
        ExprKind::Global(name) => &**name == wanted,
        ExprKind::Local(id) => &*ast.locals[*id].name == wanted,
        _ => false,
    }
}

/// What this script says about modules. `script` is its number.
pub fn offer(source: &[u8], parsed: &Parsed, script: usize) -> Offer {
    let ast = &parsed.ast;
    if !parsed.errors.is_empty() || !is_worth_it(ast) {
        return Offer { writes: prints(&written(ast)), ..Offer::default() };
    }
    let mut look = Look::new(ast, Some(parsed.flow()));
    look.all();
    let gift = look.own_node().map(|node| {
        let table = match returned(ast).map(|expr| &expr.kind) {
            Some(ExprKind::Local(id)) => Some(*id),
            _ => None,
        };
        let lines = LineMap::new(source);
        let make = Make { source, ast, flow: parsed.flow(), lines, script, table, functions: None };
        make.all(&node)
    });
    Offer {
        gift: gift.filter(|gift| *gift != Gift::ANYTHING),
        needs: look.needs,
        touches: look.touches,
        reads: look.reads,
        writes: prints(&look.writes),
        is_loader: look.is_loader,
        is_wild: look.is_wild,
    }
}

fn prints(names: &HashSet<Name>) -> Box<[u64]> {
    let mut all: Vec<u64> = names.iter().map(Name::print).collect();
    all.sort_unstable();
    all.into()
}

/// The names of all fields that get a value.
fn written(ast: &Ast) -> HashSet<Name> {
    let mut names = HashSet::new();
    if ast.main.body.stats.is_empty() {
        return names;
    }
    ast.main.body.each_stat(&mut |stat| {
        let mut target = |target: &Expr| names.extend(last_name(target));
        match &stat.kind {
            StatKind::Function { target: one, .. } | StatKind::Compound { target: one, .. } => target(one),
            StatKind::Assign { targets, .. } => targets.iter().for_each(target),
            _ => {}
        }
    });
    names
}

fn last_name(target: &Expr) -> Option<Name> {
    match &target.kind {
        ExprKind::Field(_, name, _) => Some(Name::Text((&**name).into())),
        ExprKind::Index(_, key) => Name::of(key),
        _ => None,
    }
}

struct Look<'t> {
    ast: &'t Ast,
    /// Knows the names that are worked out, as in `Modules["Shop" .. "Data"]`.
    flow: Option<&'t Flow>,
    /// These names, if there is no flow yet.
    names: RefCell<Vec<&'t Expr>>,
    /// What each variable always has.
    has: Vec<Option<(Root, Path)>>,
    /// The value that a variable gets when it is declared, if it is the only one.
    values: Vec<Option<&'t Expr>>,
    /// The variable or the table that the module returns.
    own: Option<&'t Expr>,
    node: Option<Node<'t>>,
    /// What this script itself reads of it.
    own_reads: Vec<Path>,
    /// The modules that were in there at some time.
    inner: Vec<usize>,
    /// What can happen to that at any time. It counts after everything that happens while the module loads.
    later: Vec<(Path, Act, u32)>,
    needs: Vec<Need>,
    touches: Vec<(usize, Path, Act)>,
    reads: Vec<(usize, Path)>,
    writes: HashSet<Name>,
    is_loader: bool,
    is_wild: bool,
}

impl<'t> Look<'t> {
    fn new(ast: &'t Ast, flow: Option<&'t Flow>) -> Self {
        let count = ast.locals.len();
        Self {
            ast,
            flow,
            names: RefCell::default(),
            has: vec![None; count],
            values: vec![None; count],
            own: returned(ast),
            node: None,
            own_reads: Vec::new(),
            inner: Vec::new(),
            later: Vec::new(),
            needs: Vec::new(),
            touches: Vec::new(),
            reads: Vec::new(),
            writes: HashSet::new(),
            is_loader: false,
            is_wild: false,
        }
    }

    fn all(&mut self) {
        self.block(&self.ast.main.body, true);
    }

    fn own_node(&mut self) -> Option<Node<'t>> {
        let node = self.last_node();
        let mut left = HashSet::new();
        if let Some(node) = &node {
            node.each_module(&mut |need| _ = left.insert(need));
        }
        // Others can still get these from here, but nobody will see that any more.
        for need in std::mem::take(&mut self.inner) {
            if !left.contains(&need) {
                self.touch(need, Path::new(), Act::Leaks);
                self.read(&(Root::Need(need), vec![None]));
            }
        }
        // "M.Config.Speed" is something of the module Config.
        let mut reads = Vec::new();
        for path in std::mem::take(&mut self.own_reads) {
            if let Some(node) = &node {
                node.through(&path, None, &mut |need, path, _| reads.push((Root::Need(need), path)));
            }
        }
        reads.iter().for_each(|read| self.read(read));
        node
    }

    fn last_node(&mut self) -> Option<Node<'t>> {
        let mut node = self.node.take()?;
        for (path, act, at) in &std::mem::take(&mut self.later) {
            self.touch_inner(&node, path, *act);
            match act {
                Act::Writes => node.put(path, *at, Node::Open),
                _ => node.touch(path, *act),
            }
        }
        Some(node).filter(|node| !matches!(node, Node::Open))
    }

    fn block(&mut self, block: &'t Block, is_top: bool) {
        block.stats.iter().for_each(|stat| self.stat(stat, is_top));
    }

    /// Whether this variable is the table that the module returns.
    fn is_own(&self, id: LocalId) -> bool {
        matches!(self.own, Some(Expr { kind: ExprKind::Local(own), .. }) if *own == id)
    }

    fn stat(&mut self, stat: &'t Stat, is_top: bool) {
        match &stat.kind {
            StatKind::Local { vars, values } => {
                for (at, value) in values.iter().enumerate() {
                    match vars.get(at) {
                        Some(id) => self.declare(*id, value),
                        None => self.value(value, How::Reads),
                    }
                }
            }
            StatKind::LocalFunction { var, func } => {
                if self.is_own(*var) && !self.ast.locals[*var].assigned() {
                    self.node = Some(Node::Function(func));
                }
                self.block(&func.body, false);
            }
            StatKind::Function { target, func } => {
                // "function M:add()" can be called with M itself, so what it does with "self" it does with M.
                let this = func.params.first().filter(|this| &*self.ast.locals[**this].name == "self");
                if let (ExprKind::Field(object, ..), Some(this)) = (&target.kind, this) {
                    if !self.ast.locals[*this].assigned() {
                        self.has[*this] = self.chain(object);
                    }
                }
                self.write(target, Some(Node::Function(func)), is_top);
                self.block(&func.body, false);
            }
            StatKind::Assign { targets, values } => {
                let is_single = targets.len() == 1 && values.len() == 1;
                for (at, target) in targets.iter().enumerate() {
                    let is_own = matches!(self.chain(target), Some((Root::Own, _)));
                    let node = values.first().filter(|_| is_single && is_own).map(|value| self.node(value, 0));
                    if node.is_none() {
                        if let Some(value) = values.get(at) {
                            self.value(value, How::Leaks);
                        }
                    }
                    self.write(target, node, is_top);
                }
                values.iter().skip(targets.len()).for_each(|value| self.value(value, How::Reads));
            }
            StatKind::Compound { target, value, .. } => {
                self.value(value, How::Reads);
                self.write(target, None, is_top);
            }
            StatKind::GenericFor { values, body, .. } => {
                values.iter().for_each(|value| self.value(value, How::Spreads));
                self.block(body, false);
            }
            StatKind::Do(body) => self.block(body, is_top),
            StatKind::Return(values) => {
                for value in values {
                    match self.own {
                        Some(own) if std::ptr::eq(own, unfrozen(value)) => self.give(own),
                        _ => self.value(value, How::Leaks),
                    }
                }
            }
            _ => stat.parts(&mut |part| match part {
                Part::Expr(expr) | Part::Maybe(expr) => self.value(expr, How::Reads),
                Part::Block(block) => self.block(block, false),
                _ => {}
            }),
        }
    }

    /// The module gives this, and nobody inside of it can change it later.
    fn give(&mut self, value: &'t Expr) {
        if !matches!(value.kind, ExprKind::Local(id) if self.has[id].is_some() || self.node.is_some()) {
            self.node = Some(self.node(value, 0));
        }
    }

    fn declare(&mut self, id: LocalId, value: &'t Expr) {
        if self.ast.locals[id].assigned() {
            return self.value(value, How::Leaks);
        }
        self.values[id] = Some(value);
        if self.is_own(id) {
            let node = self.node(value, 0);
            if matches!(node, Node::Table(..)) {
                self.has[id] = Some((Root::Own, Path::new()));
            }
            self.node = Some(node);
            return;
        }
        match self.chain(value) {
            Some(chain) => {
                self.keys(value);
                self.read(&chain);
                self.has[id] = Some(chain);
            }
            None => self.value(value, How::Leaks),
        }
    }

    /// A value that the module gives. What others have too, such as a variable, can still be a number or a text.
    fn node(&mut self, value: &'t Expr, depth: usize) -> Node<'t> {
        match &value.ungrouped().kind {
            ExprKind::Table(items) if items.len() <= MANY && depth < DEEP => {
                let (mut fields, mut is_whole, mut count) = (Vec::<(Name, u32, Node)>::new(), true, 0.0);
                for (at, item) in items.iter().enumerate() {
                    let (name, value) = match item {
                        TableItem::Positional(value) => {
                            count += 1.0;
                            is_whole &= at + 1 < items.len() || !value.is_multi();
                            (Name::number(count), value)
                        }
                        TableItem::Named(name, _, value) => (Some(Name::Text((&**name).into())), value),
                        TableItem::Keyed(key, value) => {
                            self.value(key, How::Leaks);
                            (Name::of(key), value)
                        }
                    };
                    let node = self.node(value, depth + 1);
                    match name {
                        Some(name) => {
                            fields.retain(|(other, ..)| *other != name);
                            fields.push((name, value.span.start, node));
                        }
                        None => is_whole = false,
                    }
                }
                if !is_whole {
                    // The field without a known name may be any of them.
                    fields.clear();
                }
                Node::Table(fields, is_whole, value.span.start)
            }
            ExprKind::Function(func) => {
                self.block(&func.body, false);
                Node::Function(func)
            }
            _ => match self.chain(value) {
                Some((Root::Need(need), path)) if path.is_empty() => {
                    self.read(&(Root::Need(need), path));
                    self.inner.push(need);
                    Node::Module(need)
                }
                // "M.__index = M" is in many modules.
                Some((Root::Own, path)) if path.is_empty() => Node::Open,
                _ => {
                    self.value(value, How::Leaks);
                    Node::Value(value)
                }
            },
        }
    }

    /// A field gets a value.
    fn write(&mut self, target: &'t Expr, node: Option<Node<'t>>, is_top: bool) {
        self.writes.extend(last_name(target));
        self.keys(target);
        match self.chain(target) {
            Some((Root::Need(need), path)) => self.touch(need, path, Act::Writes),
            Some((Root::Own, path)) => {
                let at = target.span.start;
                match (node, self.node.take()) {
                    (Some(node), Some(mut own)) if is_top => {
                        self.touch_inner(&own, &path, Act::Writes);
                        own.put(&path, at, node);
                        self.node = Some(own);
                    }
                    (_, own) => {
                        self.node = own;
                        self.later.push((path, Act::Writes, at));
                    }
                }
            }
            None => {
                if let ExprKind::Field(object, ..) | ExprKind::Index(object, _) = &target.kind {
                    self.value(object, How::Reads);
                }
            }
        }
    }

    fn touch(&mut self, need: usize, path: Path, act: Act) {
        if self.needs[need].steps.is_empty() {
            self.is_loader = true;
            self.is_wild |= act == Act::Writes && path.contains(&None);
        } else if !self.touches.contains(&(need, path.clone(), act)) {
            self.touches.push((need, path, act));
        }
    }

    /// The same for the modules that are in what this module gives.
    fn touch_inner(&mut self, node: &Node, path: &[Option<Name>], act: Act) {
        let mut all = Vec::new();
        node.through(path, Some(act), &mut |need, path, act| all.extend(act.map(|act| (need, path, act))));
        all.into_iter().for_each(|(need, path, act)| self.touch(need, path, act));
    }

    fn read(&mut self, (root, path): &(Root, Path)) {
        if *root == Root::Own && !self.own_reads.contains(path) {
            self.own_reads.push(path.clone());
        }
        if let Root::Need(need) = root {
            let read = (*need, path.clone());
            if !self.needs[*need].steps.is_empty() && !self.reads.contains(&read) {
                self.reads.push(read);
            }
        }
    }

    /// What is in the brackets on the way to a field.
    fn keys(&mut self, expr: &'t Expr) {
        match &expr.kind {
            ExprKind::Field(object, ..) | ExprKind::Group(object) => self.keys(object),
            ExprKind::Index(object, key) => {
                self.keys(object);
                self.value(key, How::Leaks);
            }
            _ => {}
        }
    }

    /// If this is something of a module, what it is.
    fn chain(&mut self, expr: &'t Expr) -> Option<(Root, Path)> {
        let (object, name) = match &expr.kind {
            ExprKind::Local(id) => return self.has[*id].clone(),
            ExprKind::Group(inner) => return self.chain(inner),
            ExprKind::Call(call) if call.method.is_none() && is_name(&call.func, self.ast, "require") => {
                let module = call.args.first()?;
                return Some((Root::Need(self.need(module, &call.func)), Path::new()));
            }
            ExprKind::Field(object, name, _) => (object, Some(Name::Text((&**name).into()))),
            ExprKind::Index(object, key) => (object, Name::of(key)),
            _ => return None,
        };
        let (root, mut path) = self.chain(object)?;
        path.push(name);
        Some((root, path))
    }

    fn need(&mut self, module: &'t Expr, func: &Expr) -> usize {
        let (at, is_certain) = (func.span, matches!(func.kind, ExprKind::Global(_)));
        let mut steps = Vec::new();
        let base = self.way(module, &mut steps, 0);
        let is_nobody = steps.last().is_none_or(|last| &**last == "Parent");
        if is_nobody {
            steps.clear();
        }
        let same = self
            .needs
            .iter()
            .position(|need| need.base == base && need.steps == steps && need.is_certain == is_certain);
        let need = same.unwrap_or_else(|| {
            self.needs.push(Need { base, steps, is_certain, at: Vec::new() });
            self.needs.len() - 1
        });
        if !self.needs[need].at.contains(&at.start) {
            self.needs[need].at.push(at.start);
        }
        need
    }

    /// The one name that this can be.
    fn name(&self, expr: &'t Expr) -> Option<Arc<str>> {
        if let Some(name) = Name::of(expr) {
            return if let Name::Text(name) = name { Some(name) } else { None };
        }
        if let ExprKind::Local(_) | ExprKind::Binary(BinOp::Concat, ..) | ExprKind::Interp(..) = expr.ungrouped().kind {
            let Some(flow) = self.flow else {
                self.names.borrow_mut().push(expr);
                return None;
            };
            return std::str::from_utf8(flow.gives(expr)?.single_text()?).ok().map(Into::into);
        }
        None
    }

    /// The names on the way to an object of the game.
    fn way(&self, expr: &'t Expr, steps: &mut Vec<Arc<str>>, depth: usize) -> Base {
        let of_text =
            |text: &[u8]| std::str::from_utf8(text).ok().filter(|text| !text.is_empty()).map(Arc::<str>::from);
        match &expr.kind {
            ExprKind::Group(inner) => self.way(inner, steps, depth),
            ExprKind::Global(name) => match &**name {
                "game" => Base::Game,
                "script" => Base::Script,
                "workspace" => {
                    steps.push("Workspace".into());
                    Base::Game
                }
                _ => Base::Unknown,
            },
            ExprKind::Field(object, name, _) => {
                let base = self.way(object, steps, depth);
                steps.push((&**name).into());
                base
            }
            ExprKind::Index(object, key) => {
                let base = self.way(object, steps, depth);
                if let Some(name) = self.name(key) {
                    steps.push(name);
                    return base;
                }
                steps.clear();
                Base::Unknown
            }
            ExprKind::Call(call) => {
                let name = call.args.first().and_then(|arg| self.name(arg)).filter(|name| !name.is_empty());
                let base = self.way(&call.func, steps, depth);
                match (call.method.as_ref().map(|(name, _)| &**name), name) {
                    (Some("WaitForChild" | "GetService"), Some(name)) => {
                        steps.push(name);
                        return base;
                    }
                    (Some("FindFirstChild"), Some(name)) if call.args.len() == 1 => {
                        steps.push(name);
                        return base;
                    }
                    _ => {}
                }
                steps.clear();
                Base::Unknown
            }
            ExprKind::Local(id) => match self.values[*id] {
                Some(value) if depth < DEEP => self.way(value, steps, depth + 1),
                _ => Base::Unknown,
            },
            // require("./Shop"), as Luau reads it.
            ExprKind::Str(text) => {
                let Some(text) = of_text(text) else { return Base::Unknown };
                let mut parts = text.split('/').peekable();
                let base = match parts.peek().copied() {
                    Some("." | "..") => {
                        steps.push("Parent".into());
                        Base::Script
                    }
                    Some("@self") => Base::Script,
                    Some("@game") => Base::Game,
                    _ => Base::Unknown,
                };
                if base != Base::Unknown && text.split('/').next() != Some("..") {
                    parts.next();
                }
                for part in parts {
                    match part {
                        "" | "." => {}
                        ".." => steps.push("Parent".into()),
                        name => steps.push(name.into()),
                    }
                }
                if base == Base::Unknown {
                    // "@alias/Shop" or just "Shop".
                    steps.drain(..steps.len().saturating_sub(1));
                }
                base
            }
            _ => {
                steps.clear();
                Base::Unknown
            }
        }
    }

    fn value(&mut self, expr: &'t Expr, how: How) {
        if let Some((root, path)) = self.chain(expr) {
            self.keys(expr);
            self.read(&(root, path.clone()));
            let act = match how {
                How::Reads => return,
                How::Spreads => Act::Spreads,
                How::Leaks => Act::Leaks,
            };
            match root {
                Root::Need(need) => self.touch(need, path, act),
                Root::Own => self.later.push((path, act, expr.span.start)),
            }
            return;
        }
        match &expr.kind {
            ExprKind::Group(inner) => self.value(inner, how),
            ExprKind::Let(id, inner) => self.declare(*id, inner),
            ExprKind::Field(object, ..) => self.value(object, How::Reads),
            ExprKind::Index(object, key) => {
                self.value(object, How::Reads);
                self.value(key, How::Leaks);
            }
            ExprKind::Binary(BinOp::And | BinOp::Or, a, b) => {
                self.value(a, how);
                self.value(b, how);
            }
            ExprKind::IfElse(parts) => {
                let [cond, yes, no] = &**parts;
                self.value(cond, How::Reads);
                self.value(yes, how);
                self.value(no, how);
            }
            ExprKind::Function(func) => self.block(&func.body, false),
            ExprKind::Table(items) => {
                for item in items {
                    match item {
                        TableItem::Positional(value) | TableItem::Named(_, _, value) => self.value(value, How::Leaks),
                        TableItem::Keyed(key, value) => {
                            self.value(key, How::Leaks);
                            self.value(value, How::Leaks);
                        }
                    }
                }
            }
            ExprKind::Call(call) => self.call(call, how),
            ExprKind::Global(name) if &**name == "require" => {
                // "pcall(require, module)": whoever has it can load anything.
                self.is_loader |= how == How::Leaks;
            }
            _ => expr.parts(&mut |part| {
                if let Part::Expr(inner) | Part::Maybe(inner) = part {
                    self.value(inner, How::Reads);
                }
            }),
        }
    }

    fn call(&mut self, call: &'t Call, how: How) {
        if call.method.is_some() {
            // A method of the module itself is looked at there. Anything else can change what is in front of it.
            let whole = self.chain(&call.func).filter(|(_, path)| path.is_empty());
            let is_whole = whole.is_some();
            if let (Some((root, _)), Some((name, _))) = (whole, &call.method) {
                self.read(&(root, vec![Some(Name::Text((&**name).into()))]));
            }
            self.value(&call.func, if is_whole { How::Reads } else { How::Leaks });
            return call.args.iter().for_each(|arg| self.value(arg, How::Leaks));
        }
        self.value(&call.func, How::Reads);
        let library = match &call.func.kind {
            ExprKind::Global(name) => name.to_string(),
            ExprKind::Field(library, name, _) => match &library.kind {
                ExprKind::Global(library) => format!("{library}.{name}"),
                _ => String::new(),
            },
            _ => String::new(),
        };
        if library == "rawset" {
            self.writes.extend(call.args.get(1).and_then(Name::of));
        }
        for (at, arg) in call.args.iter().enumerate() {
            let how = match (&*library, at) {
                (
                    "type" | "typeof" | "tostring" | "tonumber" | "print" | "warn" | "rawlen" | "rawget" | "rawequal"
                    | "require" | "table.find" | "table.concat" | "table.maxn" | "table.isfrozen",
                    _,
                ) => How::Reads,
                // They give back the first argument.
                ("assert" | "table.freeze", 0) => how,
                ("assert", _) => How::Reads,
                ("pairs" | "ipairs" | "next" | "unpack" | "table.unpack" | "table.clone", 0) => How::Spreads,
                // "setmetatable({}, M)" makes an object of the class M.
                ("setmetatable", 1) => How::Reads,
                (name, _) if name.starts_with("math.") || name.starts_with("string.") => How::Reads,
                _ => How::Leaks,
            };
            self.value(arg, how);
        }
    }
}

impl<'t> Node<'t> {
    fn each_value(&self, tell: &mut dyn FnMut(&'t Expr)) {
        match self {
            Self::Value(expr) => tell(expr),
            Self::Table(fields, ..) => fields.iter().for_each(|(_, _, node)| node.each_value(tell)),
            Self::Function(_) | Self::Module(_) | Self::Open => {}
        }
    }

    fn each_module(&self, tell: &mut dyn FnMut(usize)) {
        match self {
            Self::Module(need) => tell(*need),
            Self::Table(fields, ..) => fields.iter().for_each(|(_, _, node)| node.each_module(tell)),
            _ => {}
        }
    }

    /// Tells what happens to the modules in here, if this happens to it. Without an act, something is only read.
    fn through(&self, path: &[Option<Name>], act: Option<Act>, tell: &mut dyn FnMut(usize, Path, Option<Act>)) {
        match (self, path) {
            // Another value in the place of a module changes nothing in the module.
            (Self::Module(_), []) if act == Some(Act::Writes) => {}
            (Self::Module(need), _) => tell(*need, path.to_vec(), act),
            (Self::Table(fields, ..), []) if act.is_some_and(|act| act != Act::Writes) => {
                fields.iter().for_each(|(_, _, inner)| inner.through(&[], Some(Act::Leaks), tell));
            }
            (Self::Table(fields, ..), [name, rest @ ..]) => {
                let is_it = |other: &Name| name.as_ref().is_none_or(|name| name == other);
                for (_, _, inner) in fields.iter().filter(|(other, ..)| is_it(other)) {
                    inner.through(rest, act, tell);
                }
            }
            _ => {}
        }
    }

    fn put(&mut self, path: &[Option<Name>], at: u32, node: Self) {
        let Self::Table(fields, is_whole, _) = self else { return };
        match path {
            [] => *self = Self::Open,
            [Some(name)] => match fields.iter().position(|(other, ..)| other == name) {
                Some(field) => (fields[field].1, fields[field].2) = (at, node),
                None if fields.len() < MANY => fields.push((name.clone(), at, node)),
                None => {
                    fields.clear();
                    *is_whole = false;
                }
            },
            [None] => {
                fields.clear();
                *is_whole = false;
            }
            [name, rest @ ..] => {
                let is_it = |other: &Name| name.as_ref().is_none_or(|name| name == other);
                match fields.iter_mut().find(|(other, ..)| is_it(other)) {
                    Some((_, _, inner)) if name.is_some() => inner.put(rest, at, node),
                    _ if name.is_none() => {
                        fields.iter_mut().for_each(|(_, _, inner)| inner.put(rest, at, Self::Open));
                    }
                    _ => {}
                }
            }
        }
    }

    fn touch(&mut self, path: &[Option<Name>], act: Act) {
        if let [name, rest @ ..] = path {
            let Self::Table(fields, ..) = self else { return };
            let is_it = |other: &Name| name.as_ref().is_none_or(|name| name == other);
            fields.iter_mut().filter(|(other, ..)| is_it(other)).for_each(|(_, _, inner)| inner.touch(rest, act));
            return;
        }
        match (self, act) {
            (this @ Self::Table(..), Act::Leaks) => *this = Self::Open,
            (Self::Table(fields, ..), Act::Spreads) => {
                fields.iter_mut().for_each(|(_, _, inner)| inner.touch(&[], Act::Leaks));
            }
            _ => {}
        }
    }
}

/// Makes what other scripts can have out of the tree.
struct Make<'t> {
    source: &'t [u8],
    ast: &'t Ast,
    flow: &'t Flow,
    lines: LineMap,
    script: usize,
    /// The variable with the table that the module gives, if there is one.
    table: Option<LocalId>,
    functions: Option<(Functions<'t>, Doing<'t>)>,
}

impl<'t> Make<'t> {
    fn all(mut self, node: &Node<'t>) -> Gift {
        self.gift(node)
    }

    fn place(&self, at: u32) -> Place {
        let line = self.lines.line(at);
        let mut hasher = DefaultHasher::new();
        self.lines.text(std::str::from_utf8(self.source).unwrap_or_default(), line).trim().hash(&mut hasher);
        Place { script: self.script, line, text: hasher.finish() }
    }

    fn gift(&mut self, node: &Node<'t>) -> Gift {
        match node {
            Node::Value(expr) => self.value(expr),
            Node::Function(function) => self.function(function.id),
            Node::Module(need) => Gift::Module(*need),
            Node::Open => Gift::ANYTHING,
            Node::Table(fields, is_whole, at) => {
                let fields = fields
                    .iter()
                    .map(|(name, at, node)| (name.clone(), Field { gift: self.gift(node), place: self.place(*at) }));
                let fields = fields.collect();
                Gift::Table(Gifts::new(fields, !is_whole, self.place(*at)).into())
            }
        }
    }

    fn value(&mut self, expr: &Expr) -> Gift {
        let value = match &expr.ungrouped().kind {
            ExprKind::Nil => Value::kinds(NIL),
            ExprKind::Bool(is) => Value::bool(*is),
            ExprKind::Number(number) => Value::number(*number),
            ExprKind::Str(text) => Value::text(text.clone()),
            _ => self.flow.gives(expr).cloned().unwrap_or(Value::ALL),
        };
        self.known(&value.given())
    }

    fn known(&mut self, value: &Value) -> Gift {
        if value.is_none() {
            return Gift::ANYTHING;
        }
        if let Some(number) = value.single_number() {
            return Gift::Number(number);
        }
        if let Some(text) = value.single_text().filter(|text| text.len() <= LONG_TEXT) {
            return Gift::Text((&**text).into());
        }
        match &value.what {
            What::Function(id) if value.is(FUNCTION) => self.function(*id as usize),
            What::Import(import) if value.is(TABLE) => Gift::Table(import.gifts.clone()),
            What::Foreign(foreign) if value.is(FUNCTION) => Gift::Function(foreign.snippet.clone()),
            _ => Gift::Some(value.kinds),
        }
    }

    fn function(&mut self, id: FunctionId) -> Gift {
        self.snippet(id).map_or(Gift::Some(FUNCTION), |snippet| Gift::Function(snippet.into()))
    }

    /// Cuts out a function, if it is one that a closed room would run.
    fn snippet(&mut self, id: FunctionId) -> Option<Snippet> {
        let functions =
            self.functions.get_or_insert_with(|| (Functions::new(self.ast), Doing::with(self.ast, self.flow)));
        let piece = functions.0.piece(id)?;
        let is_small = piece.functions.iter().all(|(_, one)| (one.span.end - one.span.start) as usize <= LONG_FUNCTION);
        let effects = if is_small && piece.operations.iter().all(|name| is_known(name)) {
            functions.1.function(id)
        } else {
            return None;
        };
        if effects & !(effects::FAILS | effects::HIDDEN) != 0 {
            return None;
        }
        let mut names: HashSet<&str> = HashSet::new();
        let mut source = String::new();
        let mut known = Vec::new();
        let mut own = None;
        for local in &piece.known {
            let name = &*self.ast.locals[*local].name;
            // Two variables with one name would be one here.
            if !names.insert(name) {
                return None;
            }
            source += &format!("local {name}\n");
            if self.table == Some(*local) {
                let fields = piece.fields_of(*local)?;
                own = Some((name.into(), fields.into_iter().map(|name| Name::Text(name.into())).collect()));
                continue;
            }
            let value = self.flow.always(*local)?.clone();
            let value = value.given();
            let gift = self.constant(&value).or_else(|| self.part(&value, &piece.fields_of(*local)?))?;
            known.push((name.into(), gift));
        }
        let mut lines = Vec::new();
        for (local, function) in &piece.functions {
            let text =
                std::str::from_utf8(self.source.get(function.span.start as usize..function.span.end as usize)?).ok()?;
            let rest = &text[text.find('(')? + 1..];
            let name = match local {
                Some(local) => &*self.ast.locals[*local].name,
                None => "",
            };
            if local.is_some() && !names.insert(name) {
                return None;
            }
            let head = if local.is_some() { format!("local function {name}(") } else { "return function(".into() };
            source += &head;
            if function.is_method {
                source += if function.params.len() > 1 { "self, " } else { "self" };
            }
            let start = function.span.start + (text.len() - rest.len()) as u32;
            lines.push((source.len() as u32, self.lines.line(start)));
            source += rest;
            source.push('\n');
        }
        if let Some((Some(local), _)) = piece.functions.last() {
            source += &format!("return {}", self.ast.locals[*local].name);
        }
        let mut hasher = DefaultHasher::new();
        (&source, &lines, self.script, &own).hash(&mut hasher);
        for (_, gift) in &known {
            gift.write(&mut hasher);
        }
        Some(Snippet { source: source.into(), known, own, script: self.script, lines, print: hasher.finish() })
    }

    /// A table that only has these fields, for a function that needs no others.
    fn part(&mut self, value: &Value, names: &[&str]) -> Option<Gift> {
        let What::Fixed(shape) = &value.what else { return None };
        if !value.is(TABLE) || !shape.rest.is(NILS) {
            return None;
        }
        let place = Place { script: self.script, line: 0, text: 0 };
        let mut fields = Vec::new();
        for name in names {
            let key = crate::possible::Key::Text(name.as_bytes().into());
            if let Some((_, value)) = shape.fields.iter().find(|(other, _)| *other == key) {
                fields.push((Name::Text((*name).into()), Field { gift: self.constant(value)?, place }));
            }
        }
        Some(Gift::Table(Gifts::new(fields, false, place).into()))
    }

    /// The same as [`Self::known`], if there is exactly one such value.
    fn constant(&mut self, value: &Value) -> Option<Gift> {
        match &value.what {
            _ if value.is(NILS) => Some(Gift::Some(NIL)),
            _ if value.is(TRUE) || value.is(FALSE) => Some(Gift::Some(value.kinds)),
            What::Fixed(shape) if value.is(TABLE) && shape.rest.is(NILS) => {
                let place = Place { script: self.script, line: 0, text: 0 };
                let mut fields = Vec::new();
                for (key, value) in &shape.fields {
                    let name = match key {
                        crate::possible::Key::Text(text) => Name::Text(std::str::from_utf8(text).ok()?.into()),
                        crate::possible::Key::Number(bits) => Name::Number(*bits),
                    };
                    fields.push((name, Field { gift: self.constant(value)?, place }));
                }
                Some(Gift::Table(Gifts::new(fields, false, place).into()))
            }
            What::Import(import) if value.is(TABLE) => {
                is_constant(&Gift::Table(import.gifts.clone())).then(|| Gift::Table(import.gifts.clone()))
            }
            _ => match self.known(value) {
                gift @ (Gift::Number(_) | Gift::Text(_)) => Some(gift),
                _ => None,
            },
        }
    }
}

/// Whether there is exactly one such value, and it has no functions in it.
fn is_constant(gift: &Gift) -> bool {
    match gift {
        Gift::Some(kinds) => matches!(*kinds, NIL | TRUE | FALSE),
        Gift::Number(_) | Gift::Text(_) => true,
        Gift::Table(gifts) => !gifts.is_open && gifts.fields.iter().all(|(_, field)| is_constant(&field.gift)),
        Gift::Function(_) | Gift::Module(_) => false,
    }
}
