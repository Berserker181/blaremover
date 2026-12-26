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
- **Nothing is learned again in pieces.** After a fix the plugin sends the one changed script and the whole game is checked again. (Not any more: see "Checking only what a change needs".)
- **The checks are the same.** The Rust version was compared with the Luau version on the tests and on about 4,000 open source scripts: the same findings, words, paths and fixes.
- **Broken scripts are new.** The error finder reads every script too, and its errors (not its warnings) are shown.
- **One download without a window.** The owner didn't want to move files into folders, or to see a console window. `ChatRuleChecker.exe` contains the plugin, puts it into Studio's plugin folder, shows one message and keeps running in the background. A newer one asks the older one to stop (`/stop`). `sharp-luau` without a command does the same in a console, for Macs. Copies that were put there by hand are renamed, not deleted, because each one would add another button.
- **The logo is our own.** A checked box in red and orange, made for this plugin (`docs/logo.svg`). The first idea was Roblox Studio's logo in other colours, but Roblox keeps its logos for itself and chosen partners. The toolbar button shows a picture that comes with Studio until the logo is uploaded to Roblox.
- **The goal is wider than chat.** The owner wants a tool that points out anything wrong with a game while it's being made. Next: free models as they are added, players spawning in the wrong place during a playtest, and watching all the time instead of after a button.

## Version 5 changes (2026-12-25)

- **The list follows the game.** After the first check, edits, new things, new names and moved spawns update it. Studio has no event for some of these, so the plugin also looks every three seconds while its window is open, for a tenth of the time at most and in pieces of 5 ms.
- **The plugin writes exactly what it showed.** The program sends small text edits with a finding (`edits`, protocol 3). The plugin shows them, and applies those same edits. Before that it asks `/fix`, which refuses a fix that leaves the problem, causes another one or breaks the script.
- **The plugin owns undo.** It keeps the text before and after each fix, so undo works without the program. A script that the person edited afterwards is never overwritten. Every fix, also one of many scripts, is one step in Studio's own history (`ChangeHistoryService`).
- **Studio's Undo needs our help.** Its history never has the text of scripts in it, whatever writes it. So a fix records an attribute that is there for a tenth of a second, which makes a named step. When Studio undoes that step, the plugin moves the text (`Session.record`, `Session.follow`). [testing.md](testing.md) has what was measured.
- **Interruptions are normal.** The program can stop at any moment. The session keeps what it couldn't send, notices a restarted program (answer 410) and sends everything again.
- **What the person clicks comes first.** Clicks wait for quiet work instead of being ignored, and an update doesn't close an open preview or wipe an answer.
- **A model is checked when it's added,** apart from the rest of the game. Only hidden and hackable code gives a warning.
- **A playtest is another copy of the game,** with its own copy of the plugin. That copy leaves errors and wrong spawns with the program (`/report`), and the copy in the editor picks them up (`/reports`). Studio starts the game's scripts before the plugins, so the first errors come from the output (`LogService:GetLogHistory`). The player's copy can't send requests, so it tells the server's copy through a `RemoteEvent` that only the playtest has. Each event has a time, because an older playtest can leave some behind.
- **Presets are saved searches that come with the plugin.** Both are the same kind of table, so a preset is a few words in `Report.PRESETS`.
- **`if local` and `while local`** are read like any other code.
- **`export local`, `export const` and `export function`** are read since December 2026, when they were a beta of Studio. Other scripts can call such a function and change what is in such a table, so neither counts as only used here (`Local.is_exported`). What another script gets from them isn't followed yet: it is unknown.
- **Left out on purpose:** templates for building things. The plugin reads a game and changes script text, nothing else. Undo steps aren't kept after Studio closes, because the scripts may have changed in the meantime.

## Protocol 4 (2026-12-25)

How the plugin and the program talk. `sharp-luau/src/server.rs` has every request, and `src/Tree.luau` what is said about a thing.

