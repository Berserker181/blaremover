//! The closed room: the one place where the live check lets our interpreter run something.
//!
//! What runs in here is never a script. It is one operation, one function of Luau's library, or one function that the
//! script has, and all that goes in is written down in the script or was worked out in here before. Eight conditions
//! have to hold for that ([`Condition`]), and [`Room::decide`] is the only one who says so. If one of them doesn't, the
//! interpreter isn't even asked, and whatever the analysis knew before stays as it is.
//!
//! The interpreter of a room only knows the functions of [`ALLOWED`], has limits for everything, and is thrown away
//! together with the room. If it does something whose result may be different elsewhere, or comes to a limit, its answer
//! isn't used: that is never an error of the script.

mod pieces;

use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

pub use pieces::Functions;

use crate::ast::*;
use crate::budget;
use crate::code::Source;
use crate::compile::compile_piece;
use crate::diag::{LineMap, Span};
use crate::effects::{self, Effects};
use crate::gives::{Gift, Snippet};
use crate::parser::{parse, Parsed};
use crate::possible::*;
use crate::table::Table;
use crate::value::{TableId, Value as Luau};
use crate::vm::{Doubt, Limits, Vm, LARGEST_EXACT};

/// How much the interpreter helps a check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mode {
    /// Not at all. Everything is as it was before there was a room.
    Off,
    /// Operations and functions of Luau's library.
    Fast,
    /// The functions of a script too, and what modules give to other scripts.
    #[default]
    Balanced,
    /// The same with much higher limits, and functions that come from modules.
    Deep,
}

impl Mode {
    pub const ALL: [(Self, &'static str); 4] =
        [(Self::Off, "off"), (Self::Fast, "fast"), (Self::Balanced, "balanced"), (Self::Deep, "deep")];

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, other)| *other == name).map(|(mode, _)| *mode)
    }
    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }
}

/// The functions that a room has, and the name under which the comparison with official Luau counts each of them.
/// Whatever isn't here is refused, also if it looks harmless.
pub const ALLOWED: &[(&str, &str)] = &[
    ("bit32.arshift", ""),
    ("bit32.band", ""),
    ("bit32.bnot", ""),
    ("bit32.bor", ""),
    ("bit32.btest", ""),
    ("bit32.bxor", ""),
    ("bit32.byteswap", ""),
    ("bit32.countlz", ""),
    ("bit32.countrz", ""),
    ("bit32.extract", ""),
    ("bit32.lrotate", ""),
    ("bit32.lshift", ""),
    ("bit32.replace", ""),
    ("bit32.rrotate", ""),
    ("bit32.rshift", ""),
    ("ipairs", "generic-for"),
    ("math.abs", ""),
    ("math.ceil", ""),
    ("math.clamp", ""),
    ("math.floor", ""),
    ("math.fmod", ""),
    ("math.frexp", ""),
    ("math.ldexp", ""),
    ("math.lerp", ""),
    ("math.map", ""),
    ("math.max", ""),
    ("math.min", ""),
    ("math.modf", ""),
    ("math.round", ""),
    ("math.sign", ""),
    ("math.sqrt", ""),
    ("pairs", "generic-for"),
    ("rawequal", ""),
    ("rawget", ""),
    ("rawlen", ""),
    ("select", ""),
    ("string.byte", ""),
    ("string.char", ""),
    ("string.find", ""),
    ("string.format", ""),
    ("string.gsub", ""),
    ("string.len", ""),
    ("string.lower", "string.method"),
    ("string.match", ""),
    ("string.rep", ""),
    ("string.reverse", "string.method"),
    ("string.split", ""),
    ("string.sub", ""),
    ("string.upper", "string.method"),
    ("table.clone", ""),
    ("table.concat", ""),
    ("table.create", ""),
    ("table.find", ""),
    ("table.insert", ""),
    ("table.pack", ""),
    ("table.remove", ""),
    ("table.sort", ""),
    ("table.unpack", ""),
    ("tonumber", ""),
    ("tostring", ""),
    ("type", ""),
    ("typeof", "type"),
    ("unpack", "table.unpack"),
    ("utf8.char", ""),
    ("utf8.codepoint", ""),
    ("utf8.len", ""),
];

/// The same for operations, by how the comparison calls them.
const OPERATIONS: &[&str] = &[
    "#table",
    "#text",
    "%",
    "*",
    "+",
    "-",
    "..",
    "/",
    "//",
    "<",
    "<=",
    "==",
    ">",
    ">=",
    "^",
    "and",
    "not",
    "or",
    "unary-minus",
    "~=",
    // What a function can be made of.
    "assignment",
    "break",
    "compound",
    "continue",
    "for",
    "function-call",
    "generic-for",
    "if-else",
    "index",
    "interpolation",
    "locals",
    "repeat",
    "return",
    "table",
    "upvalue",
    "while",
];

