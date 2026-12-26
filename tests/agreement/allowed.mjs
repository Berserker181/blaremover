// Writes the list of operations that the live check may use: those that gave the same as official Luau often enough.
//
// Usage: node tests/agreement/allowed.mjs REPORT...
// The reports are those of `node tests/run.mjs agreement --rounds N`: test-results/logs/agreement-random.json.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** Fewer cases than this say too little about an operation. */
export const ENOUGH = 500;
export const list = join(import.meta.dirname, "../../sharp-luau/src/room/verified.txt");

/** What one report says. An operation with a difference that nobody can explain isn't on the list. */
export function verified(reports) {
	const counts = new Map();
	const wrong = new Set();
	for (const { random } of reports) {
		if (!random || random.notRun) throw new Error("This report has no random cases");
		for (const [name, count] of Object.entries(random.operations)) counts.set(name, (counts.get(name) ?? 0) + count);
		// A group is named "what is different: the operations in its smallest case". Without a name, any of them can be to blame.
		for (const { name } of random.groups) {
			const blamed = name.slice(name.lastIndexOf(": ") + 2).split(", ").filter((one) => one in random.operations);
			for (const one of blamed.length > 0 ? blamed : Object.keys(random.operations)) wrong.add(one);
		}
		if (random.problems.length > 0) throw new Error("Some of the cases didn't run");
	}
	return [...counts].filter(([name, count]) => count >= ENOUGH && !wrong.has(name)).sort(([a], [b]) => (a < b ? -1 : 1));
}

if (process.argv[1] === import.meta.filename) {
	const reports = process.argv.slice(2).map((file) => JSON.parse(readFileSync(file, "utf8")));
	if (reports.length === 0) throw new Error("Usage: node tests/agreement/allowed.mjs REPORT...");
	const cases = reports.reduce((all, { random }) => all + random.cases, 0);
	const lines = verified(reports).map(([name, count]) => `${name} ${count}`);
	const seeds = reports.map(({ random }) => `${random.from} to ${random.from + random.cases - 1}`).join(", ");
	writeFileSync(list, `-- Made by tests/agreement/allowed.mjs from ${cases} random cases (${seeds}). Don't change it by hand.\n${lines.join("\n")}\n`);
	console.log(`${lines.length} operations are on the list`);
}
