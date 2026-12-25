// Shows what an older version of the checker says differently about public projects: which findings are gone, which are
// new, and which have another text, place or route.
// Usage: node tests/compare.mjs OLD [NEW] [--only PROJECT] [--short]
// OLD and NEW are commits, tags or branches. Without NEW it is the code as it is now.
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { difference, fetchProject, findingsOf, readProjects } from "./accuracy/projects.mjs";

const root = join(import.meta.dirname, "..");
const { positionals, values: options } = parseArgs({
	allowPositionals: true,
	options: { only: { type: "string" }, short: { type: "boolean", default: false } },
});
const [old, now] = positionals;
if (!old) {
	console.error("Usage: node tests/compare.mjs OLD [NEW] [--only PROJECT] [--short]");
	process.exit(2);
}

function git(...args) {
	const { status, stdout, stderr } = spawnSync("git", args, { cwd: root, encoding: "utf8" });
	if (status !== 0) throw new Error(stderr.trim());
	return stdout.trim();
}

/** What a version says. It is built in a folder of its own, so nothing here changes. */
function findingsAt(version, projects) {
	if (!version) return findingsOf(projects);
	const commit = git("rev-parse", "--verify", `${version}^{commit}`);
	const folder = join(root, "sharp-luau/target/versions", commit.slice(0, 12));
	rmSync(folder, { recursive: true, force: true });
	git("worktree", "prune");
	git("worktree", "add", "--detach", folder, commit);
	try {
		// Always the program from today: older versions don't have it.
		mkdirSync(join(folder, "sharp-luau/examples"), { recursive: true });
		copyFileSync(join(root, "sharp-luau/examples/findings.rs"), join(folder, "sharp-luau/examples/findings.rs"));
		return findingsOf(projects, join(folder, "sharp-luau"));
	} finally {
		git("worktree", "remove", "--force", folder);
	}
}

// The reserved ones are for the end of a phase, so nobody sees them here.
const wanted = readProjects().filter((project) => project.set !== "reserved" && (!options.only || project.name === options.only));
if (!wanted.length) throw new Error(`no open project is called ${options.only}`);
const projects = [];
for (const project of wanted) {
	const { problem, ...got } = fetchProject(project);
	if (problem) console.error(`NOT COMPARED: ${problem}`);
	else projects.push({ name: project.name, ...got });
}
const [before, after] = [findingsAt(old, projects), findingsAt(now, projects)];
const { gone, added } = difference(before, after);

// The same rule at the same line is one finding that changed, not one that went and one that came.
const place = ({ project, rule, script, line }) => JSON.stringify([project, rule, script, line]);
const show = ({ project, rule, script, line, code }) => `${project}  ${rule}  ${script}:${line}  ${code}`;
let changed = 0;
const lines = [];
for (const finding of gone) {
	const index = added.findIndex((other) => place(other) === place(finding));
	if (index < 0) {
		lines.push(`- ${show(finding)}`);
		continue;
	}
	const [other] = added.splice(index, 1);
	changed++;
	const parts = Object.keys(finding).map((key) => [key, JSON.stringify(finding[key]), JSON.stringify(other[key])]);
	const differ = parts.filter(([, one, two]) => one !== two);
	lines.push(`~ ${show(finding)}${differ.map(([key, one, two]) => `\n    ${key} before: ${one}\n    ${key} now:    ${two}`).join("")}`);
}
lines.push(...added.map((finding) => `+ ${show(finding)}`));
if (!options.short) for (const line of lines.sort()) console.log(line);
console.log(`${projects.length} projects: ${before.length} findings before, ${after.length} after. ${gone.length - changed} gone, ${added.length} new, ${changed} changed`);
if (projects.length < wanted.length) process.exitCode = 3;
