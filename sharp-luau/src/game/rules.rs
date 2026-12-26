//! The words shown for each finding. Chat rules come from <https://create.roblox.com/docs/chat/guidelines>
//! and <https://devforum.roblox.com/t/4948433> (the May 2027 change).

use super::facts::Need;

/// Most urgent first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Label {
    Fix,
    Hack,
    Hidden,
    Bug,
    Check,
    Soon,
    Later,
}

impl Label {
    pub fn name(self) -> &'static str {
        match self {
            Self::Fix => "Fix this",
            Self::Hack => "Hackable",
            Self::Hidden => "Hidden code",
            Self::Bug => "Bug",
            Self::Check => "Check this",
            Self::Soon => "February 2027",
            Self::Later => "May 2027",
        }
    }
}

/// How often a rule should be right. `tests/accuracy/` compares this with what was counted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Certainty {
    /// At least 9 of 10 findings are real problems.
    Sure,
    /// At least 7 of 10 are.
    Likely,
    /// Only a reason to look: many of them are fine.
    Look,
}

impl Certainty {
    /// The share of findings that should be real problems, if the rule promises one.
    pub fn promise(self) -> Option<f64> {
        match self {
            Self::Sure => Some(0.9),
            Self::Likely => Some(0.7),
            Self::Look => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Sure => "sure",
            Self::Likely => "likely",
            Self::Look => "look",
        }
    }
}

pub struct Rule {
    pub name: &'static str,
    pub sure: Certainty,
    /// The first version that has it.
    pub since: &'static str,
    /// A new rule starts switched off, until enough findings were judged: see `tests/accuracy/README.md`.
    pub on: bool,
    pub label: Label,
    pub title: &'static str,
    pub why: &'static str,
    pub todo: &'static str,
}

/// The rule with this name. Every name in this program is in the list.
pub fn rule(name: &str) -> &'static Rule {
    RULES.iter().find(|rule| rule.name == name).unwrap_or_else(|| panic!("no rule is called {name}"))
}

/// Clearer reasons for "client-amount", by which check is missing.
pub fn amount_why(need: Need) -> Option<&'static str> {
    match need {
        Need::Object => Some("The price is read from an item the player sent. A hacker can send a fake item with a price of 0, or a negative price that gives them money."),
        Need::Sign => Some("The amount comes from the player's device, and nothing here stops a negative number. Taking away -1000 coins gives a hacker 1000 coins."),
        _ => None,
    }
}

/// What to do about each thing that stops working in May 2027.
pub fn later_todo(name: &str) -> &'static str {
    match name {
        "Text" => "Your code won't be able to read messages. Use TextChannelWindow to show chat, or TextChatCommand to react to commands.",
        "Translation" => "Your code won't be able to read messages. Use TextChannelWindow to show chat.",
        "PrefixText" => "Roblox plans to replace custom chat tags with role badges in early 2027. Plan to move your tags to those.",
        "SendAsync" => "For preset phrases, use Quick Words. For chat that players type, use TextChannelWindow.",
        "OnIncomingMessage" => "Use TextChatCommand for commands and TextChannelWindow for custom chat.",
        "Chatted" => "Use TextChatCommand to react to commands. It works without reading every message.",
        _ => "",
    }
}

