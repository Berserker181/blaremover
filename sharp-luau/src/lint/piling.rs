//! Connections that pile up: `button.Activated:Connect(...)` in something that runs again and again, for the same event
//! each time, where nobody keeps the connection. After ten times, ten copies of the function run for one click.

use std::collections::HashMap;

use crate::ast::*;
use crate::because::Reason;
use crate::diag::{Diagnostic, Severity, Span};
use crate::game::is_frame_event;
use crate::parser::Parsed;

use super::roblox::{api, MemberKind, Type};

/// Something that runs more than once.
#[derive(Clone)]
struct Again {
    span: Span,
    /// How it is told, and where.
    why: Reason,
    /// The game tells a player or a character that is new. "stacking-loop" is about loops in there.
    is_for_players: bool,
    /// Something in it ends things, remembers that it was here, or leaves the loop.
    is_careful: bool,
}

struct Look<'t> {
    ast: &'t Ast,
    /// The first value of each variable that never gets another one.
    values: HashMap<LocalId, &'t Expr>,
    /// Functions with a name that an event calls.
    handlers: HashMap<LocalId, &'t Call>,
    around: Vec<Again>,
    found: Vec<Diagnostic>,
}

fn is_connect(name: &str) -> bool {
    matches!(name, "Connect" | "connect" | "ConnectParallel")
}

/// The event and what it calls, if this connects something.
fn connects(call: &Call) -> Option<(&Expr, &Expr)> {
    let ((name, _), [handler]) = (call.method.as_ref()?, &call.args[..]) else { return None };
    is_connect(name).then_some((&call.func, handler))
}

/// The name of an event: "Touched" of `part.Touched`, or the property of `part:GetPropertyChangedSignal("Name")`.
fn name_of(event: &Expr) -> Option<&str> {
    match &event.ungrouped().kind {
        ExprKind::Field(_, name, _) => Some(name),
        ExprKind::Call(call) => call.method.as_ref().map(|(name, _)| &**name),
        _ => None,
    }
}

/// Events that an object has only once.
fn comes_once(name: &str) -> bool {
    matches!(name, "Died" | "Destroying" | "Completed" | "Ended" | "Stopped" | "Loaded" | "PlayerRemoving" | "Close")
}

pub fn find(parsed: &Parsed) -> Vec<Diagnostic> {
    let ast = &parsed.ast;
    let mut look =
        Look { ast, values: HashMap::new(), handlers: HashMap::new(), around: Vec::new(), found: Vec::new() };
    let mut any = false;
    ast.main.body.each_expr(&mut |expr| {
        let ExprKind::Call(call) = &expr.kind else { return };
        let Some((_, handler)) = connects(call) else { return };
        any = true;
        if let ExprKind::Local(id) = handler.kind {
            look.handlers.insert(id, call);
        }
    });
    if !any {
        return Vec::new();
    }
    ast.main.body.each_stat(&mut |stat| {
        if let StatKind::Local { vars, values } = &stat.kind {
            for (id, value) in vars.iter().zip(values).filter(|(id, _)| !ast.locals[**id].assigned()) {
                look.values.insert(*id, value);
            }
        }
    });
    look.block(&ast.main.body);
    look.found
}

/// Whether this ends something, remembers that it was here, or leaves early.
fn is_careful(body: &Block, is_loop: bool) -> bool {
    let mut careful = false;
    let mut see_stat = |stat: &Stat| match &stat.kind {
        StatKind::Break | StatKind::Return(_) => careful |= is_loop,
        // "started = true", "part:SetAttribute(...)" is a call.
        StatKind::Assign { values, .. } => {
            careful |= values.iter().any(|value| matches!(value.kind, ExprKind::Bool(_)));
        }
        _ => {}
    };
    body.each_stat(&mut see_stat);
    body.each_expr(&mut |expr| {
        if let ExprKind::Call(call) = &expr.kind {
            let name = match (&call.method, &call.func.kind) {
                (Some((name, _)), _) => name,
                (None, ExprKind::Field(_, name, _) | ExprKind::Global(name)) => name,
                _ => return,
            };
            careful |= ["Disconnect", "disconnect", "Destroy", "destroy", "Clean", "SetAttribute", "Remove", "clear"]
                .iter()
                .any(|word| name.contains(word));
        }
    });
    careful
}

impl<'t> Look<'t> {
    fn within(&mut self, again: Again, body: &'t Block) {
        self.around.push(again);
        self.block(body);
        self.around.pop();
    }

    /// What an event calls.
    fn handler(&mut self, func: &'t Function, call: &Call) {
        let Some(name) = name_of(&call.func).filter(|name| !comes_once(name)) else { return self.block(&func.body) };
        let why = Reason {
            at: call.func.span.start,
            there: None,
            says: format!("This runs again each time '{name}' happens"),
        };
        self.within(
            Again {
                span: func.span,
                why,
                is_for_players: matches!(name, "PlayerAdded" | "CharacterAdded"),
                is_careful: is_careful(&func.body, false),
            },
            &func.body,
        );
    }

