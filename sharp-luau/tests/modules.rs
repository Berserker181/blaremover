//! What scripts get from the modules that they require, in whole games.

use sharp_luau::game::{check, Finding, Script};

/// Each script as its full name and its text. Names what stops, as "name:line message".
fn stops(scripts: &[(&str, &str)]) -> Vec<String> {
    found(scripts).iter().map(|one| tell(scripts, one)).collect()
}

fn found(scripts: &[(&str, &str)]) -> Vec<Finding> {
    let make = |(path, source): &(&'static str, &'static str)| Script {
        name: path.rsplit('.').next(),
        path: Some(path),
        source,
        ..Script::default()
    };
    // The names and texts live as long as the test.
    let scripts: Vec<(&'static str, &'static str)> =
        scripts.iter().map(|(path, source)| (&*path.to_string().leak(), &*source.to_string().leak())).collect();
    let scripts: Vec<Script> = scripts.iter().map(make).collect();
    let mut all = check(&scripts, &[]);
    all.retain(|one| matches!(one.rule.name, "failing-line" | "dead-branch" | "broken-script"));
    // The tests use names such as "x" for what nobody knows.
    all.retain(|one| !one.note.as_deref().unwrap_or_default().contains("does not exist here"));
    all
}

fn tell(scripts: &[(&str, &str)], one: &Finding) -> String {
    let name = scripts[one.place.script].0.rsplit('.').next().unwrap();
    format!("{name}:{} {}", one.place.line, one.note.as_deref().unwrap_or_default())
}

const CONFIG: (&str, &str) = (
    "ReplicatedStorage.Config",
    "local Config = {\n\tSpeed = 16 * 2,\n\tName = 'Shop',\n\tItems = { Sword = { Price = 100 } },\n}\nfunction Config.double(x)\n\treturn x * 2\nend\nreturn Config\n",
);
const REQUIRE: &str = "local Config = require(game:GetService('ReplicatedStorage').Config)\n";

fn with_config(source: &str) -> Vec<String> {
    let source = format!("{REQUIRE}{source}");
    stops(&[CONFIG, ("ServerScriptService.Main", &source)])
}

/// What the last line of a script says when it uses the constant as if it was nil or something else.
const BAD: &str = "print(Config.Speed.X.Y)";
const NUMBER: &str = "This is a number, so getting 'X' from it fails";

#[test]
fn constants_come_from_other_scripts() {
    let one = |source: &str, says: &str| assert_eq!(with_config(source), [format!("Main:2 {says}")], "{source}");
    one(BAD, NUMBER);
    one("print(Config.Items.Bow.Price)", "This is nil, so getting 'Price' from it fails");
    one("print(Config.Speeed + 1)", "This is nil, and calculating with it fails");
    one("print(Config.Name + 5)", "This text is not a number, so calculating with it fails; '..' joins text");
    one("print(Config['Items'].Sword.Price.X.Y)", NUMBER);
    one("local items = Config.Items local sword = items.Sword print(sword.Price.X.Y)", NUMBER);
    for right in [
        "print(Config.Speed + 1, Config.Items.Sword.Price * 2, #Config.Name)",
        "for name, item in Config.Items do print(name, item.Price + 1) end",
        "local name = script.Name print(Config.Items[name].Price)",
        "print(Config.Speeed)",
    ] {
        assert!(with_config(right).is_empty(), "{right}: {:?}", with_config(right));
    }
}

#[test]
fn functions_of_modules_run_in_the_closed_room() {
    let one = |source: &str, says: &str| assert_eq!(with_config(source), [format!("Main:2 {says}")], "{source}");
    one("print(Config.double(4).X.Y)", NUMBER);
    one(
        "print(Config.double('a'))",
        "This call always fails: attempt to perform arithmetic (mul) on string and number",
    );
    assert!(with_config("print(Config.double(4) + 1) print(Config.double(script.Name))").is_empty());
}

#[test]
fn a_finding_shows_the_line_of_the_other_script() {
    let main = format!("{REQUIRE}print(Config.Items.Bow.Price)");
    let found = found(&[CONFIG, ("ServerScriptService.Main", &main)]);
    let path: Vec<_> = found[0].path.iter().map(|one| (one.script, one.line, one.says.clone())).collect();
    assert_eq!(path, [(1, 2, None), (0, 4, Some("This table has no 'Bow'".into()))]);
    let main = format!("{REQUIRE}print(Config.double('a'))");
    let found = self::found(&[CONFIG, ("ServerScriptService.Main", &main)]);
    let path: Vec<_> = found[0].path.iter().map(|one| (one.script, one.line, one.says.clone())).collect();
    assert_eq!(path, [(1, 2, None), (0, 7, Some("It stops here with what is given to it".into()))]);
}

