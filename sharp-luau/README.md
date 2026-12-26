# sharp-luau

The checker behind the [Studio plugin](../README.md), and an error finder and
interpreter for Luau, the language of Roblox scripts. Written from scratch in Rust, without `unsafe` code; the
compiler refuses any (`unsafe_code = "forbid"`). It uses two small libraries, only for Windows:
`win-msgbox` for the message after installing, and `winresource` for the icon.

## Use

Install [Rust](https://rustup.rs) 1.91 or newer, then in this folder:

    cargo build --release

The program is `target/release/sharp-luau` (`sharp-luau.exe` on Windows). `ChatRuleChecker` next to it
is what Windows users download: only the part for the Studio plugin, without a window.

    sharp-luau                      # checks games for the Studio plugin
    sharp-luau check src            # every .luau and .lua file in a folder
    sharp-luau check --errors a.luau
    sharp-luau run script.luau
    sharp-luau rules                # what `check` looks for

Without a command it puts the plugin into Roblox Studio and then waits for it, on `localhost:34910`. Only programs on
the same computer can reach it, and it refuses requests from web pages. `sharp-luau serve --port 34911` uses another port, for tests.
`src/server.rs` describes the requests.

`check` only reads scripts, it never runs them:

    shop.luau:3:6: error: Part has no member 'Colour'; did you mean 'Color'? [UnknownMember]
    3 | door.Colour = red
      |      ^^^^^^

An **error** fails whenever that line is reached. A **warning** runs, but
probably not as intended. The exit status is 1 if there are errors (with
`--strict`, also for warnings), and `--json` prints one object per problem for
other programs to read. `--!nolint RuleName` at the top of a script turns a
rule off, as in Roblox Studio.

`run` executes a script with the language and its standard libraries. There is
no `game`, `workspace` or `task`, so it suits logic that does not touch Roblox.
`require("./file")` loads files; `--steps` and `--memory` set limits.

## In a Rust program

```rust
use sharp_luau::{lint, value::Value, vm::{Limits, Vm}};

let source = b"local price = ... return price * 2";
assert!(lint::check(source).is_empty());

let limits = Limits { steps: 1_000_000, memory: 64 << 20, ..Limits::default() };
let mut vm = Vm::with_limits(limits);
let function = vm.load(source, "price").expect("no syntax errors");
let results = vm.call(function, &[Value::Number(21.0)]).expect("no error");
assert!(matches!(results[..], [Value::Number(n)] if n == 42.0));
```

Scripts run this way cannot reach files, the network or other programs.

## A second parser, optional

    cargo build --release --features ulua

This adds the parser of [Ulua](https://github.com/webc-site/ulua), a Rust port of Roblox's own Luau. It is asked only
about scripts that the parser here can't read. A script is then called broken only if both refuse it, and the mistake is
described as in Studio. It is off by default, because Ulua is young and contains `unsafe` code, and so far no script was
found that only Ulua reads correctly. `src/ulua.rs` says more, and `node ../tests/run.mjs ulua` compares the two parsers.

## Differences from Roblox's Luau

- `pairs` visits keys that are not in a list in the order they were added.
  Luau's order is different, and scripts should not rely on either.
- Types are not checked before a script runs. `check` gives hints where a script doesn't fit its own types, but it is
  no complete type checker as `luau-analyze` is. `../docs/design.md` lists what it leaves out.
- Local time is UTC in `os.date`.
- `utf8.graphemes` and the `nfc`/`nfd` functions are missing.
- Syntax that Luau only has as an experiment, such as `class`, is refused.
- `export local`, `export const` and `export function` are read by `check`, but `run` doesn't know them yet.
- It interprets code and has no machine code generation, so it is slower.

`check` knows Roblox's classes, services, enums and data types from two lists of Roblox:
[its engine reference](https://github.com/Roblox/creator-docs) and the API dump of the same version of Studio. The first
lines of `data/roblox.txt` say which version. To renew it, see `tools/roblox-data.py`: it stops if the two lists don't
agree and `tools/roblox-corrections.txt` doesn't say which one is right, and shows what is new, gone or outdated.
The type of a value is often unknown without running a script, so `check`
finds many mistakes, not all.

## Tests

    cargo test --release

Luau's own test scripts are not included. This gets them and runs them:

    node ../tests/run.mjs conformance

`tests/conformance.rs` lists the scripts and parts that are left out, and why. `../docs/testing.md` has the other kinds
of tests.

## Layout

- `src/lexer.rs`, `src/parser.rs`, `src/ast.rs`: from text to a syntax tree
- `src/lint/`: the error finder
- `src/game/`: the checks for whole games
- `src/server.rs`, `src/json.rs`: the connection to the Studio plugin
- `src/studio.rs`: puts the plugin into Studio
- `src/compile.rs`, `src/code.rs`: from the tree to instructions
- `src/vm.rs`: runs the instructions; calls, errors and coroutines
- `src/heap.rs`, `src/table.rs`, `src/value.rs`: values and the garbage collector
- `src/stdlib/`: `string`, `table`, `math` and the other libraries
- `src/main.rs`: the command-line program

## Credits

`NOTICE` names the work this project builds on. The project itself is licensed
under MIT or Apache-2.0, at your choice, like the repository it is in.
