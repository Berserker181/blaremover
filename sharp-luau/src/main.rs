//! The command-line program.

use std::fmt::Write as _;
use std::io::{IsTerminal as _, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use sharp_luau::budget::{self, Budget};
use sharp_luau::diag::{render, Diagnostic, LineMap, Severity};
use sharp_luau::game::timings;
use sharp_luau::json::{map, Json};
use sharp_luau::lint;
use sharp_luau::room::Mode;
use sharp_luau::server::{self, Server};
use sharp_luau::stdlib::enable_require;
use sharp_luau::studio;
use sharp_luau::vm::{Limits, LuaError, Vm};

const USAGE: &str = "\
Checks Roblox games for the Studio plugin, finds errors in Luau scripts, and
runs plain Luau scripts.

Usage:
  sharp-luau check [--json] [--strict] [--errors] [--interpreter MODE] PATH...
  sharp-luau run [--steps N] [--memory MEGABYTES] [--no-optimize] FILE [ARGUMENT...]
  sharp-luau rules
  sharp-luau serve [--port N] [--timings]
  sharp-luau

serve   Checks games for the Studio plugin, until it is closed.
        Without a command it does the same, but first puts the plugin into Roblox
        Studio. So a double click is all it takes.
          --port     another port, for tests. The plugin uses 34910
          --timings  after each check, show where its time and memory went
check   Looks for mistakes without running anything. PATH is a script, a folder
        (searched for .luau and .lua files), or - for standard input.
          --json     print one JSON object per problem and line
          --strict   exit with 1 for warnings too
          --errors   leave out warnings
          --interpreter
                     what small safe pieces may be worked out: off, fast (sums and
                     Luau's own functions), balanced (functions of the script too,
                     the default), or deep (with higher limits)
run     Runs a script. It has the language and its libraries, but no `game`.
          --steps    stop after this many loop rounds and calls (default no limit)
          --memory   the most memory that values may use (default 1024)
          --no-optimize
                     work out powers such as `x ^ 0.5` like Luau's level 0
rules   Lists the rules. A line `--!nolint RULE` at the top of a script turns
        one off, and `--!nolint` all of them.

Exit status: 0 if all is well, 1 if errors were found or the script failed,
2 if the program could not do what was asked.
";

fn main() -> ExitCode {
    // Scripts can nest deeply, which takes more than the usual stack.
    let run = std::thread::Builder::new().stack_size(1 << 28).spawn(|| {
        let args: Vec<String> = std::env::args().skip(1).collect();
        match args.split_first() {
            Some((command, rest)) => match command.as_str() {
                "check" => check(rest),
                "run" => run(rest),
                "rules" => rules(),
                "serve" => {
                    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
                    let (rest, measures) = match rest[..] {
                        [ref rest @ .., "--timings"] | ["--timings", ref rest @ ..] => (rest, true),
                        ref rest => (rest, false),
                    };
                    let port = match rest {
                        [] => server::PORT,
                        ["--port", port] => match port.parse() {
                            Ok(port) if port > 0 => port,
                            _ => return Err("--port needs a number from 1 to 65535".into()),
                        },
                        _ => return Err("serve takes nothing but --port, a number, and --timings".into()),
                    };
                    if measures {
                        timings::turn_on();
                    }
                    serve(port)
                }
                "help" | "-h" | "--help" => print(USAGE),
                "-V" | "--version" => print(concat!("sharp-luau ", env!("CARGO_PKG_VERSION"), "\n")),
                _ => Err(format!("unknown command '{command}'\n\n{USAGE}")),
            },
            None => {
                print(&format!("{}\n\n", studio::install_and_tell()))?;
                serve(server::PORT)
            }
        }
    });
    match run.map(std::thread::JoinHandle::join) {
        Ok(Ok(Ok(true))) => ExitCode::SUCCESS,
        Ok(Ok(Ok(false))) => ExitCode::from(1),
        Ok(Ok(Err(message))) => {
            eprintln!("{}", message.trim_end());
            ExitCode::from(2)
        }
        _ => ExitCode::from(2),
    }
}

/// `Ok(false)` means that errors were found.
type Outcome = Result<bool, String>;

/// Writes to standard output. A reader that has gone away is not an error.
fn print(text: &str) -> Outcome {
    match std::io::stdout().write_all(text.as_bytes()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(format!("cannot write the output: {e}")),
        _ => Ok(true),
    }
}

fn rules() -> Outcome {
    let mut out = String::new();
    for (rule, about) in lint::RULES {
        let _ = writeln!(out, "{rule:22}{about}");
    }
    print(&out)
}

// ------------------------------------------------------------------ serving

fn serve(port: u16) -> Outcome {
    let listeners = match server::listen(port) {
        Ok(listeners) => listeners,
        Err(error) => {
            let reason = if error.kind() == std::io::ErrorKind::AddrInUse {
                "It is already running, probably in another window. You can close this one.".into()
            } else {
                format!("It could not start: {error}")
            };
            // After a double click, the window closes as soon as the program ends.
            if std::io::stdin().is_terminal() {
                eprintln!("{reason}\nPress Enter to close.");
                let _ = std::io::stdin().read_line(&mut String::new());
                return Ok(false);
            }
            return Err(reason);
        }
    };
    print("Ready. In Roblox Studio, open your game. Then open the Plugins tab and click \"Check game\".\nKeep this window open while you use the plugin.\n")?;
    Server::default().run(&listeners, |line| {
        let _ = print(&format!("{line}\n"));
    });
    Ok(true)
}

// ----------------------------------------------------------------- checking

fn check(args: &[String]) -> Outcome {
    let (mut json, mut strict, mut errors_only) = (false, false, false);
    let mut mode = None;
    let mut paths = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--interpreter" => {
                let name = args.next().map_or("", String::as_str);
                mode = Some(Mode::named(name).ok_or("--interpreter needs off, fast, balanced or deep")?);
            }
            "--json" => json = true,
            "--strict" => strict = true,
            "--errors" => errors_only = true,
            option if option.starts_with("--") => return Err(format!("unknown option '{option}'")),
            path => paths.push(PathBuf::from(path)),
        }
    }
    if paths.is_empty() {
        return Err("check needs a script or a folder".into());
    }
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            let before = files.len();
            find_scripts(&path, &mut files)?;
            if files.len() == before {
                return Err(format!("no .luau or .lua files in {}", path.display()));
            }
        } else {
            files.push(path);
        }
    }
    let budget = Arc::new(Budget::with_mode(mode.unwrap_or_default()));
    let (mut errors, mut warnings) = (0, 0);
    for file in &files {
        let source = read(file)?;
        let name = if file.as_os_str() == "-" { "stdin".into() } else { file.display().to_string() };
        let found = budget::within(&budget, || lint::check(&source));
        let mut found = found.map_err(|over| format!("{name}: {over:?}"))?;
        found.retain(|d| !errors_only || d.severity == Severity::Error);
        let lines = LineMap::new(&source);
        let mut out = String::new();
        for diagnostic in &found {
            match diagnostic.severity {
                Severity::Error => errors += 1,
                Severity::Warning => warnings += 1,
            }
            if json {
                out += &to_json(&name, &lines, diagnostic);
            } else {
                out += &render(&name, &source, &lines, diagnostic);
            }
            out.push('\n');
        }
        print(&out)?;
    }
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let files = count(files.len(), "file");
    eprintln!("{}, {} in {files}", count(errors, "error"), count(warnings, "warning"));
    if mode.is_some() {
        let counts = budget.counts();
        eprintln!(
            "The interpreter tried {} pieces: {} gave a value, {} always fail",
            counts.known + counts.failed,
            counts.known,
            counts.failed
        );
    }
    Ok(errors == 0 && !(strict && warnings > 0))
}

