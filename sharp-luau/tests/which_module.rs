//! Which module script a name in another script leads to: by its place in the game, and not only by its name.

use std::sync::Arc;

use sharp_luau::budget::Budget;
use sharp_luau::game::reasons::reasons;
use sharp_luau::game::session::{Item, Session};
use sharp_luau::game::side::Runs;
use sharp_luau::game::{check, Finding, Script};
use sharp_luau::picture::Why;

/// The full name and the text of each script.
type Scripts<'a> = &'a [(&'a str, &'a str)];

fn scripts<'a>(all: Scripts<'a>) -> Vec<Script<'a>> {
    let script = |(path, source): &(&'a str, &'a str)| Script {
        name: path.rsplit('.').next(),
        path: Some(path),
        source,
        ..Script::default()
    };
    all.iter().map(script).collect()
}

fn told(all: &[&str], found: &[Finding]) -> Vec<String> {
    let place = |script: usize, line: u32| format!("{}:{line}", all[script]);
    let tell = |found: &Finding| {
        let way: Vec<String> = found.path.iter().map(|step| place(step.script, step.line)).collect();
        let start = format!("{} {}", found.rule.name, place(found.place.script, found.place.line));
        if way.is_empty() {
            start
        } else {
            format!("{start} over {}", way.join(", "))
        }
    };
    found.iter().map(tell).collect()
}

fn found(all: Scripts) -> Vec<String> {
    let names: Vec<&str> = all.iter().map(|(path, _)| *path).collect();
    told(&names, &check(&scripts(all), &[]))
}

/// How many modules were found, not found, and unclear because there are several.
fn modules(all: Scripts) -> [usize; 3] {
    let tally = reasons(&scripts(all), &Arc::new(Budget::default())).modules;
    [tally.followed, tally.lost(Why::NoModule), tally.lost(Why::Several)]
}

/// A module with one function.
const GET: &str = "local M = {}\nfunction M.get(key)\n\treturn key\nend\nreturn M";
const SET: &str = "local M = {}\nfunction M.set(key)\n\treturn key\nend\nreturn M";
const MAIN: &str = "ServerScriptService.Main";
const RS: &str = "local RS = game:GetService('ReplicatedStorage')\n";

/// The first of two modules with the same name has "get", the second one has "set".
fn two(first: &str, second: &str, main: &str, source: &str) -> Vec<String> {
    found(&[(first, GET), (second, SET), (main, source)])
}
const GONE: &str = "missing-function ServerScriptService.Main:2";

#[test]
fn the_place_decides_between_two_modules_with_one_name() {
    let (first, second) = ("ReplicatedStorage.Config", "ServerStorage.Config");
    for (way, gone) in [
        ("game:GetService('ReplicatedStorage').Config", "set"),
        ("game:GetService('ServerStorage').Config", "get"),
        ("game.ServerStorage.Config", "get"),
        ("game:GetService('ServerStorage'):WaitForChild('Config')", "get"),
        ("game:GetService('ServerStorage'):FindFirstChild('Config')", "get"),
        ("game:GetService('ServerStorage')['Config']", "get"),
        ("script.Parent.Parent.ServerStorage.Config", "get"),
        ("'@game/ServerStorage/Config'", "get"),
    ] {
        for name in ["get", "set"] {
            let source = format!("local Config = require({way})\nConfig.{name}('a')");
            let wanted = if name == gone { vec![GONE.to_owned()] } else { vec![] };
            assert_eq!(two(first, second, MAIN, &source), wanted, "{source}");
        }
    }
}

#[test]
fn an_alias_on_the_way_changes_nothing() {
    let (first, second) = ("ReplicatedStorage.Shared.Utils", "ReplicatedStorage.Server.Utils");
    for source in [
        "local RS = game:GetService('ReplicatedStorage') local folder = RS.Server local Utils = require(folder.Utils)\nUtils.get(1)",
        "local place = game:GetService('ReplicatedStorage'):WaitForChild('Server'):WaitForChild('Utils') local U = require(place)\nU.get(1)",
        "local name = 'Ser' .. 'ver' local U = require(game.ReplicatedStorage[name].Utils)\nU.get(1)",
    ] {
        assert_eq!(two(first, second, MAIN, source), [GONE], "{source}");
        assert!(two(second, first, MAIN, source).is_empty(), "{source}");
    }
}

