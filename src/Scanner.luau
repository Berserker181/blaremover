-- Goes through the game, and collects every script and everything else that is worth a look.

local ScriptEditorService = game:GetService("ScriptEditorService")
local TextChatService = game:GetService("TextChatService")
local Players = game:GetService("Players")

local Objects = require("./Objects")
local Paths = require("./Paths")
local Program = require("./Program")
local Tree = require("./Tree")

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

export type Read = { target: any, source: string }
export type Found = {
	known: { Read },
	watched: { Instance }, -- Everything worth a look, in the order of the game.
	unreadable: { [Instance]: boolean },
}
-- What is wrong with things, apart from the text of scripts.
export type Things = {
	items: { Program.Item },
	objects: { Instance }, -- What the items are about.
	numbers: { string },
}

function Scanner.isScript(object: Instance): boolean
	return SCRIPTS[object.ClassName] == true
end

local LOOKED_AT = { TextBox = true, Tool = true, SpawnLocation = true }

-- Most things in a game are parts and folders, which are never looked at again.
function Scanner.isWorthALook(object: Instance): boolean
	local class = object.ClassName
	return SCRIPTS[class] == true or LOOKED_AT[class] == true or VALUES[class] == true or Tree.isTracked(object) or Objects.isAdminTool(object.Name)
end

function Scanner.read(target: any): string?
	-- This runs for every script after each change, so it doesn't make a function each time.
	local ok, source = pcall(ScriptEditorService.GetEditorSource, ScriptEditorService, target)
	return if ok and type(source) == "string" then source else nil
end

function Scanner.pathOf(object: Instance): string
	return Paths.of(object)
end

function Scanner.empty(): Found
	return { known = {}, watched = {}, unreadable = {} }
end

-- Goes through some objects. `step` runs before each one, and may wait, or stop everything with an error.
function Scanner.collect(objects: { Instance }, found: Found, step: (Found) -> ())
	for _, object in objects do
		step(found)
		if Scanner.isWorthALook(object) then
			table.insert(found.watched, object)
			if Scanner.isScript(object) then
				local source = Scanner.read(object)
				if source then
					table.insert(found.known, { target = object, source = source })
				else
					found.unreadable[object] = true
				end
			end
		end
	end
end

-- Puts things in the order of the game, as GetDescendants gives them.
function Scanner.inOrder(objects: { Instance }): { Instance }
	local places: { [Instance]: { [Instance]: number } } = {}
	local wayTo: { [Instance]: { number } } = {}
	for _, object in objects do
		local way, at = {}, object
		while at.Parent do
			local parent = at.Parent :: Instance
			if not places[parent] then
				local place = {}
				for index, child in parent:GetChildren() do
					place[child] = index
				end
				places[parent] = place
			end
			table.insert(way, 1, places[parent][at])
			at = parent
		end
		wayTo[object] = way
	end
	local sorted = table.clone(objects)
	table.sort(sorted, function(a, b)
		local first, second = wayTo[a], wayTo[b]
		for index = 1, math.min(#first, #second) do
			if first[index] ~= second[index] then
				return first[index] < second[index]
			end
		end
		return #first < #second
	end)
	return sorted
end

-- Goes through the whole game.
function Scanner.scan(step: (Found) -> ()): Found
	local found = Scanner.empty()
	for _, name in Scanner.PLACES do
		local ok, service = pcall(function()
			return game:GetService(name)
		end)
		if ok then
			Scanner.collect(service:GetDescendants(), found, step)
		end
	end
	return found
end

-- What is wrong with these objects. With a `world`, also what is wrong with the game as a whole. This is quick
-- enough to do again and again, because only things worth a look are in the list.
function Scanner.check(watched: { Instance }, unreadable: { [Instance]: boolean }, world: Objects.World?, step: () -> ()): Things
	local things: Things = { items = {}, objects = {}, numbers = {} }
	local function note(rule: string, object: Instance)
		table.insert(things.objects, object)
		table.insert(things.items, { rule = rule, where = Scanner.pathOf(object), object = #things.objects })
	end
	local spawns = 0
	local numbers = {}
	for _, object in watched do
		step()
		local class, name = object.ClassName, object.Name
		if SCRIPTS[class] then
			if unreadable[object] then
				note("unread-script", object)
			end
			if Objects.isSuspiciousName(name) then
				note("odd-name", object)
			end
			if Objects.neverRuns(object) then
				note("wrong-place-script", object)
			end
		elseif VALUES[class] then
			if string.find(tostring((object :: any).Value), "^%d%d%d%d%d%d+$") then
				numbers[Paths.clean(name)] = true
			end
		elseif class == "TextBox" then
			note("text-box", object)
		elseif class == "Tool" then
			if Objects.isToolWithoutHandle(object) then
				note("tool-handle", object)
			end
		elseif class == "SpawnLocation" then
			if world and object:IsDescendantOf(workspace) then
				spawns += if Objects.isUsableSpawn(object, world) then 1 else 0
				for _, rule in Objects.checkSpawn(object, world) do
					note(rule, object)
				end
			end
		end
		if Objects.isAdminTool(name) then
			local parent = object.Parent
			if not (parent and Objects.isAdminTool(Paths.of(parent))) then
				note("admin-tool", object)
			end
		end
	end
	for number in numbers do
		table.insert(things.numbers, number)
	end
	table.sort(things.numbers)
	if world and spawns == 0 and Players.CharacterAutoLoads then
		note("no-spawn", workspace)
	end
	if world and TextChatService.ChatVersion == Enum.ChatVersion.LegacyChatService then
		note("old-chat-system", TextChatService)
	end
	return things
end

-- Whether two looks at the game found the same.
function Scanner.isSame(a: Things, b: Things): boolean
	if #a.items ~= #b.items or table.concat(a.numbers, "\n") ~= table.concat(b.numbers, "\n") then
		return false
	end
	for index, item in a.items do
		local other = b.items[index]
		if item.rule ~= other.rule or item.where ~= other.where or a.objects[index] ~= b.objects[index] then
			return false
		end
	end
	return true
end

return Scanner