/// Whether a room has this function.
pub fn is_allowed(function: &str) -> bool {
    ALLOWED.binary_search_by(|(name, _)| (*name).cmp(function)).is_ok()
}

/// The full name of a function that a room has, such as "string.rep". Functions without a library have "" there.
pub fn allowed(library: &str, function: &str) -> Option<&'static str> {
    let dot = if library.is_empty() { "" } else { "." };
    let wanted = || library.bytes().chain(dot.bytes()).chain(function.bytes());
    ALLOWED.binary_search_by(|(name, _)| name.bytes().cmp(wanted())).ok().map(|at| ALLOWED[at].0)
}

/// Whether a room can do this at all: one of its functions, or an operation.
pub fn is_known(name: &str) -> bool {
    OPERATIONS.contains(&name) || is_allowed(name)
}

/// Functions that change what they get. They may only run inside of a function that made the table itself.
fn changes(function: &str) -> bool {
    matches!(function, "table.insert" | "table.remove" | "table.sort")
}

/// Whether the comparison with official Luau had enough cases of this, and found no difference. The list is made from the
/// report of that comparison (tests/agreement/allowed.mjs).
pub fn is_verified(operation: &str) -> bool {
    static VERIFIED: OnceLock<HashSet<&'static str>> = OnceLock::new();
    let verified = VERIFIED.get_or_init(|| {
        let lines = include_str!("room/verified.txt").lines().filter(|line| !line.starts_with("--"));
        lines.filter_map(|line| line.split_once(' ')).map(|(name, _)| name).collect()
    });
    let counted_as = ALLOWED.binary_search_by(|(name, _)| (*name).cmp(operation)).map_or("", |at| ALLOWED[at].1);
    verified.contains(if counted_as.is_empty() { operation } else { counted_as })
}

/// All of these have to hold before anything runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Condition {
    /// The operation is on the list.
    Operation,
    /// It gives the same as official Luau.
    Verified,
    /// Every value that goes in is known: a number, a text, true, false, nil, or a table of them.
    Inputs,
    /// The function is certainly the one that it seems to be.
    Identity,
    /// It doesn't change, call or wait for anything outside.
    Effects,
    /// The interpreter that runs it is a closed one.
    Environment,
    Budget,
    /// The check still belongs to what the script is now.
    Revision,
}

impl Condition {
    pub const ALL: [(Self, &'static str); 8] = [
        (Self::Operation, "the operation isn't on the list"),
        (Self::Verified, "nobody compared this often enough with official Luau"),
        (Self::Inputs, "a value that it needs isn't known"),
        (Self::Identity, "the function may be another one"),
        (Self::Effects, "it may do something besides giving back a value"),
        (Self::Environment, "the interpreter isn't closed"),
        (Self::Budget, "budget used up"),
        (Self::Revision, "the script changed in the meantime"),
    ];
}

/// The conditions that don't hold, one bit for each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refusal(u8);

impl Refusal {
    pub fn has(self, condition: Condition) -> bool {
        self.0 & 1 << condition as u8 != 0
    }
    fn of(condition: Condition) -> Self {
        Self(1 << condition as u8)
    }
    pub fn describe(self) -> String {
        let all = Condition::ALL.iter().filter(|(condition, _)| self.has(*condition));
        all.map(|(_, says)| *says).collect::<Vec<_>>().join(", and ")
    }
}

/// An error that Luau raised.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// In Luau's own words, without the place.
    pub says: String,
    /// Where in the script, if it is inside of a function of the script.
    pub at: Option<u32>,
    /// The number of the script and the line, if it is in a function of another script.
    pub there: Option<(usize, u32)>,
}

/// What came out.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// All results. If there were several possible inputs, each of these can be several values.
    Known(Vec<Value>),
    /// It always stops with an error.
    Fails(Failure),
    /// It does for some of the possible inputs. These are the results for the others.
    MayFail(Vec<Value>, Failure),
    /// Nothing ran.
    Refused(Refusal),
    /// It ran, but the answer can't be used.
    Doubted(Doubt),
}

impl Outcome {
    pub fn describe(&self) -> String {
        let list = |values: &[Value]| values.iter().map(Value::describe).collect::<Vec<_>>().join(", ");
        match self {
            Self::Known(values) => list(values),
            Self::Fails(failure) => format!("always fails: {}", failure.says),
            Self::MayFail(values, failure) => format!("{}, or fails: {}", list(values), failure.says),
            Self::Refused(refusal) => format!("not run: {}", refusal.describe()),
            Self::Doubted(Doubt::Steps) => "budget used up (steps)".into(),
            Self::Doubted(Doubt::Memory) => "budget used up (memory)".into(),
            Self::Doubted(Doubt::Unsure) => "not used: other computers may give something else".into(),
        }
    }
}