/// A switch is there to be changed, so what is behind it still counts, and nothing in there is wrong for sure.
#[test]
fn switches_make_no_code_disappear() {
    for right in [
        "if Config.Extra then print(Config.Extra.Value) end",
        "if Config.Name == 'Other' then print('x') end",
        "if Config.Speed > 100 then print(Config.Speed.X.Y) end",
        "if not Config.Extra then return end print(Config.Extra.Value)",
        "print(Config.Extra and Config.Extra.Value)",
        "local extra = Config.Extra if extra then task.spawn(function() print(extra.Value) end) end",
        "local speed = Config.Speed if speed == 0 then local x = nil print(speed.X.Y) end",
        "while Config.Extra do print(Config.Extra.Value) task.wait() end",
    ] {
        assert!(with_config(right).is_empty(), "{right}: {:?}", with_config(right));
    }
}

/// `other` is one more script. It has to keep the value from being known.
fn is_unknown_with(name: &str, other: &str) {
    let main = format!("{REQUIRE}{BAD}");
    let found = stops(&[CONFIG, ("ServerScriptService.Main", &main), (name, other)]);
    assert!(found.iter().all(|one| !one.starts_with("Main")), "{other}: {found:?}");
}

#[test]
fn what_somebody_can_change_stays_unknown() {
    let other = |source: &str| is_unknown_with("ServerScriptService.Other", &format!("{REQUIRE}{source}"));
    other("Config.Speed = {}");
    other("Config[script.Name] = {}");
    other("local c = Config c.Speed = {}");
    other("someone(Config)");
    other("local all = { Config } print(all)");
    other("setmetatable(Config, {})");
    other("local function set(c) c.Speed = {} end set(Config)");
    let other = |source: &str| is_unknown_with("ServerScriptService.Other", source);
    // Nobody knows which module this one is.
    other("for _, module in script.Parent:GetChildren() do require(module).Speed = {} end");
    other("local all = {} for _, m in x:GetChildren() do all[m.Name] = require(m) end all.Config.Speed = {}");
    other("local m = require(x) for k, v in y do m[k] = v end");
    // This isn't Luau's own "require", but it can do the same.
    other("local require = require(script.Loader) require(game.ReplicatedStorage.Config).Speed = {}");
    // The full name isn't known, but it could be this one.
    other("require(x.Config).Speed = {}");
    other("require(game.ReplicatedStorage:FindFirstChild('Shared').Config).Speed = {}");
    // It gives the module on, and somebody else changes it there.
    let main = format!("{REQUIRE}{BAD}");
    for way in [
        "return { Inner = require(script.Parent.Config) }",
        "local M = {} M.Inner = require(script.Parent.Config) return M",
        "local M = { Inner = require(script.Parent.Config) } someone(M) return M",
        "local M = { Inner = require(script.Parent.Config) } for k, v in x do M[k] = v end return M",
        "local M = { Inner = require(script.Parent.Config), someone() } return M",
        "local M = { Inner = require(script.Parent.Config) } M.Inner.Speed = {} return M",
        "local M = { Inner = require(script.Parent.Config) } function M.f() M.Inner.Speed = {} end return M",
        "local M = { Inner = require(script.Parent.Config) } for _, one in M do one.Speed = {} end return M",
    ] {
        let found = stops(&[
            CONFIG,
            ("ServerScriptService.Main", &main),
            ("ReplicatedStorage.All", way),
            ("ServerScriptService.Other", "require(game.ReplicatedStorage.All).Inner.Speed = {}"),
        ]);
        assert!(found.is_empty(), "{way}: {found:?}");
    }
}

