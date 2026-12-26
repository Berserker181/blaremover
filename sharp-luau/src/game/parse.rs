//! Reads one script: its functions, its names, and simple facts about them.

use std::cell::RefCell;
use std::sync::Arc;

use super::facts::{self, Asked, At, Call, File, Key, Listener, Need, Own, Proven, Record, Target, Which};
use super::links::Typed;
use super::places::Aims;
use super::token::{tokenize, Kind, Token};
use super::util::{self, has_any, is_money, is_player_name, starts_can, starts_has, Map, Set, Words};
use crate::budget::{self, Steps};
use crate::diag::Span;
use crate::effects;
use crate::paths::Paths;
use crate::picture::{Elsewhere, Picture, Root, Sort, Why};
use crate::proofs::{Atom, Proof, Proofs};
use crate::remotes::Remotes;

/// The first and last token of a value.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub first: At,
    pub last: At,
}

/// A name somewhere in the code. The same word can stand for two variables, which are two names then.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Name<'a> {
    pub text: &'a str,
    /// One more than the number of the local variable, or 0 for anything else: a field, a global, or a script with a
    /// mistake, of which nobody knows what belongs to what.
    pub(super) variable: u32,
}

/// Something about names. Whoever asks about a local variable only hears what is known about that very variable. For
/// everything else the word decides, and the last one of them counts.
pub struct Names<'a, V> {
    words: Map<&'a str, V>,
    variables: Map<u32, V>,
}

impl<V> Default for Names<'_, V> {
    fn default() -> Self {
        Self { words: Map::default(), variables: Map::default() }
    }
}

impl<'a> Name<'a> {
    /// A word that isn't in the code, or of which only the word matters.
    pub fn word(text: &'a str) -> Self {
        Self { text, variable: 0 }
    }
}

impl<'a, V: Clone> Names<'a, V> {
    fn insert(&mut self, name: Name<'a>, value: V) {
        if name.variable > 0 {
            self.variables.insert(name.variable, value.clone());
        }
        self.words.insert(name.text, value);
    }
    fn remove(&mut self, name: Name<'a>) {
        self.variables.remove(&name.variable);
        self.words.remove(name.text);
    }
    /// Changes what is known, starting with nothing.
    fn change(&mut self, name: Name<'a>, change: impl Fn(&mut V))
    where
        V: Default,
    {
        if name.variable > 0 {
            change(self.variables.entry(name.variable).or_default());
        }
        change(self.words.entry(name.text).or_default());
    }
    fn filter_map<T>(&self, find: impl Fn(&V) -> Option<T>) -> Names<'a, T> {
        Names {
            words: self.words.iter().filter_map(|(word, value)| Some((*word, find(value)?))).collect(),
            variables: self.variables.iter().filter_map(|(number, value)| Some((*number, find(value)?))).collect(),
        }
    }
    pub fn get(&self, name: Name) -> Option<&V> {
        if name.variable > 0 {
            self.variables.get(&name.variable)
        } else {
            self.words.get(name.text)
        }
    }
    pub fn contains(&self, name: Name) -> bool {
        self.get(name).is_some()
    }
    /// What is known about anything with this name.
    pub fn of_word(&self, word: &str) -> Option<&V> {
        self.words.get(word)
    }
}

pub struct Func<'a> {
    pub name: Option<&'a str>,
    pub owner: Option<&'a str>,
    pub method: bool,
    pub params: Vec<&'a str>,
    /// The same, and which variables they are.
    pub names: Vec<Name<'a>>,
    /// What the type of each parameter says.
    pub sorts: Vec<Sort>,
    /// The word "function", the first token after the parameters, and "end".
    pub start: At,
    pub first: At,
    pub last: At,
    pub line: u32,
}

impl<'a> Func<'a> {
    /// The name of a parameter, counted from 1, or "".
    pub fn param(&self, number: At) -> &'a str {
        usize::try_from(number - 1).ok().and_then(|at| self.params.get(at)).copied().unwrap_or("")
    }
    pub fn param_name(&self, number: At) -> Name<'a> {
        usize::try_from(number - 1).ok().and_then(|at| self.names.get(at)).copied().unwrap_or(Name::word(""))
    }
    pub fn has_param(&self, name: Name) -> Option<At> {
        self.names.iter().position(|param| *param == name).map(|at| at as At + 1)
    }
    pub fn holds(&self, index: At) -> bool {
        index >= self.first && index <= self.last
    }
}

/// A function that is given to another one, such as retry(3, load).
pub struct Handed {
    /// The function that gets it.
    pub index: At,
    pub range: Range,
    /// How many arguments there are.
    pub count: usize,
    /// The function that is given, unless it is in another script.
    pub func: Option<usize>,
}

pub struct Parsed<'a> {
    pub source: &'a str,
    pub module: Option<&'a str>,
    aims: Aims<'a>,
    /// Its code was left out, because nobody writes code like that and it would take for ever.
    pub too_deep: bool,
    steps: Steps,
    tokens: Vec<Token<'a>>,
    words: Vec<Words>,
    ends: Vec<u32>,
    opens: Vec<u32>,
    in_table: Vec<bool>,
    in_function: Vec<bool>,
    /// For what is right inside "Shop = { ... }", where the word "Shop" is.
    owner_at: Map<At, At>,
    pub mentions: Set<&'a str>,
    /// The functions in order. The last one stands for the code outside every function.
    pub functions: Vec<Func<'a>>,
    function_at: Vec<u32>,
    /// For each function, the closest one before it that ends later, as one more than its number, or 0.
    longer: Vec<u32>,
    /// The first token of every function, in order.
    firsts: Vec<At>,
    /// The functions of each table, in order.
    owned: Map<&'a str, Vec<usize>>,
    /// For each token, which name it is if it is a local variable. Nothing for a script with a mistake.
    variables: Vec<u32>,
    /// The paths through each function. Nothing for a script with a mistake.
    pub flow: Arc<Paths>,
    pub proofs: Arc<Proofs>,
    pub remotes: Arc<Remotes>,
    /// The places of types, which aren't among the tokens.
    types: Arc<[Span]>,
    /// The types of other scripts, for [`Sort::Elsewhere`].
    elsewhere: Arc<[Elsewhere]>,
    /// The types that it exports.
    pub exports: Vec<(Arc<str>, Sort)>,
    /// For each token that is called or a variable, where it comes from.
    roots: Vec<Root>,
    function_named: Names<'a, usize>,
    /// For each function that shares its name with others, which of them it is.
    which: Map<usize, u32>,
    /// Which function each "return" belongs to.
    pub returns_from: Map<At, usize>,
    pub return_at: Option<At>,
    /// What "local x = a.b.C" is really called.
    pub paths: Names<'a, &'a str>,
    /// Which module each "local X = require(...)" name stands for, and which one made each object.
    pub aliases: Names<'a, Target<'a>>,
    made_by: Names<'a, Target<'a>>,
    /// The names of what is taken out of a module: "local Shop = All.Shop".
    taken: Names<'a, Target<'a>>,
    pub loop_names: Names<'a, ()>,
    /// "for name, handler in handlers do": both names stand for everything in that table.
    pub loop_table: Names<'a, Name<'a>>,
    pub top_locals: Names<'a, ()>,
    /// Names of tables that values are put into.
    pub fills: Names<'a, ()>,
    pub assigned: Names<'a, Range>,
    /// "local move = Moves[name]" and "routes = { Buy = Shop.buy }": which table a function comes out of.
    pub picked_from: Names<'a, Name<'a>>,
    pub refs: Names<'a, Vec<At>>,
    /// The modules that are loaded right away, and where.
    pub loads: Vec<(Target<'a>, u32)>,
    /// Names for a part of a module or for what one of its functions gives, as in: require(Data).client
    pub parts: Names<'a, ()>,
    pub loads_in_loop: bool,
    /// Short names for a player's stats: "local c = player.leaderstats.Coins".
    money_names: Names<'a, ()>,
    calls: RefCell<Vec<Option<Arc<Call<'a>>>>>,
}

fn keeps_text(name: &str) -> bool {
    matches!(
        name,
        "tostring"
            | "format"
            | "select"
            | "unpack"
            | "pack"
            | "sub"
            | "gsub"
            | "upper"
            | "lower"
            | "concat"
            | "pcall"
            | "split"
            | "match"
            | "remove"
            | "clone"
            | "pairs"
            | "ipairs"
            | "setmetatable"
    )
}
pub fn is_clock(name: &str) -> bool {
    matches!(name, "clock" | "tick" | "time" | "GetServerTimeNow")
}
pub fn is_connect(name: &str) -> bool {
    matches!(name, "Connect" | "Once" | "connect" | "ConnectParallel")
}
pub fn is_store_call(name: &str) -> bool {
    matches!(name, "GetAsync" | "SetAsync" | "UpdateAsync" | "IncrementAsync" | "RemoveAsync" | "GetSortedAsync")
}
pub fn is_frame_event(name: &str) -> bool {
    matches!(
        name,
        "Heartbeat" | "Stepped" | "RenderStepped" | "PreSimulation" | "PostSimulation" | "PreRender" | "PreAnimation"
    )
}
/// Words and symbols that must be followed by a value.
fn before_value(code: &str) -> bool {
    matches!(
        code,
        "=" | "("
            | ","
            | "{"
            | "["
            | "+"
            | "-"
            | "*"
            | "/"
            | "//"
            | "%"
            | "^"
            | ".."
            | "=="
            | "~="
            | "<"
            | ">"
            | "<="
            | ">="
            | "+="
            | "-="
            | "*="
            | "/="
            | "//="
            | "%="
            | "^="
            | "..="
            | "return"
            | "and"
            | "or"
            | "not"
            | "#"
    )
}
pub fn not_operand(name: &str) -> bool {
    matches!(
        name,
        "then" | "else" | "elseif" | "and" | "or" | "not" | "if" | "return" | "in" | "do" | "local" | "function"
    )
}
fn is_opener(code: &str) -> bool {
    matches!(code, "(" | "[" | "{")
}
fn is_closer(code: &str) -> bool {
    matches!(code, ")" | "]" | "}")
}

