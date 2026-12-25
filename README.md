# Chat Rule Checker

A free Roblox Studio plugin that checks your whole game for chat rule problems, hackable code, hidden code and serious bugs, and explains them in plain English.

It can fix some problems for you. It always shows you the change first, and you can undo it. It never changes anything without asking you, and it doesn't use AI. Your code stays on your computer.

It has two parts: a small plugin with the button and the list of problems, and **sharp-luau**, a fast program written in Rust that does the checking.

## Install

1. On Windows, download [`ChatRuleChecker.exe`](dist/ChatRuleChecker.exe) (open the link, then click the download button). On a Mac, see below.
2. Open it. It puts the plugin into Roblox Studio by itself, tells you so, and then runs in the background without a window. Windows may warn that it doesn't know who made the program, because it isn't signed.
3. If Studio was open, close it and open it again.
4. Open your game, click **Check chat rules** in the Plugins tab, then **Check my game**. If Studio asks whether the plugin may connect to `localhost`, allow it. That is your own computer: it's how the plugin reaches the program.

After you restart your computer, open the program again before you check a game. When you open a newer version, it takes over from the old one and updates the plugin. To stop it, open it again and click **Cancel**.

**On a Mac, or to build it yourself:** install [Rust](https://rustup.rs), run `cargo build --release` in the `sharp-luau` folder, and start `target/release/sharp-luau`. Keep its window open while you use the plugin.

**If the plugin doesn't appear:** download [`ChatRuleChecker.rbxmx`](dist/ChatRuleChecker.rbxmx), click **Plugins Folder** in Studio's Plugins tab, put the file in that folder, and restart Studio.

**To remove it:** delete `ChatRuleChecker.rbxmx` from that folder. Then stop the program and delete it.

## What the labels mean

| Label | Meaning |
|---|---|
| **Fix this** | Looks like something Roblox's written chat rules don't allow |
| **Hackable** | A cheater could probably abuse this |
| **Hidden code** | Code that is hard to see or loads from somewhere else, which back doors often do |
| **Bug** | Likely to break your game or lose players' progress |
| **Check this** | Might be a problem. You need to look |
| **February 2027** | May break when Roblox changes R15 avatars on February 18, 2027 |
| **May 2027** | Roblox lists it as unsupported in the new chat system |

Click a place to open the script at the right line. Under it you'll find:

- **Fix it:** shows the change, then applies it if you agree. It only appears when the fix is simple enough to make reliably.
- **Ask your AI:** writes a message about the problem that you can paste into any AI. It includes about 30 lines of your code.
- **Ignore:** hides something you've looked at and know is fine. You can show ignored items again at any time.

Playtest after every fix.

## What it checks

- **Chat rules:** player text shown without a filter, missing or short one-minute limits, the old chat system, admin tools that can send messages, and every box where players can type
- **Hackable code:** coins, damage or prices decided by the player, fake items, free items, hitting or kicking anyone, deleting anything, and paid items given out in the wrong place
- **Hidden code:** scripts that load other code (even when it's disguised), scripts that copy themselves, code pushed out of sight, scrambled code, and scripts with blank or known virus names
- **Broken scripts:** code that Roblox can't read, so nothing in it runs, and lines that always stop with an error, such as a misspelled name
- **Bugs:** progress lost when saving or loading fails or a server closes, loops that freeze the game or pile up, stats changed on the wrong side, and an old text filter that now returns nothing
- **Broken connections:** functions that don't exist in the module they're called from, `.` and `:` mixed up, modules that wait for each other forever, remotes that nobody listens to, and the player sent twice
- **2027 changes:** chat code and avatar code that Roblox says will stop working

## Big games

In a big game, the mistake is often in a different script from the damage. A remote takes a number, hands it to a service, which stores it, and another script pays it out. Each script looks fine when you read it alone.

So the plugin reads every script first and learns how they're connected. Then it follows what players send, step by step, until something bad happens. The result shows you the whole route:

```text
ShopRemote:12 > ShopService:40 > Wallet:18
```

It understands many ways of building a game: modules and classes, classes that extend other classes, signals, action tables, Knit, commands, stores with reducers and middleware, tags, components, attributes, value objects, queues and shared tables. When several problems come from the same function, it tells you where they meet, so one fix can solve them all.

It checks a game with 2,000 scripts and 277,000 lines in about a second.

## What it can't do

- **It can't promise that your game won't be taken down or hacked.** Roblox doesn't publish how its detection works.
- It can miss things. Every big game is built differently, and some code passes data around in ways it can't follow. On two sets of complete games it had never seen, it found 27 of 62 planted problems on the first try, with 21 false alarms. After learning from them it finds 60 of 62, but your game will be new to it too, so expect it to miss some.
- It isn't a virus scanner. A well-hidden back door can get past it.
- It can't see code that loads while the game is running, or other places in the same game.
- It can be wrong. Read the code before you change it.

Based on Roblox's own docs: [Chat system guidelines](https://create.roblox.com/docs/chat/guidelines), [Text filtering](https://create.roblox.com/docs/ui/text-filtering), [Security](https://create.roblox.com/docs/scripting/security/security-tactics) and the [May 2027 change](https://devforum.roblox.com/t/4948433).

This is a community project. It isn't made or approved by Roblox.

## For developers

You need [Node.js](https://nodejs.org) and [Rust](https://rustup.rs).

```sh
node build.mjs         # builds dist/ChatRuleChecker.rbxmx
node tests/run-all.mjs # builds, then runs every test
```

The checks are in `sharp-luau/src/game`, and their wording is in `rules.rs` there. When you report a false alarm, please include the few lines of code that caused it.

[`sharp-luau`](sharp-luau) also works without the plugin: it finds mistakes in Luau files, and runs them outside Studio.

## License

Licensed under either the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), whichever you prefer (`MIT OR Apache-2.0`).