/// In a table that contains itself, everything has more than one way to it.
#[test]
fn a_module_that_contains_itself_can_change_through_that() {
    let main = format!("{REQUIRE}{BAD}");
    let found = |config: &str, other: &str| {
        let other = format!("{REQUIRE}{other}");
        stops(&[
            ("ReplicatedStorage.Config", config),
            ("ServerScriptService.Main", &main),
            ("ServerScriptService.Other", &other),
        ])
    };
    let itself = "local Config = { Speed = 1, Inner = {} } Config.Me = Config Config.Inner.Me = Config return Config";
    for other in [
        "Config.Me.Speed = {}",
        "Config.Me.Me.Speed = {}",
        "Config.Inner.Me.Speed = {}",
        "for _, one in Config do if type(one) == 'table' then one.Speed = {} end end",
        "someone(Config.Me)",
        "someone(Config.Inner)",
        "for _, one in Config.Me do someone(one) end",
    ] {
        let found = found(itself, other);
        assert!(found.is_empty(), "{other}: {found:?}");
    }
    for config in [
        "local Config = { Speed = 1 } Config.Me = Config Config.Me.Speed = {} return Config",
        "local Config = { Speed = 1 } Config[x] = Config Config.Me.Speed = {} return Config",
        "local Config = { Speed = 1 } Config.Me = Config function Config.f() Config.Me.Speed = {} end return Config",
        "local Config = { Speed = 1 } Config.Me = Config someone(Config.Me) return Config",
        "local Config = { Speed = 1 } Config.Me = { Config } Config.Me[1].Speed = {} return Config",
        "local Config = { Speed = 1 } Config.Me = { [x] = Config } Config.Me[x].Speed = {} return Config",
    ] {
        let found = found(config, "");
        assert!(found.is_empty(), "{config}: {found:?}");
    }
    // "M.__index = M" is in many modules, and says nothing against what is in there.
    let class = "local Config = { Speed = 1 } Config.__index = Config return Config";
    for other in ["", "Config.Other = {}", "print(Config.__index.Speed)", "Config.__index = {}"] {
        assert_eq!(found(class, other), [format!("Main:2 {NUMBER}")], "{other}");
    }
}

#[test]
fn what_does_not_matter_changes_nothing() {
    let main = format!("{REQUIRE}{BAD}");
    for other in [
        "return require(game.ReplicatedStorage.Config)",
        "local c = require(game.ReplicatedStorage.Config) c.Name = 'Other'",
        "require(game.ServerStorage.Shop).Speed = {}",
        "local all = {} for _, m in x:GetChildren() do all[m.Name] = require(m) end all.Config.Other = {}",
        "local c = require(game.ReplicatedStorage.Config) print(c.Speed) someone(c.Speed) for k in pairs(c) do print(k) end",
    ] {
        let shop = ("ServerStorage.Shop", "return { Speed = 1 }");
        let found = stops(&[CONFIG, ("ServerScriptService.Main", &main), shop, ("ServerScriptService.Other", other)]);
        assert_eq!(found, [format!("Main:2 {NUMBER}")], "{other}");
    }
}

#[test]
fn a_module_can_change_its_own_values() {
    let main = format!("{REQUIRE}{BAD}");
    for config in [
        "local Config = { Speed = 1 } function Config.set(x) Config.Speed = x end return Config",
        "local Config = { Speed = 1 } function Config:set(x) self.Speed = x end return Config",
        "local Config = { Speed = 1 } task.spawn(function() Config.Speed = {} end) return Config",
        "local Config = { Speed = 1 } if x then Config.Speed = {} end return Config",
        "local Config = { Speed = 1 } if x then return {} end return Config",
        "local Config = { Speed = 1 } return setmetatable(Config, {})",
        "local Config = { Speed = 1 } for k, v in x do Config[k] = v end return Config",
        "local Config = { Speed = script:GetAttribute('Speed') } return Config",
        "local Config = { Speed = 1 } _G.Config = Config return Config",
    ] {
        let found = stops(&[("ReplicatedStorage.Config", config), ("ServerScriptService.Main", &main)]);
        assert!(found.is_empty(), "{config}: {found:?}");
    }
    for config in [
        "local Config = {} Config.Speed = 1 return Config",
        "return { Speed = 1 }",
        "return table.freeze({ Speed = 1 })",
        "local Speed = 1 local Config = { Speed = Speed } return table.freeze(Config)",
        "local Config = { Speed = 'a' } Config.Speed = 1 return Config",
        "local Config = { Speed = 1 } function Config.get() return Config.Speed end return Config",
    ] {
        let found = stops(&[("ReplicatedStorage.Config", config), ("ServerScriptService.Main", &main)]);
        assert_eq!(found, [format!("Main:2 {NUMBER}")], "{config}");
    }
}

