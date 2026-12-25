// Builds the plugin and runs every test. Usage: node tests/run-all.mjs
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
execFileSync(process.execPath, ["build.mjs"], { cwd: root, stdio: "inherit" });
// This also runs the finished plugin in a stand-in for Studio.
execFileSync("cargo", ["test", "--release"], { cwd: join(root, "sharp-luau"), stdio: "inherit" });
// The Windows program brings its own copy of the plugin.
if (!readFileSync(join(root, "dist/ChatRuleChecker.exe")).includes(readFileSync(join(root, "dist/ChatRuleChecker.rbxmx")))) {
	throw new Error("dist/ChatRuleChecker.exe has an older plugin inside. Build it again.");
}
console.log("All checks passed");
