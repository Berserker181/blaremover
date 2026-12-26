//! The checks on expressions, members and calls.

use std::rc::Rc;

use super::infer::{same, Type};
use super::roblox::{closest, MemberKind};
use super::{arguments, deprecation, did_you_mean, Linter, Use};
use crate::ast::*;
use crate::diag::{Severity, Span};
use crate::stdlib::{format::count_values, pattern};

/// The fewest and the most arguments of built-in functions.
pub(super) const ARGUMENTS: &[(&str, usize, usize)] = &[
    ("assert", 1, ANY),
    ("ipairs", 1, 1),
    ("next", 1, 2),
    ("pairs", 1, 1),
    ("pcall", 1, ANY),
    ("rawequal", 2, 2),
    ("rawget", 2, 2),
    ("rawlen", 1, 1),
    ("rawset", 3, 3),
    ("require", 1, 1),
    ("select", 1, ANY),
    ("setmetatable", 2, 2),
    ("tonumber", 1, 2),
    ("tostring", 1, 1),
    ("type", 1, 1),
    ("typeof", 1, 1),
    ("xpcall", 2, ANY),
    ("math.abs", 1, 1),
    ("math.atan2", 2, 2),
    ("math.ceil", 1, 1),
    ("math.clamp", 3, 3),
    ("math.cos", 1, 1),
    ("math.deg", 1, 1),
    ("math.floor", 1, 1),
    ("math.fmod", 2, 2),
    ("math.lerp", 3, 3),
    ("math.max", 1, ANY),
    ("math.min", 1, ANY),
    ("math.noise", 1, 3),
    ("math.pow", 2, 2),
    ("math.rad", 1, 1),
    ("math.random", 0, 2),
    ("math.round", 1, 1),
    ("math.sign", 1, 1),
    ("math.sin", 1, 1),
    ("math.sqrt", 1, 1),
    ("math.tan", 1, 1),
    ("string.byte", 1, 3),
    ("string.find", 2, 4),
    ("string.format", 1, ANY),
    ("string.gmatch", 2, 2),
    ("string.gsub", 3, 4),
    ("string.len", 1, 1),
    ("string.lower", 1, 1),
    ("string.match", 2, 3),
    ("string.rep", 2, 3),
    ("string.reverse", 1, 1),
    ("string.split", 1, 2),
    ("string.sub", 2, 3),
    ("string.upper", 1, 1),
    ("table.clear", 1, 1),
    ("table.clone", 1, 1),
    ("table.concat", 1, 4),
    ("table.create", 1, 2),
    ("table.find", 2, 3),
    ("table.freeze", 1, 1),
    ("table.insert", 2, 3),
    ("table.isfrozen", 1, 1),
    ("table.move", 4, 5),
    ("table.remove", 1, 2),
    ("table.sort", 1, 2),
    ("table.unpack", 1, 3),
    ("task.cancel", 1, 1),
    ("task.defer", 1, ANY),
    ("task.delay", 2, ANY),
    ("task.spawn", 1, ANY),
    ("task.wait", 0, 1),
];

const ANY: usize = usize::MAX;

/// Functions that do nothing but compute a result.
const PURE_GLOBALS: [&str; 6] = ["tostring", "tonumber", "type", "typeof", "select", "rawlen"];
const PURE_LIBRARIES: [&str; 5] = ["string", "bit32", "utf8", "vector", "math"];
const PURE_TABLE: [&str; 6] = ["concat", "find", "unpack", "clone", "pack", "create"];
const PURE_TYPES: [&str; 5] = ["CFrame", "Vector3", "Vector2", "Color3", "UDim2"];

/// Methods whose argument is the name of a class.
const TAKES_CLASS: [&str; 5] =
    ["IsA", "FindFirstChildOfClass", "FindFirstChildWhichIsA", "FindFirstAncestorOfClass", "FindFirstAncestorWhichIsA"];

#[derive(Clone, Copy, PartialEq)]
enum Access {
    Read,
    Call,
    Assign,
}

fn literal(expr: Option<&Expr>) -> Option<&Rc<[u8]>> {
    match &expr?.ungrouped().kind {
        ExprKind::Str(text) => Some(text),
        _ => None,
    }
}

