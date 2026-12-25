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

## Measuring

    cd sharp-luau
    cargo test --release --test plugin -- --ignored --nocapture

The numbers are good to compare two versions on one computer. The self-test prints times from the real Studio.
