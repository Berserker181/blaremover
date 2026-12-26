-- Looks whether the names that scripts write lead to something in the game: workspace.Door.Handle.
-- The checker program finds the ways in the scripts, and leaves out what may be missing. It doesn't know what is in the
-- game besides scripts, so this looks for the thing itself, in the game as it is right now.

local Paths = require("./Paths")

local Ways = {}

-- A way in a script. `kinds` has a sign for each name: ":" for one that can only be a child, and "." for one that can
-- also be a property. The first `before` names are about another line, so they are only followed.
export type Way = {
	script: number, text: number?, where: string, line: number,
	from: string, names: { string }, kinds: string, before: number,
}

-- What is in here is often copied to another place while the game runs.
local STORES = { "ReplicatedStorage", "ServerStorage", "ReplicatedFirst", "Lighting", "StarterGui", "StarterPack", "StarterPlayer" }
local COPIED = { StarterPlayerScripts = true, StarterCharacterScripts = true }
for _, name in STORES do
	COPIED[name] = true
end
-- With more names than this next to each other, nothing similar is looked for.
local MOST_NEAR = 2000

local function valueOf(object: any, name: string): any
	return object[name]
end

-- Follows a way. Returns where it ends and the name that isn't there, or nothing if it leads somewhere, or to
-- something that only the running game knows.
function Ways.follow(way: Way, from: Instance): (Instance?, string?)
	local at: Instance = if way.from == "game" then game else from
	for index, name in way.names do
		if index == 1 and way.from == "game" then
			local ok, service = pcall(game.GetService, game, name)
			if not ok then
				return nil
			end
			at = service
			continue
		end
		if name == "Parent" then
			local parent = at.Parent
			-- A copy of this script can be somewhere else.
			if not parent or parent == game or COPIED[parent.Name] then
				return nil
			end
			at = parent
			continue
		end
		local child = at:FindFirstChild(name)
		if child then
			at = child
		elseif string.sub(way.kinds, index, index) == "." and pcall(valueOf, at, name) then
			return nil -- A property, a function or an event. What it holds can change.
		elseif index <= way.before then
			return nil -- The other line says it.
		else
			return at, name
		end
	end
	return nil
end

-- How many letters differ.
local function difference(a: string, b: string): number
	local row = {}
	for index = 0, #b do
		row[index] = index
	end
	for i = 1, #a do
		local corner = row[0]
		row[0] = i
		for j = 1, #b do
			local cost = if string.lower(string.sub(a, i, i)) == string.lower(string.sub(b, j, j)) then 0 else 1
			local best = math.min(row[j] + 1, row[j - 1] + 1, corner + cost)
			corner = row[j]
			row[j] = best
		end
	end
	return row[#b]
end

-- The name next to it that was probably meant.
local function near(at: Instance, name: string): string?
	local children = at:GetChildren()
	if #children > MOST_NEAR then
		return nil
	end
	local best, least = nil :: string?, math.min(2, #name // 3) + 1
	for _, child in children do
		local other = child.Name
		if math.abs(#other - #name) < least then
			local letters = difference(name, other)
			if letters < least then
				best, least = other, letters
			end
		end
	end
	return best
end

-- Whether something with this name waits somewhere to be copied.
local function isStored(name: string): boolean
	for _, store in STORES do
		local ok, service = pcall(game.GetService, game, store)
		if ok and service:FindFirstChild(name, true) then
			return true
		end
	end
	return false
end

-- The items for the checker program: every name that isn't there, once for each script. `targetOf` gives the script
-- with a number, and `lineOf` the text of a line in it.
function Ways.look(ways: { Way }, targetOf: (number) -> Instance?, lineOf: (number, number) -> string, step: () -> ()): { any }
	local items = {}
	local said: { [string]: boolean } = {}
	-- What is found out about a name once. In a large game each of these goes through everything.
	local stored: { [string]: boolean } = {}
	local elsewhere: { [string]: string } = {}
	for _, way in ways do
		step()
		local target = targetOf(way.script)
		if not target then
			continue
		end
		local at, name = Ways.follow(way, target)
		if not at or not name then
			continue
		end
		local place = Paths.of(at)
		local key = `{way.script} {place}.{name}`
		if said[key] then
			continue
		end
		said[key] = true
		local meant = near(at, name)
		if not meant then
			if stored[name] == nil then
				stored[name] = isStored(name)
			end
			if stored[name] then
				continue
			end
		end
		local note = `{place} has no "{Paths.clean(name)}".`
		if meant then
			note ..= ` Did you mean "{Paths.clean(meant)}"?`
		else
			if not elsewhere[name] then
				local other = workspace:FindFirstChild(name, true)
				elsewhere[name] = if other then ` There is one in {Paths.of(other.Parent or workspace)}.` else ""
			end
			note ..= elsewhere[name]
		end
		table.insert(items, { rule = "missing-thing", where = way.where, script = way.script, text = way.text, line = way.line, code = lineOf(way.script, way.line), note = note })
	end
	return items
end

-- Whether two looks found the same.
function Ways.isSame(a: { any }, b: { any }): boolean
	if #a ~= #b then
		return false
	end
	for index, item in a do
		local other = b[index]
		if item.script ~= other.script or item.text ~= other.text or item.line ~= other.line or item.note ~= other.note or item.where ~= other.where then
			return false
		end
	end
	return true
end

return Ways
