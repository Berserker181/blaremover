// Runs one kind of test and says exactly what was tested and what was not.
// Usage: node tests/run.mjs <quick|full|studio|conformance|random|accuracy|bench|overnight|ci> [options]
// docs/testing.md explains each one. Reports and the output of every step go to test-results/.
//
// The status is 0 only if everything that was asked for ran and passed, 1 if something failed, and 3 if nothing failed
// but something could not run.
import { spawn, spawnSync } from "node:child_process";
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { cpus, platform, release, tmpdir, totalmem } from "node:os";
import { join, relative, resolve } from "node:path";
import { parseArgs } from "node:util";
import { conformanceTotals, countTests, scriptsHash, studioTotals } from "./count.mjs";
import { exeProblem } from "./exe.mjs";

const root = join(import.meta.dirname, "..");
const rust = join(root, "sharp-luau");
// Another folder keeps the reports of a real run when tests/tools-test.mjs starts this program.
const results = process.env.CRC_RESULTS ?? join(root, "test-results");
const failures = join(results, "failures");
const read = (name) => readFileSync(join(root, name), "utf8");
const MINUTE = 60 * 1000;

const { positionals, values: options } = parseArgs({
	allowPositionals: true,
	options: {
		only: { type: "string" }, // conformance: the scripts to run
		rounds: { type: "string" }, // random: how many damaged scripts
		seed: { type: "string" }, // random: the first one
		hours: { type: "string", default: "8" }, // overnight
		large: { type: "boolean", default: false }, // bench: also 10,000 and 20,000 scripts
		compare: { type: "string" }, // bench: an earlier bench.json
		program: { type: "string" }, // studio: the sharp-luau program
		without: { type: "string", multiple: true, default: [] }, // full: leave this step out on purpose
	},
});
const [suite] = positionals;

// Steps ---------------------------------------------------------------------------------------------------------------

const steps = [];
const quote = (word) => (/^[\w./:=@,-]+$/.test(word) ? word : JSON.stringify(word));

/** Notes a step without a command, such as one that can't run here. */
function note(name, status, detail) {
	steps.push({ name, status, detail });
	console.log(`${status.padEnd(8)} ${name}${detail ? `: ${detail}` : ""}`);
	return status === "passed";
}

/** Stops a program and the ones it started, such as the test that Cargo runs. */
function stop({ pid }) {
	if (platform() === "win32") spawnSync("taskkill", ["/pid", `${pid}`, "/t", "/f"]);
	else process.kill(-pid, "SIGKILL");
}

/**
 * Runs a program. Its output goes to a file, and also to the screen if it fails.
 * `memoryGB` ends it, on Linux, before it takes the computer down. `whenLate` is what it means that the time wasn't enough. `look(output, step)` can add counts to the step, and returns a text if something is wrong despite a good status.
 */
function step(name, command, args, { cwd = rust, env = {}, look, timeout = 30 * MINUTE, whenLate = "FAILED", memoryGB } = {}) {
	const log = join(results, "logs", `${suite}-${name.replace(/[^\w]+/g, "-")}.txt`);
	const file = openSync(log, "w");
	const started = Date.now();
	return new Promise((resolve) => {
		const [program, all] = memoryGB && platform() === "linux" ? ["sh", ["-c", `ulimit -v ${memoryGB * 2 ** 20}; exec "$0" "$@"`, command, ...args]] : [command, args];
		const child = spawn(program, all, { cwd, env: { ...process.env, ...env }, stdio: ["ignore", file, file], detached: platform() !== "win32" });
		let late = false;
		const timer = setTimeout(() => ((late = true), stop(child)), timeout);
		const end = (code, signal, error) => {
			clearTimeout(timer);
			closeSync(file);
			const output = readFileSync(log, "utf8");
			const result = { name, status: "passed", command: [command, ...args].map(quote).join(" "), seconds: (Date.now() - started) / 1000, log: relative(root, log) };
			let problem = null;
			try {
				problem = look?.(output, result) ?? null;
			} catch (wrong) {
				problem = `its output can't be read: ${wrong.message}`;
			}
			if (error) problem = error.message;
			else if (late) problem = `stopped after ${timeout / 1000} seconds`;
			else if (code !== 0) problem = `it ended with ${signal ?? `status ${code}`}${problem ? `, and ${problem}` : ""}`;
			if (problem) Object.assign(result, { status: late ? whenLate : "FAILED", detail: problem });
			steps.push(result);
			console.log(`${result.status.padEnd(8)} ${name} (${result.seconds.toFixed(1)} s)${result.detail ? `: ${result.detail}` : ""}`);
			if (result.said) console.log(result.said.replace(/^/gm, "         "));
			if (problem) console.log(output.trimEnd().split("\n").slice(-40).join("\n").replace(/^/gm, "    | "));
			resolve(!problem);
		};
		let ended = false;
		child.on("error", (error) => ended || ((ended = true), end(null, null, error)));
		child.on("close", (code, signal) => ended || ((ended = true), end(code, signal)));
	});
}

