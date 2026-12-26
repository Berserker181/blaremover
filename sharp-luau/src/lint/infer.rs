//! What can be told about the type of an expression without running it, and
//! the checks on operators and conditions.

use std::rc::Rc;

use super::Linter;
use crate::ast::*;
use crate::because::Reason;
use crate::diag::Span;
use crate::possible::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Type {
    #[default]
    Unknown,
    Nil,
    Bool,
    Number,
    Str,
    Table,
    Function,
    /// An instance of a Roblox class or data type; `true` if it cannot be of
    /// a more specific class.
    Object(&'static str, bool),
}

impl Type {
    pub fn describe(self) -> String {
        match self {
            Type::Unknown => "an unknown value".into(),
            Type::Nil => "nil".into(),
            Type::Bool => "a boolean".into(),
            Type::Number => "a number".into(),
            Type::Str => "a string".into(),
            Type::Table => "a table".into(),
            Type::Function => "a function".into(),
            Type::Object(name, _) => {
                let article = if name.starts_with(['A', 'E', 'I', 'O']) { "an" } else { "a" };
                format!("{article} {name}")
            }
        }
    }
}

/// The dotted name of an expression, if it has one.
pub(super) fn path(linter: &Linter, expr: &Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::Global(name) => Some(name.to_string()),
        ExprKind::Local(id) => Some(linter.name(*id).to_string()),
        ExprKind::Field(object, name, _) => Some(format!("{}.{name}", path(linter, object)?)),
        ExprKind::Group(inner) => path(linter, inner),
        _ => None,
    }
}

/// Whether two expressions always have the same value and no side effects.
pub(super) fn same(a: &Expr, b: &Expr) -> bool {
    match (&a.ungrouped().kind, &b.ungrouped().kind) {
        (ExprKind::Nil, ExprKind::Nil) => true,
        (ExprKind::Bool(a), ExprKind::Bool(b)) => a == b,
        (ExprKind::Number(a), ExprKind::Number(b)) => a == b,
        (ExprKind::Str(a), ExprKind::Str(b)) => a == b,
        (ExprKind::Local(a), ExprKind::Local(b)) => a == b,
        (ExprKind::Global(a), ExprKind::Global(b)) => a == b,
        (ExprKind::Field(a, x, _), ExprKind::Field(b, y, _)) => x == y && same(a, b),
        (ExprKind::Index(a, x), ExprKind::Index(b, y)) => same(a, b) && same(x, y),
        (ExprKind::Unary(o, a), ExprKind::Unary(p, b)) => o == p && same(a, b),
        (ExprKind::Binary(o, a, x), ExprKind::Binary(p, b, y)) => o == p && same(a, b) && same(x, y),
        _ => false,
    }
}

pub(super) fn constant(expr: &Expr) -> Option<f64> {
    match &expr.ungrouped().kind {
        ExprKind::Number(n) => Some(*n),
        ExprKind::Unary(UnOp::Neg, inner) => constant(inner).map(|n| -n),
        _ => None,
    }
}

/// Whether a literal counts as true.
fn truth(expr: &Expr) -> Option<bool> {
    match expr.ungrouped().kind {
        ExprKind::Nil | ExprKind::Bool(false) => Some(false),
        ExprKind::Bool(true)
        | ExprKind::Number(_)
        | ExprKind::Str(_)
        | ExprKind::Table(_)
        | ExprKind::Function(_)
        | ExprKind::Interp(..) => Some(true),
        _ => None,
    }
}

/// Splits `subject == literal` (or `~=`).
fn comparison(expr: &Expr, wanted: BinOp) -> Option<(&Expr, &Expr)> {
    let ExprKind::Binary(op, a, b) = &expr.ungrouped().kind else { return None };
    if *op != wanted {
        return None;
    }
    let literal =
        |e: &Expr| matches!(e.kind, ExprKind::Str(_) | ExprKind::Number(_) | ExprKind::Bool(_) | ExprKind::Nil);
    match (literal(a), literal(b)) {
        (false, true) => Some((a, b)),
        (true, false) => Some((b, a)),
        _ => None,
    }
}

