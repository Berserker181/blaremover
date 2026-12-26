//! The names that Roblox defines, from `data/roblox.txt`.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::budget::Steps;

type Names<T> = HashMap<&'static str, T>;

/// A deprecated name holds what replaces it, or an empty text.
type Deprecated = Option<&'static str>;

#[derive(Default)]
pub struct Api {
    pub globals: Names<Deprecated>,
    pub libraries: Names<Names<Deprecated>>,
    pub enums: Names<Names<()>>,
    pub types: Names<Type>,
    /// The names of all methods of all types, and whether Roblox describes them.
    pub methods: Names<bool>,
}

pub struct Type {
    pub is_class: bool,
    pub parent: Option<&'static str>,
    pub children: Vec<&'static str>,
    pub creatable: bool,
    pub service: bool,
    /// Roblox's documentation has it. Few people know the others, so nobody means one of those by another name.
    pub described: bool,
    pub members: Names<Member>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MemberKind {
    Method,
    Property,
    ReadOnly,
    Event,
    Callback,
}

#[derive(Clone, Copy, Debug)]
pub struct Member {
    pub kind: MemberKind,
    /// The type of a property, or of a method's result. "{Player}" is a list of players.
    pub result: Option<&'static str>,
    /// The types of what an event gives, with commas between them. Nothing for one that isn't known.
    pub gives: &'static str,
    pub deprecated: Deprecated,
}

impl Member {
    pub fn is_method(&self) -> bool {
        self.kind == MemberKind::Method
    }
}

pub fn api() -> &'static Api {
    static API: OnceLock<Api> = OnceLock::new();
    API.get_or_init(|| parse(include_str!("../../data/roblox.txt")))
}

fn split_deprecated(text: &'static str) -> (&'static str, Deprecated) {
    text.split_once('!').map_or((text, None), |(name, replacement)| (name, Some(replacement)))
}

fn parse(data: &'static str) -> Api {
    let mut api = Api::default();
    for line in data.lines() {
        let mut words = line.split(' ');
        let (Some(kind), Some(name)) = (words.next(), words.next()) else { continue };
        match kind {
            "G" => api.globals.extend([split_deprecated(name)]),
            "L" => {
                api.globals.entry(name).or_default();
                api.libraries.insert(name, words.map(split_deprecated).collect());
            }
            "E" => {
                api.enums.insert(name, words.map(|item| (item, ())).collect());
            }
            "D" | "C" => {
                let is_class = kind == "C";
                let parent = if is_class { words.next().filter(|parent| *parent != "-") } else { None };
                let flags = if is_class { words.next().unwrap_or_default() } else { "" };
                let ty = Type {
                    is_class,
                    parent,
                    children: Vec::new(),
                    creatable: is_class && !flags.contains('N'),
                    service: flags.contains('S'),
                    described: !flags.contains('U'),
                    members: words.filter_map(parse_member).collect(),
                };
                api.types.insert(name, ty);
            }
            _ => {}
        }
    }
    for ty in api.types.values() {
        for (name, _) in ty.members.iter().filter(|(_, member)| member.is_method()) {
            *api.methods.entry(name).or_default() |= ty.described;
        }
    }
    let parents: Vec<_> = api.types.iter().filter_map(|(name, ty)| Some((*name, ty.parent?))).collect();
    for (name, parent) in parents {
        if let Some(parent) = api.types.get_mut(parent) {
            parent.children.push(name);
        }
    }
    api
}

fn parse_member(text: &'static str) -> Option<(&'static str, Member)> {
    let kind = match text.as_bytes().first()? {
        b':' => MemberKind::Method,
        b'.' => MemberKind::Property,
        b'^' => MemberKind::ReadOnly,
        b'~' => MemberKind::Event,
        _ => MemberKind::Callback,
    };
    let (text, deprecated) = split_deprecated(&text[1..]);
    let (name, result) = text.split_once('=').map_or((text, None), |(name, result)| (name, Some(result)));
    let (result, gives) = match kind {
        MemberKind::Event => (Some("RBXScriptSignal"), result.unwrap_or_default()),
        // Whether it can be nil makes no difference yet.
        _ => (result.map(|result| result.trim_end_matches('?')), ""),
    };
    Some((name, Member { kind, result, gives, deprecated }))
}

