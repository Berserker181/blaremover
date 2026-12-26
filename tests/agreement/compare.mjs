// Compares our interpreter with official Luau, value by value. `node tests/run.mjs agreement` builds both and starts this;
// docs/testing.md explains it, and what "the same" means here.
//
// Usage: node tests/agreement/compare.mjs --luau PROGRAM --ours PROGRAM --report FILE [--failures FOLDER] <stage> ...
// Stages: original | edges | boundaries | random | programs (the last two with --seed and --rounds)
import { execFile, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { cpus, tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { makeCase, operations, simpler, text } from "./cases.mjs";
import { AREAS, makeProgram } from "./programs.mjs";

const here = import.meta.dirname;
const read = (name) => readFileSync(join(here, name), "utf8");
export const prelude = read("prelude.luau");

/** Official Luau runs with its own defaults. This one fix has a switch, which its command line leaves off and tests turn on. */
const FLAGS = "--fflags=true,FixMathNoisePrecision=true";
/** Level 1 is what Luau's command line uses. Our interpreter has a setting for level 0, where a few powers differ. */
export const LEVELS = [
	{ level: 0, ours: ["run", "--no-optimize"] },
	{ level: 1, ours: ["run"] },
];

// Comparing two results -------------------------------------------------------------------------------------------------

/** What is known to differ for a reason that isn't ours to fix. Each entry is as narrow as it can be. */
const EXPLAINED = [
	{
		id: "argument order",
		kind: "platform",
		reason: "C++ leaves open in which order `f(check(1), check(2))` checks its arguments. GCC starts at the last one and Clang at the first. Ours starts at the first.",
		explains(official, ours) {
			const message = /(?:invalid|missing) argument #(\d) to '(pow|fmod|atan2|ldexp|lshift|rshift)' \([^)]*\)/g;
			const [a, b] = [[...official.matchAll(message)], [...ours.matchAll(message)]];
			// The length of a text is in front of it, so that differs too.
			const rest = (line) => line.replace(message, "$2").replace(/string \d+/g, "string");
			return a.length > 0 && rest(official) === rest(ours) && a.every(([text, number], index) => text === b[index][0] || (number === "2" && b[index][1] === "1"));
		},
	},
	{
		id: "sign of NaN",
		kind: "platform",
		reason: "If two NaNs meet, the processor keeps one of them, and which one depends on how the C++ compiler orders the two. Only `string.format` shows the sign of a NaN.",
		explains(official, ours) {
			const [a, b] = [official.split("\t"), ours.split("\t")];
			const plain = (value) => value.replace(/^string \d+ /, "").replace(/ *-?(nan)/gi, "$1");
			return a.length === b.length && a.every((value, index) => value === b[index] || (/^string .*nan/i.test(value) && plain(value) === plain(b[index])));
		},
	},
];
export const explanation = (official, ours) => EXPLAINED.find((entry) => entry.explains(official, ours));

/** Names what is different about two lines of a case, from the outside in. */
export function kindOfDifference(official, ours) {
	if (ours === undefined || official === undefined) return "no result";
	const split = (line) => {
		const [, count, ...rest] = line.split("\t");
		return { count, values: rest.slice(0, -1), events: rest.at(-1) };
	};
	const [a, b] = [split(official), split(ours)];
	if (a.values[0] !== b.values[0]) return "an error on one side";
	if (a.count !== b.count) return "number of results";
	const at = a.values.findIndex((value, index) => value !== b.values[index]);
	if (at < 0) return "order or kind of side effects";
	if (a.values[0] === "false" && at === 1) return "error text";
	const [[typeA, bitsA], [typeB, bitsB]] = [a.values[at].split(" "), b.values[at].split(" ")];
	if (typeA !== typeB) return "type";
	if (typeA !== "number") return typeA;
	if (bitsA === bitsB) return "number as text";
	if (bitsA === "nan" || bitsB === "nan") return "NaN on one side";
	if (/^[08]0{15}$/.test(bitsA) && /^[08]0{15}$/.test(bitsB)) return "sign of zero";
	return "number";
}

/** Differences with the same kind and the same operations in their smallest case probably have one cause. */
export function group(found) {
	const groups = new Map();
	for (const entry of found) {
		const name = `${entry.what}: ${entry.operations.join(", ") || "-"}`;
		groups.set(name, [...(groups.get(name) ?? []), entry]);
	}
	return [...groups]
		.map(([name, entries]) => ({ name, count: entries.length, smallest: entries.reduce((a, b) => (b.smallest.length < a.smallest.length ? b : a)).smallest, cases: entries.map((entry) => entry.case) }))
		.sort((a, b) => b.count - a.count);
}

/** The names of the library functions in some Luau source. */
export const functionsIn = (source) => new Set(source.match(/\b(?:bit32|buffer|coroutine|math|string|table|utf8|vector)\.[a-z]\w*/g) ?? []);

// Running ---------------------------------------------------------------------------------------------------------------

/** Runs all of the work, a few at a time, and gives the results in order. */
async function together(work, count = cpus().length) {
	const results = [];
	const next = work.entries();
	await Promise.all(Array.from({ length: count }, async () => { for (const [index, one] of next) results[index] = await one(); }));
	return results;
}

export class Comparison {
	/** `luau` and `ours` are programs. */
	constructor({ luau, ours }) {
		Object.assign(this, { luau, ours, folder: mkdtempSync(join(tmpdir(), "luau-agreement-")), files: 0 });
	}
	close() {
		rmSync(this.folder, { recursive: true, force: true });
	}
	/** Runs a script. Both programs get the same name for it, because names are in error texts. */
	run(program, args, name) {
		return new Promise((resolve) => {
			execFile(program, [...args, `./${name}`], { cwd: this.folder, encoding: "latin1", maxBuffer: 1 << 30, timeout: 10 * 60 * 1000, killSignal: "SIGKILL" }, (error, stdout, stderr) => {
				resolve({ lines: stdout.split("\n").slice(0, -1), problem: error ? `${error.killed ? "stopped after 10 minutes" : `status ${error.code ?? error.signal}`}: ${stderr.trim().slice(0, 2000)}` : null });
			});
		});
	}
	save(source, name = `s${++this.files}.luau`) {
		writeFileSync(join(this.folder, name), source);
		return name;
	}
	/** Runs one script on both sides, at each level. `extra` adds official level 2, which only shows where official Luau differs from itself. */
	async script(source, { levels = LEVELS, extra = false, name: wanted } = {}) {
		const name = this.save(source, wanted);
		const [other, ...sides] = await Promise.all([
			extra ? this.run(this.luau, [FLAGS, "-O2"], name) : null,
			...levels.map(async ({ level, ours: args }) => {
				const [official, ours] = await Promise.all([this.run(this.luau, [FLAGS, `-O${level}`], name), this.run(this.ours, args, name)]);
				return { level, official, ours };
			}),
		]);
		rmSync(join(this.folder, name));
		return { sides, other };
	}

	/** The smallest version of a case that still differs at this level. */
	async shrink(whole, level, file = caseFile) {
		const levels = LEVELS.filter((entry) => entry.level === level);
		const differs = async (cases) => {
			const { sides } = await this.script(file(cases.map((it, index) => [index, it])), { levels });
			const [{ official, ours }] = sides;
			if (official.problem || ours.problem || official.lines.length !== cases.length) {
				// One that isn't Luau any more, such as a `break` without its loop, spoils a script. The others still count.
				if (cases.length === 1) return -1;
				const half = cases.length >> 1;
				const first = await differs(cases.slice(0, half));
				if (first >= 0) return first;
				const second = await differs(cases.slice(half));
				return second < 0 ? -1 : half + second;
			}
			return official.lines.findIndex((line, index) => line !== ours.lines[index] && !explanation(line, ours.lines[index] ?? ""));
		};
		let best = whole;
		for (let round = 0; round < 60; round++) {
			const smaller = simpler(best).slice(0, 2000);
			const at = smaller.length ? await differs(smaller) : -1;
			if (at < 0) break;
			best = smaller[at];
		}
		return best;
	}
}

export const caseFile = (cases) => prelude + cases.map(([number, it]) => `C(${number}, function() ${text(it)} end)\n`).join("");

/** What a kind of random case is made from, and how many of them go into one script. */
const EXPRESSIONS = { stage: "random", make: makeCase, file: caseFile, batch: 5000, failure: "agreement" };
const programFile = (cases) => prelude + read("programs.luau") + cases.map(([number, it]) => `P(${number}, function() ${text(it)} end)\n`).join("");
const PROGRAMS = { stage: "programs", make: makeProgram, file: programFile, batch: 1000, failure: "program" };

// Stages ----------------------------------------------------------------------------------------------------------------

/** Random cases, from number `seed` on. */
export async function random(comparison, { seed, rounds, failures }, { stage, make, file, batch, failure } = EXPRESSIONS) {
	const batches = Array.from({ length: Math.ceil(rounds / batch) }, (_, index) => ({ first: seed + index * batch, count: Math.min(batch, rounds - index * batch) }));
	const uses = new Map();
	const explained = new Map();
	const found = [];
	const problems = [];
	let officialItself = 0;
	await together(
		batches.map(({ first, count }) => async () => {
			const cases = Array.from({ length: count }, (_, index) => [first + index, make(first + index)]);
			for (const [, it] of cases) for (const operation of new Set([...operations(it), ...functionsIn(text(it))])) uses.set(operation, (uses.get(operation) ?? 0) + 1);
			const { sides, other } = await comparison.script(file(cases), { extra: true });
			const level1 = sides.find(({ level }) => level === 1).official;
			officialItself += level1.lines.filter((line, index) => line !== other.lines[index] || line !== sides[0].official.lines[index]).length;
			for (const { level, official, ours } of sides) {
				for (const [who, result] of [["official Luau", official], ["ours", ours]]) {
					if (result.problem || result.lines.length !== count) problems.push(`${who} at level ${level}, cases ${first} to ${first + count - 1}: ${result.problem ?? `${result.lines.length} results instead of ${count}`}`);
				}
				if (official.lines.length !== count) continue;
				cases.forEach(([number, it], index) => {
					const [theirs, own] = [official.lines[index], ours.lines[index]];
					if (theirs === own) return;
					const known = explanation(theirs, own ?? "");
					if (known) explained.set(known.id, (explained.get(known.id) ?? 0) + 1);
					else found.push({ case: number, level, it, official: theirs, ours: own });
				});
			}
		}),
		Math.max(1, Math.ceil(cpus().length / 2)),
	);
	// Making them small takes time, and a handful of each is plenty.
	const shown = found.slice(0, 200);
	await together(
		shown.map((entry) => async () => {
			const small = await comparison.shrink(entry.it, entry.level, file);
			Object.assign(entry, { smallest: text(small), operations: [...operations(small)].sort(), what: kindOfDifference(entry.official, entry.ours) });
		}),
	);
	for (const entry of shown) delete entry.it;
	const groups = group(shown);
	if (failures) {
		groups.forEach(({ name, count, smallest, cases }, index) => {
			mkdirSync(failures, { recursive: true });
			writeFileSync(join(failures, `${failure}-${index + 1}.luau`), `-- ${name} (${count} cases)\n-- Again: node tests/run.mjs ${stage === "random" ? "agreement" : stage} --rounds 1 --seed ${cases[0]}\n${file([[cases[0], smallest]])}`);
		});
	}
	const comparisons = rounds * LEVELS.length;
	return {
		cases: rounds,
		from: seed,
		comparisons,
		differences: found.length,
		explained: Object.fromEntries(explained),
		officialDiffersFromItself: officialItself,
		groups,
		examples: shown.slice(0, 50),
		operations: Object.fromEntries([...uses].sort(([a], [b]) => (a < b ? -1 : 1))),
		problems,
	};
}

/** Whole programs, from number `seed` on. */
export const programs = (comparison, options) => random(comparison, options, PROGRAMS);

/** The 20,000 expressions of the first comparison, made again from the same seeds. */
async function original(comparison) {
	const { files, before } = JSON.parse(read("original/baseline.json"));
	const problems = [];
	const differences = { 0: 0, 1: 0 };
	let cases = 0;
	for (const [seed, wanted] of Object.entries(files)) {
		const { status, stdout, stderr, error } = spawnSync("python3", ["-I", join(here, "original/gen.py"), seed, "4000"], { encoding: "utf8", maxBuffer: 1 << 28 });
		if (status !== 0) return { cases, comparisons: 0, differences: 0, notRun: `python3 is needed for these: ${error?.message ?? stderr}` };
		if (createHash("sha256").update(stdout).digest("hex") !== wanted) {
			problems.push(`gen.py ${seed} gives other expressions than on 2026-12-25`);
			continue;
		}
		const { sides } = await comparison.script(stdout);
		cases += 4000;
		for (const { level, official, ours } of sides) {
			if (official.lines.length !== 4000 || ours.lines.length !== 4000) problems.push(`seed ${seed}, level ${level}: ${official.lines.length} and ${ours.lines.length} results: ${official.problem ?? ours.problem ?? ""}`);
			differences[level] += official.lines.filter((line, index) => line !== ours.lines[index]).length;
		}
	}
	return { cases, comparisons: cases * 2, differences: differences[0] + differences[1], byLevel: differences, before, problems };
}

/** Every operation with every pair of the numbers at which something changes. */
async function boundaries(comparison) {
	const { sides } = await comparison.script(prelude + read("boundaries.luau"));
	const problems = [];
	const operationsFound = {};
	const examples = [];
	let [comparisons, differences] = [0, 0];
	for (const { level, official, ours } of sides) {
		if (official.problem || ours.problem) problems.push(`level ${level}: ${official.problem ?? ours.problem}`);
		if (official.lines.length !== ours.lines.length || !official.lines.length) problems.push(`level ${level}: ${official.lines.length} and ${ours.lines.length} lines`);
		official.lines.forEach((line, index) => {
			const [[name, about, ...theirs], [, , ...own]] = [line.split("\t"), (ours.lines[index] ?? "").split("\t")];
			comparisons += theirs.length;
			const entry = (operationsFound[name] ??= { compared: 0, differences: 0 });
			entry.compared += theirs.length;
			theirs.forEach((value, at) => {
				if (value === own[at]) return;
				entry.differences++;
				differences++;
				if (examples.length < 50) examples.push({ level, name, about, at, official: value.slice(0, 200), ours: own[at]?.slice(0, 200) });
			});
		});
	}
	return { comparisons, differences, operations: operationsFound, examples, problems };
}

/** The recorded examples of edges.luau: official Luau still has to give what is recorded, and ours has to agree. */
async function edges(comparison, { save }) {
	const { sides, other } = await comparison.script(prelude + read("edges.luau"), { extra: true, name: "edges.luau" });
	const known = knownEdges();
	const needed = new Set();
	const problems = [];
	const examples = [];
	let [comparisons, differences] = [0, 0];
	for (const { level, official, ours } of sides) {
		if (official.problem || ours.problem) problems.push(`level ${level}: ${official.problem ?? ours.problem}`);
		const name = `edges.level${level}.txt`;
		if (save) writeFileSync(join(here, name), `${official.lines.join("\n")}\n`, "latin1");
		const recorded = readFileSync(join(here, name), "latin1").split("\n").slice(0, -1);
		if (recorded.join("\n") !== official.lines.join("\n")) problems.push(`official Luau at level ${level} doesn't give what ${name} says`);
		official.lines.forEach((line, index) => {
			comparisons++;
			if (line === ours.lines[index]) return;
			const about = known.get(line.split("\t")[0]);
			if (about && about.ours === ours.lines[index]) return void needed.add(about.name);
			differences++;
			examples.push({ level, official: line, ours: ours.lines[index] });
		});
	}
	for (const name of known.keys()) if (!needed.has(name)) problems.push(`edges.known.txt lists "${name}", which no longer differs`);
	const level1 = sides.find(({ level }) => level === 1).official.lines;
	return { comparisons, differences, known: [...known.values()].map(({ name, kind, reason }) => ({ name, kind, reason })), officialDiffersFromItself: level1.filter((line, index) => line !== other.lines[index]).map((line) => line.split("\t")[0]), examples, problems };
}

/** edges.known.txt: name, kind, reason, and what ours gives instead. */
export const knownEdges = () =>
	new Map(
		readFileSync(join(here, "edges.known.txt"), "latin1").split("\n").filter((line) => line && !line.startsWith("#")).map((line) => {
			const [name, kind, reason, ...ours] = line.split("\t");
			return [name, { name, kind, reason, ours: [name, ...ours].join("\t") }];
		}),
	);

/** Which functions official Luau has, to see which of them nothing here ever calls. */
async function untested(comparison, uses) {
	const source = 'for _, name in { "bit32", "buffer", "coroutine", "math", "string", "table", "utf8", "vector" } do for key, value in getfenv()[name] do if type(value) == "function" then print(`{name}.{key}`) end end end';
	const { lines } = await comparison.run(comparison.luau, [FLAGS], comparison.save(source));
	const fixed = new Set([...functionsIn(read("edges.luau")), ...functionsIn(read("boundaries.luau"))]);
	return lines.filter((name) => !uses[name] && !fixed.has(name)).sort();
}

async function main() {
	const { positionals: stages, values: options } = parseArgs({
		allowPositionals: true,
		options: { luau: { type: "string" }, ours: { type: "string" }, report: { type: "string" }, failures: { type: "string" }, seed: { type: "string", default: "1" }, rounds: { type: "string", default: "100000" }, save: { type: "boolean", default: false } },
	});
	const comparison = new Comparison(options);
	const [seed, rounds] = [Number(options.seed), Number(options.rounds)];
	const work = { original, edges, boundaries, random, programs };
	const report = {};
	try {
		for (const stage of stages) {
			const started = Date.now();
			const result = await work[stage](comparison, { seed, rounds, failures: options.failures, save: options.save });
			result.seconds = (Date.now() - started) / 1000;
			report[stage] = result;
			console.log(`${stage}: ${result.notRun ? `NOT RUN: ${result.notRun}` : `${result.differences} of ${result.comparisons} comparisons differ`}${Object.entries(result.explained ?? {}).map(([id, count]) => `, ${count} more by "${id}"`).join("")}`);
			for (const problem of result.problems ?? []) console.log(`PROBLEM: ${problem}`);
			for (const { name, count, smallest, cases } of result.groups?.slice(0, 20) ?? []) console.log(`  ${count} x ${name}\n      ${smallest.slice(0, 300)}   (case ${cases[0]})`);
			for (const example of result.groups ? [] : (result.examples ?? []).slice(0, 10)) console.log(`  ${JSON.stringify(example).slice(0, 600)}`);
		}
		if (report.programs) console.log(`programs about each subject: ${AREAS.map((area) => `${area} ${report.programs.operations[area] ?? 0}`).join(", ")}`);
		if (report.random && rounds >= 20_000) {
			report.random.untested = await untested(comparison, report.random.operations);
			const rare = Object.entries(report.random.operations).filter(([, count]) => count < 100);
			console.log(`functions that nothing here calls: ${report.random.untested.join(", ") || "none"}`);
			console.log(`in fewer than 100 random cases: ${rare.map(([name, count]) => `${name} (${count})`).join(", ") || "none"}`);
		}
	} finally {
		comparison.close();
	}
	writeFileSync(options.report, `${JSON.stringify(report, null, "\t")}\n`);
	process.exitCode = Object.values(report).some(({ differences, problems }) => differences || problems?.length) ? 1 : 0;
}

if (process.argv[1] === import.meta.filename) await main();