/// A result with its place, for whoever wants to know how the check came to it.
#[derive(Clone, Debug)]
pub struct Evaluation {
    pub span: Span,
    /// The operation, or the name of the function.
    pub what: String,
    pub outcome: Rc<Outcome>,
}

/// What happened in the rooms of a check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// How often somebody asked.
    pub asked: u64,
    /// How often a function of the interpreter really ran. The interpreter counts that itself.
    pub entered: u64,
    pub known: u64,
    /// Errors of Luau.
    pub failed: u64,
    /// By the first condition that didn't hold.
    pub refused: [u64; 8],
    /// The answer was there from before.
    pub again: u64,
    pub out_of_steps: u64,
    pub out_of_memory: u64,
    pub unsure: u64,
}

impl Counts {
    pub fn add(&mut self, other: &Self) {
        let pairs = [
            (&mut self.asked, other.asked),
            (&mut self.entered, other.entered),
            (&mut self.known, other.known),
            (&mut self.failed, other.failed),
            (&mut self.again, other.again),
            (&mut self.out_of_steps, other.out_of_steps),
            (&mut self.out_of_memory, other.out_of_memory),
            (&mut self.unsure, other.unsure),
        ];
        pairs.into_iter().for_each(|(all, more)| *all += more);
        self.refused.iter_mut().zip(other.refused).for_each(|(all, more)| *all += more);
    }
}

/// How much a room may do.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    /// For one evaluation: rounds of loops, calls, and work on much memory.
    pub steps: u64,
    /// In bytes, for all that the room has at one time.
    pub memory: usize,
    /// For each script.
    pub evaluations: u64,
    /// How many possible inputs are tried.
    pub ways: usize,
    /// How many values may go in, with all that is in tables.
    pub values: usize,
}

impl Bounds {
    pub fn of(mode: Mode) -> Self {
        match mode {
            Mode::Off => Self { steps: 0, memory: 0, evaluations: 0, ways: 0, values: 0 },
            Mode::Fast => Self { steps: 2_000, memory: 512 << 10, evaluations: 1_000, ways: 2, values: 200 },
            Mode::Balanced => Self { steps: 5_000, memory: 512 << 10, evaluations: 2_000, ways: 4, values: 500 },
            Mode::Deep => Self { steps: 50_000, memory: 4 << 20, evaluations: 20_000, ways: 16, values: 5_000 },
        }
    }
}

/// A value that goes in.
#[derive(Clone, Debug)]
pub enum Input {
    Nil,
    Bool(bool),
    Number(f64),
    Text(Rc<[u8]>),
    /// Who it is, if it can turn up more than once, and what is in it.
    Table(Option<Same>, Rc<Vec<(Key, Input)>>),
}

/// Two tables with the same one of these are the same table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Same {
    /// The place where it was made.
    Site(u32),
    /// Where its description is kept.
    Shape(usize),
}

impl Input {
    /// The one value that this is, if it is one without fields.
    pub fn plain(value: &Value) -> Option<Self> {
        Some(match value {
            _ if value.is(NILS) => Self::Nil,
            _ if value.is(TRUE) => Self::Bool(true),
            _ if value.is(FALSE) => Self::Bool(false),
            _ => match (value.single_number(), value.single_text()) {
                (Some(number), _) => Self::Number(number),
                (_, Some(text)) => Self::Text(text.clone()),
                _ => return None,
            },
        })
    }

    /// The same if it can be one of several, but no more than `most`.
    pub fn each(value: &Value, most: usize) -> Option<Vec<Self>> {
        if let Some(one) = Self::plain(value) {
            return Some(vec![one]);
        }
        if value.is_none() || value.can(TABLE | FUNCTION | OTHER) {
            return None;
        }
        let mut all = Vec::new();
        let kinds = [(NILS, Self::Nil), (TRUE, Self::Bool(true)), (FALSE, Self::Bool(false))];
        all.extend(kinds.into_iter().filter(|(kind, _)| value.can(*kind)).map(|(_, one)| one));
        if value.can(NUMBER) {
            all.push(Self::Number(value.clone().only(NUMBER).single_number()?));
        }
        if value.can(TEXT) {
            let What::Texts(texts) = &value.what else { return None };
            all.extend(texts.iter().cloned().map(Self::Text));
        }
        (all.len() <= most).then_some(all)
    }

    /// A constant of a module.
    fn gift(gift: &Gift) -> Option<Self> {
        Some(match gift {
            Gift::Some(kinds) => return Self::plain(&Value::kinds(*kinds)),
            Gift::Number(number) => Self::Number(*number),
            Gift::Text(text) => Self::Text((&**text).into()),
            Gift::Table(gifts) if !gifts.is_open => {
                let fields = gifts.fields.iter();
                let fields = fields.map(|(name, field)| Some((Key::of(name), Self::gift(&field.gift)?)));
                Self::Table(None, fields.collect::<Option<Vec<_>>>()?.into())
            }
            _ => return None,
        })
    }

