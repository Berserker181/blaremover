//! Which remotes a listener can hear, when its script doesn't say their names: `for _, remote in folder:GetChildren() do
//! remote.OnServerEvent:Connect(...)` hears what is in that folder, and no other remote of the game.

use std::collections::HashMap;
use std::sync::Arc;

use crate::ast::{Ast, BinOp, Call, Expr, ExprKind, LocalId, Stat, StatKind};
use crate::flow::Flow;
use crate::ways::{self, Base, Ways};

/// Values of values further than this aren't followed.
const DEEP: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Reach {
    /// Nobody can say which ones.
    Any,
    /// Those with this name.
    Named(Arc<str>),
    /// Those that are somewhere in a folder with this name.
    Inside(Arc<str>),
}

/// A message to the server, through a remote whose whole way from "game" is known.
#[derive(Debug, PartialEq)]
pub struct Sent {
    /// Where the name of the method starts, in bytes.
    pub at: u32,
    pub steps: Vec<Arc<str>>,
}

#[derive(Default, Debug, PartialEq)]
pub struct Remotes {
    /// Where "OnServerEvent" stands behind a variable, in bytes, and what can be in the variable. Nothing if it can only
    /// be a remote that nobody else knows.
    pub heard: Vec<(u32, Vec<Reach>)>,
    pub sent: Vec<Sent>,
}

/// What a variable gets.
#[derive(Clone, Copy)]
enum Get<'t> {
    Value(&'t Expr),
    /// Each of the things in here, one after the other.
    Each(&'t Expr),
    /// The argument of a local function, with its place.
    Argument(LocalId, usize),
    Unknown,
}

#[derive(Default)]
struct Script<'t> {
    gets: HashMap<LocalId, Vec<Get<'t>>>,
    /// What is written to the "Name" of a variable.
    names: HashMap<LocalId, Vec<&'t Expr>>,
    calls: HashMap<LocalId, Vec<&'t Call>>,
}

impl Remotes {
    pub fn new<'t>(ast: &'t Ast, flow: &Flow, value: &dyn Fn(LocalId) -> Option<&'t Expr>) -> Self {
        let ways = Ways { value, name: &|expr| ways::name(expr, flow) };
        let mut all = Self::default();
        let mut listeners = Vec::new();
        ast.main.body.each_expr(&mut |expr| match &expr.kind {
            ExprKind::Field(object, name, span) if matches!(&**name, "OnServerEvent" | "OnServerInvoke") => {
                if let ExprKind::Local(id) = object.kind {
                    listeners.push((span.start, id));
                }
            }
            ExprKind::Call(call) => {
                let is_message = |name: &str| matches!(name, "FireServer" | "InvokeServer");
                if call.method.as_ref().is_some_and(|(name, _)| is_message(name)) {
                    let mut steps = Vec::new();
                    let base = ways.to(&call.func, &mut steps, 0);
                    if base == Base::Game && !steps.iter().any(|step| &**step == "Parent") {
                        all.sent.push(Sent { at: call.name_at(), steps });
                    }
                }
            }
            _ => {}
        });
        if !listeners.is_empty() {
            let script = Script::new(ast);
            let hear = |(at, id)| {
                let mut reaches = Vec::new();
                script.of_variable(id, ast, &ways, 0, &mut reaches);
                (at, reaches)
            };
            all.heard = listeners.into_iter().map(hear).collect();
        }
        all
    }
}

impl<'t> Script<'t> {
    fn new(ast: &'t Ast) -> Self {
        let mut all = Self::default();
        ast.main.body.each_stat(&mut |stat| all.see(stat));
        ast.main.body.each_expr(&mut |expr| {
            if let ExprKind::Call(call) = &expr.kind {
                if let (ExprKind::Local(id), None) = (&call.func.kind, &call.method) {
                    all.calls.entry(*id).or_default().push(call);
                }
            }
        });
        all
    }

    fn add(&mut self, id: LocalId, get: Get<'t>) {
        self.gets.entry(id).or_default().push(get);
    }

