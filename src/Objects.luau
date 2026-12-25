-- Problems with things that aren't scripts: spawns, tools, and scripts in places where they never run.
-- Only what is almost certainly wrong is reported, because a long list of doubts helps nobody.

local Workspace = game:GetService("Workspace")

local Objects = {}

-- Things that are noticed by their name.
local ADMIN_TOOLS = { "adonis", "kohl's admin", "kohls admin", "hd admin", "hdadmin" }
local VIRUS_NAMES = { "vaccine", "anti-lag", "anti lag", "antilag", "infected", "infection", "virus", "4d being", "spread", "wildfire" }
-- A character is about 5 studs tall and 2 deep. The space starts a little above the spawn.
local ROOM, ROOM_ABOVE = Vector3.new(2, 4.5, 2), 3
-- Bounding boxes of these are their real shape. A mesh or union can be hollow, like a house around a spawn.
local SOLID = { Part = true, WedgePart = true, CornerWedgePart = true, SpawnLocation = true, Seat = true, VehicleSeat = true, TrussPart = true }
local adminNames: { [string]: boolean } = {}

-- What the checks need to know about the rest of the game. Asked once for a whole check.
export type World = { bottom: number, teamColors: { [any]: boolean } }

function Objects.world(): World
	table.clear(adminNames) -- Names that are gone must not stay in memory for ever.
	local teamColors = {}
	for _, team in game:GetService("Teams"):GetChildren() do
		if team:IsA("Team") then
			teamColors[team.TeamColor.Number] = true
		end
	end
	return { bottom = (Workspace :: any).FallenPartsDestroyHeight, teamColors = teamColors }
end

function Objects.isAdminTool(name: string): boolean
	-- Most things in a game share a few names, so each name is only looked at once.
	local known = adminNames[name]
	if known == nil then
		known = false
		local lower = string.lower(name)
		for _, tool in ADMIN_TOOLS do
			known = known or string.find(lower, tool, 1, true) ~= nil
		end
		adminNames[name] = known
	end
	return known
end

function Objects.isSuspiciousName(name: string): boolean
	return not string.find(name, "%S") or table.find(VIRUS_NAMES, string.lower(name)) ~= nil
end

-- Whether players can appear here at all, as far as the spawn itself says.
function Objects.isUsableSpawn(spawn: any, world: World): boolean
	return spawn.Enabled and (spawn.Neutral or world.teamColors[spawn.TeamColor.Number] == true)
end

local function isBlocked(spawn: any): boolean
	local middle = spawn.Position + Vector3.new(0, spawn.Size.Y / 2 + ROOM_ABOVE, 0)
	for _, part in Workspace:GetPartBoundsInBox(CFrame.new(middle), ROOM) do
		if part ~= spawn and part.CanCollide and SOLID[part.ClassName] then
			return true
		end
	end
	return false
end

-- The names of the rules that a spawn breaks.
function Objects.checkSpawn(spawn: any, world: World): { string }
	local rules = {}
	if not spawn.Enabled then
		return rules
	end
	if spawn.Position.Y <= world.bottom then
		table.insert(rules, "spawn-in-void")
	elseif isBlocked(spawn) then
		table.insert(rules, "spawn-blocked")
	end
	if not spawn.Neutral and not world.teamColors[spawn.TeamColor.Number] then
		table.insert(rules, "spawn-without-team")
	end
	-- A part that is attached to nothing is only connected to itself.
	if not spawn.Anchored and #spawn:GetConnectedParts() <= 1 then
		table.insert(rules, "spawn-loose")
	end
	return rules
end

function Objects.isToolWithoutHandle(tool: any): boolean
	return tool.RequiresHandle and tool:FindFirstChild("Handle") == nil
end

-- LocalScripts are often kept in ReplicatedStorage or a model to be copied, so only the one certain place counts.
function Objects.neverRuns(object: any): boolean
	if object.ClassName ~= "LocalScript" or not object.Enabled or object.RunContext ~= Enum.RunContext.Legacy then
		return false
	end
	return object:IsDescendantOf(game:GetService("ServerScriptService"))
end

return Objects
