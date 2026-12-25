// Runs every check at the same time. Usage: node tests/run-all.mjs <path to luau program>
import { execFile, execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const luau = process.argv[2] ?? "luau";
const root = join(import.meta.dirname, "..");
execFileSync(process.execPath, ["build.mjs"], { cwd: root, stdio: "inherit" });

// Test the exact code inside the install file, not just the separate source files.
const file = readFileSync(join(root, "dist/ChatRuleChecker.rbxmx"), "utf8");
const plugin = file.slice(file.indexOf("<![CDATA[") + 9, file.indexOf("]]>"));
const folder = mkdtempSync(join(tmpdir(), "chat-rule-checker-"));
const joined = join(folder, "plugin-run.luau");
const part = (name) => readFileSync(join(root, "tests", name), "utf8");
writeFileSync(joined, `${part("fake-studio.luau")}\n${plugin}\n${part("plugin-check.luau")}`);

const run = (script) =>
	new Promise((done) => {
		execFile(luau, [script], { cwd: root }, (error, stdout, stderr) => {
			console.log((stdout + stderr).trim());
			done(!error);
		});
	});
const results = await Promise.all(["tests/run.luau", "tests/tricky.luau", "tests/complex.luau", "tests/big-game.luau", joined].map(run));
rmSync(folder, { recursive: true, force: true });
if (results.includes(false)) {
	console.error("SOME CHECKS FAILED");
	process.exit(1);
}
console.log("All checks passed");
