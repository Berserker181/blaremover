//! What is worked out about texts that have to be one of the names that a game knows.

use sharp_luau::parser::parse;
use sharp_luau::proofs::{Atom, Proof, Proofs};

fn proofs(source: &str) -> Proofs {
    let parsed = parse(source.as_bytes());
    assert!(parsed.errors.is_empty(), "{source}");
    Proofs::new(&parsed.ast, &parsed.flow().paths)
}

/// "certain", "nothing", or the conditions, such as "isMap 1 and has 2".
fn words(source: &str, proof: Option<&Proof>) -> String {
    let parsed = parse(source.as_bytes());
    let Some(proof) = proof else { return "nothing".into() };
    if proof.is_empty() {
        return "certain".into();
    }
    let name = |at: u32| -> &str {
        let rest = &source[at as usize..];
        &rest[..rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len())]
    };
    let word = |atom: &Atom| match atom {
        Atom::In(variable) => format!("in {}", parsed.ast.locals[*variable as usize].name),
        Atom::Asked { call, argument } => format!("{} {argument}", name(*call)),
    };
    let sorted = |mut words: Vec<String>, between: &str| {
        words.sort();
        words.join(between)
    };
    sorted(proof.iter().map(|atoms| sorted(atoms.iter().map(word).collect(), " or ")).collect(), " and ")
}

/// What is known about the last "x" or "x.map" in the code, inside "function(x, y)".
fn at_the_end(code: &str) -> String {
    let source = format!("local LIST, ITEMS, got = ... return function(x, y) {code} end");
    let at = source.rfind("(x").expect("a use of x") + 1;
    let field = source[at + 1..].strip_prefix(".").map(|rest| &rest[..rest.find(')').unwrap()]);
    words(&source, proofs(&source).at(at as u32, field))
}

