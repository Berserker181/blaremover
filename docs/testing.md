# Testing

    node tests/run-all.mjs

builds the plugin and runs every test that doesn't need Studio. It is the same as `node tests/run.mjs full`.

## Kinds of test runs

    node tests/run.mjs KIND

| Kind | What it does | Takes about |
|---|---|---|
| `quick` | The checks, the server and the plugin in the stand-in. For while you work | 10 s, and 25 s to compile |
| `full` | Every test, the self-test in the stand-in, Luau's official scripts, and whether the Windows program is up to date | 1 min |
| `studio` | Makes the self-test for the real Studio, waits for you to open it, and counts its steps. Windows only | 3 min |
| `conformance` | Luau's official scripts. `--only "calls gc"` runs some of them | 2 s |
| `agreement` | Our interpreter against official Luau: 20,000 expressions, 155 examples, 331,252 results at special numbers, 100,000 random expressions, and 10,000 random programs. `--rounds N --seed N` | 1 min, and 2 min to build Luau once |
| `programs` | Only the random programs of `agreement`, and more of them: 40,000. `--rounds N --seed N` | 1 min |
| `ulua` | The option `ulua`: all Rust tests with it, and which scripts official Luau, our parser and Ulua's can read. Public projects, Luau's own scripts, and 25,000 damaged ones of each. `--rounds N --seed N` | 20 s, and 4 min for the tests |
| `browser` | The experiment in `browser/`: the checker as WebAssembly says in Chrome and Firefox what the program says, word for word, for 60 public projects, damaged ones, and all hints | 2 min for each browser |
| `sequences` | Random work in one to three made-up windows: edits, new names, moves, models, undo, circles, broken text, restarts, late and lost messages. After each part, what the program says after checking only the changes has to be the same as from a program that was just started. 10,000 sequences. `--rounds N --seed N` | 2 min |
| `random` | 1,000 such sequences, 10,000 random scripts and 30,000 random functions that really run in our interpreter, random clicks and edits in the plugin, random changes in the labelled games, 60,000 damaged scripts, and 15,000 damaged official ones. `--rounds N --seed N` | 2 min |
| `accuracy` | How often each rule is right and what it misses: labelled examples and games, and 55 public projects that are downloaded once. See [tests/accuracy](../tests/accuracy/README.md) | 10 s, the first time some minutes |
| `bench` | Times and memory. `--large` goes up to 20,000 scripts, `--compare FILE` compares with an earlier `bench.json`, and fails if something takes more than double | 1 min |
| `overnight` | Constant garbage collection, new random numbers and edits, again and again. `--hours 8` | as long as you say |
| `ci` | `full`, and also formatting, warnings of the compiler, and whether `dist/` is committed | 2 min |

Each run writes a report and the output of every step to `test-results/`. It ends with one of these, and only the first
gives the status 0:

- `All checks passed` (status 0)
- `Some checks FAILED` (status 1)
- `INCOMPLETE` (status 3): nothing failed, but something could not run. It says what.

`full --without conformance` or `--without exe` leaves something out on purpose, and the end of the run says so.

After a failure, run only what failed. The report has the command of each step. For example:

    cd sharp-luau
    cargo test --release --test game
    CRC_ONLY="undo" cargo test --release --test plugin -- --nocapture

A damaged script that causes trouble is kept in `test-results/failures/`, with its number:
`node tests/run.mjs random --rounds 1 --seed NUMBER` repeats it.

A sequence that goes wrong is made as short as possible, and saved there as `sequence-NUMBER.json`. Play it with

    cd sharp-luau
    REPLAY=PATH/sequence-NUMBER.json cargo test --release --test sequences went_wrong

Once the mistake is corrected, say in `about` what it was, and move the file to `sharp-luau/tests/sequences/found/`, where
each run plays it.

### Luau's official scripts

`tests/luau.json` says which version. The runner uses `LUAU_CONFORMANCE` (the folder `tests/conformance` of a Luau
checkout), or downloads that version once into `sharp-luau/target/`. Without them, or with other ones, the run doesn't
pass. `cargo test` alone leaves them out, and `cargo test --test conformance` fails without `LUAU_CONFORMANCE`.