impl Linter<'_> {
    /// A type as Roblox's lists name it.
    pub(super) fn object(&self, name: &str) -> Type {
        let name = match name.trim_end_matches('?') {
            "number" => return Type::Number,
            "string" => return Type::Str,
            "boolean" => return Type::Bool,
            list if list.starts_with('{') => return Type::Table,
            item if item.starts_with("Enum.") => "EnumItem",
            name => name,
        };
        self.api.types.get_key_value(name).map_or(Type::Unknown, |(name, _)| Type::Object(name, false))
    }

    pub(super) fn infer(&self, expr: &Expr) -> Type {
        self.declared_type(expr).unwrap_or_else(|| self.infer_value(expr))
    }

    fn infer_value(&self, expr: &Expr) -> Type {
        match &expr.kind {
            ExprKind::Nil => Type::Nil,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Number(_) => Type::Number,
            ExprKind::Str(_) | ExprKind::Interp(..) => Type::Str,
            ExprKind::Function(_) => Type::Function,
            ExprKind::Table(_) => Type::Table,
            ExprKind::Group(inner) => self.infer(inner),
            ExprKind::Local(id) => match self.facts[*id].ty {
                Type::Unknown => self.type_here(expr),
                Type::Object(class, is_exact) => match self.type_here(expr) {
                    // After "if one == nil".
                    Type::Nil => Type::Nil,
                    // After "if one:IsA('Model')" it is more than an Instance.
                    Type::Object(here, is_here_exact) if !is_exact && self.api.inherits(here, class) => {
                        Type::Object(here, is_here_exact)
                    }
                    _ => Type::Object(class, is_exact),
                },
                ty => ty,
            },
            ExprKind::Global(name) if self.is_builtin(name) => match &**name {
                "game" | "Game" => Type::Object("DataModel", true),
                "workspace" | "Workspace" => Type::Object("Workspace", true),
                "script" => Type::Object("LuaSourceContainer", false),
                "plugin" => Type::Object("Plugin", true),
                "Enum" => Type::Object("Enums", true),
                _ => Type::Unknown,
            },
            ExprKind::Field(object, name, _) => match self.infer_field(object, name) {
                Type::Unknown => self.type_here(expr),
                ty => ty,
            },
            ExprKind::Index(list, _) => match self.items(list) {
                Type::Unknown => self.type_here(expr),
                ty => ty,
            },
            ExprKind::Call(call) => match self.infer_call(call) {
                Type::Unknown => self.type_here(expr),
                ty => ty,
            },
            ExprKind::Unary(UnOp::Not, _) => Type::Bool,
            ExprKind::Unary(UnOp::Len, _) => Type::Number,
            ExprKind::Unary(UnOp::Neg, inner) if self.infer(inner) == Type::Number => Type::Number,
            ExprKind::Binary(op, a, b) => match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => Type::Bool,
                BinOp::And | BinOp::Or => Type::Unknown,
                _ => {
                    let plain = |e: &Expr| matches!(self.infer(e), Type::Number | Type::Str);
                    match op {
                        _ if !plain(a) || !plain(b) => Type::Unknown,
                        BinOp::Concat => Type::Str,
                        _ => Type::Number,
                    }
                }
            },
            _ => Type::Unknown,
        }
    }

    /// What a variable or a field is at this place, after all that happened before.
    fn type_here(&self, expr: &Expr) -> Type {
        let Some(value) = self.flow.value(expr) else { return Type::Unknown };
        match &value.what {
            What::Object(class, is_exact) if value.is(OTHER) => {
                let known = self.api.types.get_key_value(&**class);
                known.map_or(Type::Unknown, |(class, _)| Type::Object(class, *is_exact))
            }
            _ if value.is(NILS) => Type::Nil,
            _ if value.is(TRUE | FALSE) => Type::Bool,
            _ if value.is(NUMBER) => Type::Number,
            _ if value.is(TEXT) => Type::Str,
            _ if value.is(FUNCTION) => Type::Function,
            // A table can have a metatable, which decides what can be done with it.
            _ => Type::Unknown,
        }
    }

    fn infer_field(&self, object: &Expr, name: &str) -> Type {
        match &object.kind {
            ExprKind::Global(library) if self.is_builtin(library) => match &**library {
                "Enum" => return Type::Object("Enum", true),
                "math" if matches!(name, "pi" | "huge" | "e" | "tau" | "phi" | "sqrt2" | "nan") => return Type::Number,
                "Vector3" | "Vector2" | "CFrame"
                    if matches!(name, "zero" | "one" | "xAxis" | "yAxis" | "zAxis" | "identity") =>
                {
                    return self.object(library);
                }
                _ if self.api.libraries.contains_key(&**library) => return Type::Unknown,
                _ => {}
            },
            ExprKind::Field(root, ..) if matches!(&root.kind, ExprKind::Global(name) if &**name == "Enum") => {
                return Type::Object("EnumItem", true);
            }
            _ => {}
        }
        let Type::Object(ty, _) = self.infer(object) else { return Type::Unknown };
        match self.api.member(ty, name) {
            Some(member) if member.is_method() => Type::Unknown,
            Some(member) => member.result.map_or(Type::Unknown, |result| self.object(result)),
            // "game.Players" is the service. Nothing else can be in there.
            None if ty == "DataModel" => match self.api.types.get_key_value(name) {
                Some((name, about)) if about.service => Type::Object(name, true),
                _ => Type::Unknown,
            },
            None => Type::Unknown,
        }
    }

    /// What is in a list that a method of Roblox gives back, such as "Players:GetPlayers()".
    fn items(&self, list: &Expr) -> Type {
        let ExprKind::Call(call) = &list.ungrouped().kind else { return Type::Unknown };
        let Some((method, _)) = &call.method else { return Type::Unknown };
        let Type::Object(ty, _) = self.infer(&call.func) else { return Type::Unknown };
        let result = self.api.member(ty, method).filter(|member| member.is_method()).and_then(|member| member.result);
        let item = result.and_then(|list| list.strip_prefix('{')?.strip_suffix('}'));
        item.map_or(Type::Unknown, |item| self.object(item))
    }

    /// Notes what the variables of a loop are, if it goes through such a list.
    pub(super) fn listed(&mut self, vars: &[LocalId], values: &[Expr]) {
        let [value] = values else { return };
        let list = match &value.kind {
            ExprKind::Call(call) if call.method.is_none() => {
                match (self.builtin_path(&call.func).as_deref(), &*call.args) {
                    (Some("pairs" | "ipairs"), [list]) => list,
                    _ => return,
                }
            }
            _ => value,
        };
        let item = self.items(list);
        if item != Type::Unknown {
            self.note_facts(vars, [Type::Number, item]);
        }
    }

    /// Notes what the parameters of a function are that an event calls.
    pub(super) fn given_by_event(&mut self, call: &Call) {
        let (Some((method, _)), Some(ExprKind::Function(func))) =
            (&call.method, call.args.first().map(|arg| &arg.kind))
        else {
            return;
        };
        let ExprKind::Field(object, event, _) = &call.func.ungrouped().kind else { return };
        if !matches!(&**method, "Connect" | "Once" | "ConnectParallel") {
            return;
        }
        let Type::Object(ty, _) = self.infer(object) else { return };
        if let Some(event) = self.api.member(ty, event) {
            let given: Vec<_> = event.gives.split(',').map(|ty| self.object(ty)).collect();
            self.note_facts(&func.params, given);
        }
    }

    fn note_facts(&mut self, vars: &[LocalId], types: impl IntoIterator<Item = Type>) {
        for (var, ty) in vars.iter().zip(types) {
            if self.meant[*var].is_none() && !self.ast.locals[*var].assigned() {
                self.facts[*var].ty = ty;
            }
        }
    }

    fn infer_call(&self, call: &Call) -> Type {
        let class = || match &call.args.first()?.kind {
            ExprKind::Str(name) => self.api.types.get_key_value(std::str::from_utf8(name).ok()?).map(|(name, _)| *name),
            _ => None,
        };
        if let Some((method, _)) = &call.method {
            let receiver = self.infer(&call.func);
            let Type::Object(ty, _) = receiver else {
                let text = matches!(&**method, "upper" | "lower" | "sub" | "gsub" | "rep" | "reverse" | "format");
                return if receiver == Type::Str && text { Type::Str } else { Type::Unknown };
            };
            return match &**method {
                "GetService" | "FindService" => class().map_or(Type::Unknown, |class| Type::Object(class, true)),
                "FindFirstChildOfClass" | "FindFirstAncestorOfClass" => {
                    class().map_or(Type::Unknown, |class| Type::Object(class, true))
                }
                "FindFirstChildWhichIsA" | "FindFirstAncestorWhichIsA" => {
                    class().map_or(Type::Unknown, |class| Type::Object(class, false))
                }
                "Clone" => receiver,
                _ => match self.api.member(ty, method) {
                    Some(member) if member.is_method() => member.result.map_or(Type::Unknown, |ty| self.object(ty)),
                    _ => Type::Unknown,
                },
            };
        }
        match self.builtin_path(&call.func).as_deref() {
            Some("Instance.new") => class().map_or(Type::Unknown, |class| Type::Object(class, true)),
            Some("tostring" | "type" | "typeof" | "string.format" | "string.rep" | "string.sub" | "table.concat") => {
                Type::Str
            }
            Some("math.floor" | "math.random" | "math.abs" | "math.sqrt" | "os.clock" | "os.time" | "tick") => {
                Type::Number
            }
            Some(path) => match path.split_once('.') {
                Some((ty, name))
                    if name.starts_with("new")
                        || name.starts_with("from")
                        || matches!(name, "Angles" | "lookAt" | "lookAlong" | "now") =>
                {
                    self.object(ty)
                }
                _ => Type::Unknown,
            },
            None => Type::Unknown,
        }
    }

    /// The name of a built-in function such as `print` or `table.insert`.
    pub(super) fn builtin_path(&self, func: &Expr) -> Option<String> {
        match &func.kind {
            ExprKind::Global(name) if self.is_builtin(name) => Some(name.to_string()),
            ExprKind::Field(library, name, _) => match &library.kind {
                ExprKind::Global(library) if self.is_builtin(library) => {
                    self.api.libraries.get(&**library)?.contains_key(&**name).then(|| format!("{library}.{name}"))
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn is_class(&self, ty: Type) -> bool {
        matches!(ty, Type::Object(name, _) if self.api.types[name].is_class)
    }

    /// Reports operators that always fail on their operands.
    pub(super) fn operands(&mut self, op: BinOp, a: &Expr, b: &Expr, span: Span) {
        self.leans_on.set(None);
        let before = self.found.len();
        self.look_at_operands(op, a, b, span);
        let can_fail = !matches!(op, BinOp::And | BinOp::Or | BinOp::Eq | BinOp::Ne);
        if self.found.len() == before || !can_fail {
            return;
        }
        // The interpreter has the last word, if it knows both sides.
        match self.flow.try_out(op, a, b) {
            Some(Some(says)) => {
                let last = self.found.last_mut().expect("there is a new one");
                if !last.because.is_empty() {
                    last.because.push(Reason {
                        at: last.span.start,
                        there: None,
                        says: format!("Luau stops here: {says}"),
                    });
                }
            }
            Some(None) => self.found.truncate(before),
            None => {}
        }
    }

    fn look_at_operands(&mut self, op: BinOp, a: &Expr, b: &Expr, span: Span) {
        let types = [self.infer(a), self.infer(b)];
        let sides = [(types[0], a), (types[1], b)];
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::FloorDiv | BinOp::Mod | BinOp::Pow => {
                for (ty, side) in sides {
                    let is_no_number = |text: &Rc<[u8]>| crate::number::parse_runtime(text).is_none();
                    let text = match &side.ungrouped().kind {
                        ExprKind::Str(text) => is_no_number(text),
                        _ => match self.flow.value(side) {
                            Some(Value { kinds: TEXT, what: What::Texts(texts) }) => texts.iter().all(is_no_number),
                            _ => false,
                        },
                    };
                    if text {
                        self.error(
                            "TypeMismatch",
                            side.span,
                            "This text is not a number, so calculating with it fails; '..' joins text",
                        );
                    } else if matches!(ty, Type::Nil | Type::Bool | Type::Function | Type::Table) || self.is_class(ty) {
                        self.error(
                            "TypeMismatch",
                            side.span,
                            format!("This is {}, and calculating with it fails", ty.describe()),
                        );
                    }
                }
                let vector = |ty| matches!(ty, Type::Object("Vector3" | "Vector2" | "CFrame" | "UDim2", _));
                let mixed =
                    (vector(types[0]) && types[1] == Type::Number) || (types[0] == Type::Number && vector(types[1]));
                if mixed && matches!(op, BinOp::Add | BinOp::Sub) {
                    let message = format!("Adding {} and {} fails", types[0].describe(), types[1].describe());
                    self.error("TypeMismatch", span, message);
                }
            }
            BinOp::Concat => {
                for (ty, side) in sides {
                    if !matches!(ty, Type::Unknown | Type::Number | Type::Str) {
                        let message = format!(
                            "Joining {} to text fails; use tostring() or a `text {{value}}` string",
                            ty.describe()
                        );
                        self.error("TypeMismatch", side.span, message);
                    }
                }
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let unordered = sides
                    .iter()
                    .find(|(ty, _)| matches!(ty, Type::Nil | Type::Bool | Type::Function) || self.is_class(*ty));
                if let Some((ty, side)) = unordered {
                    self.error(
                        "TypeMismatch",
                        side.span,
                        format!("This is {}, and comparing its size fails", ty.describe()),
                    );
                } else if matches!(types, [Type::Number, Type::Str] | [Type::Str, Type::Number]) {
                    self.error(
                        "TypeMismatch",
                        span,
                        "Comparing the size of a number and a string fails; use tonumber()",
                    );
                }
            }
            BinOp::Eq | BinOp::Ne => self.equality(op, a, b, types, span),
            BinOp::And | BinOp::Or => {
                if same(a, b) {
                    self.warn("DuplicateCondition", b.span, "This repeats the condition on its left");
                }
                if let (BinOp::Or, ExprKind::Binary(BinOp::And, _, middle)) = (op, &a.ungrouped().kind) {
                    if truth(middle) == Some(false) {
                        let message =
                            "This always gives the value after 'or', because the one after 'and' is false or nil; \
                                       use 'if a then b else c'";
                        self.warn("MisleadingAndOr", span, message);
                    }
                }
            }
        }
    }

    fn equality(&mut self, op: BinOp, a: &Expr, b: &Expr, types: [Type; 2], span: Span) {
        let result = if op == BinOp::Eq { "false" } else { "true" };
        if let (ExprKind::Unary(UnOp::Not, _), false) = (&a.kind, types[1] == Type::Bool) {
            let instead = if op == BinOp::Eq { "~=" } else { "==" };
            let message = format!(
                "This compares the result of 'not', so it is not the opposite of the comparison; use '{instead}'"
            );
            self.warn("ComparisonPrecedence", span, message);
        } else if let ExprKind::Binary(BinOp::Eq | BinOp::Ne, ..) = a.kind {
            if types[1] != Type::Bool {
                self.warn(
                    "ComparisonPrecedence",
                    span,
                    "This compares the result of the first comparison, not all three values",
                );
            }
        } else if op == BinOp::Eq && same(a, b) && !matches!(a.kind, ExprKind::Local(_) | ExprKind::Global(_)) {
            // `x ~= x` is the usual test for NaN.
            self.warn("DuplicateCondition", span, "Both sides of this comparison are the same");
        }
        for (call, name) in [(a, b), (b, a)] {
            let ExprKind::Str(name) = &name.kind else { continue };
            let (ExprKind::Call(call), Ok(name)) = (&call.kind, std::str::from_utf8(name)) else { continue };
            let path = if call.method.is_none() { self.builtin_path(&call.func) } else { None };
            self.type_name(path.as_deref(), name, span, result);
            return;
        }
        let distinct = |ty| matches!(ty, Type::Bool | Type::Number | Type::Str | Type::Function | Type::Object(..));
        let differ = match types {
            [Type::Object(a, _), Type::Object(b, _)] => a != b && [a, b].iter().any(|ty| !self.api.types[ty].is_class),
            [a, b] => distinct(a) && distinct(b) && a != b,
        };
        if differ {
            let hint = match types {
                [Type::Object("EnumItem", _), Type::Str] | [Type::Str, Type::Object("EnumItem", _)] => {
                    "; compare with the item itself, such as Enum.KeyCode.E"
                }
                _ => "",
            };
            let message = format!(
                "This is always {result}, because {} never equals {}{hint}",
                types[0].describe(),
                types[1].describe()
            );
            self.warn("TypeMismatch", span, message);
        }
    }

    /// Checks `type(x) == "name"`.
    fn type_name(&mut self, function: Option<&str>, name: &str, span: Span, result: &str) {
        const BASIC: [&str; 10] =
            ["nil", "boolean", "number", "string", "table", "function", "thread", "userdata", "buffer", "vector"];
        if BASIC.contains(&name) {
            return;
        }
        let known = self.api.types.get(name);
        let hint = match function {
            Some("type") if known.is_some() || self.api.enums.contains_key(name) => {
                "; 'typeof' knows Roblox's types".into()
            }
            Some("type") => super::did_you_mean(super::closest(name, BASIC)),
            Some("typeof") if name == "Instance" || known.is_some_and(|ty| !ty.is_class) => return,
            Some("typeof") if known.is_some() => {
                format!("; typeof gives 'Instance' for every class, use value:IsA(\"{name}\")")
            }
            Some("typeof") => {
                let types = self.api.types.iter().filter(|(_, ty)| !ty.is_class).map(|(name, _)| *name);
                match super::closest(name, types.chain(BASIC).chain(["Instance"])) {
                    Some(hint) => super::did_you_mean(Some(hint)),
                    None => return,
                }
            }
            _ => return,
        };
        self.warn("UnknownType", span, format!("This is always {result}, because no type is called '{name}'{hint}"));
    }

    /// Visits an expression that is only used as a yes or no.
    pub(super) fn condition(&mut self, expr: &Expr) {
        self.expr(expr);
        self.constant_condition(expr);
    }

    fn constant_condition(&mut self, expr: &Expr) {
        let ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) = &expr.ungrouped().kind else {
            if let ExprKind::Unary(UnOp::Not, inner) = &expr.ungrouped().kind {
                self.constant_condition(inner);
            }
            return;
        };
        self.constant_condition(a);
        self.constant_condition(b);
        if *op == BinOp::Or && truth(b) == Some(true) {
            let hint = match comparison(a, BinOp::Eq) {
                Some(_) => "; write out the whole comparison again after 'or'",
                None => "",
            };
            self.warn("AlwaysTrue", b.span, format!("This value counts as true, so the condition always holds{hint}"));
        }
        let (wanted, always, instead) = match op {
            BinOp::Or => (BinOp::Ne, "always", "and"),
            _ => (BinOp::Eq, "never", "or"),
        };
        if let (Some((x, first)), Some((y, second))) = (comparison(a, wanted), comparison(b, wanted)) {
            if same(x, y) && !same(first, second) {
                let message = format!("This is {always} true, whatever the value is; did you mean '{instead}'?");
                self.warn("AlwaysTrue", expr.span, message);
            }
        }
    }
}
