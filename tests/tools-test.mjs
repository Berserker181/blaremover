// Tests what counts and judges the other tests: a mistake here would make a bad run look good.
// Run: node tests/tools-test.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { certainty, interval, judge, percent, readLabels, shares } from "./accuracy/measure.mjs";
import { conformanceTotals, countTests, scriptsHash, slower, studioTotals } from "./count.mjs";
import { makeCase, operations, simpler, text } from "./agreement/cases.mjs";
import { Comparison, explanation, group, kindOfDifference, random } from "./agreement/compare.mjs";
import { AREAS, makeProgram } from "./agreement/programs.mjs";
import { ENOUGH, list, verified } from "./agreement/allowed.mjs";
import { damage, readCases, summary } from "./ulua/compare.mjs";
import { exeProblem, sha256, sourceHash } from "./exe.mjs";
import { changes, releaseProblem, version } from "./release.mjs";

const root = join(import.meta.dirname, "..");
const folder = mkdtempSync(join(tmpdir(), "crc-tools-"));
after(() => rmSync(folder, { recursive: true }));

/** Starts tests/run.mjs, or Cargo, with other settings. */
const run = (args, env = {}, command = process.execPath, cwd = root) => {
	const all = { ...process.env, CRC_RESULTS: join(folder, "results"), ...env };
	for (const [name, value] of Object.entries(env)) if (value === undefined) delete all[name];
	delete all.NODE_TEST_CONTEXT;
	return spawnSync(command, args, { cwd, env: all, encoding: "utf8" });
};

test("asking for the official scripts without them is a failure", () => {
	for (const LUAU_CONFORMANCE of [undefined, "", join(folder, "missing")]) {
		const { status, stdout, stderr } = run(["test", "--release", "--test", "conformance"], { LUAU_CONFORMANCE }, "cargo", join(root, "sharp-luau"));
		assert.notEqual(status, 0, stdout + stderr);
	}
	mkdirSync(join(folder, "empty"));
	const empty = run(["test", "--release", "--test", "conformance"], { LUAU_CONFORMANCE: join(folder, "empty") }, "cargo", join(root, "sharp-luau"));
	assert.notEqual(empty.status, 0, "an empty folder");
});

test("the runner says that it is incomplete when the official scripts are missing or from another version", () => {
	writeFileSync(join(folder, "one.luau"), "return 'OK'");
	for (const LUAU_CONFORMANCE of [join(folder, "missing"), folder]) {
		const { status, stdout } = run(["tests/run.mjs", "conformance"], { LUAU_CONFORMANCE });
		assert.equal(status, 3, stdout);
		assert.match(stdout, /NOT RUN: official Luau scripts/);
		assert.doesNotMatch(stdout, /All checks passed/);
	}
});

test("the runner refuses what it doesn't know", () => {
	for (const args of [[], ["everything"], ["quick", "full"], ["full", "--without", "tests"], ["quick", "--without", "exe"]]) {
		assert.equal(run(["tests/run.mjs", ...args]).status, 2, args.join(" "));
	}
});

test("a random case depends only on its number, and has simpler versions", () => {
	assert.equal(text(makeCase(4711)), text(makeCase(4711)));
	assert.notEqual(text(makeCase(1)), text(makeCase(2)));
	for (let number = 1; number <= 200; number++) {
		const whole = makeCase(number);
		assert.ok(operations(whole).size > 0, text(whole));
		for (const small of simpler(whole)) assert.ok(text(small).length < text(whole).length);
	}
});

test("makes the same random programs from the same numbers, about each subject in turn, and simpler ones of them", () => {
	for (let number = 1; number <= 200; number++) {
		const whole = makeProgram(number);
		assert.equal(text(whole), text(makeProgram(number)));
		assert.ok(operations(whole).has(AREAS[number % AREAS.length]), text(whole));
		for (const small of simpler(whole)) assert.ok(text(small).length < text(whole).length);
	}
});

