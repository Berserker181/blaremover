//! The download for Windows: puts the plugin into Studio and checks games for it, without a window.
#![cfg_attr(windows, windows_subsystem = "windows")]

use sharp_luau::server::{self, Server};
use sharp_luau::studio;

fn main() {
    let plugin = studio::install_and_tell();
    let listeners = match server::take_over(server::PORT) {
        Ok(listeners) => listeners,
        Err(error) => {
            ask(&format!(
                "{plugin}\n\nThe checker could not start: {error}\n\n\
                 If an older version is open in another window, close that window and open this program again."
            ));
            std::process::exit(2);
        }
    };
    let server = std::thread::spawn(move || Server::default().run(&listeners, |_| ()));
    let keep = ask(&format!(
        "{plugin}\n\nOpen your game in Studio first. Then open the Plugins tab and click \"Check game\".\n\
         You won't see the button before a game is open.\n\n\
         OK: keep the checker running in the background. The plugin needs it.\n\
         Cancel: stop the checker. You can also open this program again later to stop it."
    ));
    if keep {
        let _ = server.join();
    }
}

/// Shows a message with OK and Cancel. Returns whether the answer was OK.
#[cfg(windows)]
fn ask(message: &str) -> bool {
    use win_msgbox::{information, OkayCancel};
    let answer = information::<OkayCancel>(message).title("Chat Rule Checker").set_foreground().show();
    // Without a message there is no way to answer, and then the plugin should still work.
    !matches!(answer, Ok(OkayCancel::Cancel))
}

#[cfg(not(windows))]
fn ask(message: &str) -> bool {
    println!("{message}");
    true
}
