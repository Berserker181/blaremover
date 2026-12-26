<p align="center">
  <img src="docs/logo.svg" width="140" alt="Chat Rule Checker logo">
</p>

<h1 align="center">Chat Rule Checker</h1>

<p align="center">
  Finds bugs, broken scripts, hackable code, hidden code and chat rule problems in your Roblox game,<br>
  and explains them in plain English. Right inside Roblox Studio, and free.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/checks-47-e2441b?style=for-the-badge" alt="47 checks">
  <img src="https://img.shields.io/badge/made%20with-Rust-b7410e?style=for-the-badge&amp;logo=rust" alt="Made with Rust">
  <img src="https://img.shields.io/badge/plugin-Luau-2563eb?style=for-the-badge&amp;logo=lua" alt="Plugin in Luau">
  <img src="https://img.shields.io/badge/license-MIT%20or%20Apache%202.0-16a34a?style=for-the-badge" alt="License: MIT or Apache 2.0">
</p>

<p align="center">
  <a href="https://github.com/Berserker181/chat-rule-checker/releases/latest"><img src="https://img.shields.io/github/v/release/Berserker181/chat-rule-checker?style=flat&amp;label=version" alt="Newest version"></a>
  <a href="https://github.com/Berserker181/chat-rule-checker/actions/workflows/test.yml"><img src="https://github.com/Berserker181/chat-rule-checker/actions/workflows/test.yml/badge.svg?branch=main" alt="Automatic tests"></a>
  <img src="https://img.shields.io/badge/Windows-one%20download-0078d4?style=flat" alt="Windows: one download">
  <img src="https://img.shields.io/badge/price-free-16a34a?style=flat" alt="Free">
  <a href="https://github.com/Berserker181/chat-rule-checker/stargazers"><img src="https://img.shields.io/github/stars/Berserker181/chat-rule-checker?style=flat&amp;logo=github" alt="Stars on GitHub"></a>
  <a href="https://github.com/Berserker181/chat-rule-checker/commits/main"><img src="https://img.shields.io/github/last-commit/Berserker181/chat-rule-checker?style=flat" alt="Last update"></a>
</p>

<p align="center">
  <a href="https://github.com/Berserker181/chat-rule-checker/releases/latest/download/ChatRuleChecker.exe"><b>⬇ Download for Windows</b></a><br>
  <a href="https://github.com/Berserker181/chat-rule-checker/releases/latest">What's new, and all files</a>
</p>

- **Fast.** A program written in Rust does the checking: 2,000 scripts in about a second.
- **Safe for your game.** It never changes anything without asking. It shows you each fix first, and you can undo it.
- **Private.** Your code stays on your computer. The checker doesn't use AI.
- **It looks at your whole game.** It follows a value from script to script, and shows you the route.
- **It keeps watching.** After the first check, the list updates by itself while you work, and it warns you when a model you add has hidden code.

<p align="center"><img src="docs/checker-trace.svg" alt="A hacker sends a made-up price through three scripts. Chat Rule Checker finds the whole route and says what to do"></p>

## Contents