impl Api {
    /// A member of a type or of what it inherits from.
    pub fn member(&self, ty: &str, name: &str) -> Option<Member> {
        let mut next = self.types.get(ty);
        while let Some(ty) = next {
            if let Some(member) = ty.members.get(name) {
                return Some(*member);
            }
            next = ty.parent.and_then(|parent| self.types.get(parent));
        }
        None
    }

    /// Whether something of one type is also of the other, as a Part is a BasePart.
    pub fn inherits(&self, ty: &str, other: &str) -> bool {
        let mut next = Some(ty);
        while let Some(ty) = next {
            if ty == other {
                return true;
            }
            next = self.types.get(ty).and_then(|ty| ty.parent);
        }
        false
    }

    /// Whether a more specific class has the member.
    pub fn descendant_has(&self, ty: &str, name: &str) -> bool {
        self.types.get(ty).is_some_and(|ty| {
            ty.children
                .iter()
                .any(|child| self.types[child].members.contains_key(name) || self.descendant_has(child, name))
        })
    }

    /// The names of a type's members, including inherited ones.
    pub fn member_names(&self, ty: &str) -> Vec<&'static str> {
        let mut names = Vec::new();
        let mut next = self.types.get(ty);
        while let Some(ty) = next {
            names.extend(ty.members.iter().filter(|(_, m)| m.deprecated.is_none()).map(|(name, _)| *name));
            next = ty.parent.and_then(|parent| self.types.get(parent));
        }
        names
    }
}

/// The candidate that `name` is most likely a misspelling of.
pub fn closest<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let limit = match name.len() {
        0..=2 => 0,
        3..=7 => 1,
        _ => 2,
    };
    let steps = Steps::default();
    let mut rows = Rows::default();
    candidates
        .into_iter()
        .filter_map(|candidate| {
            steps.tick();
            if candidate == name || candidate.len().abs_diff(name.len()) > limit {
                return None;
            }
            let distance =
                if candidate.eq_ignore_ascii_case(name) { 0 } else { rows.distance(name, candidate, limit)? };
            Some((distance, candidate))
        })
        .min()
        .map(|(_, candidate)| candidate)
}

/// Edit distance, where swapping two neighbours counts as one edit. Nothing if it is more than `limit`.
pub fn distance(a: &str, b: &str, limit: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > limit {
        return None;
    }
    Rows::default().distance(a, b, limit)
}

/// The room for the calculation, because thousands of names can be compared with one.
#[derive(Default)]
struct Rows {
    before: Vec<usize>,
    previous: Vec<usize>,
    row: Vec<usize>,
}

impl Rows {
    fn distance(&mut self, a: &str, b: &str, limit: usize) -> Option<usize> {
        let (a, b) = (a.as_bytes(), b.as_bytes());
        let Self { before, previous, row } = self;
        previous.clear();
        previous.extend(0..=b.len());
        let mut least_before = 0;
        for i in 1..=a.len() {
            row.clear();
            row.push(i);
            let mut least = i;
            for j in 1..=b.len() {
                let mut best =
                    (previous[j - 1] + usize::from(a[i - 1] != b[j - 1])).min(previous[j] + 1).min(row[j - 1] + 1);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    best = best.min(before[j - 2] + 1);
                }
                least = least.min(best);
                row.push(best);
            }
            // Each step only builds on the last two rows, and never gets smaller.
            if least.min(least_before) > limit {
                return None;
            }
            least_before = least;
            std::mem::swap(before, previous);
            std::mem::swap(previous, row);
        }
        Some(previous[b.len()]).filter(|distance| *distance <= limit)
    }
}