    fn see(&mut self, stat: &'t Stat) {
        let value = |values: &'t [Expr], at: usize| match (values.get(at), values.last()) {
            (Some(value), _) => Some(Get::Value(value)),
            (None, Some(last)) if last.is_multi() => Some(Get::Unknown),
            _ => None,
        };
        match &stat.kind {
            StatKind::Local { vars, values } => {
                for (at, var) in vars.iter().enumerate() {
                    if let Some(get) = value(values, at) {
                        self.add(*var, get);
                    }
                    if let Some(ExprKind::Function(func)) = values.get(at).map(|value| &value.kind) {
                        self.add_params(*var, &func.params);
                    }
                }
            }
            StatKind::LocalFunction { var, func } => self.add_params(*var, &func.params),
            StatKind::Assign { targets, values } => {
                for (at, target) in targets.iter().enumerate() {
                    let get = value(values, at);
                    match &target.kind {
                        ExprKind::Local(id) => self.add(*id, get.unwrap_or(Get::Unknown)),
                        ExprKind::Field(object, name, _) if &**name == "Name" => {
                            if let (ExprKind::Local(id), Some(Get::Value(name))) = (&object.kind, get) {
                                self.names.entry(*id).or_default().push(name);
                            }
                        }
                        _ => {}
                    }
                }
            }
            StatKind::GenericFor { vars, values, .. } => {
                let get = if let [all] = &**values { Get::Each(all) } else { Get::Unknown };
                vars.iter().for_each(|var| self.add(*var, get));
            }
            StatKind::NumericFor { var, .. } => self.add(*var, Get::Unknown),
            StatKind::Compound { target: Expr { kind: ExprKind::Local(id), .. }, .. } => self.add(*id, Get::Unknown),
            _ => {}
        }
    }

    fn add_params(&mut self, func: LocalId, params: &[LocalId]) {
        for (at, param) in params.iter().enumerate() {
            self.add(*param, Get::Argument(func, at));
        }
    }

    fn of_variable(&self, id: LocalId, ast: &Ast, ways: &Ways<'_, 't>, depth: usize, all: &mut Vec<Reach>) {
        let gets = self.gets.get(&id).filter(|_| depth < DEEP && !all.contains(&Reach::Any));
        let Some(gets) = gets else { return add(all, Reach::Any) };
        for get in gets {
            match *get {
                Get::Value(value) => self.of_value(value, Some(id), ast, ways, depth + 1, all),
                Get::Each(list) => add(all, each(list, ways)),
                Get::Argument(func, at) => {
                    let calls = self.calls.get(&func).map_or(&[][..], Vec::as_slice);
                    // Somebody else can have the function too, and it can be another one.
                    let is_ours = self.gets.get(&func).is_none_or(|gets| gets.len() == 1);
                    if !is_ours || ast.locals[func].is_exported || ast.locals[func].reads.len() != calls.len() {
                        return add(all, Reach::Any);
                    }
                    for call in calls {
                        match (call.args.get(at), call.args.last()) {
                            (Some(value), _) => self.of_value(value, None, ast, ways, depth + 1, all),
                            (None, Some(last)) if last.is_multi() => add(all, Reach::Any),
                            _ => {}
                        }
                    }
                }
                Get::Unknown => add(all, Reach::Any),
            }
        }
    }

    /// `holder` is the variable that has it.
    fn of_value(
        &self,
        value: &'t Expr,
        holder: Option<LocalId>,
        ast: &Ast,
        ways: &Ways<'_, 't>,
        depth: usize,
        all: &mut Vec<Reach>,
    ) {
        if depth >= DEEP {
            return add(all, Reach::Any);
        }
        match &value.kind {
            ExprKind::Nil | ExprKind::Bool(_) => return,
            ExprKind::Group(value) => return self.of_value(value, holder, ast, ways, depth + 1, all),
            ExprKind::Local(id) => return self.of_variable(*id, ast, ways, depth + 1, all),
            ExprKind::Binary(BinOp::Or, one, other) => {
                self.of_value(one, holder, ast, ways, depth + 1, all);
                return self.of_value(other, holder, ast, ways, depth + 1, all);
            }
            ExprKind::Binary(BinOp::And, _, value) => return self.of_value(value, holder, ast, ways, depth + 1, all),
            ExprKind::Call(call) if makes_instance(call) => {
                // Without a name it is called "RemoteEvent", like its class.
                let names = holder.and_then(|id| self.names.get(&id)).map_or(&[][..], Vec::as_slice);
                for name in names {
                    add(all, (ways.name)(name).map_or(Reach::Any, Reach::Named));
                }
                return;
            }
            _ => {}
        }
        let mut steps = Vec::new();
        ways.to(value, &mut steps, 0);
        if let Some(name) = steps.pop().filter(|name| &**name != "Parent") {
            return add(all, Reach::Named(name));
        }
        // "folder[name]" and "folder:WaitForChild(name)", with a name that nobody knows.
        add(
            all,
            match &value.kind {
                ExprKind::Index(object, _) => inside(object, ways),
                ExprKind::Call(call) => match &call.method {
                    Some((name, _)) if matches!(&**name, "WaitForChild" | "FindFirstChild") => inside(&call.func, ways),
                    _ => Reach::Any,
                },
                _ => Reach::Any,
            },
        );
    }
}

fn add(all: &mut Vec<Reach>, reach: Reach) {
    if reach == Reach::Any {
        all.clear();
    }
    if !all.contains(&reach) && !all.contains(&Reach::Any) {
        all.push(reach);
    }
}

fn makes_instance(call: &Call) -> bool {
    match (&call.method, &call.func.kind) {
        (None, ExprKind::Field(class, name, _)) => {
            &**name == "new" && matches!(&class.kind, ExprKind::Global(class) if &**class == "Instance")
        }
        _ => false,
    }
}

fn inside<'t>(folder: &'t Expr, ways: &Ways<'_, 't>) -> Reach {
    let mut steps = Vec::new();
    ways.to(folder, &mut steps, 0);
    steps.pop().filter(|name| &**name != "Parent").map_or(Reach::Any, Reach::Inside)
}

/// What a loop over `list` goes through.
fn each<'t>(list: &'t Expr, ways: &Ways<'_, 't>) -> Reach {
    let ExprKind::Call(call) = &list.ungrouped().kind else { return Reach::Any };
    match (&call.method, &call.func.kind) {
        (Some((name, _)), _) if matches!(&**name, "GetChildren" | "GetDescendants") => inside(&call.func, ways),
        (None, ExprKind::Global(name)) if matches!(&**name, "pairs" | "ipairs") && call.args.len() == 1 => {
            each(&call.args[0], ways)
        }
        _ => Reach::Any,
    }
}

impl Reach {
    /// Can it hear a message through this remote? The way to it is only there if all of it is known.
    pub fn hears(&self, remote: &str, way: Option<&[Arc<str>]>) -> bool {
        match self {
            Self::Any => true,
            Self::Named(name) => **name == *remote,
            Self::Inside(folder) => {
                way.and_then(|way| way.split_last()).is_none_or(|(_, folders)| folders.contains(folder))
            }
        }
    }
}
