//! Where a script runs: on the server, or on each player's device.
//!
//! This only needs the kind of script and its settings, not its text. What is assumed here was measured in the real
//! Studio: see "Which scripts run where" in docs/testing.md.

/// The computer that a script runs on.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub enum Side {
    /// Nobody said what kind of script it is, or it can be both, as most modules can.
    #[default]
    Unknown,
    Server,
    Client,
}

/// When a script runs, as far as its settings say.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Runs {
    pub side: Side,
    /// Its switch is off, so it does nothing until something turns it on.
    pub is_off: bool,
}

/// Modules in these places never reach a player, so only the server can use them.
const ONLY_SERVER: [&str; 2] = ["ServerScriptService", "ServerStorage"];

impl Runs {
    /// `class` is what Studio calls the script. `context` is its `RunContext`, and `service` the outermost place that
    /// it is in, such as "Workspace". A name that nobody knows gives no answer instead of a wrong one.
    #[must_use]
    pub fn new(class: &str, context: Option<&str>, enabled: Option<bool>, service: Option<&str>) -> Self {
        let side = match (class, context.unwrap_or("Legacy")) {
            // A LocalScript has no other choice, whatever its RunContext says.
            ("LocalScript", _) | ("Script", "Client") => Side::Client,
            // In a place where it doesn't run, such as ReplicatedStorage, it waits for something that copies it to
            // where it does. Then it still runs on the server.
            ("Script", "Legacy" | "Server") => Side::Server,
            ("ModuleScript", _) if service.is_some_and(|name| ONLY_SERVER.contains(&name)) => Side::Server,
            _ => Side::Unknown,
        };
        Self { side, is_off: class != "ModuleScript" && enabled == Some(false) }
    }
}