const node = (name, script, args = [], more = {}) => step(name, process.execPath, [join(root, script), ...args], { cwd: root, ...more });

/** Runs Rust tests and counts them. A run without any test is a failure, and so is one that leaves out more than `ignored`. */
function cargoTest(name, args, { ignored = [], look, ...more } = {}) {
	return step(name, "cargo", ["test", "--release", "--no-fail-fast", ...args], {
		...more,
		look(output, result) {
			const counts = (result.tests = countTests(output));
			result.said = `${counts.passed} passed, ${counts.failed} failed, ${counts.ignored.length} left out${counts.inside.map((line) => `\n${line}`).join("")}`;
			const told = look?.(output, result);
			if (told) return told;
			if (counts.passed + counts.failed === 0) return "no test ran";
			const surprise = counts.ignored.filter((test) => !ignored.includes(test));
			if (surprise.length) return `these tests were left out: ${surprise.join(", ")}`;
		},
	});
}

// These need files or time. They have their own steps, or, for "pictures", a program of their own: tests/panel-pictures.mjs.
const HAVE_THEIR_OWN_STEP = ["the_self_test_passes_in_the_stand_in", "benchmark", "pictures"];

// What the kinds of tests are made of ---------------------------------------------------------------------------------

const build = () => node("build the plugin", "build.mjs");

/** Luau's own scripts: from LUAU_CONFORMANCE, or downloaded once. Gives nothing if that doesn't work. */
function luauScripts() {
	const { version, commit, sha256: wanted } = JSON.parse(read("tests/luau.json"));
	let folder = process.env.LUAU_CONFORMANCE;
	if (folder) {
		if (!existsSync(folder)) return { problem: `LUAU_CONFORMANCE is ${folder}, which doesn't exist` };
	} else {
		const copy = join(rust, "target", `luau-${version}`);
		folder = join(copy, "tests/conformance");
		if (!existsSync(folder)) {
			console.log(`LUAU_CONFORMANCE isn't set. Getting Luau ${version} from GitHub...`);
			rmSync(copy, { recursive: true, force: true });
			mkdirSync(copy, { recursive: true });
			// Git on Windows would change the line ends, and some of these scripts test them.
			for (const args of [["init", "-q"], ["config", "core.autocrlf", "false"], ["fetch", "-q", "--depth", "1", "https://github.com/luau-lang/luau", commit], ["checkout", "-q", "FETCH_HEAD"]]) {
				const { status, stderr, error } = spawnSync("git", args, { cwd: copy, encoding: "utf8" });
				if (status !== 0) {
					rmSync(copy, { recursive: true, force: true });
					return { problem: `LUAU_CONFORMANCE isn't set, and Luau could not be downloaded: ${error?.message ?? stderr.trim()}` };
				}
			}
		}
	}
	const found = scriptsHash(folder);
	if (found !== wanted) return { problem: `${folder} is not from Luau ${version} (tests/luau.json)` };
	return { folder, version };
}

