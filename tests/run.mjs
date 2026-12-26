// Runs one kind of test and says exactly what was tested and what was not.
// Usage: node tests/run.mjs <quick|full|studio|conformance|agreement|programs|ulua|browser|sequences|random|accuracy|bench|overnight|ci> [options]
// docs/testing.md explains each one. Reports and the output of every step go to test-results/.
//
// The status is 0 only if everything that was asked for ran and passed, 1 if something failed, and 3 if nothing failed
// but something could not run.
import { spawn, spawnSync } from "node:child_process";
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { cpus, platform, release, tmpdir, totalmem } from "node:os";
import { join, relative, resolve } from "node:path";
import { parseArgs } from "node:util";
import { CAUSES, certainty, judge, percent, readJudged, readLabels, shares } from "./accuracy/measure.mjs";
import { fetchProject, findingsOf, listOf, readProjects } from "./accuracy/projects.mjs";
import { conformanceTotals, countTests, scriptsHash, slower, studioTotals } from "./count.mjs";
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
		rounds: { type: "string" }, // random: how many damaged scripts; agreement, programs, ulua: how many random cases; sequences: how many
		seed: { type: "string" }, // random, agreement, programs, ulua, sequences: the first one
		save: { type: "boolean", default: false }, // agreement: record again what official Luau gives for the examples
		hours: { type: "string", default: "8" }, // overnight
		large: { type: "boolean", default: false }, // bench: also 10,000 and 20,000 scripts
		compare: { type: "string" }, // bench: an earlier bench.json
		"save-judged": { type: "boolean", default: false }, // accuracy: somebody has looked at every finding
		browser: { type: "string", multiple: true, default: [] }, // browser: how to start one, if it isn't found by itself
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

// These need files or time. They have their own steps, or a program of their own: tests/panel-pictures.mjs for "pictures",
// and tests/changes.mjs for the public projects.
const HAVE_THEIR_OWN_STEP = ["the_self_test_passes_in_the_stand_in", "benchmark", "pictures", "random_changes_in_public_projects"];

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

/** What the labelled examples and games say (sharp-luau/tests/accuracy/main.rs). */
function readAccuracy(output) {
	const lines = output.split("\n").filter((line) => line.startsWith("ACCURACY\t")).map((line) => line.split("\t").slice(1));
	const of = (kind) => lines.filter(([first]) => first === kind).map(([, ...rest]) => rest);
	const named = (names, values) => Object.fromEntries(names.map((name, index) => [name, Number(values[index])]));
	const [[examples, asWanted, knownGaps, noRule]] = of("total");
	return {
		examples: { ...named(["examples", "asWanted", "knownGaps", "noRule"], [examples, asWanted, knownGaps, noRule]), gaps: of("known gap"), notCovered: of("no rule yet") },
		rules: of("rule").map(([rule, ...counts]) => ({ rule, ...named(["right", "wrong", "missed"], counts) })),
		sets: of("set").map(([set, games, uncovered]) => ({ set, ...named(["games", "uncovered"], [games, uncovered]) })),
		games: of("games").map(([set, rule, ...counts]) => ({ set, rule, ...named(["right", "wrong", "missed", "missedProbable", "leftAlone", "unclear", "unclearShown", "families"], counts) })),
		promises: of("promise").map(([rule, name, promise, since, on]) => ({ rule, name, promise: promise ? Number(promise) : null, since, on: on === "true" })),
	};
}

const sum = (list, key) => list.reduce((all, entry) => all + entry[key], 0);
const share = (part, all) => `${part} of ${all}${all ? ` (${Math.round((100 * part) / all)}%)` : ""}`;

/** Builds official Luau from the version in tests/luau.json, unchanged. Gives the program, or why there is none. */
async function officialLuau() {
	const { problem, folder } = luauScripts();
	if (problem) return { problem };
	const source = join(folder, "../..");
	const { commit } = JSON.parse(read("tests/luau.json"));
	const ask = (...args) => spawnSync("git", args, { cwd: source, encoding: "utf8" }).stdout?.trim();
	if (ask("rev-parse", "--show-cdup") !== "" || ask("rev-parse", "HEAD") !== commit) return { problem: `${source} is not a checkout of Luau's commit ${commit}` };
	if (ask("status", "--porcelain", "--untracked-files=no")) return { problem: `${source} has changes. The comparison only means something with the official source` };
	if (platform() === "win32" || spawnSync("make", ["--version"]).error) return { problem: "building official Luau takes make and a C++ compiler" };
	const built = await step("build official Luau", "make", ["-j", `${cpus().length}`, "config=release", "luau"], { cwd: source, look: (output, result) => void Object.assign(result, { luau: commit, compiler: spawnSync("c++", ["--version"], { encoding: "utf8" }).stdout?.split("\n")[0] }) });
	return built ? { program: join(source, "luau") } : { problem: "it could not be built" };
}