test("names what differs between two interpreters", () => {
	const line = (count, done, ...rest) => ["1", count, done, ...rest].join("\t");
	const number = (bits, shown) => `number ${bits} ${shown}`;
	const [zero, minus, five, nan] = [number("0000000000000000", "0"), number("8000000000000000", "-0"), number("4014000000000000", "5"), number("nan", "nan")];
	assert.equal(kindOfDifference(line(2, "true", zero, "|"), line(2, "true", minus, "|")), "sign of zero");
	assert.equal(kindOfDifference(line(2, "true", nan, "|"), line(2, "true", five, "|")), "NaN on one side");
	assert.equal(kindOfDifference(line(2, "true", five, "|"), line(2, "true", number("4014000000000000", "5.0"), "|")), "number as text");
	assert.equal(kindOfDifference(line(2, "true", five, "|"), line(2, "true", "nil", "|")), "type");
	assert.equal(kindOfDifference(line(2, "true", "nil", "|"), line(1, "true", "|")), "number of results");
	assert.equal(kindOfDifference(line(2, "true", five, "|e1 e2"), line(2, "true", five, "|e2 e1")), "order or kind of side effects");
	assert.equal(kindOfDifference(line(2, "false", "string 1 a", "|"), line(2, "false", "string 1 b", "|")), "error text");
	assert.equal(kindOfDifference(line(2, "false", "string 1 a", "|"), line(2, "true", five, "|")), "an error on one side");
	assert.equal(kindOfDifference(line(2, "true", five, "|"), undefined), "no result");
	const entry = (id, smallest) => ({ case: id, what: "number", operations: ["%"], smallest });
	assert.deepEqual(group([entry(1, "return 10 % 7"), entry(2, "return 1 % 2")]), [{ name: "number: %", count: 2, smallest: "return 1 % 2", cases: [1, 2] }]);
});

test("excuses only the order in which C++ checks two arguments", () => {
	const line = (argument, name = "pow", events = "|e1") => `7\t2\tfalse\tstring 7${argument} ./s.luau:9: invalid argument #${argument} to '${name}' (number expected, got nil)\t${events}`;
	assert.equal(explanation(line(2), line(1))?.id, "argument order");
	const twice = (first, second) => `${line(first)} ${line(second)}`;
	assert.equal(explanation(twice(2, 2), twice(1, 2))?.id, "argument order");
	assert.equal(explanation(twice(2, 1), twice(1, 2)), undefined);
	for (const [official, ours] of [[line(1), line(2)], [line(2), line(1, "fmod")], [line(2, "max"), line(1, "max")], [line(2), line(1, "pow", "|e2")], [line(2), "7\t1\ttrue\t|"]]) assert.equal(explanation(official, ours), undefined);
});

test("excuses the sign of a NaN in a text, and nothing else about it", () => {
	const line = (...values) => ["7", values.length + 1, "true", ...values, "|"].join("\t");
	assert.equal(explanation(line("string 3 NAN"), line("string 4 -NAN"))?.id, "sign of NaN");
	for (const [official, ours] of [["string 3 nan", "string 3 inf"], ["string 5 nan 1", "string 6 -nan 2"], ["string 1 1", "string 2 -1"], ["string 3 nan", "number nan nan"]]) assert.equal(explanation(line(official), line(ours)), undefined);
	assert.equal(explanation(line("string 3 nan", "string 1 1"), line("string 4 -nan", "string 1 2")), undefined);
});

test("finds a mistake in an interpreter, makes it small, and says when a program gives nothing", { skip: process.platform === "win32" }, async () => {
	// Stand-ins for the two programs. One of them is wrong about every remainder.
	const program = (name, result) => {
		const path = join(folder, name);
		writeFileSync(path, `#!${process.execPath}\nconst { readFileSync } = require("node:fs");\nconst cases = readFileSync(process.argv.at(-1), "utf8").matchAll(/^C\\((\\d+), function\\(\\) (.*) end\\)$/gm);\nfor (const [, number, body] of cases) { ${result} }\n`, { mode: 0o755 });
		return path;
	};
	const right = program("right", 'console.log(number + "\\t2\\ttrue\\tnumber 3ff0000000000000 1\\t|");');
	const wrong = program("wrong", 'console.log(number + "\\t2\\ttrue\\tnumber " + (/ % /.test(body) ? "4000000000000000 2" : "3ff0000000000000 1") + "\\t|");');
	const silent = program("silent", "");
	const failures = join(folder, "agreement-failures");
	const compare = async (ours) => {
		const comparison = new Comparison({ luau: right, ours });
		try {
			return await random(comparison, { seed: 1, rounds: 100, failures });
		} finally {
			comparison.close();
		}
	};
	const same = await compare(right);
	assert.equal(same.differences + same.problems.length, 0);
	assert.equal(same.comparisons, 200);
	const found = await compare(wrong);
	const wanted = Array.from({ length: 100 }, (_, index) => text(makeCase(index + 1))).filter((body) => / % /.test(body)).length;
	assert.equal(found.differences, wanted * 2);
	assert.ok(wanted > 5);
	assert.ok(found.groups[0].smallest.length < 30, found.groups[0].smallest);
	assert.match(found.groups[0].name, /^number: .*%/);
	assert.match(readFileSync(join(failures, "agreement-1.luau"), "utf8"), /--rounds 1 --seed/);
	assert.ok((await compare(silent)).problems.length);
});