#[test]
fn frameworks_next_to_each_other_keep_their_own_modules() {
    // Both have an Init, a Utils and the same way to it.
    let init = "local Utils = require(script.Parent.Utils)\nUtils.get(1)";
    let all = found(&[
        ("ReplicatedStorage.Knit.Utils", GET),
        ("ReplicatedStorage.Knit.Init", init),
        ("ReplicatedStorage.Rodux.Utils", SET),
        ("ReplicatedStorage.Rodux.Init", init),
        ("ServerScriptService.Aero.Utils", GET),
        ("ServerScriptService.Aero.Init", init),
    ]);
    assert_eq!(all, ["missing-function ReplicatedStorage.Rodux.Init:2"]);
}

#[test]
fn siblings_with_one_name_stay_unclear() {
    let place = "ReplicatedStorage.Config";
    let source = "local Config = require(game.ReplicatedStorage.Config)\nConfig.get(1) Config.set(1) Config.other(1)";
    assert!(two(place, place, MAIN, source).is_empty());
    assert_eq!(modules(&[(place, GET), (place, SET), (MAIN, source)]), [0, 0, 1]);
    // One of them would do harm with what the player sends, and the other one wouldn't. Nobody knows which one it is.
    let gives = "local Bank = {}\nfunction Bank.add(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\nend\nreturn Bank";
    let logs = "local Bank = {}\nfunction Bank.add(player, amount)\n\tprint(player, amount)\nend\nreturn Bank";
    let main = "local Bank = require(game.ReplicatedStorage.Bank)\nscript.Buy.OnServerEvent:Connect(function(player, amount)\n\tBank.add(player, amount)\nend)";
    let bank = "ReplicatedStorage.Bank";
    assert!(found(&[(bank, gives), (bank, logs), (MAIN, main)]).is_empty());
    assert_eq!(found(&[(bank, gives), (bank, gives), (MAIN, main)]).len(), 1, "it is the same with each of them");
    // With another place it is clear again.
    assert_eq!(found(&[(bank, gives), ("ServerStorage.Bank", logs), (MAIN, main)]).len(), 1);
    assert!(found(&[(bank, logs), ("ServerStorage.Bank", gives), (MAIN, main)]).is_empty());
}

/// Case extra2-a of the comparison with other tools.
#[test]
fn a_place_without_the_module_is_not_joined_with_another_place() {
    for way in ["'./Shop'", "script.Parent.Shop", "game:GetService('ServerScriptService').Shop", "script.Shop"] {
        let source = format!("local Shop = require({way})\nShop.get(1)");
        let all = [("ReplicatedStorage.Shop", SET), (MAIN, &*source)];
        assert_eq!(modules(&all), [0, 1, 0], "{source}");
        assert!(found(&all).is_empty(), "{source}: {:?}", found(&all));
    }
    // It isn't told either that something else happens to the value.
    let shop = "local Shop = {}\nfunction Shop.buy(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\nend\nreturn Shop";
    let main = "local Shop = require(script.Parent.Shop)\nscript.Buy.OnServerEvent:Connect(function(player, amount)\n\tShop.buy(player, amount)\nend)";
    assert!(found(&[("ReplicatedStorage.Shop", shop), (MAIN, main)]).is_empty());
    assert_eq!(found(&[("ServerScriptService.Shop", shop), (MAIN, main)]).len(), 1);
}

