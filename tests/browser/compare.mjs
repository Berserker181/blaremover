// Does the checker say in a browser what the program says? Every finding is compared in full: rule, words, place, route
// and corrections. `node tests/run.mjs browser` starts this. docs/testing.md says more.
//
// Usage: node tests/browser/compare.mjs --browser '["PROGRAM", "ITS OPTION", ...]' --list FILE --report FILE
//        [--damaged] [--hints] [--deep] [--rounds N] [--only NAME] [--seed N]
// PROFILE in the browser's options becomes a new empty folder, and the address of the page comes behind them. --list has the
// lines of listOf in tests/accuracy/projects.mjs.
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { build } from "../../browser/build.mjs";
import { damage } from "../ulua/compare.mjs";

const { values: options } = parseArgs({
	options: {
		browser: { type: "string" },
		list: { type: "string" },
		report: { type: "string" },
		damaged: { type: "boolean", default: false }, // also with one of five scripts damaged
		hints: { type: "boolean", default: false }, // also what `sharp-luau check` says about each script
		deep: { type: "boolean", default: false }, // also scripts that are nested as deeply as the parser allows
		joined: { type: "boolean", default: false }, // all projects as one game, instead of one by one
		rounds: { type: "string", default: "1" }, // how often each game is checked
		only: { type: "string" }, // projects, with commas between them
		seed: { type: "string", default: "1" },
		cores: { type: "string" }, // how many the program may use, on Linux
	},
});

const NESTED = {
	brackets: (n) => `print(${"(".repeat(n)}1${")".repeat(n)})`,
	tables: (n) => `local t = ${"{".repeat(n)}${"}".repeat(n)}`,
	functions: (n) => `${"local function f() ".repeat(n)}${"end ".repeat(n)}`,
	blocks: (n) => `${"if a then ".repeat(n)}${"end ".repeat(n)}`,
	calls: (n) => `${"f(".repeat(n)}${")".repeat(n)}`,
	callbacks: (n) => `${"f(function() ".repeat(n)}${"end) ".repeat(n)}`,
	minus: (n) => `local x = ${"- ".repeat(n)}1`,
	joined: (n) => `local x = ${"a .. ".repeat(n)}a`,
	added: (n) => `local x = ${"a + ".repeat(n)}a`,
	chain: (n) => `local x = a${".b".repeat(n)}`,
	elseif: (n) => `if a then ${"elseif a then ".repeat(n)}end`,
	types: (n) => `type A = ${"{".repeat(n)}number${"}".repeat(n)}`,
};

function tasksFrom(list) {
	const games = new Map();
	for (const line of readFileSync(list, "utf8").split("\n").filter(Boolean)) {
		const [project, name, file, place] = line.split("\t");
		if (options.only && !options.only.split(",").includes(project)) continue;
		// Bytes that are no text become the same sign as in the program. A mark at the start stays.
		const text = new TextDecoder("utf-8", { ignoreBOM: true }).decode(readFileSync(file));
		if (!games.has(project)) games.set(project, []);
		games.get(project).push({ name: name.split(".").at(-1), place: place || name, text });
	}
	const tasks = [...games].map(([name, scripts]) => ({ name, scripts }));
	const all = options.joined ? [{ name: "all as one game", scripts: tasks.flatMap(({ name, scripts }) => scripts.map((script) => ({ ...script, place: `${name}.${script.place}` }))) }] : [...tasks];
	const seed = Number(options.seed);
	if (options.damaged) for (const { name, scripts } of tasks) all.push({ name: `${name}, damaged`, scripts: scripts.map((script, at) => (at % 5 ? script : { ...script, text: damage(script.text, seed + at) })) });
	if (options.hints) for (const { name, scripts } of tasks) all.push({ name: `${name}, hints`, texts: scripts.map(({ text }) => text) });
	if (options.deep) for (const [name, make] of Object.entries(NESTED)) for (const n of [50, 100, 190, 400, 990]) all.push({ name: `${name}, ${n} deep`, scripts: [{ name: "Deep", place: "Deep", text: make(n) }] });
	return all;
}

/** What the program says: for each question the answer and the milliseconds. */
async function native(questions) {
	const manifest = join(import.meta.dirname, "../../browser/Cargo.toml");
	const cargo = ["cargo", "run", "-q", "--release", "--locked", "--example", "native", "--manifest-path", manifest];
	const [command, ...args] = options.cores ? ["taskset", "-c", `0-${options.cores - 1}`, ...cargo] : cargo;
	const child = spawn(command, args, { stdio: "pipe" });
	const read = async (stream) => {
		const parts = [];
		for await (const part of stream) parts.push(part);
		return Buffer.concat(parts).toString().split("\n").slice(0, -1);
	};
	const [answers, times, status] = [read(child.stdout), read(child.stderr), new Promise((resolve) => child.on("close", resolve))];
	for (const question of questions) if (!child.stdin.write(`${JSON.stringify(question)}\n`)) await new Promise((resolve) => child.stdin.once("drain", resolve));
	child.stdin.end();
	if (await status) throw new Error(`the program stopped: ${(await times).slice(-5).join("\n")}`);
	const all = await Promise.all([answers, times]);
	return all[0].map((json, at) => ({ json, ms: Number(all[1][at]) }));
}