#[test]
fn values_come_through_other_modules() {
    let found = stops(&[
        ("ReplicatedStorage.Base", "return { Speed = 16, twice = function(x) return x * 2 end }"),
        ("ReplicatedStorage.Middle", "local Base = require(script.Parent.Base) return { Fast = Base.twice(Base.Speed), All = Base }"),
        ("ReplicatedStorage.Link", "return require(script.Parent.Middle)"),
        ("ServerScriptService.Main", "local L = require(game.ReplicatedStorage.Link)\nprint(L.Fast.X.Y)\nprint(L.All.Speed.X.Y)\nprint(L.All.twice({}))"),
    ]);
    assert_eq!(found[..2], [format!("Main:2 {NUMBER}"), format!("Main:3 {NUMBER}")]);
    assert!(found[2].starts_with("Main:4 This call always fails"), "{found:?}");
}

#[test]
fn modules_that_need_each_other_are_safe() {
    let found = stops(&[
        ("ReplicatedStorage.A", "local B = require(script.Parent.B) return { X = 1, B = B, Y = B.Y }"),
        ("ReplicatedStorage.B", "local A = require(script.Parent.A) return { Y = 2, A = A, X = A.X }"),
        (
            "ServerScriptService.Main",
            "local A = require(game.ReplicatedStorage.A)\nprint(A.X.X.Y)\nprint(A.B.A.B.Nothing)",
        ),
    ]);
    assert_eq!(found, [format!("Main:2 {NUMBER}")]);
}

#[test]
fn a_module_is_only_taken_if_it_is_clear_which_one() {
    let main = format!("{REQUIRE}{BAD}");
    let two = [CONFIG, ("ServerScriptService.Main", &*main), ("ReplicatedStorage.Config", "return { Speed = {} }")];
    assert!(stops(&two).is_empty());
    let far = [CONFIG, ("ServerScriptService.Main", "print(require(x.Shared.Config).Speed.X.Y)")];
    assert!(stops(&far).is_empty());
    let own = [
        CONFIG,
        (
            "ServerScriptService.Main",
            "local function require(x) return {} end print(require(game.ReplicatedStorage.Config).Speed.X.Y)",
        ),
    ];
    assert!(stops(&own).is_empty());
}

#[test]
fn functions_with_state_never_run() {
    for config in [
        "local count = 0 return { f = function() count += 1 return count end }",
        "return { f = function() return script.Name end }",
        "return { f = function() return game end }",
        "return { f = function() return os.time() end }",
        "return { f = function() return math.random() end }",
        "local t = {} return { f = function() return t[1] end, t = t }",
        "return { f = function() print('x') return 1 end }",
        "return { f = function() return require(script.Other) end }",
    ] {
        let main = "local C = require(game.ReplicatedStorage.C)\nprint(C.f().X.Y)";
        let found = stops(&[("ReplicatedStorage.C", config), ("ServerScriptService.Main", main)]);
        assert!(found.is_empty(), "{config}: {found:?}");
    }
}

#[test]
fn names_of_modules_are_worked_out_too() {
    for name in [
        "game.ReplicatedStorage['Con' .. 'fig']",
        "game:GetService('Replicated' .. 'Storage'):WaitForChild(('CONFIG'):sub(1, 1) .. 'onfig')",
        "game.ReplicatedStorage:FindFirstChild(NAME)",
        "game.ReplicatedStorage[`{NAME}`]",
    ] {
        let main = format!("local NAME = 'Con' .. string.lower('FIG')\nprint(require({name}).Speed.X.Y)");
        assert_eq!(stops(&[CONFIG, ("ServerScriptService.Main", &main)]), [format!("Main:2 {NUMBER}")], "{name}");
    }
    let main = "local NAME = 'Config' NAME = script.Name\nprint(require(game.ReplicatedStorage[NAME]).Speed.X.Y)";
    assert!(stops(&[CONFIG, ("ServerScriptService.Main", main)]).is_empty());
}

