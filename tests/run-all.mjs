// Builds the plugin and runs every test. Usage: node tests/run-all.mjs
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
execFileSync(process.execPath, ["build.mjs"], { cwd: root, stdio: "inherit" });
// This also runs the finished plugin in a stand-in for Studio.
execFileSync("cargo", ["test", "--release"], { cwd: join(root, "sharp-luau"), stdio: "inherit" });
// The self-test for the real Studio, in the stand-in. It proves the self-test itself; only Studio proves the rest.
const files = mkdtempSync(join(tmpdir(), "crc-self-test-"));
execFileSync(process.execPath, [join(root, "tests/studio-test.mjs"), files], { stdio: "inherit" });
execFileSync("cargo", ["test", "--release", "--test", "plugin", "--", "--ignored", "the_self_test"], { cwd: join(root, "sharp-luau"), stdio: "inherit", env: { ...process.env, CRC_SELF_TEST: files } });
rmSync(files, { recursive: true });
// The Windows program brings its own copy of the plugin.
if (!readFileSync(join(root, "dist/ChatRuleChecker.exe")).includes(readFileSync(join(root, "dist/ChatRuleChecker.rbxmx")))) {
	throw new Error("dist/ChatRuleChecker.exe has an older plugin inside. Build it again.");
}
console.log("All checks passed");