/// Leaves out everything that only says something about types.
fn without<'a>(mut all: Vec<Token<'a>>, types: &[Span]) -> Vec<Token<'a>> {
    let mut left = types.iter().peekable();
    if !types.is_empty() {
        all.retain(|token| {
            let at = token.start() as u32;
            while left.next_if(|place| place.end <= at).is_some() {}
            left.peek().is_none_or(|place| at < place.start)
        });
    }
    all
}

/// The same for a script with a mistake, by the look of it: "local a: Type = value :: Type" and "for a: Type in". The
/// types of a function's parameters stay, because they tell what a player can send.
fn without_types(all: Vec<Token<'_>>) -> Vec<Token<'_>> {
    let symbol = |index: usize| -> &str {
        match all.get(index) {
            Some(token) if token.kind != Kind::Text => token.value,
            _ => "",
        }
    };
    // First token after the type that starts at `index`.
    let type_end = |mut index: usize| -> usize {
        while index < all.len() {
            let value = symbol(index);
            if value == "|" || value == "&" {
                index += 1;
                continue;
            }
            let mut opener = if value == "typeof" { index + 1 } else { index };
            if is_opener(symbol(opener)) {
                let mut depth = 0;
                loop {
                    let inner = symbol(opener);
                    depth += i32::from(is_opener(inner)) - i32::from(is_closer(inner));
                    opener += 1;
                    if depth == 0 || opener >= all.len() {
                        break;
                    }
                }
                index = opener;
            } else if all[index].kind == Kind::Symbol && value != "..." {
                return index;
            } else {
                index += 1;
                while symbol(index) == "." {
                    index += 2;
                }
            }
            if symbol(index) == "<" {
                let mut depth = 0;
                loop {
                    depth += i32::from(symbol(index) == "<") - i32::from(symbol(index) == ">");
                    index += 1;
                    if depth == 0 || index >= all.len() {
                        break;
                    }
                }
            }
            while symbol(index) == "?" {
                index += 1;
            }
            match symbol(index) {
                "->" => index += 1,
                "|" | "&" => {}
                _ => return index,
            }
        }
        index
    };
    let mut kept = Vec::with_capacity(all.len());
    let (mut index, mut declares) = (0, false);
    while index < all.len() {
        let (token, value) = (all[index], symbol(index));
        if value == "::" || declares && value == ":" {
            index = type_end(index + 1);
            continue;
        }
        let before = if index > 0 { symbol(index - 1) } else { "" };
        if token.kind == Kind::Name && (value == "local" || value == "for") {
            declares = symbol(index + 1) != "function";
        } else if declares
            && value != ","
            && (token.kind != Kind::Name || value == "in" || !matches!(before, "local" | "for" | ","))
        {
            declares = false;
        }
        kept.push(token);
        index += 1;
    }
    kept
}

/// For each token, counted from 1, one more than the number of the local variable that it is, or 0.
fn variables_of(tokens: &[Token], picture: &Picture) -> Vec<u32> {
    if picture.mentions.is_empty() {
        return Vec::new();
    }
    let mut variables = vec![0; tokens.len() + 1];
    let mut mentions = picture.mentions.iter().peekable();
    for (token, variable) in tokens.iter().zip(&mut variables[1..]) {
        // A name inside a type isn't among the tokens.
        while mentions.next_if(|mention| (mention.at as usize) < token.start()).is_some() {}
        if let Some(mention) = mentions.next_if(|mention| mention.at as usize == token.start()) {
            *variable = mention.variable + 1;
        }
    }
    variables
}

/// The part of a path after its last "/".
fn after_slash(path: &str) -> Option<&str> {
    path.rsplit('/').next().filter(|name| !name.is_empty())
}

struct Blocks {
    ends: Vec<u32>,
    opens: Vec<u32>,
    in_table: Vec<bool>,
    owner_at: Map<At, At>,
    /// The most blocks and brackets that are open at the same time.
    depth: usize,
}

/// Code by people stays far below this. A hack could go above it to keep the checker busy.
const DEEPEST: usize = 100;

/// Matches every block and bracket with its end, in one pass.
fn match_blocks<'a>(tokens: &[Token<'a>]) -> Blocks {
    struct Frame<'a> {
        index: usize,
        kind: &'a str,
        values: u32,
        owner: Option<At>,
    }
    let size = tokens.len() + 1;
    let mut blocks = Blocks {
        ends: vec![0; size],
        opens: vec![0; size],
        in_table: vec![false; size],
        owner_at: Map::default(),
        depth: 0,
    };
    let code = |index: usize| match index.checked_sub(1).and_then(|at| tokens.get(at)) {
        Some(token) if token.kind != Kind::Text => token.value,
        _ => "",
    };
    let is_name = |index: usize| index > 0 && tokens.get(index - 1).is_some_and(|token| token.kind == Kind::Name);
    let mut stack = vec![Frame { index: 0, kind: "file", values: 0, owner: None }];
    let mut value_if = Set::default();
    for index in 1..size {
        let value = code(index);
        blocks.depth = blocks.depth.max(stack.len());
        let last = stack.len() - 1;
        let frame = &mut stack[last];
        blocks.in_table[index] = frame.kind == "{";
        if let ("{", Some(owner)) = (frame.kind, frame.owner) {
            blocks.owner_at.insert(index as At, owner);
        }
        let previous = code(index - 1);
        let mut close = None;
        match value {
            "(" | "[" | "{" => {
                let is_owned = value == "{" && previous == "=" && is_name(index.saturating_sub(2));
                let owner = is_owned.then(|| index as At - 2);
                stack.push(Frame { index, kind: value, values: 0, owner });
            }
            ")" => close = Some("("),
            "]" => close = Some("["),
            "}" => close = Some("{"),
            _ if is_name(index) && previous != "." && previous != ":" => match value {
                "function" | "do" | "repeat" => stack.push(Frame { index, kind: "block", values: 0, owner: None }),
                "if" => {
                    // "x = if a then b else c" is a value and has no "end".
                    if before_value(previous) || value_if.contains(&index) || previous == "then" && frame.values > 0 {
                        frame.values += 1;
                    } else {
                        stack.push(Frame { index, kind: "block", values: 0, owner: None });
                    }
                }
                "else" if frame.values > 0 => {
                    frame.values -= 1;
                    value_if.insert(index + 1);
                }
                "end" | "until" => close = Some("block"),
                _ => {}
            },
            _ => {}
        }
        if let Some(kind) = close {
            // Ignore an end that matches nothing, so broken code can't derail the rest.
            if let Some(depth) = stack.iter().rposition(|frame| frame.kind == kind) {
                blocks.ends[stack[depth].index] = index as u32;
                blocks.opens[index] = stack[depth].index as u32;
                stack.truncate(depth);
            }
        }
    }
    blocks
}