1. [What it can do](#what-it-can-do)
2. [See a report](#see-a-report)
3. [Download](#download)
4. [Tutorial: check your first game](#tutorial-check-your-first-game)
5. [Work faster in a big game](#work-faster-in-a-big-game)
6. [Examples](#examples)
7. [How it follows a whole game](#how-it-follows-a-whole-game)
8. [What it can't do](#what-it-cant-do)
9. [Help](#help)
10. [For developers](#for-developers)
11. [License](#license)

## What it can do

<p align="center"><img src="docs/checker-flow.svg" alt="Your scripts, text boxes and chat settings go into Chat Rule Checker, and you get problems in plain English and simple fixes"></p>

| It finds | For example |
|---|---|
| **Chat rules** | player text shown without a filter, missing or short one-minute limits, the old chat system, admin tools that can send messages, and every box where players can type |
| **Hackable code** | coins, damage or prices decided by the player, fake items, free items, hitting or kicking anyone, deleting anything, and paid items given out in the wrong place |
| **Hidden code** | scripts that load other code (even when it's disguised), scripts that copy themselves, code pushed out of sight, scrambled code, and scripts with blank or known virus names |
| **Broken scripts** | code that Roblox can't read, so nothing in it runs, and lines that always stop with an error, such as a misspelled name |
| **Bugs** | progress lost when saving or loading fails or a server closes, loops that freeze the game or pile up, stats changed on the wrong side, and an old text filter that now returns nothing |
| **Broken connections** | functions that don't exist in the module they're called from, `.` and `:` mixed up, modules that wait for each other forever, remotes that nobody listens to, and the player sent twice |
| **Spawns and tools** | spawns that are blocked, loose, outside the world or that nobody can use, tools that can't be held, and scripts in a place where they never run |
| **Playtests** | errors that stop a script while you test, and players who appear in the wrong place, fall or die right away |
| **2027 changes** | chat code and avatar code that Roblox says will stop working |

Every problem gets one of these labels:

| Label | Meaning |
|---|---|
| **Fix this** | Looks like something Roblox's written chat rules don't allow |
| **Hackable** | A cheater could probably abuse this |
| **Hidden code** | Code that is hard to see or loads from somewhere else, which back doors often do |
| **Bug** | Likely to break your game or lose players' progress |
| **Check this** | Might be a problem. You need to look |
| **February 2027** | May break when Roblox changes R15 avatars on February 18, 2027 |
| **May 2027** | Roblox lists it as unsupported in the new chat system |

## See a report

These are real results for a small example game, shortened to fit. In Studio you get them as a list you can click.

```text
+--------------------------------------------------------------------------+
|  TARGET: Small example game - CHECK REPORT                               |
|  Checked 7 scripts. 1 to fix, 1 hackable, 1 with hidden code,            |
|  2 likely to cause bugs.                                                 |
+--------------------------------------------------------------------------+
|                                                                          |
|  FIX THIS: Player text is shown without a filter                         |
|     Where:  ServerScriptService.PetNames, line 3                         |
|     Code:   pet.Label.Text = petName                                     |
|     To do:  Run the text through TextService:FilterStringAsync,          |
|             then show the filtered result.                               |
|     Button: Fix it                                                       |
|                                                                          |
|  HACKABLE: The player decides the amount                                 |
|     Where:  ServerScriptService.ShopRemote, line 4                       |
|             then ServerScriptService.ShopService, line 5                 |
|             then ServerScriptService.Wallet, line 4                      |
|     Code:   player.leaderstats.Coins.Value += amount                     |
|     To do:  Let the server decide the amount.                            |
|                                                                          |
|  HIDDEN CODE: Runs code you can't see here                               |
|     Where:  Workspace.Sword.Setup, line 2                                |
|     Code:   require(1234567890)()                                        |
|     To do:  If you didn't add this yourself, remove the script           |
|             or the model it came with. Then test your game.              |
|                                                                          |
|  BUG: This script is broken                                              |
|     Where:  Workspace.Door.Lock, line 4                                  |
|     Why:    Expected 'end' (to close 'if' at line 2)                     |
|     To do:  Fix the line, then check again.                              |
|                                                                          |
|  BUG: Loop that never pauses                                             |
|     Where:  Workspace.Fan.Spin, line 1                                   |
|     Code:   while true do                                                |
|     To do:  Add task.wait() inside the loop.                             |
|     Button: Fix it                                                       |
|                                                                          |
|  BEFORE YOU PUBLISH YOUR GAME:                                           |
|     [ ] Every "Fix this" and "Hackable" is solved                        |
|     [ ] You know who made every script under "Hidden code"               |
|     [ ] You looked at each "Check this" yourself                         |
|     [ ] You playtested after every fix                                   |
|     [ ] You checked the game one last time                               |
+--------------------------------------------------------------------------+
```

## Download

1. Click [**Download ChatRuleChecker.exe**](https://github.com/Berserker181/chat-rule-checker/releases/latest/download/ChatRuleChecker.exe). It is one file, for Windows. On a Mac, [see below](#on-a-mac).
2. Open the file. It puts the plugin into Roblox Studio for you.
3. Click **OK** in the message. The checker keeps running in the background, without a window.

Windows may warn that it doesn't know who made the program, because it isn't signed. [The release page](https://github.com/Berserker181/chat-rule-checker/releases/latest) shows how to see whether your file is the real one. If a warning names a virus or a threat, don't run the file, and [tell us](https://github.com/Berserker181/chat-rule-checker/issues).

## Tutorial: check your first game

<p align="center"><img src="docs/checker-steps.svg" alt="Seven steps: click, read, send, check, read the list, fix, then playtest and check again"></p>

**1. Open your game.** If Studio was open while you installed, close it and open it again first. The plugin only appears once a game is open, not on Studio's start page.

**2. Click Check game.** It is in the **Plugins** tab, in the row with Home and Model. A panel opens.

**3. Click Check my game.** If Studio asks whether the plugin may connect to `localhost`, allow it. That is your own computer: it's how the plugin reaches the checker.

<p align="center"><img src="docs/panel.png" alt="The plugin's panel with a list of problems in a test game"></p>

**4. Read the list.** Each problem has a label, the reason it matters, and what to do. Click a place to open the script at the right line.

**5. Fix it.** Under each problem you'll find:

- **Fix it:** shows the change, then applies it if you agree. It only appears when the fix is simple enough to make reliably.
- **Ask your AI:** writes a message about the problem that you can paste into any AI. It includes about 30 lines of your code.
- **Ignore:** hides something you've looked at and know is fine. You can show ignored items again at any time.

**6. Playtest.** Do this after every fix. When you stop the playtest, errors and wrong spawns from it are added to the list. After you restart your computer, open `ChatRuleChecker.exe` again first.

## Work faster in a big game

| You want to | Do this |
|---|---|
| See only some problems | Click **Security**, **Roblox rules** or **Broken things**, a label, **New**, **Can be fixed** or **Open script** |
| Search | Type words from a problem, a script's name or code. `-shop` leaves out everything with "shop", and `"wait for"` keeps words together |
| Keep a search | Click **Save this search**. You find it again under **More filters** |
| Check a part of the game | Select it in the Explorer, then tick **Only what is selected in the Explorer** |
| Fix many problems at once | Click **Fix all**. You can stop halfway, and undo everything in one step |
| Take a fix back | Click **Undo last fix**, or press Ctrl+Z in Studio |
| Stop seeing a kind of problem | Click **Turn this check off** under it. **Settings** has a link to turn it on again |
| Make the text bigger | **Settings > Text size**. The panel's colours follow Studio's own light or dark theme |
| Find more mistakes, or save time | **Settings > Find more mistakes** (an experiment). It works out safe calculations, and never runs your scripts |
| Find names that aren't there | **Settings > Look for names that aren't in the game**. It tells you about `workspace.Door.Handel` while the door only has a `Handle` |
| Know what a button does | Rest the mouse on it. **Help** explains the labels and the search |
| Work with keys | Choose your own in **File > Customize Shortcuts**: check, search, next and previous problem, undo and redo |
| Use the same settings on another computer | **Settings > Copy my settings**, then paste them there |

If the checker program stops, nothing in your game is lost: undo still works, and the list catches up when the program is back.

## Examples

These are real results for small scripts.

### Free money for hackers

```lua
-- ShopRemote
game.ReplicatedStorage.Reward.OnServerEvent:Connect(function(player, amount)
	ShopService.reward(player, amount)
end)

-- ShopService
function ShopService.reward(player, amount)
	player.leaderstats.Coins.Value += amount
end
```

> **Hackable: The player decides the amount**<br>
> The amount comes from the player's device. A hacker can change it and give themselves any amount they like.<br>
> **What to do:** Let the server decide the amount. For example, have the player send the item's name, then look up its price on the server.

It also shows the route from the player to the damage, through both scripts.

### A free model with hidden code

```lua
local handle = script.Parent.Handle
require(1234567890)()
```

> **Hidden code: Runs code you can't see here**<br>
> This line can load or run code that isn't in your game's scripts. Free models use this to hide back doors. Some admin tools also do it on purpose.<br>
> **What to do:** If you didn't add this yourself, or don't know who made it, remove the script or the model it came with. Then test your game.

### A broken script

```lua
local door = script.Parent
if door.Locked.Value then
	print("locked")
```

> **Bug: This script is broken**<br>
> Roblox can't read this script, so none of it runs.<br>
> Expected 'end' (to close 'if' at line 2)

### Text that breaks Roblox's rules

```lua
game.ReplicatedStorage.NamePet.OnServerEvent:Connect(function(player, petName)
	local pet = workspace.Pets[player.Name]
	pet.Label.Text = petName
end)
```

> **Fix this: Player text is shown without a filter**<br>
> Text a player typed reaches other players here, and this code doesn't filter it first. Roblox's rules require a filter.<br>
> **Fix it** can add the filter for you.

### A loop that freezes the game

```lua
while true do
	script.Parent.CFrame *= CFrame.Angles(0, 1, 0)
end
```

> **Bug: Loop that never pauses**<br>
> This loop runs forever and no pause was found in it, so it can freeze the game or be stopped by Roblox.<br>
> **Fix it** can add the pause for you.

## How it follows a whole game

In a big game, the mistake is often in a different script from the damage. A remote takes a number, hands it to a service, which stores it, and another script pays it out. Each script looks fine when you read it alone.

So the plugin reads every script first and learns how they're connected. Then it follows what players send, step by step, until something bad happens. The result shows you the whole route:

```text
ShopRemote:12 > ShopService:40 > Wallet:18
```

It understands many ways of building a game: modules and classes, classes that extend other classes, signals, action tables, Knit, commands, stores with reducers and middleware, tags, components, attributes, value objects, queues and shared tables. When several problems come from the same function, it tells you where they meet, so one fix can solve them all.

It checks a game with 2,000 scripts and 277,000 lines in about a second.

This is how the parts work together:

<p align="center"><img src="docs/checker-map.svg" alt="The plugin in Roblox Studio, the checker program in Rust, and what it knows about your game and Roblox"></p>

## What it can't do

- **It can't promise that your game won't be taken down or hacked.** Roblox doesn't publish how its detection works.
- It can miss things. Every big game is built differently, and some code passes data around in ways it can't follow. On two sets of complete games it had never seen, it found 27 of 62 planted problems on the first try, with 21 false alarms. After learning from them it finds 60 of 62, but your game will be new to it too, so expect it to miss some.
- It isn't a virus scanner. A well-hidden back door can get past it.
- It can't see code that loads while the game is running, or other places in the same game.
- It can be wrong. Read the code before you change it.
- It only changes the text of scripts. It doesn't move, rename or build things in your game.
- After you close Studio, it can't undo older fixes any more.

Based on Roblox's own docs: [Chat system guidelines](https://create.roblox.com/docs/chat/guidelines), [Text filtering](https://create.roblox.com/docs/ui/text-filtering), [Security](https://create.roblox.com/docs/scripting/security/security-tactics) and the [May 2027 change](https://devforum.roblox.com/t/4948433).

This is a community project. It isn't made or approved by Roblox.

## Help

### If the button doesn't appear

- Make sure that a game is open, not only Studio's start page.
- Look in the **Plugins** tab, not in **Manage Plugins**. That window only lists plugins from Roblox's store.
- Restart Studio after you opened `ChatRuleChecker.exe`.
- Still missing? Download [`ChatRuleChecker.rbxmx`](dist/ChatRuleChecker.rbxmx), click **Plugins Folder** in Studio's Plugins tab, put the file in that folder, and restart Studio.

### If it says that the checker program isn't running

Open `ChatRuleChecker.exe` again. The list then updates by itself. If it can't start, an old `sharp-luau` window may still be open. Close that first.

### If something else goes wrong

Open **Help** in the panel, click **Copy details for help**, and paste the text in [a new issue](https://github.com/Berserker181/chat-rule-checker/issues). It has no code and no names from your game.

### Update, stop or remove it

- **Update:** download and open the newer version. It takes over from the old one and updates the plugin.
- **Stop:** open the program again and click **Cancel**.
- **Remove:** stop it, delete it, and delete `ChatRuleChecker.rbxmx` from Studio's plugins folder.

### On a Mac

Install [Rust](https://rustup.rs), run `cargo build --release` in the `sharp-luau` folder, and start `target/release/sharp-luau`. It puts the plugin into Studio too. Keep its window open while you use the plugin. Its tests also run on a Mac, but nobody has tried it there with Studio yet.

## For developers

You need [Node.js](https://nodejs.org) and [Rust](https://rustup.rs).

```sh
node build.mjs         # builds dist/ChatRuleChecker.rbxmx
node tests/run-all.mjs # builds, then runs every test
```

The checks are in `sharp-luau/src/game`, and their wording is in `rules.rs` there. When you report a false alarm, please include the few lines of code that caused it.

[`sharp-luau`](sharp-luau) also works without the plugin: it finds mistakes in Luau files, and runs them outside Studio.

| Folder | What's in it |
|---|---|
| [`dist`](dist) | The finished program and plugin |
| [`src`](src) | The Studio plugin, in Luau |
| [`sharp-luau`](sharp-luau) | The checker, in Rust |
| [`tests`](tests) | Tests of the plugin, also in the real Studio |
| [`CHANGELOG.md`](CHANGELOG.md) | What's new in each version |
| [`docs/design.md`](docs/design.md) | How it works, why, and how to add to it |
| [`docs/testing.md`](docs/testing.md) | The kinds of tests, and how to run them, also in the real Studio |

## License

Licensed under either the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), whichever you prefer (`MIT OR Apache-2.0`).
