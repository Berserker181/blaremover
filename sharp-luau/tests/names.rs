//! Names that other things depend on: saved settings, lists of rules that someone turned off, and programs that read
//! our output. `tests/stable-names.json` has them all, and changing one needs a change there on purpose.
//! A name that is gone goes to "retired", and is never used again for something else.

use std::collections::BTreeSet;
use std::process::Command;

use sharp_luau::game::rules::RULES;
use sharp_luau::json::{map, Json};
use sharp_luau::lint;
use sharp_luau::server::Server;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/stable-names.json");
type Names = BTreeSet<String>;

fn saved(kind: &str) -> Names {
    let text = std::fs::read_to_string(FILE).expect("the list");
    let all = Json::parse(&text).expect("JSON");
    let list = all.get(kind).and_then(Json::list).unwrap_or_else(|| panic!("no {kind}"));
    list.iter().map(|name| name.text().expect("a name").to_owned()).collect()
}

fn same(kind: &str, now: Names) {
    let saved_names = saved(kind);
    let gone: Vec<_> = saved_names.difference(&now).collect();
    let new: Vec<_> = now.difference(&saved_names).collect();
    assert!(gone.is_empty() && new.is_empty(), "{kind} in tests/stable-names.json: gone {gone:?}, new {new:?}");
}

/// The names of all fields, also of those inside: "path.line".
fn fields(value: &Json, before: &str, all: &mut Names) {
    match value {
        Json::Map(entries) => {
            for (name, inside) in entries {
                let name = format!("{before}{name}");
                fields(inside, &format!("{name}."), all);
                all.insert(name);
            }
        }
        Json::List(list) => list.iter().for_each(|inside| fields(inside, before, all)),
        _ => {}
    }
}

#[test]
fn rules_keep_their_names() {
    let now: Names = RULES.iter().map(|rule| rule.name.to_owned()).collect();
    assert!(now.is_disjoint(&saved("retired rules")), "a retired name is used again");
    same("rules", now);
    same("lint rules", lint::RULES.iter().map(|(name, _)| (*name).to_owned()).collect());
}

#[test]
fn settings_keep_their_names() {
    let source = include_str!("../../src/Settings.luau");
    let keys = source.split('"').filter(|text| text.starts_with("ChatRuleChecker_")).map(str::to_owned);
    let (_, defaults) = source.split_once("local DEFAULTS = {\n").expect("the settings");
    let (defaults, _) = defaults.split_once("\n}").expect("their end");
    let values = defaults.lines().map(|line| line.trim().split(' ').next().unwrap_or("").to_owned());
    same("settings", keys.chain(values).collect());
}

#[test]
fn the_plugin_gets_the_same_fields() {
    let server = Server::default();
    let ask = |path: &str, body: Json| server.answer(path, &body.to_string(), |_| ()).expect("an answer");
    let started = ask("/start", map([("protocol", 3.into())]));
    let check = started.get("check").expect("a name").clone();
    let script = |id: usize, name: &str, source: &str| {
        map([("id", id.into()), ("name", name.into()), ("path", name.into()), ("source", source.into())])
    };
    let sign = "local S = {}\nfunction S.put(words)\n\tworkspace.Sign.Label.Text = words\nend\nreturn S";
    let say = "local S = require(script.Parent.Sign)\nscript.Say.OnServerEvent:Connect(function(player, words)\n\tS.put(words)\nend)\nscript.Name.OnServerEvent:Connect(function(player, words)\n\tlocal safe = game:GetService(\"TextService\"):FilterStringAsync(words, player.UserId)\n\tprint(safe:GetChatForUserAsync(1))\nend)\nlocal n = nil\nlocal x = n + 1";
    let scripts = Json::List(vec![script(1, "Sign", sign), script(2, "Say", say)]);
    let mut all = Names::new();
    let mut note = |path: &str, answer: &Json| fields(answer, &format!("{path} "), &mut all);
    note("/start", &started);
    note("/scripts", &ask("/scripts", map([("check", check.clone()), ("scripts", scripts)])));
    let item = map([
        ("rule", "text-box".into()),
        ("where", "StarterGui.Box".into()),
        ("object", 1.into()),
        ("note", "a note".into()),
    ]);
    let body = [
        ("check", check.clone()),
        ("numbers", Json::List(vec![])),
        ("items", Json::List(vec![item])),
        ("ways", Json::Bool(true)),
    ];
    note("/check", &ask("/check", map(body)));
    note("/fix", &ask("/fix", map([("check", check), ("findings", Json::List(vec![1.into()]))])));
    same("fields for the plugin", all);
}

#[test]
fn other_programs_get_the_same_fields() {
    let file = std::env::temp_dir().join(format!("crc-names-{}.luau", std::process::id()));
    std::fs::write(&file, "local n = nil\nprint(n.x)\n").expect("a script");
    let out = Command::new(env!("CARGO_BIN_EXE_sharp-luau")).args(["check", "--json"]).arg(&file).output();
    std::fs::remove_file(&file).expect("still there");
    let out = String::from_utf8(out.expect("the program starts").stdout).expect("text");
    let line = Json::parse(out.lines().next().expect("a problem")).expect("JSON");
    // Goes up when a field is renamed, removed, or means something else.
    assert_eq!(line.get("schema").and_then(Json::index), Some(1), "{line}");
    let mut all = Names::new();
    fields(&line, "", &mut all);
    same("fields of check --json", all);
}