#[test]
fn what_changes_its_place_when_the_game_runs_is_not_missing() {
    // What is in these places is copied into the player, so the parents are other ones.
    let source = "local Shop = require(script.Parent.Parent:WaitForChild('Modules').Shop)\nShop.get(1)";
    for main in
        ["StarterPlayer.StarterPlayerScripts.Main", "StarterPlayer.StarterCharacterScripts.Main", "StarterGui.Main"]
    {
        assert_eq!(modules(&[("ReplicatedStorage.Shop", SET), (main, source)]), [1, 0, 0], "{main}");
    }
    let place = "StarterPlayer.StarterPlayerScripts.Shop";
    let source = "local me = game:GetService('Players').LocalPlayer\nlocal Shop = require(me:WaitForChild('PlayerScripts').Shop)\nShop.get(1)";
    let all = [(place, SET), ("ReplicatedStorage.Shop", GET), ("StarterPlayer.StarterPlayerScripts.Main", source)];
    assert_eq!(found(&all), ["missing-function StarterPlayer.StarterPlayerScripts.Main:3"]);
    // The value of an object is another object.
    let source = "local Shop = require(script.Link.Value.Shop)\nShop.get(1)";
    assert_eq!(modules(&[("ReplicatedStorage.Shop", GET), (MAIN, source)]), [1, 0, 0]);
    // Scripts without a place in a game are found by name, as before.
    assert_eq!(
        modules(&[("Shop", SET), ("Main", "local Shop = require(script.Parent.Lib.Shop)\nShop.get(1)")]),
        [1, 0, 0]
    );
}

/// Case extra2-d of the comparison with other tools.
#[test]
fn modules_in_a_module_are_followed() {
    let shop = ("ReplicatedStorage.Lib.Shop", SET);
    let other = ("ServerStorage.Shop", GET);
    let main = format!("{RS}local All = require(RS.Lib)\nAll.Shop.set(1)\nAll.Shop.get(1)");
    let main = (MAIN, &*main);
    for lib in [
        "return { Shop = require(script.Shop) }",
        "local Shop = require(script.Shop) return { Shop = Shop, Other = 1 }",
        "local Lib = {} Lib.Shop = require(script.Shop) return Lib",
        "local Lib = { Shop = require(script.Shop) } return Lib",
        "return table.freeze({ Shop = require(script.Shop) })",
    ] {
        let all = found(&[("ReplicatedStorage.Lib", lib), shop, other, main]);
        assert_eq!(all, ["missing-function ServerScriptService.Main:4"], "{lib}");
    }
    // Over a name for it, and right after the require.
    for source in [
        "local All = require(RS.Lib) local Shop = All.Shop\nShop.get(1)",
        "local Shop = require(RS.Lib).Shop\nShop.get(1)",
    ] {
        let source = format!("{RS}{source}");
        let lib = "return { Shop = require(script.Shop) }";
        let all = found(&[("ReplicatedStorage.Lib", lib), shop, other, (MAIN, &source)]);
        assert_eq!(all, ["missing-function ServerScriptService.Main:3"], "{source}");
    }
    // What somebody puts there later isn't known.
    let lib = "local Lib = {} for _, one in script:GetChildren() do Lib[one.Name] = require(one) end return Lib";
    assert!(found(&[("ReplicatedStorage.Lib", lib), shop, other, main]).is_empty());
}

const BANK: &str =
    "local Bank = {}\nfunction Bank.add(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\nend\nreturn Bank";
/// Another function with that name, so that the name alone leads nowhere.
const LOG: (&str, &str) =
    ("ServerStorage.Log", "local Log = {}\nfunction Log.add(player, amount)\n\tprint(player, amount)\nend\nreturn Log");

/// What the player sends goes into `call`, which has to end in the Bank.
fn reaches_bank(others: Scripts, requires: &str, call: &str) -> Vec<String> {
    let main = format!("{requires}\nscript.Buy.OnServerEvent:Connect(function(player, amount)\n\t{call}\nend)");
    let mut all = vec![("ServerStorage.Lib.Bank", BANK), LOG, (MAIN, &*main)];
    all.extend(others);
    found(&all)
}
const REACHED: &str =
    "client-amount ServerScriptService.Main:3 over ServerScriptService.Main:3, ServerStorage.Lib.Bank:3";

