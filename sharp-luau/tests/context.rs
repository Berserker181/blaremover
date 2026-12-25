//! The same text means something else in another kind of script, or in another place. What is expected here follows
//! from where the real Studio runs each kind: see "Which scripts run where" in docs/testing.md.

use sharp_luau::game::side::{Runs, Side};
use sharp_luau::game::{check, Script};

/// The rules that find something in one script, each once and in order of the alphabet.
fn rules(source: &str, runs: Runs) -> String {
    let found = check(&[Script { name: Some("Main"), path: Some("Main"), source, runs }], &[]);
    let mut rules: Vec<_> = found.iter().map(|finding| finding.rule.name).collect();
    rules.sort_unstable();
    rules.dedup();
    rules.join(" ")
}

/// Every kind of script, with the settings that decide where it runs.
fn kinds() -> [(&'static str, Runs); 9] {
    let runs = |class, context, place| Runs::new(class, context, Some(true), Some(place));
    [
        ("nothing known", Runs::default()),
        ("Script", runs("Script", Some("Legacy"), "ServerScriptService")),
        ("Script, Server", runs("Script", Some("Server"), "ReplicatedStorage")),
        ("Script, Client", runs("Script", Some("Client"), "ReplicatedStorage")),
        ("LocalScript", runs("LocalScript", Some("Legacy"), "StarterGui")),
        ("LocalScript in a server place", runs("LocalScript", None, "ServerScriptService")),
        ("module for both", runs("ModuleScript", None, "ReplicatedStorage")),
        ("module of the server", runs("ModuleScript", None, "ServerStorage")),
        ("module of the server, by its service", runs("ModuleScript", None, "ServerScriptService")),
    ]
}

/// Checks one text in every kind of script. `wanted` has the rules for a server, a device, and when it isn't known.
fn same_text(source: &str, [server, client, unknown]: [&str; 3]) {
    for (kind, runs) in kinds() {
        let wanted = match runs.side {
            Side::Server => server,
            Side::Client => client,
            Side::Unknown => unknown,
        };
        assert_eq!(rules(source, runs), wanted, "{kind}:\n{source}");
    }
}

#[test]
fn knows_where_each_kind_of_script_runs() {
    let sides: Vec<_> = kinds().iter().map(|(_, runs)| runs.side).collect();
    use Side::{Client, Server, Unknown};
    assert_eq!(sides, [Unknown, Server, Server, Client, Client, Client, Unknown, Server, Server]);
    // What a later Studio may add gives no answer, instead of a wrong one.
    assert_eq!(Runs::new("Script", Some("Plugin"), None, None), Runs::default());
    assert_eq!(Runs::new("AuroraScript", None, Some(true), Some("Workspace")), Runs::default());
}

#[test]
fn a_message_from_a_player_only_arrives_on_the_server() {
    let give =
        "script.Buy.OnServerEvent:Connect(function(player, amount)\n\tplayer.leaderstats.Cash.Value += amount\nend)";
    same_text(give, ["client-amount", "client-stats", "client-amount"]);
    // LocalPlayer in the text is no proof when it is known where the script runs.
    let mixed = format!("local me = game.Players.LocalPlayer\n{give}");
    assert_eq!(rules(&mixed, Runs::new("Script", None, None, Some("Workspace"))), "client-amount");
}

#[test]
fn a_player_can_only_change_their_own_view_of_the_stats() {
    let own = "local player = game.Players:GetPlayers()[1]\nplayer.leaderstats.Coins.Value = 5";
    same_text(own, ["", "client-stats", ""]);
    let local = "local player = game.Players.LocalPlayer\nplayer.leaderstats.Coins.Value = 5";
    same_text(local, ["", "client-stats", "client-stats"]);
}

#[test]
fn a_script_that_is_switched_off_says_so() {
    let source = "while true do\nend";
    let note = |class, enabled| {
        let runs = Runs::new(class, None, enabled, Some("Workspace"));
        let found = check(&[Script { name: Some("Main"), path: Some("Main"), source, runs }], &[]);
        // The problem itself stays: something can switch the script on.
        assert_eq!(found.len(), 1);
        found[0].note.clone().unwrap_or_default()
    };
    assert!(note("Script", Some(false)).contains("switched off"));
    assert!(note("LocalScript", Some(false)).contains("switched off"));
    // A module has no switch, and a missing answer is no "off".
    for (class, enabled) in [("Script", Some(true)), ("Script", None), ("ModuleScript", Some(false))] {
        assert_eq!(note(class, enabled), "", "{class} {enabled:?}");
    }
    let runs = Runs::new("Script", None, Some(false), Some("Workspace"));
    let broken = check(&[Script { name: None, path: None, source: "if x then", runs }], &[]).remove(0);
    let note = broken.note.expect("a note");
    assert!(note.contains("switched off") && note.len() > 100, "the mistake is told too: {note}");
}