    /// How many values this is.
    fn size(&self) -> usize {
        match self {
            Self::Table(_, fields) => fields.iter().fold(1, |all, (_, value)| all + value.size()),
            _ => 1,
        }
    }

    fn write(&self, key: &mut Vec<u8>) {
        match self {
            Self::Nil => key.push(b'n'),
            Self::Bool(is) => key.push(if *is { b't' } else { b'f' }),
            Self::Number(number) => {
                key.push(b'd');
                key.extend(number.to_bits().to_le_bytes());
            }
            Self::Text(text) => {
                key.push(b's');
                key.extend((text.len() as u32).to_le_bytes());
                key.extend_from_slice(text);
            }
            Self::Table(same, fields) => {
                key.push(b'{');
                match same {
                    Some(Same::Site(site)) => key.extend(u64::from(*site).to_le_bytes()),
                    Some(Same::Shape(shape)) => key.extend((*shape as u64 | 1 << 63).to_le_bytes()),
                    None => key.extend(u64::MAX.to_le_bytes()),
                }
                key.extend((fields.len() as u32).to_le_bytes());
                for (name, value) in fields.iter() {
                    match name {
                        Key::Text(text) => Self::Text(text.clone()).write(key),
                        Key::Number(bits) => Self::Number(f64::from_bits(*bits)).write(key),
                    }
                    value.write(key);
                }
            }
        }
    }
}

/// An operation of Luau.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Two(BinOp),
    One(UnOp),
}

impl Operator {
    pub fn name(self) -> &'static str {
        match self {
            Self::One(UnOp::Not) => "not",
            Self::One(UnOp::Neg) => "unary-minus",
            Self::One(UnOp::Len) => "#",
            Self::Two(op) => match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::FloorDiv => "//",
                BinOp::Mod => "%",
                BinOp::Pow => "^",
                BinOp::Concat => "..",
                BinOp::Eq => "==",
                BinOp::Ne => "~=",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::And => "and",
                BinOp::Or => "or",
            },
        }
    }
}

/// A function of the script with all that it needs.
#[derive(Debug)]
pub struct Piece<'t> {
    pub id: FunctionId,
    /// The variables from outside that it uses, and those that the functions use which it calls.
    pub known: Vec<LocalId>,
    /// Those functions, each one after all that it uses, and at the end the function itself.
    pub functions: Vec<(Option<LocalId>, &'t Function)>,
    /// What it is made of: names from [`ALLOWED`] and [`OPERATIONS`].
    pub operations: Vec<String>,
}

/// What should run.
#[derive(Clone, Copy, Debug)]
pub enum Work<'w, 't> {
    Operator(Operator),
    /// Such as "string.rep".
    Library(&'w str),
    /// With the values of [`Piece::known`], if they are known.
    Function(&'w Piece<'t>, &'w [Local], Option<&'w [Input]>),
    /// One that a module gives.
    Foreign(&'w Foreign),
}

/// A function of another script, which came here as text. It is looked at again, as if nobody had done that before.
pub struct Foreign {
    pub snippet: Arc<Snippet>,
    parsed: Parsed,
    id: FunctionId,
    operations: Vec<String>,
    known: Vec<Input>,
}

impl PartialEq for Foreign {
    fn eq(&self, other: &Self) -> bool {
        self.snippet.print == other.snippet.print
    }
}

impl std::fmt::Debug for Foreign {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:?}", self.snippet.source)
    }
}

impl Foreign {
    pub fn new(snippet: &Arc<Snippet>) -> Option<Self> {
        let parsed = parse(snippet.source.as_bytes());
        if !parsed.errors.is_empty() {
            return None;
        }
        let StatKind::Return(values) = &parsed.ast.main.body.stats.last()?.kind else { return None };
        let id = match &values.first()?.kind {
            ExprKind::Function(function) => function.id,
            ExprKind::Local(id) => {
                let stats = parsed.ast.main.body.stats.iter();
                let mut functions = stats.filter_map(|stat| match &stat.kind {
                    StatKind::LocalFunction { var, func } if var == id => Some(func.id),
                    _ => None,
                });
                functions.next()?
            }
            _ => return None,
        };
        let piece = Functions::new(&parsed.ast).piece(id)?;
        let input = |id: &LocalId| {
            let name = &parsed.ast.locals[*id].name;
            Input::gift(&snippet.known.iter().find(|(other, _)| **other == **name)?.1)
        };
        let known = piece.known.iter().map(input).collect::<Option<Vec<_>>>()?;
        let operations = piece.operations;
        Some(Self { snippet: snippet.clone(), id, operations, known, parsed })
    }
}