The run counts apart: scripts that pass as they are, scripts that pass with parts left out, scripts for things we don't
have, scripts that need Luau's own test program, skipped ones, expected failures and unexpected results. What is left out
is tried anyway. When it starts to pass, or fails in another way, the run fails, so the lists in
`sharp-luau/tests/conformance.rs` stay true.

### Our interpreter against official Luau

    node tests/run.mjs agreement
    node tests/run.mjs agreement --rounds 1000000 --seed 5000000

runs the same scripts in both and compares every result, error and side effect, with Luau's optimization off and on. It
needs a checkout of Luau in the version of `tests/luau.json`, without changes, and builds it. `LUAU_CONFORMANCE` says where
it is, as above. Without it, the run is `INCOMPLETE`. Use a `--seed` that nobody used before after correcting something.

The random programs (`tests/agreement/programs.mjs`) take turns with ten subjects: coroutines, protected calls, weak
tables, memory, several returns, the order in which things happen, metamethods, iteration, numbers and buffers. Each one
runs in its own coroutine, so it can yield anywhere, and logs what it does. An error has to come from the same line.

A new difference is made as small as possible, grouped with its likes, and kept in `test-results/failures/`. The report has
how often each operation was used, and names what was used rarely or not at all. When you correct something:

1. Add the small case to `tests/agreement/edges.luau`, with a name.
2. `node tests/run.mjs agreement --save` records what official Luau gives. Look at the change in Git: only your line is new.
3. If it can't be corrected, `edges.known.txt` says why, and what ours gives. Say `platform`, `unspecified` or `optimizer`.

`cargo test --test agreement` checks the examples against the recorded results, without official Luau.

### Our parser against official Luau

    node tests/run.mjs ulua

compares what counts as a broken script: official Luau is the judge (`tests/ulua/judge.cpp`), and our parser and the one
of Ulua are measured. It fails if the option `ulua` hides a mistake or calls a valid script broken. Everything else is
counted, and `test-results/logs/ulua-readers.json` lists each script about which somebody is wrong. Damaged ones are
kept in `test-results/failures/`. After a change to `parser.rs`, run it with a `--seed` that nobody used before, and look
at "ours". Newer or rare syntax goes into `tests/ulua/cases.txt`.

`ci` only runs the few tests of the option itself, and makes sure that the usual program has nothing of Ulua.

### The checker in a browser

    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --locked --version 0.2.131
    node tests/run.mjs browser

starts each browser that it finds with a page of its own (`tests/browser/runner.html`), which asks for one project after the
other. Every finding has to be the same as from the program, with all its words, places, routes and corrections. Another
browser takes `--browser "PROGRAM OPTIONS"`. On Linux, `MiniBrowser` of WebKitGTK stands in for Safari.
`tests/browser/compare.mjs` alone can do more: `--rounds` measures repeated checks, `--joined` makes one huge game of all
projects, and `--deep` tries nested code, which Chrome gives up earlier than the program.

`node browser/build.mjs` makes a page to try by hand, `test-results/browser/checker.html`. `ci` only makes sure that the
Rust code of `browser/` still compiles.

### Roblox's names, for a new version of Studio

    git clone --depth 1 https://github.com/Roblox/creator-docs ../creator-docs
    cat ../creator-docs/content/en-us/reference/engine/STUDIO_VERSION
    curl -O https://s3.amazonaws.com/setup.roblox.com/VERSION-API-Dump.json
    python3 sharp-luau/tools/roblox-data.py ../creator-docs VERSION-API-Dump.json sharp-luau/data/roblox.txt

VERSION is the last word of that file, such as `version-f4c79f07a7ec40d0`. If the two lists differ in a new way, it says where: find out which one is right, and add a line with the reason to `sharp-luau/tools/roblox-corrections.txt`. Read the list of what is gone, because scripts that use it get an error from then on, and run `node tests/run.mjs accuracy`.

