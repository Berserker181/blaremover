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
