//! The scripts that the tests have.

use std::path::Path;

/// Gives every script in a folder and in the folders inside, except those that nobody may look at.
pub fn each_script(folder: &Path, visit: &mut dyn FnMut(&Path, &[u8])) {
    for entry in std::fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "holdout") {
                each_script(&path, visit);
            }
        } else if path.extension().is_some_and(|extension| extension == "luau") {
            visit(&path, &std::fs::read(&path).expect("a script"));
        }
    }
}
