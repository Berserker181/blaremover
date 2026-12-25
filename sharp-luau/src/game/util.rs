//! Small helpers: a fast hash, a map that keeps its order, and word lists.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hash, Hasher};

/// A quick hash for short names. Nobody gains from choosing names that collide:
/// the scripts are the user's own.
#[derive(Default, Clone, Copy)]
pub struct Quick(u64);

impl Quick {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rest) = bytes.as_chunks::<8>();
        for chunk in chunks {
            self.add(u64::from_le_bytes(*chunk));
        }
        let mut last = rest.len() as u64;
        for byte in rest {
            last = last << 8 | u64::from(*byte);
        }
        self.add(last);
    }
    fn write_u8(&mut self, n: u8) {
        self.add(n.into());
    }
    fn write_u32(&mut self, n: u32) {
        self.add(n.into());
    }
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 29
    }
}

pub type Map<K, V> = HashMap<K, V, BuildHasherDefault<Quick>>;
pub type Set<K> = HashSet<K, BuildHasherDefault<Quick>>;

/// A map that is walked in the order in which keys were added, so that the same
/// game always gives the same answers.
#[derive(Clone, Debug)]
pub struct Ordered<K, V> {
    pub places: Map<K, usize>,
    pub items: Vec<(K, V)>,
}

impl<K, V> Default for Ordered<K, V> {
    fn default() -> Self {
        Self { places: Map::default(), items: Vec::new() }
    }
}

impl<K: PartialEq, V: PartialEq> PartialEq for Ordered<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
    }
}

impl<K: Hash + Eq + Clone, V> Ordered<K, V> {
    pub fn get<Q: Hash + Eq + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
    {
        self.places.get(key).map(|at| &self.items[*at].1)
    }
    pub fn insert(&mut self, key: K, value: V) {
        if let Some(at) = self.places.get(&key) {
            self.items[*at].1 = value;
        } else {
            self.places.insert(key.clone(), self.items.len());
            self.items.push((key, value));
        }
    }
    pub fn entry(&mut self, key: &K) -> &mut V
    where
        V: Default,
    {
        let at = *self.places.entry(key.clone()).or_insert_with(|| {
            self.items.push((key.clone(), V::default()));
            self.items.len() - 1
        });
        &mut self.items[at].1
    }
}

/// Adds a value to a short list that holds each value once.
pub fn add<T: PartialEq>(list: &mut Vec<T>, value: T) {
    if !list.contains(&value) {
        list.push(value);
    }
}

// Word lists. A name "has" a word if the word is anywhere in it, in any case.

/// Which of the word lists below a name matches, one bit for each.
pub type Words = u16;
pub const TEXT: Words = 1;
pub const LIMIT: Words = 1 << 1;
pub const CHECK: Words = 1 << 2;
pub const MONEY: Words = 1 << 3;
pub const PAID: Words = 1 << 4;
pub const PAYS: Words = 1 << 5;
pub const ADMIN: Words = 1 << 6;
pub const CLOSE: Words = 1 << 7;
pub const OWNER: Words = 1 << 8;
/// Words that only sound like a check. "canBuy(player)" is believed until we can
/// read what it does.
pub const WEAK: Words = 1 << 9;
pub const STRONG_PAID: Words = 1 << 10;
pub const INSPECTS: Words = 1 << 11;

const LISTS: &[(Words, &[&str])] = &[
    (
        TEXT,
        &[
            "text",
            "message",
            "msg",
            "name",
            "note",
            "title",
            "caption",
            "comment",
            "bio",
            "description",
            "plate",
            "slogan",
            "motto",
            "blurb",
            "tagline",
            "headline",
            "greeting",
        ],
    ),
    (LIMIT, &["cooldown", "ratelimit", "rate_limit", "debounce", "throttle", "islimited", "canpost"]),
    (CHECK, &["valid", "check", "verify", "allow", "clamp", "find", "schema", "owns", "owner"]),
    (
        MONEY,
        &[
            "leaderstats",
            "coin",
            "cash",
            "money",
            "gem",
            "gold",
            "diamond",
            "points",
            "score",
            "credits",
            "currency",
            "balance",
            "wins",
            "kills",
        ],
    ),
    // Names that show a function makes sure an action is allowed. These only count inside a condition.
    (
        PAID,
        &[
            "owns",
            "owned",
            "owner",
            "inventory",
            "valid",
            "check",
            "bought",
            "purchas",
            "unlock",
            "price",
            "cost",
            "allow",
            "admin",
            "gamepass",
            "permission",
            "free",
            "starter",
            "claimed",
            "level",
        ],
    ),
    (PAYS, &["spend", "afford", "charge", "deduct"]),
    (ADMIN, &["admin", "rank", "owner", "permission", "allow", "creator", "moderator", "staff", "group", "whitelist"]),
    (
        CLOSE,
        &[
            "magnitude",
            "raycast",
            "distance",
            "range",
            "near",
            "close",
            "overlap",
            "getparts",
            "spherecast",
            "blockcast",
            "shapecast",
            "valid",
            "check",
        ],
    ),
    (OWNER, &["owner", "owns", "userid", "plot", "belong", "creator", "placedby", "builder", "team"]),
    (WEAK, &["valid", "check", "allow", "level", "free"]),
    (STRONG_PAID, &["own", "bought", "purchas", "unlock", "gamepass", "inventory"]),
    (INSPECTS, &["check", "valid", "verify", "schema", "shape", "matches"]),
];

/// Does something with the name in small letters. This is asked so often that most names don't get memory of their own.
fn in_small<R>(name: &str, work: impl FnOnce(&str) -> R) -> R {
    let mut room = [0; 48];
    let Some(small) = room.get_mut(..name.len()) else { return work(&name.to_ascii_lowercase()) };
    small.copy_from_slice(name.as_bytes());
    small.make_ascii_lowercase();
    work(std::str::from_utf8(small).expect("the same letters"))
}

pub fn words_of(name: &str) -> Words {
    in_small(name, |lower| {
        let is_in = |words: &[&str]| words.iter().any(|word| lower.contains(word));
        LISTS.iter().filter(|(_, words)| is_in(words)).fold(0, |found, (bit, _)| found | bit)
    })
}

pub fn has(name: &str, list: Words) -> bool {
    has_any(name, LISTS.iter().find(|(bit, _)| *bit == list).expect("a known list").1)
}

pub fn has_any(name: &str, words: &[&str]) -> bool {
    in_small(name, |lower| words.iter().any(|word| lower.contains(word)))
}

pub fn is_money(name: &str) -> bool {
    name.eq_ignore_ascii_case("xp") || has(name, MONEY)
}

/// "canBuy", but not "cancel".
pub fn starts_can(name: &str) -> bool {
    starts_word(name, "an", b"cC")
}
/// "hasItem", but not "hash".
pub fn starts_has(name: &str) -> bool {
    starts_word(name, "as", b"hH")
}
fn starts_word(name: &str, rest: &str, first: &[u8; 2]) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 3 && first.contains(&bytes[0]) && &bytes[1..3] == rest.as_bytes() && bytes[3].is_ascii_uppercase()
}

pub fn is_player_name(name: &str) -> bool {
    matches!(name, "player" | "plr" | "p" | "client" | "sender" | "user" | "ply" | "_" | "_player")
}

/// The number that a token stands for, as `tonumber` sees it.
pub fn number(text: &str) -> Option<f64> {
    crate::number::parse_runtime(text.as_bytes())
}
