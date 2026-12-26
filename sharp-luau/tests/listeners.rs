//! Which remotes a listener can hear when its script doesn't say their names. It is quiet about these, and about no others.

use sharp_luau::game::{check, Script};

const CLIENT: &str = "local RS = game:GetService('ReplicatedStorage')\nlocal Shop = RS:WaitForChild('Shop')\nShop.Buy:FireServer(1)\nRS.Pets.Feed:FireServer(1)";

/// The lines of the client that send something that nobody hears.
fn unheard(client: &str, server: &str) -> Vec<u32> {
    let script = |path: &'static str, source| Script {
        name: path.rsplit('.').next(),
        path: Some(path),
        source,
        ..Script::default()
    };
    let scripts =
        [script("StarterPlayer.StarterPlayerScripts.Client", client), script("ServerScriptService.Server", server)];
    let all = check(&scripts, &[]);
    all.iter().filter(|found| found.rule.name == "unheard-remote").map(|found| found.place.line).collect()
}

fn listens(remote: &str) -> String {
    format!("local RS = game:GetService('ReplicatedStorage')\n{remote}\nremote.OnServerEvent:Connect(function(player, value)\n\tprint(value)\nend)")
}

#[test]
fn without_a_listener_both_are_unheard() {
    assert_eq!(unheard(CLIENT, "print('hello')"), [3, 4]);
}

#[test]
fn a_loop_over_a_folder_hears_what_is_in_it() {
    let each = |all: &str| {
        format!("local RS = game:GetService('ReplicatedStorage')\nlocal folder = RS.Shop\nfor _, remote in {all} do\n\tremote.OnServerEvent:Connect(print)\nend")
    };
    for all in [
        "RS.Shop:GetChildren()",
        "pairs(RS.Shop:GetChildren())",
        "ipairs(folder:GetDescendants())",
        "RS:WaitForChild('Shop'):GetChildren()",
    ] {
        assert_eq!(unheard(CLIENT, &each(all)), [4], "{all}");
    }
    // All of them are in there.
    assert!(unheard(CLIENT, &each("RS:GetDescendants()")).is_empty());
    // Nobody knows where these are.
    for all in ["CollectionService:GetTagged('Remote')", "pairs(remotes)", "find():GetChildren()"] {
        assert!(unheard(CLIENT, &each(all)).is_empty(), "{all}");
    }
}

#[test]
fn a_name_that_is_worked_out_can_only_be_in_its_folder() {
    for remote in [
        "RS.Shop[script.Kind.Value]",
        "RS.Shop:WaitForChild(script.Kind.Value)",
        "RS.Shop:FindFirstChild(tostring(kind))",
    ] {
        assert_eq!(unheard(CLIENT, &listens(&format!("local remote = {remote}"))), [4], "{remote}");
    }
    assert!(unheard(CLIENT, &listens("local remote = getRemote(kind)")).is_empty());
}

#[test]
fn a_remote_that_the_script_makes_has_the_name_that_it_gets() {
    let made = "local remote = Instance.new('RemoteEvent')";
    assert_eq!(unheard(CLIENT, &listens(made)), [3, 4]);
    assert_eq!(unheard(CLIENT, &listens(&format!("{made}\nremote.Name = 'Other'"))), [3, 4]);
    assert_eq!(unheard(CLIENT, &listens(&format!("{made}\nremote.Name = 'Buy'"))), [4]);
    assert!(unheard(CLIENT, &listens(&format!("{made}\nremote.Name = script.Kind.Value"))).is_empty());
    // It is there already, or it is made.
    let either = "local remote = RS.Shop:FindFirstChild(script.Kind.Value)\nif not remote then\n\tremote = Instance.new('RemoteEvent')\nend";
    assert_eq!(unheard(CLIENT, &listens(either)), [4]);
}

#[test]
fn a_helper_hears_what_it_is_given() {
    let helper = "local RS = game:GetService('ReplicatedStorage')\nlocal function listen(remote, work)\n\tremote.OnServerEvent:Connect(work)\nend\n";
    assert_eq!(unheard(CLIENT, &format!("{helper}listen(RS.Shop.Buy, print)")), [4]);
    assert_eq!(
        unheard(CLIENT, &format!("{helper}for _, one in RS.Pets:GetChildren() do\n\tlisten(one, print)\nend")),
        [3]
    );
    // Anybody can call it with anything.
    assert!(unheard(CLIENT, &format!("{helper}return listen")).is_empty());
    assert!(unheard(
        CLIENT,
        "local M = {}\nfunction M.listen(remote)\n\tremote.OnServerEvent:Connect(print)\nend\nreturn M"
    )
    .is_empty());
}

#[test]
fn a_message_from_an_unknown_place_can_be_heard_by_any_loop() {
    let client = "local folder = script.Folder.Value\nfolder.Feed:FireServer(1)";
    assert_eq!(unheard(client, "print('hello')"), [2]);
    let server =
        "for _, remote in game.ReplicatedStorage.Shop:GetChildren() do\n\tremote.OnServerEvent:Connect(print)\nend";
    assert!(unheard(client, server).is_empty());
}
