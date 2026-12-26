// Public Roblox projects as test material: downloads them, checks them, and compares two versions of the checker.
// They are fixed to a commit and a checksum in projects.json, and never become part of this repository.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync } from "node:fs";
import { basename, dirname, join, relative, sep } from "node:path";

const root = join(import.meta.dirname, "../..");
const rust = join(root, "sharp-luau");
const file = (name) => join(import.meta.dirname, name);
export const readProjects = () => JSON.parse(readFileSync(file("projects.json"), "utf8"));

/** All scripts of a folder, in an order that is the same on every computer. */
export function scriptsOf(folder) {
	const all = [];
	const look = (inside) => {
		for (const entry of readdirSync(inside, { withFileTypes: true })) {
			const path = join(inside, entry.name);
			if (entry.isDirectory() && entry.name !== ".git") look(path);
			else if (entry.isFile() && /\.luau?$/.test(entry.name)) all.push(relative(folder, path).split(sep).join("/"));
		}
	};
	look(folder);
	return all.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

/** The same for the same scripts, whatever Git did with the ends of the lines. */
export function hashOf(folder, scripts) {
	const hash = createHash("sha256");
	for (const name of scripts) {
		const text = Buffer.from(readFileSync(join(folder, name), "latin1").replaceAll("\r\n", "\n"), "latin1");
		hash.update(`${name}\0${text.length}\0`).update(text);
	}
	return hash.digest("hex");
}

/** "src/server/Shop/init.server.luau" is the script src.server.Shop, as Rojo does it. */
export function nameOf(path) {
	const [folder, name] = [dirname(path), basename(path).replace(/\.luau?$/, "").replace(/\.(server|client|plugin)$/, "")];
	const parts = folder === "." ? [] : folder.split("/");
	return (name === "init" && parts.length ? parts : [...parts, name]).join(".").replaceAll("\t", " ");
}

/**
 * The place that each script has in the game, as Rojo builds it from the project's own file: "src/shared/Shop.luau" is
 * ReplicatedStorage.Shared.Shop. Nothing for a script that the file doesn't bring into a game.
 */
export function placesOf(folder, scripts) {
	const inside = readdirSync(folder).filter((name) => name.endsWith(".project.json"));
	const isGame = (name) => readProject(join(folder, name))?.tree?.$className === "DataModel";
	const usual = "default.project.json";
	// A library has no place of its own. Its other files build test games, and those say little about it.
	const project = inside.includes(usual) ? usual : inside.sort().find(isGame);
	const all = new Map();
	if (!project || !isGame(project)) return all;
	const known = scripts.map((script) => ({ script, path: script.split("/") }));
	const put = (path, place) => {
		const parts = path.split("/").filter((part) => part !== "" && part !== ".");
		for (const { script, path } of known) {
			if (!parts.every((part, at) => path[at] === part)) continue;
			// "$path" can name one file, or a folder with everything in it.
			const rest = path.slice(parts.length).join("/");
			const name = rest === "" ? "" : nameOf(`x/${rest}`).slice(2);
			all.set(script, [...place, ...(name === "" ? [] : [name])].join("."));
		}
	};
	const look = (node, place) => {
		const path = node.$path?.optional ?? node.$path;
		if (typeof path === "string" && place.length) put(path.replaceAll("\\", "/"), place);
		for (const [name, child] of Object.entries(node)) {
			if (!name.startsWith("$") && child && typeof child === "object") look(child, [...place, name]);
		}
	};
	look(readProject(join(folder, project)).tree, []);
	return all;
}

function readProject(path) {
	try {
		// Some have notes and commas that JSON doesn't allow.
		return JSON.parse(readFileSync(path, "utf8").replace(/^\s*\/\/.*$/gm, "").replace(/,(\s*[}\]])/g, "$1"));
	} catch {
		return undefined;
	}
}

/**
 * Downloads a project once, into a folder that Git ignores. Gives { folder, scripts }, or { problem } if it isn't
 * there or isn't what projects.json says.
 */
export function fetchProject({ name, repo, commit, sha256, scripts: count }, target = join(rust, "target/projects"), { source = `https://github.com/${repo}` } = {}) {
	const folder = join(target, `${name}-${commit.slice(0, 12)}`);
	if (!existsSync(folder)) {
		// Under another name until it is complete.
		const part = `${folder}.part`;
		rmSync(part, { recursive: true, force: true });
		mkdirSync(part, { recursive: true });
		// Only the scripts: some of these projects have hundreds of megabytes of pictures and models.
		const steps = [
			["init", "-q"],
			["config", "core.autocrlf", "false"],
			["remote", "add", "origin", source],
			["config", "remote.origin.promisor", "true"],
			["config", "remote.origin.partialclonefilter", "blob:none"],
			["config", "core.sparseCheckout", "true"],
			["sparse-checkout", "set", "--no-cone", "*.lua", "*.luau", "*.project.json", "LICENSE*", "LICENCE*"],
			["fetch", "-q", "--depth", "1", "--filter=blob:none", "origin", commit],
			["checkout", "-q", "FETCH_HEAD"],
		];
		for (const args of steps) {
			const { status, stderr, error } = spawnSync("git", args, { cwd: part, encoding: "utf8" });
			if (status !== 0) {
				rmSync(part, { recursive: true, force: true });
				return { problem: `${name} could not be downloaded: ${error?.message ?? stderr.trim()}` };
			}
		}
		renameSync(part, folder);
	}
	const scripts = scriptsOf(folder);
	const found = hashOf(folder, scripts);
	if (found !== sha256) return { problem: `${name}: ${scripts.length} scripts with the checksum ${found}, but projects.json says ${count} with ${sha256 || "none"}` };
	return { folder, scripts };
}

/** Lines of "project TAB name of the script TAB file TAB place in the game", for the Rust programs that read them. */
export const listOf = (projects) =>
	projects
		.flatMap(({ name, folder, scripts }) => {
			const places = placesOf(folder, scripts);
			return scripts.map((script) => `${name}\t${nameOf(script)}\t${join(folder, script)}\t${places.get(script) ?? ""}\n`);
		})
		.join("");

/** What the checks say about these projects: one object for each finding. `program` is the Rust folder of another version. */
export function findingsOf(projects, program = rust) {
	const { status, stdout, stderr, error } = spawnSync("cargo", ["run", "-q", "--release", "--example", "findings"], { cwd: program, input: listOf(projects), encoding: "utf8", maxBuffer: 1 << 30 });
	if (status !== 0) throw new Error(error?.message ?? stderr.slice(-2000));
	return stdout.split("\n").filter(Boolean).map((line) => JSON.parse(line));
}

/** What is only in the one list or only in the other. Two equal findings count as two. */
export function difference(before, after) {
	const left = new Map();
	for (const finding of before.map((finding) => JSON.stringify(finding))) left.set(finding, (left.get(finding) ?? 0) + 1);
	const added = [];
	for (const finding of after.map((finding) => JSON.stringify(finding))) {
		if (left.get(finding)) left.set(finding, left.get(finding) - 1);
		else added.push(JSON.parse(finding));
	}
	const gone = [...left].flatMap(([finding, count]) => Array.from({ length: count }, () => JSON.parse(finding)));
	return { gone, added };
}