impl Linter<'_> {
    pub(super) fn expr(&mut self, expr: &Expr) {
        self.steps.tick();
        match &expr.kind {
            ExprKind::Global(name) => self.use_global(name, expr.span, Use::Read),
            ExprKind::Field(object, name, span) => {
                self.needed(object);
                self.member(object, name, *span, Access::Read);
            }
            ExprKind::Index(object, key) => {
                self.needed(object);
                self.expr(key);
                self.indexed(object, None);
            }
            ExprKind::Call(call) => self.call(call, expr.span),
            ExprKind::Function(func) => self.function(func),
            ExprKind::Table(items) => self.table(items),
            ExprKind::Unary(op, inner) => {
                self.expr(inner);
                let ty = self.infer(inner);
                let bad = match op {
                    UnOp::Not => false,
                    UnOp::Len => {
                        matches!(ty, Type::Nil | Type::Bool | Type::Number | Type::Function | Type::Object(..))
                    }
                    UnOp::Neg => matches!(ty, Type::Nil | Type::Bool | Type::Function | Type::Table),
                };
                if bad {
                    let what = if *op == UnOp::Len { "taking its length" } else { "negating it" };
                    self.error("TypeMismatch", expr.span, format!("This is {}, and {what} fails", ty.describe()));
                }
            }
            ExprKind::Binary(op, a, b) => {
                self.expr(a);
                self.expr(b);
                self.operands(*op, a, b, expr.span);
            }
            ExprKind::IfElse(parts) => {
                self.with_condition(&parts[0], |lint| lint.expr(&parts[1]));
                self.expr(&parts[2]);
            }
            ExprKind::Interp(_, values) => values.iter().for_each(|value| self.expr(value)),
            ExprKind::Group(inner) | ExprKind::Let(_, inner) => self.expr(inner),
            ExprKind::Nil
            | ExprKind::Bool(_)
            | ExprKind::Number(_)
            | ExprKind::Str(_)
            | ExprKind::Vararg
            | ExprKind::Local(_)
            | ExprKind::Error => {}
        }
    }

    /// Visits an expression that is about to be called or indexed.
    fn needed(&mut self, expr: &Expr) {
        match &expr.kind {
            ExprKind::Global(name) => self.use_global(name, expr.span, Use::Needed),
            _ => self.expr(expr),
        }
    }

    /// Visits an expression that is assigned to.
    pub(super) fn target(&mut self, expr: &Expr) {
        match &expr.kind {
            ExprKind::Global(name) => self.use_global(name, expr.span, Use::Write),
            ExprKind::Field(object, name, span) => {
                self.needed(object);
                self.member(object, name, *span, Access::Assign);
            }
            ExprKind::Index(object, key) => {
                self.needed(object);
                self.expr(key);
                self.indexed(object, None);
            }
            _ => {}
        }
    }

    fn table(&mut self, items: &[TableItem]) {
        let mut position = 0;
        let mut keys: Vec<(Vec<u8>, Span)> = Vec::new();
        for item in items {
            let (key, span) = match item {
                TableItem::Positional(value) => {
                    self.expr(value);
                    position += 1;
                    (Some(position.to_string().into_bytes()), value.span)
                }
                TableItem::Named(name, span, value) => {
                    self.expr(value);
                    (Some([b"'", name.as_bytes(), b"'"].concat()), *span)
                }
                TableItem::Keyed(key, value) => {
                    self.expr(key);
                    self.expr(value);
                    if self.infer(key) == Type::Nil {
                        self.error("TypeMismatch", key.span, "This key is nil, which a table cannot have");
                    }
                    let text = match &key.kind {
                        ExprKind::Str(name) => Some([b"'", &name[..], b"'"].concat()),
                        ExprKind::Number(n) => Some(n.to_string().into_bytes()),
                        _ => None,
                    };
                    (text, key.span)
                }
            };
            let Some(key) = key else { continue };
            if let Some((_, first)) = keys.iter().find(|(other, _)| *other == key) {
                let line = self.lines.line(first.start);
                let text = String::from_utf8_lossy(&key).into_owned();
                self.warn(
                    "TableLiteral",
                    span,
                    format!("The key {text} is already set on line {line}; one of them is lost"),
                );
            } else if keys.len() < 1000 {
                // Longer tables are data, and comparing all keys gets slow.
                keys.push((key, span));
            }
        }
    }

    /// Reports indexing a value that has no members.
    fn indexed(&mut self, object: &Expr, member: Option<&str>) -> Type {
        self.leans_on.set(None);
        let ty = self.infer(object);
        if matches!(ty, Type::Nil | Type::Bool | Type::Number | Type::Function) {
            let name = member.map_or("a member".into(), |name| format!("'{name}'"));
            let what = match &object.kind {
                ExprKind::Local(id) if ty == Type::Nil => format!("'{}' is always nil here", self.name(*id)),
                _ => format!("This is {}", ty.describe()),
            };
            self.error("TypeMismatch", object.span, format!("{what}, so getting {name} from it fails"));
        }
        ty
    }

    /// Checks `object.name`.
    fn member(&mut self, object: &Expr, name: &Rc<str>, span: Span, access: Access) {
        match &object.kind {
            ExprKind::Global(library) if self.is_builtin(library) => {
                if &**library == "Enum" {
                    if !self.api.enums.contains_key(&**name) {
                        let hint = closest(name, self.api.enums.keys().copied());
                        self.unknown_member(span, format!("There is no enum named '{name}'"), hint);
                    }
                    return;
                }
                if let Some(members) = self.api.libraries.get(&**library) {
                    match members.get(&**name) {
                        _ if access == Access::Assign => {
                            self.error(
                                "ReadOnlyMember",
                                span,
                                format!("'{library}' is built in, and its members cannot be changed"),
                            );
                        }
                        Some(Some(replacement)) => {
                            self.warn("DeprecatedApi", span, deprecation(&format!("{library}.{name}"), replacement));
                        }
                        Some(None) => {}
                        None if self.only_errors && access != Access::Call => {}
                        None => {
                            let hint = did_you_mean(closest(name, members.keys().copied()));
                            let severity = if access == Access::Call { Severity::Error } else { Severity::Warning };
                            self.report(
                                severity,
                                "UnknownMember",
                                span,
                                format!("'{library}' has no member '{name}'{hint}"),
                            );
                        }
                    }
                    return;
                }
            }
            ExprKind::Field(root, name_of_enum, _) if matches!(&root.kind, ExprKind::Global(g) if &**g == "Enum" && self.is_builtin(g)) =>
            {
                if let Some(items) = self.api.enums.get(&**name_of_enum) {
                    if !items.contains_key(&**name) {
                        let hint = closest(name, items.keys().copied());
                        self.unknown_member(span, format!("'Enum.{name_of_enum}' has no item '{name}'"), hint);
                    }
                }
                return;
            }
            _ => {}
        }
        let Type::Object(ty, exact) = self.indexed(object, Some(name)) else {
            return self.declared_field(object, name, span);
        };
        let is_class = self.api.types[ty].is_class;
        let Some(member) = self.api.member(ty, name) else {
            // The members of an enum depend on which one it is.
            if matches!(ty, "Enum" | "Enums") {
                return;
            }
            // A name that is only read may be that of a child.
            let maybe = is_class && (access == Access::Read || (!exact && self.api.descendant_has(ty, name)));
            if !maybe {
                let hint = closest(name, self.api.member_names(ty));
                self.unknown_member(span, format!("{ty} has no member '{name}'"), hint);
            }
            return;
        };
        if let Some(replacement) = member.deprecated {
            self.warn("DeprecatedApi", span, deprecation(name, replacement));
        }
        if access == Access::Assign {
            let message = match member.kind {
                MemberKind::Property | MemberKind::Callback => return,
                MemberKind::ReadOnly if is_class => format!("'{name}' of {ty} cannot be changed by scripts"),
                MemberKind::ReadOnly => {
                    format!("'{name}' of a {ty} cannot be changed; make a new {ty} and assign that instead")
                }
                MemberKind::Event => format!("'{name}' is an event; use '{name}:Connect(...)'"),
                MemberKind::Method => format!("'{name}' is a method of {ty} and cannot be replaced"),
            };
            self.error("ReadOnlyMember", span, message);
        }
    }

    /// The reference leaves out some names that exist, so without a similar
    /// name this is not certain.
    fn unknown_member(&mut self, span: Span, message: String, hint: Option<&str>) {
        match hint {
            Some(_) => self.error("UnknownMember", span, message + &did_you_mean(hint)),
            None => self.warn("UnknownMember", span, message + ", according to Roblox's reference"),
        }
    }

    /// Checks a value that is assigned to a property of a known type.
    pub(super) fn assigned_value(&mut self, target: &Expr, value: &Expr) {
        const FIXED: [&str; 8] = ["Vector3", "Vector2", "CFrame", "Color3", "BrickColor", "UDim2", "UDim", "Rect"];
        self.leans_on.set(None);
        if let ExprKind::Local(id) = target.kind {
            return self.declared_values(id, value);
        }
        let ExprKind::Field(object, name, _) = &target.kind else { return };
        self.declared_field_value(object, name, value);
        let Type::Object(owner, _) = self.infer(object) else { return };
        let (Some(member), given) = (self.api.member(owner, name), self.infer(value)) else { return };
        let Some(wanted) = member.result.filter(|ty| FIXED.contains(ty)) else { return };
        let wrong = match given {
            Type::Unknown | Type::Nil => false,
            Type::Object(ty, _) => ty != wanted,
            _ => true,
        };
        if wrong && member.kind == MemberKind::Property {
            let message = format!("'{name}' takes a {wanted}, but this is {}", given.describe());
            self.error("TypeMismatch", value.span, message);
        }
    }

    fn call(&mut self, call: &Call, span: Span) {
        if let Some((name, name_span)) = &call.method {
            self.needed(&call.func);
            self.method(call, name, *name_span);
        } else {
            match &call.func.kind {
                ExprKind::Field(object, name, name_span) => {
                    self.needed(object);
                    self.member(object, name, *name_span, Access::Call);
                    self.dot_call(object, name, *name_span, &call.args);
                }
                _ => self.needed(&call.func),
            }
            let ty = self.infer(&call.func);
            if !matches!(ty, Type::Unknown | Type::Function) {
                let what = match &call.func.kind {
                    ExprKind::Local(id) => format!("'{}' is {}", self.name(*id), ty.describe()),
                    _ => format!("This is {}", ty.describe()),
                };
                self.error("TypeMismatch", call.func.span, format!("{what}, and calling it fails"));
            }
        }
        // expect(function() return position * nil end).to.throw()
        let wants_error = matches!(&call.func.kind, ExprKind::Global(name) if &**name == "expect");
        self.meant_to_fail += u32::from(wants_error);
        self.given_by_event(call);
        call.args.iter().for_each(|arg| self.expr(arg));
        self.meant_to_fail -= u32::from(wants_error);
        self.declared_params(call);
        if call.method.is_none() {
            if let Some(path) = self.builtin_path(&call.func) {
                self.builtin_call(&path, call, span);
            } else {
                self.own_call(call, span);
            }
        }
    }

    /// Checks `object.name(...)` for a method that needs a `:`.
    fn dot_call(&mut self, object: &Expr, name: &Rc<str>, span: Span, args: &[Expr]) {
        if args.first().is_some_and(|first| same(first, object)) {
            return;
        }
        match self.infer(object) {
            Type::Object(ty, _) => {
                if self.api.member(ty, name).is_some_and(|member| member.is_method()) {
                    let message = format!("'{name}' is a method, so it has to be called with a colon: ':{name}(...)'");
                    self.error("MethodCall", span, message);
                }
            }
            _ => {
                let ExprKind::Local(id) = object.kind else { return };
                let Some(method) = self.methods.get(&(id, name.clone())) else { return };
                if method.is_method && args.is_empty() {
                    let line = self.lines.line(method.span.start);
                    let message =
                        format!("'{name}' was defined with ':' on line {line}; called with '.', its 'self' is nil");
                    self.warn("MethodCall", span, message);
                }
            }
        }
    }

    /// Checks `object:name(...)`.
    fn method(&mut self, call: &Call, name: &Rc<str>, span: Span) {
        let ty = self.indexed(&call.func, Some(name));
        match ty {
            Type::Object(ty, exact) => self.object_method(ty, exact, name, span),
            Type::Str => {
                let members = &self.api.libraries["string"];
                if !members.contains_key(&**name) {
                    let hint = did_you_mean(closest(name, members.keys().copied()));
                    self.error("UnknownMember", span, format!("Strings have no method '{name}'{hint}"));
                }
            }
            _ => self.unknown_method(call, name, span),
        }
        let first = call.args.first();
        match &**name {
            "GetService" | "FindService" if matches!(ty, Type::Object("DataModel", _)) => self.service(first),
            // An item of an enum can be asked for its enum.
            "IsA" if matches!(ty, Type::Object("EnumItem", _)) => {}
            "IsA" if ty == Type::Unknown && literal(first).is_some_and(|name| self.is_enum(name)) => {}
            _ if TAKES_CLASS.contains(&&**name) => self.class_name(first, matches!(ty, Type::Object(..))),
            "Connect" | "Once" | "ConnectParallel" => self.callback(first, name, ty != Type::Unknown),
            "format" if ty == Type::Str => {
                if let Some(template) = literal(Some(&call.func)) {
                    self.format(template, &call.args, call.func.span);
                }
            }
            "find" if call.args.len() > 2 => {}
            "find" | "match" | "gmatch" | "gsub" if !matches!(ty, Type::Object(..)) => self.pattern(first),
            _ => {}
        }
    }

    fn object_method(&mut self, ty: &'static str, exact: bool, name: &Rc<str>, span: Span) {
        let Some(member) = self.api.member(ty, name) else {
            if !exact && self.api.descendant_has(ty, name) {
                return;
            }
            let names = self.api.member_names(ty);
            match closest(name, names) {
                Some(hint) if hint.eq_ignore_ascii_case(name) => {
                    self.warn("DeprecatedApi", span, format!("The method is written '{hint}', not '{name}'"));
                }
                Some(hint) => {
                    self.error("UnknownMember", span, format!("{ty} has no method '{name}'; did you mean '{hint}'?"));
                }
                None => {
                    self.warn("UnknownMember", span, format!("Roblox's reference lists no method '{name}' for {ty}"))
                }
            }
            return;
        };
        if let Some(replacement) = member.deprecated {
            self.warn("DeprecatedApi", span, deprecation(name, replacement));
        }
        let hint = match member.kind {
            MemberKind::Method => return,
            MemberKind::Event => format!("an event; use '.{name}:Connect(...)'"),
            MemberKind::Property | MemberKind::ReadOnly => format!("a property; use '.{name}'"),
            MemberKind::Callback => "a callback that Roblox calls; assign a function to it".into(),
        };
        self.error("MethodCall", span, format!("'{name}' is {hint}"));
    }

    /// Checks a method call on something of unknown type.
    fn unknown_method(&mut self, call: &Call, name: &Rc<str>, span: Span) {
        if let ExprKind::Local(id) = call.func.kind {
            if let Some(method) = self.methods.get(&(id, name.clone())) {
                let first = method.params.first().map(|id| self.name(*id));
                let takes_self = |name: &str| {
                    name.starts_with('_') || ["self", "this", "class", "cls"].contains(&name) || *name == *self.name(id)
                };
                if let (false, Some(first)) = (method.is_method, first) {
                    if !takes_self(&first) {
                        let line = self.lines.line(method.span.start);
                        let table = self.name(id);
                        let message = format!(
                            "'{name}' was defined with '.' on line {line}; called with ':', it gets '{table}' as its '{first}'"
                        );
                        self.warn("MethodCall", span, message);
                    }
                }
                return;
            }
        }
        // The rest are warnings.
        if self.only_errors || self.fields.contains(name) || self.api.methods.contains_key(&**name) {
            return;
        }
        if &**name == "connect" {
            self.warn("DeprecatedApi", span, deprecation(name, "Connect"));
        } else if name.len() > 6 {
            // Own objects often have names like Roblox's, so look closely.
            let likely = |hint: &&str| {
                let plural = hint.trim_end_matches('s') == name.trim_end_matches('s');
                !plural && hint.get(..3) == name.get(..3) && super::roblox::distance(name, hint, 1) == Some(1)
            };
            let described = self.api.methods.iter().filter(|(_, described)| **described).map(|(name, _)| *name);
            if let Some(hint) = described.filter(likely).min() {
                self.warn("UnknownMember", span, format!("Is '{name}' a misspelling of '{hint}'?"));
            }
        }
    }

    fn service(&mut self, name: Option<&Expr>) {
        let (Some(expr), Some(text)) = (name, literal(name)) else { return };
        let text = String::from_utf8_lossy(text).into_owned();
        if self.api.types.get(&*text).is_some_and(|ty| ty.service) {
            return;
        }
        let services = self.api.types.iter().filter(|(_, ty)| ty.service && ty.described).map(|(name, _)| *name);
        match closest(&text, services) {
            Some(hint) => {
                self.error("UnknownType", expr.span, format!("There is no service '{text}'; did you mean '{hint}'?"))
            }
            None => self.warn("UnknownType", expr.span, format!("Roblox's reference lists no service '{text}'")),
        }
    }

    fn is_enum(&self, name: &[u8]) -> bool {
        std::str::from_utf8(name).is_ok_and(|name| self.api.enums.contains_key(name))
    }

    fn class_name(&mut self, name: Option<&Expr>, certain: bool) {
        if self.only_errors {
            return; // It only warns.
        }
        let (Some(expr), Some(text)) = (name, literal(name)) else { return };
        let text = String::from_utf8_lossy(text).into_owned();
        if self.api.types.get(&*text).is_some_and(|ty| ty.is_class) {
            return;
        }
        let classes = self.api.types.iter().filter(|(_, ty)| ty.is_class && ty.described).map(|(name, _)| *name);
        let hint = closest(&text, classes);
        if certain || hint.is_some() {
            self.warn("UnknownType", expr.span, format!("There is no class '{text}'{}", did_you_mean(hint)));
        }
    }

    /// Checks a value that is passed to be called later.
    fn callback(&mut self, value: Option<&Expr>, user: &str, certain: bool) {
        let Some(value) = value else { return };
        if let ExprKind::Call(call) = &value.kind {
            let facts = match &call.func.kind {
                ExprKind::Local(id) => Some(&self.facts[*id]),
                ExprKind::Global(name) => self.global_functions.get(name),
                _ => None,
            };
            if call.method.is_none() && facts.is_some_and(|facts| facts.returns_nothing) {
                let message =
                    format!("This calls the function right away and passes nil to '{user}'; leave out the '()'");
                self.error("CallbackResult", value.span, message);
            }
            return;
        }
        let ty = self.infer(value);
        if certain && matches!(ty, Type::Nil | Type::Bool | Type::Number | Type::Str | Type::Object(..)) {
            self.error("TypeMismatch", value.span, format!("'{user}' needs a function, but this is {}", ty.describe()));
        }
    }

    fn format(&mut self, template: &[u8], values: &[Expr], span: Span) {
        let count = match count_values(template) {
            Ok(count) => count,
            Err(message) => return self.error("FormatString", span, format!("This format string fails: {message}")),
        };
        let given = values.len();
        let open = values.last().is_some_and(Expr::is_multi);
        if given < count && !open {
            self.error("FormatString", span, format!("This format string needs {count} values, but gets {given}"));
        } else if given > count && !(open && given == count + 1) {
            self.warn("FormatString", span, format!("This format string uses {count} values, but gets {given}"));
        }
    }

    fn pattern(&mut self, expr: Option<&Expr>) {
        let (Some(expr), Some(text)) = (expr, literal(expr)) else { return };
        if let Err(message) = pattern::validate(text) {
            self.error("FormatString", expr.span, format!("This pattern fails: {message}"));
        }
    }

    fn builtin_call(&mut self, path: &str, call: &Call, span: Span) {
        let args = &call.args;
        let count = args.len();
        let open = args.last().is_some_and(Expr::is_multi);
        if let Some((_, least, most)) = ARGUMENTS.iter().find(|(name, ..)| *name == path) {
            if count < *least && !open {
                let message = format!("'{path}' needs at least {}, but gets {count}", arguments(*least));
                self.error("ArgumentCount", span, message);
            } else if count > *most && !(open && count == most + 1) {
                let message = format!("'{path}' takes at most {}, but gets {count}", arguments(*most));
                let fails = matches!(path, "table.insert" | "math.random");
                self.report(if fails { Severity::Error } else { Severity::Warning }, "ArgumentCount", span, message);
            }
        }
        match path {
            "Instance.new" => {
                let Some(text) = literal(args.first()) else { return };
                let text = String::from_utf8_lossy(text).into_owned();
                let class = self.api.types.get(&*text).filter(|ty| ty.is_class);
                if class.is_some_and(|class| class.creatable) {
                    return;
                }
                let hint = if class.is_some_and(|class| class.service) {
                    format!("'{text}' is a service; use game:GetService(\"{text}\")")
                } else if class.is_some() {
                    format!("Scripts cannot create a '{text}'")
                } else {
                    let classes = self.api.types.iter().filter(|(_, ty)| ty.creatable).map(|(name, _)| *name);
                    format!("There is no class '{text}'{}", did_you_mean(closest(&text, classes)))
                };
                self.error("UnknownType", args[0].span, hint);
            }
            "string.format" => {
                if let Some(template) = literal(args.first()) {
                    self.format(template, &args[1..], args[0].span);
                }
            }
            "string.find" if count > 3 => {}
            "string.find" | "string.match" | "string.gmatch" | "string.gsub" => self.pattern(args.get(1)),
            "task.spawn" | "task.defer" | "spawn" | "pcall" | "xpcall" | "coroutine.wrap" | "coroutine.create" => {
                self.callback(args.first(), path, true);
            }
            "task.delay" | "delay" => self.callback(args.get(1), path, true),
            "pairs" | "ipairs" | "next" => {
                if let Some(value) = args.first() {
                    let ty = self.infer(value);
                    if !matches!(ty, Type::Unknown | Type::Table) {
                        let children = matches!(ty, Type::Object(name, _) if self.api.types[name].is_class);
                        let hint = if children { "; did you mean to add ':GetChildren()'?" } else { "" };
                        let message = format!("'{path}' needs a table, but this is {}{hint}", ty.describe());
                        self.error("TypeMismatch", value.span, message);
                    }
                }
            }
            _ => {}
        }
    }

    /// Checks a call of a function that the script defines.
    fn own_call(&mut self, call: &Call, span: Span) {
        let (facts, name) = match &call.func.kind {
            ExprKind::Local(id) => (Some(&self.facts[*id]), self.name(*id)),
            ExprKind::Global(name) => (self.global_functions.get(name), name.clone()),
            _ => return,
        };
        let Some(most) = facts.and_then(|facts| facts.params) else { return };
        let count = call.args.len();
        let open = call.args.last().is_some_and(Expr::is_multi);
        if count > most && !(open && count == most + 1) {
            let message = format!("'{name}' takes {}, but gets {count}; the rest is ignored", arguments(most));
            self.warn("ArgumentCount", span, message);
        }
    }

    /// Reports a statement that computes something and throws it away.
    pub(super) fn unused_result(&mut self, expr: &Expr) {
        let ExprKind::Call(call) = &expr.kind else { return };
        let name = match &call.method {
            Some((name, _)) => match self.infer(&call.func) {
                Type::Str if &**name != "gsub" && self.api.libraries["string"].contains_key(&**name) => {
                    name.to_string()
                }
                Type::Object(ty, _) if PURE_TYPES.contains(&ty) => name.to_string(),
                _ => return,
            },
            None => {
                let Some(path) = self.builtin_path(&call.func) else { return };
                let pure = match path.split_once('.') {
                    None => PURE_GLOBALS.contains(&&*path),
                    Some(("table", name)) => PURE_TABLE.contains(&name),
                    Some((library, name)) => {
                        (PURE_LIBRARIES.contains(&library) || PURE_TYPES.contains(&library)) && name != "randomseed"
                    }
                };
                // Replacing with a function can be a way to go through matches.
                if !pure
                    || path == "string.gsub" && !matches!(call.args.get(2).map(|arg| self.infer(arg)), Some(Type::Str))
                {
                    return;
                }
                path
            }
        };
        self.warn("UnusedResult", expr.span, format!("'{name}' only returns a result, and nothing uses it here"));
    }
}

#[cfg(test)]
mod tests {
    use super::ARGUMENTS;
    use crate::vm::Vm;

    /// The interpreter has to agree on the fewest arguments of a function.
    #[test]
    fn fewest_arguments() {
        for (name, least, _) in ARGUMENTS.iter().filter(|(name, ..)| !name.starts_with("task.") && *name != "require") {
            if *least == 0 {
                continue;
            }
            // Values that are right for as many functions as possible.
            for value in ["{}", "'a'", "1", "print"] {
                let args = vec![value; least - 1].join(", ");
                let mut vm = Vm::new();
                let source = format!("return pcall({name}{}{args})", if args.is_empty() { "" } else { ", " });
                let function = vm.load(source.as_bytes(), "test").expect("it compiles");
                let results = vm.call(function, &[]).expect("pcall does not fail");
                assert_eq!(results[0], crate::value::Value::Bool(false), "{source}");
            }
        }
    }
}