pub const RULES: &[Rule] = &[
    Rule {
        name: "unfiltered-text",
        sure: Certainty::Look,
        since: "0.1.0",
        on: true,
        label: Label::Fix,
        title: "Player text is shown without a filter",
        why: "Text a player typed reaches other players here, and this code doesn't filter it first. Roblox's rules require a filter.",
        todo: "Run the text through TextService:FilterStringAsync, then show the filtered result. Allow one change per minute for each player. If this is a conversation, use TextChatService instead.",
    },
    Rule {
        name: "old-chat-system",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Fix,
        title: "The game uses the old chat system",
        why: "Roblox's rules require chat between players to go through TextChatService.",
        todo: "In Explorer, select TextChatService and set ChatVersion to TextChatService. Then test your chat.",
    },
    Rule {
        name: "client-amount",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Hack,
        title: "The player decides the amount",
        why: "The amount comes from the player's device. A hacker can change it and give themselves any amount they like.",
        todo: "Let the server decide the amount. For example, have the player send the item's name, then look up its price on the server. If the player must send a number, check that it's between sensible limits and that math.isfinite(number) is true.",
    },
    Rule {
        name: "client-delete",
        sure: Certainty::Look,
        since: "0.1.0",
        on: true,
        label: Label::Hack,
        title: "Players can delete anything in your game",
        why: "The player's device chooses what gets deleted, and nothing here checks that it's theirs. A hacker can use this to wipe your whole map.",
        todo: "Before deleting, check that the object belongs to the player. For example, use IsDescendantOf with that player's own plot.",
    },
    Rule {
        name: "hidden-code",
        sure: Certainty::Look,
        since: "0.1.0",
        on: true,
        label: Label::Hidden,
        title: "Runs code you can't see here",
        why: "This line can load or run code that isn't in your game's scripts. Free models use this to hide back doors. Some admin tools also do it on purpose.",
        todo: "If you didn't add this yourself, or don't know who made it, remove the script or the model it came with. Then test your game.",
    },
    Rule {
        name: "self-copy",
        sure: Certainty::Look,
        since: "0.1.0",
        on: true,
        label: Label::Hidden,
        title: "This script copies itself",
        why: "Roblox viruses spread by copying themselves into other parts of a game. Normal scripts almost never do this.",
        todo: "If you didn't write this, delete the script. Then check again, because copies may be hiding elsewhere.",
    },
    Rule {
        name: "off-screen-code",
        sure: Certainty::Look,
        since: "0.1.0",
        on: true,
        label: Label::Hidden,
        title: "Code pushed out of sight",
        why: "There's a very long empty gap before this code, so you wouldn't see it unless you scrolled a long way. Harmful scripts hide this way.",
        todo: "Scroll across or down to read it. If you didn't write it, remove the script.",
    },
    Rule {
        name: "scrambled-code",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Hidden,
        title: "Scrambled code or text",
        why: "This is written so that people can't read it. Harmful scripts often do this.",
        todo: "If you don't know why it's there, remove the script or the model it came with.",
    },
    Rule {
        name: "odd-name",
        sure: Certainty::Look,
        since: "0.1.0",
        on: true,
        label: Label::Hidden,
        title: "Script with a suspicious name",
        why: "Its name is blank or is one that known Roblox viruses use, which makes it easy to miss.",
        todo: "Open it and read it. If you didn't add it, delete it.",
    },
    Rule {
        name: "free-item",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Hack,
        title: "Players may be able to take any item",
        why: "The player's device chooses which item to get, and no price or ownership check was found. A hacker can take everything.",
        todo: "On the server, check that the player paid for the item or owns it before giving it.",
    },
    Rule {
        name: "client-hit",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Hack,
        title: "Players may be able to hit anyone, anywhere",
        why: "The player's device chooses who gets hurt, and no distance check was found. A hacker can hit everyone in the server at once.",
        todo: "On the server, check that the target is close enough and that the player isn't attacking too fast.",
    },
    Rule {
        name: "client-kick",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Hack,
        title: "Any player may be able to kick others",
        why: "The player's device chooses who gets removed, and no admin check was found.",
        todo: "On the server, check that the player is an admin before kicking or banning anyone.",
    },
    Rule {
        name: "wrong-receipt",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Hack,
        title: "Paid items are given out in the wrong place",
        why: "Hackers can fake PromptProductPurchaseFinished and get paid items for free. Real buyers can also miss out if they leave.",
        todo: "Give paid items in MarketplaceService.ProcessReceipt instead.",
    },
    Rule {
        name: "missing-function",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Calls a function that doesn't exist",
        why: "The other script has no function with this name, so this line stops the script with an error.",
        todo: "Check the spelling, or add the function to the other script.",
    },
    Rule {
        name: "wrong-call",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Mixes up \".\" and \":\"",
        why: "The function was written for the other one, so every value lands in the wrong place. The script may stop with an error or do the wrong thing.",
        todo: "Call it the same way it was written.",
    },
    Rule {
        name: "load-loop",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "These scripts wait for each other to load",
        why: "Each one needs the next before it can finish loading, and it goes round in a circle. Roblox stops them with an error.",
        todo: "Move one of the require lines inside the function that uses it, so it loads later.",
    },
    Rule {
        name: "unheard-remote",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Nothing listens to this message",
        why: "This sends a message to the server, but no script was found that receives it, so nothing will happen.",
        todo: "Check the remote's name, or add OnServerEvent (or OnServerInvoke) for it in a server Script.",
    },
    Rule {
        name: "player-sent-twice",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "The player is sent twice",
        why: "Roblox already tells the server which player sent a message. Sending the player too pushes every other value into the wrong place.",
        todo: "Leave the player out of FireServer or InvokeServer.",
    },
    Rule {
        name: "unprotected-save",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Saving or loading can stop this script",
        why: "Roblox's save system sometimes fails. Without pcall, one failure stops the rest of this code, and players can lose progress.",
        todo: "Put the call inside pcall and check whether it worked. If loading failed, don't save over the player's old data.",
    },
    Rule {
        name: "ignored-load-error",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "A failed load looks like a new player",
        why: "This code never checks whether loading worked. If Roblox's save system fails, the player starts from zero, and saving then wipes their real progress.",
        todo: "Check the first value pcall gives you. If it's false, try again or kick the player, and don't save their data.",
    },
    Rule {
        name: "no-shutdown-save",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Progress may be lost when a server closes",
        why: "Players' data is saved when they leave, but nothing was found that saves it when the whole server shuts down.",
        todo: "Use game:BindToClose to save every player's data before the server closes.",
    },
    Rule {
        name: "client-stats",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Only this player will see the change",
        why: "This changes a player's stats on their own device. The server and other players won't see it, and it won't be saved.",
        todo: "Change stats in a Script on the server instead.",
    },
    Rule {
        name: "stacking-loop",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Starts a new loop every time",
        why: "Each time a player joins or respawns, another copy of this loop starts and the old ones keep running. The game gets slower and slower.",
        todo: "Keep the connection in a variable, and call Disconnect on it when the character or player is gone.",
    },
    Rule {
        name: "invoke-client",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "The server can get stuck waiting",
        why: "InvokeClient waits for the player's device to answer. A hacker can never answer, and if the player leaves you get an error.",
        todo: "Use a RemoteEvent instead: send with FireClient, and let the player's device send its answer back.",
    },
    Rule {
        name: "blank-filter",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "This text filter now returns nothing",
        why: "Roblox turned off GetChatForUserAsync. It returns empty text, so players see a blank sign or name.",
        todo: "Use GetNonChatStringForUserAsync for text one player sees, or GetNonChatStringForBroadcastAsync for text everyone sees.",
    },
    Rule {
        name: "freezing-loop",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Loop that never pauses",
        why: "This loop runs forever and no pause was found in it, so it can freeze the game or be stopped by Roblox.",
        todo: "Add task.wait() inside the loop.",
    },
    Rule {
        name: "no-minute-limit",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Check,
        title: "No one-minute limit found",
        why: "Signs, pet names and other typed text may only change once a minute per player. This code filters the text, but no time limit was found.",
        todo: "Make the server ignore a player's new text until 60 seconds have passed.",
    },
    Rule {
        name: "short-limit",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Check,
        title: "The wait may be shorter than a minute",
        why: "Text that other players can see may only change once a minute per player. This limit looks shorter than 60 seconds.",
        todo: "Set it to 60 seconds or more, if it controls text that players type.",
    },
    Rule {
        name: "sends-data",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Check,
        title: "Sends information outside Roblox",
        why: "This sends data from your game to a website. That's normal for things like your own Discord logs, but harmful scripts use it to steal information.",
        todo: "Check that you know the website it sends to. If you didn't add this, remove it.",
    },
    Rule {
        name: "old-chat-call",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Check,
        title: "Uses an old chat feature",
        why: "Some developers suspect old chat calls lead to takedowns. Roblox hasn't confirmed this.",
        todo: "Replace it with TextChatService: DisplaySystemMessage for announcements, or DisplayBubble for characters that talk.",
    },
    Rule {
        name: "admin-tool",
        sure: Certainty::Look,
        since: "0.1.0",
        on: true,
        label: Label::Check,
        title: "Admin tool that may let people message each other",
        why: "Roblox counts messages between players or admins as chat. Older versions of admin tools may send them outside TextChatService.",
        todo: "Update it to the latest version, and turn off its private message commands if you don't need them.",
    },
    Rule {
        name: "unread-script",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Check,
        title: "This script couldn't be read",
        why: "Studio didn't let the plugin read it, or the check failed on it, so nothing in it was checked.",
        todo: "Open it and look at it yourself. If you can't open it and didn't add it, find out where it came from.",
    },
    Rule {
        name: "text-box",
        sure: Certainty::Look,
        since: "0.1.0",
        on: true,
        label: Label::Check,
        title: "Players can type here",
        why: "If other players can see this text, it needs a filter and a one-minute limit.",
        todo: "Search boxes and codes that only the player sees are fine. For anything else, check where the text goes.",
    },
    Rule {
        name: "feb-2027",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Soon,
        title: "May break when avatars change",
        why: "On February 18, 2027, all R15 avatars switch from Motor6D joints to AnimationConstraint joints. Code that looks for Motor6D won't find them, and changing C0 or C1 on them gives an error.",
        todo: "Look for AnimationConstraint too, and move joints with Transform instead of C0. R6 avatars and your own saved rigs don't change.",
    },
    Rule {
        name: "may-2027",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Later,
        title: "Stops working with the new chat system",
        why: "Roblox lists this as unsupported in the chat system that becomes mandatory in May 2027.",
        todo: "",
    },
    Rule {
        name: "broken-script",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "This script is broken",
        why: "Roblox can't read this script, so none of it runs.",
        todo: "Fix the line, then check again. If you changed the script recently, look at your last edit first.",
    },
    Rule {
        name: "failing-line",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "The script stops with an error here",
        why: "This line can't work. When the game reaches it, the rest of the script doesn't run.",
        todo: "Fix the line. If the game never gets there, you can delete it.",
    },
    Rule {
        name: "dead-branch",
        sure: Certainty::Likely,
        since: "2.2.0",
        on: false,
        label: Label::Check,
        title: "This code never runs",
        why: "The answer to this condition is always the same, so one side of it never runs.",
        todo: "Look at what the condition should ask. If the code isn't needed any more, you can delete it.",
    },
    Rule {
        name: "piling-connections",
        sure: Certainty::Likely,
        since: "2.2.0",
        on: false,
        label: Label::Bug,
        title: "Connections pile up",
        why: "This connects to the same event again each time it runs, and the old connections stay. Then one event runs the function many times, and the game gets slower.",
        todo: "Connect once, outside of what runs again. Or keep the connection in a variable, and call Disconnect on it first.",
    },
    Rule {
        name: "no-spawn",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Check,
        title: "There is no working spawn",
        why: "No enabled SpawnLocation was found in Workspace, so Roblox puts players near the middle of the world, at (0, 100, 0). They may fall or land in the wrong place.",
        todo: "Add a SpawnLocation where players should start, or turn one on. If your scripts move players themselves, you can ignore this.",
    },
    Rule {
        name: "spawn-blocked",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Something is in the way of this spawn",
        why: "A solid part fills the space above this spawn. Roblox then puts players on top of it, which can be a roof or the wrong floor.",
        todo: "Move the part or the spawn, so that there are about 6 studs of free space above it.",
    },
    Rule {
        name: "spawn-in-void",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Players fall out of the world here",
        why: "This spawn is below the height where Roblox removes things that fell off the map, so players who appear here can't play.",
        todo: "Move the spawn up, or lower FallenPartsDestroyHeight in Workspace.",
    },
    Rule {
        name: "spawn-without-team",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Nobody can use this spawn",
        why: "This spawn is only for one team colour, but no team in the game has that colour.",
        todo: "Turn on Neutral to let everyone spawn here, or give a team the same colour as this spawn's TeamColor.",
    },
    Rule {
        name: "missing-thing",
        sure: Certainty::Likely,
        since: "2.2.0",
        on: false,
        label: Label::Check,
        title: "This isn't in the game right now",
        why: "The script goes to a thing by its name, but nothing at that place has this name. Then the line stops with an error, or waits for ever.",
        todo: "Correct the name in the script or in the Explorer. If something is only made while the game runs, you can ignore this.",
    },
    Rule {
        name: "spawn-loose",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "This spawn can fall or be pushed away",
        why: "The spawn isn't anchored or attached to anything, so it moves when the game starts.",
        todo: "Turn on Anchored for this spawn.",
    },
    Rule {
        name: "tool-handle",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "This tool can't be held",
        why: "The tool needs a part called Handle, but there is none directly inside it, so it doesn't work when a player equips it.",
        todo: "Rename the part that players hold to Handle, or turn off RequiresHandle.",
    },
    Rule {
        name: "wrong-place-script",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "This script never runs",
        why: "A LocalScript only runs for a player: in StarterPlayerScripts, StarterCharacterScripts, StarterGui, StarterPack or ReplicatedFirst. Here nothing happens.",
        todo: "Move it to one of those places. If it should run on the server, use a Script instead.",
    },
    Rule {
        name: "test-error",
        sure: Certainty::Sure,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "Stopped with an error during your playtest",
        why: "This isn't a guess: it happened while the game was running. Everything after this line in that part of the script didn't run.",
        todo: "Read the message and look at the line. The problem can also come from what was passed to it.",
    },
    Rule {
        name: "test-far-spawn",
        sure: Certainty::Look,
        since: "0.1.0",
        on: true,
        label: Label::Check,
        title: "A player didn't appear at a spawn",
        why: "During your playtest a player started far away from every spawn they can use.",
        todo: "Look at your SpawnLocations and at scripts that move characters. If your game moves players on purpose, you can ignore this.",
    },
    Rule {
        name: "test-fell",
        sure: Certainty::Likely,
        since: "0.1.0",
        on: true,
        label: Label::Bug,
        title: "A player died or fell right after appearing",
        why: "During your playtest a player died or fell out of the world within a few seconds of appearing, before they could do much.",
        todo: "Check what is under and around the spawn, and scripts that change Health.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_explains_itself_and_never_promises_safety() {
        for (index, rule) in RULES.iter().enumerate() {
            // What to do about the 2027 changes depends on the line.
            let explained =
                !rule.title.is_empty() && !rule.why.is_empty() && (!rule.todo.is_empty() || rule.name == "may-2027");
            assert!(explained, "{}", rule.name);
            let words = [rule.title, rule.why, rule.todo].concat().to_lowercase();
            assert!(!words.contains("compliant") && !words.contains("is safe"), "{}", rule.name);
            assert!(RULES[..index].iter().all(|other| other.name != rule.name), "{} is there twice", rule.name);
        }
    }
}
