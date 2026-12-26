//! What the answer to a condition tells about the values in it. This is the only place that says so: whoever wants to
//! know what holds after `if x then` asks here.
//!
//! It looks at one condition by itself. Where its answer still counts is up to the paths ([`crate::paths`]).

use crate::ast::*;

/// Something that holds for a value. The `bool` says whether it holds or the opposite does.
#[derive(Clone, Copy, Debug)]
pub enum Fact<'t> {
    /// It counts as true, so it is neither nil nor false.
    True(bool),
    /// It isn't nil.
    There(bool),
    /// What "type" or "typeof" says.
    Type(&'t str, bool),
    /// `x:IsA("Model")` said yes.
    IsA(&'t str),
    /// It equals another value of the script, which is never `nil` written down: that is [`Self::There`].
    Equal(&'t Expr, bool),
    Below {
        limit: &'t Expr,
        or_equal: bool,
        /// The answer was no, and every comparison with "not a number" gives a no.
        or_nan: bool,
    },
    Above {
        limit: &'t Expr,
        or_equal: bool,
        or_nan: bool,
    },
    /// `list[x]` has something.
    Member(&'t Expr, bool),
    /// `table.find(list, x)` finds it.
    Listed(&'t Expr, bool),
}

/// Tells what follows from the answer to a condition, from left to right. A no to `a and b` tells nothing about either
/// of them, but the paths ask about each one on its own.
pub fn tells<'t>(cond: &'t Expr, answer: bool, tell: &mut dyn FnMut(&'t Expr, Fact<'t>)) {
    match &cond.kind {
        ExprKind::Group(inner) => tells(inner, answer, tell),
        ExprKind::Let(_, value) => tells(value, answer, tell),
        ExprKind::Unary(UnOp::Not, inner) => tells(inner, !answer, tell),
        ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
            if answer == (*op == BinOp::And) {
                tells(a, answer, tell);
                tells(b, answer, tell);
            }
        }
        ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) => {
            equal(a.ungrouped(), b.ungrouped(), answer == (*op == BinOp::Eq), tell);
        }
        ExprKind::Binary(op @ (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge), a, b) => {
            let (a, b) = (a.ungrouped(), b.ungrouped());
            let is_less = matches!(op, BinOp::Lt | BinOp::Le) == answer;
            let or_equal = matches!(op, BinOp::Le | BinOp::Ge) == answer;
            let mut side = |subject: &'t Expr, limit: &'t Expr, is_less: bool| {
                if subject.place().is_some() {
                    let or_nan = !answer;
                    tell(
                        subject,
                        if is_less {
                            Fact::Below { limit, or_equal, or_nan }
                        } else {
                            Fact::Above { limit, or_equal, or_nan }
                        },
                    );
                }
            };
            side(a, b, is_less);
            side(b, a, !is_less);
        }
        ExprKind::Call(call) => {
            if let (Some("find"), [list, value]) = (library(call, "table"), &call.args[..]) {
                if value.place().is_some() {
                    tell(value, Fact::Listed(list, answer));
                }
            }
            if let (Some((name, _)), [Expr { kind: ExprKind::Str(class), .. }], true) =
                (&call.method, &call.args[..], answer)
            {
                if let ("IsA", Some(_), Ok(class)) = (&**name, call.func.place(), std::str::from_utf8(class)) {
                    tell(&call.func, Fact::IsA(class));
                }
            }
        }
        _ if cond.place().is_some() => {
            tell(cond, Fact::True(answer));
            member(cond, answer, tell);
        }
        _ => {}
    }
}

/// Tells which call said yes, or no, if that follows from the answer to a condition.
pub fn answers(cond: &Expr, answer: bool) -> Option<(&Call, bool)> {
    let cond = cond.ungrouped();
    match &cond.kind {
        ExprKind::Call(call) => Some((call, answer)),
        ExprKind::Let(_, value) => answers(value, answer),
        ExprKind::Unary(UnOp::Not, inner) => answers(inner, !answer),
        ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) => {
            let is = answer == (*op == BinOp::Eq);
            let (a, b) = (a.ungrouped(), b.ungrouped());
            let (call, other) = if matches!(a.kind, ExprKind::Call(_)) { (a, b) } else { (b, a) };
            let ExprKind::Call(call) = &call.kind else { return None };
            match other.kind {
                ExprKind::Bool(true) if is => Some((call, true)),
                // Something that is there and isn't "false" is a yes. Functions that look something up give nil for a no.
                ExprKind::Nil => Some((call, !is)),
                ExprKind::Bool(false) if is => Some((call, false)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// `list[x]` is there, so x is one of its keys.
fn member<'t>(found: &'t Expr, is: bool, tell: &mut dyn FnMut(&'t Expr, Fact<'t>)) {
    if let ExprKind::Index(list, key) = &found.kind {
        if key.place().is_some() {
            tell(key, Fact::Member(list, is));
        }
    }
}

fn equal<'t>(a: &'t Expr, b: &'t Expr, is: bool, tell: &mut dyn FnMut(&'t Expr, Fact<'t>)) {
    for (one, other) in [(a, b), (b, a)] {
        match (&one.kind, &other.kind) {
            (ExprKind::Call(call), ExprKind::Str(name)) if call.method.is_none() => {
                let is_type = matches!(&call.func.kind, ExprKind::Global(name) if matches!(&**name, "type" | "typeof"));
                if let (true, [value], Ok(name)) = (is_type, &call.args[..], std::str::from_utf8(name)) {
                    if value.place().is_some() {
                        tell(value, Fact::Type(name, is));
                    }
                }
            }
            (_, ExprKind::Nil) if one.place().is_some() => {
                tell(one, Fact::There(!is));
                member(one, !is, tell);
            }
            // "table.find" gives a place or nil.
            (ExprKind::Call(_), ExprKind::Nil) => tells(one, !is, tell),
            _ if one.place().is_some() && !matches!(other.kind, ExprKind::Call(_)) => tell(one, Fact::Equal(other, is)),
            _ => {}
        }
    }
}

/// The name of a function that is taken out of this library right where it is called.
fn library<'t>(call: &'t Call, wanted: &str) -> Option<&'t str> {
    match &call.func.kind {
        ExprKind::Field(library, name, _) if call.method.is_none() => {
            matches!(&library.kind, ExprKind::Global(library) if &**library == wanted).then_some(&**name)
        }
        _ => None,
    }
}
