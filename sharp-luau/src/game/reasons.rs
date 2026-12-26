//! How far the calls, modules and values of a whole game can be followed, and why no further, and what kinds of loops it
//! has. For measuring only: no check asks for this. What a check wants to know about one call, it gets from [`World::follow`].

use std::fmt;
use std::sync::Arc;

use super::facts::{At, File, OWN};
use super::follow::{module_missing, Goal, World};
use super::parse::Parsed;
use super::whole::{Asker, CHECK};
use super::{bugs, learn, on_all_cores, picture, places, read, tree, Reading, Script};
use crate::ast::{Call, ExprKind};
use crate::budget::{self, Budget};
use crate::loops::Kind;
use crate::parser;
use crate::picture::{Picture, Root, Why};

/// How many of one kind were followed, and how many not, for each reason.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Tally {
    pub followed: usize,
    /// Luau or Roblox made it, so there is nothing to follow.
    pub built_in: usize,
    lost: [usize; Why::ALL.len()],
}

impl Tally {
    pub fn lost(&self, why: Why) -> usize {
        self.lost[why as usize]
    }
    pub fn all(&self) -> usize {
        self.followed + self.built_in + self.lost.iter().sum::<usize>()
    }

    fn add(&mut self, root: Root) {
        *match root {
            Root::Known | Root::Module => &mut self.followed,
            Root::BuiltIn => &mut self.built_in,
            Root::Unclear(why) => &mut self.lost[why as usize],
        } += 1;
    }
    fn join(&mut self, other: &Self) {
        self.followed += other.followed;
        self.built_in += other.built_in;
        self.lost.iter_mut().zip(other.lost).for_each(|(all, more)| *all += more);
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Reasons {
    pub calls: Tally,
    /// What "require" loads.
    pub modules: Tally,
    /// What the variables stand for.
    pub values: Tally,
    /// Scripts that Luau can't read. Their calls never happen.
    pub left_out: usize,
}

impl Reasons {
    pub fn join(&mut self, other: &Self) {
        self.calls.join(&other.calls);
        self.modules.join(&other.modules);
        self.values.join(&other.values);
        self.left_out += other.left_out;
    }
}

impl fmt::Display for Reasons {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(f, "{:26}{:>10}{:>10}{:>10}", "", "calls", "modules", "values")?;
        let all = [&self.calls, &self.modules, &self.values];
        let mut line = |what: &str, count: &dyn Fn(&Tally) -> usize| {
            let [calls, modules, values] = all.map(count);
            writeln!(f, "{what:26}{calls:>10}{modules:>10}{values:>10}")
        };
        line("all", &Tally::all)?;
        line("followed", &|tally| tally.followed)?;
        line("made by Luau or Roblox", &|tally| tally.built_in)?;
        for why in Why::ALL {
            line(why.words(), &|tally| tally.lost(why))?;
        }
        write!(f, "{} scripts left out, because Luau can't read them", self.left_out)
    }
}

/// Counts them for the scripts of a game. What the budget has no room for is counted as [`Why::Budget`].
pub fn reasons(scripts: &[Script], budget: &Arc<Budget>) -> Reasons {
    let (_, _, game) = learn(scripts, &[], false, Reading::ByMeaning);
    let places = places(scripts);
    let each = on_all_cores(scripts.iter().enumerate().collect(), |(number, script)| {
        let tree = tree(script.source);
        if !tree.errors.is_empty() {
            return Reasons { left_out: 1, ..Reasons::default() };
        }
        let mut calls = Vec::new();
        tree.ast.main.body.each_expr(&mut |expr| {
            if let ExprKind::Call(call) = &expr.kind {
                calls.push(&**call);
            }
        });
        let count = || {
            let picture = picture(&tree, Reading::ByMeaning);
            let (parsed, file) = read(script, &picture, places.aims(&picture.needs, number, script.path));
            if parsed.too_deep {
                return given_up(&tree, &calls);
            }
            let asker = Asker::new(&CHECK);
            let world = World { own: &file, game: Some(game.ask(&asker)) };
            count(&parsed, world, &calls, &picture)
        };
        budget::within(budget, count).unwrap_or_else(|_| given_up(&tree, &calls))
    });
    let mut all = Reasons::default();
    each.iter().for_each(|one| all.join(one));
    all
}

/// Each "while" and "repeat" of the scripts: the number of the script, the line and the kind.
pub fn loops(scripts: &[Script]) -> Vec<(usize, u32, Kind)> {
    let (_, _, game) = learn(scripts, &[], false, Reading::ByMeaning);
    let places = places(scripts);
    let each = on_all_cores(scripts.iter().enumerate().collect(), |(number, script)| {
        let picture = picture(&tree(script.source), Reading::ByMeaning);
        let (parsed, file) = read(script, &picture, places.aims(&picture.needs, number, script.path));
        if parsed.too_deep {
            return Vec::new();
        }
        let asker = Asker::new(&CHECK);
        let found = bugs::loops(&parsed, File { script: number, ..file }, Some(game.ask(&asker)));
        found.into_iter().map(|(line, kind)| (number, line, kind)).collect()
    });
    each.into_iter().flatten().collect()
}

fn is_require(call: &Call) -> bool {
    call.method.is_none() && matches!(&call.func.kind, ExprKind::Global(name) if &**name == "require")
}

fn given_up(tree: &parser::Parsed, calls: &[&Call]) -> Reasons {
    let mut found = Reasons::default();
    let over = Root::Unclear(Why::Budget);
    for call in calls {
        found.calls.add(over);
        if is_require(call) {
            found.modules.add(over);
        }
    }
    tree.ast.locals.iter().for_each(|_| found.values.add(over));
    found
}

fn count(p: &Parsed, world: World, calls: &[&Call], picture: &Picture) -> Reasons {
    let mut found = Reasons::default();
    picture.roots.iter().for_each(|root| found.values.add(*root));
    for call in calls {
        budget::tick();
        let at = call.name_at();
        let place = picture.calls.binary_search_by_key(&at, |call| call.at);
        let root = place.map_or(Root::default(), |place| picture.calls[place].root);
        let index = p.index_of(at);
        found.calls.add(match index {
            Some(index) if call.has_name() => goal(world, p, index),
            _ => match root {
                // "require(script.Start)()", where only the module knows what it gives.
                Root::Module => Root::Unclear(Why::Running),
                root => root,
            },
        });
        if let (Some(index), true) = (index, is_require(call)) {
            found.modules.add(module(world, p, index));
        }
    }
    found
}

fn goal(world: World, p: &Parsed, index: At) -> Root {
    match world.follow(&p.call_at(index), OWN) {
        Ok(Goal::Here) => Root::Known,
        Ok(Goal::BuiltIn) => Root::BuiltIn,
        Err(why) => Root::Unclear(why),
    }
}

/// What the "require" at `index` loads.
fn module(world: World, p: &Parsed, index: At) -> Root {
    let (target, last) = p.required_at(index);
    let missing = target.map(|target| world.game.and_then(|game| module_missing(game, target)));
    match missing {
        Some(None) => Root::Module,
        Some(Some(Why::Several)) => Root::Unclear(Why::Several),
        // No script has the name, or it isn't the name of one: "require(module)".
        _ => match p.root_at(index + 2) {
            unclear @ Root::Unclear(why) if why != Why::Global => unclear,
            _ if target.is_none() && p.code(last) == "]" => Root::Unclear(Why::Running),
            _ => Root::Unclear(Why::NoModule),
        },
    }
}
