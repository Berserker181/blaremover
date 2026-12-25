# Chat Rule Checker: short design

Working name. Written 2026-12-25.

## What it is

A free Roblox Studio plugin that finds the places in a game that may break Roblox's text chat rules, and the code that stops working when the new chat system becomes mandatory in May 2027.

It exists because developers report games being taken down for chat violations without being told which script caused it, sometimes while locked out of editing.

**Decided by the owner:** it's a Roblox plugin, completely free, with no paid version or paid service.

## Goals

1. A beginner can install it, press one button and understand the result.
2. Every finding names a script and line, says why it matters in plain English, and says what to do.
3. It separates written rules from things developers only suspect.

## Not in version 1

Automatic fixes, AI, accounts, internet access, appeals help, voice chat, general security checks.

## What would make it a failure

- It says or implies a game is safe, compliant or won't be taken down.
- It buries people in false alarms.
- It changes the game in any way.

## Labels

| Label | Meaning |
|---|---|
| **Fix this** | Matches something Roblox's written rules don't allow |
| **Check this** | Might be a problem; a person has to look |
| **May 2027** | Works today, but Roblox has listed it as unsupported in the new chat system |

With no findings it says: "Nothing found by these checks. That doesn't mean Roblox will agree."

## What it checks

**Fix this**
- Text sent by a player is shown to other players with no text filter in that code
- The game is still set to the old chat system

**Check this**
- Filtered player text with no sign of a one-minute limit between changes
- Old chat calls such as `Chat:Chat()` and `ChatMakeSystemMessage` (suspected by developers, not a written rule)
- Admin tools that are known to include messaging
- Every text box in the game, as a list of places players can type

