//! The shared picture of one script: what the syntax tree says about variables, and about what each piece of code does.
//! Everything that wants to know what a statement reads, writes or calls asks `Stat::parts` and `Expr::parts`.

#[path = "support/scripts.rs"]
mod scripts;
#[path = "support/tree.rs"]
mod support;

use sharp_luau::ast::{Ast, Block, LocalKind, Part, Place, Use};
use sharp_luau::parser::parse;

fn tree(source: &str) -> Ast {
    let parsed = parse(source.as_bytes());
    assert!(parsed.errors.is_empty(), "{source}: {:?}", parsed.errors);
    parsed.ast
}

/// Each variable with its function, and where it is written and read: "line@function", with "!" for a type.
fn variables(source: &str) -> Vec<String> {
    let line = |at: u32| source[..at as usize].matches('\n').count() + 1;
    let show = |uses: &[Use]| {
        let one = |place: &Use| {
            format!("{}@{}{}", line(place.span.start), place.function, if place.in_type { "!" } else { "" })
        };
        uses.iter().map(one).collect::<Vec<_>>().join(" ")
    };
    let ast = tree(source);
    let locals = ast.locals.iter();
    locals.map(|l| format!("{}@{} writes[{}] reads[{}]", l.name, l.home, show(&l.writes), show(&l.reads))).collect()
}

#[test]
fn a_variable_knows_every_place_that_uses_it() {
    let source = "local count, other = 0
local function add(by)
	count += by
	count = other
	return function() return count end
end
do local count = add(1) print(count) end
local pets = {}
pets.count = count
function pets.go() end
function add() end
local gone: typeof(other) = nil
";
    let wanted = [
        "count@0 writes[3@1 4@1] reads[3@1 5@2 9@0]",
        "other@0 writes[] reads[4@1 12@0!]",
        "add@0 writes[11@0] reads[7@0]",
        "by@1 writes[] reads[3@1]",
        "count@0 writes[] reads[7@0]",
        "pets@0 writes[] reads[9@0 10@0]",
        "gone@0 writes[] reads[]",
    ];
    assert_eq!(variables(source), wanted);
    let ast = tree(source);
    assert_eq!(ast.parents, [0, 0, 1, 0, 0]);
    let inner: Vec<usize> = ast.locals.iter().map(|local| local.inner_uses().count()).collect();
    assert_eq!(inner, [4, 1, 0, 0, 0, 0, 0]);
    let captured: Vec<bool> = ast.locals.iter().map(|local| local.captured).collect();
    assert_eq!(captured, inner.iter().map(|count| *count > 0).collect::<Vec<_>>());
    assert_eq!(ast.locals[2].kind, LocalKind::Function);
}

/// Everything that a piece of code does, in the order in which it happens. "?" stands for what may not happen, and
/// brackets for a block or a function.
fn deeds(ast: &Ast, block: &Block) -> String {
    fn place(ast: &Ast, place: Place) -> String {
        match place {
            Place::Local(id) => ast.locals[id].name.to_string(),
            Place::Global(name) => format!("_G.{name}"),
            Place::Field(_, name) => format!(".{name}"),
            Place::Index(..) => "[]".into(),
        }
    }
    fn tell(ast: &Ast, part: Part, out: &mut Vec<String>) {
        match part {
            Part::Expr(expr) => expr.parts(&mut |inner| tell(ast, inner, out)),
            Part::Target(expr) => expr.target_parts(&mut |inner| tell(ast, inner, out)),
            Part::Maybe(expr) => {
                out.push("?(".into());
                expr.parts(&mut |inner| tell(ast, inner, out));
                out.push(")".into());
            }
            Part::Block(block) => out.push(format!("{{{}}}", deeds(ast, block))),
            Part::Function(func) => out.push(format!("f{}{{{}}}", func.id, deeds(ast, &func.body))),
            Part::Reads(what) => out.push(format!("read {}", place(ast, what))),
            Part::Writes(what) => out.push(format!("write {}", place(ast, what))),
            Part::Declares(id) => out.push(format!("new {}", ast.locals[id].name)),
            Part::Calls(call) => {
                let method = call.method.as_ref().map_or(String::new(), |(name, _)| format!(" :{name}"));
                out.push(format!("call{method}/{}", call.args.len()));
            }
        }
    }
    let mut out = Vec::new();
    for stat in &block.stats {
        stat.parts(&mut |inner| tell(ast, inner, &mut out));
    }
    out.join(" ")
}

