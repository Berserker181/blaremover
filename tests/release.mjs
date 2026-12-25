// Collects the files and the text of a release, and stops if they don't belong together.
// Usage: node tests/release.mjs v2.1.0 OUTPUT_FOLDER
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { exeProblem, sha256 } from "./exe.mjs";

const root = join(import.meta.dirname, "..");
const FILES = ["ChatRuleChecker.exe", "ChatRuleChecker.rbxmx"];

/** The one version of the plugin and the program. */
export const version = (folder = root) => readFileSync(join(folder, "sharp-luau/Cargo.toml"), "utf8").match(/^version = "(.+)"$/m)[1];

/** What CHANGELOG.md says about a version, or null. */
export function changes(text, wanted) {
	const parts = text.replaceAll("\r\n", "\n").split(/^## /m).slice(1);
	const part = parts.find((one) => one.split(/\s/, 1)[0] === wanted);
	return part?.slice(part.indexOf("\n")).trim() || null;
}

/** Why this can't be released with that tag, or null. */
export function releaseProblem(tag, folder = root) {
	const now = version(folder);
	if (tag !== `v${now}`) return `the tag is ${tag}, but sharp-luau/Cargo.toml says ${now}`;
	if (!changes(readFileSync(join(folder, "CHANGELOG.md"), "utf8"), now)) return `CHANGELOG.md says nothing about ${now}`;
	if (!readFileSync(join(folder, "dist/ChatRuleChecker.rbxmx"), "utf8").includes(`local VERSION = "${now}"`)) return "the plugin in dist/ has another version. Run node build-exe.mjs";
	return exeProblem(folder);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
	const [tag, output] = process.argv.slice(2);
	if (!tag || !output) throw new Error("Usage: node tests/release.mjs TAG OUTPUT_FOLDER");
	const problem = releaseProblem(tag);
	if (problem) throw new Error(problem);
	mkdirSync(output, { recursive: true });
	const sums = FILES.map((name) => {
		copyFileSync(join(root, "dist", name), join(output, name));
		return `${sha256(readFileSync(join(root, "dist", name)))}  ${name}\n`;
	});
	writeFileSync(join(output, "SHA256SUMS.txt"), sums.join(""));
	const text = changes(readFileSync(join(root, "CHANGELOG.md"), "utf8"), version());
	writeFileSync(
		join(output, "notes.md"),
		`${text}

## Download

**ChatRuleChecker.exe** is all you need on Windows. Open it, and it puts the plugin into Roblox Studio. ChatRuleChecker.rbxmx is only the plugin, for when the button doesn't appear.

Windows may warn that it doesn't know who made the program, because it isn't signed. To see whether your file is the one from this page, run this in PowerShell in your downloads folder, and compare the result:

\`\`\`
(Get-FileHash ChatRuleChecker.exe).Hash.ToLower()
${sums[0].split(" ")[0]}
\`\`\`
`,
	);
	console.log(`${tag} is ready in ${output}`);
}