/// Collects the scripts in a folder. Hidden folders and links are left out.
fn find_scripts(folder: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let problem = |e: std::io::Error| format!("cannot read {}: {e}", folder.display());
    let mut entries = std::fs::read_dir(folder).map_err(problem)?.collect::<Result<Vec<_>, _>>().map_err(problem)?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let kind = entry.file_type().map_err(problem)?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let hidden = name.starts_with('.');
        // Type definition files are not scripts.
        let definitions = name.ends_with(".d.luau") || name.ends_with(".d.lua");
        if kind.is_dir() && !hidden {
            find_scripts(&path, files)?;
        } else if kind.is_file() && !definitions && path.extension().is_some_and(|e| e == "luau" || e == "lua") {
            files.push(path);
        }
    }
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let mut source = Vec::new();
    let result = if path.as_os_str() == "-" {
        std::io::stdin().read_to_end(&mut source).map(|_| ())
    } else {
        std::fs::read(path).map(|bytes| source = bytes)
    };
    result.map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if source.len() > u32::MAX as usize / 2 {
        return Err(format!("{} is too large", path.display()));
    }
    Ok(source)
}

/// The number of what `--json` prints. It goes up when a field is renamed, removed, or means something else.
const SCHEMA: usize = 1;

fn to_json(file: &str, lines: &LineMap, diagnostic: &Diagnostic) -> String {
    let (line, column) = lines.position(diagnostic.span.start);
    let (end_line, end_column) = lines.position(diagnostic.span.end);
    let severity = match diagnostic.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    let number = |n: u32| Json::Number(n.into());
    let problem = map([
        ("schema", SCHEMA.into()),
        ("file", file.into()),
        ("line", number(line)),
        ("column", number(column)),
        ("endLine", number(end_line)),
        ("endColumn", number(end_column)),
        ("severity", severity.into()),
        ("rule", diagnostic.rule.into()),
        ("message", diagnostic.message.as_str().into()),
    ]);
    problem.to_string()
}