- **Everything has a number.** Before, a script was its name and path, so two scripts called Main in one folder were one. Now each script and each folder around it has a number that stays the same while the window is open, also after a new name, a move, a delete with Undo, or another check. A finding names the number. The full name is only for people, and the program puts it together from the tree. So a renamed folder is one small message.
- **Names that are there twice** get "(number 2 with this name)" on the list, and in the key of an ignored problem. The first one has no addition, so what was ignored before still is. The numbers follow the order in the game. After a restart of Studio they are counted again: if the first of two was deleted, the second one is then the first. A problem that was ignored in the second one comes back then.
- **Every text has a version, and every change a revision.** The program refuses a message that is older than what it has, and a check for a state that it doesn't have (409). Then the plugin sends everything again. The plugin refuses an answer about another check or revision. A finding, or a step of it, in a script whose text changed in the meantime isn't shown: the next look asks again.
- **What the program knows about a script:** class, RunContext, whether it is on, what it is in, tags, and attributes with plain values. Of other things: what is around scripts, remotes and bindables, and what an ObjectValue points to. The checks use the class, RunContext, switch and service. Tags, attributes and references are there for later checks.
- **Versions.** The program knows protocol 3 and 4, because Studio only loads a new plugin when it starts again. The plugin only knows 4, because opening the program is what installs the plugin. If they have nothing in common, the message says which one is old and what to do.
- **Windows stay apart.** Each window makes up a name for itself, and each check has a name that can't be guessed. A window can have four checks, and pushes out its own oldest one, not those of others. A game that isn't published has no number, and its name can be the same, so neither is used to tell games apart.
- **A playtest finds its window** by when its process of Studio started, by two clocks ([testing.md](testing.md)). If that fits two windows, nobody gets the news, and the plugin says so. Tests with several players run in processes of their own, so their errors aren't shown.
- **No password between plugin and program.** The program only listens on this computer, and refuses web pages (they can't send our header without asking, and send an origin). Another program of the same person could read a password out of the plugin's file, or the game itself, so it would only look safe.

## Checking only what a change needs (2026-12-25)

A complete check reads every script, puts together what they say about themselves, and then checks each one with that.
After an edit most of this would come out the same, so `game/session.rs` keeps it.

- **What is kept for each script:** what it says about itself (`Learned`), its findings, and which facts about the rest of the game they came from.
- **Every fact about other scripts is asked for in one place,** `Ask` in `game/whole.rs`. Examples are "all functions called `give`", "what the module `Shop` offers" and "who listens to this remote". The check of a script writes down what it asked, also when the answer was "nothing". Nobody has to keep a list of who depends on whom by hand.
- **Each step says which kinds of facts it reads.** Reading another kind stops the program, so a new check can't forget it.
- **After a change** the changed scripts are read again. What they said before is compared with what they say now, without line numbers. A script is checked again if it changed itself, or asked for a fact that is different now. So a comment, or the inside of a function that does the same for others, leaves all other scripts alone.
- **What is known about the whole game is made again,** from what the scripts say, and not repaired. That takes a few milliseconds for 2,000 scripts, and can't be a little wrong after a thousand edits. There is one exception, because it took the most time: which functions each call means (`Graph` in `game/known.rs`). It stays if every script still has the same functions, and only the calls of the scripts that changed are replaced. A test makes 3,000 changes, and compares it with a new one after each.
- **Facts that go through many calls** ("does this filter text, itself or through what it calls?") are compared before and after for every function. Modules that need each other in a circle count as one group: if the group is different, whoever asked about one of them is checked again.
- **What follows from the whole game is kept by the place of each function.** So it is only used again if every script has the same functions in the same order. Two handlers without a name that change places look alike by name, and got each other's facts before.
- **If we aren't sure, everything is checked.** That happens the first time, when more than half of the scripts changed, and when too many old texts are kept.
- **Old texts can't be used by mistake.** What is learned points into the texts. They all live as long as everything that points to them, which the Rust compiler checks, and are thrown away together.
- **There are limits.** A script may take a certain number of steps (about 20 seconds). After that the list says that it couldn't be read, and there are no half findings about it. A newer request for the same game stops a check that still runs.
- **The answer says what was done:** scripts that changed, were read, checked, checked again because of others, and left alone, the memory and the time (`work` in `src/server.rs`).

On the computer where it was made (4 cores), a check after an edit in a made-up game of 2,000 scripts took 652 ms before, and takes 3 ms now, or 25 ms if the
edit matters to other scripts. With 10,000 scripts it is 14 ms and 140 ms. Reading the scripts in Studio and sending them isn't in these numbers.

## Large games (2026-12-25)

- **No search through everything, once for each thing.** That was behind every slow case: which functions are around a line, the last `pcall` before a line, who else uses a stored value, and the right spelling of a name. Each now has a list that leads straight to what matters. Such a case hides in small games, so `bench` has games of eight shapes with up to 20,000 scripts.
- **Work that nobody sees isn't done.** A game only shows the lint's errors, so its warnings aren't worked out.
- **In very large games, what was read of a script is thrown away, and read again for its check.** It takes about 20 times as much room as the text. The first 16 MB of texts stay, so only games with thousands of long scripts are read twice. With a limit of 2 MB, 5,000 scripts took 40% of the memory, but the Windows program (in Wine) needed 40% more time for the first check and 50% more after an edit.
- **Starting again only helps against what piled up.** What is kept has a limit of 512 MB. A game that needs more on its own needs as much after a new start, so the check only starts again when it keeps a quarter more than after its first check.
- **What still grows faster than the game:** thousands of modules that all need each other in one circle, and thousands of lines in one function that each use the same value twice through calls. Luau's own limits and good sense keep real games away from both.
- **A check that nobody needs any more stops within milliseconds.** Every loop over a script counts its steps, because the check only looks at the budget then. A new loop that doesn't call `Parsed::code` needs a `budget::Steps` of its own. The longest stretch without a look is 9 ms, in a script of 6,000 handlers; it was 85 ms.
- **To see where the time goes:** `sharp-luau serve --timings`. Rules that are checked in one go share a line. The times are of all cores together, and a thread that waits for another one counts too. Measuring costs nothing when it is off.

## What the code means (2026-12-25)

The checker had two ways to read a script. The lint uses the syntax tree (`parser.rs`, `ast.rs`), which knows every variable. The checks of a game walk through words, which also works in a damaged script, but took everything with the same name for the same thing. Now they share what the tree knows.

- **One tree, no second form.** `ast.rs` has a list for each variable: where it is declared, written and read, in which function, and whether a function inside uses it. `Stat::parts` and `Expr::parts` are the only list of what each kind of code reads, writes, declares and calls, in the order in which it happens. Whoever needs that asks there, and never makes a list of its own.
- **A picture instead of the tree** (`picture.rs`). For each name in the text it says which variable it stands for, and for each variable and call where it comes from. It is small and can go to another thread. Each script is parsed once, for its mistakes and for the picture. All trees are gone before the rest of the check starts: next to what stays, they made the program for Windows a quarter slower.
- **A layer between the old checks and the new facts** (`Name` and `Names` in `game/parse.rs`). A check asks for a name at a place, and not for a word. If the name is a local variable, only facts about that variable count. For everything else the word decides, as before. A script with a mistake has no picture, so there the word decides too.
- **Functions with the same name** are told apart by their number among those with that name (`Own` in `game/facts.rs`), and not by their place in the script, because that changes when somebody adds a function above.
- **The old way is still there for tests.** `check_by_words` gives what the checker said before. `tests/same_names.rs` runs both on 19 small games and has every difference between them. On 35 public projects with 5,379 scripts the old way gives the same 874 findings as before, and the new way gives those and 2 more. Both are data store calls without a `pcall`, in a script where another variable had the name.
- **Nothing is just "unknown".** `World::follow` says where a call goes, or one of seven reasons (`Why` in `picture.rs`): parameter, global, method, several candidates, module not found, code made while running, budget used up. No check uses the reasons yet. `cargo run --release --example findings -- --reasons < LIST` counts them.

What the reasons say about those 35 projects, and so where more work pays off:

| | Calls | Modules | Values of variables |
|---|---|---|---|
| All | 294,977 | 9,046 | 179,614 |
| Followed | 83,986 | 6,303 | 27,909 |
| Made by luau or roblox | 95,583 | 0 | 13,794 |
| Parameter | 18,000 | 26 | 61,275 |
| Global | 6,509 | 0 | 494 |
| Method | 8,818 | 0 | 0 |
| Several candidates | 13,384 | 660 | 13,377 |
| Module not found | 10,037 | 2,007 | 0 |
| Code made while running | 58,660 | 50 | 62,765 |
| Budget used up | 0 | 0 | 0 |

## Paths through a function (2026-12-25)

Until now a check counted wherever it was in a function, and "can this line be reached?" had a small answer of its own in each rule. Now one map says which ways lead through a function, and everything asks it.

- **The map** (`paths.rs`). A function is a list of spots, and ways from one to another. It has every condition with its two answers, `elseif` and `else`, `and` and `or`, the four loops, `return`, `break`, `continue`, `error()`, and `pcall` with a function written in it. A function that runs later is a map of its own. The ways inside a `while true do` that nothing leaves go on to the code behind it in a special kind of way, so that code is still looked at.
- **What a condition tells** is in one place (`told.rs`): after a yes or a no to `x`, `x ~= nil`, `typeof(x) == "string"`, `x < 10`, `not x`, `a and b`, a table lookup and a check kept in a local variable. Every case has a test with a twin: nearly the same code, where the condition tells nothing.
- **What a variable can be** (`flow.rs`). For each place it knows which of nine kinds a variable can have there: never set, nil, false, true, number, text, table, function, anything else. That gives the certain mistakes: use of nil on every path, a variable read before it's set, a condition that always has the same answer, code that nobody reaches, and a function that returns something on one path and nothing on another.
- **A check has to be on every path** (`game/passed.rs`). `if x then check(count) end` followed by the dangerous line no longer counts, and neither does a check before the variable gets a new value. If each of two branches checks in its own way, what both check stays. If a function is too large to work this out, checks count as before.
- **A text that has to be a known name** (`proofs.rs`). After `if not table.find(maps, name) then return end` the name is one of the game's own words, whoever sent it. The same goes for `Items[id]`, `kind == "House"`, a loop that compares, and a flag that such a loop sets. After `if not Maps.has(name)` it depends on that function, so the proof keeps the question: "if `Maps.has` only says yes to names that the game knows". `game/follow.rs` answers it with what is known about the function (`Record::accepts`), also in another script. Two ways that meet need the proofs of both. A list that the player sent proves nothing. A function that can't be read counts only if its name says that it looks something up, such as `get` or `owns`.
- **What comes back out of a function** (`Record::returns`): `show(Shop.buy(id))` only shows the player's text if the text can be in something that `buy` returns.
- **Five kinds of loops** (`loops.rs`): never waits and never ends, waits in every round, waits in some rounds, can end, and calls something we can't see. Only the first is shown as a freeze. A call to unknown code, a function handed in, or a variable that other code can change is enough not to claim it. `cargo run --release --example findings -- --loops < LIST` lists all loops with their kind.

On the 35 public projects with 5,379 scripts this adds three findings and ends one, and reading the code says that all four are right. Of their `while` and `repeat` loops, 13 never wait and never end, 543 wait in every round, 3 in some rounds, 654 can end, and 5 call something unknown. A complete check of them takes about an eighth longer than before.

A condition with an unknown answer always leaves both ways open. Amounts and tables came later: see the next part.

## What a value can be (2026-12-26)

The checker works out what a variable or a field can be at each place, without running anything. "Anything" is always allowed as an answer. Everything else has to hold in every run.

- **The values** (`possible.rs`): nothing, nil, true, false, a number between two limits, one of up to eight texts, a table with known fields, one of the script's functions, an object of a class, what a module with a certain name returns, or several of these. A value that can't happen makes the place one that no run comes to.
- **What is followed:** calculations, texts put together, `and` and `or`, conditions such as `x > 5`, tables and their fields, two names for one table, what a function of the script is given, and everything that it returns. As soon as a table goes to code that isn't known, what was known about it is forgotten.
- **One calculator** (`calc.rs`). Every number and text is worked out by the same code that runs scripts, so there is no second set of rules. A test puts in a calculator that always says 42, and every result changes.
- **It always ends.** A number that grows in a loop loses its limit after three rounds. Functions that call each other are looked at again only if something changed for them, at most eight times, and after that nothing is claimed about them. Tables have up to 64 fields, texts 1,000 signs. The steps count towards the limit that a script has anyway. A thousand functions in a circle take a moment.
- **The reasons** (`because.rs`). For a mistake, the checker goes back from the line to where the value comes from: "line 3: 'c' is 25 from here on". That is only done once there is something to report. In a finding they are steps of `path` with `says`, and the panel shows them as links. Of a long list it shows the first one and the last five.
- **What a function does** (`effects.rs`): changes a captured variable, a global, something that it was given, or an object; may wait; may fail; may call a function of a metatable; calls something unknown. The closed room below needs it. What isn't known counts as an effect.
- **Two rules on trial**, which nobody sees: `dead-branch` (a condition that always has the same answer because of a certain value) and `piling-connections` (one more connection each time something runs). The first was right 24 of 24 times in the open projects, in five of them. It needs 30. The second found nothing there.

How we know that it holds: `tests/values_hold.rs` makes random scripts, asks about their variables, and then really runs them.

What it doesn't do: a variable that inner functions change can be anything, except when every change of it is known. The powers of numbers (`^`) aren't worked out. A table with more than 250 items counts as unknown.

## Small pieces that really run (2026-12-26)

Some values can only be known by running code: `string.format("Level%02d", 3)`, or a small function of the script with a loop. The checker gives such pieces to our own Luau interpreter while the person types. It never runs a script, and never loads a module.

- **The closed room** (`room.rs`) is the only way in. One function, `Room::decide`, asks for eight things, and all of them have to hold: every operation is on the list, it is certainly the function that it seems to be, every value that goes in is known, it has no effect on anything outside, it can't wait, it stays inside its limits, no hidden function of a metatable can run, and the comparison with official Luau agreed often enough about all that it uses. If one doesn't hold, the piece doesn't run, and the value stays unknown.
- **What isn't there.** The room has no game, files, network, `require`, `getfenv`, `loadstring`, tasks or random numbers. It isn't that they are forbidden: the room is empty, and only what `ALLOWED` lists is put in.
- **Limits.** Steps, memory, the length of texts, the number of values and how deep calls go, for each piece and for a script. After too much the answer is "unknown". A check that is stopped stops the room too.
- **Which functions** (`room/pieces.rs`): small ones, with everything they use. A function of another script is cut out as text and looked at anew.
- **Answers:** a value, "this always fails" with Luau's own message, "this may fail", or why it was refused. Each different question is asked once.
- **From one script to another** (`gives.rs`, `game/given.rs`). Each script says what it gives: constants, tables, small functions. It also says what it does with the modules that it requires. Then all of this is joined, without running anything: if any script may write to a field, or gives the module to code that nobody knows, the value is unknown for everybody. The names of modules can be worked out too: `Modules["Shop" .. "Data"]`.
- **After an edit** the scripts that read something which changed are looked at again, and no others. A print of all that a script reads decides that.
- **Switches.** `if Config.Debug then` never makes code count as "never runs", because people change such values.
- **It only adds.** Without the room every value is as it was before. Settings: Off, Fast (Luau's own functions), Balanced (functions of scripts and what modules give, three modules far) and Deep (sixteen far, with higher limits).

How we know that it holds: `tests/room.rs` tries each of the eight things and twelve ways out, `values_hold.rs` and `games_hold.rs` make random scripts and games and really run them, and a room that always says 42 changes the results.

What it doesn't do: inside one script, a table that inner functions use is only followed if nobody can change it. A module that is chosen in a loop or by what the player does stays unknown. A function that asks for another function of its module's table (`Shop.a` calls `Shop.b`) doesn't run. A piece that only may fail is not reported.

## What kind of thing a value is (2026-12-26)

The checker knows two sources for this, and treats them differently. What Roblox says about its own objects holds in every game, so breaking it is a mistake. What a person writes as a type is only a promise: nobody checks it while the game runs.

- **Types that people write** (`notes.rs`, `types.rs`). The tree keeps every annotation: names, optional values, unions, tables, functions with several results, generics, exported types and casts. `Types` follows a name to its meaning only when somebody asks.
- **A second look** (`lint/declared.rs`). The error finder goes through a script once without these types, and once with them. What only the second look finds is always a warning, ends with "According to the type on line 5", and only `sharp-luau check` shows it. The panel doesn't. A question such as `type(x) == "table"` and a cast win over the type.
- **Types are no code.** The checks of a game no longer take a word in an annotation for a variable, and a correction in a function goes behind the type of its result. For the rule about unfiltered text, `amount: number` says that a parameter isn't meant to be text. For the rules about what a hacker can send it says nothing, because a hacker can send anything.
- **Roblox's own objects** (`data/roblox.txt`). The list has what properties hold, what methods give back, also lists such as `{Player}`, and what events pass on. So `for _, player in Players:GetPlayers() do`, `PlayerAdded:Connect(function(player)` and `if part:IsA("BasePart") then` all say what the variable is, and a mistake there is an error that the panel shows.
- **Two lists that have to agree** (`tools/roblox-data.py`). Roblox's documentation is the more exact one, but leaves things out, such as `Enum.FontWeight`. The API dump of the same Studio version has everything, with coarser types. Where they differ, a line in `tools/roblox-corrections.txt` says which one is right, and why. Without such a line, or with one that nothing needs, nothing is written. For a new version the program lists what is new, gone or outdated.

**This is no complete type checker, and isn't meant to be one.** Luau's own is `luau-analyze`, and Studio's script analysis uses the same code. `tests/types/` has 59 small scripts and what official Luau 0.751 says about each line. Of the 46 lines that it complains about, ours finds 27. It says nothing about a line that official Luau accepts, except for six that a test lists with the reason. What it leaves out:

- a value that may be nil by its type, and is used without a question
- fields and types that don't exist, if no name is nearly like it, and fields that a new table lacks
- what a function gives back if nobody wrote it down, `unknown`, `...: number`, and texts such as `"easy" | "hard"`
- types from other scripts (`Shop.Item`) in `sharp-luau check`, which reads one file at a time: they count as "anything". The check of a game follows them, see below

## Which module a name means (2026-12-26)

Before, `require(script.Parent.Config)` led to every script called Config. Now the place decides.

- **What a script says** (`ways.rs`): the way to an object, as in `script.Parent.Shop`, over names for a part of it, `GetService`, `WaitForChild`, `FindFirstChild` and texts that can be worked out. It begins at `game`, at the script itself, or somewhere unknown.
- **What the game says** (`game/places.rs`): the full names of all scripts. Together with a way that gives the script that is meant, several candidates, or nothing. If only the end of a way is known, every script with that end is a candidate.
- **It is an input, like the text.** Where the modules of a script are goes into reading it. So if another script moves, comes or goes, and that leads somewhere else, this script is read again. All later steps know the target by its name and its number (`Target`, `Which` in `game/facts.rs`).
- **"Not found" is only said when the whole tree is known**, so not for loose files, not for what Roblox copies to another place when the game starts (`StarterGui`, `StarterPack`, `StarterPlayer`), and not behind `.Value` or a character. Nothing else is then said about it, and it isn't joined with a module that only has the same name.
- **Several with the same name in one place** stay unclear: only what holds for all of them is used.
- **What a module gives back** (`Module` in `game/links.rs`) can hold other modules, functions of others, and classes that inherit. `reach` in `game/whole.rs` follows that, up to eight steps.
- **What a function has just made** (`makers` in `picture.rs`) belongs to the game. Deleting it does no harm. For a free item it still counts who picked it.
- **A type of another script** (`Shop.Item`) is what that script exports, also if it took it from a third one (`Typed` in `game/links.rs`, `Ask::sort`). The game check only wants to know whether that is a number, a text, a chat message or an object. What it can't find, a type with `<...>`, and a module that is taken out of another one, still mean "anything".
- **A listener without a name** (`remotes.rs`): what can be in the variable of `remote.OnServerEvent` is followed to a name or a folder. Only if that fails can it be any remote of the game.

## Names that lead nowhere (2026-12-26)

`workspace.Door.Handel` stops a script if there is no `Handel`. The program can't know that: it has the scripts, not the things. The plugin has the things, and doesn't read code. So both do their part, if the setting is on (it's off at first, because it is new):

- **The program lists the ways** that scripts write and that have to exist (`lookups.rs`). It leaves out `FindFirstChild`, `WaitForChild` with a time, what is inside a `pcall`, and every name that any script gives to something or writes as a text. The same way counts once for each script.
- **The plugin follows them** in the game as it is right now (`Ways.luau`), name by name. A name after a point can be a property, so that ends quietly. So does everything that is copied to another place when the game starts, and a name that something in ReplicatedStorage, ServerStorage or the like has.
- **What is missing goes back as an item** of the rule `missing-thing`, like a check on things. Nothing is checked twice for it. The same mistake is shown once for each script.
- **It looks again after every change,** also when only a thing in the game got another name. It pauses between two names, before and after a check, so that Studio doesn't freeze.
- **What it can't know:** things that a free model or a script in a package makes under a calculated name. So it is "likely", and says "right now".

## The panel (2026-12-25)

- **Studio's colours, not ours.** Surfaces, lines and text are mixed from the theme's own background and text colours, and repainted when the theme changes. Text is moved towards black or white until it has a contrast of at least 4.5 to 1.
- **One main button.** It is in the bar that stays in view, and turns into **Stop** while something runs. Everything else is quieter.
- **Three pages.** Problems is the work. Settings and Help are only built when somebody opens them.
- **Filters come in two steps.** Labels are always in view. Ready-made searches, saved searches and the selection are behind **More filters**, and the panel remembers whether that is open.
- **Ask first, or offer undo.** Things that change many scripts or hide many problems ask on the spot, not in another window. Small things that hide something happen at once, with **Undo** in the message.
- **Messages stay** until the next action or the ×. Nothing important disappears on a timer.
- **Colour never stands alone.** Each label and message has words too.
- **Motion is short,** and off when the person or the system asks for less.

## How to add something

| What | Where |
|---|---|
| A check on scripts | A failing test in `sharp-luau/tests/game/single.luau`, the words in `game/rules.rs`, and the check in the file of its kind (see below). The plugin shows it without a change |
| A new kind of fact about other scripts | A way to ask for it in `Ask`, its line in `parts` (both in `game/whole.rs`), the step that reads it, and a small game in `tests/sequences/links.json` with its line in `game/session/each_kind.rs`. Without that a test fails, and the random sequences use the game too |
| A check on things that aren't scripts | `src/Objects.luau` or `Scanner.check` notes the rule's name and the object. The words are in `rules.rs` too |
| A fix | Give the `Problem` its `edits`. Preview, applying, "Fix all" and undo then work |
| A preset | `Report.PRESETS` |
| A setting | Its name and first value in `src/Settings.luau`, and its text in `src/SettingsPage.luau`. Saving and copying to another computer then work |
| A shortcut | The table of actions in `src/Plugin.luau` |
| A button, a switch or a message | `src/Controls.luau` makes it, with its colours, tip and states |
| A colour | A name for its purpose in `src/Look.luau`, made from Studio's theme. Never a fixed colour in a page |

## Files

- `src/Plugin.luau`: starts everything and connects the parts
- `src/Session.luau`: the checked game: what the program knows, the findings, fixes, undo and redo
- `src/Tree.luau`: what the program is told about each script and what is around it
- `src/Scanner.luau`, `src/Objects.luau`: read the game: scripts, text boxes, spawns and tools
- `src/Ways.luau`: whether the names in scripts lead to something in the game
- `src/Watcher.luau`: notices changes while the person works
- `src/Playtest.luau`: the part that runs inside a playtest
- `src/Program.luau`: talks to the checker program
- `src/Fixes.luau`: shows and applies text edits
- `src/Report.luau`: grouping, search, presets, summary, the copied report and the question for an AI
- `src/Settings.luau`: what is remembered
- `src/Window.luau`: the frame of the panel: tabs, main button, progress and messages
- `src/ProblemsPage.luau`, `src/SettingsPage.luau`, `src/HelpPage.luau`: the three pages
- `src/Controls.luau`: buttons, switches, cards, tips and questions, all in one style
- `src/Look.luau`: colours from Studio's theme, text sizes and motion
- `src/Paths.luau`, `src/Cleaner.luau`: names of places in the game, and cleaning up
- `sharp-luau/src/paths.rs`: the ways through each function. `told.rs` is what a condition says, `flow.rs` what a variable can be at each place, and `loops.rs` the five kinds of loops
- `sharp-luau/src/possible.rs`: the values that `flow.rs` works with. `calc.rs` calculates, `acts.rs` lists what each function does with tables, `because.rs` finds the reasons, and `effects.rs` says what a function changes
- `sharp-luau/src/room.rs`: the closed room for small pieces of code. `room/pieces.rs` finds out what a function is made of, `gives.rs` what a script gives to others, and `game/given.rs` joins that
- `sharp-luau/src/notes.rs`: the types that people write. `types.rs` says what they mean, and `lint/declared.rs` makes hints of them
- `sharp-luau/data/roblox.txt`: Roblox's own names and types, made by `sharp-luau/tools/roblox-data.py`
- `sharp-luau/src/proofs.rs`: which texts have to be a name that the game knows
- `sharp-luau/src/game/passed.rs`: which checks are on every path to a place
- `sharp-luau/src/server.rs`: answers the plugin. `server/snapshot.rs` is what it knows about a game, and `server/playtests.rs` carries the news of playtests
- `sharp-luau/src/studio.rs`: puts the plugin into Studio
- `sharp-luau/src/bin/ChatRuleChecker.rs`: the download for Windows
- `sharp-luau/src/game/`: the checks
  - `token.rs`, `parse.rs`: read one script, also when it's damaged
  - `../picture.rs`: which variable each name stands for, and where its value comes from. `reasons.rs` counts what can't be followed
  - `trace.rs`: follows player input inside a script
  - `learn.rs`, `facts.rs`: what each function does, as the other scripts need to know it
  - `follow.rs`, `known.rs`: connect those facts between scripts, and follow a value to where it does harm
  - `whole.rs`, `shape.rs`: everything that is known about the whole game, who asks for which part of it, and what is different after a change
  - `session.rs`: keeps all of this between checks. `../budget.rs` limits a check and stops it
  - `timings.rs`, `weigh.rs`: where the time goes, and how much memory each part takes, for `--timings`
  - `checker.rs`, `checks.rs`: chat and hacking checks, and the 2027 changes
  - `links.rs`, `hidden.rs`, `bugs.rs`: broken connections, hidden code, and saving, loops and client/server mistakes
  - `rules.rs`: all the words people see
- `sharp-luau/tests/game/single.luau`: one test per behaviour. Write a failing test here before changing a check.
- `sharp-luau/tests/game/tricky.luau`: realistic code meant to fool the checker, including clean code it must not flag
- `sharp-luau/tests/game/complex.luau`: small games of several connected scripts, each with a clean twin where possible, then the same scripts damaged at random to make sure nothing stops the checker
- `sharp-luau/tests/big_game.rs`: speed, and problems buried in 2,000 scripts
- `sharp-luau/tests/incremental.rs`: after a change, the findings are those of a complete check, and only the needed scripts were checked. `stopping.rs`: how quickly a check stops
- `sharp-luau/tests/sequences.rs`: long random work, where each check in part has to say the same as a complete one
- `sharp-luau/tests/server.rs`: the connection, and who may use it
- [testing.md](testing.md): the tests of the plugin, in the stand-in for Studio and in the real one

## A second parser as an option: Ulua (2026-12-26)

[Ulua](https://github.com/webc-site/ulua) is a Rust port of Roblox's own Luau. With the feature `ulua` the program asks its parser about each script that ours can't read (`sharp-luau/src/ulua.rs`). The usual program doesn't contain it, and `ci` makes sure of that.

`node tests/run.mjs ulua` lets three readers read the same scripts, with official Luau 0.751 as the judge. The results for Ulua 0.1.7:

| Scripts | How many | Ours wrong | Ulua wrong |
|---|---|---|---|
| Of 60 public projects | 10,430 | 0 | 0 |
| The same, damaged at random | 25,000 | 0 | 0 |
| Luau's own tests | 804 | 0 | 38, and 2 that it can't read |
| The same, damaged at random | 25,000 | 0 | 391 |
| Written by hand, rare things only | 62 | 4 | 11 |

"Wrong" is a valid script that is called broken, or the other way round. What Ulua gets wrong is nearly always newer syntax: `if local`, `while local`, `export local`.

- **It stays off.** Official Luau agreed with ours wherever Ulua didn't, apart from two rare cases by hand. The only gain is that nearly all mistakes are described in Studio's own words, and ours are for about half.
- **What it costs:** the Windows program is a tenth larger. The time of a check doesn't change, because few scripts are broken.
- **What speaks against it:** Miri, the tool that looks for wrong use of memory in Rust, reports a mistake in its parser, and its packages come without the text of a licence.
- **Its type checker stays out.** It crashed or panicked on 17 of 3,000 public scripts, and official Luau on none.
- **Look again** when there is a version after 0.1.7: change the number in Cargo.toml and run the comparison. A test in `sharp-luau/tests/ulua.rs` fails as soon as Ulua reads `if local`.

The comparison was worth more than the option: it showed about twenty kinds of wrong types that our own parser had let through, and that `export local` was called broken. Known differences of ours that are left: a byte order mark at the start is allowed, 201 variables are too many even if nothing uses some of them, and nothing is said about more than 200 variables of outer functions or 255 values in a call.

## The checker in a browser: an experiment (2026-12-26)

`browser/` builds the same checks as WebAssembly. It is no part of the plugin or its program, nothing of it is published, and Studio can't load it: plugins only run Luau.

- **It says the same.** 60 public projects (10,430 scripts), the same with every fifth script damaged, and all hints: no word differs from the program, in Chrome 159, Firefox 162 and WebKitGTK 2.52 (`node tests/run.mjs browser`).
- **It is slower than the program,** because it only uses one core: 1,833 scripts take about 5 s, and 1.1 s in the program with four cores. With one core the program takes 4.5 s.
- **Memory is no problem:** 241 MB for these 1,833 scripts, and 686 MB for all 10,430 as one game. Of that, 64 MB are set aside for nested code. Checking again and again doesn't add any.
- **Every check is a complete one.** Checking only what changed (`session.rs`) needs a thread that keeps everything, and a browser has none without special settings of the website and an unfinished version of Rust.
- **Nothing can be caught.** A mistake in the interpreter, which the program survives, ends the check there. The page says so and starts a new checker. "Stop" ends the whole worker.
- **Very deeply nested code** is too much for Chrome: 190 functions in each other work, and 400 may not. The page says so. No public project comes near that.
- **The interpreter of a check has no clock.** Asking for the time stops a program in a browser, and nothing in a check may depend on the time anyway.

The page is one file that works without a server and isn't allowed to load or send anything. `tests/accuracy/places.mjs` tells it, and the tests, where the scripts of a folder are in the game.
