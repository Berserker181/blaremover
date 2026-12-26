// Compares three readers of Luau: official Luau, which is the judge, our own parser, and the parser of Ulua, which is an
// option (sharp-luau/src/ulua.rs). `node tests/run.mjs ulua` builds all of them and starts this. docs/testing.md says more.
//
// Usage: node tests/ulua/compare.mjs --judge PROGRAM --readers PROGRAM --report FILE --failures FOLDER
//        [--luau FOLDER] [--list FILE] [--seed N] [--rounds N]
// --list has the paths of the public scripts, one in each line. The damaged scripts are made from these.
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { availableParallelism, tmpdir } from "node:os";
import { basename, join, relative } from "node:path";
import { parseArgs } from "node:util";

// Scripts --------------------------------------------------------------------------------------------------------------

const GENERATED = {
	bom: () => Buffer.from("\uFEFFprint(1)\n"),
	locals: (count) => `local function f()\n${Array.from({ length: count }, (_, n) => `local a${n} = g()\n`).join("")}${Array.from({ length: count }, (_, n) => `g(a${n})\n`).join("")}end\n`,
	unused: (count) => `local function f()\n${Array.from({ length: count }, (_, n) => `local a${n} = g()\n`).join("")}end\n`,
	upvalues: (count) => {
		const names = Array.from({ length: count }, (_, n) => `a${n}`);
		const half = Math.ceil(count / 2);
		const make = (list) => list.map((name) => `local ${name} = g()\n`).join("");
		return `${make(names.slice(0, half))}local function outer()\n${make(names.slice(half))}return function() return ${names.join(" + ")} end end\n`;
	},
	brackets: (count) => `print(${"(".repeat(count)}1${")".repeat(count)})\n`,
	values: (count) => `print(${Array(count).fill("1").join(", ")})\n`,
};

/** The cases of cases.txt: [name, script]. */
export function readCases(text) {
	return text.split(/^--- /m).slice(1).map((part) => {
		const [name, ...lines] = part.split("\n");
		const [, kind, count] = lines[0].match(/^@(bom|locals|unused|upvalues|brackets|values)(?: (\d+))?$/) ?? [];
		return [name, kind ? GENERATED[kind](Number(count)) : lines.join("\n")];
	});
}

/** Numbers that look random and are the same each time. */
function randomFrom(seed) {
	let state = (seed * 2654435761 + 1) >>> 0;
	return (limit) => {
		state = (state + 0x6d2b79f5) >>> 0;
		let value = Math.imul(state ^ (state >>> 15), 1 | state);
		value = (value + Math.imul(value ^ (value >>> 7), 61 | value)) ^ value;
		return ((value ^ (value >>> 14)) >>> 0) % limit;
	};
}

const PIECES = ["end", "(", ")", "then", "{", "}", "=", '"', "do", "local", "..", "[[", "if", "function", "`", "::", "<", "--[[", "const", ","];

/** What typing can do to a script: something is missing, too much, cut off, or in the wrong place. */
export function damage(source, seed) {
	const below = randomFrom(seed);
	const words = [...source.matchAll(/\w+|[^\w\s]/g)];
	if (words.length < 2) return source;
	const any = () => words[below(words.length)];
	const [one, other] = [any(), any()].sort((a, b) => a.index - b.index);
	const after = (word) => word.index + word[0].length;
	switch (seed % 5) {
		case 0:
			return source.slice(0, one.index) + source.slice(after(one));
		case 1:
			return `${source.slice(0, after(one))} ${PIECES[below(PIECES.length)]} ${source.slice(after(one))}`;
		case 2:
			return source.slice(0, one.index);
		case 3: {
			const lines = source.split("\n");
			lines.splice(below(lines.length), 1);
			return lines.join("\n");
		}
		default:
			if (one === other) return source.slice(0, one.index);
			return source.slice(0, one.index) + other[0] + source.slice(after(one), other.index) + one[0] + source.slice(after(other));
	}
}

