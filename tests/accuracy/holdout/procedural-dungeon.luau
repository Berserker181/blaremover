--@ family: procedural generation
--@ about: A dungeon and terrain generator with noise, seeds and long number tables.
--@@ ServerScriptService.Generator.Noise (ModuleScript)
local permutation = { 151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69, 142, 8, 99, 37, 240, 21, 10, 23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219, 203, 117, 35, 11, 32, 57, 177, 33, 88, 237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175, 74, 165, 71, 134, 139, 48, 27, 166 } --! scrambled-code: fine | the usual table for noise
local Noise = {}
function Noise.at(x, y, seed)
	local a = permutation[(math.floor(x) + seed) % #permutation + 1]
	local b = permutation[(a + math.floor(y)) % #permutation + 1]
	return b / 255
end
return Noise
--@@ ServerScriptService.Generator.Rooms (ModuleScript)
local Rooms = {}
local function overlaps(a, b)
	return a.x < b.x + b.w and b.x < a.x + a.w and a.z < b.z + b.h and b.z < a.z + a.h
end
function Rooms.place(rng, count)
	local rooms = {}
	while #rooms < count do --! freezing-loop: probable | with little space no room fits any more, and then it never ends
		local room = { x = rng:NextInteger(0, 60), z = rng:NextInteger(0, 60), w = rng:NextInteger(4, 10), h = rng:NextInteger(4, 10) }
		local free = true
		for _, other in rooms do
			if overlaps(room, other) then
				free = false
				break
			end
		end
		if free then
			table.insert(rooms, room)
		end
	end
	return rooms
end
function Rooms.carve(grid, room)
	for x = room.x, room.x + room.w do
		for z = room.z, room.z + room.h do
			grid[x][z] = "floor"
		end
	end
end
return Rooms
--@@ ServerScriptService.Generator.Main (Script)
local Noise = require(script.Parent.Noise)
local Rooms = require(script.Parent.Rooms)
local seed = os.time()
local rng = Random.new(seed)
local grid = table.create(80)
for x = 0, 80 do
	grid[x] = {}
end
for _, room in Rooms.place(rng, 12) do
	Rooms.carve(grid, room)
end
Rooms.connect(grid) --! missing-function: confirmed
local built = 0
for x = 0, 80 do
	for z = 0, 80 do
		if grid[x][z] == "floor" then
			local part = Instance.new("Part")
			part.Anchored = true
			part.Size = Vector3.new(4, 1, 4)
			part.Position = Vector3.new(x * 4, Noise.at(x, z, seed) * 2, z * 4)
			part.Parent = workspace.Dungeon
			built += 1
			if built % 200 == 0 then
				task.wait()
			end
		end
	end
end
--@@ ServerScriptService.Generator.Reset (Script)
local remote = game.ReplicatedStorage.ResetDungeon
local last = 0
remote.OnServerEvent:Connect(function(player)
	if os.clock() - last < 30 then
		return
	end
	last = os.clock()
	workspace.Dungeon:ClearAllChildren() --! client-delete: fine | always the same folder, not the player's choice
end)
--@@ ServerScriptService.Generator.Seeds (Script)
local word = nil
print("seed word", word.length) --! failing-line: confirmed
--@@ StarterGui.Reset.Click (LocalScript)
script.Parent.Activated:Connect(function()
	game.ReplicatedStorage.ResetDungeon:FireServer()
end)
