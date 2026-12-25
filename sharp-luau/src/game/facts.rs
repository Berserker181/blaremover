//! What is known about the scripts of a game: a small record of what each
//! function does. `follow` connects these records.

use std::sync::Arc;

use super::side::Side;
use super::util::{Map, Ordered, Set};

/// A position in a script's tokens. The first token is 1, and code may look a
/// few places before it.
pub type At = isize;
/// Names a place where a value is kept, or an event.
pub type Key = Arc<str>;

/// What a piece of code does for the values it is given, one bit for each.
pub type Facts = u16;
pub const FILTERS: Facts = 1;
pub const LIMITS: Facts = 1 << 1;
pub const GUARDS: Facts = 1 << 2;
pub const LOADS: Facts = 1 << 3;
pub const NUMBER: Facts = 1 << 4;
pub const CLOSE: Facts = 1 << 5;
pub const ADMIN: Facts = 1 << 6;
pub const PAID: Facts = 1 << 7;
pub const INSPECTS: Facts = 1 << 8;
pub const PAUSES: Facts = 1 << 9;
pub const WAITS: Facts = 1 << 10;
pub const OWNER: Facts = 1 << 11;

/// Which kind of harm a value can do. `Pick` is how the last ones travel.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Harm {
    Text,
    Amount,
    Hit,
    Item,
    Kick,
    Delete,
    Value,
    Pick,
}

/// The check that a value went without.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Need {
    Text,
    Limit,
    Sign,
    Object,
    Owner,
    /// Any harm that only other facts can excuse.
    Proof,
}

/// The checks that code makes on a value, one bit for each.
pub type Bits = u8;
pub const HAS_LIMIT: Bits = 1;
pub const HAS_SIGN: Bits = 1 << 1;
pub const IS_OBJECT: Bits = 1 << 2;
pub const HAS_OWNER: Bits = 1 << 3;
pub const IS_LISTED: Bits = 1 << 4;
/// The limit is certain, whatever `open` says.
pub const IS_CLOSED: Bits = 1 << 5;

#[derive(Clone, Default, Debug)]
pub struct Checks<'a> {
    pub bits: Bits,
    /// Functions out of a table that forget about this value.
    pub open: Option<Arc<Set<&'a str>>>,
}

impl Checks<'_> {
    pub fn covers(&self, need: Need) -> bool {
        covers(self.bits, need)
    }
}

pub fn covers(bits: Bits, need: Need) -> bool {
    let wanted = match need {
        Need::Limit => HAS_LIMIT,
        Need::Sign => HAS_SIGN,
        Need::Object => IS_OBJECT,
        Need::Owner => HAS_OWNER,
        Need::Text | Need::Proof => 0,
    };
    bits & wanted != 0
}

/// Whether something is text that a player typed.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Text {
    #[default]
    No,
    Maybe,
    Yes,
}

impl Text {
    pub fn or(self, other: Self) -> Self {
        if self == Self::No {
            other
        } else {
            self
        }
    }
}

/// A call, or a mention of a function that something else will call.
#[derive(Clone, Default, Debug)]
pub struct Call<'a> {
    pub name: &'a str,
    pub module: Option<&'a str>,
    pub receiver: Option<&'a str>,
    pub colon: bool,
    /// What check is probably missing, when only the name is known.
    pub guess: Option<Need>,
    pub money: bool,
    /// Names an event ("@PetRenamed").
    pub key: Option<Key>,
    /// How many arguments come before the values that the event carries.
    pub shift: At,
    pub line: u32,
    /// One function out of a table ("Moves[name].run(...)"), and the functions in that table.
    pub any: bool,
    pub options: Vec<Call<'a>>,
    /// The arguments written as plain text, because "Data.Set(player, 'motto', x)" stores a motto.
    pub strings: Vec<(At, &'a str)>,
    /// A value only survives this call if the function hands this argument back.
    pub argument: Option<At>,
    pub certain: bool,
}

pub type Calls<'a> = Vec<Arc<Call<'a>>>;

/// How a part of a table was filtered: certainly, or by one of these calls.
#[derive(Clone, Debug)]
pub enum How<'a> {
    Certain,
    By(Calls<'a>),
}
pub type Cleaned<'a> = Arc<Vec<(&'a str, How<'a>)>>;

/// Which file a record is in: the one being read, or one the game knows.
pub type FileId = u32;
pub const OWN: FileId = FileId::MAX;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Id {
    pub file: FileId,
    pub index: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Step {
    pub file: FileId,
    pub line: u32,
}

/// A place where a parameter does harm.
#[derive(Clone, Debug)]
pub struct End<'a> {
    pub harm: Harm,
    pub param: At,
    pub need: Need,
    pub line: u32,
    pub keyed: bool,
    /// Calls the value went through, because one of them may turn out to be a filter.
    pub through: Calls<'a>,
    /// Only a problem if the value is certainly text.
    pub maybe: bool,
    /// The parts of a table that end up here: action.name is "name", and "*" means all of it.
    pub fields: Vec<&'a str>,
}

/// A place where a parameter is handed to another function.
#[derive(Clone, Debug)]
pub struct Pass<'a> {
    pub call: Arc<Call<'a>>,
    pub argument: At,
    pub param: At,
    pub harm: Harm,
    pub line: u32,
    pub checks: Checks<'a>,
    pub through: Calls<'a>,
    pub certain: bool,
    pub fields: Vec<&'a str>,
    pub cleaned: Option<Cleaned<'a>>,
}