function scriptsIn(folder) {
	return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
		const path = join(folder, entry.name);
		return entry.isDirectory() ? scriptsIn(path) : /\.luau?$/.test(entry.name) ? [path] : [];
	});
}

// Reading ---------------------------------------------------------------------------------------------------------------

function run(program, paths) {
	return new Promise((resolve, reject) => {
		const child = spawn(program, [], { stdio: ["pipe", "pipe", "pipe"] });
		const [out, wrong] = [[], []];
		child.stdout.on("data", (data) => out.push(data));
		child.stderr.on("data", (data) => wrong.push(data));
		child.stdin.on("error", () => {}); // It ended early, and `close` says how.
		child.on("error", reject);
		child.on("close", (code, signal) => {
			const text = Buffer.concat(out).toString("utf8");
			if (code === 0) return resolve(text.split("\n").filter(Boolean).map((line) => line.split("\t")));
			reject(new Error(`${basename(program)} ended with ${signal ?? `status ${code}`}, after ${text.split("\n").length - 1} lines: ${Buffer.concat(wrong).toString("utf8").slice(-1000)}`));
		});
		child.stdin.end(paths.map((path) => `${path}\n`).join(""));
	});
}

/** What each reader says about each script: { judge, ours, ulua, both }, each with `state`, `line` and `words`. */
async function read(paths, { judge, readers }) {
	const parts = Array.from({ length: availableParallelism() }, (_, part) => paths.filter((_, index) => index % availableParallelism() === part)).filter((part) => part.length);
	const all = new Map(paths.map((path) => [path, {}]));
	const states = { ok: "fine", parse: "broken", compile: "limit" };
	await Promise.all(
		parts.map(async (part) => {
			for (const [path, kind, line, words] of await run(judge, part)) all.get(path).judge = { state: states[kind], line: Number(line), words };
			for (const [path, reader, line, words] of await run(readers, part)) all.get(path)[reader] = { state: line === "0" ? "fine" : line === "-1" ? "unknown" : "broken", line: Number(line), words };
		}),
	);
	for (const [path, said] of all) if (!said.judge || !said.both) throw new Error(`nobody read ${path}`);
	return all;
}

const right = (judge, reader) => (judge.state === "fine") === (reader.state === "fine");

/** Counts, and lists what a reader got wrong. `name` says how to call a script. */
export function summary(all, name) {
	const total = { scripts: all.size, valid: 0, broken: 0 };
	const counts = Object.fromEntries(["ours", "ulua", "both"].map((reader) => [reader, { validCalledBroken: 0, brokenCalledValid: 0, unknown: 0, sameLine: 0, sameWords: 0 }]));
	const lists = { onlyOursRight: [], onlyUluaRight: [], bothWrong: [], hidden: [], newlyWrong: [] };
	for (const [path, said] of all) {
		const { judge, ours, ulua, both } = said;
		const isValid = judge.state === "fine";
		total[isValid ? "valid" : "broken"]++;
		for (const [reader, count] of Object.entries(counts)) {
			const says = said[reader];
			if (says.state === "unknown") count.unknown++;
			else if (isValid && says.state === "broken") count.validCalledBroken++;
			else if (!isValid && says.state === "fine") count.brokenCalledValid++;
			else if (!isValid) {
				count.sameLine += says.line === judge.line;
				count.sameWords += says.line === judge.line && says.words === judge.words;
			}
		}
		const entry = () => ({ script: name(path), official: judge.words || "fine", ours: ours.words || "fine", ulua: ulua.state === "unknown" ? "can't say" : ulua.words || "fine" });
		const [we, they] = [right(judge, ours), right(judge, ulua)];
		if (we && !they) lists.onlyOursRight.push(entry());
		if (they && !we) lists.onlyUluaRight.push(entry());
		if (!we && !they) lists.bothWrong.push(entry());
		// The option must never make it worse: a mistake that is no longer shown, or one that isn't there.
		if (!isValid && ours.state === "broken" && both.state === "fine") lists.hidden.push(entry());
		if (isValid && ours.state === "fine" && both.state === "broken") lists.newlyWrong.push(entry());
	}
	return { ...total, ...counts, ...lists };
}

