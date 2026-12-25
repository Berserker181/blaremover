// Makes a test game and a self-testing copy of the plugin, to try it in the real Roblox Studio.
// Usage: node build.mjs && node tests/studio-test.mjs <output folder> [scripts.json]
// Then copy SelfTest.rbxmx into Studio's Plugins folder, run tests/studio-run.mjs, and open TestGame.rbxlx.
// Remove SelfTest.rbxmx when you're done. The self-test uses its own port and its own settings, so an installed
// plugin and its program can stay as they are.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const out = process.argv[2] ?? join(root, "dist/studio-test");
mkdirSync(out, { recursive: true });
const cdata = (text) => `<![CDATA[${text.replaceAll("]]>", "]] >")}]]>`;
const escape = (text) => text.replace(/[<>&"]/g, (c) => `&#${c.charCodeAt(0)};`);

let id = 0;
const item = (className, name, source = "", inner = "") => `<Item class="${className}" referent="RBX${id++}"><Properties><string name="Name">${escape(name)}</string>${
	source ? `<ProtectedString name="Source">${cdata(source)}</ProtectedString>` : ""
}</Properties>${inner}</Item>`;
const file = (items) => `<roblox version="4">\n${items.join("\n")}\n</roblox>\n`;

const sample = {
	PetNames: "local ReplicatedStorage = game:GetService('ReplicatedStorage')\nReplicatedStorage.NamePet.OnServerEvent:Connect(function(player, petName)\n\tif cooldown[player] then return end\n\tlocal pet = workspace.Pets[player.Name]\n\tpet.Label.Text = petName\nend)",
	Names: "local Names = {}\nfunction Names.show(sign, words)\n\tsign.Gui.Label.Text = words\nend\nreturn Names",
	Signs: "local Names = require(script.Parent.Names)\nlocal Signs = {}\nfunction Signs.write(sign, words)\n\tNames.show(sign, words)\nend\nreturn Signs",
	SignRemote: "local Signs = require(script.Parent.Signs)\ngame.ReplicatedStorage.Sign.OnServerEvent:Connect(function(player, words)\n\tif cooldown[player] then return end\n\tSigns.write(workspace.Sign, words)\nend)",
	Reward: "local Signs = require(script.Parent.Signs)\ngame.ReplicatedStorage.Reward.OnServerEvent:Connect(function(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\n\tSigns.wriet(workspace.Sign, 'Reward!')\nend)",
	Spinner: "while true do\n\tscript.Parent.CFrame *= CFrame.Angles(0, 1, 0)\nend",
	HalfWritten: "local door = script.Parent\nif door.Locked.Value then\n\tprint('locked')",
	NewSyntax: "if local door = workspace:FindFirstChild('Door') then\n\tdoor:Destroy()\nend",
	OldBytes: "-- caf\u00e9\nworkspce.Door:Destroy()",
};
const scripts = process.argv[3] ? JSON.parse(readFileSync(process.argv[3], "utf8")) : sample;
const items = Object.entries(scripts).map(([name, source]) => item(/^return [\w{]|\nreturn [\w{]/.test(source) ? "ModuleScript" : /LocalPlayer|:FireServer\(/.test(source) ? "LocalScript" : "Script", name, source));
// Scripts that fail at the start of a playtest, and so many milliseconds later. Studio starts them before the plugin.
const fails = (kind) => [0, 10, 50, 100, 500, 1000, 4000].map((time) => item(kind, `Fails${time}`, `${time ? `task.wait(${time / 1000})\n` : ""}local words = script:GetAttribute("Words")\nprint(words.Length)`)).join("\n");
const server = [items.join("\n"), item("Folder", "Playtest", "", fails("Script") + item("ModuleScript", "FailsInside", "local words = script:GetAttribute('Words')\nreturn words.Length") + item("Script", "Asks", "require(script.Parent.FailsInside)"))];
const client = item("StarterPlayerScripts", "StarterPlayerScripts", "", fails("LocalScript"));
writeFileSync(join(out, "TestGame.rbxlx"), file([item("ServerScriptService", "ServerScriptService", "", server.join("\n")), item("StarterPlayer", "StarterPlayer", "", client), item("ServerStorage", "ServerStorage", "", item("Folder", "ChatRuleCheckerTestPlace"))]));

const read = (name) => readFileSync(join(root, name), "utf8").replaceAll("\r\n", "\n");
// Its own port, and its own names for settings, shortcuts and playtest news, in the plugin and in the tests. An installed
// plugin runs in the same playtest, and would get the news of the self-test if they had the same name.
const own = (source) => source.replaceAll("localhost:34910", "localhost:34911").replaceAll("ChatRuleChecker_", "ChatRuleCheckerSelfTest_").replaceAll("ChatRuleCheckerPlaytest", "ChatRuleCheckerSelfTestPlaytest");
const plugin = own(read("dist/ChatRuleChecker.luau"));
const modules = [...plugin.matchAll(/^local (\w+)Module = /gm)].map(([, name]) => `${name} = ${name}Module`);
const parts = [plugin, read("tests/runner.luau"), `local P = { ${modules.join(", ")}, session = session }`, own(read("tests/shared-tests.luau")), read("tests/studio-check.luau")];
writeFileSync(join(out, "SelfTest.rbxmx"), file([item("Script", "ChatRuleCheckerSelfTest", parts.join("\n"))]));

// A second game and plugin that only look at the window. See studio-look.luau.
const change = (text, from, to) => {
	if (!(typeof from === "string" ? text.includes(from) : from.test(text))) throw new Error(`The plugin no longer has ${from}`);
	return text.replaceAll(from, to);
};
let look = plugin.replaceAll('"ChatRuleCheckerSelfTest_', '"ChatRuleCheckerLook_').replaceAll('"ChatRuleChecker"', '"ChatRuleCheckerLook"');
// In a window of its own, with room for a small, a normal and a wide panel.
look = change(look, "Enum.InitialDockState.Right, false, false, 380, 560,", "Enum.InitialDockState.Float, true, true, 740, 720,");
look = change(look, 'widget.Title = "Chat Rule Checker"', 'widget.Title = "Chat Rule Checker look"');
look = change(look, "settings().Studio.ThemeChanged", "lookThemeChanged.Event");
look = change(look, "settings().Studio.Theme", "lookTheme");
// A script can't press a button, so what a press does is noted down.
look = change(look, /(\w+)\.Activated:Connect\(/g, "noteDown(lookPressable, $1, $1.Activated, ");
look = change(look, /(\w+)\.MouseEnter:Connect\(/g, "noteDown(lookHoverable, $1, $1.MouseEnter, ");
const helpers = `local lookTheme, lookThemeChanged = settings().Studio.Theme, Instance.new("BindableEvent")
local lookPressable: any, lookHoverable: any = setmetatable({}, { __mode = "k" }), setmetatable({}, { __mode = "k" })
local function noteDown(list: any, object: any, event: any, work: any)
	list[object] = list[object] or {}
	table.insert(list[object], work)
	return event:Connect(work)
end
local function setLookTheme(theme: any)
	lookTheme = theme
	lookThemeChanged:Fire()
end`;
writeFileSync(join(out, "LookTest.rbxmx"), file([item("Script", "ChatRuleCheckerLookTest", [helpers, look, read("tests/studio-look.luau")].join("\n"))]));
writeFileSync(join(out, "LookGame.rbxlx"), file([item("ServerScriptService", "ServerScriptService", "", items.join("\n")), item("ServerStorage", "ServerStorage", "", item("Folder", "ChatRuleCheckerLookPlace"))]));
console.log(`Wrote TestGame.rbxlx (${Object.keys(scripts).length} scripts) and SelfTest.rbxmx to ${out}`);