function conformance({ stress, only = options.only, name = "official Luau scripts", ...more } = {}) {
	const { problem, folder, version } = luauScripts();
	if (problem) return note(name, "NOT RUN", problem);
	const env = { LUAU_CONFORMANCE: folder, ...(only ? { ONLY: only } : {}), ...(stress ? { STRESS: "1" } : {}) };
	return cargoTest(name, ["--test", "conformance", "--", "--nocapture"], {
		env,
		...more,
		look(output, result) {
			const totals = conformanceTotals(output);
			result.conformance = { luau: version, ...totals };
			result.said = stress && !totals.problem ? "" : totals.text;
			return totals.problem;
		},
	});
}

const accuracy = () =>
	cargoTest("labelled examples", ["--test", "accuracy", "--", "--nocapture"], {
		look(output, result) {
			const lines = output.split("\n").filter((line) => line.startsWith("ACCURACY\t")).map((line) => line.split("\t").slice(1));
			const of = (kind) => lines.filter(([first]) => first === kind).map(([, ...rest]) => rest);
			const rules = of("rule").map(([rule, ...counts]) => {
				const [right, falseAlarms, missed] = counts.map(Number);
				return { rule, right, falseAlarms, missed };
			});
			const [[examples, asWanted, knownGaps, noRule]] = of("total");
			const sum = (key) => rules.reduce((all, rule) => all + rule[key], 0);
			const [right, falseAlarms, missed] = ["right", "falseAlarms", "missed"].map(sum);
			result.accuracy = { examples: +examples, asWanted: +asWanted, knownGaps: +knownGaps, noRule: +noRule, right, falseAlarms, missed, rules, rulesWithoutExample: of("no example").flat(), gaps: of("known gap"), notCovered: of("no rule yet") };
			const share = (part, all) => `${part} of ${all} (${Math.round((100 * part) / all)}%)`;
			result.said = [
				`${examples} examples: ${asWanted} as wanted, ${knownGaps} known gaps, ${noRule} about things that no rule covers`,
				`precision ${share(right, right + falseAlarms)}, recall ${share(right, right + missed)}. These examples were made while reading the rules: this is no blind test`,
				`rules without an example here: ${result.accuracy.rulesWithoutExample.length}`,
			].join("\n");
		},
	});

/** The self-test for the real Studio, in the stand-in. It proves the self-test itself; only Studio proves the rest. */
async function selfTest() {
	const files = mkdtempSync(join(tmpdir(), "crc-self-test-"));
	const made = await node("make the Studio self-test", "tests/studio-test.mjs", [files]);
	const passed =
		made &&
		(await cargoTest("Studio self-test in the stand-in", ["--test", "plugin", "--", "--ignored", "--nocapture", "the_self_test"], {
			env: { CRC_SELF_TEST: files },
			look: (output, result) => studioProblem(output, result),
		}));
	rmSync(files, { recursive: true });
	return passed;
}

/** Adds what a self-test printed. All steps that are in the file have to be in the output too. */
function studioProblem(output, result) {
	const totals = studioTotals(output, read("tests/studio-check.luau"));
	result.studio = totals;
	result.said = `${totals.passed} of ${totals.expected} steps passed`;
	return totals.problem;
}

const windowsProgram = () => {
	const problem = exeProblem();
	return note("ChatRuleChecker.exe has this plugin and this code", problem ? "FAILED" : "passed", problem);
};

function damaged(name, rounds, seed, more = {}) {
	const unfinished = () => readdirSync(failures).filter((file) => file.startsWith("running-"));
	// From a run that someone stopped.
	for (const file of unfinished()) rmSync(join(failures, file));
	return cargoTest(name, ["--test", "robustness", "--", "--nocapture"], {
		// Several times what a slow computer needs. A script that never ends would keep it busy until then.
		timeout: 5 * MINUTE + rounds * 10,
		memoryGB: 8,
		...more,
		env: { ROUNDS: `${rounds}`, SEED: `${seed}`, FAILURES: failures, ...more.env },
		look(output, result) {
			result.rounds = { from: seed, count: rounds };
			result.said = output.match(/^.*damaged scripts did no harm.*$/m)?.[0];
			// Still there if the program itself died, or never ended.
			const running = unfinished();
			const stuck = running.map((file) => readFileSync(join(failures, file), "utf8"));
			for (const file of running) rmSync(join(failures, file));
			if (stuck.length) {
				writeFileSync(join(failures, `stopped-at-${stuck[0]}.txt`), `One of these rounds stopped the program, or never ended: ${stuck.join(", ")}\nTry each: node tests/run.mjs random --rounds 1 --seed NUMBER\nScripts: ${more.env?.SCRIPTS ?? "tests/scripts"}\n`);
				return `one of these rounds stopped the program, or never ended: ${stuck.join(", ")}`;
			}
		},
	});
}