let programs;
/** Compares our interpreter with official Luau: tests/agreement/compare.mjs. */
async function agreement(name, stages, args = []) {
	programs ??= (async () => {
		const { problem, program } = await officialLuau();
		if (problem) return { problem };
		if (!(await step("build our interpreter", "cargo", ["build", "--release", "--bin", "sharp-luau"]))) return { problem: "ours could not be built" };
		const target = process.env.CARGO_TARGET_DIR ?? join(rust, "target");
		return { program, ours: join(target, "release", "sharp-luau") };
	})();
	const { problem, program, ours } = await programs;
	if (problem) return note(name, "NOT RUN", problem);
	const report = join(results, "logs", `agreement-${stages[0]}.json`);
	rmSync(report, { force: true });
	return node(name, "tests/agreement/compare.mjs", ["--luau", program, "--ours", ours, "--report", report, "--failures", failures, ...args, ...stages], {
		timeout: 12 * 60 * MINUTE,
		look(output, result) {
			result.agreement = JSON.parse(readFileSync(report, "utf8"));
			result.said = output.trim();
			const missing = Object.values(result.agreement).find((stage) => stage.notRun);
			if (missing) note(`${name}, part of it`, "NOT RUN", missing.notRun);
		},
	});
}

const randomAgreement = (rounds, seed) => agreement(`random cases ${seed} to ${seed + rounds - 1} against official Luau`, ["random"], ["--seed", `${seed}`, "--rounds", `${rounds}`]);
const randomPrograms = (rounds, seed) => agreement(`random programs ${seed} to ${seed + rounds - 1} against official Luau`, ["programs"], ["--seed", `${seed}`, "--rounds", `${rounds}`]);
/** One program does as much as ten expressions. */
const programsFor = (rounds) => Math.ceil(rounds / 10);

async function allAgreement() {
	const rounds = Number(options.rounds ?? 100_000);
	const seed = Number(options.seed ?? 1);
	if (rounds >= 1000) {
		await agreement("the first 20,000 expressions", ["original"]);
		await agreement("examples of every known kind of difference", ["edges"], options.save ? ["--save"] : []);
		await agreement("numbers at which something changes", ["boundaries"]);
	}
	await randomAgreement(rounds, seed);
	await randomPrograms(programsFor(rounds), seed);
}

/** The option `ulua`: its tests, and that the program doesn't have it unless somebody asks for it. */
async function ulua(args = ["--lib", "--test", "ulua"]) {
	const what = args.length ? "the option ulua" : "all Rust tests with the option ulua";
	const tested = await cargoTest(what, ["--features", "ulua", ...args], { ignored: HAVE_THEIR_OWN_STEP });
	const name = "nothing of ulua is in the usual program";
	const { status, stdout, stderr } = spawnSync("cargo", ["tree", "--locked", "--target", "all", "--edges", "normal", "--prefix", "none"], { cwd: rust, encoding: "utf8" });
	const found = stdout?.split("\n").filter((line) => /ulua|luaur/i.test(line)) ?? [];
	const problem = status !== 0 ? stderr : found.length ? `found ${found.join(", ")}` : null;
	return note(name, problem ? "FAILED" : "passed", problem) && tested;
}

