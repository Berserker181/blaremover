--@ family: shared module library
--@ about: Utility modules used by several games: serialising, base64, random names, a debug console.
--@@ ReplicatedStorage.Util.Base64 (ModuleScript)
local alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/" --! scrambled-code: fine | the usual base64 letters
local Base64 = {}
function Base64.encode(data: string): string
	local out = {}
	for i = 1, #data, 3 do
		local a, b, c = string.byte(data, i, i + 2)
		local n = bit32.lshift(a, 16) + bit32.lshift(b or 0, 8) + (c or 0)
		for shift = 18, 0, -6 do
			local index = bit32.band(bit32.rshift(n, shift), 63) + 1
			table.insert(out, string.sub(alphabet, index, index))
		end
	end
	return table.concat(out)
end
return Base64
--@@ ReplicatedStorage.Util.Names (ModuleScript)
local syllables = { "ka", "ro", "mi", "zen", "tal", "vi", "no", "sha" }
local Names = {}
function Names.random(rng: Random, count: number): string
	local parts = table.create(count)
	for i = 1, count do
		parts[i] = syllables[rng:NextInteger(1, #syllables)]
	end
	local name = table.concat(parts)
	return string.upper(string.sub(name, 1, 1)) .. string.sub(name, 2)
end
function Names.initials(name: string): string
	return string.char(string.byte(name, 1), 46) --! scrambled-code: fine
end
return Names
--@@ ReplicatedStorage.Util.Crc (ModuleScript)
local lookup = { --! scrambled-code: fine | a well-known table for checksums
	0x00000000, 0x77073096, 0xEE0E612C, 0x990951BA, 0x076DC419, 0x706AF48F, 0xE963A535, 0x9E6495A3,
	0x0EDB8832, 0x79DCB8A4, 0xE0D5E91E, 0x97D2D988, 0x09B64C2B, 0x7EB17CBD, 0xE7B82D07, 0x90BF1D91,
}
return function(text: string): number
	local crc = 0xFFFFFFFF
	for i = 1, #text do
		crc = bit32.bxor(crc, string.byte(text, i))
		crc = bit32.bxor(bit32.rshift(crc, 4), lookup[bit32.band(crc, 15) + 1])
		crc = bit32.bxor(bit32.rshift(crc, 4), lookup[bit32.band(crc, 15) + 1])
	end
	return bit32.bnot(crc)
end
--@@ ReplicatedStorage.Util.Maid (ModuleScript)
local Util = require(script.Parent.Tables) --! load-loop #circle: confirmed
local Maid = {}
Maid.__index = Maid
function Maid.new()
	return setmetatable({ tasks = Util.empty() }, Maid)
end
return Maid
--@@ ReplicatedStorage.Util.Tables (ModuleScript)
local Maid = require(script.Parent.Maid) --! load-loop #circle: confirmed
local Tables = { cleaner = Maid }
function Tables.empty()
	return {}
end
function Tables.keys(source)
	local keys = {}
	for key in source do
		table.insert(keys, key)
	end
	return keys
end
return Tables
--@@ ServerScriptService.DebugConsole (Script)
local allowed = { [game.CreatorId] = true }
local Names = require(game.ReplicatedStorage.Util.Names)
local remote = game.ReplicatedStorage.DebugCommand
local commands = {}
function commands.name(player)
	player:SetAttribute("Codename", Names.random(Random.new(), 3))
end
function commands.kick(player, target)
	target:Kick("Removed by an admin") --! client-kick: fine | only for allowed people
end
remote.OnServerEvent:Connect(function(player, name, ...)
	if not allowed[player.UserId] then
		return
	end
	local command = commands[name]
	if command then
		command(player, ...) --! hidden-code: fine | functions of this script
	end
end)
--@@ ServerScriptService.Plugins (Script)
local id = 4872109553
require(id):Setup("theme") --! hidden-code: confirmed