#[test]
fn a_text_has_to_be_a_known_name() {
    let mut wrong = Vec::new();
    for (code, wanted) in [
        ("show(x)", "nothing"),
        ("if table.find(LIST, x) then show(x) end", "certain"),
        ("if table.find(LIST, x) then print() end show(x)", "nothing"),
        ("if table.find(LIST, x) == nil then return end show(x)", "certain"),
        ("if ITEMS[x] then show(x) end", "certain"),
        ("if ITEMS[x] == nil then show(x) end", "nothing"),
        ("if not ITEMS[x] then return end show(x)", "certain"),
        ("if not ITEMS[x].price then return end show(x)", "certain"),
        ("local item = ITEMS[x] y.name = item.name show(x)", "certain"),
        ("local item = ITEMS[x] show(x) print(item.name)", "nothing"),
        ("local item = ITEMS[x] if y then print(item.name) end show(x)", "nothing"),
        ("local item = ITEMS[x] item:use() show(x)", "certain"),
        ("print(ITEMS[x].name) show(x)", "certain"),
        ("if got.badges[x] ~= true then return end show(x)", "certain"),
        ("if x == 'a' or x == 'b' then show(x) end", "certain"),
        ("if x == 'a' or #x < 5 then show(x) end", "nothing"),
        ("if x ~= 'a' then show(x) end", "nothing"),
        ("if x == y then show(x) end", "nothing"),
        ("if x == y.name then show(x) end", "in y"),
        ("if table.find(y, x) then show(x) end", "in y"),
        ("if table.find(string.split(x, ' '), x) then show(x) end", "nothing"),
        ("for _, one in LIST do if one == x then show(x) end end", "certain"),
        ("for _, one in y do if one == x then show(x) end end", "in y"),
        ("if x == nil or ITEMS[x] then show(x) end", "certain"),
        ("local item = ITEMS[x] if item then show(x) end", "certain"),
        ("local item = ITEMS[x] x = y if item then show(x) end", "nothing"),
        ("if not ITEMS[x] then return end x = y show(x)", "nothing"),
        ("if not ITEMS[x] then x = 'Sword' end show(x)", "certain"),
        ("if not ITEMS[x] then x = y end show(x)", "nothing"),
        ("while true do if ITEMS[x] then break end x = y end show(x)", "certain"),
        ("if ITEMS[x] then task.delay(1, function() show(x) end) end", "certain"),
        ("if ITEMS[x] then task.delay(1, function() show(x) end) x = y end", "nothing"),
        ("show(if ITEMS[x] then 1 else (x))", "nothing"),
        ("return ITEMS[x] and show(x)", "certain"),
        ("assert(ITEMS[x]) show(x)", "certain"),
    ] {
        if at_the_end(code) != wanted {
            wrong.push(format!("{code}: {} and not {wanted}", at_the_end(code)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_function_said_yes() {
    let mut wrong = Vec::new();
    for (code, wanted) in [
        ("if isMap(x) then show(x) end", "isMap 1"),
        ("if not got.has(y, x) then return end show(x)", "has 2"),
        ("if got:has(y, x) == true then show(x) end", "has 2"),
        ("if got.get(x) ~= nil then show(x) end", "get 1"),
        ("if got.get(x) == nil then show(x) end", "nothing"),
        ("if not isMap(x) then show(x) end", "nothing"),
        ("if isMap(x) and has(x) then show(x) end", "has 1 or isMap 1"),
        ("if isMap(x) or has(x) then show(x) end", "has 1 and isMap 1"),
        ("if isMap(x) or ITEMS[x] then show(x) end", "isMap 1"),
        ("if isMap(x) and ITEMS[x] then show(x) end", "certain"),
        ("local ok, why = canUse(y, x) if not ok then return end show(x)", "canUse 2"),
        ("local ok, why = canUse(y, x) if not why then return end show(x)", "nothing"),
        ("local item = if y then get(x) else nil if not item or item.price > 5 then return end show(x)", "get 1"),
        ("local item = if y then get(x) else y if not item then return end show(x)", "nothing"),
        ("if not isMap(x.map) then return end show(x.map)", "isMap 1"),
        ("if not isMap(x.map) then return end show(x.note)", "nothing"),
        ("if not isMap(x.map) then return end x.map = y show(x.map)", "nothing"),
    ] {
        if at_the_end(code) != wanted {
            wrong.push(format!("{code}: {} and not {wanted}", at_the_end(code)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_flag_says_what_was_so_when_it_was_set() {
    let mut wrong = Vec::new();
    for (code, wanted) in [
        (
            "local ok = false for _, one in LIST do if one == x then ok = true break end end if ok then show(x) end",
            "certain",
        ),
        ("local ok = false for _, one in LIST do if one == x then ok = true end end show(x)", "nothing"),
        ("local ok = false if isMap(x) then ok = true end if y then ok = true end if ok then show(x) end", "nothing"),
        (
            "local ok if isMap(x) then ok = true elseif has(x) then ok = 1 end if not ok then return end show(x)",
            "has 1 and isMap 1",
        ),
        ("local ok = false if isMap(x) then ok = true end x = y if ok then show(x) end", "nothing"),
        (
            "local ok = false got.f = function() ok = true end if isMap(x) then ok = true end if ok then show(x) end",
            "nothing",
        ),
    ] {
        if at_the_end(code) != wanted {
            wrong.push(format!("{code}: {} and not {wanted}", at_the_end(code)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What a yes from "function f(x, y)" says about x.
fn yes(code: &str) -> String {
    let source = format!("local LIST, ITEMS = ... local function f(x, y) {code} end return f");
    let all = proofs(&source);
    let parsed = parse(source.as_bytes());
    let is_x = |variable: u32| &*parsed.ast.locals[variable as usize].name == "x";
    let found = all.yes.iter().find(|yes| is_x(yes.variable));
    words(&source, found.map(|yes| &yes.proof))
}

#[test]
fn a_yes_says_something_about_a_parameter() {
    let mut wrong = Vec::new();
    for (code, wanted) in [
        ("return table.find(LIST, x) ~= nil", "certain"),
        ("return typeof(x) == 'string' and table.find(LIST, x) ~= nil", "certain"),
        ("return typeof(x) == 'string' and #x < 20", "nothing"),
        ("return ITEMS[x] == nil", "nothing"),
        ("return not ITEMS[x]", "nothing"),
        ("return ITEMS[x]", "certain"),
        ("for _, one in LIST do if one == x then return true end end return false", "certain"),
        ("for _, one in LIST do if one == x then return true end end return y", "nothing"),
        ("if not y then return false end return y.items[x] == true", "in y"),
        ("if not owns(y, x) then return false, 'no' end return true", "owns 2"),
        ("return owns(y, x)", "owns 2"),
        ("if x == 'a' or x == 'b' then return x end return nil", "certain"),
        ("return table.find(LIST, x) ~= nil or #x < 20", "nothing"),
        ("if ITEMS[x] then return true end", "certain"),
        ("x = tostring(x) return ITEMS[x]", "nothing"),
        ("return pcall(function() return ITEMS[x] end)", "nothing"),
        ("local ok = ITEMS[x] ~= nil return ok", "certain"),
        ("while true do if ITEMS[x] then return x end end", "certain"),
    ] {
        if yes(code) != wanted {
            wrong.push(format!("{code}: {} and not {wanted}", yes(code)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
