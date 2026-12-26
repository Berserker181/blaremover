//! The way to an object of the game, as a script writes it: `script.Parent.Shop`, over names for a part of it, and through
//! `WaitForChild` and `FindFirstChild`.
//!
//! This only reads the script. What is at the end of a way is told by the places of all scripts: see `game/places.rs`.

use std::sync::Arc;

use crate::ast::{BinOp, Expr, ExprKind, LocalId};
use crate::flow::Flow;

/// Names for names further than this aren't followed.
const DEEP: usize = 8;

/// Where the way to an object begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Base {
    Game,
    /// The script itself.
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

/// Puts it together with the same one, if that is there already. Gives its number.
pub fn add_need(all: &mut Vec<Need>, need: Need) -> usize {
    let is_same =
        |other: &Need| (other.base, &other.steps, other.is_certain) == (need.base, &need.steps, need.is_certain);
    if let Some(same) = all.iter().position(is_same) {
        let places = &mut all[same].at;
        for at in need.at {
            if !places.contains(&at) {
                places.push(at);
            }
        }
        return same;
    }
    all.push(need);
    all.len() - 1
}

/// What has to be known to follow a way.
pub struct Ways<'w, 't> {
    /// The value of a variable, if it only ever gets one.
    pub value: &'w dyn Fn(LocalId) -> Option<&'t Expr>,
    /// The one text that something can be.
    pub name: &'w dyn Fn(&'t Expr) -> Option<Arc<str>>,
}

/// A way that ends at a parent, or doesn't go anywhere, leads to nobody whose name is known.
pub fn is_nobody(steps: &[Arc<str>]) -> bool {
    steps.last().is_none_or(|last| &**last == "Parent")
}

/// A text that stands there.
pub fn written(expr: &Expr) -> Option<Arc<str>> {
    match &expr.ungrouped().kind {
        ExprKind::Str(text) => std::str::from_utf8(text).ok().map(Into::into),
        _ => None,
    }
}

/// Whether a text can be worked out, as in `"Shop" .. "Data"`.
pub fn is_made(expr: &Expr) -> bool {
    matches!(expr.ungrouped().kind, ExprKind::Local(_) | ExprKind::Binary(BinOp::Concat, ..) | ExprKind::Interp(..))
}

/// The one text that this can be.
pub fn name(expr: &Expr, flow: &Flow) -> Option<Arc<str>> {
    if is_made(expr) {
        return std::str::from_utf8(flow.gives(expr)?.single_text()?).ok().map(Into::into);
    }
    written(expr)
}

impl<'t> Ways<'_, 't> {
    /// Adds the names on the way to `steps`, and says where it begins.
    pub fn to(&self, expr: &'t Expr, steps: &mut Vec<Arc<str>>, depth: usize) -> Base {
        match &expr.kind {
            ExprKind::Group(inner) => self.to(inner, steps, depth),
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
                let base = self.to(object, steps, depth);
                steps.push((&**name).into());
                base
            }
            ExprKind::Index(object, key) => {
                let base = self.to(object, steps, depth);
                if let Some(name) = (self.name)(key) {
                    steps.push(name);
                    return base;
                }
                steps.clear();
                Base::Unknown
            }
            ExprKind::Call(call) => {
                let name = call.args.first().and_then(|arg| (self.name)(arg)).filter(|name| !name.is_empty());
                let base = self.to(&call.func, steps, depth);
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
            ExprKind::Local(id) => match (self.value)(*id) {
                Some(value) if depth < DEEP => self.to(value, steps, depth + 1),
                _ => Base::Unknown,
            },
            ExprKind::Str(text) => {
                let text = std::str::from_utf8(text).ok().filter(|text| !text.is_empty());
                text.map_or(Base::Unknown, |text| to_text(text, steps))
            }
            _ => {
                steps.clear();
                Base::Unknown
            }
        }
    }
}

/// `require("./Shop")`, as Luau reads it.
fn to_text(text: &str, steps: &mut Vec<Arc<str>>) -> Base {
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