/** Random work with the plugin, four games at a time, compared with a fresh check. */
async function clicks(rounds, seed) {
	for (let round = 0; round < rounds; round++) {
		const first = (seed + round * 4) % 2 ** 31;
		const passed = await cargoTest(`random work with the plugin, from seed ${first}`, ["--test", "plugin", "the_plugin_passes_its_tests", "--", "--nocapture"], { env: { CRC_SEED: `${first}`, CRC_ONLY: "random actions" } });
		if (!passed) console.log(`         Repeat it with CRC_SEED=${first} CRC_ONLY="random actions"`);
	}
}

async function random(rounds, seed) {
	await clicks(Math.ceil(rounds / 10_000), seed);
	await damaged("damaged scripts", rounds, seed);
	const { problem, folder } = luauScripts();
	if (problem) note("damaged official scripts", "NOT RUN", problem);
	else await damaged("damaged official scripts", Math.ceil(rounds / 4), seed, { env: { SCRIPTS: folder } });
}

/** Where Cargo put the program that measures. */
function measuringProgram() {
	const { status, stdout, stderr } = spawnSync("cargo", ["bench", "--bench", "checker", "--no-run", "--message-format=json"], { cwd: rust, encoding: "utf8", maxBuffer: 1 << 28 });
	const programs = stdout.split("\n").filter(Boolean).map((line) => JSON.parse(line)).filter((item) => item.executable && item.target.name === "checker");
	if (status !== 0 || !programs.length) return note("build the measuring program", "FAILED", stderr.slice(-2000)), null;
	return programs[0].executable;
}

async function bench() {
	const program = measuringProgram();
	if (!program) return;
	const measured = [];
	const run = (args) =>
		step(`measure ${args.join(" ")}`, program, args, {
			look(output, result) {
				const line = JSON.parse(output.trim().split("\n").at(-1));
				measured.push((result.measured = line));
				result.said = `${line.ms} ms${line.peak_mb === null ? "" : `, at most ${line.peak_mb} MB`}`;
			},
		});
	// One after the other: they would slow each other down.
	const sizes = options.large ? [100, 500, 1000, 2000, 4000, 8000, 10000, 20000] : [100, 500, 1000, 2000];
	for (const kind of ["size", "edit", "fix"]) for (const size of kind === "fix" ? [2000] : sizes) await run([kind, `${size}`]);
	const kinds = ["functions", "handlers", "data store calls", "frame events", "misspelled names", "table rows", "problems", "modules in circles"];
	for (const kind of kinds) for (const size of options.large ? [1000, 2000, 4000, 8000] : [1000, 2000, 4000]) await run(["growth", `${size}`, kind]);
	await build();
	await cargoTest("measure the plugin in the stand-in", ["--test", "plugin", "--", "--ignored", "--nocapture", "--exact", "benchmark"], {
		look(output, result) {
			result.said = output.split("\n").filter((line) => /\|| memory:|^memory|^after an edit/.test(line)).join("\n");
		},
	});
	if (options.compare) compare(measured, JSON.parse(readFileSync(options.compare, "utf8")));
}

/** Says what became slower. That is for people to judge: times differ by a few tens of percent on their own. */
function compare(measured, before) {
	if (JSON.stringify(before.machine) !== JSON.stringify(machine())) console.log("Careful: the other measurement is from another computer.");
	const old = new Map(before.steps.filter((entry) => entry.measured).map(({ measured: line }) => [`${line.name} ${line.n}`, line]));
	console.log(`\nCompared with ${before.commit}:`);
	for (const line of measured) {
		const was = old.get(`${line.name} ${line.n}`);
		if (!was) continue;
		const mark = line.ms > was.ms * 1.3 && line.ms - was.ms > 5 ? "  SLOWER" : line.ms < was.ms * 0.7 && was.ms - line.ms > 5 ? "  faster" : "";
		console.log(`  ${`${line.name} ${line.n}`.padEnd(28)} ${`${was.ms} ms`.padStart(12)} -> ${`${line.ms} ms`.padStart(12)}${mark}`);
	}
}