#[test]
fn every_kind_of_code_says_what_it_does_in_order() {
    for (source, wanted) in [
        ("local a, b = x, y", "read _G.x read _G.y new a new b"),
        ("local a = 1 local a = a", "new a read a new a"),
        ("local function f(p) f(p) end", "new f f1{read f read p call/1}"),
        ("function a.b.c() end", "read _G.a read .b f1{} write .c"),
        ("function a() end", "f1{} write _G.a"),
        ("a.b[c], d = e, f", "read _G.a read .b read _G.c read _G.e read _G.f write [] write _G.d"),
        ("a.b += c", "read _G.a read .b read _G.c write .b"),
        ("local a a ..= 1", "new a read a write a"),
        ("a.b:c(d)", "read _G.a read .b read _G.d call :c/1"),
        ("do a() end", "{read _G.a call/0}"),
        ("while a do b() end", "read _G.a {read _G.b call/0}"),
        ("repeat local a = b until a", "{read _G.b new a} read a"),
        (
            "if a then b() elseif c then d() else e() end",
            "read _G.a {read _G.b call/0} read _G.c {read _G.d call/0} {read _G.e call/0}",
        ),
        ("if local a = b then a() end", "read _G.b new a {read a call/0}"),
        ("for i = a, b, c do i() end", "read _G.a read _G.b read _G.c new i {read i call/0}"),
        ("for k, v in pairs(a) do v() end", "read _G.pairs read _G.a call/1 new k new v {read v call/0}"),
        ("while a do break end", "read _G.a {}"),
        ("while a do continue end", "read _G.a {}"),
        ("type T = typeof(a)", ""),
        ("return a and b, c or d", "read _G.a ?( read _G.b ) read _G.c ?( read _G.d )"),
        ("return if a then b else c", "read _G.a ?( read _G.b ) ?( read _G.c )"),
        ("return a + -b, not c, #d, (e)", "read _G.a read _G.b read _G.c read _G.d read _G.e"),
        ("return { a, b = c, [d] = e }", "read _G.a read _G.c read _G.d read _G.e"),
        ("return `{a} and {b}`, a[b], ...", "read _G.a read _G.b read _G.a read _G.b read []"),
        ("return nil, true, 1, 'a', function(a) return a end", "f1{read a}"),
    ] {
        let ast = tree(source);
        assert_eq!(deeds(&ast, &ast.main.body), wanted, "{source}");
    }
}

/// The tree of every script that the tests have, also of those that are broken on purpose.
#[test]
fn every_tree_holds_together() {
    let mut count = 0;
    for folder in ["tests", "../tests", "../src"] {
        scripts::each_script(folder.as_ref(), &mut |path, source| {
            count += 1;
            if let Err(wrong) = support::holds_together(source) {
                panic!("{}: {wrong}", path.display());
            }
        });
    }
    assert!(count > 80, "only {count} scripts");
}

/// The check above has to notice when something is wrong.
#[test]
fn a_wrong_tree_is_noticed() {
    let source = "local a = 1 local function f(b) a = b end f(a)";
    type Breaks = fn(&mut Ast);
    let broken: [(&str, Breaks); 7] = [
        ("a read less", |ast| ast.locals[0].reads.clear()),
        ("a write less", |ast| ast.locals[0].writes.clear()),
        ("another function", |ast| ast.locals[0].writes[0].function = 0),
        ("outside the text", |ast| ast.locals[2].reads[0].span.end = 1000),
        ("not captured", |ast| ast.locals[0].captured = false),
        ("a function around itself", |ast| ast.parents[1] = 1),
        ("a use before its declaration", |ast| ast.locals.swap(0, 2)),
    ];
    for (what, breaks) in broken {
        let mut parsed = parse(source.as_bytes());
        assert_eq!(support::tree_holds(source.as_bytes(), &parsed.ast, true), Ok(()));
        breaks(&mut parsed.ast);
        assert!(support::tree_holds(source.as_bytes(), &parsed.ast, true).is_err(), "{what} wasn't noticed");
    }
}