#[test]
fn functions_of_other_modules_that_a_module_gives_are_followed() {
    let requires = "local Lib = require(game.ServerStorage.Lib)";
    for lib in [
        "local Bank = require(script.Bank) return { put = Bank.add }",
        "local Lib = {} Lib.put = require(script.Bank).add return Lib",
        "local Bank = require(script.Bank) local Lib = {} Lib.put = Bank.add return Lib",
    ] {
        assert_eq!(
            reaches_bank(&[("ServerStorage.Lib", lib)], requires, "Lib.put(player, amount)"),
            [REACHED],
            "{lib}"
        );
    }
    // The whole module is another one, as the links of packages are.
    let all =
        reaches_bank(&[("ServerStorage.Lib", "return require(script.Bank)")], requires, "Lib.add(player, amount)");
    assert_eq!(all, [REACHED]);
    // Round in a circle there is nothing to find, and it ends.
    let all = [
        ("ServerStorage.Lib", "return require(script.Parent.Two)"),
        ("ServerStorage.Two", "return require(script.Parent.Lib)"),
    ];
    assert!(!reaches_bank(&all, requires, "Lib.add(player, amount)")
        .iter()
        .any(|one| one.starts_with("client-amount")));
}

#[test]
fn what_a_factory_makes_has_the_functions_of_its_class() {
    let account = "local Account = {}\nAccount.__index = Account\nfunction Account.new()\n\treturn setmetatable({}, Account)\nend\nfunction Account:add(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\nend\nreturn Account";
    let makers = "local Account = require(script.Parent.Account)\nlocal Makers = {}\nfunction Makers.open(name)\n\tlocal made = Account.new(name)\n\treturn made\nend\nfunction Makers.direct()\n\treturn Account.new()\nend\nfunction Makers.class()\n\treturn Account\nend\nreturn Makers";
    let others = [("ServerStorage.Account", account), ("ServerStorage.Makers", makers)];
    let reached = "client-amount ServerScriptService.Main:3 over ServerScriptService.Main:3, ServerStorage.Account:7";
    for start in [
        "local it = require(game.ServerStorage.Account).new()",
        "local Account = require(game.ServerStorage.Account) local it = Account.new()",
        "local Makers = require(game.ServerStorage.Makers) local it = Makers.open('a')",
        "local Makers = require(game.ServerStorage.Makers) local it = Makers.direct()",
        "local Makers = require(game.ServerStorage.Makers) local it = Makers.class().new()",
    ] {
        assert_eq!(reaches_bank(&others, start, "it:add(player, amount)"), [reached], "{start}");
    }
}

#[test]
fn a_class_has_the_functions_that_it_inherits() {
    let base = "local Base = {}\nBase.__index = Base\nfunction Base.new()\n\treturn setmetatable({}, Base)\nend\nfunction Base:add(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\nend\nreturn Base";
    let one = "local Base = require(script.Parent.Base)\nlocal Sub = setmetatable({}, { __index = Base })\nSub.__index = Sub\nfunction Sub.new()\n\treturn setmetatable(Base.new(), Sub)\nend\nreturn Sub";
    let two = "local Base = require(script.Parent.Base)\nlocal Sub = setmetatable({}, Base)\nSub.__index = Sub\nfunction Sub.new()\n\treturn setmetatable({}, Sub)\nend\nreturn Sub";
    let reached = "client-amount ServerScriptService.Main:3 over ServerScriptService.Main:3, ServerStorage.Base:7";
    for sub in [one, two] {
        let others = [("ServerStorage.Base", base), ("ServerStorage.Sub", sub)];
        let start = "local Sub = require(game.ServerStorage.Sub) local it = Sub.new()";
        assert_eq!(reaches_bank(&others, start, "it:add(player, amount)"), [reached], "{sub}");
        // Its own function is the one that runs.
        let own =
            sub.replace("return Sub", "function Sub:add(player, amount)\n\tprint(player, amount)\nend\nreturn Sub");
        let others = [("ServerStorage.Base", base), ("ServerStorage.Sub", &own)];
        assert!(reaches_bank(&others, start, "it:add(player, amount)").is_empty(), "{own}");
    }
}

// While somebody edits ---------------------------------------------------------------------------

/// A game that changes. Each answer is compared with a complete check.
struct Edited {
    session: Session,
    items: Vec<Item>,
}

