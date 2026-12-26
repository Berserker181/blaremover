//! A type that another script exports, such as `Shop.Item`, means what that script says.

use sharp_luau::game::{check, Script};

/// The rules of what is found, with the full name and the text of each script.
fn found(all: &[(&str, &str)]) -> Vec<&'static str> {
    let script =
        |&(path, source)| Script { name: str::rsplit(path, '.').next(), path: Some(path), source, ..Script::default() };
    let scripts: Vec<Script> = all.iter().map(script).collect();
    check(&scripts, &[]).iter().map(|one| one.rule.name).collect()
}

/// A sign shows what a player sent. The type of that is in another script.
fn sign(note: &str) -> String {
    format!(
        "local Types = require(script.Parent.Types)\nscript.Say.OnServerEvent:Connect(function(player, given: {note})\n\tworkspace.Sign.Label.Text = given\nend)"
    )
}
fn shown(note: &str, types: &str) -> bool {
    let all = found(&[("ServerScriptService.Main", &sign(note)), ("ServerScriptService.Types", types)]);
    assert!(all.iter().all(|rule| *rule == "unfiltered-text"), "{all:?}");
    !all.is_empty()
}

#[test]
fn a_type_of_another_script_means_what_that_script_says() {
    assert!(shown("any", "return {}"), "the check itself");
    assert!(!shown("number", "return {}"));
    assert!(!shown("Types.Amount", "export type Amount = number\nreturn {}"));
    assert!(!shown("Types.Amount?", "export type Amount = number\nreturn {}"));
    assert!(!shown("Types.Amount", "type Count = number\nexport type Amount = Count?\nreturn {}"));
    assert!(!shown("Types.Buyer", "export type Buyer = Player\nreturn {}"));
    assert!(shown("Types.Words", "export type Words = string\nreturn {}"));
}

#[test]
fn a_type_that_nobody_knows_is_still_anything() {
    for types in [
        "return {}",
        "export type Other = number\nreturn {}",
        "type Amount = number\nreturn {}", // It isn't exported.
        "export type Amount = {Value: number}\nreturn {}",
        "export type Amount = number | string\nreturn {}",
        "export type Amount<T> = T\nreturn {}",
        "export type Amount = Gone.Amount\nreturn {}",
    ] {
        assert!(shown("Types.Amount", types), "{types}");
    }
    let main = sign("Types.Amount");
    assert_eq!(found(&[("ServerScriptService.Main", &main)]), ["unfiltered-text"], "no such script");
    let types = "export type Amount = number\nreturn {}";
    let elsewhere = [("ServerScriptService.Main", &*main), ("ServerScriptService.Old.Types", types)];
    assert_eq!(found(&elsewhere), ["unfiltered-text"], "another script with that name");
}

#[test]
fn a_type_is_followed_through_several_scripts() {
    let list = "local Real = require(script.Parent.Real)\nexport type Amount = Real.Count\nreturn {}";
    let main = sign("Types.Amount");
    let all = |real| found(&[("Workspace.Main", &main), ("Workspace.Types", list), ("Workspace.Real", real)]);
    assert!(all("export type Count = number\nreturn {}").is_empty());
    assert_eq!(all("export type Count = string\nreturn {}"), ["unfiltered-text"]);
    // In a circle.
    let circle = "local Types = require(script.Parent.Types)\nexport type Count = Types.Amount\nreturn {}";
    assert!(all(circle).contains(&"unfiltered-text"));
}

#[test]
fn a_function_of_another_script_with_such_a_type_counts_too() {
    let main = "local Signs = require(script.Parent.Signs)\nscript.Say.OnServerEvent:Connect(function(player, given)\n\tSigns.write(given)\nend)";
    let signs = "local Types = require(script.Parent.Types)\nlocal Signs = {}\nfunction Signs.write(given: Types.Amount)\n\tworkspace.Sign.Label.Text = given\nend\nreturn Signs";
    let all = |types| found(&[("Workspace.Main", main), ("Workspace.Signs", signs), ("Workspace.Types", types)]);
    assert_eq!(all("export type Amount = any\nreturn {}"), ["unfiltered-text"]);
    assert_eq!(all("export type Amount = {}\nreturn {}"), ["unfiltered-text"]);
    assert!(all("export type Amount = number\nreturn {}").is_empty());
}

#[test]
fn the_messages_of_the_chat_are_known_by_a_type_of_another_script() {
    let main = "local Types = require(script.Parent.Types)\nreturn function(given: Types.Said)\n\tif given.Text == \"hi\" then print(1) end\nend";
    let own = "return function(given: TextChatMessage)\n\tif given.Text == \"hi\" then print(1) end\nend";
    let place = "ReplicatedStorage.Main";
    let types = ("ReplicatedStorage.Types", "export type Said = TextChatMessage\nreturn {}");
    assert_eq!(found(&[(place, main), types]), found(&[(place, own), types]));
}
