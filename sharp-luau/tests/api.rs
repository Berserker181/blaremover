//! What Roblox's own lists say about a value: these are errors, because the game goes by the same lists.

use std::collections::HashSet;

use sharp_luau::lint::{check, errors_in};
use sharp_luau::parser::parse;

const DATA: &str = include_str!("../data/roblox.txt");

/// Each has exactly one error. The code, and a part of the message.
const FAILS: &[(&str, &str)] = &[
    // Asked for nil, so it doesn't matter what else it could be.
    (
        "game:GetService('Players').PlayerAdded:Connect(function(p) local s = p:FindFirstChild('s') if s == nil then s.Name = 's' end end)",
        "'s' is always nil here",
    ),
    ("local s = workspace:FindFirstChildOfClass('Folder') if s == nil then s.Name = 's' end", "'s' is always nil here"),
    ("local s = workspace:FindFirstChildWhichIsA('Folder') if s == nil then s.Name = 's' end", "'s' is always nil here"),
    ("local s = workspace.PrimaryPart if s == nil then s.Name = 's' end", "'s' is always nil here"),
    // What a method gives back.
    ("for _, p in game:GetService('Players'):GetPlayers() do p:Kik() end", "did you mean 'Kick'"),
    ("for _, p in ipairs(game:GetService('Players'):GetPlayers()) do p:Kik() end", "did you mean 'Kick'"),
    ("for _, p in pairs(game:GetService('Players'):GetPlayers()) do p:Kik() end", "did you mean 'Kick'"),
    ("game:GetService('Players'):GetPlayers()[1]:Kik()", "did you mean 'Kick'"),
    ("print(game:GetService('Players'):GetPlayers() + 1)", "This is a table, and calculating with it fails"),
    ("for _, one in workspace:GetChildren() do one:Destory() end", "did you mean 'Destroy'"),
    ("for _, one in workspace:GetChildren() do if one:IsA('Model') then one:PivotToo() end end", "'PivotTo'"),
    ("print(workspace:Raycast(shared.a, shared.b).Instanc)", ""),
    // A service, also without GetService.
    ("for _, p in game.Players:GetPlayers() do p:Kik() end", "did you mean 'Kick'"),
    ("local p = game.Players:GetPlayers()[1] p:Kik()", "did you mean 'Kick'"),
    ("game.Players.PlayerAdded:Connect(function(player) player:Kik() end)", "did you mean 'Kick'"),
    // What a property is.
    ("print('Anchored: ' .. Instance.new('Part').Anchored)", "Joining a boolean to text fails"),
    ("print(Instance.new('Part').Transparency > 'half')", "Comparing the size of a number and a string"),
    ("print(Instance.new('Part').Transparency.Value)", "This is a number, so getting 'Value'"),
    ("Instance.new('BoolValue').Value()", "This is a boolean, and calling it fails"),
    // What an event gives.
    ("game:GetService('Players').PlayerAdded:Connect(function(player) player:Kik() end)", "did you mean 'Kick'"),
    ("game:GetService('Players').PlayerRemoving:Once(function(player) player:Kik() end)", "did you mean 'Kick'"),
    ("Instance.new('Part').Touched:Connect(function(hit) hit.Position() end)", "This is a Vector3, and calling"),
    (
        "Instance.new('RemoteEvent').OnServerEvent:Connect(function(player, what) player:Kik(what) end)",
        "did you mean 'Kick'",
    ),
];

