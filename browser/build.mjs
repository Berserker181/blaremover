// Builds the checker for a browser, an experiment that is no part of the plugin or its program: node browser/build.mjs
// The result is one file, test-results/browser/checker.html, that works without a server and can't send anything anywhere.
// It takes the Rust target wasm32-unknown-unknown, and wasm-bindgen (cargo install wasm-bindgen-cli --version 0.2.131).
import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const here = import.meta.dirname;
// The parser accepts code that is nested 1,000 deep. The usual megabyte isn't enough for that.
const STACK = 64 << 20;

function run(command, args, env = {}) {
	const { status, stderr, error } = spawnSync(command, args, { cwd: here, encoding: "utf8", env: { ...process.env, ...env } });
	if (status !== 0) throw new Error(`${command} ${args.join(" ")}\n${error?.message ?? stderr.slice(-3000)}`);
}

/** Gives the program as bytes, and the text of the worker that runs it. */
export function build() {
	const target = join(here, "target");
	run("cargo", ["build", "--release", "--locked", "--target", "wasm32-unknown-unknown"], { RUSTFLAGS: `-Clink-arg=-zstack-size=${STACK}`, CARGO_TARGET_DIR: target });
	const out = join(target, "bindgen");
	run("wasm-bindgen", ["--target", "no-modules", "--no-typescript", "--out-dir", out, join(target, "wasm32-unknown-unknown/release/browser_checker.wasm")]);
	const worker = readFileSync(join(out, "browser_checker.js"), "utf8") + readFileSync(join(here, "worker.js"), "utf8");
	return { wasm: readFileSync(join(out, "browser_checker_bg.wasm")), worker };
}

/** Puts everything into the page. */
export function page({ wasm, worker }) {
	const read = (name) => readFileSync(join(here, name), "utf8");
	const places = read("../tests/accuracy/places.mjs").replaceAll(/^export /gm, "");
	const parts = { PLACES: places, WORKER: JSON.stringify(worker).replaceAll("</", "<\\/"), WASM: JSON.stringify(wasm.toString("base64")) };
	return read("page.html").replace(/"%(PLACES|WORKER|WASM)%"/g, (_, name) => parts[name]);
}

if (import.meta.main ?? process.argv[1] === import.meta.filename) {
	const folder = join(here, "../test-results/browser");
	mkdirSync(folder, { recursive: true });
	const html = page(build());
	writeFileSync(join(folder, "checker.html"), html);
	console.log(`test-results/browser/checker.html, ${(html.length / 1e6).toFixed(1)} MB. Open it in a browser.`);
}