test("the comparison with official Luau is incomplete without it", () => {
	const { status, stdout } = run(["tests/run.mjs", "agreement", "--rounds", "10"], { LUAU_CONFORMANCE: join(folder, "missing") });
	assert.equal(status, 3, stdout);
	assert.match(stdout, /NOT RUN/);
});

test("the comparison of the parsers damages scripts the same way each time, and counts who is right", () => {
	const source = "local a = 1\nlocal b = f(a, 2)\nprint(a + b)\n";
	const all = Array.from({ length: 100 }, (_, seed) => damage(source, seed));
	assert.deepEqual(all, Array.from({ length: 100 }, (_, seed) => damage(source, seed)));
	assert.ok(new Set(all).size > 30, "many kinds of damage");
	const cases = readCases("-- note\n--- one\nprint(1)\n--- two\n@brackets 2\n");
	assert.deepEqual(cases, [["one", "print(1)\n"], ["two", "print(((1)))\n"]]);

	const [fine, broken] = [{ state: "fine", line: 0, words: "" }, { state: "broken", line: 3, words: "no" }];
	const says = (judge, ours, ulua, both) => ({ judge, ours, ulua, both });
	const found = summary(new Map([["same", says(broken, broken, broken, broken)], ["hidden", says(broken, broken, fine, fine)], ["new", says(fine, fine, broken, broken)], ["limit", says({ ...broken, state: "limit" }, fine, broken, fine)], ["bytes", says(fine, fine, { ...fine, state: "unknown", line: -1 }, fine)]]), (path) => path);
	const names = (list) => found[list].map(({ script }) => script);
	assert.deepEqual([found.valid, found.broken], [2, 3]);
	assert.deepEqual([names("hidden"), names("newlyWrong"), names("onlyUluaRight"), names("bothWrong")], [["hidden"], ["new"], ["limit"], []]);
	assert.deepEqual(names("onlyOursRight"), ["hidden", "new", "bytes"]);
	assert.deepEqual(found.ulua, { validCalledBroken: 1, brokenCalledValid: 1, unknown: 1, sameLine: 2, sameWords: 2 });
});

test("a Studio run without Studio is not a success", { skip: process.platform === "win32" }, () => {
	const { status, stdout } = run(["tests/run.mjs", "studio"]);
	assert.equal(status, 3, stdout);
	assert.match(stdout, /NOT RUN: self-test in the real Studio/);
});

test("counts Rust tests, and names the ones that are left out", () => {
	const output = `running 3 tests
test benchmark ... ignored, this measures
174 of 174 tests passed
test src/lib.rs - Vm (line 3) ... ok
test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 6.08s
test result: FAILED. 2 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out`;
	assert.deepEqual(countTests(output), { passed: 3, failed: 1, ignored: ["benchmark", "(a test without a name)"], inside: ["174 of 174 tests passed"] });
});

test("counts each kind of official script apart", () => {
	const line = (...parts) => ["CONFORMANCE", ...parts].join("\t");
	const good = [
		`test conformance ... ${line("passed", "original", "calls", "0.1 s ")}`,
		line("passed", "modified", "basic", "0.1 s "),
		line("expected failure", "cut", "basic", "0.0 s why"),
		line("expected failure", "unsupported", "native", "0.0 s why"),
		line("expected failure", "host", "cyield", "0.0 s why"),
		line("skipped", "not asked for", "gc", ""),
	];
	const { details, text, ...totals } = conformanceTotals(good.join("\r\n"));
	assert.deepEqual(totals, { original: 1, modified: 1, unsupported: 1, host: 1, skipped: 1, expectedFailures: 3, partsLeftOut: 1, unexpected: 0, problem: null });
	assert.equal(details.length, 6);
	for (const verdict of ["FAILED", "PASSED UNEXPECTEDLY"]) {
		assert.match(conformanceTotals([...good, line(verdict, "cut", "gc", "")].join("\n")).problem, /1 unexpected/);
	}
	assert.match(conformanceTotals(good[5]).problem, /no official script ran/);
	assert.match(conformanceTotals("").problem, /no official script ran/);
});