/// A question, with all that has to be known about it.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'w, 't> {
    pub work: Work<'w, 't>,
    /// For each argument, what it can be. Nothing if that isn't known.
    pub inputs: Option<&'w [Vec<Input>]>,
    /// The function is the one that it seems to be: nobody gave the name another meaning.
    pub is_certain: bool,
    /// What it does besides giving back a value.
    pub effects: Effects,
}

pub struct Room {
    bounds: Bounds,
    /// It is only made when something may really run.
    vm: Option<Vm>,
    /// Functions that were compiled for it, or can't be, and the tables that they have as their variables.
    ready: HashMap<Vec<u8>, Option<(Luau, Tables)>>,
    answers: HashMap<Vec<u8>, Rc<Outcome>>,
    counts: Counts,
    /// Says 42 to everything. Only for tests.
    is_wrong: bool,
}

/// How the pieces are called in messages of the interpreter, which put it in front.
const NAME: &str = "room";

impl Room {
    pub fn new(mode: Mode, is_wrong: bool) -> Self {
        Self::with(Bounds::of(mode), is_wrong)
    }

    pub fn with(bounds: Bounds, is_wrong: bool) -> Self {
        Self { bounds, vm: None, ready: HashMap::new(), answers: HashMap::new(), counts: Counts::default(), is_wrong }
    }

    pub fn bounds(&self) -> &Bounds {
        &self.bounds
    }

    pub fn counts(&self) -> Counts {
        let mut counts = self.counts;
        counts.entered += self.vm.as_ref().map_or(0, Vm::entered);
        counts
    }

    /// The same, and starts to count anew.
    pub fn take_counts(&mut self) -> Counts {
        let counts = self.counts();
        self.close();
        self.counts = Counts::default();
        counts
    }

    /// Lets go of the interpreter. If it is needed again, there will be a new one.
    pub fn close(&mut self) {
        self.counts.entered += self.vm.take().map_or(0, |vm| vm.entered());
        self.ready.clear();
    }

    /// The one who decides. Tells which conditions don't hold.
    fn decide(&self, ask: &Ask) -> Refusal {
        let (is_on_list, is_verified) = match &ask.work {
            Work::Operator(op) => {
                let name = match (op, ask.inputs) {
                    (Operator::One(UnOp::Len), Some([values])) => match values[..] {
                        [Input::Table(..)] => "#table",
                        _ => "#text",
                    },
                    _ => op.name(),
                };
                (OPERATIONS.contains(&name), is_verified(name) && is_exact(*op, ask.inputs))
            }
            Work::Library(name) => (is_allowed(name) && !changes(name), is_verified(name)),
            Work::Function(piece, ..) => (
                piece.operations.iter().all(|name| is_known(name)),
                piece.operations.iter().all(|name| is_verified(name)),
            ),
            Work::Foreign(one) => {
                (one.operations.iter().all(|name| is_known(name)), one.operations.iter().all(|name| is_verified(name)))
            }
        };
        let is_known = match &ask.work {
            Work::Function(_, _, None) => false,
            Work::Function(_, _, Some(known)) if known.iter().map(Input::size).sum::<usize>() > self.bounds.values => {
                false
            }
            Work::Foreign(one) if one.known.iter().map(Input::size).sum::<usize>() > self.bounds.values => false,
            _ => ask.inputs.is_some_and(|inputs| self.is_small(inputs)),
        };
        // An error is evidence. A function of a metatable can't be there, because the tables that go in have none.
        let is_approved = ask.effects & !(effects::FAILS | effects::HIDDEN) == 0;
        let holds = [
            is_on_list,
            is_verified,
            is_known,
            ask.is_certain,
            is_approved,
            self.vm.as_ref().is_none_or(Vm::is_closed),
            self.counts.known + self.counts.failed < self.bounds.evaluations,
            !budget::is_over(),
        ];
        Refusal((0..8).filter(|bit| !holds[*bit]).fold(0, |all, bit| all | 1 << bit))
    }

    /// Whether so many values may go in, and so many ways may be tried.
    fn is_small(&self, inputs: &[Vec<Input>]) -> bool {
        let ways = inputs.iter().fold(1usize, |all, values| all.saturating_mul(values.len()));
        ways <= self.bounds.ways && inputs.iter().flatten().map(Input::size).sum::<usize>() <= self.bounds.values
    }

