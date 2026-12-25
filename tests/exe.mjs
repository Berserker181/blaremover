// dist/ChatRuleChecker.exe is built by hand (node build-exe.mjs) and is in Git, so it can fall behind the source.
// dist/ChatRuleChecker.json has what it was built from.
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const root = join(import.meta.dirname, "..");
const PARTS = ["dist/ChatRuleChecker.rbxmx", "sharp-luau/Cargo.toml", "sharp-luau/Cargo.lock", "sharp-luau/build.rs", "sharp-luau/data", "sharp-luau/src"];

export const sha256 = (data) => createHash("sha256").update(data).digest("hex");

/** One number for everything that ends up in the program. */
export function sourceHash(folder = root) {
	const hash = createHash("sha256");
	const add = (path) => {
		if (statSync(path).isDirectory()) return readdirSync(path).sort().forEach((name) => add(join(path, name)));
		const data = readFileSync(path);
		hash.update(`${relative(folder, path).replaceAll("\\", "/")}\0${data.length}\0`).update(data);
	};
	for (const part of PARTS) add(join(folder, part));
	return hash.digest("hex");
}

/** What is wrong with the program in dist/, or null. */
export function exeProblem(folder = root) {
	const file = (name) => join(folder, "dist", name);
	if (!existsSync(file("ChatRuleChecker.exe"))) return "there is no dist/ChatRuleChecker.exe. Run node build-exe.mjs";
	const exe = readFileSync(file("ChatRuleChecker.exe"));
	if (!exe.includes(readFileSync(file("ChatRuleChecker.rbxmx")))) return "it has another plugin inside. Run node build-exe.mjs";
	if (!existsSync(file("ChatRuleChecker.json"))) return "nobody knows what it was built from. Run node build-exe.mjs";
	const from = JSON.parse(readFileSync(file("ChatRuleChecker.json"), "utf8"));
	if (from.exe !== sha256(exe)) return "dist/ChatRuleChecker.json is about another exe. Run node build-exe.mjs";
	if (from.source !== sourceHash(folder)) return "the checker's code changed after it was built. Run node build-exe.mjs";
	return null;
}
