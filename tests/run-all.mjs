// Builds the plugin and runs every test. Usage: node tests/run-all.mjs
import { execFileSync } from "node:child_process";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
execFileSync(process.execPath, ["build.mjs"], { cwd: root, stdio: "inherit" });
// This also runs the finished plugin in a stand-in for Studio.
execFileSync("cargo", ["test", "--release"], { cwd: join(root, "sharp-luau"), stdio: "inherit" });
console.log("All checks passed");