    /// Runs something if it may run.
    pub fn ask(&mut self, ask: &Ask) -> Rc<Outcome> {
        self.counts.asked += 1;
        let refusal = self.decide(ask);
        if refusal != Refusal::default() {
            self.counts.refused[refusal.0.trailing_zeros() as usize] += 1;
            return Rc::new(Outcome::Refused(refusal));
        }
        let inputs = ask.inputs.unwrap_or_default();
        let mut name = Vec::new();
        match &ask.work {
            Work::Operator(op) => name.extend(op.name().bytes()),
            Work::Library(function) => name.extend(function.bytes()),
            Work::Function(piece, _, known) => {
                name.push(b'f');
                name.extend((piece.id as u64).to_le_bytes());
                // What is known about them can still change while the check goes on.
                known.iter().copied().flatten().for_each(|value| value.write(&mut name));
            }
            Work::Foreign(one) => {
                name.push(b'g');
                name.extend(one.snippet.print.to_le_bytes());
            }
        }
        name.push(0);
        let mut key = name.clone();
        for values in inputs {
            key.push(b'(');
            values.iter().for_each(|value| value.write(&mut key));
        }
        if let Some(answer) = self.answers.get(&key) {
            self.counts.again += 1;
            return answer.clone();
        }
        let outcome = Rc::new(if self.is_wrong {
            Outcome::Known(vec![Value::number(42.0)])
        } else {
            // It counts like a hundred steps of the check, and it is a good moment to see whether that should end.
            budget::between();
            let outcome = self.each_way(ask, name, inputs);
            budget::between();
            outcome
        });
        match &*outcome {
            Outcome::Known(_) | Outcome::MayFail(..) => self.counts.known += 1,
            Outcome::Fails(_) => self.counts.failed += 1,
            Outcome::Doubted(doubt) => {
                let count = match doubt {
                    Doubt::Steps => &mut self.counts.out_of_steps,
                    Doubt::Memory => &mut self.counts.out_of_memory,
                    Doubt::Unsure => &mut self.counts.unsure,
                };
                *count += 1;
            }
            Outcome::Refused(_) => {}
        }
        self.answers.insert(key, outcome.clone());
        outcome
    }

    /// Tries all combinations of what can go in.
    fn each_way(&mut self, ask: &Ask, name: Vec<u8>, inputs: &[Vec<Input>]) -> Outcome {
        let ways = inputs.iter().fold(1, |all, values| all * values.len());
        let mut found: Option<Vec<Value>> = None;
        let mut failure = None;
        for way in 0..ways {
            let mut left = way;
            let args = inputs.iter().map(|values| {
                let value = &values[left % values.len()];
                left /= values.len();
                value
            });
            let args: Vec<&Input> = args.collect();
            match self.run(ask, &name, &args) {
                Ok(Ok(results)) => {
                    let nil = Value::kinds(NIL);
                    found = Some(match found.take() {
                        None => results,
                        Some(before) => (0..before.len().max(results.len()))
                            .map(|at| {
                                let (a, b) = (before.get(at).unwrap_or(&nil), results.get(at).unwrap_or(&nil));
                                a.join(b, &mut Vec::new())
                            })
                            .collect(),
                    });
                }
                Ok(Err(error)) => _ = failure.get_or_insert(error),
                Err(outcome) => return outcome,
            }
        }
        match (found, failure) {
            (Some(results), None) => Outcome::Known(results),
            (Some(results), Some(failure)) => Outcome::MayFail(results, failure),
            (None, Some(failure)) => Outcome::Fails(failure),
            // One of the arguments can't be anything. Nobody comes here then.
            (None, None) => Outcome::Refused(Refusal::of(Condition::Inputs)),
        }
    }

    /// Lets the interpreter work. Gives the results, or the error, or else why there is no answer.
    fn run(&mut self, ask: &Ask, name: &[u8], args: &[&Input]) -> Result<Result<Vec<Value>, Failure>, Outcome> {
        let bounds = self.bounds;
        let limits = Limits { steps: bounds.steps, memory: bounds.memory, stress: false };
        let vm = self.vm.get_or_insert_with(|| Vm::closed(limits));
        let ready = &mut self.ready;
        // A mistake in the interpreter must not end the check, which can do without it.
        let result = catch_unwind(AssertUnwindSafe(|| {
            if vm.heap.used() > bounds.memory / 2 {
                vm.collect();
            }
            vm.begin(bounds.steps);
            let function = match ready.get(name) {
                Some(function) => function.clone(),
                None => {
                    let mut tables = Tables::default();
                    let function = prepare(vm, &ask.work, &mut tables).map(|function| (function, tables));
                    // What was compiled stays, so it has to be kept from being collected.
                    vm.pinned.extend(function.as_ref().map(|(function, _)| *function));
                    ready.insert(name.to_vec(), function.clone());
                    function
                }
            };
            let Some((function, mut tables)) = function else {
                return Err(Outcome::Refused(Refusal::of(Condition::Operation)));
            };
            let args: Vec<Luau> = args.iter().map(|arg| tables.put(vm, arg)).collect();
            vm.begin(bounds.steps);
            let result = vm.call(function, &args);
            if let Some(doubt) = vm.doubted() {
                return Err(Outcome::Doubted(doubt));
            }
            Ok(match result {
                Ok(results) => {
                    tables.share(vm, &results);
                    Ok(results.into_iter().map(|value| tables.read(vm, value, true)).collect())
                }
                Err(error) => {
                    let says = match error.value {
                        Luau::Str(id) => {
                            let text = String::from_utf8_lossy(vm.heap.bytes(id)).into_owned();
                            text.strip_prefix(&format!("{NAME}:1: ")).map(str::to_owned).unwrap_or(text)
                        }
                        _ => "an error without a message".into(),
                    };
                    // The source has only one line here, so the column is the place.
                    let at = error.traceback.first().map(|entry| entry.column - 1);
                    Err(match &ask.work {
                        Work::Foreign(one) => {
                            let line = at.and_then(|at| one.snippet.line(at));
                            Failure { says, at: None, there: line.map(|line| (one.snippet.script, line)) }
                        }
                        _ => Failure { says, at, there: None },
                    })
                }
            })
        }));
        match result {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(outcome)) => {
                // Nobody knows in what state it stopped.
                if matches!(outcome, Outcome::Doubted(Doubt::Steps | Doubt::Memory)) {
                    self.close();
                }
                Err(outcome)
            }
            Err(_) => {
                self.close();
                Err(Outcome::Refused(Refusal::of(Condition::Environment)))
            }
        }
    }
}