impl Edited {
    fn new(all: Scripts) -> Self {
        let mut game = Self { session: Session::default(), items: Vec::new() };
        for (path, source) in all {
            game.add(path, source);
        }
        // With so few scripts most changes would lead to a complete check.
        for number in 0..8 {
            game.add(&format!("Workspace.Extra{number}"), "return 1");
        }
        game
    }
    fn add(&mut self, path: &str, source: &str) {
        let number = self.items.len();
        let name = path.rsplit('.').next().expect("a name").into();
        self.items.push(Item { number, name, path: path.into(), source: source.into(), runs: Runs::default() });
    }
    fn put(&mut self, at: usize, path: &str) {
        self.items[at].name = path.rsplit('.').next().expect("a name").into();
        self.items[at].path = path.into();
    }
    fn found(&mut self) -> Vec<String> {
        let answer = self
            .session
            .check(self.items.clone(), Vec::new(), Arc::default())
            .unwrap_or_else(|_| panic!("nobody stops it"));
        let mut names = vec![""; self.items.iter().map(|item| item.number + 1).max().unwrap_or(0)];
        self.items.iter().for_each(|item| names[item.number] = &item.path);
        let found = told(&names, &answer.findings);
        let all: Vec<(&str, &str)> = self.items.iter().map(|item| (&*item.path, &*item.source)).collect();
        assert_eq!(found, self::found(&all), "a check in part is the same as a complete one");
        found
    }
}

const ASKS: &str = "local Config = require(game.ReplicatedStorage.Config)\nConfig.get(1)";

#[test]
fn a_module_with_another_name_is_not_the_old_one_any_more() {
    let mut game = Edited::new(&[("ReplicatedStorage.Config", SET), ("ServerStorage.Config", GET), (MAIN, ASKS)]);
    assert_eq!(game.found(), [GONE]);
    game.put(0, "ReplicatedStorage.Settings");
    assert!(game.found().is_empty(), "no module is there now");
    game.put(0, "ReplicatedStorage.Config");
    assert_eq!(game.found(), [GONE]);
}

#[test]
fn a_module_that_goes_to_another_folder_leaves_its_place() {
    let mut game = Edited::new(&[("ReplicatedStorage.Config", GET), ("ServerStorage.Config", SET), (MAIN, ASKS)]);
    assert!(game.found().is_empty());
    game.put(0, "ReplicatedStorage.Folder.Config");
    assert!(game.found().is_empty());
    game.put(1, "ReplicatedStorage.Config");
    assert_eq!(game.found(), [GONE], "now the other one is there");
    // The two change places.
    game.put(1, "ReplicatedStorage.Folder.Config");
    game.put(0, "ReplicatedStorage.Config");
    assert!(game.found().is_empty());
    // The script that asks goes somewhere else.
    game.items[2].source = "local Config = require(script.Parent.Config)\nConfig.get(1)".into();
    game.put(2, "ReplicatedStorage.Folder.Main");
    assert_eq!(game.found(), ["missing-function ReplicatedStorage.Folder.Main:2"]);
    game.put(2, "ReplicatedStorage.Main");
    assert!(game.found().is_empty());
}

#[test]
fn a_missing_module_that_comes_is_found() {
    let mut game = Edited::new(&[("ServerStorage.Config", GET), (MAIN, ASKS)]);
    assert!(game.found().is_empty());
    game.add("ReplicatedStorage.Config", SET);
    assert_eq!(game.found(), [GONE]);
    // A second one at the same place makes it unclear, and without it the answer is there again.
    game.add("ReplicatedStorage.Config", GET);
    assert!(game.found().is_empty());
    game.items.pop();
    assert_eq!(game.found(), [GONE]);
    game.items.pop();
    assert!(game.found().is_empty());
}

