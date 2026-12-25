// Changes public projects at random, and compares what the program remembers with a complete check after each change.
// Usage: node tests/changes.mjs [--rounds 40] [--seed 1] [--only PROJECT]
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { fetchProject, listOf, readProjects } from "./accuracy/projects.mjs";

const { values: options } = parseArgs({
	options: { rounds: { type: "string", default: "40" }, seed: { type: "string", default: "1" }, only: { type: "string" } },
});
// The reserved ones are for the end of a phase, so nobody sees them here.
const wanted = readProjects().filter((project) => project.set !== "reserved" && (!options.only || project.name === options.only));
if (!wanted.length) throw new Error(`no open project is called ${options.only}`);
const projects = [];
for (const project of wanted) {
	const { problem, folder, scripts } = fetchProject(project);
	if (problem) throw new Error(problem);
	projects.push({ ...project, folder, scripts });
}
const folder = mkdtempSync(join(tmpdir(), "changes-"));
try {
	const list = join(folder, "projects.txt");
	writeFileSync(list, listOf(projects));
	const args = ["test", "--release", "--test", "incremental", "--", "--ignored", "--nocapture", "--exact", "random_changes_in_public_projects"];
	const env = { ...process.env, PROJECTS: list, ROUNDS: options.rounds, SEED: options.seed };
	const { status } = spawnSync("cargo", args, { cwd: join(import.meta.dirname, "../sharp-luau"), env, stdio: "inherit" });
	process.exitCode = status ?? 1;
} finally {
	rmSync(folder, { recursive: true, force: true });
}
