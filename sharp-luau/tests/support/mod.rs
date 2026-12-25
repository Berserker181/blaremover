//! Runs test scripts that talk to the checker program as if they were the Studio plugin.

use sharp_luau::server::Server;
use sharp_luau::stdlib::enable_require;
use sharp_luau::value::Value;
use sharp_luau::vm::{Limits, Vm};

/// Runs a script from `tests/game`. Whenever it yields a path and a body, it gets the server's answer.
pub fn run(name: &str, source: &str) {
    let path = format!("{}/tests/game/{name}.luau", env!("CARGO_MANIFEST_DIR"));
    let source = source.to_owned();
    let work = move || {
        let mut vm = Vm::with_limits(Limits { memory: 2 << 30, ..Limits::default() });
        enable_require(&mut vm);
        let wrap = vm.load(b"return coroutine.wrap(...)", "wrap").expect("valid");
        let script = vm.load(source.as_bytes(), &path).unwrap_or_else(|errors| panic!("{path}: {errors:?}"));
        let script = vm.call(wrap, &[script]).unwrap_or_else(|_| panic!("a coroutine"))[0];
        let server = Server::default();
        let mut answer = Vec::new();
        loop {
            let request = vm.call(script, &answer).unwrap_or_else(|error| {
                vm.flush();
                let message = vm.to_bytes(error.value).unwrap_or_default();
                panic!("{path}: {}", String::from_utf8_lossy(&message))
            });
            vm.flush();
            let [path, body] = request[..] else { return };
            let mut text = |value: Value| {
                let bytes = vm.to_bytes(value).unwrap_or_else(|_| panic!("text"));
                String::from_utf8(bytes).expect("valid text")
            };
            let (status, body) = match server.answer(&text(path), &text(body), |_| ()) {
                Ok(body) => (200.0, body.to_string()),
                Err((status, why)) => (status.into(), format!("{{\"error\":\"{why}\"}}")),
            };
            answer = vec![Value::Number(status), vm.string_value(body.as_bytes())];
        }
    };
    let thread = std::thread::Builder::new().stack_size(256 << 20).spawn(work).expect("a thread");
    if let Err(panic) = thread.join() {
        std::panic::resume_unwind(panic);
    }
}
