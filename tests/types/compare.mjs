// Compares our hints from written types with what official Luau says about the same small scripts.
//
//   node tests/types/compare.mjs --analyze PROGRAM --ours PROGRAM [--save]
//
// PROGRAM is `luau-analyze` from https://github.com/luau-lang/luau/releases, of the version in tests/luau.json, and our
// `sharp-luau`. With --save it writes `official.txt`, which `cargo test --test types_compared` goes by, so nobody needs
// the official program for that.
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";

const { values } = parseArgs({ options: { analyze: { type: "string" }, ours: { type: "string" }, save: { type: "boolean", default: false } } });
if (!values.analyze || !values.ours) throw new Error("this needs --analyze PROGRAM and --ours PROGRAM");
const here = import.meta.dirname;
const { version } = JSON.parse(readFileSync(join(here, "../luau.json"), "utf8"));
const cases = readFileSync(join(here, "cases.luau"), "utf8").split(/^--- /m).slice(1).map((text) => {
	const end = text.indexOf("\n");
	return { name: text.slice(0, end), code: text.slice(end + 1) };
});

/** The lines that a program finds something in, with the first message of each. */
function linesOf(program, args, found) {
	const { error, stdout, stderr } = spawnSync(program, args, { encoding: "utf8" });
	if (error) throw error;
	const lines = new Map();
	for (const text of `${stdout}\n${stderr}`.split("\n")) {
		const match = found.exec(text);
		// The first line is "--!strict".
		if (match && !lines.has(match[1] - 1)) lines.set(match[1] - 1, match[2]);
	}
	return lines;
}

const folder = mkdtempSync(join(tmpdir(), "crc-types-"));
const rows = [];
const count = { both: 0, "only official": 0, "only ours": 0 };
try {
	for (const { name, code } of cases) {
		const file = join(folder, "case.luau");
		writeFileSync(file, `--!strict\n${code}`);
		const official = linesOf(values.analyze, ["--formatter=plain", file], /case\.luau:(\d+):[\d-]+: \(\w+\) (?!LocalUnused|FunctionUnused|ImplicitReturn)(.*)/);
		const ours = linesOf(values.ours, ["check", file], /case\.luau:(\d+):\d+: \w+: (.*)/);
		rows.push(`${name}\t${[...official.keys()].join(",") || "-"}`);
		for (const line of [...new Set([...official.keys(), ...ours.keys()])].sort((a, b) => a - b)) {
			const who = official.has(line) ? (ours.has(line) ? "both" : "only official") : "only ours";
			count[who]++;
			console.log(`${who.padEnd(14)} ${name}, line ${line}: ${official.get(line) ?? ours.get(line)}`);
		}
	}
} finally {
	rmSync(folder, { recursive: true });
}
console.log(`${cases.length} scripts. Lines with a finding: ${Object.entries(count).map(([who, many]) => `${many} ${who}`).join(", ")}`);
if (values.save) writeFileSync(join(here, "official.txt"), `# The lines in which luau-analyze ${version} finds something in cases.luau, in strict mode. Made by compare.mjs --save.\n${rows.join("\n")}\n`);
