//! The types that people write next to their code. They do nothing at run time, and nobody checks them there: a player
//! can send anything, whatever the type of a parameter says. They only tell what somebody meant.

use std::fmt::{self, Display, Formatter};
use std::rc::Rc;

use crate::ast::Expr;
use crate::diag::Span;

/// One type, just as it is written.
#[derive(Debug)]
pub struct TypeNote {
    pub kind: TypeKind,
    pub span: Span,
}

#[derive(Debug)]
pub enum TypeKind {
    Nil,
    Bool(bool),
    /// This very text.
    Text(Rc<[u8]>),
    /// `Name`, `module.Name` or `Name<A, B>`: a type of Luau, of Roblox, of this script or of another one.
    Name {
        module: Option<Rc<str>>,
        name: Rc<str>,
        args: Vec<TypeNote>,
    },
    /// The type of an expression, which never runs. It isn't in the tree.
    Typeof(Box<Expr>),
    /// `T?`
    Optional(Box<TypeNote>),
    /// `A | B`
    Union(Vec<TypeNote>),
    /// `A & B`
    Both(Vec<TypeNote>),
    Table(Vec<TypeField>),
    Function {
        generics: Vec<Generic>,
        params: Vec<TypeNote>,
        returns: Box<TypeNote>,
    },
    /// `(A, B)`: several values, or none.
    Pack(Vec<TypeNote>),
    /// `...T`: any number of values.
    Rest(Box<TypeNote>),
    /// `T...`
    Generic(Rc<str>),
}

#[derive(Debug)]
pub struct TypeField {
    /// "read" or "write", if it isn't both.
    pub access: Option<Rc<str>>,
    pub key: TypeKey,
    pub value: TypeNote,
}

#[derive(Debug)]
pub enum TypeKey {
    Name(Rc<str>),
    /// `[K]: V`
    Of(TypeNote),
    /// `{V}`
    List,
}

/// `T` or `T...` in `<T, U...>`.
#[derive(Debug)]
pub struct Generic {
    pub name: Rc<str>,
    pub is_pack: bool,
}

/// `type Name<T> = value`
#[derive(Debug)]
pub struct Alias {
    pub name: Rc<str>,
    pub generics: Vec<Generic>,
    /// Nothing for a type function, which only the type checker runs.
    pub value: Option<TypeNote>,
    pub is_exported: bool,
}

fn list<T: Display>(f: &mut Formatter, items: &[T], between: &str) -> fmt::Result {
    for (at, item) in items.iter().enumerate() {
        write!(f, "{}{item}", if at == 0 { "" } else { between })?;
    }
    Ok(())
}

impl TypeNote {
    /// Inside a union, an intersection or before a "?".
    fn is_long(&self) -> bool {
        matches!(self.kind, TypeKind::Union(_) | TypeKind::Both(_) | TypeKind::Function { .. })
    }
}

/// In parentheses if it needs them.
struct Piece<'t>(&'t TypeNote);

impl Display for Piece<'_> {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        if self.0.is_long() {
            write!(f, "({})", self.0)
        } else {
            write!(f, "{}", self.0)
        }
    }
}

impl Display for TypeNote {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        let pieces = |all: &'_ [TypeNote], f: &mut Formatter, between| {
            list(f, &all.iter().map(Piece).collect::<Vec<_>>(), between)
        };
        match &self.kind {
            TypeKind::Nil => f.write_str("nil"),
            TypeKind::Bool(value) => write!(f, "{value}"),
            TypeKind::Text(text) => write!(f, "\"{}\"", String::from_utf8_lossy(text)),
            TypeKind::Name { module, name, args } => {
                if let Some(module) = module {
                    write!(f, "{module}.")?;
                }
                f.write_str(name)?;
                if !args.is_empty() {
                    f.write_str("<")?;
                    list(f, args, ", ")?;
                    f.write_str(">")?;
                }
                Ok(())
            }
            TypeKind::Typeof(_) => f.write_str("typeof(...)"),
            TypeKind::Optional(inner) => write!(f, "{}?", Piece(inner)),
            TypeKind::Union(all) => pieces(all, f, " | "),
            TypeKind::Both(all) => pieces(all, f, " & "),
            TypeKind::Table(fields) => {
                f.write_str("{")?;
                list(f, fields, ", ")?;
                f.write_str("}")
            }
            TypeKind::Function { generics, params, returns } => {
                if !generics.is_empty() {
                    f.write_str("<")?;
                    list(f, generics, ", ")?;
                    f.write_str(">")?;
                }
                f.write_str("(")?;
                list(f, params, ", ")?;
                write!(f, ") -> {returns}")
            }
            TypeKind::Pack(all) => {
                f.write_str("(")?;
                list(f, all, ", ")?;
                f.write_str(")")
            }
            TypeKind::Rest(inner) => write!(f, "...{inner}"),
            TypeKind::Generic(name) => write!(f, "{name}..."),
        }
    }
}

impl Display for TypeField {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        if let Some(access) = &self.access {
            write!(f, "{access} ")?;
        }
        match &self.key {
            TypeKey::Name(name) => write!(f, "{name}: ")?,
            TypeKey::Of(key) => write!(f, "[{key}]: ")?,
            TypeKey::List => {}
        }
        write!(f, "{}", self.value)
    }
}

impl Display for Generic {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        write!(f, "{}{}", self.name, if self.is_pack { "..." } else { "" })
    }
}