**May 2027** (from Roblox's own unsupported list)
- Reading `TextChatMessage.Text`, `.Translation` or `.PrefixText`
- `TextChannel:SendAsync`
- `OnIncomingMessage` and `Player.Chatted`

## Approaches considered

| Approach | For | Against |
|---|---|---|
| **Read the scripts with fixed rules (chosen)** | Free, private, offline, repeatable | Misses unusual code |
| Use an AI | Understands more | Costs money, needs a key, can invent problems |
| Run the game and type into every box | Closest to what Roblox seems to do | Much more work; possible later |

## How it's made

- Luau. The checking code uses no Roblox features, so it can be tested outside Studio.
- The checker reads real code tokens, so comments and text strings don't cause false alarms.
- A small Studio window lists findings; clicking one opens the script at that line.
- Built into a single `.rbxmx` file that people drop into their plugins folder.
- MIT or Apache 2.0 license, at the user's choice. Nothing is published until the owner says so.

## Known limits

- It can lose track of data in very unusual code.
- It can't see scripts loaded while the game runs, or other places in the same game.
- Roblox doesn't publish how its own detection works.

## Sources

- https://create.roblox.com/docs/chat/guidelines
- https://create.roblox.com/docs/ui/text-filtering
- https://devforum.roblox.com/t/4948433

## Version 2 changes (2026-12-25)

These replace anything above that says otherwise.

- **It can now fix things.** Only simple cases get a fix. The person sees the change first, and can undo it. A fix is refused if the script changed since the check, if the problem would still be there afterwards, or if the fix would cause a new finding.
- **It now checks for more than chat.** Hackable code, hidden code and serious bugs were added because big games hide problems in places nobody looks.
- **It follows calls between scripts.** It first learns what each function does (filters, limits, pauses, shows text, changes coins), then checks each script using that. If two functions share a name and it can't tell them apart, it chooses the answer that causes fewer false alarms.
- **A false "Fix this" or "Hackable" is the worst mistake.** The checks were run on 1,272 code samples from Roblox's docs to look for them.

## Version 3 changes (2026-12-25)

- **It's made for complex games.** The owner asked for a tool that explains what is wrong in large, connected systems, not only in single scripts.
- **Two passes.** `Checker.collect` runs on every script first and records what each function does with its parameters: shows them, adds them to coins, stores them, passes them on or returns them. `Checker.checkScript` then starts from every place where players can send something, and follows those records through the whole game.
- **A finding has a route.** `path` lists every script and line between the player and the damage. The window shows it, and each step can be opened.
- **Doubt is handled in one direction.** If a call could go to several functions, a guard only counts when all of them have it (for a function out of a table or an overridden method). A bad ending counts when the function is certain, or when every candidate is bad.
- **Stored values** are followed by name: fields, attributes, value objects (`Wanted.Value`), shared tables (`_G`), getters, tags and components (`&Doomed`).
- **Stores with reducers:** a dispatched action goes through the middleware and then to every `function(state, action)`. Filtering is tracked for each field, so cleaning `action.text` doesn't make `action.name` safe.
- **Blind tests.** Complete games were written by someone who couldn't see the checker, and scored before any code was changed. First try on set 1 (155 scripts): 17 of 34 found, 18 false alarms. First try on set 2 (118 scripts): 10 of 28 found, 3 false alarms. After learning from both: 32 of 34 and 28 of 28, with no false alarms left. The first-try numbers are the honest ones for a new game.

## Version 4 changes (2026-12-25)

- **The checking moved to a Rust program.** The owner wanted the whole tool in Rust, because it is quicker. Studio only runs Luau, and a plugin can't start programs, so there are two parts: a thin plugin, and `sharp-luau` running next to Studio. The owner chose this over a plugin on its own, knowing that it is an extra install.
- **They talk over HTTP on this computer.** `sharp-luau/src/server.rs` describes the requests. The program only listens on this computer (127.0.0.1 and ::1), and refuses everything that a web page could send.
- **Nothing is learned again in pieces.** After a fix the plugin sends the one changed script and the whole game is checked again.
- **The checks are the same.** The Rust version was compared with the Luau version on the tests and on about 4,000 open source scripts: the same findings, words, paths and fixes.
- **Broken scripts are new.** The error finder reads every script too, and its errors (not its warnings) are shown.
- **One download without a window.** The owner didn't want to move files into folders, or to see a console window. `ChatRuleChecker.exe` contains the plugin, puts it into Studio's plugin folder, shows one message and keeps running in the background. A newer one asks the older one to stop (`/stop`). `sharp-luau` without a command does the same in a console, for Macs. Copies that were put there by hand are renamed, not deleted, because each one would add another button.
- **The logo is our own.** A checked box in red and orange, made for this plugin (`docs/logo.svg`). The first idea was Roblox Studio's logo in other colours, but Roblox keeps its logos for itself and chosen partners. The toolbar button shows a picture that comes with Studio until the logo is uploaded to Roblox.
- **The goal is wider than chat.** The owner wants a tool that points out anything wrong with a game while it's being made. Next: free models as they are added, players spawning in the wrong place during a playtest, and watching all the time instead of after a button.

## Files

- `src/Plugin.luau`: the Studio window, and what reads and changes the game
- `src/Program.luau`: talks to the checker program
- `src/Report.luau`: grouping, summary, the copied report and the question for an AI
- `sharp-luau/src/server.rs`: answers the plugin
- `sharp-luau/src/studio.rs`: puts the plugin into Studio
- `sharp-luau/src/bin/ChatRuleChecker.rs`: the download for Windows
- `sharp-luau/src/game/`: the checks
  - `token.rs`, `parse.rs`: read one script, also when it's damaged
  - `trace.rs`: follows player input inside a script
  - `learn.rs`, `facts.rs`: what each function does, as the other scripts need to know it
  - `follow.rs`, `known.rs`: connect those facts between scripts, and follow a value to where it does harm
  - `checker.rs`, `checks.rs`: chat and hacking checks, and the 2027 changes
  - `links.rs`, `hidden.rs`, `bugs.rs`: broken connections, hidden code, and saving, loops and client/server mistakes
  - `rules.rs`: all the words people see
- `sharp-luau/tests/game/single.luau`: one test per behaviour. Write a failing test here before changing a check.
- `sharp-luau/tests/game/tricky.luau`: realistic code meant to fool the checker, including clean code it must not flag
- `sharp-luau/tests/game/complex.luau`: small games of several connected scripts, each with a clean twin where possible, then the same scripts damaged at random to make sure nothing stops the checker
- `sharp-luau/tests/big_game.rs`: speed, and problems buried in 2,000 scripts
- `sharp-luau/tests/server.rs`: the connection, and who may use it
- `tests/fake-studio.luau` and `tests/plugin-check.luau`: run the finished plugin in a stand-in for Studio, with the real checker (`sharp-luau/tests/plugin.rs`)
- `tests/studio-check.luau` and `tests/studio-test.mjs`: build a test place and a small helper plugin, to try the finished plugin in the real Studio

This version passed the test in the real Studio on Windows on 2026-12-25.