/** Starts the browser with a page that asks for the tasks, and waits until it has done all of them. */
async function inBrowser(tasks, { wasm, worker }) {
	const files = { "/": ["text/html", readFileSync(join(import.meta.dirname, "runner.html"))], "/worker.js": ["text/javascript", worker], "/wasm": ["application/wasm", wasm] };
	const results = [];
	const profile = mkdtempSync(join(tmpdir(), "crc-browser-"));
	let end;
	const ended = new Promise((resolve, reject) => (end = { resolve, reject }));
	const server = createServer(async (request, response) => {
		const [, kind, at] = request.url.split("/");
		const say = (type, body) => response.writeHead(200, { "Content-Type": type }).end(body);
		if (files[request.url]) return say(...files[request.url]);
		if (kind === "tasks") return say("application/json", JSON.stringify({ tasks: tasks.length, rounds: Number(options.rounds), fresh: Number(options.rounds) > 1 }));
		if (kind === "task") return say("application/json", JSON.stringify(tasks[at]));
		if (request.method !== "POST") return response.writeHead(404).end();
		const parts = [];
		for await (const part of request) parts.push(part);
		const body = JSON.parse(Buffer.concat(parts));
		response.end();
		if (kind === "answer") results[at] = body;
		else end.resolve(body.agent);
	});
	await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
	const [program, ...args] = JSON.parse(options.browser).map((word) => word.replaceAll("PROFILE", profile));
	const child = spawn(program, [...args, `http://127.0.0.1:${server.address().port}/`], { stdio: "ignore", detached: true });
	child.on("error", end.reject);
	child.on("exit", (code) => end.reject(new Error(`the browser ended with ${code} after ${results.length} of ${tasks.length} tasks`)));
	try {
		return { agent: await ended, results };
	} finally {
		server.close();
		server.closeAllConnections();
		child.removeAllListeners("exit");
		const gone = new Promise((resolve) => child.once("exit", resolve));
		try { process.kill(-child.pid, "SIGKILL"); await gone; } catch {}
		rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
	}
}

const tasks = tasksFrom(options.list);
const built = build();
const wanted = await native(tasks.flatMap(({ scripts, texts }) => (texts ? texts.map((text) => ({ text })) : [{ scripts }])));
const { agent, results } = await inBrowser(tasks, built);

let next = 0;
const rows = tasks.map(({ name, scripts, texts }, at) => {
	const { ready, answers } = results[at];
	const expected = texts ? wanted.slice(next, (next += texts.length)) : Array(answers.length).fill(wanted[next++]);
	const differs = answers.flatMap((answer, index) => (answer.json === expected[index].json ? [] : [{ index, problem: answer.problem, says: answer.says, program: expected[index].json.slice(0, 2000), browser: answer.json?.slice(0, 2000) }]));
	const found = (texts ? expected : expected.slice(0, 1)).reduce((all, { json }) => all + JSON.parse(json).length, 0);
	const size = (scripts ?? texts.map((text) => ({ text }))).reduce((all, { text }) => all + text.length, 0);
	return { name, scripts: (scripts ?? texts).length, size, found, ready, ms: texts ? [answers.reduce((all, { ms }) => all + ms, 0)] : answers.map(({ ms }) => ms), programMs: (texts ? expected : expected.slice(0, 1)).reduce((all, { ms }) => all + ms, 0), bytes: answers.map(({ bytes }) => bytes), differs };
});
const wrong = rows.filter(({ differs }) => differs.length);
writeFileSync(options.report, `${JSON.stringify({ agent, wasm: built.wasm.length, rows }, null, "\t")}\n`);
const sum = (key) => rows.reduce((all, row) => all + row[key], 0);
console.log(`${agent}\n${rows.length} tasks, ${sum("scripts")} scripts, ${sum("found")} findings and hints: ${rows.length - wrong.length} the same in every word`);
for (const { name, differs } of wrong) console.log(`DIFFERENT ${name}: ${differs.length}, first ${differs[0].problem ?? "other words"} ${differs[0].says ?? ""}`);
process.exit(wrong.length ? 1 : 0);