async function studio() {
	const name = "self-test in the real Studio";
	if (!process.env.LOCALAPPDATA || platform() !== "win32") return note(name, "NOT RUN", "Studio only runs on Windows and Mac, and tests/studio-run.mjs only knows where Windows keeps Studio's output");
	if (!options.program) return note(name, "NOT RUN", "which sharp-luau program? --program PATH");
	await build();
	const files = join(results, "studio");
	if (!(await node("make the Studio self-test", "tests/studio-test.mjs", [files]))) return;
	console.log(`\nNow copy ${join(files, "SelfTest.rbxmx")} into Studio's plugins folder and open ${join(files, "TestGame.rbxlx")} in Studio.\nRemove SelfTest.rbxmx afterwards. This waits for 10 minutes.\n`);
	await node(name, "tests/studio-run.mjs", [options.program], { look: studioProblem });
}

async function quick() {
	if (!(await build())) return;
	await cargoTest("Rust tests", ["--lib", "--test", "accuracy", "--test", "cli", "--test", "game", "--test", "lint", "--test", "run", "--test", "server", "--test", "studio", "--", "--nocapture"]);
	await cargoTest("plugin in the stand-in", ["--test", "plugin", "--", "--nocapture"], { ignored: HAVE_THEIR_OWN_STEP });
}

async function full() {
	if (!(await build())) return;
	await node("the test tools themselves", "tests/tools-test.mjs");
	await cargoTest("Rust tests, and the plugin in the stand-in", ["--", "--nocapture"], { ignored: HAVE_THEIR_OWN_STEP });
	await selfTest();
	await accuracy();
	await leavable("conformance", conformance);
	await leavable("exe", windowsProgram);
}

/** A step of `full` that can be left out, but only on purpose, and the end of the run says so. */
async function leavable(name, work) {
	if (options.without.includes(name)) note(name, "LEFT OUT", "asked for with --without");
	else await work();
}

async function style() {
	await step("Rust formatting", "cargo", ["fmt", "--check"]);
	await step("Rust warnings", "cargo", ["clippy", "--release", "--all-targets", "--test", "conformance", "--", "-D", "warnings"]);
}

function machine() {
	return { system: `${platform()} ${release()}`, processor: cpus()[0]?.model.trim(), cores: cpus().length, memoryGB: Math.round(totalmem() / 2 ** 30) };
}

/** The files in dist/ are in Git, so they have to belong to the source files next to them. */
function committed() {
	const { status, stdout } = spawnSync("git", ["status", "--porcelain", "--", "dist"], { cwd: root, encoding: "utf8" });
	const changed = stdout?.trim();
	note("dist/ is built from this source", status === 0 && !changed ? "passed" : "FAILED", changed && `commit these too: ${changed.replaceAll("\n", ", ")}`);
}

async function ci() {
	await style();
	await full();
	committed();
}

/** Runs all of the work, a few at a time. */
async function together(count, work) {
	const next = work.values();
	await Promise.all(Array.from({ length: count }, async () => { for (const one of next) await one(); }));
}