/** Which scripts official Luau, our parser and Ulua's can read: tests/ulua/compare.mjs. */
async function readers(rounds, seed) {
	const name = "scripts that each parser can read";
	const { problem, program } = await officialLuau();
	if (problem) return note(name, "NOT RUN", problem);
	const luau = join(program, "..");
	const target = process.env.CARGO_TARGET_DIR ?? join(rust, "target");
	const judge = join(target, "luau-judge");
	const parts = ["compiler", "bytecode", "ast", "common"];
	const includes = ["Ast", "Common", "Compiler", "Bytecode"].map((part) => `-I${join(luau, part, "include")}`);
	const built = await step("build the judge", "c++", ["-O2", "-std=c++17", ...includes, join(root, "tests/ulua/judge.cpp"), ...parts.map((part) => join(luau, `build/release/libluau${part}.a`)), "-o", judge]);
	if (!built || !(await step("build both parsers", "cargo", ["build", "--release", "--features", "ulua", "--example", "readers"]))) return false;
	const { projects, problems } = openProjects();
	if (problems.length) note("get the public projects", "NOT RUN", problems.join("\n"));
	const list = join(results, "logs", "ulua-scripts.txt");
	writeFileSync(list, projects.flatMap(({ folder, scripts }) => scripts.map((script) => `${join(folder, script)}\n`)).join(""));
	const report = join(results, "logs", "ulua-readers.json");
	rmSync(report, { force: true });
	return node(name, "tests/ulua/compare.mjs", ["--judge", judge, "--readers", join(target, "release/examples/readers"), "--report", report, "--failures", failures, "--luau", luau, "--list", list, "--rounds", `${rounds}`, "--seed", `${seed}`], {
		look(output, result) {
			result.readers = JSON.parse(readFileSync(report, "utf8"));
			result.said = output.trim();
		},
	});
}

