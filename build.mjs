// Joins the source files into one readable plugin file. Run: node build.mjs
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";

const read = (name) => readFileSync(new URL(`src/${name}.luau`, import.meta.url), "utf8").replaceAll("\r\n", "\n");
// Each file only uses the ones before it.
const modules = ["Cleaner", "Paths", "Settings", "Program", "Fixes", "Report", "Objects", "Tree", "Scanner", "Ways", "Session", "Watcher", "Playtest", "Look", "Controls", "ProblemsPage", "SettingsPage", "HelpPage", "Window"];
// Inside the plugin there is one script, so each file becomes a block, and "require" becomes its result.
const types = new Set();
for (const name of modules) {
	for (const [, type] of read(name).matchAll(/^export type (\w+)/gm)) types.add(`${name}.${type}`);
}
const inline = (source) => source.replace(/^--!optimize 2\n/, "").replace(/require\("\.\/(\w+)"\)/g, "$1Module").replace(/^export type/gm, "type").replace(/\b(Program|Fixes|Report|Scanner|Tree|Ways|Session|Settings|Objects|Cleaner|Controls)\.([A-Z]\w+)\b(?!\s*[(.])/g, (all, module, name) => (types.has(`${module}.${name}`) ? "any" : all));

let bundle = "--!optimize 2\n-- Chat Rule Checker. Free and open source (MIT OR Apache-2.0). It only changes a script when you press Apply.\n\n";
for (const name of modules) {
	bundle += `local ${name}Module = (function()\n${inline(read(name)).trimEnd()}\nend)()\n\n`;
}
// The plugin and the program are one download, so they have one version.
const version = readFileSync(new URL("sharp-luau/Cargo.toml", import.meta.url), "utf8").match(/^version = "(.+)"$/m)[1];
const PLACE = 'local VERSION = "unbuilt"';
const main = inline(read("Plugin"));
if (main.split(PLACE).length !== 2) throw new Error("src/Plugin.luau has no single place for the version");
bundle += main.replace(PLACE, `local VERSION = "${version}"`);
if (bundle.includes("]]>")) throw new Error("source contains ]]>, which would break the plugin file");

mkdirSync(new URL("dist/", import.meta.url), { recursive: true });
writeFileSync(new URL("dist/ChatRuleChecker.luau", import.meta.url), bundle);
writeFileSync(
	new URL("dist/ChatRuleChecker.rbxmx", import.meta.url),
	`<roblox version="4">
	<Item class="Script" referent="RBX0">
		<Properties>
			<string name="Name">ChatRuleChecker</string>
			<ProtectedString name="Source"><![CDATA[${bundle}]]></ProtectedString>
		</Properties>
	</Item>
</roblox>
`,
);
console.log(`Built dist/ChatRuleChecker.rbxmx (${Math.round(bundle.length / 1024)} KB)`);
