//! Runs Luau's own conformance scripts. They are not part of this project. The easy way, which gets them first:
//!
//!     node tests/run.mjs conformance
//!
//! By hand, set `LUAU_CONFORMANCE` to the folder `tests/conformance` of a Luau checkout. Without it, this fails.
//! `ONLY` has the names of the scripts to run, `STRESS=1` collects garbage at every chance, and `DUMP` is a folder for
//! the scripts as they are run.
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use sharp_luau::value::Value;
use sharp_luau::vm::{Limits, Vm};

/// How many scripts the version in `tests/luau.json` has. Fewer would mean that something wasn't tested.
const SCRIPTS: usize = 58;

/// Scripts that can't pass here: why, and how they fail. They run anyway, to notice when that changes.
const UNSUPPORTED: &[(&str, &str, &str)] = &[
    ("classes", "experimental syntax that Roblox has not turned on", "error: Incomplete statement"),
    ("jit_inliner", "machine code generation, and experimental syntax", "class InlinedPoint"),
    (
        "native",
        "OUR GAP: more than 250 registers in a function (Luau allows 255). And machine code generation",
        "Out of registers",
    ),
    ("native_atomic_calls", "machine code generation", "native_atomic_calls.luau:17: attempt to call a nil value"),
    ("native_types", "machine code generation", "native_types.luau:6: assertion failed!"),
    ("types", "needs the type checker's data", "_G missing from type information"),
];

/// Scripts that need functions of Luau's own test program, which is written in C++.
const HOST: &[(&str, &str, &str)] = &[
    ("coroutinehost", HOST_WHY, "coroutinehost.luau:22: attempt to call a nil value"),
    ("coverage", HOST_WHY, "coverage.luau:49: attempt to call a nil value"),
    ("cyield", HOST_WHY, "cyield.luau:27: invalid argument"),
    ("debugger", HOST_WHY, "debugger.luau:11: attempt to call a nil value"),
    ("native_userdata", HOST_WHY, "native_userdata.luau:23: attempt to call a nil value"),
    ("ndebug_upvalues", HOST_WHY, "attempt to yield from outside a coroutine"),
    ("udata_direct", HOST_WHY, "udata_direct.luau:9: attempt to call a nil value"),
    ("userdata", HOST_WHY, "userdata.luau:7: attempt to call a nil value"),
];

const HOST_WHY: &str = "functions of Luau's C++ test program";

/// What the scripts expect the test program to define.
const PRELUDE: &[u8] = b"
function is_native_if_supported() return true end
function cxxthrow() error('oops', 0) end
function setblockallocations() end
maxcstack = 8000
";

/// A part of a script that is left out.
struct Cut {
    script: &'static str,
    /// Its first text, and the first text after it.
    from: &'static str,
    to: &'static str,
    why: &'static str,
    /// How the script fails with this part in it.
    fails: &'static str,
}

const fn cut(
    script: &'static str,
    from: &'static str,
    to: &'static str,
    why: &'static str,
    fails: &'static str,
) -> Cut {
    Cut { script, from, to, why, fails }
}

