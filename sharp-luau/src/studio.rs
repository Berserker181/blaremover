//! Puts the plugin into Roblox Studio, so that there is only one thing to download.
//!
//! Studio loads every plugin file in one folder when it starts. This writes the plugin there, and sets copies
//! that someone put there by hand aside, because each of them would add another button.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// The finished plugin. `node build.mjs` makes it, and has to run before this program is built.
const PLUGIN: &[u8] = include_bytes!("../../dist/ChatRuleChecker.rbxmx");
const FILE: &str = "ChatRuleChecker.rbxmx";
/// In the first line of every version of the plugin.
const MARK: &[u8] = b"-- Chat Rule Checker. Free and open source";

#[derive(Debug, PartialEq, Eq)]
pub enum Installed {
    New,
    Updated,
    /// Nothing had to change.
    Already,
}

/// Where Studio looks for plugins, or nothing if Studio was never on this computer.
#[must_use]
pub fn plugins_folder() -> Option<PathBuf> {
    let (variable, roblox) = if cfg!(windows) {
        ("LOCALAPPDATA", "Roblox")
    } else if cfg!(target_os = "macos") {
        ("HOME", "Documents/Roblox")
    } else {
        return None;
    };
    let roblox = PathBuf::from(std::env::var_os(variable)?).join(roblox);
    roblox.is_dir().then(|| roblox.join("Plugins"))
}

/// Puts this version of the plugin into the folder. Also gives the new names of copies that were set aside.
///
/// # Errors
/// If the folder can't be read or written.
pub fn install(folder: &Path) -> io::Result<(Installed, Vec<PathBuf>)> {
    fs::create_dir_all(folder)?;
    let file = folder.join(FILE);
    let installed = match fs::read(&file) {
        Ok(old) if old == PLUGIN => Installed::Already,
        Ok(_) => Installed::Updated,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Installed::New,
        Err(error) => return Err(error),
    };
    if installed != Installed::Already {
        // Studio may be reading the folder, and must not find half a plugin.
        let unfinished = folder.join("ChatRuleChecker.unfinished");
        fs::write(&unfinished, PLUGIN)?;
        fs::rename(&unfinished, &file)?;
    }
    let mut set_aside = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if is_copy(&path) {
            let aside = free_name(&path);
            fs::rename(&path, &aside)?;
            set_aside.push(aside);
        }
    }
    Ok((installed, set_aside))
}

/// Puts the plugin into Studio, and says in words for people what happened. If it fails, checking still works.
#[must_use]
pub fn install_and_tell() -> String {
    let by_hand = "You can still put ChatRuleChecker.rbxmx into Studio's Plugins folder yourself.";
    let Some(folder) = plugins_folder() else {
        return format!("Roblox Studio wasn't found, so the plugin was not added to it. {by_hand}");
    };
    let (installed, set_aside) = match install(&folder) {
        Ok(done) => done,
        Err(error) => return format!("The plugin could not be added to Roblox Studio: {error}\n{by_hand}"),
    };
    let mut told = String::from(match installed {
        Installed::New => "The plugin is now in Roblox Studio.",
        Installed::Updated => "The plugin in Roblox Studio was updated.",
        Installed::Already => "The plugin is in Roblox Studio.",
    });
    if installed != Installed::Already || !set_aside.is_empty() {
        told += " If Studio is open, close it and open it again.";
    }
    for old in set_aside {
        let name = old.file_name().unwrap_or_default().to_string_lossy();
        let _ = write!(told, "\nAnother copy of the plugin was turned off. It is now called {name}.");
    }
    told
}

/// Whether this is the plugin under another name, such as `ChatRuleChecker (1).rbxmx` or the readable version.
fn is_copy(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    name.starts_with("chatrulechecker")
        && name != FILE.to_lowercase()
        && [".rbxmx", ".lua", ".luau"].iter().any(|end| name.ends_with(end))
        && fs::read(path).is_ok_and(|text| text.windows(MARK.len()).any(|part| part == MARK))
}

/// The name with `.old` at the end, which Studio doesn't load. Never the name of a file that exists.
fn free_name(path: &Path) -> PathBuf {
    let with = |end: String| {
        let mut name = path.as_os_str().to_owned();
        name.push(end);
        PathBuf::from(name)
    };
    let mut aside = with(".old".into());
    let mut number = 2;
    while aside.exists() {
        aside = with(format!(".old{number}"));
        number += 1;
    }
    aside
}