impl<'a> Parsed<'a> {
    pub fn size(&self) -> At {
        self.tokens.len() as At
    }
    pub fn token(&self, index: At) -> Option<&Token<'a>> {
        usize::try_from(index - 1).ok().and_then(|at| self.tokens.get(at))
    }
    /// The name or symbol at `index`. Strings are never treated as code, so they give "".
    #[inline]
    pub fn code(&self, index: At) -> &'a str {
        // Everything that walks through code comes by here.
        self.steps.tick();
        match self.token(index) {
            Some(token) if token.kind != Kind::Text => token.value,
            _ => "",
        }
    }
    /// The text of any token.
    pub fn value(&self, index: At) -> &'a str {
        self.token(index).map_or("", |token| token.value)
    }
    #[inline]
    pub fn is_name(&self, index: At) -> bool {
        self.kind(index) == Some(Kind::Name)
    }
    #[inline]
    pub fn kind(&self, index: At) -> Option<Kind> {
        self.token(index).map(|token| token.kind)
    }
    /// The token as text, if it is a string.
    pub fn text(&self, index: At) -> Option<&'a str> {
        self.token(index).filter(|token| token.kind == Kind::Text).map(|token| token.value)
    }
    /// Where a token starts, in bytes.
    pub fn place_of(&self, index: At) -> u32 {
        self.token(index).map_or(self.source.len(), Token::start) as u32
    }
    /// The last token that begins before a place, given in bytes.
    pub fn last_before(&self, at: u32) -> At {
        self.tokens.partition_point(|token| token.start() < at as usize) as At
    }
    pub fn line(&self, index: At) -> u32 {
        self.token(index).map_or(0, |token| token.line)
    }
    /// Does the name at `index` have a word of this list?
    #[inline]
    pub fn has(&self, index: At, list: Words) -> bool {
        usize::try_from(index - 1).ok().and_then(|at| self.words.get(at)).is_some_and(|words| words & list != 0)
    }
    /// Does what is at `index` belong to a path, as in a.name or a:name?
    pub fn is_part(&self, index: At) -> bool {
        matches!(self.code(index - 1), "." | ":")
    }
    /// The end of the block or bracket that starts at `index`.
    pub fn end_of(&self, index: At) -> At {
        match usize::try_from(index).ok().and_then(|at| self.ends.get(at)) {
            Some(end) if *end > 0 => *end as At,
            _ => self.size(),
        }
    }
    /// The start of the block or bracket that ends at `index`.
    pub fn open_of(&self, index: At) -> Option<At> {
        usize::try_from(index).ok().and_then(|at| self.opens.get(at)).filter(|open| **open > 0).map(|open| *open as At)
    }
    pub fn in_table(&self, index: At) -> bool {
        usize::try_from(index).is_ok_and(|at| self.in_table.get(at) == Some(&true))
    }
    pub fn in_function(&self, index: At) -> bool {
        usize::try_from(index).is_ok_and(|at| self.in_function.get(at) == Some(&true))
    }
    /// The function whose word "function" is at `index`.
    #[inline]
    pub fn function_at(&self, index: At) -> Option<usize> {
        let at = usize::try_from(index).ok()?;
        self.function_at.get(at).filter(|func| **func > 0).map(|func| *func as usize - 1)
    }
    /// The word at `index`, and which variable it is.
    #[inline]
    pub fn name(&self, index: At) -> Name<'a> {
        let variable = usize::try_from(index).ok().and_then(|at| self.variables.get(at)).copied().unwrap_or(0);
        Name { text: self.code(index), variable }
    }
    /// The function that the name at `index` stands for.
    pub fn function_of(&self, index: At) -> Option<usize> {
        self.function_named.get(self.name(index)).copied()
    }
    /// Any function with this name.
    pub fn function_named(&self, word: &str) -> Option<usize> {
        self.function_named.of_word(word).copied()
    }
    /// The function written at `index`, or the one that the name there stands for.
    pub fn function_here(&self, index: At) -> Option<usize> {
        self.function_at(index).or_else(|| self.function_of(index))
    }
    pub fn main(&self) -> usize {
        self.functions.len() - 1
    }
    /// The functions, without the code outside them.
    pub fn real_functions(&self) -> &[Func<'a>] {
        &self.functions[..self.main()]
    }
    /// The name of a parameter in a range that is one token.
    pub fn single(&self, range: Range) -> &'a str {
        if range.first == range.last {
            self.code(range.first)
        } else {
            ""
        }
    }

    pub fn single_name(&self, range: Range) -> Name<'a> {
        if range.first == range.last {
            self.name(range.first)
        } else {
            Name::word("")
        }
    }

    /// The token that a place in the text belongs to.
    pub fn index_of(&self, at: u32) -> Option<At> {
        let at = at as usize;
        let found = self.tokens.partition_point(|token| token.end() <= at);
        self.tokens.get(found).filter(|token| token.start() <= at)?;
        At::try_from(found + 1).ok()
    }

    /// Where a token ends in the text, or the type right behind it.
    pub fn end_with_type(&self, index: At) -> usize {
        let end = self.token(index).map_or(0, Token::end);
        let next = self.token(index + 1).map_or(self.source.len(), Token::start);
        let types = self.types.iter().map(|place| (place.start as usize, place.end as usize));
        types.filter(|(from, to)| *from >= end && *to <= next).map(|(_, to)| to).max().unwrap_or(end)
    }

    /// The module that a range stands for, if it is just a name for one.
    pub fn alias_of(&self, range: Range) -> Option<Target<'a>> {
        self.aliases.get(self.name(range.first)).filter(|_| range.first == range.last).copied()
    }

    /// What a type says, and if it's one of another script, which one that is.
    pub fn typed(&self, sort: Sort) -> Typed<'a> {
        let Sort::Elsewhere(at) = sort else { return Typed::Is(sort) };
        let Elsewhere { variable, name } = &self.elsewhere[at as usize];
        // Only what "require" gives has types, and not something that is taken out of it.
        let module = self.aliases.get(Name { text: "", variable: variable + 1 }).filter(|module| module.is_whole());
        module.map_or(Typed::Is(Sort::Unknown), |module| Typed::Of(*module, name.clone()))
    }

    /// The script itself, as a module.
    pub fn itself(&self) -> Option<Target<'a>> {
        self.module.map(|name| Target::of(name, Which::Is(self.aims.own)))
    }

    /// Without a picture, the word decides what a name stands for.
    pub fn new(source: &'a str, module: Option<&'a str>, picture: &Picture, aims: Aims<'a>) -> (Self, File<'a>) {
        let tokens = tokenize(source);
        let tokens = match &picture.types {
            Some(types) => without(tokens, types),
            None => without_types(tokens),
        };
        budget::between();
        let mut known: Map<&str, Words> = Map::default();
        let mut words = Vec::with_capacity(tokens.len());
        for token in &tokens {
            let is_name = token.kind == Kind::Name;
            words.push(if is_name {
                *known.entry(token.value).or_insert_with(|| util::words_of(token.value))
            } else {
                0
            });
        }
        budget::between();
        let blocks = match_blocks(&tokens);
        budget::between();
        if blocks.depth > DEEPEST {
            let (nothing, file) = Self::new("", module, &Picture::default(), aims);
            return (Self { too_deep: true, ..nothing }, file);
        }
        let size = tokens.len() + 1;
        let mut parsed = Self {
            steps: Steps::default(),
            source,
            module,
            aims,
            too_deep: false,
            tokens,
            words,
            ends: blocks.ends,
            opens: blocks.opens,
            in_table: blocks.in_table,
            in_function: vec![false; size],
            owner_at: blocks.owner_at,
            mentions: known.into_keys().collect(),
            longer: Vec::new(),
            firsts: Vec::new(),
            owned: Map::default(),
            functions: Vec::new(),
            function_at: vec![0; size],
            variables: Vec::new(),
            flow: picture.paths.clone(),
            proofs: picture.proofs.clone(),
            remotes: picture.remotes.clone(),
            types: picture.types.clone().unwrap_or_default(),
            elsewhere: picture.elsewhere.clone(),
            exports: picture.exports.clone(),
            roots: Vec::new(),
            function_named: Names::default(),
            which: Map::default(),
            returns_from: Map::default(),
            return_at: None,
            paths: Names::default(),
            aliases: Names::default(),
            made_by: Names::default(),
            taken: Names::default(),
            loop_names: Names::default(),
            loop_table: Names::default(),
            top_locals: Names::default(),
            fills: Names::default(),
            assigned: Names::default(),
            picked_from: Names::default(),
            refs: Names::default(),
            loads: Vec::new(),
            parts: Names::default(),
            loads_in_loop: false,
            money_names: Names::default(),
            calls: RefCell::new(vec![None; size]),
        };
        parsed.variables = variables_of(&parsed.tokens, picture);
        budget::between();
        parsed.roots = parsed.roots_of(picture);
        budget::between();
        let mut file = File { module, number: parsed.aims.own, ..File::default() };
        parsed.find_functions(&picture.sorts);
        parsed.find_names(&mut file);
        parsed.find_bases(&mut file);
        for func in &parsed.functions {
            file.records.push(Record {
                name: func.name,
                owner: func.owner,
                params: func.params.clone(),
                line: func.line,
                method: func.method,
                rest: func.has_param(Name::word("...")),
                ..Record::default()
            });
        }
        file.siblings.clone_from(&parsed.function_named.words);
        file.twins = parsed.find_twins();
        parsed.find_listeners(&mut file);
        parsed.find_whole(&mut file);
        parsed.find_facts(&mut file);
        parsed.find_money();
        parsed.find_accepted(&mut file);
        for start in &picture.makers {
            if let Some(number) = parsed.index_of(*start).and_then(|at| parsed.function_at(at)) {
                file.records[number].makes = true;
            }
        }
        for (func, record) in parsed.functions.iter().zip(&mut file.records) {
            let typed = (1..).zip(&func.sorts).map(|(param, sort)| (param, parsed.typed(*sort)));
            record.typed.extend(typed.filter(|(_, typed)| matches!(typed, Typed::Of(..))));
        }
        (parsed, file)
    }

    /// What a yes from each function says about its parameters.
    fn find_accepted(&self, file: &mut File<'a>) {
        for yes in &self.proofs.yes {
            let number = self.index_of(yes.function).and_then(|at| self.function_at(at));
            let Some(number) = number else { continue };
            let names = &self.functions[number].names;
            let Some(param) = names.iter().position(|name| name.variable == yes.variable + 1) else { continue };
            if let Some(proven) = self.proven(&yes.proof, |_| true) {
                file.records[number].accepts.push((param as At + 1, proven));
            }
        }
    }

    /// The calls that a proof needs. `is_ours` says whether what a parameter brings belongs to the game.
    pub fn proven(&self, proof: &Proof, is_ours: impl Fn(Name<'a>) -> bool) -> Option<Proven<'a>> {
        let mut all = Vec::new();
        'conditions: for atoms in proof {
            let mut calls = Vec::new();
            for atom in atoms {
                match atom {
                    Atom::In(variable) if is_ours(Name { text: "", variable: variable + 1 }) => continue 'conditions,
                    Atom::In(_) => {}
                    Atom::Asked { call, argument } => {
                        let call = self.call_at(self.index_of(*call)?);
                        calls.push(Asked { call, argument: *argument as At, is_result: false });
                    }
                }
            }
            if calls.is_empty() {
                return None;
            }
            all.push(calls);
        }
        Some(Arc::new(all))
    }

    /// The functions that share their name with others.
    fn find_twins(&mut self) -> Vec<((&'a str, u32), usize)> {
        let mut all: Vec<((&str, u32), usize)> = Vec::new();
        for (number, func) in self.real_functions().iter().enumerate() {
            all.extend(func.name.map(|name| ((name, 0), number)));
        }
        all.sort_unstable();
        for at in 1..all.len() {
            let (name, which) = all[at - 1].0;
            if all[at].0 .0 == name {
                all[at].0 .1 = which + 1;
            }
        }
        let is_twin = |at: &usize| {
            let ((name, which), _) = all[*at];
            which > 0 || all.get(at + 1).is_some_and(|((next, _), _)| *next == name)
        };
        let twins: Vec<_> = (0..all.len()).filter(is_twin).map(|at| all[at]).collect();
        self.which = twins.iter().map(|((_, which), number)| (*number, *which)).collect();
        twins
    }

    fn find_functions(&mut self, sorts: &[Sort]) {
        let size = self.size();
        for index in 1..=size {
            if self.code(index) != "function" || self.code(index - 1) == "." {
                continue;
            }
            let mut func = Func {
                name: None,
                owner: None,
                method: false,
                params: Vec::new(),
                names: Vec::new(),
                sorts: Vec::new(),
                start: index,
                first: index + 1,
                last: self.end_of(index),
                line: self.line(index),
            };
            let (mut cursor, mut name) = (index + 1, None);
            while self.is_name(cursor) || matches!(self.code(cursor), "." | ":") {
                if self.is_name(cursor) {
                    name = Some(self.name(cursor));
                    func.owner = func.name;
                    func.name = Some(self.code(cursor));
                } else if self.code(cursor) == ":" {
                    func.method = true;
                }
                cursor += 1;
            }
            if func.name.is_none() && self.code(index - 1) == "=" {
                if self.is_name(index - 2) {
                    func.name = Some(self.code(index - 2));
                    name = Some(self.name(index - 2));
                    func.owner = if self.code(index - 3) == "." {
                        Some(self.code(index - 4)).filter(|owner| !owner.is_empty())
                    } else {
                        self.owner_at.get(&index).map(|owner| self.code(*owner))
                    };
                } else if self.code(index - 2) == "]" {
                    // actions["rename"] = function() ... end
                    let open = self.open_of(index - 2).unwrap_or(index);
                    func.owner = if self.is_name(open - 1) && self.code(open) == "[" {
                        Some(self.code(open - 1))
                    } else {
                        self.owner_at.get(&index).map(|owner| self.code(*owner))
                    };
                    func.name = self.text(open + 1);
                    name = func.name.map(Name::word);
                }
            }
            if self.code(cursor) == "<" {
                while cursor < size && self.code(cursor) != "(" {
                    cursor += 1;
                }
            }
            if self.code(cursor) == "(" {
                let close = self.end_of(cursor);
                cursor += 1;
                let (mut depth, mut expect_name) = (0, true);
                while cursor < close {
                    let value = self.code(cursor);
                    if depth == 0 && value == "," {
                        expect_name = true;
                    } else if expect_name && (self.is_name(cursor) || value == "...") {
                        func.params.push(value);
                        let name = self.name(cursor);
                        func.names.push(name);
                        func.sorts.push(match name.variable.checked_sub(1) {
                            Some(variable) => sorts.get(variable as usize).copied().unwrap_or_default(),
                            None if self.code(cursor + 1) == ":" => Sort::of_word(self.code(cursor + 2)),
                            None => Sort::Unknown,
                        });
                        expect_name = false;
                    } else if matches!(value, "(" | "{" | "<") {
                        depth += 1;
                    } else if matches!(value, ")" | "}" | ">") {
                        depth -= 1;
                    }
                    cursor += 1;
                }
                func.first = close + 1;
            }
            let number = self.functions.len();
            self.function_at[index as usize] = number as u32 + 1;
            if let Some(name) = name {
                self.function_named.insert(name, number);
            }
            if let Some(owner) = func.owner {
                self.owned.entry(owner).or_default().push(number);
            }
            let mut longer = number;
            while longer > 0 && self.functions[longer - 1].last <= func.last {
                longer = self.longer[longer - 1] as usize;
            }
            self.longer.push(longer as u32);
            self.firsts.push(func.first);
            self.functions.push(func);
        }
        self.firsts.sort_unstable();
        let mut covered = 0;
        for func in &self.functions {
            if func.start > covered {
                covered = func.last;
                self.in_function[func.start as usize..=func.last as usize].fill(true);
            }
        }
        let (mut open, mut position): (Vec<usize>, usize) = (Vec::new(), 0);
        for index in 1..=if self.functions.is_empty() { 0 } else { size } {
            while open.last().is_some_and(|func| self.functions[*func].last < index) {
                open.pop();
            }
            if self.functions.get(position).is_some_and(|func| func.start == index) {
                open.push(position);
                position += 1;
            } else if let (Some(func), "return") = (open.last(), self.code(index)) {
                self.returns_from.insert(index, *func);
            }
        }
        // Code outside every function, treated as one more function without parameters.
        self.functions.push(Func {
            name: None,
            owner: None,
            method: false,
            params: Vec::new(),
            names: Vec::new(),
            sorts: Vec::new(),
            start: 0,
            first: 1,
            last: size,
            line: 1,
        });
    }

    /// Last token of the value that starts at `index`.
    pub fn value_end(&self, index: At, limit: At) -> At {
        let (mut cursor, mut ifs) = (index, 0);
        while cursor <= limit {
            let mut value = self.code(cursor);
            if value == "if" {
                ifs += 1; // local rank = if points > 100 then "Gold" else "Silver"
            } else if value == "else" {
                ifs -= 1;
            }
            if self.function_at(cursor).is_some() || is_opener(value) {
                cursor = self.end_of(cursor).min(limit);
                value = self.code(cursor);
            } else if is_closer(value) || matches!(value, ";" | "," | "end" | "until") {
                return cursor - 1;
            }
            let (Some(token), Some(next)) = (self.token(cursor), self.token(cursor + 1)) else { return cursor };
            if cursor >= limit {
                return cursor;
            }
            let is_operand = matches!(token.kind, Kind::Text | Kind::Number)
                || is_closer(value)
                || value == "end"
                || token.kind == Kind::Name && !not_operand(value);
            // A value directly followed by a name is over: the name starts the next statement.
            if is_operand && next.kind == Kind::Name && !next.joined {
                let is_else = matches!(next.value, "else" | "elseif");
                // In "if local x = f() then" the "then" belongs to the statement around the value.
                let is_inside = is_else || next.value == "then";
                if !(is_inside || matches!(next.value, "and" | "or")) || ifs <= 0 && is_inside {
                    return cursor;
                }
            }
            cursor += 1;
        }
        limit
    }

    /// Splits "a, b(c, d)" into the ranges of its separate values.
    pub fn values(&self, mut first: At, limit: At) -> Vec<Range> {
        let mut list = Vec::new();
        while first <= limit {
            let last = self.value_end(first, limit);
            if last < first {
                break;
            }
            list.push(Range { first, last });
            if self.code(last + 1) != "," {
                break;
            }
            first = last + 2;
        }
        list
    }
    /// The first of the values that start at `first`.
    pub fn first_value(&self, first: At, limit: At) -> Option<Range> {
        let last = if first <= limit { self.value_end(first, limit) } else { return None };
        (last >= first).then_some(Range { first, last })
    }
    /// The arguments of the call whose "(" is at `open`.
    pub fn arguments(&self, open: At) -> Vec<Range> {
        self.values(open + 1, self.end_of(open) - 1)
    }

    /// What the value ending at `index` is called: "a.b.C", a:WaitForChild("C") and a["C"] are all "C".
    pub fn name_ending(&self, index: At) -> Option<&'a str> {
        if self.is_name(index) {
            let name = self.code(index);
            return Some(self.paths.get(self.name(index)).copied().unwrap_or(name));
        }
        let open = self.open_of(index)?;
        let inner = self.text(open + 1)?;
        let mut is_child = self.code(index) == "]" && open + 2 == index;
        if self.code(index) == ")" && (open + 2 == index || self.code(open + 2) == ",") && self.is_name(open - 1) {
            let caller = self.code(open - 1);
            let lower = caller.to_ascii_lowercase();
            // Calls that hand over one named thing: folder:WaitForChild("Buy") and Remotes.Get("Buy").
            is_child = matches!(caller, "WaitForChild" | "FindFirstChild")
                || caller != "GetAttribute"
                    && (lower.starts_with("get")
                        || lower.starts_with("find")
                        || lower.starts_with("wait")
                        || lower.contains("remote")
                        || lower.ends_with("event"));
        }
        is_child.then(|| after_slash(inner).unwrap_or(inner))
    }

    fn add_ref(&mut self, holder: At, at: At) {
        // Only "Module.function" that isn't called on the spot.
        if self.code(holder).is_empty() || !self.is_name(at) || self.code(at + 1) != "." || !self.is_name(at + 2) {
            return;
        }
        let ends = match self.token(at + 3) {
            None => true,
            Some(next) => matches!(self.code(at + 3), "," | "}" | ";") || next.line > self.line(at),
        };
        if ends {
            let holder = self.name(holder);
            self.refs.change(holder, |refs| refs.push(at + 2));
        }
    }

    fn find_names(&mut self, file: &mut File<'a>) {
        let size = self.size();
        for index in 1..=size {
            let value = self.code(index);
            match value {
                "for" => self.find_loop(index),
                "local" if !self.in_function(index) && self.code(index + 1) != "function" => {
                    let mut cursor = index + 1;
                    while self.is_name(cursor) {
                        self.top_locals.insert(self.name(cursor), ());
                        if self.code(cursor + 1) != "," {
                            break;
                        }
                        cursor += 2;
                    }
                }
                "insert"
                    if self.code(index + 1) == "(" && self.code(index - 2) == "table" && self.is_name(index + 2) =>
                {
                    let mut last = index + 2;
                    while self.code(last + 1) == "." {
                        last += 2;
                    }
                    self.fills.insert(self.name(last), ());
                }
                "=" if self.code(index - 1) == "]" => {
                    let holder = self.open_of(index - 1).unwrap_or(index) - 1;
                    self.fills.insert(self.name(holder), ());
                    self.add_ref(holder, index + 1);
                }
                "=" if self.in_table(index) && self.owner_at.contains_key(&index) => {
                    self.add_ref(self.owner_at[&index], index + 1);
                }
                "=" if self.is_name(index - 1) && !self.in_table(index) => self.find_assigned(index),
                "require" if self.code(index + 1) == "(" && self.code(index - 1) != "." => {
                    self.find_require(index, file);
                }
                "GetService" | "GetController" if self.code(index - 2) != "game" && self.code(index + 1) == "(" => {
                    // Knit.GetService("PetService")
                    if let Some(service) = self.text(index + 2) {
                        let mut start = index;
                        while self.is_part(start) {
                            start -= 2;
                        }
                        if self.code(start - 1) == "=" && self.is_name(start - 2) {
                            self.aliases.insert(self.name(start - 2), Target::by_name(service));
                            file.requires.add(Target::by_name(service));
                        }
                    }
                }
                "OnServerEvent" | "OnServerInvoke" => file.hears_players = true,
                _ => {}
            }
        }
        self.find_taken();
    }

    /// Names for what comes out of a module.
    fn find_taken(&mut self) {
        // local Shop = All.Shop
        self.taken = self.assigned.filter_map(|range| {
            let is_field = range.last == range.first + 2 && self.code(range.first + 1) == ".";
            let module = self.aliases.get(self.name(range.first)).filter(|_| is_field)?;
            module.field(self.code(range.last)).filter(|_| self.is_name(range.last))
        });
        // local pet = Pet.new(...)
        self.made_by = self.assigned.filter_map(|range| self.made_at(*range));
    }

    /// What a function of a module makes in "Pet.new(...)" or "All.Pet.new(...)".
    fn made_at(&self, range: Range) -> Option<Target<'a>> {
        let name = self.name(range.first);
        let is_part = |index: At| matches!(self.code(index), "." | ":") && self.is_name(index + 1);
        let module = self.aliases.get(name).or(self.taken.get(name)).copied()?;
        if is_part(range.first + 1) && self.code(range.first + 3) == "(" {
            return Some(module.made_by(self.code(range.first + 2)).unwrap_or(module));
        }
        let is_deeper = is_part(range.first + 1) && is_part(range.first + 3) && self.code(range.first + 5) == "(";
        is_deeper.then(|| module.field(self.code(range.first + 2))?.made_by(self.code(range.first + 4))).flatten()
    }

    /// The module that a value stands for, or what it takes out of one: "require(Shop)", "Shop" and "Shop.buy".
    pub fn taken_at(&self, range: Range) -> Option<Target<'a>> {
        let name = self.name(range.first);
        if range.first == range.last {
            return self.aliases.get(name).or(self.taken.get(name)).filter(|target| !target.is_made()).copied();
        }
        let is_field = self.code(range.last - 1) == "." && self.is_name(range.last);
        let last = if is_field { range.last - 2 } else { range.last };
        let module = if last == range.first {
            self.aliases.get(name).or(self.taken.get(name)).copied()
        } else if self.code(range.first) == "require" && self.end_of(range.first + 1) == last {
            self.required_at(range.first).0
        } else {
            None
        };
        if is_field { module?.field(self.code(range.last)) } else { module }.filter(|target| !target.is_made())
    }

    /// What each function gives, if all ways out of it give the same thing of a module.
    pub fn find_made(&self, makes: &mut Map<&'a str, Target<'a>>) {
        let mut unclear: Set<&str> = Set::default();
        for (index, number) in &self.returns_from {
            let func = &self.functions[*number];
            let (Some(name), Some(value)) = (func.name, self.first_value(index + 1, func.last)) else { continue };
            if value.first == value.last && self.code(value.first) == "nil" {
                continue;
            }
            let made = if value.first == value.last { self.made_by.get(self.name(value.first)).copied() } else { None };
            let is_call = self.code(value.last) == ")" && !matches!(self.code(value.first), "require" | "(");
            let new =
                || self.made_at(value).filter(|_| self.open_of(value.last).is_some_and(|at| at <= value.first + 5));
            let made = made.or_else(|| if is_call { new() } else { self.taken_at(value) });
            match made {
                Some(target) if *makes.entry(name).or_insert(target) == target => {}
                _ => _ = unclear.insert(name),
            }
        }
        makes.retain(|name, _| !unclear.contains(name));
    }

    fn find_loop(&mut self, index: At) {
        let mut cursor = index + 1;
        while self.is_name(cursor) && self.code(cursor) != "in" && cursor < index + 8 {
            self.loop_names.insert(self.name(cursor), ());
            cursor += if self.code(cursor + 1) == "," { 2 } else { 1 };
        }
        let is_pairs = matches!(self.code(cursor + 1), "pairs" | "ipairs") && self.code(cursor + 2) == "(";
        let list = cursor + if is_pairs { 3 } else { 1 };
        if self.code(cursor) == "in" && self.is_name(list) && matches!(self.code(list + 1), "do" | ")") {
            for at in index + 1..cursor {
                if self.is_name(at) {
                    self.loop_table.insert(self.name(at), self.name(list));
                    self.picked_from.insert(self.name(at), self.name(list));
                }
            }
        }
    }

    fn find_assigned(&mut self, index: At) {
        let Some(range) = self.first_value(index + 1, self.size()) else { return };
        if self.function_at(range.first).is_some() {
            return;
        }
        let name = self.name(index - 1);
        self.assigned.insert(name, range);
        let is_field = self.code(index - 2) == ".";
        let last = self.code(range.last);
        if range.last - range.first < 12 && !is_field && (matches!(last, ")" | "]") || self.code(range.last - 1) == ".")
        {
            match self.name_ending(range.last) {
                Some(path) => self.paths.insert(name, path),
                None => self.paths.remove(name),
            };
        }
        let open = if last == "]" { self.open_of(range.last) } else { None };
        let is_picked = open.is_some_and(|open| {
            self.is_name(open - 1) && matches!(self.kind(open + 1), Some(Kind::Name | Kind::Symbol))
        });
        if let (Some(open), true, false) = (open, is_picked, is_field) {
            self.picked_from.insert(name, self.name(open - 1));
        } else if is_field {
            let holder = self.name(index - 3);
            self.add_ref(index - 3, index + 1);
            let is_instance = self.assigned.get(holder).is_some_and(|made| self.code(made.first) == "Instance");
            if let (true, true, Some(text)) =
                (name.text == "Name" && range.first == range.last, is_instance, self.text(range.first))
            {
                self.paths.insert(holder, text);
            }
        }
    }

    /// The module that "require(...)" at `index` loads, and where its argument ends.
    pub fn required_at(&self, index: At) -> (Option<Target<'a>>, At) {
        let last = self.end_of(index + 1) - 1;
        if last == index + 2 && self.code(last) == "script" {
            return (self.itself(), last);
        }
        let name = match self.text(last) {
            Some(path) => after_slash(path),
            None => self.name_ending(last),
        };
        let start = self.token(index).map_or(0, Token::start);
        let target = match self.aims.at(start) {
            Some(aim) if aim.which == Which::Nowhere => name.map(|name| Target::of(name, Which::Nowhere)),
            Some(aim) => Some(aim),
            None => name.map(Target::by_name),
        };
        (target, last)
    }

    fn find_require(&mut self, index: At, file: &mut File<'a>) {
        let (target, last) = self.required_at(index);
        if last == index + 2 && self.loop_names.contains(self.name(last)) {
            self.loads_in_loop = true;
            return;
        }
        let Some(target) = target else { return };
        file.requires.add(target);
        // A module that loads another one with its own name, as the links of packages do, isn't a circle.
        let is_itself = self.itself() == Some(target);
        if !self.in_function(index) && (is_itself || target.which != Which::ByName || Some(target.name) != self.module)
        {
            let line = self.line(index);
            match self.loads.iter_mut().find(|(other, _)| *other == target) {
                Some(load) => load.1 = line,
                None => self.loads.push((target, line)),
            }
        }
        if self.code(index - 1) == "=" && self.is_name(index - 2) {
            let alias = self.name(index - 2);
            // require(Lib).Shop, and require(Lib).open()
            let (after, next) = (self.code(last + 2), self.code(last + 4));
            let is_field = after == "." && self.is_name(last + 3) && !matches!(next, "." | ":" | "[");
            let part = match next {
                "(" if is_field => target.made_by(self.code(last + 3)),
                _ if is_field => target.field(self.code(last + 3)),
                _ => None,
            };
            self.aliases.insert(alias, part.unwrap_or(target));
            if matches!(after, "." | ":" | "[" | "(") {
                self.parts.insert(alias, ());
            }
        }
    }

    /// Which classes this one is built on: "Spell.extend(...)" or "{ __index = Spell }".
    fn find_bases(&self, file: &mut File<'a>) {
        for index in 1..=self.size() {
            let Some(base) = self.aliases.get(self.name(index)) else { continue };
            if self.is_part(index) {
                continue;
            }
            let extends = if matches!(self.code(index + 1), "." | ":") {
                let method = self.code(index + 2).to_ascii_lowercase();
                self.code(index + 3) == "("
                    && ["extend", "inherit", "subclass"].iter().any(|word| method.starts_with(word))
            } else if self.code(index - 1) == "=" && self.code(index - 2) == "__index" {
                true
            } else {
                self.code(index - 1) == ","
                    && self.code(index + 1) == ")"
                    && !self.in_function(index)
                    && self.open_of(index + 1).is_some_and(|open| self.code(open - 1) == "setmetatable")
            };
            if extends {
                util::add(&mut file.extends, *base);
            }
        }
    }

    /// "string.sub(text)" and "text:sub()" give the same text back, but "Shop.remove(text)" may do anything.
    pub fn keeps_text(&self, index: At) -> bool {
        let (name, before) = (self.code(index), self.code(index - 1));
        if !keeps_text(name) || self.function_of(index).is_some() {
            return false;
        } else if before == "." {
            return matches!(self.code(index - 2), "string" | "table" | "utf8" | "math");
        }
        !matches!(name, "remove" | "clone") && (name != "match" || before == ":")
    }

    /// Does this name stand for another script, or for an object that one made?
    pub fn stands_for_module(&self, name: Name) -> bool {
        self.aliases.contains(name) || self.made_by.contains(name)
    }

    /// What stands in front of the function at `index`: the "All.Shop" of All.Shop.buy, or just the "Shop".
    pub fn stands_for(&self, index: At) -> Option<Target<'a>> {
        let (at, owner) = (index - 2, self.receiver_of(index)?);
        if self.is_part(at) && !self.is_part(at - 2) && self.name(at) == owner {
            return self.aliases.get(self.name(at - 2)).and_then(|module| module.field(owner.text));
        }
        self.aliases.get(owner).or(self.made_by.get(owner)).or(self.taken.get(owner)).copied()
    }

    // Calls -------------------------------------------------------------------------------------

    /// A call to one function out of a table: "Moves[name](...)" or "local move = Moves[name] move.run(...)".
    fn any_of(&self, holder: Name<'a>, name: &'a str, line: u32) -> Option<Call<'a>> {
        let module = self.aliases.get(holder).copied();
        let refs = self.refs.get(holder);
        if holder.text.is_empty() || module.is_none() && refs.is_none() {
            return None;
        }
        let mut options = Vec::new();
        for at in refs.into_iter().flatten().filter(|_| name == "*") {
            let root = self.code(at - 2);
            let module = if root == "self" {
                self.itself()
            } else {
                Some(self.aliases.get(self.name(at - 2)).copied().unwrap_or(Target::by_name(root)))
            };
            options.push(Call { name: self.code(*at), module, receiver: Some(root), line, ..Call::default() });
        }
        Some(Call { name, module, receiver: Some(holder.text), line, any: true, options, ..Call::default() })
    }

    /// The call whose function's name (or "]") is at `index`.
    pub fn call_at(&self, index: At) -> Arc<Call<'a>> {
        let slot = index as usize;
        if let Some(Some(call)) = self.calls.borrow().get(slot) {
            return call.clone();
        }
        let call = Arc::new(self.read_call(index));
        if let Some(place) = self.calls.borrow_mut().get_mut(slot) {
            *place = Some(call.clone());
        }
        call
    }

    /// What the function at `index` is taken out of: "pets" for pets.add, pets:add and pets[id]:add.
    pub fn receiver_of(&self, index: At) -> Option<Name<'a>> {
        let mut at = index - 2;
        if let ("]", Some(open)) = (self.code(at), self.open_of(at)) {
            at = open - 1; // pets[id]:SetName(...)
        }
        if self.code(at) == "Server" && self.code(at - 1) == "." && self.code(at - 2) == "self" {
            at -= 2; // Knit: self.Server is the service itself.
        }
        self.is_name(at).then(|| self.name(at))
    }

    /// For each token that is called or a variable, where it comes from.
    fn roots_of(&self, picture: &Picture) -> Vec<Root> {
        let known = |variable: &u32| variable.checked_sub(1).map_or(Root::default(), |id| picture.roots[id as usize]);
        let mut roots: Vec<Root> = self.variables.iter().map(known).collect();
        if roots.is_empty() && !picture.calls.is_empty() {
            roots.resize(self.tokens.len() + 1, Root::default());
        }
        let mut calls = picture.calls.iter().peekable();
        for (token, root) in self.tokens.iter().zip(roots.iter_mut().skip(1)) {
            while calls.next_if(|call| (call.at as usize) < token.start()).is_some() {}
            if let Some(call) = calls.next_if(|call| (call.at as usize) < token.end()) {
                *root = call.root;
            }
        }
        roots
    }
    pub fn root_at(&self, index: At) -> Root {
        usize::try_from(index).ok().and_then(|at| self.roots.get(at)).copied().unwrap_or_default()
    }

    /// Which function of this script the name at `index` stands for.
    fn own(&self, index: At) -> Own {
        let Some(last) = self.function_named(self.code(index)).filter(|_| self.name(index).variable > 0) else {
            return Own::Last;
        };
        match self.function_of(index) {
            None => Own::Other,
            Some(func) if func == last => Own::Last,
            Some(func) => self.which.get(&func).map_or(Own::Last, |which| Own::Nth(*which)),
        }
    }

    fn read_call(&self, index: At) -> Call<'a> {
        let (name, line) = (self.code(index), self.line(index));
        if name == "]" || self.picked_from.contains(self.name(index)) && !self.is_part(index) {
            let open = if name == "]" { self.open_of(index) } else { None };
            let holder = open.map(|open| self.name(open - 1)).or(self.picked_from.get(self.name(index)).copied());
            if let Some(call) = holder.and_then(|holder| self.any_of(holder, "*", line)) {
                return call;
            } else if open.is_some() {
                return Call { name: "[]", receiver: Some("?"), line, ..Call::default() };
            }
        } else if let (Some(holder), true) = (self.picked_from.get(self.name(index - 2)), self.is_part(index)) {
            if self.code(index - 3) != "." {
                if let Some(call) = self.any_of(*holder, name, line).filter(|call| call.module.is_some()) {
                    return Call { colon: self.code(index - 1) == ":", ..call };
                }
            }
        }
        let (mut receiver, mut owner) = (None, Name::word(""));
        if self.is_part(index) {
            owner = self.receiver_of(index).unwrap_or(Name::word("?"));
            receiver = Some(owner.text);
        }
        let module = match receiver {
            Some("self") => self.itself(),
            Some(receiver) => Some(self.stands_for(index).unwrap_or(Target::by_name(receiver))),
            None => self.aliases.get(self.name(index)).copied(),
        };
        let colon = self.code(index - 1) == ":";
        let mut call = Call {
            name,
            module,
            receiver,
            colon,
            own: self.own(index),
            root: self.root_at(index),
            line,
            ..Call::default()
        };
        call.money =
            self.has(index, util::MONEY) || is_money(name) || module.is_some_and(|module| is_money(module.word()));
        if self.code(index + 1) == "(" {
            let close = self.end_of(index + 1);
            for inner in index + 2..=close.min(index + 12) {
                call.money = call.money || self.text(inner).is_some_and(is_money);
            }
            if let Some(receiver) = receiver {
                if colon && matches!(name, "Fire" | "FireDeferred") {
                    call.key = Some(format!("@{}", self.name_ending(index - 2).unwrap_or(receiver)).into());
                } else if let Some(topic) = self.text(index + 2) {
                    let holder = self.aliases.get(owner).map_or(receiver, Target::word);
                    call.key = Some(format!("@{holder}:{topic}").into());
                    call.shift = 1;
                }
            }
            // Data.Set(player, "motto", text) and Data.Patch(player, { "pets", id, "name" }, text)
            if close - index < 60 {
                for (position, range) in (1..).zip(self.arguments(index + 1)) {
                    let is_list = self.code(range.last) == "}" && self.code(range.first) == "{";
                    let last = if is_list { range.last - 1 } else { range.last };
                    if let Some(token) = self.token(last).filter(|token| token.kind == Kind::Text && !token.joined) {
                        if last < range.last || range.first == range.last {
                            call.strings.push((position, token.value));
                        }
                    }
                }
            }
        }
        if call.money {
            // "Money.Add(player, amount)" says what it does even when its script can't be read.
            let lower = name.to_ascii_lowercase();
            let starts = |words: &[&str]| words.iter().any(|word| lower.starts_with(word));
            if starts(&["add", "give", "award", "grant", "increment", "deposit", "reward"]) {
                call.guess = Some(Need::Limit);
            }
            if starts(&["remove", "take", "subtract", "spend", "withdraw", "decrement", "deduct"]) {
                call.guess = Some(Need::Sign);
            }
        }
        call
    }

    /// The same, for a function that is only mentioned: its arguments are not shifted by a ":".
    pub fn reference_to(&self, index: At) -> Arc<Call<'a>> {
        let call = self.call_at(index);
        if call.colon {
            Arc::new(Call { colon: false, ..(*call).clone() })
        } else {
            call
        }
    }

    /// The function given at `index`: written right there, named, or belonging to another script.
    fn listener_at(&self, index: At) -> Option<Listener<'a>> {
        if let Some(func) = self.function_at(index) {
            return Some(Listener::Here(func));
        }
        let mut last = index;
        while matches!(self.code(last + 1), "." | ":") {
            last += 2;
        }
        if !self.is_name(last) || self.code(last + 1) == "(" {
            return None;
        } else if last == index {
            return self.function_of(last).map(Listener::Here);
        }
        let call = self.reference_to(last);
        if let Some(own) = self.function_named(call.name) {
            if self.functions[own].owner == Some(self.code(index)) && last == index + 2 {
                return Some(Listener::Here(own));
            }
        }
        Some(Listener::There(call))
    }

    fn find_listeners(&self, file: &mut File<'a>) {
        let mut listen = |key: Key, listener: Listener<'a>| file.listeners.entry(&key).push(listener);
        for index in 1..=self.size() {
            if !self.is_name(index) || self.code(index + 1) != "(" || !self.is_part(index) {
                continue;
            }
            if is_connect(self.code(index)) {
                let mut at = index - 2;
                if self.code(at) == "Event" && self.code(at - 1) == "." {
                    at -= 2;
                }
                let mut name = self.name_ending(at).map(|name| format!("@{name}"));
                if self.code(at) == "Changed" && self.code(at - 1) == "." {
                    if let Some(holder) = self.name_ending(at - 2) {
                        name = Some(format!("@{holder}.Changed"));
                    }
                }
                if let (Some(name), Some(listener)) = (name, self.listener_at(index + 2)) {
                    listen(name.into(), listener);
                }
            } else if self.text(index + 2).is_some() && self.code(index + 3) == "," {
                // EventBus:Subscribe("PetRenamed", function(...) end)
                let Some(key) = self.call_at(index).key.clone() else { continue };
                let root = self.code(index + 4);
                match self.listener_at(index + 4) {
                    Some(Listener::There(call))
                        if root != "self"
                            && !self.aliases.contains(self.name(index + 4))
                            && self.function_named(call.name).is_none() => {}
                    Some(listener) => listen(key, listener),
                    None => {}
                }
            }
        }
    }

    /// What the script gives back when it is required, if that is a single function.
    fn find_whole(&mut self, file: &mut File<'a>) {
        let size = self.size();
        self.return_at = (1..=size).rev().find(|at| self.code(*at) == "return" && !self.in_function(*at));
        if let Some(at) = self.return_at {
            let named = || if at + 1 == size { self.function_of(at + 1) } else { None };
            file.whole = self.function_at(at + 1).or_else(named);
        }
    }

    // Facts about each function -----------------------------------------------------------------

    /// A function handed to task.spawn or an event runs on its own, but pcall waits for it.
    pub fn runs_in_place(&self, func: usize) -> bool {
        let start = self.functions[func].start;
        self.code(start - 1) == "(" && matches!(self.code(start - 2), "pcall" | "xpcall")
    }

    pub fn is_pause(&self, index: At) -> bool {
        self.is_name(index) && self.code(index + 1) == "(" && effects::pauses(self.code(index))
    }

    /// The bracket that surrounds a token.
    pub fn outer_open(&self, index: At) -> At {
        let mut at = index - 1;
        while at > 0 && !is_opener(self.code(at)) {
            at = match self.open_of(at) {
                Some(open) if is_opener(self.code(open)) => open - 1,
                _ => at - 1,
            };
        }
        at
    }

    /// First token of "a.b.c" that ends at `index`.
    pub fn chain_start(&self, mut index: At) -> At {
        while self.is_part(index) && self.is_name(index - 2) {
            index -= 2;
        }
        index
    }

    /// The same, but also through calls, as in: game:GetService("RunService").Heartbeat
    pub fn path_start(&self, index: At) -> At {
        let mut start = self.chain_start(index);
        while self.is_part(start) && self.code(start - 2) == ")" {
            match self.open_of(start - 2) {
                Some(open) if self.is_name(open - 1) => start = self.chain_start(open - 1),
                _ => break,
            }
        }
        start
    }

    pub fn starts_statement(&self, index: At) -> bool {
        let Some(before) = self.token(index - 1) else { return true };
        matches!(before.value, "do" | "then" | "else" | ";")
            || self.firsts.binary_search(&index).is_ok()
            || before.line < self.line(index)
                && !matches!(before.value, "=" | "," | "(" | "return" | "and" | "or" | "{" | "not" | "[")
    }

    /// "data.Hats:FindFirstChild(hat.Name)", where data belongs to the player, is a list of what they own.
    fn is_own_list(&self, func: &Func, index: At) -> bool {
        if self.code(index) != "FindFirstChild" || self.code(index - 1) != ":" {
            return false;
        }
        let mut root = index - 2;
        loop {
            if matches!(self.code(root), "Backpack" | "Character" | "StarterGear" | "PlayerGui") {
                return false;
            } else if self.code(root - 1) != "." {
                break;
            }
            root -= 2;
        }
        let (player, name) = (func.param(1), self.code(root));
        if name == player {
            return root < index - 2;
        }
        let Some(range) = self.assigned.get(self.name(root)).filter(|range| range.last - range.first < 12) else {
            return false;
        };
        let mut is_theirs = false;
        for at in range.first..=range.last {
            if matches!(self.value(at), "Character" | "Backpack") {
                return false; // That is what they hold, not what they own.
            }
            is_theirs = is_theirs || self.code(at) == player && self.code(at - 1) != ".";
        }
        is_theirs
    }

    /// Does a condition such as "if coins < price then" look like a payment or ownership check?
    /// Adds the calls that only sound like one, such as "canBuy(player)", to `weak`.
    fn is_payment(&self, func: &Func, first: At, last: At, weak: &mut Vec<At>) -> bool {
        struct Looks {
            compares: bool,
            excused: bool,
        }
        fn look(p: &Parsed, func: &Func, range: Range, deep: bool, weak: &mut Vec<At>, looks: &mut Looks) -> bool {
            for index in range.first..=range.last {
                let value = p.code(index);
                match value {
                    "<" | ">" | "<=" | ">=" => looks.compares = true,
                    "#" => looks.excused = true,
                    name if p.is_name(index) => {
                        let sounds = starts_can(name) || starts_has(name);
                        if is_clock(name) || p.has(index, util::LIMIT) {
                            looks.excused = true;
                        } else if p.has(index, util::PAID) || sounds {
                            let sounds = sounds || p.has(index, util::WEAK);
                            if sounds && p.code(index + 1) == "(" && !p.has(index, util::STRONG_PAID) {
                                weak.push(index);
                            } else {
                                return true;
                            }
                        } else if p.is_own_list(func, index) {
                            return true;
                        }
                        if deep && p.code(index - 1) != "." {
                            if let Some(range) =
                                p.assigned.get(p.name(index)).filter(|range| range.last - range.first < 20)
                            {
                                if look(p, func, *range, false, weak, looks) {
                                    return true;
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            false
        }
        let mut looks = Looks { compares: false, excused: false };
        look(self, func, Range { first, last }, true, weak, &mut looks) || looks.compares && !looks.excused
    }

    /// Every name used by code that runs when a player's message arrives.
    fn remote_uses(&self) -> Set<&'a str> {
        let mut queue = Vec::new();
        for index in 1..=self.size() {
            if matches!(self.code(index), "OnServerEvent" | "OnServerInvoke") {
                let near = index + 1..=(index + 8).min(self.size());
                let found = near.into_iter().find_map(|at| {
                    self.function_at(at).or_else(|| if self.is_name(at) { self.function_of(at) } else { None })
                });
                queue.extend(found);
            }
        }
        let (mut uses, mut visited) = (Set::default(), Set::default());
        while let Some(func) = queue.pop() {
            if visited.insert(func) {
                let func = &self.functions[func];
                for index in func.first..=func.last {
                    if self.is_name(index) {
                        uses.insert(self.code(index));
                        queue.extend(self.function_of(index));
                    }
                }
            }
        }
        uses
    }

    /// "if player.UserId == 123" and "table.find(MODS, player.UserId)" check who someone is. Comparing two
    /// ids the function was given, or just writing an id down, doesn't.
    fn checks_who(&self, func: &Func, index: At) -> bool {
        let mut first = index;
        while self.code(first - 1) == "." {
            first -= 2;
        }
        let is_equal = |at: At| matches!(self.code(at), "==" | "~=");
        if is_equal(first - 1) || is_equal(index + 1) {
            let other = if is_equal(index + 1) { index + 2 } else { first - 2 };
            return func.has_param(self.name(other)).is_none();
        }
        let open = self.outer_open(index);
        match self.code(open) {
            "[" => true,
            "(" => !matches!(self.code(open - 1), "insert" | "tostring"),
            _ => false,
        }
    }

    /// "RunService.Heartbeat:Connect(...)" where nobody keeps the connection, so it can never be stopped.
    fn starts_loop(&self, func: &Func, index: At) -> bool {
        if self.code(index - 1) != "."
            || self.code(index + 1) != ":"
            || self.code(index + 2) != "Connect"
            || !self.starts_statement(self.path_start(index))
        {
            return false;
        }
        // if started then return end started = true
        !(func.first..=index).any(|at| self.code(at) == "=" && self.code(at + 1) == "true")
    }

    fn find_facts(&self, file: &mut File<'a>) {
        let remote_uses = file.hears_players.then(|| self.remote_uses());
        for (number, func) in self.real_functions().iter().enumerate() {
            let mut record = std::mem::take(&mut file.records[number]);
            let mut pauses_from = func.first;
            for index in func.first..=func.last {
                if !self.is_name(index) {
                    continue;
                }
                let name = self.code(index);
                let is_call = self.code(index + 1) == "(";
                if is_filter_name(name) {
                    record.own |= facts::FILTERS;
                }
                if self.has(index, util::LIMIT) || is_clock(name) && is_call || name == "DateTime" {
                    record.own |= facts::LIMITS;
                    file.limited = true;
                }
                if matches!(name, "pcall" | "xpcall") {
                    record.own |= facts::GUARDS;
                } else if name == "GetAsync"
                    && self.code(index - 1) == ":"
                    && !self.code(index - 2).to_ascii_lowercase().contains("http")
                {
                    record.own |= facts::LOADS;
                } else if name == "return" && self.code(index + 1) == "tonumber" {
                    record.own |= facts::NUMBER;
                } else if is_frame_event(name) && record.stack_line.is_none() && self.starts_loop(func, index) {
                    record.stack_line = Some(self.line(index));
                }
                if self.has(index, util::CLOSE) || starts_can(name) {
                    let is_weak = self.has(index, util::WEAK) || starts_can(name);
                    if is_weak && is_call && self.code(index - 1) != "function" {
                        record.weak_close.push(self.call_at(index));
                    } else {
                        record.own |= facts::CLOSE;
                    }
                }
                let is_role = || {
                    let bytes = name.as_bytes();
                    name.starts_with("is")
                        && bytes.get(2).is_some_and(u8::is_ascii_uppercase)
                        && has_any(name, &["mod", "dev", "staff"])
                };
                if self.has(index, util::ADMIN) || is_role() || name == "UserId" && self.checks_who(func, index) {
                    record.own |= facts::ADMIN;
                }
                if self.has(index, util::PAYS) {
                    record.own |= facts::PAID;
                }
                if is_call && (matches!(name, "type" | "typeof") || self.has(index, util::INSPECTS)) {
                    // It looks at what was sent, not only at the player or the name of the route.
                    for inner in index + 2..self.end_of(index + 1) {
                        let position = func.has_param(self.name(inner)).unwrap_or(0);
                        if position > 1
                            && (position > 2 || func.params.len() == 2)
                            && self.code(inner - 1) != "."
                            && (position > 2 || self.code(inner + 1) == "[")
                        {
                            record.own |= facts::INSPECTS;
                        }
                    }
                }
                if record.own & facts::PAID == 0 && matches!(name, "if" | "elseif" | "return") {
                    let mut last = index;
                    while last < func.last.min(self.size() - 1)
                        && self.code(last + 1) != "then"
                        && last < index + 40
                        && (name != "return" || self.line(last + 1) == self.line(index))
                    {
                        last += 1;
                    }
                    let mut weak = Vec::new();
                    if self.is_payment(func, index + 1, last, &mut weak) {
                        record.own |= facts::PAID;
                    }
                    record.weak_paid.extend(weak.into_iter().map(|at| self.call_at(at)));
                }
                if let Some(inner) = self.function_at(index).filter(|inner| !self.runs_in_place(*inner)) {
                    pauses_from = pauses_from.max(self.functions[inner].last + 1);
                }
                if index >= pauses_from && self.is_pause(index) {
                    record.own |= facts::PAUSES;
                    // Saving takes a moment, but only when there is something to save.
                    if !is_store_call(name) {
                        record.own |= facts::WAITS;
                    }
                }
                let is_given = || self.root_at(index) == Root::Unclear(Why::Parameter);
                if is_call && !self.is_part(index) && (matches!(name, "error" | "assert") || is_given()) {
                    record.own |= facts::OPEN;
                }
                if self.has(index, util::OWNER) && name.to_ascii_lowercase().contains("own") {
                    record.own |= facts::OWNER;
                }
                if func.name != Some(name)
                    && self.code(index - 1) != "function"
                    && (is_call || self.function_of(index).is_some())
                {
                    record.calls.push(self.call_at(index));
                }
            }
            if let Some(uses) = &remote_uses {
                self.find_registers(func, &mut record, uses);
            }
            file.records[number] = record;
        }
    }

    /// "routes[action] = callback": whatever is given here will be run for players.
    fn find_registers(&self, func: &Func<'a>, record: &mut Record<'a>, remote_uses: &Set<&str>) {
        let mut came_from: Map<&str, At> = Map::default();
        for (position, name) in (1..).zip(&func.params) {
            came_from.insert(name, position);
        }
        let mut is_connected = false;
        for index in func.first..=func.last {
            // remote.OnServerEvent:Connect(callback), or one that calls callback(player, ...)
            let value = self.code(index);
            is_connected = is_connected || matches!(value, "OnServerEvent" | "OnServerInvoke");
            if is_connected && self.is_name(index) && !self.is_part(index) {
                if let Some(given) = came_from.get(value) {
                    let is_called = self.code(index + 1) == "(" && !self.arguments(index + 1).is_empty();
                    let is_given =
                        self.code(index - 1) == "(" && self.code(index + 1) == ")" && is_connect(self.code(index - 2));
                    if is_called || is_given {
                        util::add(&mut record.registers, *given);
                    }
                }
            }
            if value == "in" && self.is_name(index - 1) {
                let mut last = index + 1;
                while last < func.last && self.code(last + 1) != "do" {
                    last += 1;
                }
                let origin = if self.code(last) == ")" { last - 1 } else { last };
                match came_from.get(self.code(origin)).copied() {
                    Some(from) => came_from.insert(self.code(index - 1), from),
                    None => came_from.remove(self.code(index - 1)),
                };
            } else if value == "=" && (self.code(index - 1) == "]" || self.in_table(index)) && self.is_name(index + 1) {
                let is_index = self.code(index - 1) == "]";
                let bracket = if is_index { index - 1 } else { self.outer_open(index) - 2 };
                let holder = match self.open_of(bracket) {
                    Some(open) if self.code(bracket) == "]" => self.code(open - 1),
                    _ => "",
                };
                if let Some(position) = came_from.get(self.code(index + 1)) {
                    if remote_uses.contains(holder) && !matches!(self.code(index + 2), "." | ":" | "(" | "[") {
                        util::add(&mut record.registers, *position);
                    }
                }
            }
        }
    }

    /// Every function given to another function, such as retry(3, load) or Limits.use(check).
    pub fn handed(&self) -> Vec<Handed> {
        let mut all = Vec::new();
        for index in 1..=self.size() {
            if !self.is_name(index)
                || self.code(index + 1) != "("
                || self.code(index - 1) == "function"
                || self.code(index + 2) == ")"
            {
                continue;
            }
            let ranges = self.arguments(index + 1);
            for range in &ranges {
                let mut func = self.function_at(range.first);
                let is_path =
                    self.is_name(range.last) && range.last == range.first + 2 && self.code(range.last - 1) == ".";
                if func.is_none() && self.is_name(range.last) && (is_path || range.first == range.last) {
                    func = self
                        .function_of(range.last)
                        .filter(|func| !is_path || self.functions[*func].owner == Some(self.code(range.first)));
                }
                if func.is_some() || is_path && self.aliases.contains(self.name(range.first)) {
                    all.push(Handed { index, range: *range, count: ranges.len(), func });
                }
            }
        }
        all
    }

    fn find_money(&mut self) {
        for index in 1..=self.size() {
            if self.code(index) != "="
                || !self.is_name(index - 1)
                || self.code(index - 2) == "."
                || self.in_table(index)
            {
                continue;
            }
            let Some(range) = self.first_value(index + 1, self.size()) else { continue };
            if range.last - range.first < 14 && self.function_at(range.first).is_none() {
                let is_money = |at: At| self.kind(at) != Some(Kind::Symbol) && self.is_money(at);
                if (range.first..=range.last).any(is_money) {
                    self.money_names.insert(self.name(index - 1), ());
                }
            }
        }
    }
    fn is_money(&self, index: At) -> bool {
        match self.token(index) {
            Some(token) if token.kind == Kind::Name => {
                self.has(index, util::MONEY) || token.value.eq_ignore_ascii_case("xp")
            }
            Some(token) => is_money(token.value),
            None => false,
        }
    }

    /// Reads back along "player.leaderstats.Coins" to see whether it is about money or stats.
    pub fn path_is_money(&self, mut at: At) -> bool {
        let line = self.line(at);
        while let Some(token) = self.token(at) {
            let is_edge = matches!(
                self.code(at),
                "then" | "do" | ";" | "end" | "else" | "=" | "," | "local" | "repeat" | "return"
            );
            if token.line != line || is_edge {
                return false;
            }
            if token.kind != Kind::Symbol
                && (self.is_money(at) || token.kind == Kind::Name && self.money_names.contains(self.name(at)))
            {
                return true;
            }
            at -= 1;
        }
        false
    }

    /// The function that surrounds a token most closely.
    pub fn enclosing(&self, index: At) -> Option<&Func<'a>> {
        self.around(index).map(|number| &self.functions[number]).max_by_key(|func| func.first)
    }

    /// The numbers of the functions around a token, from the last one to the first. It looks only at those and at
    /// the ones right before them, not at every function of the script.
    pub fn around(&self, index: At) -> impl Iterator<Item = usize> + use<'_, 'a> {
        let mut after = self.real_functions().partition_point(|func| func.start <= index);
        std::iter::from_fn(move || {
            while after > 0 {
                let number = after - 1;
                if self.functions[number].last < index {
                    after = self.longer[number] as usize; // Those between the two end even earlier.
                    continue;
                }
                after = number;
                if self.functions[number].holds(index) {
                    return Some(number);
                }
            }
            None
        })
    }

    /// The numbers of the functions of a table, such as Shop.buy and Shop:sell.
    pub fn owned_by(&self, owner: &str) -> &[usize] {
        self.owned.get(owner).map_or(&[], Vec::as_slice)
    }
}

pub fn is_filter_name(name: &str) -> bool {
    name == "FilterStringAsync" || name.starts_with("GetNonChatStringFor") || name.starts_with("GetChatForUser")
}

/// "currentPet" is probably an object made by the module called Pet: gives "Pet".
pub fn last_word(name: &str) -> Option<&str> {
    let start = name.rfind(|c: char| c.is_ascii_uppercase())?;
    let rest = &name.as_bytes()[start + 1..];
    (!rest.is_empty() && rest.iter().all(u8::is_ascii_lowercase)).then(|| &name[start..])
}

pub fn player_like(name: &str) -> bool {
    is_player_name(&name.to_ascii_lowercase())
}