/// Parts that test something else than the language, or that rely on details of Luau's own implementation. Each one is
/// also tried on its own, to notice when it no longer has to be left out.
const CUTS: &[Cut] = &[
    cut(
        "basic",
        "assert((function() local a = {} for k,v in pairs({1, 2, 3, a=5",
        "\n\n",
        ORDER,
        "basic.luau:249: assertion",
    ),
    cut("basic", "-- some scripts rely on exact table traversal order", "\n\n", ORDER, "basic.luau:308: assertion"),
    cut(
        "tables",
        "-- check that tables with constant keys maintain",
        "do\n  -- any optimization",
        ORDER,
        "tables.luau:826: assertion",
    ),
    cut("iter", "-- yielding generalized iteration: C function", "\n-- ", C_API, "iter.luau:440: assertion"),
    cut(
        "basic",
        "-- namecall for userdata:",
        "\n\n",
        "`__namecall`, which Luau doesn't officially support for scripts",
        "attempt to index userdata with 'Foo'",
    ),
    cut(
        "coroutine",
        "-- coroutine.finally (callback is allowed to yield",
        "\n-- ",
        "OUR GAP: callbacks of `coroutine.finally` can't yield",
        "coroutine.luau:637: assertion",
    ),
    cut(
        "gc",
        "assert(dosteps(0) > 10)",
        "-- assert(collectgarbage(\"step\", 1000000)",
        "the steps of an incremental collector",
        "gc.luau:98: assertion",
    ),
    cut(
        "gc",
        "-- explicit GC does not have effect during bytecode load",
        "-- testing userdata",
        "globals that are looked up while a script loads",
        "gc.luau:262: assertion",
    ),
    cut("pcall", "-- resumeerror", "-- stack overflow needs", C_API, "pcall.luau:152: attempt to call a nil value"),
    cut(
        "tables",
        "-- test iteration with lightuserdata keys",
        "-- test __newindex-as-a-table",
        C_API,
        "tables.luau:727: attempt to call a nil value",
    ),
    cut(
        "tables",
        "do\n  local t = {}\n\n  t[64] = \"item\"",
        "return \"OK\"",
        "a host that runs out of memory at a chosen moment",
        "tables.luau:984: attempt to call a nil value",
    ),
    cut(
        "tables",
        "-- check that fast path for table lookup can't be tricked into",
        "\n-- ",
        C_API,
        "tables.luau:810: attempt to call a nil value",
    ),
    cut("vector", "-- __index", "-- can't use vector with NaN", VECTOR, "index vector with 'Magnitude'"),
    cut("vector", "assert(vector.create(1, 0, 0):Cross", "-- validate component", VECTOR, "index vector with 'Cross'"),
];
const ORDER: &str = "a particular order of hash keys";
const C_API: &str = "functions of the C API";
const VECTOR: &str = "methods that Luau's test program gives to vectors";

/// Runs a script without its `CUTS`, or with all but `keep`.
fn run(name: &str, source: &[u8], keep: Option<&Cut>) -> Result<(), String> {
    let memory = if name == "pcall" { 8 << 20 } else { 2 << 30 };
    let mut vm = Vm::with_limits(Limits { steps: 200_000_000, memory, stress: std::env::var_os("STRESS").is_some() });
    let mut source = source.to_vec();
    for cut in CUTS.iter().filter(|cut| cut.script == name && !keep.is_some_and(|keep| std::ptr::eq(keep, *cut))) {
        let (first, after) = (cut.from, cut.to);
        let text = String::from_utf8_lossy(&source).into_owned();
        let start = text.find(first).ok_or(format!("no longer contains {first}"))?;
        let end = start + text[start..].find(after).ok_or(format!("no longer contains {after}"))?;
        source = [&text[..start], &text[end..]].concat().into_bytes();
    }
    if let Some(folder) = std::env::var_os("DUMP") {
        std::fs::write(PathBuf::from(folder).join(name), &source).map_err(|e| e.to_string())?;
    }
    let (name, source) = (&format!("{name}.luau"), source.as_slice());
    vm.set_output(std::io::sink());
    let prelude = vm.load(PRELUDE, "prelude").map_err(|_| "prelude")?;
    vm.call(prelude, &[]).map_err(|_| "prelude")?;
    // The scripts get their own table of globals, on top of the built-in ones.
    let load = b"local env = setmetatable({}, { __index = getfenv() }) env._G = env setfenv(0, env)";
    let load = vm.load(load, "load").map_err(|_| "load")?;
    vm.call(load, &[]).map_err(|_| "load")?;
    let script = vm.load(source, name).map_err(|errors| {
        let lines = sharp_luau::diag::LineMap::new(source);
        errors.iter().map(|e| sharp_luau::diag::render(name, source, &lines, e)).collect::<String>()
    })?;
    match vm.call(script, &[]) {
        Ok(results) => match results.first() {
            Some(Value::Str(id)) if vm.heap.bytes(*id) == b"OK" => Ok(()),
            _ => Err("did not return OK".into()),
        },
        Err(error) => {
            let mut text = String::from_utf8_lossy(&vm.to_bytes(error.value).unwrap_or_default()).into_owned();
            for entry in &error.traceback {
                text += &format!("\n    {}:{} {}", entry.source, entry.line, entry.function.as_deref().unwrap_or(""));
            }
            Err(text)
        }
    }
}

/// One run of a script, and what should come of it.
struct Job<'a> {
    name: &'a str,
    source: &'a [u8],
    kind: &'static str,
    keep: Option<&'static Cut>,
    why: &'static str,
    /// The error that is expected. `None` if it has to pass.
    fails: Option<&'static str>,
}

