//! The error finder: looks for mistakes in a script without running it.
//!
//! An `Error` fails whenever the line is reached; a `Warning` runs, but
//! probably not as intended. Rules that Roblox Studio also has go by the same
//! names, so that `--!nolint` comments work in both.

mod calls;
mod declared;
mod infer;
mod piling;
pub(crate) mod roblox;

use std::cell::{Cell, OnceCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::ast::*;
use crate::because::{Because, Reason};
use crate::budget::{self, Steps};
use crate::diag::{Diagnostic, LineMap, Severity, Span};
use crate::flow::Flow;
use crate::loops::{self, Act, Kind};
use crate::parser::{parse, Parsed};
use crate::possible::{What, FALSE, NILS};
use crate::types::{Meant, Types};
use infer::Type;
use roblox::{api, closest, Api};

/// Every rule with what it is about. `Syntax` cannot be turned off.
pub const RULES: &[(&str, &str)] = &[
    ("Syntax", "the script does not follow the grammar, and cannot start"),
    ("TypeMismatch", "a value is used in a way that its type does not allow"),
    ("UnknownGlobal", "a name that is neither built in nor assigned in the script"),
    ("UnknownMember", "a function, property or enum item that does not exist"),
    ("UnknownType", "a class or service name that does not exist"),
    ("ReadOnlyMember", "an assignment to something that cannot be changed"),
    ("ArgumentCount", "too few or too many arguments"),
    ("FormatString", "a malformed format string or string pattern"),
    ("CallbackResult", "a function is called where it should be passed on"),
    ("FailingCall", "a call that always stops with an error, which our interpreter found by trying it"),
    ("MethodCall", "`.` and `:` are mixed up"),
    ("InfiniteLoop", "a loop that never waits nor ends"),
    ("UninitializedLocal", "a variable that never gets a value"),
    ("AlwaysTrue", "a condition that does not depend on what it compares"),
    ("ImpossibleCondition", "a condition that can't be met, because of what holds on every path to it"),
    ("ComparisonPrecedence", "a comparison that is grouped in an unexpected way"),
    ("MisleadingAndOr", "`a and b or c` where b is false or nil"),
    ("DuplicateCondition", "the same condition is checked twice"),
    ("DuplicateFunction", "a function is replaced by another one of the same name"),
    ("DuplicateLocal", "a name is declared twice in one statement"),
    ("LocalShadow", "a new variable hides one that was probably meant"),
    ("TableLiteral", "a table sets the same key twice"),
    ("ForRange", "a numeric loop that does not run as intended"),
    ("UnbalancedAssignment", "the numbers of variables and values differ"),
    ("SelfAssignment", "a variable is assigned to itself"),
    ("UnreachableCode", "code that can never run"),
    ("ImplicitReturn", "a function that gives a value on some paths and nothing on others"),
    ("GlobalUsedAsLocal", "a global that is only used inside one function"),
    ("BuiltinGlobalWrite", "a built-in name is replaced"),
    ("DeprecatedGlobal", "a global that Roblox has deprecated"),
    ("DeprecatedApi", "a function or property that Roblox has deprecated"),
    ("UnusedResult", "a function is called only for a result that is thrown away"),
    ("LocalUnused", "a variable that is never read"),
    ("FunctionUnused", "a local function that is never used"),
    ("ImportUnused", "a module or service that is never used"),
    ("CommentDirective", "a `--!nolint` comment that has no effect"),
];

/// Globals of the test frameworks TestEZ and Jest.
const TEST_GLOBALS: [&str; 19] = [
    "describe",
    "fdescribe",
    "xdescribe",
    "xit",
    "it",
    "expect",
    "beforeAll",
    "afterAll",
    "beforeEach",
    "afterEach",
    "describeFOCUS",
    "describeSKIP",
    "itFOCUS",
    "itSKIP",
    "itFIXME",
    "FOCUS",
    "SKIP",
    "FIXME",
    "jest",
];

/// Finds the problems in a script, in the order of the source. As long as
/// there are syntax errors, only those are reported.
pub fn check(source: &[u8]) -> Vec<Diagnostic> {
    find(source, &parse(source), false)
}

/// The same without the warnings, and without the work for them: looking for a name that was probably meant takes long
/// in a script with many names.
pub fn check_errors(source: &[u8]) -> Vec<Diagnostic> {
    errors_in(source, &parse(source))
}

/// The same for a script that was read already.
pub fn errors_in(source: &[u8], parsed: &Parsed) -> Vec<Diagnostic> {
    let mut found = find(source, parsed, true);
    found.retain(|d| d.severity == Severity::Error);
    found
}

/// What a check of a game shows: the errors, the code that never runs, and the connections that pile up.
pub fn mistakes_in(source: &[u8], parsed: &Parsed) -> Vec<Diagnostic> {
    let mut found = find(source, parsed, true);
    found.retain(|d| d.severity == Severity::Error || d.rule == "ImpossibleCondition");
    if parsed.errors.is_empty() {
        found.extend(piling::find(parsed));
        found.sort_by_key(|d| d.span.start);
    }
    found
}

fn find(source: &[u8], parsed: &Parsed, only_errors: bool) -> Vec<Diagnostic> {
    if !parsed.errors.is_empty() {
        #[cfg(feature = "ulua")]
        return crate::ulua::second_opinion(source, parsed.errors.clone());
        #[cfg(not(feature = "ulua"))]
        return parsed.errors.clone();
    }
    let mut linter = Linter::new(source, parsed);
    linter.only_errors = only_errors;
    linter.look();
    budget::between();
    linter.failing_calls();
    linter.finish();
    budget::between();
    if !only_errors && !parsed.ast.types.is_empty() {
        add_hints(source, parsed, &mut linter.found);
    }
    let (ignored, mut found) = directives(source);
    let errors: HashSet<u32> =
        linter.found.iter().filter(|d| d.severity == Severity::Error).map(|d| d.span.start).collect();
    // What fails there says more.
    linter.found.retain(|d| d.rule != "UninitializedLocal" || !errors.contains(&d.span.start));
    found.extend(linter.found);
    found.retain(|d| !ignored.contains(&d.rule));
    found.sort_by_key(|d| (d.span.start, d.severity));
    found.dedup_by(|b, a| a.span == b.span && a.message == b.message);
    found
}

/// What is only wrong if the types are right that somebody wrote.
fn add_hints(source: &[u8], parsed: &Parsed, found: &mut Vec<Diagnostic>) {
    let mut linter = Linter::new(source, parsed);
    linter.is_second = true;
    linter.written = parsed.ast.functions();
    linter.find_local_functions();
    linter.look();
    let known: HashMap<_, _> = found.iter().enumerate().map(|(at, one)| ((one.rule, one.span), at)).collect();
    for hint in linter.found {
        match known.get(&(hint.rule, hint.span)) {
            None => found.push(hint),
            // Without the type it was only a guess.
            Some(at) if found[*at].severity == Severity::Warning && !hint.message.starts_with(&found[*at].message) => {
                found[*at] = hint;
            }
            Some(_) => {}
        }
    }
}

/// Reads `--!nolint` comments, with or without the name of a rule.
fn directives(source: &[u8]) -> (HashSet<&'static str>, Vec<Diagnostic>) {
    let mut ignored = HashSet::new();
    let mut found = Vec::new();
    let mut start = 0;
    for line in source.split(|b| *b == b'\n') {
        let text = String::from_utf8_lossy(line);
        let text = text.trim();
        if let Some(rest) = text.strip_prefix("--!nolint") {
            let name = rest.trim();
            match RULES.iter().find(|(rule, _)| *rule == name) {
                _ if name.is_empty() => ignored.extend(RULES.iter().map(|(rule, _)| *rule)),
                Some((rule, _)) => {
                    ignored.insert(*rule);
                }
                // Studio has a few rules that are not needed here.
                None if ["SameLineStatement", "MultiLineStatement", "PlaceholderRead"].contains(&name)
                    || ["IntegerParsing", "TableOperations", "RedundantNativeAttribute"].contains(&name) => {}
                None => {
                    let hint = closest(name, RULES.iter().map(|(rule, _)| *rule));
                    let message = format!("There is no rule named '{name}'{}", did_you_mean(hint));
                    let span = Span { start, end: start + line.len() as u32 };
                    found.push(Diagnostic {
                        severity: Severity::Warning,
                        rule: "CommentDirective",
                        message,
                        span,
                        because: Vec::new(),
                    });
                }
            }
        } else if !text.is_empty() && !text.starts_with("--") {
            break;
        }
        start += line.len() as u32 + 1;
    }
    (ignored, found)
}

fn did_you_mean(hint: Option<&str>) -> String {
    hint.map_or(String::new(), |hint| format!("; did you mean '{hint}'?"))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    Write,
    Read,
    /// Called or indexed, which fails if there is no value.
    Needed,
}

struct GlobalUse {
    name: Rc<str>,
    span: Span,
    kind: Use,
    /// Index of the function it is in, counted in source order; 0 is the script.
    function: usize,
    conditional: bool,
}

struct FunctionState {
    /// How many blocks that may not run surround the current position.
    conditional: u32,
}

/// A function of a table, `function table.name()`.
struct Method<'a> {
    func: &'a Function,
    is_method: bool,
    params: Vec<LocalId>,
    span: Span,
}

