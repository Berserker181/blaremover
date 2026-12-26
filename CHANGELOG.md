# What's new

The version is in the plugin under **Help > Copy details for help**. Everything before 2.1.0 called itself 2.0.

## 2.2.0-dev (not released yet)

- **A name leads to the right module.** With two modules called `Config`, the checker goes by the way that the script writes: `script.Parent.Config`, `game.ReplicatedStorage.Shared.Config`, `WaitForChild`, `FindFirstChild`, a name for a folder, or `require("./Config")`. If a script of that name is only somewhere else, it isn't taken for this one. If two are in the same place, nothing certain is said.
- **Modules inside of modules are followed:** `All.Shop.buy()` after `return { Shop = require(script.Shop) }`, functions that one module takes from another, what a `new` function makes, and simple classes that inherit from a class of another script.
- **"Players can delete anything in your game" stays quiet** when a function of another script has just made the thing that is deleted (`Instance.new`, `:Clone()`).
- **One script that listens to unknown remotes no longer silences the rest.** A loop over the remotes in `Remotes.Shop` can hear these, and no others. So a message that nobody hears is found in more games.
- **Types of other scripts count.** `amount: Types.Amount` is a number if the script `Types` exports it as one.
- **New, and off at first: names that aren't in the game.** `workspace.Door.Handel` is shown while the door has no `Handel`, with "Did you mean "Handle"?". Turn it on in **Settings > Find more mistakes**.
- **`export local`, `export const` and `export function`,** new in a beta of Studio, are understood. A script with them was called broken.
- **Wrong types are found** that Studio refuses too, such as `{ number, string }`, `A & B | C` without brackets, or a comma after the last type in `Map<string,>`.
- **A check has to be on every path.** A check that only runs in one branch, or before the value changes, no longer counts for the dangerous line below.
- **Frozen loops are judged by what can really happen.** A loop is only called a freeze if it never waits and never ends. If it calls something the checker can't see, nothing is claimed.
- **More certain mistakes:** a value that is nil on every path, and code behind a condition that never changes.
- **Fewer false alarms about unfiltered text.** A name that the game looked up first (`if not Items[id] then return end`) is no longer called text that a player typed, also when a function of another script does the check. What a function gives back only counts as the player's text if the text can come out of it. In 50 public projects 6 of 18 reports are left.
- **What the server knows about a player is no longer taken for something the player sent.** After `local state = states[player]`, the first value in `actions[name](state, amount)` is the server's own. The amount still counts as the player's.
- **"Players can delete anything in your game" now asks you to look** instead of calling it likely: in public games it was mostly about things that the server had just made.
- **No warning about the new avatar joints** if the same function already looks for AnimationConstraint too, or if the joint has a name that only R6 avatars know, such as "Right Shoulder". The warning now says "likely" instead of "sure", because a game's own models also have such joints.
- **The checker knows more about Roblox's own objects:** who is in the list that `GetPlayers` gives, what an event passes on, what a property holds, and the class after `if part:IsA("BasePart") then`. So `player:Kik()` in such a loop is found.
- **Fewer false hints about new things.** The names now come from two official lists of Roblox that are compared. Things that its documentation leaves out, such as `Enum.FontWeight`, are no longer called unknown.
- **Types that you write are used.** `sharp-luau check` compares a script with its own types, such as `price: number`, and gives hints. It is no complete type checker: Studio's script analysis has that. And in a game check a type is no longer taken for code.
- **Mistakes show their reasons.** Below a line that can't work, the panel lists the lines that lead to it: "because of line 3: 'price' is nil from here on". Each one opens the script there, and they are in the report and the question for an AI too.
- **The checker works out values:** numbers, texts, what is in a table, and what a function gets and returns. That finds mistakes such as `Items.Bow.Name` where a bow has no name, and ends false alarms in code that never runs.
- **New, and still an experiment: the checker works out safe calculations.** Small pieces such as `string.upper("axe")`, or a function that only calculates, run in the checker's own Luau interpreter, closed off from everything. Your scripts never run.
- **Values from other scripts count.** If `Config.Items` has no `Bow`, then `Config.Items.Bow.Price` is shown in every script that uses it, and goes away as soon as you correct one of the two.
- **Settings > Find more mistakes** turns this off, or chooses between Fast, Balanced and Deep.
- **Fixed:** in a module whose table contains itself (`M.Me = M`), a change through `M.Me.Speed` now counts as a change of `M.Speed`.
- **Joints with a name of your own** no longer give the warning about the new avatars of 2027. Neither do scripts that go by the names of R6 joints, which stay as they are.
- **A load that is checked in another function** no longer counts as never checked.
- **Two new hints for `sharp-luau check`:** `ImplicitReturn` (a function returns something on one path and nothing on another) and `ImpossibleCondition` (the answer is always the same).
- **Two variables with the same name** are no longer mixed up. A parameter called `shop` isn't the module of that name, and of two functions called `give` the right one is followed. That finds problems that were missed, and ends some false alarms.
- **Much quicker after an edit.** The program remembers what it learned, and checks only the scripts that a change can matter to.
- **Large games are checked quicker, with less memory.** Scripts with thousands of event handlers no longer take many times as long, and a game of 10,000 scripts takes 40% less memory.
- **Fixed:** whoever went on typing during the very first check of a large game could get an error instead of findings.
- **Fixed:** in the very largest games every edit led to a complete check, which took seconds.
- **Fixed:** on Linux the program could crash, very rarely, when a check ended.
- **`sharp-luau serve --timings`** shows where the time and the memory of each check go. For whoever works on the checker, or has a game that takes long.
- **Our Luau interpreter is closer to Luau** (`sharp-luau run`, and the safe calculations). A new test runs random programs in both. It led to corrections for functions that change a variable in the middle of a calculation, line numbers of errors in code over several lines, `coroutine.finally`, `ipairs` with `__index`, and some error messages.
- **An option for whoever builds the program:** `--features ulua` adds the parser of Ulua as a second opinion on broken scripts. The download doesn't have it.
- **For the tests only:** the crate `cap` 0.1.2 (MIT OR Apache-2.0) counts what the program asks for, because our own code has no `unsafe` to do that. It isn't in the program.
- **A script that stops in the middle** is shown where its code ends. An empty line or a comment below no longer makes it a new problem.
- **Several Studio windows at once** no longer mix, and neither do their playtests.
- **Two scripts with the same name** in one place stay two scripts.
- **The checker knows when a script runs:** its kind, where it is, and whether it's switched off.

## 2.1.0 (2026-12-25)

The first release with a number of its own. Compared with the first version on GitHub:

- **A new panel** in Studio's own light or dark colours, with pages for problems, settings and help.
- **The list updates by itself** while you work, and warns you when a model you add has hidden code.
- **Playtests count too:** errors and wrong spawns from a playtest are added to the list.
- **Search and filters,** and you can save a search.
- **Fix all** problems that have a simple fix. Undo takes everything back, also with Ctrl+Z in Studio.
- **Each fix is checked first.** It isn't offered if it would leave the problem, cause another one or break the script.
- **Newer Luau** such as `if local` is understood.
- **A real version number,** so a bug report says which version you have.
