// Reads the output of the tests, so that tests/run.mjs can say what was tested. tests/tools-test.mjs tests this.
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const lines = (output) => output.split(/\r?\n/);

/** What `cargo test` did: also the names of the tests that were left out, and what tests count inside themselves. */
export function countTests(output) {
	const counts = { passed: 0, failed: 0, ignored: [], inside: [] };
	let ignored = 0;
	for (const line of lines(output)) {
		const result = line.match(/^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored;/);
		if (result) {
			counts.passed += Number(result[1]);
			counts.failed += Number(result[2]);
			ignored += Number(result[3]);
		}
		const left = line.match(/^test (\S+)(?: - .*)? \.\.\. ignored/);
		if (left) counts.ignored.push(left[1]);
		if (/^(\d+ of \d+ (tests passed|.* right|damaged scripts .*|runs as expected)|\d+ passed, \d+ failed)$/.test(line)) counts.inside.push(line);
	}
	while (counts.ignored.length < ignored) counts.ignored.push("(a test without a name)");
	return counts;
}

/** The seven numbers for Luau's own scripts, from the lines of sharp-luau/tests/conformance.rs. */
export function conformanceTotals(output) {
	const totals = { original: 0, modified: 0, unsupported: 0, host: 0, skipped: 0, expectedFailures: 0, unexpected: 0 };
	const cuts = { still: 0 };
	const details = [];
	for (const line of lines(output)) {
		// With one test, the first line can come after "test conformance ... ".
		const at = line.indexOf("CONFORMANCE\t");
		if (at < 0) continue;
		const [, verdict, kind, script, detail = ""] = line.slice(at).split("\t");
		details.push({ verdict, kind, script, detail });
		if (verdict === "skipped") totals.skipped++;
		else if (verdict === "passed") totals[kind]++;
		else if (verdict === "expected failure") {
			totals.expectedFailures++;
			if (kind === "cut") cuts.still++;
			else totals[kind]++;
		} else totals.unexpected++;
	}
	const text = [
		`original scripts that pass: ${totals.original}`,
		`scripts that pass with parts left out: ${totals.modified}`,
		`scripts for things we don't have: ${totals.unsupported}`,
		`scripts that need Luau's own test program: ${totals.host}`,
		`scripts skipped, because they weren't asked for: ${totals.skipped}`,
		`expected failures: ${totals.expectedFailures} (${totals.unsupported + totals.host} of these scripts, and ${cuts.still} parts that are left out)`,
		`unexpected: ${totals.unexpected}`,
	].join("\n");
	const ran = details.length - totals.skipped;
	const problem = totals.unexpected ? `${totals.unexpected} unexpected results` : ran === 0 ? "no official script ran" : null;
	return { ...totals, partsLeftOut: cuts.still, details, text, problem };
}

/** The steps of the Studio self-test. `source` is tests/studio-check.luau: a step that never reported is missing. */
export function studioTotals(output, source) {
	const names = [...source.matchAll(/^\s*(?:step|report)\("((?:[^"\\]|\\.)*)"/gm)].map(([, name]) => name);
	const told = lines(output).map((line) => line.match(/\bCRC (PASS|FAIL) (.*)$/)).filter(Boolean);
	const passed = names.filter((name) => told.some(([, verdict, text]) => verdict === "PASS" && (text === name || text.startsWith(`${name}: `))));
	const failed = told.filter(([, verdict]) => verdict === "FAIL").map(([, , text]) => text);
	const missing = names.filter((name) => !told.some(([, , text]) => text === name || text.startsWith(`${name}: `)));
	const done = lines(output).some((line) => /\bCRC DONE \d+ passed, 0 failed/.test(line));
	const problem = failed.length ? `${failed.length} steps failed` : missing.length ? `these steps never reported: ${missing.join("; ")}` : !names.length ? "no steps in tests/studio-check.luau" : !done ? "it didn't end with 0 failed" : null;
	return { expected: names.length, passed: passed.length, failed, missing, problem };
}

/** One number for all scripts in a folder, the same for Windows and Unix line ends. */
export function scriptsHash(folder) {
	const hash = createHash("sha256");
	for (const name of readdirSync(folder).filter((name) => name.endsWith(".luau")).sort()) {
		const text = Buffer.from(readFileSync(join(folder, name), "latin1").replaceAll("\r\n", "\n"), "latin1");
		hash.update(`${name}\0${text.length}\0`).update(text);
	}
	return hash.digest("hex");
}

/** Whether a check takes longer than before. Times differ by a few tens of percent on their own, so only "much" counts. */
export function slower({ ms }, { ms: before }) {
	if (ms - before <= 5) return null;
	return ms > before * 2 ? "much" : ms > before * 1.3 ? "a little" : null;
}
