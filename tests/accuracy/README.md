# The accuracy lab

    node tests/run.mjs accuracy

measures how often each rule is right and how much it finds. It writes `test-results/accuracy.md`, a table with every
rule, and `test-results/accuracy.json`. The part with public projects downloads them once (about 8,900 scripts) into
`sharp-luau/target/projects`. `node tests/run.mjs full` runs only the part that needs no download.

## What is measured against what

| Folder or file | What it is | May I look while changing a rule? |
|---|---|---|
| `examples.json` | Development: short examples, made while reading the rules. `now` marks a gap that we know about | Yes |
| `rules/` | For each rule a script with the problem, and the same one with each check that makes it right | Yes |
| `regressions/` | False alarms and misses that really happened. They have to stay solved | Yes |
| `clean/` | Good games. Everything has to stay quiet | Yes |
| `unclear/` | Places where careful people disagree. Both answers are accepted, and counted | Yes |
| `validation/` | 14 made-up games of 14 kinds, labelled before anybody tried the checks on them | Yes, to see if a change helps in general. Don't write a check for one of its lines |
| `holdout/` | 14 more games of the same kinds | **No.** The run only prints totals. Measure at the end of a piece of work |
| `projects.json`, `set: open` | 55 public projects, fixed to a commit and a checksum | Yes |
| `projects.json`, `set: reserved` | 5 more | **No.** At the end of a phase, once. Then they become open, and new ones take their place |

The 14 kinds: beginner, screens (GUI), characters, inventory and shop, data persistence, NPCs and quests, procedural
worlds, promises, object-oriented, event-driven, components, a framework, a library of shared modules, and a large
project in modules.

`holdout/SHA256SUMS` seals the holdout. A changed file fails the tests, so nobody corrects a label there quietly.

## Labels in a game

    --@ family: inventory and shop
    --@ about: What this game is, in one line.
    --@@ ServerScriptService.Shop (Script)
    remote.OnServerEvent:Connect(function(player, price)
    	player.leaderstats.Coins.Value -= price --! client-amount: confirmed | the player says the price

A label is `rule: truth`, with a note after ` | ` and more labels after `; `. The checks never see it.

- `confirmed`: a defect, whatever the rest of the game does.
- `probable`: very likely a defect, but it depends on something that isn't in the scripts.
- `unclear`: careful people would disagree. Speaking up and staying quiet are both right.
- `fine`: looks like a problem and is none.
- `uncovered: what`: a problem that no rule is about. This is what the checks can't do at all.
- `rule #name: truth`: labels with the same name are one problem that can be shown at several places.

A finding on a line without a label is a false alarm. So good code needs no label.

## Labels for public projects

Each script of a project gets the place in the game that the project's `*.project.json` files say. Without them, or for a
script outside of them, it has only its folder on the disk, and then nothing is said about modules that can't be found.

`labels.tsv` explains its columns. Nothing of these projects is stored here except names and line numbers. Most labels are
for a pattern, such as "every `setfenv(1` in the project", after looking at samples of it. `judged.tsv` lists the
findings that existed then. A new one fails the run until somebody looked at it:

1. Read the code at that line, and decide.
2. Add a label if none fits. A false alarm needs a cause: check not seen, name guess, wrong side, wrong module, value
   replaced, library, or other.
3. `node tests/run.mjs accuracy --save-judged`

## Reading the table

- **Precision**: of what a rule shows, how much is right. From the validation games and the public projects. "Unsure" ones
  don't count.
- **Recall**: of the problems that are there, how many the rule shows. Only from the validation games: in a public
  project nobody knows what was missed.
- **95% range**: 5 of 5 right means "57% to 100%", not "always". One project can have the same line many times, so the
  true range is wider.
- **Promise**: what `sure`, `likely` and `look` in `game/rules.rs` stand for: right in 90%, in 70%, or "a person has to
  look".
- **Promise is**: `proven` if even the worst case keeps it, `not proven` if there are too few labels, and `broken` if even the
  best case doesn't. `broken` fails the run.

The rules were corrected while looking at the open projects. So their precision there is better than in a project nobody
has seen. The holdout and the reserved projects are for that question.

## A new rule

It starts with `on: false` in `game/rules.rs`. Then only the lab sees it. It needs a file in `rules/`, 30 labels, and has to keep its promise in the
worst case before it can be on: the run fails otherwise.

## Files that hold what the checks say now

`picture.tsv` has every finding in the games, and `gaps.tsv` every place where checks and labels differ. After a change,
the test shows each line that is new or gone. If all of it is right:

    cd sharp-luau
    CRC_SAVE=1 cargo test --release --test accuracy

The same question for public projects, between two versions:

    node tests/compare.mjs OLD_COMMIT