// ------------------------------------------------------------------ running

fn run(args: &[String]) -> Outcome {
    let mut limits = Limits::default();
    let mut optimize = true;
    let mut rest = args.iter();
    let file = loop {
        let Some(arg) = rest.next() else { return Err("run needs a script".into()) };
        let mut number = |name: &str| {
            let value = rest.next().and_then(|value| value.parse::<u64>().ok()).filter(|n| *n > 0);
            value.ok_or(format!("{name} needs a whole number above 0"))
        };
        match arg.as_str() {
            "--steps" => limits.steps = number("--steps")?,
            "--memory" => limits.memory = (number("--memory")?.min(1 << 20) as usize) << 20,
            "--no-optimize" => optimize = false,
            option if option.starts_with("--") => return Err(format!("unknown option '{option}'")),
            path => break PathBuf::from(path),
        }
    };
    let source = read(&file)?;
    let name = file.display().to_string();
    let mut vm = Vm::with_limits(limits);
    vm.set_optimize(optimize);
    enable_require(&mut vm);
    let function = match vm.load(&source, &name) {
        Ok(function) => function,
        Err(errors) => {
            let lines = LineMap::new(&source);
            for error in &errors {
                eprintln!("{}", render(&name, &source, &lines, error));
            }
            return Ok(false);
        }
    };
    let args: Vec<_> = rest.map(|arg| vm.string_value(arg.as_bytes())).collect();
    let result = vm.call(function, &args);
    vm.flush();
    match result {
        Ok(_) => Ok(true),
        Err(error) => {
            eprint!("{}", explain(&mut vm, &error, &name, &source));
            Ok(false)
        }
    }
}

/// Shows an error of a running script, with the line it is from.
fn explain(vm: &mut Vm, error: &LuaError, name: &str, source: &[u8]) -> String {
    let message = match vm.to_bytes(error.value) {
        Ok(text) => String::from_utf8_lossy(&text).into_owned(),
        Err(_) => "an error value that cannot be shown".into(),
    };
    let mut out = format!("error: {message}\n");
    if let Some(entry) = error.traceback.iter().find(|entry| entry.source == name) {
        let text = source.split(|b| *b == b'\n').nth(entry.line.saturating_sub(1) as usize).unwrap_or_default();
        let _ = writeln!(out, "{} | {}", entry.line, String::from_utf8_lossy(text).trim_end());
    }
    for entry in &error.traceback {
        let function = entry.function.as_deref().map(|name| format!(" in function '{name}'")).unwrap_or_default();
        let _ = writeln!(out, "  at {}:{}{function}", entry.source, entry.line);
    }
    out
}
