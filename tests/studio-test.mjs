// Makes a test game and a self-testing copy of the plugin, to try it in the real Roblox Studio.
// Usage: node build.mjs && node tests/studio-test.mjs <output folder> [scripts.json]
// Then start the program, copy SelfTest.rbxmx into Studio's Plugins folder, open TestGame.rbxlx, and read the lines
// starting with "CRC" in Studio's Output window. Remove SelfTest.rbxmx when you're done.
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
	OldBytes: "-- caf\u00e9\nworkspce.Door:Destroy()",
};
const scripts = process.argv[3] ? JSON.parse(readFileSync(process.argv[3], "utf8")) : sample;
const items = Object.entries(scripts).map(([name, source]) => item(/^return [\w{]|\nreturn [\w{]/.test(source) ? "ModuleScript" : /LocalPlayer|:FireServer\(/.test(source) ? "LocalScript" : "Script", name, source));
writeFileSync(join(out, "TestGame.rbxlx"), file([item("ServerScriptService", "ServerScriptService", "", items.join("\n")), item("ServerStorage", "ServerStorage", "", item("Folder", "ChatRuleCheckerSelfTest"))]));

const plugin = readFileSync(join(root, "dist/ChatRuleChecker.luau"), "utf8");
const check = readFileSync(join(root, "tests/studio-check.luau"), "utf8");
writeFileSync(join(out, "SelfTest.rbxmx"), file([item("Script", "ChatRuleCheckerSelfTest", `${plugin}\n${check}`)]));
console.log(`Wrote TestGame.rbxlx (${Object.keys(scripts).length} scripts) and SelfTest.rbxmx to ${out}`);
