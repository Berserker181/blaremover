# Testing

    node tests/run-all.mjs

builds the plugin and runs every test. While you work, run only what you need:

    node build.mjs
    cd sharp-luau
    cargo test --release --test game
    CRC_ONLY="undo" cargo test --release --test plugin -- --nocapture

## Where the tests are

| File | What it tests |
|---|---|
| `sharp-luau/tests/` | The checks, the language, the server and the command line |
| `tests/shared-tests.luau` | Parts of the plugin that need no window. They run in the stand-in and in the real Studio |
| `tests/plugin-tests.luau` | The finished plugin in a stand-in for Studio (`tests/fake-studio.luau`), against the real checker: press this, expect that on screen |
| `tests/studio-check.luau` | The finished plugin in the real Studio |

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

`node tests/run-all.mjs` also runs the self-test in the stand-in. That finds mistakes in the self-test, but proves
nothing about Studio.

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

## Measuring

    cd sharp-luau
    cargo test --release --test plugin -- --ignored --nocapture

The numbers are good to compare two versions on one computer. The self-test prints times from the real Studio.
