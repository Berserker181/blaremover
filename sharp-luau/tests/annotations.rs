//! Types that somebody wrote: the tree keeps them as they are, and knows where in the text they stand.

use sharp_luau::ast::{Ast, StatKind};
use sharp_luau::parser::parse;

fn tree(source: &str) -> Ast {
    let parsed = parse(source.as_bytes());
    assert!(parsed.errors.is_empty(), "{source}: {:?}", parsed.errors);
    parsed.ast
}

/// Each variable with its type.
fn variables(source: &str) -> Vec<String> {
    let show = |note: &Option<_>| note.as_ref().map_or("-".to_owned(), ToString::to_string);
    tree(source).locals.iter().map(|local| format!("{}: {}", local.name, show(&local.note))).collect()
}

#[test]
fn every_kind_of_type_is_kept() {
    for note in [
        "number",
        "nil",
        "true",
        "\"Buy\"",
        "Part?",
        "Shop.Item",
        "Map<string, {number}>",
        "string | number",
        "\"Buy\" | \"Sell\" | nil",
        "Model & {Owner: Player}",
        "{}",
        "{string}",
        "{[Player]: number}",
        "{Name: string, read Price: number, write Count: number, [string]: any}",
        "() -> ()",
        "(Player, number) -> string",
        "(Player, ...number) -> (boolean, string?)",
        "<T>(T) -> T",
        "<T, U...>(T, U...) -> U...",
        "((number) -> string)?",
        "(string | number)?",
        "Signal<(Player, number)>",
        "Signal<...any>",
    ] {
        // The word "x" is a global here.
        assert_eq!(variables(&format!("local a: {note}")), [format!("a: {note}")]);
    }
    // Other ways to write the same.
    for (note, same) in [
        ("| string | number", "string | number"),
        ("(number)", "number"),
        ("(string)?", "string?"),
        ("'Buy'", "\"Buy\""),
        ("{ Name: string; }", "{Name: string}"),
        ("Part??", "Part?"),
        // An expression has no text of its own any more.
        ("typeof(x)", "typeof(...)"),
        // The names only explain.
        ("(player: Player, by: number) -> ()", "(Player, number) -> ()"),
        ("(Model & Part) | nil", "(Model & Part) | nil"),
    ] {
        assert_eq!(variables(&format!("local a: {note}")), [format!("a: {same}")], "{note}");
    }
}

#[test]
fn every_place_with_a_type_keeps_it() {
    let source = "local count: number, name = 1, 2
const limit: number = 5
for index: number, item: Item in items do end
for step: number = 1, 2 do end
local function give(player: Player, amount): boolean end
if local found: Part? = find() then end";
    assert_eq!(
        variables(source),
        [
            "count: number",
            "name: -",
            "limit: number",
            "index: number",
            "item: Item",
            "step: number",
            "give: -",
            "player: Player",
            "amount: -",
            "found: Part?"
        ]
    );
}

#[test]
fn a_function_keeps_what_it_gives_back() {
    let ast = tree("local function a<T, U...>(x: T, ...: number): (T, string?) end\nfunction b() end");
    let StatKind::LocalFunction { func, .. } = &ast.main.body.stats[0].kind else { panic!() };
    assert_eq!(func.returns.as_ref().unwrap().to_string(), "(T, string?)");
    assert_eq!(func.rest.as_ref().unwrap().to_string(), "number");
    assert_eq!(func.generics.iter().map(ToString::to_string).collect::<Vec<_>>(), ["T", "U..."]);
    let StatKind::Function { func, .. } = &ast.main.body.stats[1].kind else { panic!() };
    assert!(func.returns.is_none() && func.rest.is_none() && func.generics.is_empty());
}

#[test]
fn a_type_with_a_name_is_kept() {
    let ast = tree(
        "type Item = {Price: number}
export type Map<K, V = string> = {[K]: V}
type function make() return types.number end",
    );
    let show = |stat: &sharp_luau::ast::Stat| {
        let StatKind::Type(alias) = &stat.kind else { panic!() };
        let value = alias.value.as_ref().map_or("-".to_owned(), ToString::to_string);
        let generics: Vec<_> = alias.generics.iter().map(ToString::to_string).collect();
        format!("{}{}<{}> = {value}", if alias.is_exported { "export " } else { "" }, alias.name, generics.join(","))
    };
    let shown: Vec<_> = ast.main.body.stats.iter().map(show).collect();
    assert_eq!(shown, ["Item<> = {Price: number}", "export Map<K,V> = {[K]: V}", "make<> = -"]);
}

#[test]
fn a_cast_belongs_to_the_value_in_front_of_it() {
    let source = "local a = x.y :: Part
local b = (x :: any) :: Model
local c = f() :: number";
    let ast = tree(source);
    let mut shown = Vec::new();
    ast.main.body.each_expr(&mut |expr| {
        if let Some(note) = ast.casts.get(&expr.span) {
            shown.push(format!("{} -> {note}", &source[expr.span.start as usize..expr.span.end as usize]));
        }
    });
    assert_eq!(shown, ["x.y -> Part", "(x :: any) -> Model", "x -> any", "f() :: number -> number"]);
}

/// Whoever reads the script as text has to know what isn't code.
#[test]
fn the_places_of_all_types_are_known() {
    let source = "type Item = {Price: number}
local a: number, b = f<<Item>>(x :: any)
function c<T>(d: T, ...: string): (number) end";
    let ast = tree(source);
    let shown: Vec<_> = ast.types.iter().map(|span| &source[span.start as usize..span.end as usize]).collect();
    assert_eq!(
        shown,
        ["type Item = {Price: number}", ": number", "<<Item>>", ":: any", "<T>", ": T", ": string", ": (number)"]
    );
}
