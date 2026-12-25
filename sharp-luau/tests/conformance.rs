//! Runs Luau's own conformance scripts. They are not part of this project:
//! set `LUAU_CONFORMANCE` to the folder `tests/conformance` of a Luau checkout,
//! and optionally `ONLY` to the names of the scripts to run.
//!
//!     LUAU_CONFORMANCE=../luau/tests/conformance cargo test --release --test conformance
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use sharp_luau::value::Value;
use sharp_luau::vm::{Limits, Vm};

/// Scripts that need something this interpreter does not have.
const SKIPPED: &[(&str, &str)] = &[
    ("classes", "experimental syntax that Roblox has not turned on"),
    ("iflocal", "experimental syntax that Roblox has not turned on"),
    ("whilelocal", "experimental syntax that Roblox has not turned on"),
    ("jit_inliner", "machine code generation, and experimental syntax"),
    ("native", "machine code generation"),
    ("native_atomic_calls", "machine code generation"),
    ("native_types", "machine code generation"),
    ("native_userdata", "machine code generation, and host functions of the C API"),
    ("coroutinehost", "host functions of the C API"),
    ("coverage", "host functions of the C API"),
    ("cyield", "host functions of the C API"),
    ("debugger", "host functions of the C API"),
    ("ndebug_upvalues", "host functions of the C API"),
    ("udata_direct", "host functions of the C API"),
    ("userdata", "host functions of the C API"),
    ("types", "needs the type checker's data"),
];

/// What the scripts expect the test program to define.
const PRELUDE: &[u8] = b"
function is_native_if_supported() return true end
function cxxthrow() error('oops', 0) end
function setblockallocations() end
maxcstack = 8000
";

/// Parts that test something else than the language, or that rely on details
/// of Luau's own implementation: script, first text, first text after the part.
const CUTS: &[(&str, &str, &str)] = &[
    // Expects a particular order of hash keys.
    ("basic", "assert((function() local a = {} for k,v in pairs({1, 2, 3, a=5", "\n\n"),
    ("basic", "-- some scripts rely on exact table traversal order", "\n\n"),
    ("tables", "-- check that tables with constant keys maintain", "do\n  -- any optimization"),
    ("iter", "-- yielding generalized iteration: C function", "\n-- "),
    // `__namecall`, which Luau does not officially support for scripts.
    ("basic", "-- namecall for userdata:", "\n\n"),
    // Callbacks of `coroutine.finally` cannot yield here.
    ("coroutine", "-- coroutine.finally (callback is allowed to yield", "\n-- "),
    // Measures the steps of an incremental collector.
    ("gc", "assert(dosteps(0) > 10)", "-- assert(collectgarbage(\"step\", 1000000)"),
    // Looks up globals while a script loads.
    ("gc", "-- explicit GC does not have effect during bytecode load", "-- testing userdata"),
    // Uses the C API.
    ("pcall", "-- resumeerror", "-- stack overflow needs"),
    ("tables", "-- test iteration with lightuserdata keys", "-- test __newindex-as-a-table"),
    // Makes the host run out of memory at a chosen moment.
    ("tables", "do\n  local t = {}\n\n  t[64] = \"item\"", "return \"OK\""),
    ("tables", "-- check that fast path for table lookup can't be tricked into", "\n-- "),
    // Uses methods that the test program gives to vectors.
    ("vector", "-- __index", "-- can't use vector with NaN"),
    ("vector", "assert(vector.create(1, 0, 0):Cross", "-- validate component"),
];

fn run(name: &str, source: &[u8]) -> Result<(), String> {
    let memory = if name == "pcall" { 8 << 20 } else { 2 << 30 };
    let mut vm = Vm::with_limits(Limits { steps: 200_000_000, memory, stress: std::env::var_os("STRESS").is_some() });
    let mut source = source.to_vec();
    for (_, first, after) in CUTS.iter().filter(|(script, ..)| *script == name) {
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

#[test]
fn conformance() {
    let Some(folder) = std::env::var_os("LUAU_CONFORMANCE").map(PathBuf::from) else {
        eprintln!("LUAU_CONFORMANCE is not set, nothing to run");
        return;
    };
    let only = std::env::var("ONLY").ok();
    let mut scripts: Vec<(String, Vec<u8>)> = std::fs::read_dir(folder)
        .expect("readable folder")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_stem()?.to_str()?.to_owned();
            let wanted = only.as_ref().is_none_or(|only| only.split(' ').any(|n| n == name));
            let skipped = only.is_none() && SKIPPED.iter().any(|(skipped, _)| *skipped == name);
            (path.extension()? == "luau" && wanted && !skipped).then(|| (name, std::fs::read(&path).ok()))
        })
        .filter_map(|(name, source)| Some((name, source?)))
        .collect();
    scripts.sort();
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(2, usize::from) {
            let work = || {
                while let Some((name, source)) = scripts.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let started = std::time::Instant::now();
                    let result = std::panic::catch_unwind(|| run(name, source)).unwrap_or(Err("PANIC".into()));
                    eprintln!("{name}: {:?}, {:.1} s", result, started.elapsed().as_secs_f64());
                    if let Err(message) = result {
                        failures.lock().expect("lock").insert(name.clone(), message);
                    }
                }
            };
            std::thread::Builder::new().stack_size(1 << 28).spawn_scoped(scope, work).expect("thread");
        }
    });
    let failures = failures.into_inner().expect("lock");
    for (name, message) in &failures {
        println!("{name}: {message}");
    }
    println!("{} of {} scripts passed", scripts.len() - failures.len(), scripts.len());
    assert!(failures.is_empty());
}