### The Windows program

`dist/ChatRuleChecker.exe` has the plugin inside, and is in Git. After a change to the plugin or the checker:

    node build-exe.mjs

It writes down in `dist/ChatRuleChecker.json` what the program was built from. `full` fails when that isn't the source
code any more. `node tests/exe-start.mjs` starts the program on Windows and uses it, with a made-up folder instead of
Studio's. It refuses to run while another checker runs.

## Where the tests are

| File | What it tests |
|---|---|
| `sharp-luau/tests/` | The checks, the language, the server and the command line |
| `tests/shared-tests.luau` | Parts of the plugin that need no window. They run in the stand-in and in the real Studio |
| `tests/plugin-tests.luau` | The finished plugin in a stand-in for Studio (`tests/fake-studio.luau`), against the real checker: press this, expect that on screen |
| `tests/studio-check.luau` | The finished plugin in the real Studio |
| `tests/accuracy/` | The accuracy lab: labelled examples, games and public projects. Its README explains it |
| `sharp-luau/tests/protocol.rs` | What the plugin and the program promise each other: versions, late messages, several windows, playtests |
| `sharp-luau/tests/context.rs` | The same text in each kind of script and place |
| `sharp-luau/tests/incremental.rs`, `stopping.rs` | After a change, the same findings as a complete check, with only the needed work, and how quickly a check stops |
| `sharp-luau/tests/sequences.rs` | Random work, checked in part and completely. `sequences/world.rs` is the game and what can happen to it, `play.rs` the windows and what is compared, `shrink.rs` makes a sequence shorter, `links.json` has a small game for each kind of fact, and `found/` what went wrong before |
| `sharp-luau/src/game/session/each_kind.rs` | For each kind of fact: change only that, and see exactly which scripts and steps are done again |
| `sharp-luau/tests/reasons.rs` | Why a call, a module or a value can't be followed: each reason of the list has cases, and no call of any test script is left without an answer |
| `sharp-luau/tests/same_names.rs` | Games with different variables that share a name, checked by word (as before) and by meaning, with what each of the two finds |
| `sharp-luau/tests/tree.rs` | The syntax tree: where each variable is written and read, what each kind of code does, and in which order. `support/tree.rs` checks that a tree holds together, for every script of the tests and for every damaged one of `robustness.rs` |
| `sharp-luau/tests/paths.rs` | The ways through a function: each kind of statement has a small map. `support/paths.rs` checks that a map holds together, for every script of the tests and for the damaged ones |
| `sharp-luau/tests/told.rs` | What a condition tells after a yes and after a no, each with a twin that tells nothing |
| `sharp-luau/tests/values.rs` | What a value can be. Each `print(x)` in a script asks, and `--> ` has the answer |
| `sharp-luau/tests/values_hold.rs` | Random scripts are looked at and then really run: every value that turns up has to be one that was said to be possible there. A script that shows a mistake is made short. `SEED` and `ROUNDS` choose others |
| `sharp-luau/tests/room.rs` | The closed room: each of its eight conditions, twelve ways to get out, and its limits |
| `sharp-luau/tests/modules.rs` | What scripts get from the modules that they require, and what makes it unknown |
| `sharp-luau/tests/games_hold.rs` | The same as `values_hold.rs` for random games with several modules that change each other |
| `sharp-luau/tests/gains.rs` | One planted mistake for each thing that the interpreter can do, with every setting, and the same code without the mistake. `-- --nocapture` prints the table |
| `sharp-luau/tests/because.rs` | The reasons for a value: which lines, in which order, with which words |
| `sharp-luau/tests/effects.rs` | What a function changes and whether it can fail, by hand and with random functions that really run |
| `sharp-luau/tests/loops.rs` | The five kinds of loops, with loops that look alike and are another kind |
| `sharp-luau/tests/work.rs` | How much a check does: scripts read, functions followed, and steps. The numbers have to be exactly the same |
| `sharp-luau/tests/memory.rs` | That the table of `--timings` finds at least nine tenths of the memory |
| `sharp-luau/tests/annotations.rs`, `declared.rs` | The types that people write: that the tree keeps them, which hints come from them, and where none may come |
| `sharp-luau/tests/api.rs` | What Roblox's lists say about a value, and that `data/roblox.txt` is whole and has all that the program goes by |
| `sharp-luau/tests/types_compared.rs`, `tests/types/` | Our hints next to official Luau's on 59 small scripts. `node tests/types/compare.mjs` asks the official program again |
| `sharp-luau/tools/roblox_data_test.py` | The program that makes `data/roblox.txt`, with two small lists. `tools-test.mjs` starts it |
| `sharp-luau/tests/names.rs` | The names that saved settings and other programs depend on, in `tests/stable-names.json` |
| `tests/agreement/` | Cases for comparing our interpreter with official Luau |
| `sharp-luau/tests/ulua.rs`, `tests/ulua/` | The option `ulua`, and the comparison of the parsers with official Luau |
| `tests/tools-test.mjs` | The programs that count and judge the other tests |

