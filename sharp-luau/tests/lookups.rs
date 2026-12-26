//! The fixed ways to things in the game that a script writes. The plugin looks whether they lead anywhere.

use std::sync::Arc;

use sharp_luau::lookups::{read, Lookups};

/// The line and the way of each place, as in "2 workspace.Door:Handle", where ":" is only for children.
fn ways(source: &str) -> Vec<String> {
    let tell = |sources: &[&str]| -> Vec<String> {
        let scripts: Vec<(usize, Arc<str>)> = sources.iter().map(|source| Arc::from(*source)).enumerate().collect();
        let asked = Lookups::default().ask(&scripts, &Arc::default());
        asked.iter().filter(|asked| asked.script == 0).map(|asked| format!("{} {}", asked.line, asked.way)).collect()
    };
    let alone = tell(&[source]);
    assert_eq!(alone, tell(&[source, "print('hello')"]));
    alone
}

#[test]
fn a_way_that_is_written_down_is_asked_for_once() {
    for (source, wanted) in [
        ("workspace.Door.Handel.Transparency = 1", "1 game.Workspace.Door.Handel.Transparency"),
        ("print(game.Workspace.Door.Handel)", "1 game.Workspace.Door.Handel"),
        ("game:GetService('Lighting').Sky:Destroy()", "1 game.Lighting.Sky"),
        (
            "local remotes = game:GetService('ReplicatedStorage'):WaitForChild('Remotes')",
            "1 game.ReplicatedStorage:Remotes",
        ),
        ("workspace['Red Door'].Handle:Destroy()", "1 game.Workspace.Red Door.Handle"),
        ("script.Parent.Click.MouseClick:Connect(print)", "1 script.Parent.Click.MouseClick"),
        ("require(script.Parent.Shop)", "1 script.Parent.Shop"),
        ("local NAME = 'Do' .. 'or'\nprint(workspace[NAME])", "2 game.Workspace.Door"),
        ("local NAME = 'Door'\nprint(workspace:WaitForChild(NAME))", "2 game.Workspace:Door"),
        ("workspace:FindFirstChild('Door').Handle:Destroy()", "1 game.Workspace:Door.Handle"),
    ] {
        assert_eq!(ways(source), [wanted], "{source}");
    }
}

#[test]
fn the_same_way_is_asked_for_once_in_each_script() {
    let twice = "workspace.Door.Handel:Destroy()\nworkspace.Door.Handel:Destroy()\nworkspace.Door:Destroy()";
    assert_eq!(ways(twice), ["1 game.Workspace.Door.Handel", "3 game.Workspace.Door"]);
    // The name after it can be missing, so the rest is the same.
    let made = "make('Handel')\nworkspace.Door.Handel:Destroy()\nworkspace.Door:Destroy()";
    assert_eq!(ways(made), ["2 game.Workspace.Door"]);
    // One asks for the whole way, and the other only for what comes after the variable.
    let apart = "local door = workspace.Door\ndoor.Handel:Destroy()\nworkspace.Door.Handel:Destroy()";
    assert_eq!(ways(apart).len(), 3);
    let scripts: Vec<(usize, Arc<str>)> = vec![(0, twice.into()), (1, twice.into())];
    assert_eq!(Lookups::default().ask(&scripts, &Arc::default()).len(), 4);
}

#[test]
fn over_a_name_for_a_part_of_it_only_the_new_part_is_asked_for() {
    let source = "local door = workspace.Door\nlocal handle = door.Handle\nhandle.Transparency = 1";
    let all = read(source);
    let own: Vec<(usize, usize)> = all.paths.iter().map(|path| (path.steps.len(), path.before)).collect();
    // Workspace.Door, then .Handle, then .Transparency.
    assert_eq!(own, [(2, 1), (3, 2), (4, 3)]);
}

#[test]
fn what_may_be_missing_is_not_asked_for() {
    for source in [
        "local door = workspace:FindFirstChild('Door')\nif door then print(1) end",
        "local door = workspace:WaitForChild('Door', 5)",
        "if workspace:FindFirstChild('Door') then workspace.Door:Destroy() end",
        "pcall(function() workspace.Door:Destroy() end)",
        "print(workspace[name], workspace[script.Kind.Value])",
        "print(door.Handle, game.Players.LocalPlayer)",
        "local part = Instance.new('Part')\npart.Name = 'Door'\npart.Parent = workspace\nworkspace.Door:Destroy()",
        "local NAME = 'Door'\npart.Name = NAME\nprint(workspace[NAME])",
        "make('Part', { Name = 'Door' })\nworkspace.Door:Destroy()",
        "for i = 1, 3 do local part = template:Clone() part.Name = 'Door' .. i end\nworkspace.Door2:Destroy()",
        "for i = 1, 3 do local part = template:Clone() part.Name = `Door{i}` end\nworkspace.Door2:Destroy()",
    ] {
        let found = ways(source);
        assert!(found.iter().all(|way| !way.contains("Door") && !way.contains("LocalPlayer")), "{source}: {found:?}");
    }
}

#[test]
fn another_script_that_makes_the_name_counts() {
    let mut lookups = Lookups::default();
    let uses: Arc<str> = "workspace.Map.Door:Destroy()".into();
    let mut ask = |other: &str| -> Vec<String> {
        lookups
            .ask(&[(3, uses.clone()), (7, other.into())], &Arc::default())
            .iter()
            .map(|asked| asked.way.clone())
            .collect()
    };
    assert_eq!(ask("print(1)"), ["game.Workspace.Map.Door"]);
    // The part before it can still be wrong.
    assert_eq!(ask("part.Name = 'Door'"), ["game.Workspace.Map"]);
    assert_eq!(ask("map.Name = 'Map'"), Vec::<String>::new());
    // The name in another way doesn't make anything.
    assert_eq!(ask("print(folder:WaitForChild('Door'))"), ["game.Workspace.Map.Door"]);
}

#[test]
fn a_script_with_a_mistake_asks_nothing() {
    assert!(ways("print(workspace.Door").is_empty());
}