/// Whether every computer gives the same for this. A power has to be a whole number, and so has what it is made of.
fn is_exact(op: Operator, inputs: Option<&[Vec<Input>]>) -> bool {
    let (Operator::Two(BinOp::Pow), Some([base, exponent])) = (op, inputs) else { return true };
    let whole = |input: &Input| match input {
        Input::Number(number) if number.fract() == 0.0 => Some(number.abs()),
        // This fails, or it is a text, which the interpreter looks at.
        Input::Number(_) => None,
        _ => Some(1.0),
    };
    base.iter().all(|base| {
        exponent.iter().all(|exponent| match (whole(base), whole(exponent)) {
            (Some(base), Some(exponent)) => base <= 1.0 || base.log2() * exponent <= LARGEST_EXACT.log2() + 1.0,
            _ => false,
        })
    })
}

/// Makes the function that the interpreter calls.
fn prepare(vm: &mut Vm, work: &Work, kept: &mut Tables) -> Option<Luau> {
    let source = || Rc::new(Source { name: NAME.into(), lines: LineMap::new(b"") });
    match work {
        Work::Library(name) => {
            let mut value = Luau::Table(vm.globals);
            for part in name.split('.') {
                let key = vm.string_value(part.as_bytes());
                value = vm.index(value, key).ok()?;
            }
            matches!(value, Luau::Function(_)).then_some(value)
        }
        Work::Operator(op) => {
            let (locals, function) = operation(*op);
            compile(vm, &locals, &[], &[(None, &function)], source(), &[])
        }
        Work::Function(piece, locals, known) => {
            let known: Vec<Luau> = (*known)?.iter().map(|value| kept.put(vm, value)).collect();
            compile(vm, locals, &piece.known, &piece.functions, source(), &known)
        }
        Work::Foreign(one) => {
            let piece = Functions::new(&one.parsed.ast).piece(one.id)?;
            let known: Vec<Luau> = one.known.iter().map(|value| kept.put(vm, value)).collect();
            compile(vm, &one.parsed.ast.locals, &piece.known, &piece.functions, source(), &known)
        }
    }
}

fn compile(
    vm: &mut Vm,
    locals: &[Local],
    known: &[LocalId],
    functions: &[(Option<LocalId>, &Function)],
    source: Rc<Source>,
    values: &[Luau],
) -> Option<Luau> {
    let proto = compile_piece(locals, known, functions, source, &mut vm.heap).ok()?;
    let maker = vm.function_of(proto);
    vm.call_quietly(maker, values)
}

/// `function(a, b) return a + b end`, as the parser would have made it.
fn operation(op: Operator) -> (Vec<Local>, Function) {
    let span = Span::default();
    let local = |id: LocalId| Expr { kind: ExprKind::Local(id), span };
    let kind = match op {
        Operator::Two(op) => ExprKind::Binary(op, Box::new(local(0)), Box::new(local(1))),
        Operator::One(op) => ExprKind::Unary(op, Box::new(local(0))),
    };
    let count = if matches!(op, Operator::Two(_)) { 2 } else { 1 };
    let locals = (0..count).map(|_| Local {
        name: "value".into(),
        span,
        kind: LocalKind::Parameter,
        home: 1,
        writes: Vec::new(),
        reads: Vec::new(),
        captured: false,
    });
    let stats = vec![Stat { kind: StatKind::Return(vec![Expr { kind, span }]), span }];
    let function = Function {
        id: 1,
        name: None,
        params: (0..count).collect(),
        is_method: false,
        is_vararg: false,
        body: Block { stats, end: span },
        span,
    };
    (locals.collect(), function)
}

