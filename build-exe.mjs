// Builds the plugin, and dist/ChatRuleChecker.exe with the plugin inside. Run: node build-exe.mjs
// Outside Windows it needs mingw-w64, and once: rustup target add x86_64-pc-windows-gnu
import { execFileSync } from "node:child_process";
import { copyFileSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { exeProblem, sha256, sourceHash } from "./tests/exe.mjs";

const root = import.meta.dirname;
const rust = join(root, "sharp-luau");
const TARGET = "x86_64-pc-windows-gnu";
execFileSync(process.execPath, ["build.mjs"], { cwd: root, stdio: "inherit" });
const source = sourceHash();
execFileSync("cargo", ["build", "--release", "--locked", "--target", TARGET, "--bin", "ChatRuleChecker"], {
	cwd: rust,
	stdio: "inherit",
	// Without the paths of this computer in it, and without what only a debugger needs.
	env: { ...process.env, RUSTFLAGS: `--remap-path-prefix ${homedir()}=.`, CARGO_PROFILE_RELEASE_STRIP: "true", CARGO_PROFILE_RELEASE_DEBUG: "0" },
});
const exe = join(root, "dist/ChatRuleChecker.exe");
copyFileSync(join(rust, "target", TARGET, "release/ChatRuleChecker.exe"), exe);
const compiler = execFileSync("rustc", ["--version"], { encoding: "utf8" }).trim();
writeFileSync(join(root, "dist/ChatRuleChecker.json"), `${JSON.stringify({ exe: sha256(readFileSync(exe)), source, compiler }, null, "\t")}\n`);
const problem = exeProblem();
if (problem) throw new Error(problem);
console.log(`Built dist/ChatRuleChecker.exe (${Math.round(readFileSync(exe).length / 1024)} KB)`);