const BROWSERS = {
	Chrome: [["google-chrome", "chromium", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"], "--headless=new --user-data-dir=PROFILE --no-first-run"],
	Firefox: [["firefox", "/Applications/Firefox.app/Contents/MacOS/firefox"], "--headless --no-remote --profile PROFILE"],
};

/** The experiment in browser/: the checker says the same in a browser as in the program. tests/browser/compare.mjs. */
async function browser() {
	const can = (command, ...args) => spawnSync(command, args, { encoding: "utf8" });
	const missing = [
		!can("rustup", "target", "list", "--installed").stdout?.includes("wasm32-unknown-unknown") && "rustup target add wasm32-unknown-unknown",
		can("wasm-bindgen", "--version").status !== 0 && "cargo install wasm-bindgen-cli --locked --version 0.2.131",
	].filter(Boolean);
	if (missing.length) return note("the checker in a browser", "NOT RUN", `first: ${missing.join(", and ")}`);
	const { projects, problems } = openProjects();
	if (problems.length) note("get the public projects", "NOT RUN", problems.join("\n"));
	const list = join(results, "logs", "browser-scripts.txt");
	writeFileSync(list, listOf(projects));
	const found = Object.entries(BROWSERS).flatMap(([name, [programs, args]]) => {
		const program = programs.find((program) => can(program, "--version").status === 0);
		return program ? [[name, [program, ...args.split(" "), ...(name === "Chrome" && process.getuid?.() === 0 ? ["--no-sandbox"] : [])]]] : [];
	});
	// Chrome doesn't start for root, as in a container, without the option above.
	const chosen = options.browser.length ? options.browser.map((command) => [command.match(/[^\s/]+(?=\s|$)/)[0], command.split(" ")]) : found;
	if (!chosen.length) return note("the checker in a browser", "NOT RUN", "no Chrome or Firefox was found. --browser says how to start one");
	const seed = Number(options.seed ?? Math.floor(Date.now() / 1000));
	for (const [name, command] of chosen) {
		const report = join(results, "logs", `browser-${name}.json`);
		rmSync(report, { force: true });
		await node(`the same in ${name}`, "tests/browser/compare.mjs", ["--browser", JSON.stringify(command), "--list", list, "--report", report, "--damaged", "--hints", "--seed", `${seed}`], {
			look(output, result) {
				const { agent, wasm, rows } = JSON.parse(readFileSync(report, "utf8"));
				Object.assign(result, { agent, wasm, rounds: { from: seed } });
				result.rows = rows.map(({ differs, ...row }) => ({ ...row, different: differs.length }));
				result.said = output.trim();
			},
		});
	}
}

const accuracy = () =>
	cargoTest("labelled examples and games", ["--test", "accuracy", "--", "--nocapture"], {
		look(output, result) {
			const { examples, rules, sets, games } = (result.accuracy = readAccuracy(output));
			const says = (name, list) => {
				const [right, wrong, missed] = ["right", "wrong", "missed"].map((key) => sum(list, key));
				return `${name}: precision ${share(right, right + wrong)}, recall ${share(right, right + missed)}`;
			};
			result.said = [
				`${examples.examples} examples: ${examples.asWanted} as wanted, ${examples.knownGaps} known gaps, ${examples.noRule} about things that no rule covers`,
				`${says("examples", rules)}. They were made while reading the rules: this is no blind test`,
				...sets.map(({ set, games: count }) => says(`${set} (${count} games)`, games.filter((entry) => entry.set === set))),
			].join("\n");
		},
	});

/** The public projects that everybody may look at, downloaded once. */
function openProjects() {
	const problems = [];
	const projects = readProjects().filter(({ set }) => set === "open").flatMap((project) => {
		const { problem, ...got } = fetchProject(project);
		if (problem) problems.push(problem);
		return problem ? [] : [{ name: project.name, ...got }];
	});
	return { projects, problems };
}

/** What the checks say about public projects, next to what people think of it. */
async function publicProjects() {
	const name = "public projects";
	const { projects, problems } = openProjects();
	if (problems.length) note("get the public projects", "NOT RUN", problems.join("\n"));
	if (!projects.length) return [];
	const findings = findingsOf(projects);
	const seen = readJudged();
	const key = ({ project, rule, script, line }) => [project, rule, `${script}:${line}`].join("\t");
	if (options["save-judged"]) {
		if (problems.length) throw new Error("--save-judged needs all projects");
		seen.save(findings.map(key));
	}
	const judged = judge(readLabels(), findings);
	const fresh = judged.filter(({ finding, label }) => !label || !seen.has(key(finding)));
	const labelled = judged.filter((entry) => !fresh.includes(entry));
	const of = (verdict) => labelled.filter(({ label }) => label.verdict === verdict);
	const causes = CAUSES.map((cause) => `${of("wrong").filter(({ label }) => label.cause === cause).length} ${cause}`).join(", ");
	const scripts = projects.reduce((all, project) => all + project.scripts.length, 0);
	note(
		name,
		fresh.length ? "FAILED" : "passed",
		`${findings.length} findings in ${scripts} scripts of ${projects.length} projects: ${of("right").length} right, ${of("wrong").length} false alarms (${causes}), ${of("unsure").length} unsure${fresh.length ? `. Nobody has judged ${fresh.length} of them. Look at each, change labels.tsv, and then use --save-judged:\n${fresh.map(({ finding }) => `  ${key(finding).replaceAll("\t", "  ")}  ${finding.code}`).join("\n")}` : ""}`,
	);
	return labelled.map(({ finding, label }) => ({ rule: finding.rule, project: finding.project, verdict: label.verdict, cause: label.cause }));
}

/** One table with every rule: what it promises, and what the labels say. */
async function wholeAccuracy() {
	if (!(await accuracy())) return;
	const { rules, games, promises, sets, examples } = steps.at(-1).accuracy;
	const labels = await publicProjects();
	const table = promises.map(({ rule, name, ...promise }) => {
		const known = rules.find((entry) => entry.rule === rule) ?? { right: 0, wrong: 0, missed: 0 };
		const blind = games.find((entry) => entry.rule === rule && entry.set === "validation") ?? { right: 0, wrong: 0, missed: 0, unclear: 0, families: 0 };
		const of = (verdict) => labels.filter((label) => label.rule === rule && label.verdict === verdict).length;
		const field = { right: of("right"), wrong: of("wrong"), unsure: of("unsure"), projects: new Set(labels.filter((label) => label.rule === rule).map((label) => label.project)).size };
		const all = shares({ right: blind.right + field.right, wrong: blind.wrong + field.wrong, missed: 0 });
		const recall = shares(blind);
		return { rule, promise: name, examples: known, validation: blind, public: field, precision: all.precision, precisionRange: all.precisionRange, recall: recall.recall, recallRange: recall.recallRange, f1: recall.f1, ...certainty(promise, blind.right + field.right, blind.wrong + field.wrong) };
	});
	const broken = table.filter((entry) => entry.problem);
	note("rules keep their promise", broken.length ? "FAILED" : "passed", broken.length ? broken.map(({ rule, problem }) => `${rule} ${problem}`).join("\n") : ["proven", "not proven", "no promise"].map((state) => `${table.filter((entry) => entry.state === state).length} ${state}`).join(", "));
	steps.at(-1).table = table;
	const one = (value) => (value === null ? "-" : `${Math.round(value * 100)}%`);
	const row = (cells) => `| ${cells.join(" | ")} |`;
	const text = [
		"# How accurate each rule is",
		"",
		"Made by `node tests/run.mjs accuracy`. What the columns mean is in `tests/accuracy/README.md`.",
		"",
		row(["Rule", "Promise", "Examples: right / false / missed", "Validation: right / false / missed / unclear", "Public projects: right / false / unsure (projects)", "Precision, 95% range", "Recall, 95% range", "F1", "Promise is"]),
		row(Array(9).fill("---")),
		...table.map((entry) => row([
			`\`${entry.rule}\``,
			entry.promise,
			`${entry.examples.right} / ${entry.examples.wrong} / ${entry.examples.missed}`,
			`${entry.validation.right} / ${entry.validation.wrong} / ${entry.validation.missed} / ${entry.validation.unclear}`,
			`${entry.public.right} / ${entry.public.wrong} / ${entry.public.unsure} (${entry.public.projects})`,
			`${one(entry.precision)}, ${percent(entry.precisionRange)}`,
			`${one(entry.recall)}, ${percent(entry.recallRange)}`,
			one(entry.f1),
			entry.state,
		])),
		"",
		"## Sets of games",
		"",
		row(["Set", "Games", "Problems without a rule", "Right", "False alarms", "Missed", "Rightly quiet", "Unclear (shown)", "Precision, 95% range", "Recall, 95% range"]),
		row(Array(10).fill("---")),
		...sets.map(({ set, games: count, uncovered }) => {
			const own = games.filter((entry) => entry.set === set);
			const [right, wrong, missed, alone, unclear, shown] = ["right", "wrong", "missed", "leftAlone", "unclear", "unclearShown"].map((key) => sum(own, key));
			const { precision, recall, precisionRange, recallRange } = shares({ right, wrong, missed });
			return row([set, count, uncovered, right, wrong, missed, alone, `${unclear} (${shown})`, `${one(precision)}, ${percent(precisionRange)}`, `${one(recall)}, ${percent(recallRange)}`]);
		}),
		"",
		"## False alarms on public projects, by cause",
		"",
		...CAUSES.map((cause) => `- ${cause}: ${labels.filter((label) => label.cause === cause).length}`),
		"",
		"## Known gaps",
		"",
		...examples.gaps.map((gap) => `- ${gap.join(": ")}`),
		"",
		"## Problems that no rule covers",
		"",
		...examples.notCovered.map((entry) => `- ${entry.join(": ")}`),
		"",
	];
	writeFileSync(join(results, "accuracy.md"), text.join("\n"));
	console.log(`         The table with every rule: ${relative(root, join(results, "accuracy.md"))}`);
}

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

/** Random work in a game: what the program says after checking only the changes, against a program that was just started. */
function sequences(count, seed) {
	return cargoTest(`random work, ${count} sequences from ${seed}`, ["--test", "sequences", "a_check_in_part", "--", "--nocapture"], {
		timeout: 5 * MINUTE + count * 200,
		env: { SEQUENCES: `${count}`, SEED: `${seed}`, FAILURES: failures },
		look(output, result) {
			result.rounds = { from: seed, count };
			result.said = output.match(/^.*gave the same as a complete check.*$/m)?.[0] ?? result.said;
			if (/^Saved: /m.test(output)) return "each sequence that went wrong is saved in a short form. Play it with REPLAY=FILE cargo test --release --test sequences went_wrong";
		},
	});
}

/** Random scripts and functions that really run: nothing happens that was called impossible. */
function reality(name, test, rounds, seed) {
	return cargoTest(`${name}, ${rounds} from ${seed}`, ["--test", test, "--", "--nocapture"], { env: { ROUNDS: `${rounds}`, SEED: `${seed}` }, timeout: 5 * MINUTE + rounds * 10 });
}

async function random(rounds, seed) {
	await sequences(Math.ceil(rounds / 60), seed);
	await reality("what values can be in random scripts", "values_hold", Math.ceil(rounds / 6), seed);
	await reality("what random functions can do", "effects", Math.ceil(rounds / 2), seed);
	await clicks(Math.ceil(rounds / 10_000), seed);
	await cargoTest("random changes in the labelled games", ["--test", "incremental", "random_changes_give"], { env: { ROUNDS: `${Math.ceil(rounds / 1000)}`, SEED: `${seed}` } });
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

/** How the scripts of a game can hang together. */
const SHAPES = [
	"independent scripts",
	"one long chain",
	"a wide graph",
	"a central module",
	"a central module that changes",
	"one large circle",
	"many event handlers",
	"deeply nested modules",
];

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
	const large = sizes.filter((size) => size === 2000 || size === 10000);
	for (const kind of ["change inside a function", "change that others notice"]) for (const size of large) await run(["edit", `${size}`, kind]);
	for (const kind of ["ordinary", "calculations"])
		for (const size of large) for (const mode of ["off", "fast", "balanced", "deep"]) await run(["modes", `${size}`, mode, kind]);
	for (const size of large) await run(["fix-now", `${size}`]);
	for (const size of [1000, 5000]) await run(["copies", `${size}`]);
	for (const shape of SHAPES) for (const size of sizes) await run(["shape", `${size}`, shape]);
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

/** Says what became slower. Times differ by a few tens of percent on their own, so only more than double is a failure. */
function compare(measured, before) {
	const same = JSON.stringify(before.machine) === JSON.stringify(machine());
	const much = [];
	if (!same) console.log("Careful: the other measurement is from another computer.");
	const old = new Map(before.steps.filter((entry) => entry.measured).map(({ measured: line }) => [`${line.name} ${line.n}`, line]));
	console.log(`\nCompared with ${before.commit}:`);
	for (const line of measured) {
		const was = old.get(`${line.name} ${line.n}`);
		if (!was) continue;
		const speed = slower(line, was);
		if (speed === "much") much.push(`${line.name} ${line.n}: ${was.ms} ms, now ${line.ms} ms`);
		const mark = speed ? `  SLOWER${speed === "much" ? ", more than double" : ""}` : slower(was, line) ? "  faster" : "";
		console.log(`  ${`${line.name} ${line.n}`.padEnd(28)} ${`${was.ms} ms`.padStart(12)} -> ${`${line.ms} ms`.padStart(12)}${mark}`);
	}
	if (same) note("nothing takes more than double the time", much.length ? "FAILED" : "passed", much.join("\n"));
	else note("nothing takes more than double the time", "NOT RUN", "the other measurement is from another computer");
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
	await cargoTest("Rust tests", ["--lib", "--test", "accuracy", "--test", "agreement", "--test", "cli", "--test", "game", "--test", "lint", "--test", "reasons", "--test", "run", "--test", "same_names", "--test", "server", "--test", "studio", "--test", "tree", "--", "--nocapture"]);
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
	// The experiment for browsers is no part of the program, but it should still compile.
	const inBrowser = { cwd: join(root, "browser") };
	await step("Rust formatting in browser/", "cargo", ["fmt", "--check"], inBrowser);
	await step("Rust warnings in browser/", "cargo", ["clippy", "--release", "--locked", "--all-targets", "--", "-D", "warnings"], inBrowser);
	await step("Rust warnings with the option ulua", "cargo", ["clippy", "--release", "--features", "ulua", "--lib", "--test", "ulua", "--example", "readers", "--", "-D", "warnings"]);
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
	await ulua();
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
		await randomAgreement(rounds, seed);
		await randomPrograms(programsFor(rounds), seed);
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
	agreement: allAgreement,
	programs: () => randomPrograms(Number(options.rounds ?? 40_000), Number(options.seed ?? Math.floor(Date.now() / 1000))),
	random: () => random(Number(options.rounds ?? 60_000), Number(options.seed ?? Math.floor(Date.now() / 1000))),
	ulua: async () => void ((await ulua([])) && (await readers(Number(options.rounds ?? 25_000), Number(options.seed ?? Math.floor(Date.now() / 1000))))),
	browser,
	sequences: () => sequences(Number(options.rounds ?? 10_000), Number(options.seed ?? Math.floor(Date.now() / 1000))),
	accuracy: wholeAccuracy,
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
if (suite === "bench") console.log("These are times to compare. Only --compare judges them, when something takes more than double.");
console.log(["All checks passed", "Some checks FAILED", , "INCOMPLETE: nothing failed, but not everything ran"][status]);
process.exit(status);