/// The tables that went in, and others of which somebody else can have the same one.
#[derive(Clone, Default)]
struct Tables {
    named: HashMap<Same, TableId>,
    all: HashSet<TableId>,
}

impl Tables {
    fn put(&mut self, vm: &mut Vm, input: &Input) -> Luau {
        match input {
            Input::Nil => Luau::Nil,
            Input::Bool(is) => Luau::Bool(*is),
            Input::Number(number) => Luau::Number(*number),
            Input::Text(text) => vm.string_value(text),
            Input::Table(same, fields) => {
                if let Some(id) = same.and_then(|same| self.named.get(&same)) {
                    return Luau::Table(*id);
                }
                let table = vm.heap.table(Table::default());
                for (key, value) in fields.iter() {
                    let key = match key {
                        Key::Text(text) => vm.string_value(text),
                        Key::Number(bits) => Luau::Number(f64::from_bits(*bits)),
                    };
                    let value = self.put(vm, value);
                    vm.raw_set(table, key, value);
                }
                vm.heap.tables.get_mut(table).readonly = true;
                self.all.insert(table);
                self.named.extend(same.map(|same| (same, table)));
                Luau::Table(table)
            }
        }
    }

    /// Finds the new tables that several ways lead to. Whoever changes one of them there changes it here too.
    fn share(&mut self, vm: &Vm, results: &[Luau]) {
        let mut seen = HashSet::new();
        let mut left = results.to_vec();
        while let Some(value) = left.pop() {
            let Luau::Table(id) = value else { continue };
            if !seen.insert(id) {
                self.all.insert(id);
                continue;
            }
            let table = vm.heap.tables.get(id);
            left.extend(table.array());
            left.extend(table.entries().iter().flat_map(|(key, value)| [*key, *value]));
        }
    }

    /// What is known about a result. Only a new table can have something more exact: whoever gets it is the only one
    /// who has it.
    fn read(&self, vm: &Vm, value: Luau, is_result: bool) -> Value {
        match value {
            Luau::Nil => Value::kinds(NIL),
            Luau::Bool(is) => Value::bool(is),
            Luau::Number(number) => Value::number(number),
            Luau::Str(id) => match vm.heap.bytes(id) {
                text if text.len() <= LONGEST => Value::text(text.into()),
                _ => Value::kinds(TEXT),
            },
            Luau::Table(id) => {
                let open = Value::kinds(TABLE);
                if !is_result || self.all.contains(&id) {
                    return open;
                }
                let mut shape = Shape::empty();
                let mut position = 0;
                while let Some((next, key, value)) = vm.heap.tables.get(id).entry_from(position) {
                    position = next;
                    let key = match key {
                        Luau::Str(id) => Key::Text(vm.heap.bytes(id).into()),
                        Luau::Number(number) => match Key::number(number) {
                            Some(key) => key,
                            None => return open,
                        },
                        _ => return open,
                    };
                    if shape.fields.len() >= FIELDS {
                        return open;
                    }
                    shape.set(key, self.read(vm, value, false));
                }
                Value::new(What::Fresh(shape.into()))
            }
            Luau::Function(_) => Value::kinds(FUNCTION),
            _ => Value::kinds(OTHER),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_on_the_lists_was_compared_with_official_luau() {
        assert!(ALLOWED.is_sorted(), "the list is searched, so it has to be sorted");
        let names = ALLOWED.iter().map(|(name, _)| *name).chain(OPERATIONS.iter().copied());
        let missing: Vec<&str> = names.filter(|name| !is_verified(name)).collect();
        assert_eq!(missing, [""; 0]);
    }

    /// The interpreter of a room has nothing but what is on the list, whatever somebody asks for.
    #[test]
    fn a_closed_interpreter_has_only_what_is_on_the_list() {
        let vm = Vm::closed(Limits::default());
        let mut found = Vec::new();
        let name = |vm: &Vm, key: Luau| match key {
            Luau::Str(id) => String::from_utf8_lossy(vm.heap.bytes(id)).into_owned(),
            _ => format!("{key:?}"),
        };
        for (key, value) in vm.heap.tables.get(vm.globals).entries() {
            match value {
                Luau::Table(id) => {
                    for (inner, value) in vm.heap.tables.get(*id).entries() {
                        if matches!(value, Luau::Function(_) | Luau::Table(_)) {
                            found.push(format!("{}.{}", name(&vm, *key), name(&vm, *inner)));
                        }
                    }
                }
                Luau::Function(_) => found.push(name(&vm, *key)),
                _ => {}
            }
        }
        found.sort_unstable();
        assert_eq!(found, ALLOWED.iter().map(|(name, _)| *name).collect::<Vec<_>>());
    }

    #[test]
    #[should_panic(expected = "a closed interpreter runs no scripts")]
    fn a_closed_interpreter_loads_nothing() {
        let _ = Vm::closed(Limits::default()).load(b"return 1", "script");
    }
}
