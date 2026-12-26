//! Hints that come from the types that people write. They are only found in a second look, and say so: nobody checks these
//! types while a game runs, so what doesn't fit them can still work.

use std::rc::Rc;

use super::infer::Type;
use super::roblox::closest;
use super::{did_you_mean, Linter};
use crate::ast::*;
use crate::diag::Span;
use crate::possible::{What, FALSE, FUNCTION, NILS, NUMBER, OTHER, TABLE, TEXT, TRUE};
use crate::types::{nth, Field, Meant, Thing};

/// A function of the script, or only its type.
pub(super) enum Signature<'a> {
    Written(&'a Function),
    Meant(Meant<'a>),
}

impl<'a> Linter<'a> {
    /// What the written types say about a value. Only in the second look.
    fn declared(&self, expr: &Expr) -> Option<Meant<'a>> {
        if let Some(note) = self.ast.casts.get(&expr.span) {
            return Some(note.into());
        }
        match &expr.kind {
            ExprKind::Group(inner) => self.declared(inner),
            ExprKind::Local(id) => self.meant[*id].clone(),
            ExprKind::Field(object, name, _) => match self.types.field(&self.declared(object)?, name) {
                Field::Has(meant) => Some(meant),
                _ => None,
            },
            ExprKind::Index(object, _) => Some(self.types.items(&self.declared(object)?)?.1),
            ExprKind::Call(call) => self.result(call, 0),
            _ => None,
        }
    }

    /// The type of one of the values that a call gives back.
    fn result(&self, call: &Call, at: usize) -> Option<Meant<'a>> {
        match self.signature(call)? {
            Signature::Written(func) => nth(func.returns.as_deref()?, at).map(Meant::from),
            Signature::Meant(meant) => self.types.result(&meant, at),
        }
    }

    fn signature(&self, call: &Call) -> Option<Signature<'a>> {
        let written =
            |id: LocalId, name: &Rc<str>| Some(Signature::Written(self.methods.get(&(id, name.clone()))?.func));
        let field = |object: &Expr, name| match self.types.field(&self.declared(object)?, name) {
            Field::Has(meant) => Some(Signature::Meant(meant)),
            _ => None,
        };
        match (&call.method, &call.func.kind) {
            (Some((name, _)), ExprKind::Local(id)) => written(*id, name).or_else(|| field(&call.func, name)),
            (Some((name, _)), _) => field(&call.func, name),
            (None, ExprKind::Local(id)) if self.local_functions.contains_key(id) => {
                Some(Signature::Written(self.local_functions[id]))
            }
            (None, ExprKind::Field(object, name, _)) => match object.kind {
                ExprKind::Local(id) => written(id, name).or_else(|| field(object, name)),
                _ => field(object, name),
            },
            _ => self.declared(&call.func).map(Signature::Meant),
        }
    }

    /// The type of a value, if somebody wrote one. That can be "any" too: then nobody wants to hear about it.
    pub(super) fn declared_type(&self, expr: &Expr) -> Option<Type> {
        if !self.is_second {
            return None;
        }
        let meant = self.declared(expr)?;
        let ty = self.type_of(&meant);
        // After "if x:IsA('Model')" the question says more than the type does.
        if self.flow.value(expr).is_some_and(|value| value.is(OTHER) && matches!(value.what, What::Object(_, false))) {
            return None;
        }
        // After "if type(x) == 'table'" it is something else than its type says.
        let kinds = match ty {
            Type::Unknown => return Some(ty),
            Type::Nil => NILS,
            Type::Bool => TRUE | FALSE,
            Type::Number => NUMBER,
            Type::Str => TEXT,
            Type::Table => TABLE,
            Type::Function => FUNCTION,
            Type::Object(..) => OTHER,
        };
        if self.flow.value(expr).is_some_and(|value| !value.can(kinds)) {
            return Some(Type::Unknown);
        }
        self.lean_on(&meant);
        Some(ty)
    }

    pub(super) fn type_of(&self, meant: &Meant<'a>) -> Type {
        match self.types.one(meant) {
            Some(Thing::Bool) => Type::Bool,
            Some(Thing::Number) => Type::Number,
            Some(Thing::Text) => Type::Str,
            Some(Thing::Object(name)) => Type::Object(name, false),
            Some(Thing::Function(_)) => Type::Function,
            // A table can have a metatable, whatever its type says.
            _ => Type::Unknown,
        }
    }

    /// The next hint is because of this type.
    fn lean_on(&self, meant: &Meant<'a>) {
        if self.leans_on.get().is_none() {
            self.leans_on.set(Some(meant.note.span.start));
        }
    }

    /// Notes the type of each variable of a statement.
    pub(super) fn note_types(&mut self, vars: &[LocalId], values: &[Expr]) {
        if !self.is_second {
            return;
        }
        for (at, var) in vars.iter().enumerate() {
            let local = &self.ast.locals[*var];
            let of_value = || match (values.get(at), values.last()) {
                (Some(value), _) => self.declared(value),
                (None, Some(Expr { kind: ExprKind::Call(call), .. })) => self.result(call, at + 1 - values.len()),
                _ => None,
            };
            self.meant[*var] = match &local.note {
                Some(note) => Some((&**note).into()),
                None if local.assigned() => None,
                None => of_value(),
            };
        }
    }

    /// Notes the types of what a loop goes through.
    pub(super) fn note_items(&mut self, vars: &[LocalId], values: &[Expr]) {
        self.note_types(vars, &[]);
        let ([value], true) = (values, self.is_second) else { return };
        let list = match &value.kind {
            ExprKind::Call(call) if call.method.is_none() => {
                match (self.builtin_path(&call.func).as_deref(), &*call.args) {
                    (Some("pairs" | "ipairs"), [list]) => list,
                    _ => return,
                }
            }
            _ => value,
        };
        let Some((key, item)) = self.declared(list).and_then(|list| self.types.items(&list)) else { return };
        for (var, meant) in vars.iter().zip([key, Some(item)]) {
            let local = &self.ast.locals[*var];
            if local.note.is_none() && !local.assigned() {
                self.meant[*var] = meant;
            }
        }
    }

    /// Reports a field that isn't in the type of a table, if one with nearly the same name is.
    pub(super) fn declared_field(&mut self, object: &Expr, name: &str, span: Span) {
        if !self.is_second {
            return;
        }
        let Some(meant) = self.declared(object) else { return };
        let Field::Missing(names) = self.types.field(&meant, name) else { return };
        if let Some(hint) = closest(name, names) {
            self.lean_on(&meant);
            let message = format!("The type of this table has no '{name}'{}", did_you_mean(Some(hint)));
            self.warn("UnknownMember", span, message);
        }
    }

    /// Checks the values that a function gets.
    pub(super) fn declared_params(&mut self, call: &Call) {
        if !self.is_second || call.args.is_empty() {
            return;
        }
        let Some(signature) = self.signature(call) else { return };
        let skip = usize::from(call.method.is_some());
        for (at, arg) in call.args.iter().enumerate() {
            let (wanted, name) = match &signature {
                Signature::Written(func) => {
                    let Some(id) = func.params.get(at + skip) else { return };
                    let local = &self.ast.locals[*id];
                    (local.note.as_deref().map(Meant::from), Some(local.name.clone()))
                }
                Signature::Meant(meant) => (self.types.param(meant, at + skip), None),
            };
            if let Some(wanted) = wanted {
                let name = name.map_or("This parameter".into(), |name| format!("'{name}'"));
                self.fits(&wanted, arg, &|wanted| format!("{name} takes {wanted}"));
            }
        }
    }

    /// Checks the values that go into variables with a type.
    pub(super) fn declared_values(&mut self, var: LocalId, value: &Expr) {
        if let (Some(note), true) = (&self.ast.locals[var].note, self.is_second) {
            let name = self.name(var);
            self.fits(&(&**note).into(), value, &|wanted| format!("'{name}' takes {wanted}"));
        }
    }

    /// Checks what a function gives back.
    pub(super) fn declared_results(&mut self, values: &[Expr]) {
        let Some(Some(returns)) = self.returns.last().copied() else { return };
        for (at, value) in values.iter().enumerate() {
            if let Some(note) = nth(returns, at) {
                self.fits(&note.into(), value, &|wanted| format!("This function gives back {wanted}"));
            }
        }
    }

    fn fits(&mut self, wanted: &Meant<'a>, value: &Expr, says: &dyn Fn(&str) -> String) {
        self.leans_on.set(None);
        let given = match value.ungrouped().kind {
            ExprKind::Table(_) => Type::Table,
            _ => self.infer(value),
        };
        // "local door: Part = nil" is how people write that it comes later.
        if matches!(given, Type::Unknown | Type::Nil) {
            return;
        }
        if self.types.things(wanted).iter().any(|thing| self.is_one(given, thing)) {
            if let ExprKind::Table(items) = &value.ungrouped().kind {
                self.parts_fit(wanted, items);
            }
            return;
        }
        let words = match self.type_of(wanted) {
            Type::Unknown => format!("'{}'", wanted.note),
            ty => ty.describe(),
        };
        self.leans_on.set(Some(wanted.note.span.start));
        self.warn("TypeMismatch", value.span, format!("{}, but this is {}", says(&words), given.describe()));
    }

    /// Checks what is written into a new table.
    fn parts_fit(&mut self, wanted: &Meant<'a>, items: &[TableItem]) {
        for item in items {
            match item {
                TableItem::Named(name, _, value) => {
                    if let Field::Has(field) = self.types.field(wanted, name) {
                        self.fits(&field, value, &|wanted| format!("'{name}' takes {wanted}"));
                    }
                }
                TableItem::Positional(value) => {
                    if let Some((None, one)) = self.types.items(wanted) {
                        self.fits(&one, value, &|wanted| format!("This list takes {wanted}"));
                    }
                }
                TableItem::Keyed(..) => {}
            }
        }
    }

    /// Checks a value that goes into a field of a table with a type.
    pub(super) fn declared_field_value(&mut self, object: &Expr, name: &str, value: &Expr) {
        if !self.is_second {
            return;
        }
        let Some(meant) = self.declared(object) else { return };
        if let Field::Has(field) = self.types.field(&meant, name) {
            self.fits(&field, value, &|wanted| format!("'{name}' takes {wanted}"));
        }
    }

    /// Whether a value of a type can be such a thing.
    fn is_one(&self, given: Type, thing: &Thing) -> bool {
        match (given, thing) {
            (_, Thing::Any | Thing::Both(_) | Thing::Elsewhere(..)) => true,
            (Type::Bool, Thing::Bool)
            | (Type::Number, Thing::Number)
            | (Type::Str, Thing::Text)
            | (Type::Table, Thing::Table(_))
            | (Type::Function, Thing::Function(_)) => true,
            (Type::Object(given, _), Thing::Object(wanted)) => {
                self.api.inherits(given, wanted) || self.api.inherits(wanted, given)
            }
            _ => false,
        }
    }
}
