//! Putting the plugin into Studio's folder.

use std::fs;
use std::path::PathBuf;

use sharp_luau::studio::{install, Installed};

const PLUGIN: &str = include_str!("../../dist/ChatRuleChecker.rbxmx");

/// An empty place for one test.
fn folder(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("studio").join(name);
    let _ = fs::remove_dir_all(&folder);
    folder
}

fn names(folder: &PathBuf) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .expect("the folder")
        .map(|entry| entry.expect("a file").file_name().into_string().expect("a plain name"))
        .collect();
    names.sort();
    names
}

#[test]
fn installs_once_and_updates() {
    let folder = folder("installs").join("Plugins");
    assert_eq!(install(&folder).expect("new"), (Installed::New, vec![]));
    assert_eq!(install(&folder).expect("again"), (Installed::Already, vec![]));
    let file = folder.join("ChatRuleChecker.rbxmx");
    fs::write(&file, "an older version").expect("writes");
    assert_eq!(install(&folder).expect("update"), (Installed::Updated, vec![]));
    assert_eq!(fs::read_to_string(&file).expect("the plugin"), PLUGIN);
    assert_eq!(names(&folder), ["ChatRuleChecker.rbxmx"]);
}

#[test]
fn sets_only_its_own_copies_aside() {
    let folder = folder("copies");
    fs::create_dir_all(&folder).expect("a folder");
    let write = |name: &str, text: &str| fs::write(folder.join(name), text).expect("writes");
    write("ChatRuleChecker (1).rbxmx", PLUGIN);
    write("ChatRuleChecker (1).rbxmx.old", "from an earlier time");
    write("ChatRuleChecker.lua", "--!optimize 2\n-- Chat Rule Checker. Free and open source (MIT).");
    write("ChatRuleCheckerNotes.lua", "print('mine')");
    write("OtherPlugin.rbxmx", PLUGIN);
    let (installed, mut aside) = install(&folder).expect("installs");
    aside.sort();
    assert_eq!(installed, Installed::New);
    assert_eq!(aside, [folder.join("ChatRuleChecker (1).rbxmx.old2"), folder.join("ChatRuleChecker.lua.old")]);
    assert_eq!(
        names(&folder),
        [
            "ChatRuleChecker (1).rbxmx.old",
            "ChatRuleChecker (1).rbxmx.old2",
            "ChatRuleChecker.lua.old",
            "ChatRuleChecker.rbxmx",
            "ChatRuleCheckerNotes.lua",
            "OtherPlugin.rbxmx",
        ]
    );
}

#[test]
fn says_when_it_cannot() {
    let folder = folder("cannot");
    fs::create_dir_all(folder.parent().expect("a parent")).expect("a folder");
    fs::write(&folder, "a file, not a folder").expect("writes");
    assert!(install(&folder).is_err());
    fs::remove_file(&folder).expect("removes");
}
