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

## Files

- `src/Tokenizer.luau`: splits code into tokens
- `src/Analysis.luau`: works out what each function does, and follows player input
- `src/Follow.luau`: connects those facts between scripts, and follows a value to where it does harm
- `src/Checker.luau`: chat and hacking checks, and the 2027 changes
- `src/Links.luau`: broken connections between scripts
- `src/Hidden.luau`: hidden code checks
- `src/Bugs.luau`: saving, loop and client/server checks
- `src/Rules.luau`: all the words people see
- `src/Fixer.luau`: applies a fix to a copy of the text and checks the result
- `src/Report.luau`: grouping, summary and the copied report
- `src/Plugin.luau`: the Studio window, and the only file that uses Roblox features
- `tests/run.luau`: one test per behaviour. Write a failing test here before changing a check.
- `tests/tricky.luau`: realistic code meant to fool the checker, including clean code it must not flag
- `tests/complex.luau`: small games of several connected scripts, each with a clean twin where possible, then the same scripts damaged at random to make sure nothing stops the checker
- `tests/big-game.luau`: speed, and problems buried in 2,000 scripts
- `tests/fake-studio.luau` and `tests/plugin-check.luau`: run the finished plugin in a stand-in for Studio
- `tests/studio-check.luau` and `tests/studio-test.mjs`: build a test place and a small helper plugin, to try the finished plugin in the real Studio

An earlier build passed the test in the real Studio. The current build has only been run in the stand-in so far.