test("a Studio step that never reported is missing", () => {
	const source = `\t\treport("shared tests", ok)\n\t\tstep("finds things", function()\n\t\tstep("stops: at once", function()\n\tlocal function step(name)`;
	const lines = ["CRC PASS shared tests", "CRC PASS finds things: 3 things", "x CRC PASS stops: at once", "CRC DONE 3 passed, 0 failed"];
	assert.equal(studioTotals(lines.join("\r\n"), source).problem, null);
	assert.equal(studioTotals(lines.join("\n"), source).passed, 3);
	assert.match(studioTotals(lines.filter((line) => !line.includes("finds")).join("\n"), source).problem, /never reported: finds things/);
	assert.match(studioTotals([...lines, "CRC FAIL finds things: no"].join("\n"), source).problem, /1 steps failed/);
	assert.match(studioTotals(lines.slice(0, 3).join("\n"), source).problem, /didn't end/);
	assert.match(studioTotals("", source).problem, /never reported/);
	assert.ok(studioTotals("", readFileSync(join(root, "tests/studio-check.luau"), "utf8")).expected >= 21);
});

test("the official scripts have the same number with Windows line ends", () => {
	const [unix, windows] = ["unix", "windows"].map((name) => join(folder, name));
	for (const [path, end] of [[unix, "\n"], [windows, "\r\n"]]) {
		mkdirSync(path);
		writeFileSync(join(path, "a.luau"), `print(1)${end}print(2)`);
	}
	assert.equal(scriptsHash(unix), scriptsHash(windows));
	writeFileSync(join(windows, "a.luau"), "print(1)\r\nprint(3)");
	assert.notEqual(scriptsHash(unix), scriptsHash(windows));
});

test("notices a Windows program with an older plugin, older code, or that someone swapped", () => {
	const copy = join(folder, "project");
	mkdirSync(join(copy, "dist"), { recursive: true });
	for (const part of ["Cargo.toml", "Cargo.lock", "build.rs", "data", "src"]) cpSync(join(root, "sharp-luau", part), join(copy, "sharp-luau", part), { recursive: true });
	const write = (name, text) => writeFileSync(join(copy, name), text);
	const exe = (plugin) => {
		write("dist/ChatRuleChecker.rbxmx", plugin);
		write("dist/ChatRuleChecker.exe", `MZ${plugin}...`);
		write("dist/ChatRuleChecker.json", JSON.stringify({ exe: sha256(`MZ${plugin}...`), source: sourceHash(copy) }));
	};
	assert.match(exeProblem(copy), /there is no/);
	exe("plugin 1");
	assert.equal(exeProblem(copy), null);
	write("dist/ChatRuleChecker.rbxmx", "plugin 2");
	assert.match(exeProblem(copy), /another plugin/);
	exe("plugin 2");
	write("sharp-luau/src/lib.rs", "// changed");
	assert.match(exeProblem(copy), /code changed/);
	exe("plugin 2");
	write("dist/ChatRuleChecker.exe", "MZplugin 2, changed");
	assert.match(exeProblem(copy), /another exe/);
	rmSync(join(copy, "dist/ChatRuleChecker.json"));
	assert.match(exeProblem(copy), /nobody knows/);
});

test("the measured share comes with how sure it is", () => {
	assert.equal(percent(interval(5, 5)), "57% to 100%");
	assert.equal(percent(interval(0, 3)), "0% to 56%");
	assert.equal(percent(interval(90, 100)), "83% to 94%");
	assert.equal(interval(0, 0), null);
	const { precision, recall, f1 } = shares({ right: 6, wrong: 2, missed: 6 });
	assert.deepEqual([precision, recall, f1], [0.75, 0.5, 0.6]);
	assert.deepEqual(shares({ right: 0, wrong: 0, missed: 0 }).f1, null);
});

test("a rule that promises more than the labels say is a failure", () => {
	const old = { promise: 0.9, since: "0.1.0", on: true };
	assert.equal(certainty(old, 10, 10).state, "broken");
	assert.equal(certainty(old, 0, 0).state, "not proven");
	assert.equal(certainty(old, 5, 0).state, "not proven");
	assert.equal(certainty(old, 100, 0).state, "proven");
	assert.equal(certainty({ ...old, promise: null }, 0, 100).state, "no promise");
	const fresh = { ...old, since: "0.2.0" };
	assert.equal(certainty(fresh, 20, 0).state, "too early");
	assert.equal(certainty({ ...fresh, on: false }, 20, 0).problem, undefined);
	assert.equal(certainty(fresh, 60, 0).problem, undefined);
});

test("the first label that fits a finding counts", () => {
	const labels = readLabels("# about\na\tr\tX.Y:3\tright\t\tone line\n*\tr\t~loadstring\twrong\tlibrary\tcode\n*\tr\tnote~nil\tunsure\t\tmessage\n");
	const finding = { project: "a", rule: "r", script: "X.Y", line: 3, code: "loadstring(x)", note: "is nil" };
	const of = (more) => judge(labels, [{ ...finding, ...more }])[0].label?.verdict;
	assert.equal(of({}), "right");
	assert.equal(of({ line: 4 }), "wrong");
	assert.equal(of({ line: 4, code: "" }), "unsure");
	assert.equal(of({ line: 4, code: "", note: "" }), undefined);
	assert.equal(of({ rule: "other" }), undefined);
	assert.throws(() => readLabels("a\tr\t*\twrong\t\tno cause\n"), /line 1/);
	assert.throws(() => readLabels("a\tr\t*\tmaybe\t\tno verdict\n"), /line 1/);
	assert.ok(readLabels().length > 50);
});

test("a check that became much slower is a failure, but not one that is a little slower", () => {
	assert.equal(slower({ ms: 100 }, { ms: 40 }), "much");
	assert.equal(slower({ ms: 70 }, { ms: 40 }), "a little");
	assert.equal(slower({ ms: 40 }, { ms: 40 }), null);
	assert.equal(slower({ ms: 5 }, { ms: 1 }), null, "too short to say");
});

test("comparing a version with itself shows no difference, and an unknown one is a failure", () => {
	const none = run(["tests/compare.mjs", "no-such-version"]);
	assert.notEqual(none.status, 0, none.stdout);
	assert.notEqual(run(["tests/compare.mjs"]).status, 0);
});

test("an operation that differs from official Luau, or was rarely compared, is not on the list for live checks", () => {
	const random = (operations, groups = [], problems = []) => ({ random: { operations, groups: groups.map((name) => ({ name })), problems } });
	const names = (...reports) => verified(reports).map(([name]) => name);
	assert.deepEqual(names(random({ "*": ENOUGH, "+": ENOUGH - 1 })), ["*"]);
	assert.deepEqual(names(random({ "+": ENOUGH - 1 }), random({ "+": 1 })), ["+"]);
	assert.deepEqual(names(random({ "*": ENOUGH, "+": ENOUGH }, ["another number: +"])), ["*"]);
	assert.deepEqual(names(random({ "*": ENOUGH, "+": ENOUGH }, ["another number"])), []);
	assert.throws(() => names({ random: { notRun: "no Luau" } }));
	assert.throws(() => names(random({ "*": ENOUGH }, [], ["it stopped"])));
	const saved = readFileSync(list, "utf8").split("\n").filter((line) => line && !line.startsWith("--"));
	assert.ok(saved.length > 50 && saved.every((line) => Number(line.split(" ").at(-1)) >= ENOUGH));
});
test("nobody changed the unseen games or their labels", () => {
	const holdout = join(root, "tests/accuracy/holdout");
	const sums = readFileSync(join(holdout, "SHA256SUMS"), "utf8").trim().split(/\r?\n/).map((line) => line.split(/ +/).reverse());
	const games = readdirSync(holdout).filter((name) => name.endsWith(".luau")).sort();
	assert.deepEqual(games, sums.map(([name]) => name));
	for (const [name, sum] of sums) assert.equal(sha256(readFileSync(join(holdout, name), "latin1").replaceAll("\r\n", "\n")), sum, name);
});

test("a release needs the right tag, and the plugin has the version of the program", () => {
	assert.equal(releaseProblem(`v${version()}`), null);
	assert.match(releaseProblem("v0.0.1"), /the tag is v0\.0\.1/);
	assert.match(releaseProblem(version()), /the tag is/);
	assert.match(readFileSync(join(root, "dist/ChatRuleChecker.rbxmx"), "utf8"), new RegExp(`^local VERSION = "${version().replaceAll(".", "\\.")}"$`, "m"));
});

test("the text of a release is the part about its version", () => {
	const text = "# News\n\n## 2.1.0 (today)\n\n- new\n\n## 2.1.0-dev\n\n- old\n\n## 1.0.0\n";
	assert.equal(changes(text, "2.1.0"), "- new");
	assert.equal(changes(text, "2.1.0-dev"), "- old");
	assert.equal(changes(text, "1.0.0"), null);
	assert.equal(changes(text, "2.1"), null);
});

test("the list of Roblox's names is made well", (t) => {
	const script = join(root, "sharp-luau/tools/roblox_data_test.py");
	const python = ["python3", "python"].find((name) => spawnSync(name, ["-c", "pass"]).status === 0);
	if (!python) return t.skip("there is no Python here");
	const { status, stderr } = run(["-B", script], {}, python);
	assert.equal(status, 0, stderr);
});
