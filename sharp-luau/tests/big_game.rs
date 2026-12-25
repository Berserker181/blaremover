//! A made-up game with 2,000 scripts and five problems buried in it.

use std::time::{Duration, Instant};

use sharp_luau::game::{check, Script};

fn module(number: usize) -> String {
    let (name, other) = (format!("Module{number}"), number + 1);
    let mut text = format!(
        "local {name} = {{}}\nlocal Other = require(script.Parent.Module{other})\n\
         local Players = game:GetService(\"Players\")\nlocal PRICES, buy = {{}}, script.Buy{number}\n"
    );
    for step in 1..=12 {
        text += &format!(
            "function {name}.step{step}(player, value)
	local total = if value > {step} then value * 2 else 0
	for index, item in ipairs(player.Backpack:GetChildren()) do
		if item.Name == \"Tool{step}\" and total < 100 then
			total += index
		elseif item:IsA(\"Folder\") then
			Other.step{step}(player, total)
		end
	end
	return {{ total = total, name = \"step{step}\" }}
end
"
        );
    }
    text + &format!(
        "buy.OnServerEvent:Connect(function(player, id)\n\t{name}.step1(player, PRICES[id])\nend)\nreturn {name}"
    )
}

#[test]
fn finds_five_buried_problems() {
    let mut scripts: Vec<(String, String)> = (1..=1994).map(|n| (format!("Module{n}"), module(n))).collect();
    let mut bury = |at: usize, name: &str, source: String| scripts.insert(at, (name.into(), source));
    bury(
        99,
        "SignWriter",
        "local S = {}\nfunction S.put(sign, words)\n\tsign.Gui.Label.Text = words\nend\nreturn S".into(),
    );
    bury(
        899,
        "SignRelay",
        "local Writer = require(script.Parent.SignWriter)\nlocal R = {}\nfunction R.send(sign, words)\n\tWriter.put(sign, words)\nend\nreturn R".into(),
    );
    bury(
        1699,
        "SignRemote",
        "local Relay = require(script.Parent.SignRelay)\nscript.Say.OnServerEvent:Connect(function(player, message)\n\tRelay.send(workspace.Sign, message)\nend)".into(),
    );
    bury(499, "Physics", module(500) + &" ".repeat(300) + "require(9876543210)");
    bury(
        1299,
        "Rewards",
        module(1300).replace(
            "return Module1300",
            "script.Reward.OnServerEvent:Connect(function(player, reward)\n\tplayer.leaderstats.Coins.Value += reward\nend)\nreturn Module1300",
        ),
    );
    bury(
        49,
        "Spinner",
        "local part = script.Parent\nwhile true do\n\tpart.CFrame *= CFrame.Angles(0, 1, 0)\nend".into(),
    );
    let game: Vec<Script> = scripts
        .iter()
        .map(|(name, source)| Script { name: Some(name), path: Some(name), source, ..Script::default() })
        .collect();

    let started = Instant::now();
    let found = check(&game, &[]);
    let took = started.elapsed();
    let lines: usize = game.iter().map(|script| script.source.lines().count()).sum();
    println!("{} scripts with {lines} lines took {took:.2?}", game.len());

    let mut shown: Vec<_> =
        found.iter().map(|finding| format!("{}:{}", scripts[finding.place.script].0, finding.rule.name)).collect();
    shown.sort_unstable();
    let wanted = [
        "Physics:hidden-code",
        "Physics:off-screen-code",
        "Rewards:client-amount",
        "SignRemote:unfiltered-text",
        "Spinner:freezing-loop",
    ];
    assert_eq!(shown, wanted);

    // One enormous script must not take long either.
    let huge: String = (1..=60).map(|n| module(n).replace(&format!("return Module{n}"), "\n")).collect();
    let started = Instant::now();
    check(&[Script { name: Some("Huge"), path: None, source: &huge, ..Script::default() }], &[]);
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
}

/// In real games, thousands of functions have the same few names.
#[test]
fn shared_names_do_not_slow_it_down() {
    let class = |n: usize| {
        format!(
            "local Class{n} = {{}}\nfunction Class{n}.new(a)\n\tlocal self = make(a)\n\tself.maid = first.new(a)\n\tself.list = \
             second.new(a)\n\treturn self\nend\nfunction Class{n}:update(a)\n\tthing:update(a)\n\tother:destroy(a)\nend\n\
             function Class{n}:destroy(a)\n\tthing:destroy(a)\n\tpart.new(a):update(a)\nend\nreturn Class{n}"
        )
    };
    let scripts: Vec<(String, String)> = (0..3000).map(|n| (format!("Class{n}"), class(n))).collect();
    let game: Vec<Script> = scripts
        .iter()
        .map(|(name, source)| Script { name: Some(name), path: Some(name), source, ..Script::default() })
        .collect();
    let started = Instant::now();
    check(&game, &[]);
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
}

/// Each line uses the value twice, as code that mixes numbers or texts does. What is known about it must not double.
#[test]
fn a_value_that_is_used_twice_in_each_line_does_not_double() {
    let lines = "\tvalue = mix(value) .. value .. mix(value)\n".repeat(200);
    let source =
        format!("script.Say.OnServerEvent:Connect(function(player, value)\n{lines}\tworkspace.Sign.Text = value\nend)");
    let started = Instant::now();
    let found = check(&[Script { name: Some("Mix"), path: Some("Mix"), source: &source, ..Script::default() }], &[]);
    assert!(found.iter().any(|finding| finding.rule.name == "unfiltered-text"), "it still follows the value");
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
}
