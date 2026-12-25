//! What a script means, in a form that is small and can go to another thread: the syntax tree can't.
//!
//! It is made from the one tree that we have ([`crate::ast`]), once for each script. So far it says which variable each
//! name in the text stands for. The checks of a game walk through words ([`crate::game`]), and this is what tells them
//! two variables with the same name apart.

use crate::ast::{Ast, LocalId};

/// A place in the text where a local variable is declared, read or written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mention {
    /// Where the name starts, in bytes.
    pub at: u32,
    pub variable: u32,
}

#[derive(Default)]
pub struct Picture {
    /// From top to bottom.
    pub mentions: Vec<Mention>,
}

impl Picture {
    pub fn new(ast: &Ast) -> Self {
        let mut mentions = Vec::with_capacity(ast.locals.iter().map(|local| 1 + local.reads.len()).sum());
        for (id, local) in ast.locals.iter().enumerate() {
            let mut add = |at: u32| mentions.push(Mention { at, variable: number(id) });
            // Nobody wrote the "self" of "function a:b()".
            if (local.span.end - local.span.start) as usize == local.name.len() {
                add(local.span.start);
            }
            local.reads.iter().chain(&local.writes).for_each(|place| add(place.span.start));
        }
        mentions.sort_unstable();
        mentions.dedup(); // "x += 1" reads and writes.
        Self { mentions }
    }
}

/// No script has 4,000,000,000 variables, because it can't have that many letters.
fn number(id: LocalId) -> u32 {
    id as u32
}
