-- A made-up game with 2,000 scripts and five problems buried in it. Run: luau tests/big-game.luau
local Checker = require("../src/Checker")

local HEAD = [[
local ModuleNN = {}
local Other = require(script.Parent.ModuleOO)
local Players = game:GetService("Players")
]]
local STEP = [[
function ModuleNN.stepSS(player, value)
	local total = if value > SS then value * 2 else 0
	for index, item in ipairs(player.Backpack:GetChildren()) do
		if item.Name == "ToolSS" and total < 100 then
			total += index
		elseif item:IsA("Folder") then
			Other.stepSS(player, total)
		end
	end
	return { total = total, name = "stepSS" }
end
]]
local TAIL = [[
remoteNN.OnServerEvent:Connect(function(player, id)
	ModuleNN.step1(player, PRICES[id])
end)
return ModuleNN]]

local function normal(i: number): string
	local parts = { HEAD }
	for n = 1, 12 do
		table.insert(parts, (string.gsub(STEP, "SS", tostring(n))))
	end
	table.insert(parts, TAIL)
	local text = string.gsub(table.concat(parts), "NN", tostring(i))
	return (string.gsub(text, "OO", tostring(i % 1900 + 1)))
end

local scripts: { { name: string, source: string } } = {}
for i = 1, 1994 do
	table.insert(scripts, { name = "Module" .. i, source = normal(i) })
end
local function bury(position: number, name: string, source: string)
	table.insert(scripts, position, { name = name, source = source })
end
bury(100, "SignWriter", "local S = {}\nfunction S.put(sign, words)\n\tsign.Gui.Label.Text = words\nend\nreturn S")
bury(900, "SignRelay", "local Writer = require(script.Parent.SignWriter)\nlocal R = {}\nfunction R.send(sign, words)\n\tWriter.put(sign, words)\nend\nreturn R")
bury(1700, "SignRemote", "local Relay = require(script.Parent.SignRelay)\nr.OnServerEvent:Connect(function(player, message)\n\tRelay.send(sign, message)\nend)")
bury(500, "Physics", normal(500) .. string.rep(" ", 300) .. "require(9876543210)")
bury(1300, "Rewards", normal(1300) .. "\nr2.OnServerEvent:Connect(function(player, reward)\n\tplayer.leaderstats.Coins.Value += reward\nend)")
bury(50, "Spinner", "while true do\n\tpart.CFrame *= CFrame.Angles(0, 1, 0)\nend")

local started, slowest = os.clock(), 0
local context = Checker.newContext()
for _, item in scripts do
	Checker.collect(item.source, context, item.name)
end
local collected = os.clock()
local found = {}
for _, item in scripts do
	local before = os.clock()
	for _, finding in Checker.checkScript(item.source, context) do
		table.insert(found, item.name .. ":" .. finding.rule)
	end
	slowest = math.max(slowest, os.clock() - before)
end
table.sort(found)
local wanted = "Physics:hidden-code Physics:off-screen-code Rewards:client-amount SignRemote:unfiltered-text Spinner:freezing-loop"
local lines = 0
for _, item in scripts do
	lines += #string.split(item.source, "\n")
end
print(`{#scripts} scripts, {lines} lines: learned in {math.round((collected - started) * 10) / 10}s, checked in {math.round((os.clock() - collected) * 10) / 10}s, slowest script {math.round(slowest * 1000)}ms`)
assert(table.concat(found, " ") == wanted, "wrong findings: " .. table.concat(found, " ", 1, math.min(#found, 12)))

-- One enormous script must not freeze Studio for long.
local huge = {}
for i = 1, 60 do
	table.insert(huge, (string.gsub(normal(i), "return Module%d+$", "")))
end
local before = os.clock()
Checker.checkScript(table.concat(huge, "\n"), context)
local seconds = os.clock() - before
print(`one script with {60 * 154} lines: {math.round(seconds * 1000)}ms`)
assert(seconds < 5, "too slow on a huge script")
print("big game passed")
