-- Names for things in the game, as people see them in the Explorer.

local Paths = {}

-- Only valid text can be sent. Old scripts sometimes hold other bytes, mostly in comments.
function Paths.clean(text: string): string
	return if utf8.len(text) then text else (string.gsub(text, "[\128-\255]", "?"))
end

-- The checker program puts these names together in the same way (sharp-luau/src/server/snapshot.rs).
-- A blank name would be invisible on screen, so it is spelled out.
function Paths.of(object: Instance): string
	local names, at = {}, object :: Instance?
	while at and at ~= game do
		table.insert(names, 1, if string.find(at.Name, "%S") then Paths.clean(at.Name) else "(blank name)")
		at = at.Parent
	end
	return table.concat(names, ".")
end

-- The same for many objects at once: what is in one folder shares the name of it. It doesn't see a folder that gets
-- another name or place later on, so make a new one for each look.
function Paths.finder(): (Instance) -> string
	local known: { [Instance]: string } = {}
	local function find(object: Instance): string
		local name = if string.find(object.Name, "%S") then Paths.clean(object.Name) else "(blank name)"
		local parent = object.Parent
		if not parent or parent == game then
			return name
		end
		local path = known[parent]
		if not path then
			path = find(parent)
			known[parent] = path
		end
		return `{path}.{name}`
	end
	return find
end

-- While the game runs, a player has copies of what is in the Starter folders. This gives the original's path.
function Paths.original(path: string): string
	for from, to in {
		["^Players%.[^.]+%.PlayerGui%."] = "StarterGui.",
		["^Players%.[^.]+%.Backpack%."] = "StarterPack.",
		["^Players%.[^.]+%.PlayerScripts%."] = "StarterPlayer.StarterPlayerScripts.",
	} do
		local original, count = string.gsub(path, from, to)
		if count > 0 then
			return original
		end
	end
	return path
end

return Paths