/// A place where a parameter is put away for later.
#[derive(Clone, Debug)]
pub struct Store<'a> {
    pub key: Key,
    /// Set when the key itself is a parameter, as in: profile[key] = value
    pub key_param: Option<At>,
    pub param: At,
    pub harm: Harm,
    pub line: u32,
    pub checks: Checks<'a>,
    pub through: Calls<'a>,
    pub unsure: bool,
    pub fields: Vec<&'a str>,
}

/// A place where something stored earlier is used again.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    pub line: u32,
    pub through: Calls<'a>,
    pub does: Does<'a>,
}

#[derive(Clone, Debug)]
pub enum Does<'a> {
    Harm { harm: Harm, need: Need, record: Option<usize> },
    Pass { call: Arc<Call<'a>>, argument: At, text: bool, certain: bool, amount: bool, checks: Checks<'a> },
    Return { key: Key },
}

/// What a function hands back of the things it was given.
#[derive(Clone, Default, Debug)]
pub struct Back<'a> {
    pub text: Text,
    pub amount: bool,
    pub done: Bits,
    pub stored: Vec<Key>,
    pub parts: Option<Vec<&'a str>>,
}

#[derive(Clone, Default, Debug)]
pub struct Record<'a> {
    pub name: Option<&'a str>,
    pub owner: Option<&'a str>,
    pub params: Vec<&'a str>,
    pub line: u32,
    pub method: bool,
    /// Which parameter is "...".
    pub rest: Option<At>,
    pub own: Facts,
    pub calls: Calls<'a>,
    pub ends: Vec<End<'a>>,
    pub passes: Vec<Pass<'a>>,
    pub stores: Vec<Store<'a>>,
    /// Parameters that it will run whenever a player's message arrives.
    pub registers: Vec<At>,
    /// Where a filter hands back the raw text after all.
    pub leak_line: Option<u32>,
    /// Where it starts a loop that nobody can stop.
    pub stack_line: Option<u32>,
    /// Where it uses a DataStore without catching errors.
    pub raw_line: Option<u32>,
    /// Where it saves something in a DataStore.
    pub save_line: Option<u32>,
    pub weak_close: Calls<'a>,
    pub weak_paid: Calls<'a>,
    pub slice: bool,
    pub back: Vec<(At, Back<'a>)>,
    pub gives: bool,
}

impl<'a> Record<'a> {
    pub fn back(&self, param: At) -> Option<&Back<'a>> {
        self.back.iter().find(|(at, _)| *at == param).map(|(_, back)| back)
    }
}

/// A function that runs when an event fires, in this script or another one.
#[derive(Clone, Debug)]
pub enum Listener<'a> {
    Here(usize),
    There(Arc<Call<'a>>),
}

/// What one script does. The last record is the code outside every function.
#[derive(Clone, Default, Debug)]
pub struct File<'a> {
    pub module: Option<&'a str>,
    /// Which of the game's scripts it is.
    pub script: usize,
    pub records: Vec<Record<'a>>,
    pub siblings: Map<&'a str, usize>,
    pub requires: Set<&'a str>,
    pub extends: Vec<&'a str>,
    /// Parts of an action that this script filters, and whether it changes or watches a store.
    pub cleans: Vec<(&'a str, How<'a>)>,
    pub reduces: bool,
    pub watches: bool,
    pub listeners: Ordered<Key, Vec<Listener<'a>>>,
    pub readers: Ordered<Key, Vec<Arc<Reader<'a>>>>,
    /// The function that the script gives back when it is required, if that is all it gives.
    pub whole: Option<usize>,
    pub hears_players: bool,
    pub limited: bool,
    /// Where the script runs, if that is known.
    pub side: Side,
}

/// Something that runs before the handlers of a router, or that is given to a helper.
#[derive(Clone, Debug)]
pub struct Given<'a> {
    pub file: FileId,
    /// The function that it is given to, unless that is pcall.
    pub to: Option<Arc<Call<'a>>>,
    pub what: Listener<'a>,
}

/// A script that loads commands in a loop and runs them for players.
#[derive(Clone, Default, Debug)]
pub struct Dispatch<'a> {
    pub names: Set<&'a str>,
    pub any: bool,
    pub limited: bool,
    /// How it checks who may run a command: always, or only if the command has this field.
    pub checked: bool,
    pub field: Option<&'a str>,
}

/// Everything that is known about the game.
#[derive(Default)]
pub struct Game<'a> {
    pub files: Vec<File<'a>>,
    pub by_name: Map<&'a str, Vec<Id>>,
    pub by_module: Map<&'a str, Ordered<&'a str, Vec<Id>>>,
    pub modules: Map<&'a str, Vec<FileId>>,
    pub lower_names: Map<String, &'a str>,
    pub listeners: Map<Key, Vec<(FileId, Listener<'a>)>>,
    pub readers: Map<Key, Vec<(FileId, Arc<Reader<'a>>)>>,
    /// Names of functions that something runs inside pcall.
    pub protected: Set<&'a str>,
    /// Functions that run inside pcall, by module and line.
    pub safe: Set<(Option<&'a str>, u32)>,
    pub handed: Vec<Given<'a>>,
    pub before: Map<&'a str, Vec<Given<'a>>>,
    /// Names of value objects that hold an asset number.
    pub numbers: Set<&'a str>,
    pub registrars: Set<&'a str>,
    pub required: Set<&'a str>,
    pub dispatch: Dispatch<'a>,
    pub children: Map<&'a str, Vec<FileId>>,
    pub reducers: Vec<Id>,
    pub cleaned: Ordered<&'a str, (FileId, How<'a>)>,
    pub closes: bool,
    pub leaves: bool,
    pub links: super::links::Links<'a>,
    pub known: super::known::Known,
}
