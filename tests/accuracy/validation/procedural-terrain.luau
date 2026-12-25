--@ family: procedural generation
--@ about: Chunks of terrain made by actors, a maze, and a name generator.
--@@ ServerScriptService.Terrain.Chunk (ModuleScript)
local Chunk = {}
local SIZE = 16
function Chunk.build(cx, cz, seed)
	for x = 0, SIZE - 1 do
		for z = 0, SIZE - 1 do
			local height = math.noise((cx * SIZE + x) / 40, (cz * SIZE + z) / 40, seed) * 20
			workspace.Terrain:FillBlock(CFrame.new((cx * SIZE + x) * 4, height, (cz * SIZE + z) * 4), Vector3.new(4, 8, 4), Enum.Material.Grass)
		end
	end
end
return Chunk
--@@ ServerScriptService.Terrain.Maze (ModuleScript)
local Maze = {}
function Maze.make(width, height, rng)
	local seen, stack = {}, { { 1, 1 } }
	local passages = {}
	while #stack > 0 do --! freezing-loop: fine | every cell is visited once
		local x, y = table.unpack(stack[#stack])
		seen[y * width + x] = true
		local ways = {}
		for _, step in { { 1, 0 }, { -1, 0 }, { 0, 1 }, { 0, -1 } } do
			local nx, ny = x + step[1], y + step[2]
			if nx >= 1 and nx <= width and ny >= 1 and ny <= height and not seen[ny * width + nx] then
				table.insert(ways, { nx, ny })
			end
		end
		if #ways == 0 then
			table.remove(stack)
		else
			local way = ways[rng:NextInteger(1, #ways)]
			table.insert(passages, { x, y, way[1], way[2] })
			table.insert(stack, way)
		end
	end
	return passages
end
return Maze
--@@ ServerScriptService.Terrain.Stream (Script)
local Chunk = require(script.Parent.Chunk)
local Maze = require(script.Parent.Maze)
local done = {}
local seed = Random.new():NextInteger(1, 1e6)
Maze.make(20, 20, Random.new(seed))
while true do --! freezing-loop: fine
	for _, player in game.Players:GetPlayers() do
		local root = player.Character and player.Character.PrimaryPart
		if root then
			local cx, cz = root.Position.X // 64, root.Position.Z // 64
			local key = `{cx},{cz}`
			if not done[key] then
				done[key] = true
				Chunk.build(cx, cz, seed)
			end
		end
	end
	task.wait(0.2)
end
--@@ ServerScriptService.Terrain.Smooth (Script)
local step = 0
repeat --! freezing-loop: confirmed | step only gets smaller
	step -= 1
	workspace.Terrain:SetAttribute("Smooth", step)
until step > 10
--@@ ServerScriptService.Terrain.Dig (Script)
local remote = game.ReplicatedStorage.Dig
remote.OnServerEvent:Connect(function(player, position, radius)
	if typeof(position) ~= "Vector3" then
		return
	end
	workspace.Terrain:FillBall(position, radius, Enum.Material.Air) --! uncovered: the player chooses the place and size of a hole, so a hacker can remove all terrain
end)
--@@ ServerScriptService.Terrain.Count (Script)
local parts = workspace.Trees:GetChildren()
print("trees: " .. parts) --! failing-line: probable | a table can't be joined to text
print(("tree"):rep(2) + 1) --! failing-line: confirmed
--@@ StarterPlayer.StarterPlayerScripts.Shovel (LocalScript)
local mouse = game.Players.LocalPlayer:GetMouse()
mouse.Button1Down:Connect(function()
	game.ReplicatedStorage.Dig:FireServer(mouse.Hit.Position, 6)
end)