#[test]
fn a_change_in_a_module_reaches_who_uses_it_through_another_one() {
    let main = "local Lib = require(game.ReplicatedStorage.Lib)\nLib.Shop.get(1)";
    let lib = "return { Shop = require(script.Shop) }";
    let mut game = Edited::new(&[
        ("ReplicatedStorage.Lib", lib),
        ("ReplicatedStorage.Lib.Shop", GET),
        ("ServerStorage.Shop", SET),
        (MAIN, main),
    ]);
    assert!(game.found().is_empty());
    game.items[1].source = SET.into();
    assert_eq!(game.found(), [GONE]);
    game.items[1].source = GET.into();
    assert!(game.found().is_empty());
    game.items[0].source = "return { Shop = require(game.ServerStorage.Shop) }".into();
    assert_eq!(game.found(), [GONE]);
    game.put(2, "ServerStorage.Shop2");
    assert!(game.found().is_empty());
}

#[test]
fn a_part_with_the_name_of_a_module_is_something_else() {
    // "spring" is the module, but "self.state.spring" isn't.
    let source = "local spring = require(script.Parent.spring)\nlocal Goal = {}\nfunction Goal.new(self)\n\tself.state.spring.configure(1)\n\tself.spring:configure(1)\n\tspring.configure(1)\nend\nreturn Goal";
    let all = found(&[("ReplicatedStorage.spring", GET), ("ReplicatedStorage.Goal", source)]);
    assert_eq!(all, ["missing-function ReplicatedStorage.Goal:6"]);
}

#[test]
fn a_function_of_another_module_is_not_the_own_one_with_its_name() {
    // "Clock.start" is a table, and not "Main:start" that starts the loop.
    let main = "local RunService = game:GetService('RunService')\nlocal Players = game:GetService('Players')\nlocal Clock = require(script.Parent.Clock)\nlocal Main = {}\nlocal function finish(time)\n\tif math.abs(time) <= Clock.start.Most then\n\t\tprint(time)\n\tend\nend\nlocal function watch()\n\tRunService.Heartbeat:Connect(function()\n\t\tprint('tick')\n\tend)\nend\nfunction Main:start()\n\tPlayers.LocalPlayer.CharacterAdded:Connect(function()\n\t\tfinish(1)\n\tend)\n\twatch()\nend\nreturn Main";
    let calm = "local Clock = {}\nClock.start = { Most = 3 }\nreturn Clock";
    let all = found(&[("ReplicatedStorage.Main", main), ("ReplicatedStorage.Clock", calm)]);
    assert_eq!(all, Vec::<String>::new());
}

#[test]
fn folders_that_are_no_services_say_nothing_about_missing_modules() {
    // Files from a disk, where the first folder can have any name.
    let source = "local Config = require(game.ServerStorage.Config)\nConfig.get(1)";
    for folder in ["ServerScriptStorage", "src"] {
        let main = format!("{folder}.Main");
        let all = [("ReplicatedStorage.Config", SET), (main.as_str(), source)];
        assert_eq!(modules(&all), [1, 0, 0], "{folder}");
    }
}

/// A trade that keeps what another script gives back for it, and deletes it later.
fn keeps_and_deletes(gives: &str) -> Vec<String> {
    let chat = format!("local Chat = {{}}\nfunction Chat.open(id)\n{gives}\nend\nfunction Chat.close(trade)\n\ttrade.Channel:Destroy()\nend\nreturn Chat");
    let main = "local Chat = require(script.Parent.Chat)\nscript.Open.OnServerEvent:Connect(function(player, id)\n\tlocal trade = {}\n\tlocal channel = Chat.open(id)\n\ttrade.Channel = channel\n\tChat.close(trade)\nend)";
    found(&[("ServerScriptService.Chat", &chat), (MAIN, main)])
}

#[test]
fn what_another_script_has_just_made_belongs_to_the_game() {
    for gives in [
        "\treturn Instance.new('TextChannel')",
        "\tif id == 1 then\n\t\treturn nil\n\tend\n\tlocal channel = Instance.new('TextChannel')\n\tchannel.Name = id\n\treturn channel",
        "\treturn game.ServerStorage.Channel:Clone()",
        "\treturn if id == 1 then nil else (game.ServerStorage.Channel:Clone())",
        "\tprint(id)",
    ] {
        assert!(keeps_and_deletes(gives).is_empty(), "{gives}: {:?}", keeps_and_deletes(gives));
    }
    for gives in [
        "\treturn workspace.Channels:FindFirstChild(id)",
        "\tif id == 1 then\n\t\treturn Instance.new('TextChannel')\n\tend\n\treturn workspace.Channels:FindFirstChild(id)",
        "\tlocal channel = Instance.new('TextChannel')\n\tchannel = workspace[id]\n\treturn channel",
        "\treturn id",
    ] {
        assert_eq!(keeps_and_deletes(gives).len(), 1, "{gives}: {:?}", keeps_and_deletes(gives));
    }
}