#[test]
fn functions_can_read_the_table_of_their_module() {
    let shop = "local Shop = { Price = 20 * 5, Tax = 0.5, Name = script.Name, Deep = { Rate = 2 } }
function Shop.cost(count: number)
\treturn count * Shop.Price * Shop.Deep.Rate
end
function Shop.other(count: number)
\treturn #Shop.Name * count * Shop.Missing
end
return Shop";
    let main = "local Shop = require(game.ReplicatedStorage.Shop)\nlocal rows = { [600] = { X = 1 } }\n";
    let with = |others: &[(&str, &str)], line: &str| {
        let main = format!("{main}{line}");
        let mut all = vec![("ReplicatedStorage.Shop", shop), ("ServerScriptService.Main", &*main)];
        all.extend(others);
        stops(&all)
    };
    let bad = ["Main:3 This is nil, so getting 'X' from it fails"];
    assert_eq!(with(&[], "print(rows[Shop.cost(4)].X)"), bad);
    assert!(with(&[], "print(rows[Shop.cost(3)].X)").is_empty());
    assert!(with(&[], "print(rows[Shop.other(3)].X)").is_empty());
    // Somebody else can change what the function reads.
    for writes in
        ["Shop.Price = 5", "Shop.Deep.Rate = 5", "Shop[script.Name] = 5", "print(Shop.Deep) script.Parent.F(Shop)"]
    {
        let other = format!("local Shop = require(game.ReplicatedStorage.Shop)\n{writes}");
        let found = with(&[("ServerScriptService.Other", &other)], "print(rows[Shop.cost(4)].X)");
        assert!(found.is_empty(), "{writes}: {found:?}");
    }
    let other = "local Shop = require(game.ReplicatedStorage.Shop)\nShop.Tax = 5";
    assert_eq!(with(&[("ServerScriptService.Other", other)], "print(rows[Shop.cost(4)].X)"), bad);
    // The same for other tables from outside, in this script and from another one.
    let text = "local RATES = { Two = 2, Name = script.Name }
local function double(x: number) return x * RATES.Two end
local rows = { [600] = 1 }
print(rows[double(300)] + 1, rows[double(4)] + 1)
return { double = double }";
    let main_text = "local Rates = require(game.ReplicatedStorage.Rates)\nlocal rows = { [600] = 1 }\nprint(rows[Rates.double(3)] + 1)";
    assert_eq!(
        stops(&[("ReplicatedStorage.Rates", text), ("ServerScriptService.Main", main_text)]),
        ["Rates:4 This is nil, and calculating with it fails", "Main:3 This is nil, and calculating with it fails"]
    );
    // So can the module itself, and the script that asks.
    let shop =
        shop.replace("return Shop", "function Shop.set(to) Shop.Price = to end\nreturn Shop").replace("\n\t\n", "\n");
    let main_text = format!("{main}print(rows[Shop.cost(4)].X)");
    assert!(stops(&[("ReplicatedStorage.Shop", &shop), ("ServerScriptService.Main", &main_text)]).is_empty());
    assert!(with(&[], "Shop.Price = 1 print(rows[Shop.cost(4)].X)").is_empty());
}

#[test]
fn the_reasons_name_what_was_worked_out() {
    let shop =
        "local Shop = { Step = 30 }\nfunction Shop.cost(count: number)\n\treturn count * Shop.Step\nend\nreturn Shop";
    let main = "local Shop = require(game.ReplicatedStorage.Shop)\nlocal rows = { [60] = { Coins = 5 } }\nlocal cost = Shop.cost(3)\nprint(rows[cost].Coins)";
    let found = found(&[("ReplicatedStorage.Shop", shop), ("ServerScriptService.Main", main)]);
    let [one] = &found[..] else { panic!("{} findings", found.len()) };
    // The first one is the line itself.
    let says: Vec<String> = one.path[1..]
        .iter()
        .map(|at| format!("{}:{} {}", at.script, at.line, at.says.as_deref().unwrap_or("-")))
        .collect();
    assert_eq!(
        says,
        [
            "0:2 'cost' is this function",
            "1:3 'cost' gives 90 in this call",
            "1:3 'cost' is 90 from here on",
            "1:2 This table has no '90'"
        ]
    );
}

/// `export local x = 1` instead of a table at the end. What comes out isn't followed, so nothing certain is said about it.
#[test]
fn exported_values_are_no_mistake() {
    let config = (
        "ReplicatedStorage.Config",
        "export local Speed = 16\nexport const Items = { Sword = { Price = 100 } }\nexport function double(x)\n\treturn x.Value * 2\nend\nlocal function own(x)\n\treturn x.Value\nend\ndouble({ Value = 1 })\nprint(own(1), Items.Bow.Price)\n",
    );
    let main = format!("{REQUIRE}print(Config.Speed + 1, Config.Items.Sword.Price, Config.double({{ Value = 2 }}))\nprint(Config.Nothing.X)");
    let all = stops(&[config, ("ServerScriptService.Main", &main)]);
    // Inside of the script nothing changes, except that others can call the function and reach into the table.
    let own = [
        "Config:7 This is a number, so getting 'Value' from it fails",
        "Config:10 This call always fails: attempt to index number with 'Value'",
    ];
    assert_eq!(all, own);
}