A new test goes next to its likes: `test(kind, name, body)`. Write it first, and see it fail.

The kinds: `unit`, `integration`, `end to end`, `user interface`, `accuracy`, `edge case`, `invalid input`, `randomized`,
`regression`, `persistence`, `compatibility`, `undo and redo`, `failure recovery`, `cancellation`, `concurrency`,
`lifecycle`, `performance`, `scalability`, `stress` and `memory`.

The stand-in is only as good as what we know about Studio. When the real Studio behaves differently, change the stand-in
first, so that a test fails.

## In the real Studio

    node build.mjs
    node tests/studio-test.mjs OUTPUT_FOLDER
    node tests/studio-run.mjs PATH/TO/sharp-luau

1. Copy `SelfTest.rbxmx` from the output folder into Studio's plugins folder.
2. Start `studio-run.mjs`, then open `TestGame.rbxlx` from the output folder in Studio. The test starts by itself.
3. Lines with `CRC` tell what passed. The run ends with `CRC DONE`.
4. Remove `SelfTest.rbxmx`.

The self-test only starts in its own test place, and uses its own port and settings. An installed plugin and its program
can stay as they are. `studio-run.mjs` stops its copy of the program halfway and starts it again, to test the recovery.

`node tests/run.mjs studio --program PATH/TO/sharp-luau` does the second half of this in one go, and also notices steps
that never reported. `node tests/run-all.mjs` runs the self-test in the stand-in. That finds mistakes in the self-test, but proves
nothing about Studio.

### On GitHub

`.github/workflows/test.yml` runs `ci` on Linux and `full` on Windows and a Mac after each push, and starts the Windows
program the way a person does. `night.yml` runs `overnight` for two hours each night, and `bench`. None of them have
Studio.

## A new release

1. Put the new version into `sharp-luau/Cargo.toml`, and write what's new in `CHANGELOG.md`. The plugin gets its version
   from there.
2. `node build-exe.mjs`, then `node tests/run.mjs ci`, and the self-test in the real Studio if the plugin changed.
3. Push it, and wait for the tests on GitHub.
4. Push a tag such as `v2.1.0` on that commit. `release.yml` starts the program on Windows once more and publishes the
   release with its checksums. It stops if the tag, the version, the text or the program don't belong together.

## How Studio behaves

Measured in Studio 0.751 on Windows, 2026-12-25. The stand-in does the same.

Undo (`ChangeHistoryService`):

- The history never has the text of a script in it: not with `UpdateSourceAsync`, `Source =` or `EditTextAsync`, not in
  a recording, and not with a waypoint before or after it. Undo then goes to the step before, and undoes that instead.
- Setting `Source` on a script that is open leaves the old text in the editor, and the next typed letter brings it back.
- A change that nobody recorded is undone together with the step before or after it. `SetWaypoint` ends the step, and
  makes none if nothing changed.
- What comes and goes in the same moment makes no step. An attribute that is set, and removed 0.1 seconds later in the
  same recording, does.
