//! What the interpreter adds: one planted mistake for each thing that it can do, and the same code without the mistake.
//! `cargo test --test gains -- --nocapture` prints the table.

use std::sync::Arc;

use sharp_luau::budget::{within, Budget};
use sharp_luau::game::{check, Script};
use sharp_luau::room::Mode::{self, *};

/// What is tried, the module, the script with `HERE` in it, a mistake for this place, the same without a mistake, and
/// the smallest setting that finds it.
type Case = (&'static str, &'static str, &'static str, &'static str, &'static str, Option<Mode>);

const CONFIG: &str = "local Config = { Price = 20 * 5, Names = { 'Axe', 'Bow' }, Shop = { Folder = 'Items' } }
function Config.cost(count: number)
	local sum = 0
	for index = 1, count do
		sum += Config.Price * index
	end
	return sum
end
function Config.find(name: string)
	if name == 'axe' then
		return { Price = 5 }
	end
	return nil
end
return Config";
const REQUIRE: &str = "local Config = require(game.ReplicatedStorage.Config)\n";

const CASES: &[Case] = &[
    ("Arithmetic on literals", "", "local size = 4 * 2\nHERE", "print(size.X.Y)", "print(size + 1)", Some(Off)),
    (
        "Functions of Luau's library",
        "",
        "local name = string.upper('axe')\nHERE",
        "local prices = { AXES = 5 } print(prices[name] + 1)",
        "local prices = { AXE = 5 } print(prices[name] + 1)",
        Some(Fast),
    ),
    (
        "Texts made with string.format",
        "",
        "local key = string.format('Level%02d', 3)\nlocal rows = { Level03 = { Coins = 5 } }\nHERE",
        "print(rows[key .. 'x'].Coins)",
        "print(rows[key].Coins)",
        Some(Fast),
    ),
    (
        "Results that are always nil, joined to a text",
        "",
        "local function tier(level: number)\n\tif level >= 10 then\n\t\treturn 'Gold'\n\tend\n\treturn nil\nend\nHERE",
        "print('Tier ' .. tier(4))",
        "print('Tier ' .. tier(12))",
        Some(Fast),
    ),
    (
        "Loops in functions",
        "",
        "local function key(count: number)\n\tlocal all = ''\n\tfor index = 1, count do\n\t\tall ..= index\n\tend\n\treturn all\nend\nlocal rows = { ['123'] = { Coins = 5 } }\nHERE",
        "print(rows[key(4)].Coins)",
        "print(rows[key(3)].Coins)",
        Some(Balanced),
    ),
    (
        "Functions that call themselves",
        "",
        "local function fib(n: number): number\n\tif n < 2 then\n\t\treturn n\n\tend\n\treturn fib(n - 1) + fib(n - 2)\nend\nlocal rows = { [55] = { Coins = 5 } }\nHERE",
        "print(rows[fib(9)].Coins)",
        "print(rows[fib(10)].Coins)",
        Some(Balanced),
    ),
    ("Constants of other scripts", CONFIG, "HERE", "print(Config.Price.Amount.X)", "print(Config.Price + 1)", Some(Balanced)),
    ("Misspelled fields of other scripts", CONFIG, "HERE", "print(Config.Pric + 1)", "print(Config.Price + 1)", Some(Balanced)),
    (
        "Tables inside tables of other scripts",
        CONFIG,
        "HERE",
        "print(Config.Shops.Folder)",
        "print(Config.Shop.Folder)",
        Some(Balanced),
    ),
    (
        "Functions of other scripts",
        CONFIG,
        "HERE",
        "print(Config.find('bow').Price)",
        "print(Config.find('axe').Price)",
        Some(Balanced),
    ),
    (
        "Calculations with constants of other scripts",
        CONFIG,
        "local rows = { [600] = { Coins = 5 } }\nHERE",
        "print(rows[Config.cost(4)].Coins)",
        "print(rows[Config.cost(3)].Coins)",
        Some(Balanced),
    ),
    (
        "Modules whose names are worked out",
        "return { Price = 100 }",
        "local Shop = require(game.ReplicatedStorage['Con' .. string.lower('FIG')])\nHERE",
        "print(Shop.Pric + 1)",
        "print(Shop.Price + 1)",
        Some(Balanced),
    ),
    // These stay unknown, whatever the setting.
    ("Random values stay unknown", "", "local rows = { { Coins = 5 } }\nHERE", "print(rows[math.random(1, 9)].Coins)", "print(rows[1].Coins)", None),
    (
        "Time stays unknown",
        "",
        "local rows = { { Coins = 5 } }\nHERE",
        "print(rows[os.time()].Coins)",
        "print(rows[1].Coins)",
        None,
    ),
    (
        "Objects of the game stay unknown",
        "",
        "local rows = { Main = { Coins = 5 } }\nHERE",
        "print(rows[script.Name].Coins)",
        "print(rows.Main.Coins)",
        None,
    ),
];

fn is_found(module: &str, source: &str, mode: Mode) -> bool {
    let source = if module == CONFIG { format!("{REQUIRE}{source}") } else { source.to_owned() };
    let script = |name, path, source| Script { name: Some(name), path: Some(path), source, ..Script::default() };
    let scripts =
        [script("Main", "ServerScriptService.Main", &source), script("Config", "ReplicatedStorage.Config", module)];
    let scripts = &scripts[..if module.is_empty() { 1 } else { 2 }];
    let found = within(&Arc::new(Budget::with_mode(mode)), || check(scripts, &[])).expect("nobody stops it");
    found.iter().any(|one| one.rule.name == "failing-line")
}

#[test]
fn each_thing_finds_its_mistake() {
    println!("| What is worked out | off | fast | balanced | deep | the same without a mistake |");
    println!("| --- | --- | --- | --- | --- | --- |");
    let mut wrong = Vec::new();
    for (what, module, source, mistake, right, least) in CASES {
        let modes = [Off, Fast, Balanced, Deep];
        let found = modes.map(|mode| is_found(module, &source.replace("HERE", mistake), mode));
        let alarms = modes.map(|mode| is_found(module, &source.replace("HERE", right), mode));
        let say = |found| if found { "found" } else { "-" };
        println!(
            "| {what} | {} | {} | {} | {} | {} |",
            say(found[0]),
            say(found[1]),
            say(found[2]),
            say(found[3]),
            if alarms.contains(&true) { "FALSE ALARM" } else { "quiet" }
        );
        if found != modes.map(|mode| least.is_some_and(|least| mode >= least)) || alarms.contains(&true) {
            wrong.push(what);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