async function overnight() {
	const end = Date.now() + Number(options.hours) * 60 * MINUTE;
	if (!Number.isFinite(end)) throw new Error("--hours needs a number");
	const left = () => Math.max(0, end - Date.now());
	const program = measuringProgram();
	// First what has to run once: the official scripts, with garbage collected at every chance.
	const { problem, folder } = luauScripts();
	if (problem) note("official scripts with constant garbage collection", "NOT RUN", problem);
	else {
		const names = readdirSync(folder).filter((name) => name.endsWith(".luau")).map((name) => name.slice(0, -5));
		await together(cpus().length, names.map((name) => () => conformance({ stress: true, only: name, name: `constant garbage collection, ${name}`, timeout: Math.max(MINUTE / 2, left() / 2), whenLate: "NOT RUN" })));
	}
	// Then the same again and again, with new random numbers each time.
	let seed = options.seed ? Number(options.seed) : Math.floor(Date.now() / 1000) * 1000;
	const rounds = options.rounds ? Number(options.rounds) : 200_000;
	for (let round = 1; round === 1 || left() > 0; round++) {
		console.log(`\nRound ${round}, seed ${seed}`);
		await random(rounds, seed);
		seed += rounds;
		await cargoTest(`all Rust tests, round ${round}`, ["--", "--nocapture"], { ignored: HAVE_THEIR_OWN_STEP });
		if (program) {
			const seconds = Math.round(Math.min(10 * 60, Math.max(20, left() / 4000)));
			await step(`edits for ${seconds} seconds, round ${round}`, program, ["soak", `${seconds}`], { look: (output, result) => void (result.said = output.trim().split("\n").at(-1)) });
		}
	}
}

// Start ---------------------------------------------------------------------------------------------------------------

const suites = {
	quick,
	full,
	studio,
	conformance: () => conformance(),
	random: () => random(Number(options.rounds ?? 60_000), Number(options.seed ?? Math.floor(Date.now() / 1000))),
	accuracy,
	bench,
	overnight,
	ci,
};
if (!Object.hasOwn(suites, suite ?? "") || positionals.length > 1) {
	console.error(`Which kind of test? Usage: node tests/run.mjs <${Object.keys(suites).join("|")}>`);
	process.exit(2);
}
const unknown = options.without.filter((name) => !["conformance", "exe"].includes(name));
if (unknown.length || (options.without.length && !["full", "ci"].includes(suite))) {
	console.error("--without conformance and --without exe are for full and ci");
	process.exit(2);
}
mkdirSync(join(results, "logs"), { recursive: true });
mkdirSync(failures, { recursive: true });
const git = (...args) => spawnSync("git", args, { cwd: root, encoding: "utf8" }).stdout?.trim();
const report = { suite, options, commit: git("rev-parse", "HEAD"), changed: Boolean(git("status", "--porcelain")), started: new Date().toISOString(), machine: machine(), rust: spawnSync("rustc", ["--version"], { encoding: "utf8" }).stdout?.trim(), node: process.version };
try {
	await suites[suite]();
} catch (error) {
	note("this program", "FAILED", error.stack);
}
const count = (status) => steps.filter((entry) => entry.status === status).length;
const [failed, missing, leftOut] = ["FAILED", "NOT RUN", "LEFT OUT"].map(count);
// Nothing at all is no success.
const status = failed || !steps.length ? 1 : missing ? 3 : 0;
Object.assign(report, { result: ["passed", "FAILED", , "INCOMPLETE"][status], steps });
const file = join(results, `${suite}.json`);
writeFileSync(`${file}.new`, `${JSON.stringify(report, null, "\t")}\n`);
renameSync(`${file}.new`, file);

console.log(`\n${suite}: ${count("passed")} of ${steps.length} steps passed${failed ? `, ${failed} FAILED` : ""}${missing ? `, ${missing} NOT RUN` : ""}${leftOut ? `, ${leftOut} left out on purpose` : ""}. Report: ${relative(root, file)}`);
for (const entry of steps.filter((entry) => entry.status !== "passed")) console.log(`  ${entry.status}: ${entry.name}`);
if (process.env.GITHUB_ACTIONS) {
	// GitHub shows these on the page of the run, also to people who can't open the log.
	const escape = (text) => text.replaceAll("%", "%25").replaceAll("\r", "%0D").replaceAll("\n", "%0A");
	for (const { name, status, detail, log } of steps.filter((entry) => entry.status !== "passed")) {
		const end = log ? readFileSync(resolve(root, log), "utf8").trimEnd().split("\n").slice(-60).join("\n") : "";
		console.log(`::error title=${status}::${escape(`${name}: ${detail ?? ""}\n${end}`)}`);
	}
}
if (suite !== "studio") console.log("The real Studio was not part of this.");
if (suite === "bench") console.log("These are times to compare. Nothing judges them.");
console.log(["All checks passed", "Some checks FAILED", , "INCOMPLETE: nothing failed, but not everything ran"][status]);
process.exit(status);