/// The scripts in the folder. Whatever is missing is a failure, so that nothing is left out silently.
fn scripts() -> Vec<(String, Vec<u8>)> {
    let folder = std::env::var_os("LUAU_CONFORMANCE").filter(|folder| !folder.is_empty()).map(PathBuf::from).expect(
        "LUAU_CONFORMANCE is not set, so NOTHING WAS TESTED. `node tests/run.mjs conformance` gets the scripts and sets it",
    );
    let mut scripts = Vec::new();
    for entry in std::fs::read_dir(&folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display())) {
        let path = entry.expect("an entry").path();
        if path.extension().is_some_and(|extension| extension == "luau") {
            let name = path.file_stem().and_then(|name| name.to_str()).expect("a plain name").to_owned();
            scripts.push((name, std::fs::read(&path).expect("a readable script")));
        }
    }
    scripts.sort();
    assert_eq!(scripts.len(), SCRIPTS, "scripts in {}. Is it the version in tests/luau.json?", folder.display());
    let listed = UNSUPPORTED.iter().chain(HOST).map(|(name, ..)| *name).chain(CUTS.iter().map(|cut| cut.script));
    for name in listed {
        assert!(scripts.iter().any(|(script, _)| script == name), "{name} is listed here, but there is no such script");
    }
    scripts
}

/// Prints a line for each run: `CONFORMANCE`, the result, the kind, the script and the details, with tabs between
/// them. tests/run.mjs counts them.
#[test]
fn conformance() {
    let scripts = scripts();
    let only = std::env::var("ONLY").ok();
    let only: Option<Vec<&str>> = only.as_ref().map(|only| only.split_whitespace().collect());
    for name in only.iter().flatten() {
        assert!(scripts.iter().any(|(script, _)| script == name), "ONLY: there is no script {name}");
    }
    let mut jobs = Vec::new();
    for (name, source) in &scripts {
        if only.as_ref().is_some_and(|only| !only.contains(&name.as_str())) {
            println!("CONFORMANCE\tskipped\tnot asked for\t{name}\t");
            continue;
        }
        let known = |list: &'static [(&str, &str, &str)]| list.iter().find(|(listed, ..)| listed == name);
        let (kind, why, fails) = if let Some((_, why, fails)) = known(UNSUPPORTED) {
            ("unsupported", *why, Some(*fails))
        } else if let Some((_, why, fails)) = known(HOST) {
            ("host", *why, Some(*fails))
        } else if CUTS.iter().any(|cut| cut.script == name) {
            ("modified", "", None)
        } else {
            ("original", "", None)
        };
        jobs.push(Job { name, source, kind, keep: None, why, fails });
        // STRESS changes how these fail, and says nothing new about them.
        if std::env::var_os("STRESS").is_some() {
            continue;
        }
        jobs.extend(CUTS.iter().filter(|cut| cut.script == name).map(|cut| Job {
            name,
            source,
            kind: "cut",
            keep: Some(cut),
            why: cut.why,
            fails: Some(cut.fails),
        }));
    }
    let next = AtomicUsize::new(0);
    let wrong = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(2, usize::from) {
            let work = || {
                while let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let started = std::time::Instant::now();
                    let result = std::panic::catch_unwind(|| run(job.name, job.source, job.keep));
                    let result = result.unwrap_or(Err("PANIC".into()));
                    let (verdict, detail) = match (&result, job.fails) {
                        (Ok(()), None) => ("passed", String::new()),
                        (Err(error), Some(fails)) if error.contains(fails) => ("expected failure", error.clone()),
                        (Err(error), _) => ("FAILED", error.clone()),
                        (Ok(()), Some(_)) => ("PASSED UNEXPECTEDLY", "take it off the list in conformance.rs".into()),
                    };
                    if verdict != "passed" && verdict != "expected failure" {
                        wrong.fetch_add(1, Ordering::Relaxed);
                    }
                    let detail = if job.why.is_empty() { detail } else { format!("{}: {detail}", job.why) };
                    let detail = detail.replace(['\n', '\t'], " ");
                    let took = started.elapsed().as_secs_f64();
                    println!("CONFORMANCE\t{verdict}\t{}\t{}\t{took:.1} s {detail}", job.kind, job.name);
                }
            };
            std::thread::Builder::new().stack_size(1 << 28).spawn_scoped(scope, work).expect("thread");
        }
    });
    let wrong = wrong.into_inner();
    println!("{} of {} runs as expected", jobs.len() - wrong, jobs.len());
    assert_eq!(wrong, 0, "runs that didn't go as expected");
}
