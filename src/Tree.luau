-- What the checker program is told about the game, apart from the text of scripts: every script, everything around
-- them, and the few other things that code works with. Each thing has a number, so that a new name or place for a
-- folder is one small message, and two things with the same name stay two things.

local Paths = require("./Paths")

local Tree = {}

-- What scripts send messages through, and what points to something else.
local TRACKED = {
	RemoteEvent = true, UnreliableRemoteEvent = true, RemoteFunction = true, BindableEvent = true, BindableFunction = true, ObjectValue = true,
}
-- Only the ones that run. A module has no switch.
local RUNS = { Script = true, LocalScript = true }
-- Session puts this on ServerStorage for a moment, to make a step in Studio's own history. It is not from the game.
Tree.MARK = "ChatRuleCheckerStep"
-- Some tools keep whole saves in an attribute. Nobody needs those to understand a script.
local LONGEST_TEXT, MOST_ATTRIBUTES, MOST_TAGS = 200, 50, 50

export type Thing = {
	id: number,
	name: string,
	class: string,
	parent: number?,
	run: string?,
	enabled: boolean?,
	value: number?,
	tags: { string }?,
	attributes: { [string]: any }?,
}
-- `mark` is all of it in one text, so that two looks can be compared quickly. An entry is never changed, only replaced.
export type Entry = { target: Instance, thing: Thing, mark: string }

function Tree.isTracked(object: Instance): boolean
	return TRACKED[object.ClassName] == true
end

-- Attributes with plain values. Others, such as colours, don't mean anything to the program.
local function attributesOf(object: Instance): ({ [string]: any }?, string)
	local names = {}
	for name, value in object:GetAttributes() do
		local kind = type(value)
		local isPlain = kind == "boolean" or (kind == "number" and math.abs(value) < math.huge) or (kind == "string" and #value <= LONGEST_TEXT)
		if isPlain and name ~= Tree.MARK then
			table.insert(names, name)
		end
	end
	if #names == 0 then
		return nil, ""
	end
	table.sort(names)
	local all, mark = {}, {}
	for index = 1, math.min(#names, MOST_ATTRIBUTES) do
		local value: any = object:GetAttribute(names[index])
		all[names[index]] = if type(value) == "string" then Paths.clean(value) else value
		mark[index] = `{names[index]}={type(value)}:{value}`
	end
	return all, table.concat(mark, "\0")
end

local function tagsOf(object: Instance): ({ string }?, string)
	local tags = object:GetTags()
	if #tags == 0 then
		return nil, ""
	end
	table.sort(tags)
	local clean = {}
	for index = 1, math.min(#tags, MOST_TAGS) do
		clean[index] = Paths.clean(tags[index])
	end
	return clean, table.concat(clean, "\0")
end

-- Looks at these things, and at everything around them. `old` is what the last look gave, and `numberOf` gives each
-- thing its number. `step` runs before each of the objects and may wait.
-- Returns what is there now, by number, and whether that is different from before.
function Tree.look(objects: { Instance }, old: { [number]: Entry }, numberOf: (Instance) -> number, step: () -> ()): ({ [number]: Entry }, boolean)
	local new: { [number]: Entry } = {}
	local isDifferent = false
	local add: (Instance) -> number
	add = function(object)
		local id = numberOf(object)
		if new[id] then
			return id
		end
		local class = object.ClassName
		local thing: Thing = { id = id, name = Paths.clean(object.Name), class = class }
		local entry: Entry = { target = object, thing = thing, mark = "" }
		new[id] = entry -- Before the others, because two ObjectValues can point to each other.
		local parent = object.Parent
		if parent and parent ~= game then
			thing.parent = add(parent)
		end
		if RUNS[class] then
			local item = object :: any
			thing.enabled = item.Enabled
			-- An old Studio may not have this.
			pcall(function()
				thing.run = item.RunContext.Name
			end)
		elseif class == "ObjectValue" then
			local value = (object :: any).Value
			-- Studio's own things can't be read.
			if value and value:IsDescendantOf(game) and pcall(Paths.of, value) then
				thing.value = add(value)
			end
		end
		local tags, attributes
		thing.tags, tags = tagsOf(object)
		thing.attributes, attributes = attributesOf(object)
		entry.mark = `{thing.name}\0{class}\0{thing.parent}\0{thing.run}\0{thing.enabled}\0{thing.value}\0{tags}\0\0{attributes}`
		if old[id] and old[id].mark == entry.mark then
			new[id] = old[id]
		else
			isDifferent = true
		end
		return id
	end
	for _, object in objects do
		step()
		if object:IsDescendantOf(game) then
			add(object)
		end
	end
	if not isDifferent then
		for id in old do
			if not new[id] then
				return new, true
			end
		end
	end
	return new, isDifferent
end

return Tree