/// What is known about a local that is only ever assigned at its declaration.
#[derive(Clone, Default)]
struct LocalFacts {
    ty: Type,
    /// Declared without a value and never assigned.
    empty: bool,
    /// Parameter count, for functions that take a fixed number.
    params: Option<usize>,
    /// A function that never returns a value.
    returns_nothing: bool,
}

impl LocalFacts {
    fn of_function(func: &Function) -> Self {
        Self {
            ty: Type::Function,
            empty: false,
            params: (!func.is_vararg).then_some(func.params.len()),
            returns_nothing: !returns_value(&func.body),
        }
    }
}

struct Linter<'a> {
    steps: Steps,
    /// Nobody will see the warnings.
    only_errors: bool,
    ast: &'a Ast,
    api: &'static Api,
    lines: LineMap,
    flow: &'a Flow,
    parsed: &'a Parsed,
    /// Only made once there is something to explain.
    because: OnceCell<Because<'a>>,
    found: Vec<Diagnostic>,
    facts: Vec<LocalFacts>,
    /// The locals in scope, with the number of the function that has them.
    scope: Vec<(LocalId, usize)>,
    functions: Vec<FunctionState>,
    /// Numbers of the functions around the current position.
    nesting: Vec<usize>,
    function_count: usize,
    globals: Vec<GlobalUse>,
    /// Globals that the script itself assigns.
    assigned: HashSet<Rc<str>>,
    /// Every name that the script uses for a field.
    fields: HashSet<Rc<str>>,
    methods: HashMap<(LocalId, Rc<str>), Method<'a>>,
    /// The local functions that nobody replaces.
    local_functions: HashMap<LocalId, &'a Function>,
    /// All functions by their numbers. Only in the second look.
    written: Vec<Option<&'a Function>>,
    /// This look also believes the types that somebody wrote. Everything that it finds is only a hint.
    is_second: bool,
    types: Types<'a>,
    /// For each local, its type, as far as somebody wrote it down.
    meant: Vec<Option<Meant<'a>>>,
    /// What the functions around the current position give back.
    returns: Vec<Option<&'a TypeNote>>,
    /// Where the type is written that led to what is looked at now.
    leans_on: Cell<Option<u32>>,
    /// Facts about the global functions of the script.
    global_functions: HashMap<Rc<str>, LocalFacts>,
    /// The script changes its environment, so globals cannot be known.
    dynamic: bool,
    /// How many calls around the current position want an error, as in `expect(function() ... end).to.throw()`.
    meant_to_fail: u32,
}