- Things with `Archivable = false` aren't in the history.
- `FinishRecording` with `Append` makes a step of its own, although the manual says that it joins the one before.
- `Cancel` puts things back, but not the text of scripts.
- `OnUndo` and `OnRedo` give the first name from `TryBeginRecording`. Quick steps arrive in the right order.
- A second recording can't start before the first one has ended.

Playtests:

- The game's scripts start before the plugins: 0.16 seconds on the server, and 0.57 for the player. `ScriptContext.Error`
  says nothing about errors from before.
- Only the server can send requests, also for plugins. The player's side needs a `RemoteEvent` to tell something.
- The server's output doesn't have the errors of the player's scripts.
- `LogService:GetLogHistory` has them: the error, then `Stack Begin`, a line for each place, and `Stack End`. It keeps
  the newest 512 lines, so in a game that prints more than that at once, the first errors can be lost.

- A playtest runs in the same process as the window that started it. `now - elapsedTime()` (when the process started) was
  the same for the window, the server and the player within 2 ms, and `os.clock() - elapsedTime()` within 3 ms. Two
  windows that were opened together differed by 18 ms in the first and 733 ms in the second.
- Nothing else tells which window a playtest belongs to: `PlaceId` and `GameId` are 0 in a game that isn't published,
  `JobId` is empty, and `game.Name` is "Game" on the server. Settings of plugins are shared by all windows, and the last
  writer wins.
- A test with several players opens new processes, so it doesn't lead back to its window. `EditModeActive` doesn't change
  either. The plugin shows nothing from such a test.
- A table that is used as a set of instances gives them in any order, and not the same one each time. Two runs of the self-test
  differed because of that.
- `Changed` on a script tells about `Enabled`, `RunContext` and `Name`. It also names `Source` when that is the same.

### Which scripts run where

Measured with one script of each kind in each place, in two windows. A script that is switched off never ran.

| Kind | Runs on | Where |
|---|---|---|
| `Script`, RunContext Legacy | server | Workspace and ServerScriptService, also inside models and tools. Copies in a player's Backpack, PlayerGui and character run on the server too. Not in StarterPlayerScripts, ReplicatedStorage, ServerStorage, ReplicatedFirst or Lighting |
| `Script`, RunContext Server | server | everywhere, also in ServerStorage. Twice in StarterGui, StarterPack and StarterCharacterScripts: the original and the copy |
| `Script`, RunContext Client | player | everywhere except ServerScriptService and ServerStorage. Twice in those three and in StarterPlayerScripts |
| `LocalScript` | player | ReplicatedFirst, and the copies in PlayerGui, Backpack, PlayerScripts and the character. Never in Workspace, a storage or a service for the server |

What the checks assume from this (`sharp-luau/src/game/side.rs`):

- The class and the RunContext decide between server and player, whatever the text says. A LocalScript in a place where it
  never runs still counts as a player's script: something may move it.
- A module can be used by both sides. Only one in ServerScriptService or ServerStorage counts as the server's.
- If the kind isn't known, as with files on the command line, `LocalPlayer` in the text means a player's script.
- A script that is switched off is checked like any other, and its problems say that it is off. Code can turn it on.

Windows of plugins:

- An automatically sized text gets no higher than the nearest parent with a fixed height, also in a scrolling frame.
- Rounded cards that are built on a hidden page can miss their background when the page is shown, until it scrolls. Their
  properties look normal. So the panel builds a page again when it changed while it was hidden.

## How the panel looks

    node tests/panel-pictures.mjs OUTPUT_FOLDER

draws the panel in a browser from the stand-in's objects: light and dark, narrow and wide, large text, messages and
questions. It needs Playwright. The pictures are good for finding mistakes, but Studio draws text a little differently.

The real thing: `studio-test.mjs` also writes `LookTest.rbxmx` and `LookGame.rbxlx`. Put the first into Studio's plugins
folder, open the second, and run

    node tests/studio-look.mjs PATH/TO/sharp-luau.exe STUDIO_PROCESS_ID OUTPUT_FOLDER

