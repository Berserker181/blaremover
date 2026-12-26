//! Counts the work of a check instead of its time: the numbers are the same on every computer and in every run.
//! This is the only test in this file, because the counters belong to the whole program.

use sharp_luau::game::{check, check_fixes, work, Script};

/// Twenty modules in a chain, and a remote that reaches a sign through all of them.
fn game() -> Vec<(String, String)> {
    let mut game = Vec::new();
    for number in 1..=20 {
        let body = if number == 20 {
            "function M.pass(player, words)\n\tworkspace.Sign.Gui.Label.Text = words\nend\n".to_owned()
        } else {
            let next = number + 1;
            format!(
                "local Next = require(script.Parent.Part{next})\nfunction M.pass(player, words)\n\tNext.pass(player, words)\nend\n"
            )
        };
        game.push((format!("Part{number}"), format!("local M = {{}}\n{body}return M\n")));
    }
    let remote = "local First = require(script.Parent.Part1)
script.Say.OnServerEvent:Connect(function(player, words)
	First.pass(player, words)
end)
script.Reward.OnServerEvent:Connect(function(player, amount)
	player.leaderstats.Coins.Value += amount
end)
local COOLDOWN = 5
local lastTime = {}
script.Say.OnServerEvent:Connect(function(player, words)
	if lastTime[player] and os.clock() - lastTime[player] < COOLDOWN then return end
	lastTime[player] = os.clock()
	local safe = game:GetService(\"TextService\"):FilterStringAsync(words, player.UserId)
	workspace.Sign.Gui.Label.Text = safe:GetNonChatStringForBroadcastAsync()
end)
";
    game.push(("Remote".to_owned(), remote.to_owned()));
    game
}

/// If these numbers go up, a check became slower for every game. If that is on purpose, or if they go down, change
/// them here.
#[test]
fn a_check_does_exactly_this_much_work() {
    let game = game();
    let scripts: Vec<Script> = game
        .iter()
        .map(|(name, source)| Script { name: Some(name), path: Some(name), source, ..Script::default() })
        .collect();
    work::take();
    let found = check(&scripts, &[]);
    let whole = work::take();
    check(&scripts, &[]);
    assert_eq!(whole, work::take(), "the same check again");
    assert_eq!(whole, work::Work { scripts: 21, functions: 88, steps: 523 }, "a check of 21 scripts");

    let fixable: Vec<_> = found.iter().filter(|finding| !finding.edits.is_empty()).collect();
    let rules: Vec<_> = found.iter().map(|finding| finding.rule.name).collect();
    assert_eq!(fixable.len(), 1, "{rules:?}");
    check_fixes(&scripts, &[], &fixable[..1]);
    assert_eq!(work::take(), work::Work { scripts: 21, functions: 52, steps: 716 }, "trying one fix");
}
