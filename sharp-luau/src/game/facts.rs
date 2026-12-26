//! What is known about the scripts of a game: a small record of what each
//! function does. `follow` connects these records.

use std::sync::Arc;

use super::links::Typed;
use super::side::Side;
use super::util::{Map, Ordered, Set};
use crate::picture::Root;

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
/// It can stop with an error, or calls whatever it is given. So nobody can say that it always comes back at once.
pub const OPEN: Facts = 1 << 12;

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
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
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

#[derive(Clone, Default, Debug, PartialEq)]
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
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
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

/// Which of the modules with one name is meant.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Which {
    /// Only the name is known.
    #[default]
    ByName,
    /// The script with this number.
    Is(u32),
    /// The way to it leads to a place where no script is.
    Nowhere,
}

impl Which {
    /// Whether both can mean the same module, if they have the same name.
    pub fn meets(self, other: Self) -> bool {
        self == other || matches!((self, other), (Self::ByName, Self::Is(_)) | (Self::Is(_), Self::ByName))
    }
}

/// A module as a script means it, or something that is taken out of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Target<'a> {
    pub name: &'a str,
    pub which: Which,
    /// The way on from there: the "Shop" of `All.Shop`, and the "new" of `Shop.new()`. Unused ones are empty.
    ways: [&'a str; 2],
    /// Whether these are functions that make it.
    makes: [bool; 2],
}

impl<'a> Target<'a> {
    pub fn by_name(name: &'a str) -> Self {
        Self { name, which: Which::ByName, ways: [""; 2], makes: [false; 2] }
    }
    pub fn of(name: &'a str, which: Which) -> Self {
        Self { which, ..Self::by_name(name) }
    }
    /// One step further, if that isn't too far.
    fn then(self, way: &'a str, makes: bool) -> Option<Self> {
        let at = self.ways.iter().position(|way| way.is_empty())?;
        let mut next = self;
        (next.ways[at], next.makes[at]) = (way, makes);
        Some(next)
    }
    /// What is in this field.
    pub fn field(self, name: &'a str) -> Option<Self> {
        self.then(name, false)
    }
    /// What this function gives.
    pub fn made_by(self, function: &'a str) -> Option<Self> {
        self.then(function, true)
    }
    /// The steps to it from the module, each with whether it is a function that makes it.
    pub fn steps(&self) -> impl Iterator<Item = (&'a str, bool)> {
        self.ways.into_iter().zip(self.makes).filter(|(way, _)| !way.is_empty())
    }
    /// Only the module.
    pub fn itself(self) -> Self {
        Self::of(self.name, self.which)
    }
    /// Something that a function made, and not a part of the module.
    pub fn is_made(&self) -> bool {
        self.makes[0] || self.makes[1]
    }
    pub fn is_whole(&self) -> bool {
        self.ways[0].is_empty()
    }
    /// The word that says the most about it.
    pub fn word(&self) -> &'a str {
        self.steps().filter(|(_, makes)| !makes).last().map_or(self.name, |(way, _)| way)
    }
}

/// Which function of the same script a name stands for, when nothing stands in front of it.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Hash)]
pub enum Own {
    /// The last one with that name, if there is one.
    #[default]
    Last,
    /// There are more with that name, and it is this one of them, counted from 0. It isn't the place in the list of all
    /// functions, because that changes whenever somebody adds one above.
    Nth(u32),
    /// None of them: a parameter, for example, can have the name of a function.
    Other,
}

/// A call, or a mention of a function that something else will call.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Call<'a> {
    pub name: &'a str,
    pub module: Option<Target<'a>>,
    pub receiver: Option<&'a str>,
    pub colon: bool,
    pub own: Own,
    /// What the script itself says about where the function comes from.
    pub root: Root,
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

/// A function that got a text as this argument.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked<'a> {
    pub call: Arc<Call<'a>>,
    pub argument: At,
    /// What it gave is used here, and not the text. Otherwise it said yes to the text.
    pub is_result: bool,
}
/// Nothing that the player typed is in a value, if in each of the lists one of the functions only says yes to names that
/// the game knows, or doesn't hand back what it was given.
/// With no lists, that is certain. See [`crate::proofs`].
pub type Proven<'a> = Arc<Vec<Vec<Asked<'a>>>>;

/// How a part of a table was filtered: certainly, or by one of these calls.
#[derive(Clone, Debug, PartialEq)]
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
#[derive(Clone, Debug, PartialEq)]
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
    pub proven: Option<Proven<'a>>,
    /// The parts of a table that end up here: action.name is "name", and "*" means all of it.
    pub fields: Vec<&'a str>,
}