/// Nothing is found in these, not even a hint.
const SILENT: &[&str] = &[
    // Things that Roblox's documentation leaves out, but the list from Studio has.
    "print(Enum.EasingStyle.Bezier, Enum.PartType.Capsule)",
    "return function() local a = Instance.new('AirController') print(a.LinearImpulse) a.LinearImpulse = Vector3.zero end",
    "print(Instance.new('Path3D'))",
    // But nobody means those things by a name of their own.
    "return function(tween) return tween:GetClock() end",
    // An item of an enum has this too.
    "for _, key in Enum.KeyCode:GetEnumItems() do print(key:IsA('KeyCode')) end",
    "return function(key) return key:IsA('KeyCode') end",
    // Names that still work.
    "print(Workspace, ElapsedTime)",
    // A child can have any name, and be anything.
    "for _, one in workspace:GetChildren() do print(one.Settings.Value) end",
    "for _, one in workspace:GetChildren() do one.Value = 5 one:Play() end",
    // Nobody knows what is in the variable then.
    "for _, p in game:GetService('Players'):GetPlayers() do p = shared.x p:Kik() end",
    "game:GetService('Players').PlayerAdded:Connect(function(player) player = shared.x player:Kik() end)",
    "Instance.new('RemoteEvent').OnServerEvent:Connect(function(player, what) print(player, what:Kik()) end)",
    // Another event of that name.
    "return function(own) own.PlayerAdded:Connect(function(player) player:Kik() end) end",
    // Names of the game's own are no services.
    "print(game.Shop:Open(), workspace.Players:Open(), shared.game.Players:Open())",
    // It can be nil.
    "print(workspace:FindFirstChild('Door') == nil, Instance.new('ObjectValue').Value == nil)",
    "print(#game:GetService('Players'):GetPlayers() > 3)",
];

#[test]
fn finds_what_fails() {
    let mut wrong = Vec::new();
    for (code, message) in FAILS {
        let found = errors_in(code.as_bytes(), &parse(code.as_bytes()));
        if found.len() != 1 || !found[0].message.contains(message) {
            wrong.push(format!("{code}\n{found:#?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn stays_silent() {
    let mut wrong = Vec::new();
    for code in SILENT {
        let mut found = check(code.as_bytes());
        found.retain(|one| one.rule != "DeprecatedGlobal");
        if !found.is_empty() {
            wrong.push(format!("{code}\n{found:#?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Each type that the data names has a line of its own, and what the program goes by is still there. A new version of
/// Roblox can change that.
#[test]
fn the_data_is_whole() {
    let lines: Vec<Vec<&str>> =
        DATA.lines().filter(|line| !line.starts_with('#')).map(|l| l.split(' ').collect()).collect();
    let all = |kinds: &str| -> HashSet<&str> {
        lines.iter().filter(|line| kinds.contains(line[0])).map(|line| line[1].split('!').next().unwrap()).collect()
    };
    let (types, enums, classes) = (all("DC"), all("E"), all("C"));
    let mut wrong = Vec::new();
    for line in lines.iter().filter(|line| "DC".contains(line[0])) {
        let is_class = line[0] == "C";
        if is_class && line[2] != "-" && !classes.contains(line[2]) {
            wrong.push(format!("{} comes from {}", line[1], line[2]));
        }
        let mut names = HashSet::new();
        for member in &line[if is_class { 4 } else { 2 }..] {
            let member = member.split('!').next().unwrap();
            let (name, given) = member.split_once('=').unwrap_or((member, ""));
            if !":.^~&".contains(&name[..1]) || !names.insert(&name[1..]) {
                wrong.push(format!("{}{name}", line[1]));
            }
            for one in given.split(',').filter(|one| !one.is_empty()) {
                let one = one.trim_end_matches('?').trim_start_matches('{').trim_end_matches('}');
                let is_known = match one.strip_prefix("Enum.") {
                    Some(name) => enums.contains(name),
                    None => types.contains(one) || ["number", "string", "boolean"].contains(&one),
                };
                if !is_known {
                    wrong.push(format!("{}{member}", line[1]));
                }
            }
        }
    }
    let needed = ["DataModel", "Workspace", "LuaSourceContainer", "Plugin", "Enums", "Enum", "EnumItem", "Instance"];
    let assigned = ["Vector3", "Vector2", "CFrame", "Color3", "BrickColor", "UDim2", "UDim", "Rect"];
    let named = ["RBXScriptSignal", "RBXScriptConnection", "Model", "BasePart", "Player", "Humanoid"];
    wrong.extend(
        needed.iter().chain(&assigned).chain(&named).filter(|name| !types.contains(**name)).map(|n| n.to_string()),
    );
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(DATA.starts_with("# The names of Roblox's API, version 0."), "the version is in the first line");
}