    fn block(&mut self, block: &'t Block) {
        block.stats.iter().for_each(|stat| self.stat(stat));
    }

    fn stat(&mut self, stat: &'t Stat) {
        match &stat.kind {
            StatKind::Call(Expr { kind: ExprKind::Call(call), .. }) => {
                if let Some((event, _)) = connects(call) {
                    self.connection(event);
                }
            }
            StatKind::LocalFunction { var, func } => {
                if let Some(call) = self.handlers.get(var).copied() {
                    return self.handler(func, call);
                }
            }
            StatKind::While { cond, body } => {
                self.expr(cond);
                let why =
                    Reason { at: stat.span.start, there: None, says: "This loop comes here again and again".into() };
                return self.within(
                    Again { span: stat.span, why, is_for_players: false, is_careful: is_careful(body, true) },
                    body,
                );
            }
            _ => {}
        }
        stat.parts(&mut |part| self.part(part));
    }

    fn part(&mut self, part: Part<'t>) {
        match part {
            Part::Expr(expr) | Part::Maybe(expr) => self.expr(expr),
            Part::Block(block) => self.block(block),
            Part::Function(func) => self.block(&func.body),
            _ => {}
        }
    }

    fn expr(&mut self, expr: &'t Expr) {
        if let ExprKind::Call(call) = &expr.kind {
            if let Some((event, handler)) = connects(call) {
                self.expr(event);
                match &handler.kind {
                    ExprKind::Function(func) => self.handler(func, call),
                    _ => self.expr(handler),
                }
                return;
            }
        }
        expr.parts(&mut |part| self.part(part));
    }

    fn connection(&mut self, event: &Expr) {
        let Some(name) = name_of(event) else { return };
        // The innermost thing that runs again counts: what is in there can be careful.
        let Some(again) = self.around.last().cloned() else { return };
        if again.is_careful || again.is_for_players && is_frame_event(name) || !self.is_same(event, again.span, 0) {
            return;
        }
        self.found.push(Diagnostic {
            severity: Severity::Warning,
            rule: "PilingConnections",
            message: format!("One more connection to '{name}' is made each time, and the old ones stay"),
            span: event.span,
            because: vec![again.why],
        });
    }

    /// Whether this is an object that is there all the time, and the same one in each round.
    fn is_same(&self, expr: &Expr, inside: Span, depth: usize) -> bool {
        match &expr.ungrouped().kind {
            ExprKind::Global(name) => matches!(&**name, "game" | "workspace" | "script" | "plugin"),
            ExprKind::Local(id) => {
                let local = &self.ast.locals[*id];
                if local.assigned() || depth > 20 || inside.start <= local.span.start && local.span.start < inside.end {
                    // One that is made here can still be the same thing by another name.
                    return !local.assigned() && depth <= 20 && self.value_is_same(*id, inside, depth);
                }
                match local.kind {
                    LocalKind::Parameter => &*local.name != "self",
                    _ => self.values.get(id).is_some_and(|value| {
                        // Made once, before all of this.
                        self.is_made_once(value) || self.is_same(value, inside, depth + 1)
                    }),
                }
            }
            // A part of the game has its children for long, but "Value" or "Character" can be another one each time.
            ExprKind::Field(object, name, _) => {
                let is_property = |ty: &Type| {
                    let member = ty.members.get(&**name);
                    ty.is_class
                        && member.is_some_and(|it| matches!(it.kind, MemberKind::Property | MemberKind::ReadOnly))
                };
                let can_change = !matches!(&**name, "LocalPlayer" | "Parent") && api().types.values().any(is_property);
                !can_change && self.is_same(object, inside, depth + 1)
            }
            ExprKind::Call(call) => {
                let Some((name, _)) = &call.method else { return false };
                matches!(&**name, "GetService" | "WaitForChild" | "FindFirstChild" | "GetPropertyChangedSignal")
                    && call.args.iter().all(|arg| matches!(arg.kind, ExprKind::Str(_) | ExprKind::Number(_)))
                    && self.is_same(&call.func, inside, depth + 1)
            }
            _ => false,
        }
    }

    fn value_is_same(&self, id: LocalId, inside: Span, depth: usize) -> bool {
        self.values.get(&id).is_some_and(|value| self.is_same(value, inside, depth + 1))
    }

    fn is_made_once(&self, value: &Expr) -> bool {
        matches!(&value.kind, ExprKind::Call(call) if call.method.is_none()
            && matches!(&call.func.kind, ExprKind::Field(object, name, _)
                if &**name == "new" && matches!(&object.kind, ExprKind::Global(class) if &**class == "Instance")))
    }
}