#[test]
fn what_the_script_itself_has_just_made_belongs_to_the_game() {
    let chat = "local Chat = {}\nfunction Chat.close(trade)\n\ttrade.Channel:Destroy()\nend\nreturn Chat";
    let deletes = |value: &str| {
        let main = format!("local Chat = require(script.Parent.Chat)\nscript.Open.OnServerEvent:Connect(function(player, id)\n\tlocal trade = {{}}\n\tlocal channel = {value}\n\ttrade.Channel = channel\n\tChat.close(trade)\nend)");
        found(&[("ServerScriptService.Chat", chat), (MAIN, &main)]).len()
    };
    for (value, wanted) in [
        ("Instance.new('Part', id)", 0),
        ("id:Clone()", 0),
        ("workspace[id].Template:Clone()", 0),
        ("id", 1),
        ("workspace:FindFirstChild(id)", 1),
        ("workspace.Channels[id]", 1),
    ] {
        assert_eq!(deletes(value), wanted, "{value}");
    }
}

#[test]
fn what_one_script_makes_for_another_one_belongs_to_the_game() {
    // The script in the middle keeps it, wherever the scripts are in the game and whichever is read first.
    let bench = |gives: &str| format!("local Bench = {{}}\nfunction Bench.build(id)\n\t{gives}\nend\nreturn Bench");
    let made = bench("local model = Instance.new('Model')\n\tmodel.Name = id\n\treturn model");
    let picked = bench("return workspace.Models[id]");
    for keeps in [
        "local record = { model = Bench.build(id) }",
        "local model = Bench.build(id)\n\tlocal record = { model = model }",
        "local model = Bench.build(id)\n\tPets.drop({ model = model })",
        "local model = Bench.build(id)\n\tPets.wipe(model)",
    ] {
        let pets = format!("local Bench = require(game.ReplicatedStorage.Bench)\nlocal Pets = {{}}\nfunction Pets.create(id)\n\t{keeps}\nend\nfunction Pets.drop(record)\n\trecord.model:Destroy()\nend\nfunction Pets.wipe(thing)\n\tthing:Destroy()\nend\nreturn Pets");
        let main = "local Pets = require(script.Parent.Pets)\nscript.Open.OnServerEvent:Connect(function(player, id)\n\tPets.create(id)\nend)";
        let all =
            |bench| found(&[("ServerScriptService.Pets", &pets), (MAIN, main), ("ReplicatedStorage.Bench", bench)]);
        assert!(all(&made).is_empty(), "{keeps}: {:?}", all(&made));
        // A value that is put away right from the call isn't followed.
        let wanted = usize::from(!keeps.starts_with("local record"));
        assert_eq!(all(&picked).len(), wanted, "{keeps}: {:?}", all(&picked));
    }
}

#[test]
fn a_copy_of_what_a_player_picked_is_still_a_free_item() {
    let pet =
        "local Pets = {}\nfunction Pets.make(name)\n\treturn game.ServerStorage.Pets[name]:Clone()\nend\nreturn Pets";
    for value in ["game.ServerStorage.Pets[name]:Clone()", "Pets.make(name)"] {
        let main = format!("local Pets = require(script.Parent.Pets)\nscript.Get.OnServerEvent:Connect(function(player, name)\n\tlocal item = {value}\n\titem.Parent = player.Backpack\nend)");
        let all = found(&[("ServerScriptService.Pets", pet), (MAIN, &main)]);
        assert_eq!(all, ["free-item ServerScriptService.Main:4"], "{value}");
    }
}
