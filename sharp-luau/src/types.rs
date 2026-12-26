//! What a written type means: which type a name stands for, what is in a table, and what a function takes and gives back.
//!
//! This is no type checker. It only follows what somebody wrote, one step at a time and only when asked, and everything
//! that it doesn't know is [`Thing::Any`]. It never works out the type of code by itself, and doesn't compare two types
//! with each other. Luau's own `luau-analyze` does all of that. A type of another script is [`Thing::Elsewhere`]: whoever
//! knows the other scripts can go on from there.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::ast::*;
use crate::lint::roblox::{api, Api};

/// A written type, and what the names in it stand for: in `Box<Player>`, the T of `type Box<T> = {Value: T}` is a Player.
#[derive(Clone)]
pub struct Meant<'a> {
    pub note: &'a TypeNote,
    with: Option<Rc<With<'a>>>,
}

struct With<'a> {
    names: &'a [Generic],
    given: &'a [TypeNote],
    /// What the names in `given` stand for.
    outer: Option<Rc<With<'a>>>,
}

/// One of the things that a value of some type can be.
#[derive(Clone)]
pub enum Thing<'a> {
    /// Nobody says, or it isn't followed.
    Any,
    Nil,
    Bool,
    Number,
    Text,
    /// Something that Roblox makes: a class, a data type such as `Vector3`, or `EnumItem`.
    Object(&'static str),
    Table(Meant<'a>),
    Function(Meant<'a>),
    /// `A & B`: all of these at once.
    Both(Meant<'a>),
    /// `Shop.Item`: the module as this script calls it, and the name of the type.
    Elsewhere(&'a str, &'a str),
}

/// What a type says about one of its fields.
pub enum Field<'a> {
    Has(Meant<'a>),
    /// It isn't there. These are.
    Missing(Vec<&'a str>),
    Unknown,
}

/// How many names are followed for one answer. A type can go round in a circle, or double with every step.
const FAR: u32 = 100;

pub struct Types<'a> {
    api: &'static Api,
    /// Nothing for a name that two types have, each in a part of the script.
    aliases: HashMap<&'a str, Option<&'a Alias>>,
    /// The T of `function f<T>(x: T)`. It can be anything.
    open: HashSet<&'a str>,
}

impl<'a> From<&'a TypeNote> for Meant<'a> {
    fn from(note: &'a TypeNote) -> Self {
        Self { note, with: None }
    }
}

impl<'a> Meant<'a> {
    /// A type that is written inside this one.
    fn inner(&self, note: &'a TypeNote) -> Self {
        Self { note, with: self.with.clone() }
    }
}

impl<'a> Types<'a> {
    pub fn new(ast: &'a Ast) -> Self {
        let mut types = Self { api: api(), aliases: HashMap::new(), open: HashSet::new() };
        if ast.types.is_empty() {
            return types;
        }
        ast.main.body.each_stat(&mut |stat| {
            if let StatKind::Type(alias) = &stat.kind {
                types.aliases.entry(&alias.name).and_modify(|one| *one = None).or_insert(Some(alias));
            }
        });
        let functions = ast.functions();
        let open = functions.into_iter().flatten().flat_map(|func| &func.generics).map(|one| &*one.name);
        types.open.extend(open);
        types
    }

    /// Everything that a value of this type can be.
    pub fn things(&self, meant: &Meant<'a>) -> Vec<Thing<'a>> {
        let (mut things, mut left) = (Vec::new(), FAR);
        self.add_things(meant.clone(), &mut left, &mut things);
        things
    }

    /// What a value of this type is if it isn't nil, unless it can be one of several things.
    pub fn one(&self, meant: &Meant<'a>) -> Option<Thing<'a>> {
        let mut things = self.things(meant);
        things.retain(|thing| !matches!(thing, Thing::Nil));
        let first = things.pop()?;
        let is_same = |other: &Thing| match (&first, other) {
            (Thing::Object(a), Thing::Object(b)) => a == b,
            (Thing::Bool, Thing::Bool) | (Thing::Number, Thing::Number) | (Thing::Text, Thing::Text) => true,
            _ => false,
        };
        things.iter().all(is_same).then_some(first)
    }

    fn add_things(&self, meant: Meant<'a>, left: &mut u32, things: &mut Vec<Thing<'a>>) {
        if *left == 0 {
            return things.push(Thing::Any);
        }
        *left -= 1;
        let thing = match &meant.note.kind {
            TypeKind::Nil => Thing::Nil,
            TypeKind::Bool(_) => Thing::Bool,
            TypeKind::Text(_) => Thing::Text,
            TypeKind::Table(_) => Thing::Table(meant),
            TypeKind::Function { .. } => Thing::Function(meant),
            TypeKind::Both(_) => Thing::Both(meant),
            TypeKind::Typeof(_) | TypeKind::Pack(_) | TypeKind::Rest(_) | TypeKind::Generic(_) => Thing::Any,
            TypeKind::Optional(inner) => {
                self.add_things(meant.inner(inner), left, things);
                Thing::Nil
            }
            TypeKind::Union(all) => return all.iter().for_each(|one| self.add_things(meant.inner(one), left, things)),
            TypeKind::Name { module: Some(module), name, args } => {
                let is_enum = &**module == "Enum" && self.api.enums.contains_key(&**name);
                if is_enum {
                    Thing::Object("EnumItem")
                } else if args.is_empty() {
                    Thing::Elsewhere(module, name)
                } else {
                    Thing::Any
                }
            }
            TypeKind::Name { module: None, name, args } => match self.look_up(&meant, name, args) {
                Some(Some(next)) => return self.add_things(next, left, things),
                Some(None) => Thing::Any,
                None => self.built_in(name),
            },
        };
        things.push(thing);
    }

    /// The type that a name stands for in this script. Some(None) if the script gives it a meaning that isn't known.
    fn look_up(&self, meant: &Meant<'a>, name: &str, args: &'a [TypeNote]) -> Option<Option<Meant<'a>>> {
        if let Some(with) = &meant.with {
            if let Some(at) = with.names.iter().position(|one| &*one.name == name) {
                // One "..." in front can take several of them.
                let is_clear = !with.names[..=at].iter().any(|one| one.is_pack);
                let given = with.given.get(at).filter(|_| is_clear);
                return Some(given.map(|note| Meant { note, with: with.outer.clone() }));
            }
        }
        if self.open.contains(name) {
            return Some(None);
        }
        let alias = (*self.aliases.get(name)?).and_then(|alias| Some((alias, alias.value.as_ref()?)));
        Some(alias.map(|(alias, value)| {
            let with = With { names: &alias.generics, given: args, outer: meant.with.clone() };
            Meant { note: value, with: Some(Rc::new(with)) }
        }))
    }

    fn built_in(&self, name: &str) -> Thing<'a> {
        match name {
            "nil" => Thing::Nil,
            "boolean" => Thing::Bool,
            "number" => Thing::Number,
            "string" => Thing::Text,
            _ => self.api.types.get_key_value(name).map_or(Thing::Any, |(name, _)| Thing::Object(name)),
        }
    }

    /// The type of a field, if the value is a table.
    pub fn field(&self, meant: &Meant<'a>, name: &str) -> Field<'a> {
        self.near_field(meant, name, 0)
    }

    fn near_field(&self, meant: &Meant<'a>, name: &str, depth: u32) -> Field<'a> {
        match self.one(meant) {
            Some(Thing::Table(table)) => {
                let TypeKind::Table(fields) = &table.note.kind else { return Field::Unknown };
                let mut names = Vec::new();
                let mut is_open = false;
                for field in fields {
                    match &field.key {
                        TypeKey::Name(one) if &**one == name => return Field::Has(table.inner(&field.value)),
                        TypeKey::Name(one) => names.push(&**one),
                        TypeKey::Of(_) | TypeKey::List => is_open = true,
                    }
                }
                if is_open {
                    Field::Unknown
                } else {
                    Field::Missing(names)
                }
            }
            Some(Thing::Both(both)) if depth < 10 => {
                let TypeKind::Both(parts) = &both.note.kind else { return Field::Unknown };
                let mut found = parts.iter().map(|part| self.near_field(&both.inner(part), name, depth + 1));
                found.find(|field| matches!(field, Field::Has(_))).unwrap_or(Field::Unknown)
            }
            _ => Field::Unknown,
        }
    }

    /// The types of the keys and the values of a table that holds many of the same kind. A list has no type for its keys:
    /// they are numbers.
    pub fn items(&self, meant: &Meant<'a>) -> Option<(Option<Meant<'a>>, Meant<'a>)> {
        let Some(Thing::Table(table)) = self.one(meant) else { return None };
        let TypeKind::Table(fields) = &table.note.kind else { return None };
        let [TypeField { key, value, .. }] = fields.as_slice() else { return None };
        match key {
            TypeKey::Name(_) => None,
            TypeKey::Of(key) => Some((Some(table.inner(key)), table.inner(value))),
            TypeKey::List => Some((None, table.inner(value))),
        }
    }

    /// The type of a parameter, counted from 0, if the value is a function.
    pub fn param(&self, meant: &Meant<'a>, at: usize) -> Option<Meant<'a>> {
        let Some(Thing::Function(function)) = self.one(meant) else { return None };
        let TypeKind::Function { params, .. } = &function.note.kind else { return None };
        let is_plain = |note: &TypeNote| !matches!(note.kind, TypeKind::Rest(_) | TypeKind::Generic(_));
        params.get(at).filter(|note| is_plain(note)).map(|note| function.inner(note))
    }

    /// The type of one of the values that a function gives back, counted from 0, if the value is a function.
    pub fn result(&self, meant: &Meant<'a>, at: usize) -> Option<Meant<'a>> {
        let Some(Thing::Function(function)) = self.one(meant) else { return None };
        let TypeKind::Function { returns, .. } = &function.note.kind else { return None };
        nth(returns, at).map(|note| function.inner(note))
    }
}

/// The type of one value of several, counted from 0.
pub fn nth(pack: &TypeNote, at: usize) -> Option<&TypeNote> {
    match &pack.kind {
        TypeKind::Pack(all) => {
            all.get(at).filter(|note| !matches!(note.kind, TypeKind::Rest(_) | TypeKind::Generic(_)))
        }
        TypeKind::Rest(_) | TypeKind::Generic(_) => None,
        _ => (at == 0).then_some(pack),
    }
}
