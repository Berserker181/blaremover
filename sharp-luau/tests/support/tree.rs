//! Checks that a syntax tree holds together: every place is inside the text, every use has a declaration that it can
//! see, and the lists of uses say the same as the tree.

use std::path::Path;

use sharp_luau::ast::{Ast, Block, Function, FunctionId, LocalId, Part, Place, StatKind, Use, MAIN};
use sharp_luau::parser::parse;

/// Gives every script in a folder and in the folders inside, except those that nobody may look at.
#[allow(dead_code)] // Not every test that checks trees also looks for scripts.
pub fn each_script(folder: &Path, visit: &mut dyn FnMut(&Path, &[u8])) {
    for entry in std::fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "holdout") {
                each_script(&path, visit);
            }
        } else if path.extension().is_some_and(|extension| extension == "luau") {
            visit(&path, &std::fs::read(&path).expect("a script"));
        }
    }
}

pub fn holds_together(source: &[u8]) -> Result<(), String> {
    let parsed = parse(source);
    tree_holds(source, &parsed.ast, parsed.errors.is_empty())
}

/// What a walk through the tree finds, to compare it with the lists.
struct Walk<'t> {
    ast: &'t Ast,
    scope: Vec<LocalId>,
    function: FunctionId,
    /// For each local, how often it is declared, and the functions that write and read it.
    declared: Vec<u32>,
    writes: Vec<Vec<FunctionId>>,
    reads: Vec<Vec<FunctionId>>,
    functions: Vec<u32>,
    /// Locals that are used where they can't be seen.
    unseen: Vec<LocalId>,
    wrong: Option<String>,
}

impl Walk<'_> {
    fn block(&mut self, block: &Block) {
        let depth = self.scope.len();
        self.open_block(block);
        self.scope.truncate(depth);
    }

    fn open_block(&mut self, block: &Block) {
        for stat in &block.stats {
            let is_repeat = matches!(stat.kind, StatKind::Repeat { .. });
            let outside = self.scope.len();
            stat.parts(&mut |part| match part {
                // Its condition can use what it declares.
                Part::Block(block) if is_repeat => self.open_block(block),
                part => self.part(part),
            });
            if !matches!(stat.kind, StatKind::Local { .. } | StatKind::LocalFunction { .. }) {
                self.scope.truncate(outside);
            }
        }
    }

    fn function(&mut self, func: &Function) {
        self.functions[func.id] += 1;
        if self.ast.parents[func.id] != self.function {
            self.wrong = Some(format!("function {} is in {}", func.id, self.function));
        }
        let (outer, depth) = (std::mem::replace(&mut self.function, func.id), self.scope.len());
        func.params.iter().for_each(|param| self.declare(*param));
        self.block(&func.body);
        self.scope.truncate(depth);
        self.function = outer;
    }

    fn declare(&mut self, id: LocalId) {
        self.declared[id] += 1;
        if self.ast.locals[id].home != self.function {
            self.wrong = Some(format!("local {id} is declared in {}", self.function));
        }
        self.scope.push(id);
    }

    fn uses(&mut self, place: Place, writes: bool) {
        let Place::Local(id) = place else { return };
        if !self.scope.contains(&id) {
            self.unseen.push(id);
        }
        let list = if writes { &mut self.writes } else { &mut self.reads };
        list[id].push(self.function);
    }

    fn part(&mut self, part: Part) {
        match part {
            Part::Expr(expr) | Part::Maybe(expr) => expr.parts(&mut |inner| self.part(inner)),
            Part::Target(expr) => expr.target_parts(&mut |inner| self.part(inner)),
            Part::Block(block) => self.block(block),
            Part::Function(func) => self.function(func),
            Part::Declares(id) => self.declare(id),
            Part::Reads(place) => self.uses(place, false),
            Part::Writes(place) => self.uses(place, true),
            Part::Calls(_) => {}
        }
    }
}

/// `is_whole` is for a script without mistakes: of others the tree has only pieces, so nothing can be said about what
/// is missing in it.
pub fn tree_holds(source: &[u8], ast: &Ast, is_whole: bool) -> Result<(), String> {
    let ensure = |holds: bool, what: &dyn Fn() -> String| if holds { Ok(()) } else { Err(what()) };
    for (id, parent) in ast.parents.iter().enumerate() {
        ensure(*parent < id || id == MAIN, &|| format!("function {id} is inside {parent}"))?;
    }
    let is_inside = |mut function: FunctionId, outer: FunctionId| {
        while function > outer {
            function = ast.parents[function];
        }
        function == outer
    };
    for (id, local) in ast.locals.iter().enumerate() {
        let about = |what: &str| format!("{} ({id}): {what}", local.name);
        ensure(source.get(local.span.start as usize..local.span.end as usize).is_some(), &|| {
            about("outside the text")
        })?;
        for (what, uses) in [("written", &local.writes), ("read", &local.reads)] {
            for place in uses {
                let text = source.get(place.span.start as usize..place.span.end as usize);
                ensure(text == Some(local.name.as_bytes()), &|| about(&format!("{what} at another word")))?;
                ensure(place.span.start > local.span.start, &|| about(&format!("{what} before it is declared")))?;
                ensure(is_inside(place.function, local.home), &|| about(&format!("{what} outside its function")))?;
            }
            let is_sorted = uses.windows(2).all(|pair| pair[0].span.start < pair[1].span.start);
            ensure(is_sorted, &|| about(&format!("{what} in no order")))?;
        }
        ensure(local.captured == local.inner_uses().next().is_some(), &|| about("captured or not"))?;
    }
    let mut walk = Walk {
        ast,
        scope: Vec::new(),
        function: MAIN,
        declared: vec![0; ast.locals.len()],
        writes: vec![Vec::new(); ast.locals.len()],
        reads: vec![Vec::new(); ast.locals.len()],
        functions: vec![0; ast.parents.len()],
        unseen: Vec::new(),
        wrong: None,
    };
    walk.function(&ast.main);
    if let Some(wrong) = walk.wrong {
        return Err(wrong);
    }
    // A statement with a mistake is left out of the tree, together with what it declares.
    let unseen = walk.unseen.iter().find(|id| is_whole || walk.declared[**id] > 0);
    ensure(unseen.is_none(), &|| format!("local {unseen:?} is used where it can't be seen"))?;
    ensure(walk.functions.iter().all(|times| *times <= 1), &|| "a function is there twice".into())?;
    for (id, local) in ast.locals.iter().enumerate() {
        let about = |what: &str| format!("{} ({id}): {what}", local.name);
        ensure(walk.declared[id] <= 1, &|| about("declared twice"))?;
        // A function that only the type checker runs isn't in the tree, and neither is what it declares.
        if !is_whole || walk.functions[local.home] == 0 {
            continue;
        }
        ensure(walk.declared[id] == 1, &|| about("declared nowhere"))?;
        let code = |uses: &[Use]| {
            let mut all: Vec<_> = uses.iter().filter(|place| !place.in_type).map(|place| place.function).collect();
            all.sort_unstable();
            all
        };
        // The tree goes in the order of what happens, and the lists from top to bottom.
        walk.writes[id].sort_unstable();
        walk.reads[id].sort_unstable();
        ensure(walk.writes[id] == code(&local.writes), &|| about("the tree writes it elsewhere"))?;
        ensure(walk.reads[id] == code(&local.reads), &|| about("the tree reads it elsewhere"))?;
    }
    Ok(())
}
