-- Goes through the game once, and collects every script and everything else that is worth a look.

local ScriptEditorService = game:GetService("ScriptEditorService")
local TextChatService = game:GetService("TextChatService")
local Players = game:GetService("Players")

local Objects = require("./Objects")
local Paths = require("./Paths")
local Program = require("./Program")

local Scanner = {}

Scanner.PLACES = {
	"Workspace", "ReplicatedFirst", "ReplicatedStorage", "ServerScriptService", "ServerStorage",
	"StarterGui", "StarterPack", "StarterPlayer", "Chat", "TextChatService", "Lighting", "SoundService", "Teams",
	-- Nobody normally puts scripts in these, which makes them good places to hide one.
	"MaterialService", "JointsService", "LocalizationService", "TestService", "InsertService", "Players",
}
local SCRIPTS = { Script = true, LocalScript = true, ModuleScript = true }
-- A back door can keep its asset number in a value object instead of in the code.
local VALUES = { IntValue = true, NumberValue = true, StringValue = true }

-- One script, as the checker program knows it.
export type Known = { target: any, source: string, path: string }
export type Found = {
	known: { Known },
	numbers: { string },
	items: { Program.Item },
	objects: { Instance }, -- What the items are about.
	unread: number,
}

function Scanner.isScript(object: Instance): boolean
	return SCRIPTS[object.ClassName] == true
end

function Scanner.read(target: any): string?
	local ok, source = pcall(function()
		return ScriptEditorService:GetEditorSource(target)
	end)
	return if ok and type(source) == "string" then source else nil
end

function Scanner.note(found: Found, rule: string, object: Instance)
	table.insert(found.objects, object)
	table.insert(found.items, { rule = rule, where = Program.clean(Paths.of(object)), object = #found.objects })
	if rule == "unread-script" then
		found.unread += 1
	end
end

-- Looks at some objects. `step` runs before each one, and may wait, or stop everything with an error.
function Scanner.look(objects: { Instance }, found: Found, world: Objects.World, step: (Found) -> ()): number
	local spawns = 0
	local numbers = {}
	for _, object in objects do
		step(found)
		local class, name = object.ClassName, object.Name
		if SCRIPTS[class] then
			local source = Scanner.read(object)
			if source then
				table.insert(found.known, { target = object, source = source, path = Program.clean(Paths.of(object)) })
			else
				Scanner.note(found, "unread-script", object)
			end
			if Objects.isSuspiciousName(name) then
				Scanner.note(found, "odd-name", object)
			end
			if Objects.neverRuns(object) then
				Scanner.note(found, "wrong-place-script", object)
			end
		elseif VALUES[class] then
			if string.find(tostring((object :: any).Value), "^%d%d%d%d%d%d+$") then
				numbers[Program.clean(name)] = true
			end
		elseif class == "TextBox" then
			Scanner.note(found, "text-box", object)
		elseif class == "Tool" then
			if Objects.isToolWithoutHandle(object) then
				Scanner.note(found, "tool-handle", object)
			end
		elseif class == "SpawnLocation" then
			if object:IsDescendantOf(workspace) then
				spawns += if Objects.isUsableSpawn(object, world) then 1 else 0
				for _, rule in Objects.checkSpawn(object, world) do
					Scanner.note(found, rule, object)
				end
			end
		end
		if Objects.isAdminTool(name) then
			local parent = object.Parent
			if not (parent and Objects.isAdminTool(Paths.of(parent))) then
				Scanner.note(found, "admin-tool", object)
			end
		end
	end
	for number in numbers do
		table.insert(found.numbers, number)
	end
	return spawns
end

function Scanner.empty(): Found
	return { known = {}, numbers = {}, items = {}, objects = {}, unread = 0 }
end

-- Looks at the whole game.
function Scanner.scan(step: (Found) -> ()): Found
	local found, world = Scanner.empty(), Objects.world()
	local spawns = 0
	for _, name in Scanner.PLACES do
		local ok, service = pcall(function()
			return game:GetService(name)
		end)
		if ok then
			spawns += Scanner.look(service:GetDescendants(), found, world, step)
		end
	end
	if spawns == 0 and Players.CharacterAutoLoads then
		Scanner.note(found, "no-spawn", workspace)
	end
	if TextChatService.ChatVersion == Enum.ChatVersion.LegacyChatService then
		Scanner.note(found, "old-chat-system", TextChatService)
	end
	return found
end

return Scanner