impl<'a> Linter<'a> {
    fn new(source: &[u8], parsed: &'a Parsed) -> Self {
        let ast = &parsed.ast;
        let mut linter = Self {
            steps: Steps::default(),
            only_errors: false,
            ast,
            api: api(),
            lines: LineMap::new(source),
            flow: parsed.flow(),
            parsed,
            because: OnceCell::new(),
            found: Vec::new(),
            facts: vec![LocalFacts::default(); ast.locals.len()],
            scope: Vec::new(),
            functions: Vec::new(),
            nesting: vec![0],
            function_count: 0,
            globals: Vec::new(),
            assigned: HashSet::new(),
            fields: HashSet::new(),
            methods: HashMap::new(),
            local_functions: HashMap::new(),
            written: Vec::new(),
            is_second: false,
            types: Types::new(ast),
            meant: vec![None; ast.locals.len()],
            returns: vec![None],
            leans_on: Cell::new(None),
            global_functions: HashMap::new(),
            dynamic: false,
            meant_to_fail: 0,
        };
        budget::between();
        linter.survey(&ast.main.body);
        budget::between();
        linter
    }

    fn find_local_functions(&mut self) {
        let ast = self.ast;
        let mut add = |id: LocalId, func: &'a Function| {
            if !ast.locals[id].assigned() {
                self.local_functions.insert(id, func);
            }
        };
        ast.main.body.each_stat(&mut |stat| match &stat.kind {
            StatKind::LocalFunction { var, func } => add(*var, func),
            StatKind::Local { vars, values } => {
                for (var, value) in vars.iter().zip(values) {
                    if let ExprKind::Function(func) = &value.kind {
                        add(*var, func);
                    }
                }
            }
            _ => {}
        });
    }

    /// Goes through the script.
    fn look(&mut self) {
        self.functions.push(FunctionState { conditional: 0 });
        self.body(&self.ast.main.body);
    }

    fn report(&mut self, severity: Severity, rule: &'static str, span: Span, message: impl Into<String>) {
        let (mut severity, mut message) = (severity, message.into());
        if self.is_second {
            let Some(at) = self.leans_on.get() else { return }; // The first look finds it too.
            severity = Severity::Warning;
            message += &format!(" (According to the type on line {})", self.lines.line(at));
        }
        self.found.push(Diagnostic { severity, rule, message, span, because: Vec::new() });
    }

    fn error(&mut self, rule: &'static str, span: Span, message: impl Into<String>) {
        if self.meant_to_fail > 0 || !self.flow.paths.is_reached(span.start) {
            return; // Code that never runs never fails.
        }
        self.report(Severity::Error, rule, span, message);
        if !self.is_second {
            self.give_reasons(span);
        }
    }

    /// Gives the last problem its reasons, if it is about a value that comes from somewhere else.
    fn give_reasons(&mut self, span: Span) {
        let mut asked = None;
        if self.flow.has_value(span) {
            self.ast.main.body.each_expr(&mut |expr| {
                if expr.span == span && self.flow.value(expr).is_some() {
                    asked = Some(expr);
                }
            });
        }
        if let (Some(expr), Some(last)) = (asked, self.found.last_mut()) {
            last.because = self.because.get_or_init(|| Because::new(self.parsed)).of(expr);
        }
    }

    fn warn(&mut self, rule: &'static str, span: Span, message: impl Into<String>) {
        self.report(Severity::Warning, rule, span, message);
    }

    fn name(&self, id: LocalId) -> Rc<str> {
        self.ast.locals[id].name.clone()
    }

    /// Collects the names that are defined anywhere in the script.
    fn survey(&mut self, block: &'a Block) {
        let mut replaced = Vec::new();
        let mut writes: HashMap<Rc<str>, u32> = HashMap::new();
        block.each_stat(&mut |stat| match &stat.kind {
            StatKind::Assign { targets, .. } => {
                for target in targets {
                    self.survey_target(target);
                    if let ExprKind::Global(name) = &target.kind {
                        *writes.entry(name.clone()).or_default() += 1;
                    }
                }
            }
            StatKind::Function { target, func } => {
                self.survey_target(target);
                if let ExprKind::Global(name) = &target.kind {
                    *writes.entry(name.clone()).or_default() += 1;
                    self.global_functions.insert(name.clone(), LocalFacts::of_function(func));
                }
                if let ExprKind::Field(object, name, _) = &target.kind {
                    if let ExprKind::Local(id) = object.kind {
                        let method =
                            Method { func, is_method: func.is_method, params: func.params.clone(), span: target.span };
                        if self.methods.insert((id, name.clone()), method).is_some() {
                            replaced.push((id, name.clone()));
                        }
                    }
                }
            }
            _ => {}
        });
        budget::between();
        block.each_expr(&mut |expr| match &expr.kind {
            ExprKind::Table(items) => {
                for item in items {
                    if let TableItem::Named(name, ..) = item {
                        self.fields.insert(name.clone());
                    }
                }
            }
            ExprKind::Global(name) if ["getfenv", "setfenv", "loadstring"].contains(&&**name) => self.dynamic = true,
            _ => {}
        });
        self.global_functions.retain(|name, _| writes[name] == 1);
        for key in replaced {
            self.methods.remove(&key);
        }
    }

    fn survey_target(&mut self, target: &Expr) {
        match &target.kind {
            ExprKind::Global(name) => {
                self.assigned.insert(name.clone());
            }
            ExprKind::Field(object, name, _) => {
                self.fields.insert(name.clone());
                // A replaced function may take anything.
                if let ExprKind::Local(id) = object.kind {
                    if self.methods.contains_key(&(id, name.clone())) {
                        self.methods.remove(&(id, name.clone()));
                    }
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ statements

    /// A block whose locals go out of scope at its end.
    fn body(&mut self, block: &Block) {
        let depth = self.scope.len();
        self.statements(block);
        self.scope.truncate(depth);
    }

    /// A block that may not run, or not exactly once.
    fn conditional(&mut self, block: &Block) {
        self.functions.last_mut().expect("in a function").conditional += 1;
        self.body(block);
        self.functions.last_mut().expect("in a function").conditional -= 1;
    }

    fn statements(&mut self, block: &Block) {
        let mut defined: HashMap<String, Span> = HashMap::new();
        let mut reported = false;
        for (index, stat) in block.stats.iter().enumerate() {
            self.stat(stat);
            if !reported && self.ends(stat, block.stats.get(index + 1)) {
                // A `return` after `error()` keeps type checkers happy.
                let pointless =
                    |s: &&Stat| !matches!(s.kind, StatKind::Type(_) | StatKind::Error | StatKind::Return(_));
                let next = block.stats[index + 1..].iter().find(pointless);
                if let Some(next) = next {
                    reported = true;
                    let line = self.lines.line(stat.span.start);
                    let reason = match stat.kind {
                        StatKind::While { .. } | StatKind::Repeat { .. } => "the loop above never ends",
                        StatKind::Call(_) => "'error' stops the function",
                        _ => "the code above always leaves this block",
                    };
                    self.warn("UnreachableCode", next.span, format!("This never runs: {reason} (line {line})"));
                }
            }
            let function = match &stat.kind {
                StatKind::Function { target, .. } => infer::path(self, target).map(|path| (path, target.span)),
                StatKind::LocalFunction { var, .. } => Some((format!("local {var}"), stat.span)),
                _ => None,
            };
            if let Some((path, span)) = function {
                if let Some(first) = defined.insert(path.clone(), span) {
                    let line = self.lines.line(first.start);
                    self.warn("DuplicateFunction", span, format!("This replaces '{path}' from line {line}"));
                }
            }
        }
    }

    /// Whether a run can come to the statement, but never gets past it to the next one.
    fn ends(&self, stat: &Stat, next: Option<&Stat>) -> bool {
        next.is_some_and(|next| self.flow.is_cut_off(next.span.start) && !self.flow.is_cut_off(stat.span.start))
    }

    fn declare(&mut self, id: LocalId) {
        let function = *self.nesting.last().expect("in a function");
        let local = &self.ast.locals[id];
        let hidden = self.scope.iter().rev().find(|(other, _)| self.ast.locals[*other].name == local.name);
        if let Some((other, owner)) = hidden {
            let outer = &self.ast.locals[*other];
            if *owner == function
                && self.facts[*other].empty
                && local.kind == LocalKind::Variable
                && !outer.reads.is_empty()
            {
                let line = self.lines.line(outer.span.start);
                let message = format!(
                    "This creates a second '{name}', and the one from line {line} stays nil; remove 'local' to set that one",
                    name = local.name
                );
                self.warn("LocalShadow", local.span, message);
            }
        }
        self.scope.push((id, function));
    }

    fn declare_all(&mut self, ids: &[LocalId]) {
        for (index, id) in ids.iter().enumerate() {
            let local = &self.ast.locals[*id];
            let twice = ids[..index].iter().any(|other| self.ast.locals[*other].name == local.name);
            if twice && !local.name.starts_with('_') {
                self.warn("DuplicateLocal", local.span, format!("'{}' is already declared in this list", local.name));
            }
            self.declare(*id);
        }
    }

    fn stat(&mut self, stat: &Stat) {
        self.steps.tick();
        match &stat.kind {
            StatKind::Local { vars, values } => {
                values.iter().for_each(|value| self.expr(value));
                self.balance(vars.len(), values, stat.span);
                self.note_types(vars, values);
                for (index, var) in vars.iter().enumerate() {
                    self.facts[*var] = self.initial_facts(*var, values, index);
                    if let Some(value) = values.get(index) {
                        self.declared_values(*var, value);
                    }
                }
                self.declare_all(vars);
                for (index, var) in vars.iter().enumerate() {
                    self.check_unused(*var, values.get(index));
                }
            }
            StatKind::LocalFunction { var, func } => {
                self.facts[*var] = self.function_facts(*var, func);
                self.declare(*var);
                self.function(func);
                let local = &self.ast.locals[*var];
                if local.reads.is_empty() && !local.is_exported && !local.name.starts_with('_') {
                    let message = format!("The function '{}' is never used; name it '_{0}' to silence", local.name);
                    self.warn("FunctionUnused", local.span, message);
                }
            }
            StatKind::Function { target, func } => {
                self.target(target);
                self.function(func);
            }
            StatKind::Assign { targets, values } => {
                values.iter().for_each(|value| self.expr(value));
                self.balance(targets.len(), values, stat.span);
                for (target, value) in targets.iter().zip(values) {
                    self.assigned_value(target, value);
                    // Assigning a member to itself can have an effect, e.g. to clamp it.
                    let plain = matches!(target.kind, ExprKind::Local(_) | ExprKind::Global(_));
                    if plain && infer::same(target, value) {
                        self.warn("SelfAssignment", stat.span, "This assigns a variable to itself, which does nothing");
                    }
                }
                for (index, target) in targets.iter().enumerate() {
                    if targets[..index].iter().any(|other| infer::same(other, target)) {
                        self.warn("DuplicateLocal", target.span, "This is already assigned in the same statement");
                    }
                    self.target(target);
                }
            }
            StatKind::Compound { target, op, value } => {
                self.expr(target);
                self.expr(value);
                self.operands(*op, target, value, stat.span);
                self.target(target);
            }
            StatKind::Call(call) => {
                self.expr(call);
                self.unused_result(call);
            }
            StatKind::Do(block) => self.body(block),
            StatKind::While { cond, body } => {
                self.with_condition(cond, |lint| lint.conditional(body));
                self.impossible(cond, body, true);
                self.endless(stat);
            }
            StatKind::Repeat { body, cond } => {
                // The condition can see the locals of the body.
                let depth = self.scope.len();
                self.statements(body);
                self.condition(cond);
                self.scope.truncate(depth);
                self.endless(stat);
            }
            StatKind::If { arms, otherwise } => {
                for (index, (cond, block)) in arms.iter().enumerate() {
                    self.with_condition(cond, |lint| lint.conditional(block));
                    if let Some((first, _)) = arms[..index].iter().find(|(other, _)| infer::same(other, cond)) {
                        let line = self.lines.line(first.span.start);
                        let message = format!("This was already checked on line {line}, so this branch never runs");
                        self.warn("DuplicateCondition", cond.span, message);
                    }
                    self.impossible(cond, block, true);
                }
                if let Some(block) = otherwise {
                    self.conditional(block);
                    let (cond, _) = arms.last().expect("an if has a condition");
                    self.impossible(cond, block, false);
                }
            }
            StatKind::NumericFor { var, from, to, step, body } => {
                self.note_types(&[*var], &[]);
                [Some(from), Some(to), step.as_ref()].into_iter().flatten().for_each(|value| self.expr(value));
                self.for_range(from, to, step.as_ref());
                let depth = self.scope.len();
                if !self.ast.locals[*var].assigned() {
                    self.facts[*var].ty = Type::Number;
                }
                self.declare(*var);
                self.conditional(body);
                self.scope.truncate(depth);
            }
            StatKind::GenericFor { vars, values, body } => {
                values.iter().for_each(|value| self.expr(value));
                if let [value] = values.as_slice() {
                    self.iterated(value);
                }
                self.note_items(vars, values);
                self.listed(vars, values);
                let depth = self.scope.len();
                self.declare_all(vars);
                self.conditional(body);
                self.scope.truncate(depth);
            }
            StatKind::Return(values) => {
                values.iter().for_each(|value| self.expr(value));
                self.declared_results(values);
            }
            StatKind::Break | StatKind::Continue | StatKind::Type(_) | StatKind::Error => {}
        }
    }

    /// Looks at a condition and at what runs when it is true, which can use the local of the condition.
    fn with_condition(&mut self, cond: &Expr, look: impl FnOnce(&mut Self)) {
        let ExprKind::Let(var, value) = &cond.kind else {
            self.condition(cond);
            return look(self);
        };
        self.expr(value);
        let depth = self.scope.len();
        self.note_types(&[*var], std::slice::from_ref(&**value));
        self.declare(*var);
        look(self);
        self.check_unused(*var, Some(value));
        self.scope.truncate(depth);
    }

    /// Reports a condition after which code comes that no run gets to, because of what holds on every path to it.
    fn impossible(&mut self, cond: &Expr, block: &Block, answer: bool) {
        if self.is_second {
            return; // It has nothing to do with types.
        }
        let Some(first) = block.stats.first() else { return };
        let (cond_at, at) = (cond.span.start, first.span.start);
        let reaches = |at: u32| self.flow.paths.is_reached(at);
        if !reaches(cond_at) || reaches(at) || self.flow.is_cut_off(at) {
            return;
        }
        // "local DEBUG = false" is a switch, and those who wrote it know what it turns off.
        let mut is_switch = false;
        cond.walk(&mut |expr| {
            is_switch |= matches!(expr.kind, ExprKind::Local(id) if self.flow.is_fixed(id));
        });
        let is_explained = |one: &Diagnostic| cond.span.start <= one.span.start && one.span.end <= cond.span.end;
        if is_switch || self.found.iter().rev().take(20).any(is_explained) {
            return;
        }
        // The first value that says something by itself, such as 25 or "above 5".
        let mut known = None;
        cond.walk(&mut |expr| {
            let name = match &expr.kind {
                ExprKind::Local(id) => self.name(*id),
                ExprKind::Field(_, name, _) => name.clone(),
                // "if data == nil" after "local data = load()", where load gives false if it fails.
                ExprKind::Binary(BinOp::Eq | BinOp::Ne, a, b) if matches!(b.kind, ExprKind::Nil) => {
                    let ExprKind::Local(id) = a.kind else { return };
                    if known.is_none() && self.flow.value(a).is_some_and(|value| !value.can(NILS) && value.can(FALSE)) {
                        known = Some(format!("'{}' can be false here, but never nil", self.name(id)));
                    }
                    return;
                }
                _ => return,
            };
            let Some(value) = self.flow.value(expr) else { return };
            if known.is_none()
                && (value.is_constant() || value.is(NILS | FALSE) || matches!(value.what, What::Numbers(_)))
            {
                known = Some(format!("'{name}' is {} here", value.describe()));
            }
        });
        // A game has many checks that aren't needed right now, such as "if not part then return end" where every call
        // gives a part. They are there to be safe. What can only be one certain value is another matter.
        if self.only_errors && known.is_none() {
            return;
        }
        let because = self.because.get_or_init(|| Because::new(self.parsed));
        if self.only_errors && !because.is_by_itself(cond) {
            return;
        }
        let because = because.of(cond);
        let message = match (known, answer) {
            (Some(known), true) => format!("{known}, so this can't be true, and the code below it never runs"),
            (Some(known), false) => format!("{known}, so this is always true, and the code after 'else' never runs"),
            (None, true) => {
                "This can't be true here after what was checked above, so the code below it never runs".into()
            }
            (None, false) => {
                "This is always true here after what was checked above, so the code after 'else' never runs".into()
            }
        };
        self.warn("ImpossibleCondition", cond.span, message);
        self.found.last_mut().expect("the one from above").because = because;
    }

    /// Reports a function that gives a value on some paths, and comes to its end without one on others.
    fn implicit_return(&mut self, func: &Function) {
        if self.only_errors || !self.flow.paths.ends_by_itself(self.flow.paths.function_at(func.span.start)) {
            return;
        }
        let Some(given) = value_returned(&func.body) else { return };
        let line = self.lines.line(given.start);
        let name = func.name.as_ref().map_or("This function".into(), |name| format!("'{name}'"));
        let message = format!(
            "{name} gives a value on line {line}, but can also come to its end without one; add a 'return' there"
        );
        self.warn("ImplicitReturn", Span { start: func.span.start, end: func.span.start + 8 }, message);
    }

    fn function(&mut self, func: &Function) {
        self.function_count += 1;
        self.nesting.push(self.function_count);
        self.functions.push(FunctionState { conditional: 0 });
        let depth = self.scope.len();
        self.note_types(&func.params, &[]);
        self.returns.push(self.written.get(func.id).copied().flatten().and_then(|func| func.returns.as_deref()));
        self.declare_all(&func.params);
        self.statements(&func.body);
        self.returns.pop();
        self.implicit_return(func);
        self.scope.truncate(depth);
        self.functions.pop();
        self.nesting.pop();
    }

    fn initial_facts(&self, var: LocalId, values: &[Expr], index: usize) -> LocalFacts {
        if self.meant[var].is_some() {
            return LocalFacts::default(); // The type says what it is.
        }
        // Something from another script can be different one day, so the place where it is used decides.
        if self.ast.locals[var].assigned() || self.flow.is_borrowed(var) {
            return LocalFacts::default();
        }
        match values.get(index) {
            Some(value) => match &value.ungrouped().kind {
                ExprKind::Function(func) => self.function_facts(var, func),
                // A table may get a metatable later on.
                ExprKind::Table(_) => LocalFacts::default(),
                ExprKind::Nil => LocalFacts { ty: Type::Nil, ..LocalFacts::default() },
                _ => LocalFacts { ty: self.infer(value), ..LocalFacts::default() },
            },
            None if values.last().is_none_or(|last| !last.is_multi()) => {
                LocalFacts { ty: Type::Nil, empty: values.is_empty(), ..LocalFacts::default() }
            }
            _ => LocalFacts::default(),
        }
    }

    fn function_facts(&self, var: LocalId, func: &Function) -> LocalFacts {
        if self.ast.locals[var].assigned() {
            return LocalFacts::default();
        }
        LocalFacts::of_function(func)
    }

    fn check_unused(&mut self, var: LocalId, value: Option<&Expr>) {
        let local = &self.ast.locals[var];
        let name = &local.name;
        if !local.reads.is_empty() {
            if self.facts[var].empty {
                let message = format!("'{name}' never gets a value, so it is always nil");
                self.warn("UninitializedLocal", local.span, message);
            } else if let (Some(first), false) = (local.writes.first(), self.only_errors) {
                let line = self.lines.line(first.span.start);
                let message = format!("'{name}' has no value yet here, the first one comes on line {line}");
                let unset = local.reads.iter().filter(|place| !place.in_type && self.flow.is_unset(place.span.start));
                // Only once: the others have the same reason.
                if let Some(place) = unset.min_by_key(|place| place.span.start) {
                    self.warn("UninitializedLocal", place.span, message);
                }
            }
            return;
        }
        if name.starts_with('_') || local.is_exported {
            return;
        }
        let import = value.is_some_and(|value| match &value.ungrouped().kind {
            ExprKind::Call(call) => match &call.method {
                Some((method, _)) => &**method == "GetService",
                None => match &call.func.kind {
                    ExprKind::Global(name) => &**name == "require",
                    ExprKind::Local(id) => &*self.name(*id) == "require",
                    _ => false,
                },
            },
            _ => false,
        });
        let (rule, message) = if import {
            ("ImportUnused", format!("'{name}' is never used"))
        } else if local.assigned() {
            ("LocalUnused", format!("'{name}' is assigned but never read"))
        } else {
            ("LocalUnused", format!("'{name}' is never used; name it '_{name}' to silence"))
        };
        self.warn(rule, local.span, message);
    }

    fn balance(&mut self, targets: usize, values: &[Expr], span: Span) {
        let Some(last) = values.last() else { return };
        if values.len() > targets {
            let message =
                format!("This has more values ({}) than variables ({targets}); the rest is ignored", values.len());
            self.warn("UnbalancedAssignment", span, message);
        } else if values.len() < targets && !last.is_multi() && !matches!(last.kind, ExprKind::Nil) {
            let message =
                format!("This has more variables ({targets}) than values ({}); the rest becomes nil", values.len());
            self.warn("UnbalancedAssignment", span, message);
        }
    }

    /// Reports a loop that does nothing but keep the game busy.
    fn endless(&mut self, stat: &Stat) {
        let paths = &self.flow.paths;
        let Some(one) = paths.loop_at(stat.span.start).filter(|one| !paths.can_leave(one)) else { return };
        // Any call may wait, and operators may call metamethods; the latter
        // is so rare here that it is left out.
        let mut acts = Vec::new();
        stat.each_expr(&mut |expr| {
            if let ExprKind::Call(_) = expr.kind {
                acts.push((expr.span.start, Act::MayWait));
            }
        });
        if loops::kind(paths, one, &acts) == Kind::Freezes {
            let message = "This loop never waits or ends, so the game freezes here; add task.wait() inside";
            self.error("InfiniteLoop", Span { start: stat.span.start, end: stat.span.start + 5 }, message);
        }
    }

    fn for_range(&mut self, from: &Expr, to: &Expr, step: Option<&Expr>) {
        let span = from.span.to(to.span);
        let is_length = |e: &Expr| matches!(e.ungrouped().kind, ExprKind::Unary(UnOp::Len, _));
        match (infer::constant(from), infer::constant(to), step) {
            (_, _, Some(step)) if infer::constant(step) == Some(0.0) => {
                self.error("ForRange", step.span, "The step is 0, so this loop never ends");
            }
            (Some(from), Some(to), None) if from > to => {
                self.warn(
                    "ForRange",
                    span,
                    format!("This loop never runs: {from} is above {to}; add ', -1' to count down"),
                );
            }
            (None, Some(_), None) if is_length(from) => {
                self.warn("ForRange", span, "This loop counts up from the length of a table; add ', -1' to count down");
            }
            (Some(from), None, None) if from == 0.0 && is_length(to) => {
                self.warn("ForRange", span, "Tables start at index 1, but this loop starts at 0");
            }
            _ => {}
        }
    }

    /// Checks what a `for ... in` loop goes through.
    fn iterated(&mut self, value: &Expr) {
        let ty = self.infer(value);
        let hint = match ty {
            Type::Nil | Type::Bool | Type::Number | Type::Str => "",
            Type::Object(name, _) if self.api.types[name].is_class => "; did you mean to add ':GetChildren()'?",
            _ => return,
        };
        self.error(
            "TypeMismatch",
            value.span,
            format!("This loop goes through {}, which is not possible{hint}", ty.describe()),
        );
    }

    // ------------------------------------------------------------- globals

    fn use_global(&mut self, name: &Rc<str>, span: Span, kind: Use) {
        self.globals.push(GlobalUse {
            name: name.clone(),
            span,
            kind,
            function: *self.nesting.last().expect("in a function"),
            conditional: self.functions.last().expect("in a function").conditional > 0,
        });
    }

    /// Whether a global has its built-in meaning.
    fn is_builtin(&self, name: &str) -> bool {
        !self.dynamic && self.api.globals.contains_key(name) && !self.assigned.contains(name)
    }

    /// Reports the calls that the interpreter saw stop with an error, unless the place inside is reported already.
    fn failing_calls(&mut self) {
        for (span, failure) in self.flow.failures() {
            let is_told = self.found.iter().any(|one| {
                let is_inside = |at: u32| one.span.start <= at && at <= one.span.end;
                one.severity == Severity::Error
                    && (failure.at.is_some_and(is_inside) || span.start <= one.span.start && one.span.end <= span.end)
            });
            if is_told {
                continue;
            }
            let before = self.found.len();
            self.error("FailingCall", *span, format!("This call always fails: {}", failure.says));
            if self.found.len() > before && (failure.at.is_some() || failure.there.is_some()) {
                let last = self.found.last_mut().expect("the one from above");
                let says = "It stops here with what is given to it".into();
                last.because.push(Reason { at: failure.at.unwrap_or(span.start), says, there: failure.there });
            }
        }
    }

    /// The checks that need to have seen every use of a global.
    fn finish(&mut self) {
        let uses = std::mem::take(&mut self.globals);
        if self.dynamic {
            return;
        }
        let mut first: HashMap<&str, &GlobalUse> = HashMap::new();
        let mut shared: HashSet<&str> = HashSet::new();
        for global in &uses {
            let start = *first.entry(&global.name).or_insert(global);
            if start.function != global.function {
                shared.insert(&global.name);
            }
        }
        // TestEZ also has "fail", but only in its tests.
        let is_test = first.contains_key("it") || first.contains_key("describe");
        let mut unknown = Unknown::default();
        for global in &uses {
            self.steps.tick();
            let name = &*global.name;
            let builtin = self.api.globals.get(name);
            if let Some(deprecated) = builtin {
                if global.kind == Use::Write {
                    let message = format!(
                        "This replaces the built-in '{name}' for the whole script; use another name or 'local'"
                    );
                    self.warn("BuiltinGlobalWrite", global.span, message);
                } else if let (Some(replacement), false) = (deprecated, self.assigned.contains(name)) {
                    self.warn("DeprecatedGlobal", global.span, deprecation(name, replacement));
                }
            } else if !self.assigned.contains(name) && !TEST_GLOBALS.contains(&name) && !(name == "fail" && is_test) {
                self.unknown_global(global, &mut unknown);
            }
        }
        for (name, start) in first {
            let written = name != "_" && start.kind == Use::Write && !start.conditional && start.function != 0;
            if written && !shared.contains(name) && !self.api.globals.contains_key(name) {
                let message = format!("The global '{name}' is only used in this function; add 'local' in front");
                self.warn("GlobalUsedAsLocal", start.span, message);
            }
        }
    }

    fn unknown_global(&mut self, global: &GlobalUse, seen: &mut Unknown<'a>) {
        let severity = if global.kind == Use::Needed { Severity::Error } else { Severity::Warning };
        if self.only_errors && severity == Severity::Warning {
            return;
        }
        let name = &*global.name;
        if seen.locals.is_empty() {
            for local in &self.ast.locals {
                seen.locals.entry(&local.name).or_default().push(local);
            }
            seen.locals.values_mut().for_each(|locals| locals.sort_by_key(|local| local.span.start));
        }
        // The closest declaration, one above if possible.
        let local = seen.locals.get(name).map(|locals| {
            let above = locals.partition_point(|local| local.span.start <= global.span.start);
            locals[above.saturating_sub(1)]
        });
        let explanation = match local {
            Some(local) => {
                let line = self.lines.line(local.span.start);
                match local.kind {
                    LocalKind::Parameter => {
                        format!("it is a parameter of the function on line {line} and only exists there")
                    }
                    _ if local.span.start > global.span.start => {
                        format!("its declaration on line {line} comes later; move that above this line")
                    }
                    _ => format!("the one declared on line {line} only exists inside its own block"),
                }
            }
            None => match seen.explanations.get(name) {
                Some(explanation) => explanation.clone(),
                None => {
                    let explanation = self.explain(name, seen.locals.keys().copied());
                    seen.explanations.insert(name.to_owned(), explanation.clone());
                    explanation
                }
            },
        };
        let message = format!("'{name}' does not exist here: {explanation}");
        self.report(severity, "UnknownGlobal", global.span, message);
    }

    /// What somebody who wrote a name that nothing declares may have meant.
    fn explain<'n>(&'n self, name: &str, locals: impl Iterator<Item = &'n str>) -> String {
        let known = self.api.globals.iter().filter(|(_, old)| old.is_none()).map(|(name, _)| *name);
        let library = self.api.libraries.iter().find(|(library, members)| {
            !self.api.types.contains_key(*library) && members.contains_key(name) && name.len() > 2
        });
        match closest(name, locals.chain(known).chain(self.assigned.iter().map(|name| &**name))) {
            Some(hint) => format!("did you mean '{hint}'?"),
            None if self.api.enums.contains_key(name) => format!("did you mean 'Enum.{name}'?"),
            None if self.api.types.get(name).is_some_and(|ty| ty.service) => {
                format!("get the service with game:GetService(\"{name}\") first")
            }
            None => match library {
                Some((library, _)) => format!("did you mean '{library}.{name}'?"),
                None => "nothing in this script sets it".into(),
            },
        }
    }
}

/// What the messages about unknown globals share, so that a script with thousands of them stays quick.
#[derive(Default)]
struct Unknown<'a> {
    /// Every local by its name, from top to bottom.
    locals: HashMap<&'a str, Vec<&'a Local>>,
    explanations: HashMap<String, String>,
}

/// Writes out a number of arguments.
fn arguments(count: usize) -> String {
    format!("{count} argument{}", if count == 1 { "" } else { "s" })
}

fn deprecation(name: &str, replacement: &str) -> String {
    match replacement {
        "" => format!("'{name}' is deprecated"),
        _ => format!("'{name}' is deprecated, use '{replacement}' instead"),
    }
}

/// Whether a function body returns anything, not counting nested functions.
fn returns_value(block: &Block) -> bool {
    any_return(block, &mut |values| !values.is_empty()).is_some()
}

/// The first `return` with a value that isn't just `nil`.
fn value_returned(block: &Block) -> Option<Span> {
    any_return(block, &mut |values| values.iter().any(|value| !matches!(value.ungrouped().kind, ExprKind::Nil)))
}

/// The first `return` of a function body, not counting nested functions, whose values are the wanted ones.
fn any_return(block: &Block, is_wanted: &mut dyn FnMut(&[Expr]) -> bool) -> Option<Span> {
    block.stats.iter().find_map(|stat| match &stat.kind {
        StatKind::Return(values) => is_wanted(values).then_some(stat.span),
        _ => {
            let mut found = None;
            stat.parts(&mut |part| {
                if let (Part::Block(block), None) = (part, found) {
                    found = any_return(block, is_wanted);
                }
            });
            found
        }
    })
}