on Windows, at least two minutes after another test in Studio, because it also reads what Studio wrote just before. It
saves a picture of each state, and `CRC` lines tell about text that is cut off or hard to read. Look at the
pictures too: Studio can leave something out and still report it as shown. Remove `LookTest.rbxmx` afterwards.

## Do the tests notice a mistake?

`cargo-mutants` (a tool for developers, `cargo install cargo-mutants --locked`) changes our code in small ways, such as `||` into `&&`,
and runs the tests each time. It needs the whole checkout, so run it in a copy with `--in-place`:

    cd COPY/sharp-luau
    cargo mutants --in-place -f src/game/learn.rs -f src/game/follow.rs -f src/game/known.rs -- --test game --test accuracy

On 2026-12-25 the tests noticed 344 of 464 changes in these three files. The other 120 are places where a real mistake could hide,
or changes that make no difference, such as one that only skips a shortcut. It isn't a part of `overnight`: it takes about 20 minutes on 4 cores, and
somebody has to read its list. Run it after larger changes to these files, and look at what is new in `missed.txt`.

The same for what a session remembers: for each kind of fact in `game/whole.rs`, a copy of the program didn't write down
that a script asked for it. `each_kind.rs` notices all 27 kinds that are written down, and 1,000 random sequences notice 26.
The other one, `REGISTRAR`, is always asked for together with the function itself, so nothing is missed without it.
The sequences also notice when older messages are accepted, when a check answers about another state of the game, and when
what follows from the whole game is kept although scripts or functions changed places. Two mistakes are too rare for
1,000 sequences, and have a test of their own: a way between two scripts with one name and one line, and an empty line
after a script that stops in the middle.

    node tests/changes.mjs --rounds 40 --seed 1

changes 55 public projects at random, and compares the findings with those of a complete check after every change.

## Measuring

    node tests/run.mjs bench
    node tests/run.mjs bench --compare OLD/bench.json

The numbers are good to compare two versions on one computer. Times differ by some tens of percent on their own, so
`--compare` only fails when something takes more than double. `sharp-luau/tests/work.rs` counts the work instead, and
notices any change. `sharp-luau/benches/checker.rs` measures the checker, `tests/benchmark.luau` the plugin in
the stand-in, and the self-test prints times from the real Studio.

Five more ways to look closer:

    sharp-luau serve --timings
    cargo run --release --example findings -- --timings < LIST > findings.jsonl
    cargo run --release --example findings -- --reasons < LIST > findings.jsonl
    cargo run --release --example findings -- --loops < LIST > loops.tsv
    cargo bench --bench checker -- lost-lines LIST nevermore --timings
    cargo bench --bench checker -- modes 2000 balanced calculations

The first prints a table after each check that Studio asks for. `LIST` has the scripts of real projects, as described in
`sharp-luau/examples/findings.rs`. `--reasons` counts what can't be followed, and why. `--loops` lists all loops with their kind. `lost-lines` loses one line of a real project after the other.
`modes` measures how much time each setting of the interpreter takes: off, fast, balanced or deep, for a game that has little to work out (`ordinary`) or much (`calculations`). `INTERPRETER=off cargo test --test accuracy -- --nocapture` counts what is found with another setting. Then the saved lists differ, so it fails.

`sharp-luau/tests/memory.rs` counts all memory, and fails if the table misses more than a tenth of it.

**Measure the program for Windows too.** Something that is quick on Linux can be slow there: a value that belongs to a
thread (`thread_local!`) made every check many times slower, and no test on Linux saw it. With Wine and mingw-w64:

    cargo build --release --target x86_64-pc-windows-gnu --bench checker
    env -i PATH="$PATH" HOME=/tmp/wine WINEDEBUG=-all wine target/x86_64-pc-windows-gnu/release/**/checker-*.exe copies 5000

Compare with an older version in the same Wine. It isn't Windows, so the real Studio has the last word: its self-test fails
if checking 5,000 scripts takes more than 3.5 seconds.