/// A place where a parameter is handed to another function.
#[derive(Clone, Debug, PartialEq)]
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
    pub proven: Option<Proven<'a>>,
}

/// A place where a parameter is put away for later.
#[derive(Clone, Debug, PartialEq)]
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
    pub proven: Option<Proven<'a>>,
}

/// A place where something stored earlier is used again.
#[derive(Clone, Debug, PartialEq)]
pub struct Reader<'a> {
    pub line: u32,
    pub through: Calls<'a>,
    pub does: Does<'a>,
    pub proven: Option<Proven<'a>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Does<'a> {
    Harm { harm: Harm, need: Need, record: Option<usize> },
    Pass { call: Arc<Call<'a>>, argument: At, text: bool, certain: bool, amount: bool, checks: Checks<'a> },
    Return { key: Key },
}

/// What a function hands back of the things it was given.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Back<'a> {
    pub text: Text,
    pub amount: bool,
    pub done: Bits,
    pub stored: Vec<Key>,
    pub parts: Option<Vec<&'a str>>,
}

#[derive(Clone, Default, Debug, PartialEq)]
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
    /// Parameters that are one of the names that the game knows if the function says yes.
    pub accepts: Vec<(At, Proven<'a>)>,
    /// Parameters whose text can be in anything that it gives back, one bit for each.
    pub returns: u64,
    /// It always gives back nothing or something that it has just made.
    pub makes: bool,
    /// Parameters with a type of another script. The rest is known when the record is made.
    pub typed: Vec<(At, Typed<'a>)>,
}

impl<'a> File<'a> {
    /// The function of this script that a name stands for.
    pub fn sibling(&self, name: &str, own: Own) -> Option<usize> {
        match own {
            Own::Last => self.siblings.get(name).copied(),
            Own::Nth(number) => {
                let at = self.twins.binary_search_by_key(&(name, number), |(name, _)| *name).ok()?;
                Some(self.twins[at].1)
            }
            Own::Other => None,
        }
    }
}

impl<'a> Record<'a> {
    pub fn back(&self, param: At) -> Option<&Back<'a>> {
        self.back.iter().find(|(at, _)| *at == param).map(|(_, back)| back)
    }
}

/// A function that runs when an event fires, in this script or another one.
#[derive(Clone, Debug, PartialEq)]
pub enum Listener<'a> {
    Here(usize),
    There(Arc<Call<'a>>),
}

/// The modules that a script requires, sorted by their names.
#[derive(Clone, Default, Debug, PartialEq, Hash)]
pub struct Requires<'a>(pub Vec<Target<'a>>);

impl<'a> Requires<'a> {
    pub fn add(&mut self, target: Target<'a>) {
        if let Err(place) = self.0.binary_search(&target) {
            self.0.insert(place, target);
        }
    }
    /// Those with this name.
    pub fn of(&self, name: &str) -> &[Target<'a>] {
        let first = self.0.partition_point(|target| target.name < name);
        let count = self.0[first..].iter().take_while(|target| target.name == name).count();
        &self.0[first..first + count]
    }
    pub fn has(&self, name: &str, which: Which) -> bool {
        self.of(name).iter().any(|target| target.which.meets(which))
    }
    pub fn shares_one(&self, other: &Self) -> bool {
        let (few, many) = if self.0.len() < other.0.len() { (self, other) } else { (other, self) };
        few.0.iter().any(|target| many.has(target.name, target.which))
    }
}

/// What one script does. The last record is the code outside every function.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct File<'a> {
    pub module: Option<&'a str>,
    /// Its own one, which it keeps while others come and go.
    pub number: u32,
    /// Where it is in the list of the game's scripts. Only set while the script itself is checked.
    pub script: usize,
    pub records: Vec<Record<'a>>,
    /// The last function with each name.
    pub siblings: Map<&'a str, usize>,
    /// The functions that share their name with others, in order: the name with which of them it is, and the function.
    pub twins: Vec<((&'a str, u32), usize)>,
    pub requires: Requires<'a>,
    pub extends: Vec<Target<'a>>,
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
#[derive(Clone, Debug, PartialEq)]
pub struct Given<'a> {
    /// The function that it is given to, unless that is pcall.
    pub to: Option<Arc<Call<'a>>>,
    pub what: Listener<'a>,
}

/// A script that loads commands in a loop and runs them for players.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Dispatch<'a> {
    pub names: Set<&'a str>,
    pub any: bool,
    pub limited: bool,
    /// How it checks who may run a command: always, or only if the command has this field.
    pub checked: bool,
    pub field: Option<&'a str>,
}