const table = (part) =>
	["ours", "ulua", "both"]
		.map((reader) => {
			const { validCalledBroken, brokenCalledValid, unknown, sameLine, sameWords } = part[reader];
			return `  ${reader.padEnd(5)} valid called broken ${validCalledBroken}, broken called valid ${brokenCalledValid}, can't say ${unknown}, same line ${sameLine}, same words ${sameWords}`;
		})
		.join("\n");

// Start -----------------------------------------------------------------------------------------------------------------

async function main() {
	const { values: options } = parseArgs({
		options: { judge: { type: "string" }, readers: { type: "string" }, report: { type: "string" }, failures: { type: "string" }, luau: { type: "string" }, list: { type: "string" }, seed: { type: "string", default: "1" }, rounds: { type: "string", default: "10000" } },
	});
	const files = mkdtempSync(join(tmpdir(), "crc-readers-"));
	const report = {};
	const problems = [];
	const look = async (title, paths, name = (path) => path) => {
		const started = Date.now();
		const part = (report[title] = summary(await read(paths, options), name));
		part.seconds = (Date.now() - started) / 1000;
		console.log(`${title}: ${part.scripts} scripts, ${part.valid} valid and ${part.broken} broken for official Luau\n${table(part)}\n  only ours right ${part.onlyOursRight.length}, only Ulua right ${part.onlyUluaRight.length}, both wrong ${part.bothWrong.length}`);
		for (const [what, list] of [["The option hides a mistake", part.hidden], ["The option calls a valid script broken", part.newlyWrong]]) {
			for (const { script, official } of list) problems.push(`${what}: ${script} (official Luau: ${official})`);
		}
		return part;
	};
	try {
		const cases = readCases(readFileSync(join(import.meta.dirname, "cases.txt"), "utf8"));
		const names = new Map(cases.map(([name, source], index) => [join(files, `case-${index}.luau`), name, writeFileSync(join(files, `case-${index}.luau`), source)]));
		await look("Cases", [...names.keys()], (path) => names.get(path));
		const [seed, rounds] = [Number(options.seed), Number(options.rounds)];
		const damaged = async (title, scripts, first) => {
			// Long ones take their time and show nothing else.
			const short = scripts.filter((path) => statSync(path).size < 40_000);
			const paths = Array.from({ length: rounds }, (_, round) => {
				const path = join(files, `${first}-${seed + round}.luau`);
				writeFileSync(path, damage(readFileSync(short[randomFrom(seed + round)(short.length)], "utf8"), seed + round));
				return path;
			});
			const part = await look(title, paths, (path) => basename(path, ".luau"));
			mkdirSync(options.failures, { recursive: true });
			const keep = ["onlyOursRight", "onlyUluaRight", "bothWrong", "hidden", "newlyWrong"].flatMap((list) => part[list]);
			for (const { script } of keep.slice(0, 50)) writeFileSync(join(options.failures, `readers-${script}.luau`), readFileSync(join(files, `${script}.luau`)));
		};
		if (options.luau) {
			const scripts = ["tests", "bench"].flatMap((folder) => scriptsIn(join(options.luau, folder))).sort();
			await look("Luau's own scripts", scripts, (path) => relative(options.luau, path));
			// They use the rare parts of the language much more than games do.
			await damaged("Damaged scripts of Luau", scripts, "luau");
		}
		if (options.list) {
			const scripts = readFileSync(options.list, "utf8").split("\n").filter(Boolean);
			await look("Public projects", scripts, (path) => path.replace(/^.*target\/projects\//, ""));
			await damaged("Damaged scripts of projects", scripts, "project");
		}
	} finally {
		rmSync(files, { recursive: true });
		writeFileSync(options.report, `${JSON.stringify(report, null, "\t")}\n`);
	}
	if (problems.length) console.log(problems.join("\n"));
	process.exitCode = problems.length ? 1 : 0;
}

if (import.meta.main ?? process.argv[1] === import.meta.filename) await main();
