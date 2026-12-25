--@ family: event-driven
--@ about: A line fails for certain only if every path to it leaves the variable without a value.
--@@ ServerScriptService.WrongWay (Script)
game.Players.PlayerAdded:Connect(function(player)
	local stats = player:FindFirstChild("leaderstats")
	if stats == nil then
		stats.Name = "leaderstats" --! failing-line: confirmed | the question is the wrong way round
	end
end)
--@@ ServerScriptService.RightWay (Script)
game.Players.PlayerAdded:Connect(function(player)
	local stats = player:FindFirstChild("leaderstats")
	if stats == nil then
		stats = Instance.new("Folder")
		stats.Name = "leaderstats" --! failing-line: fine | it was made one line above
		stats.Parent = player
	end
end)
--@@ ServerScriptService.OrInstead (Script)
game.ReplicatedStorage.Leave.OnServerEvent:Connect(function(player)
	local character = player.Character
	if character ~= nil or character.Parent ~= workspace then --! failing-line: confirmed | "or" where "and" was meant
		print(player.Name)
	end
end)
--@@ ServerScriptService.AndInstead (Script)
game.ReplicatedStorage.Leave.OnServerEvent:Connect(function(player)
	local character = player.Character
	if character ~= nil and character.Parent ~= workspace then --! failing-line: fine
		print(player.Name)
	end
end)
--@@ ServerScriptService.TooEarly (Script)
local round
print(round.Name) --! failing-line: confirmed | it gets its value one line below
round = workspace.Round
print(round.Name) --! failing-line: fine
--@@ ServerScriptService.SetElsewhere (Script)
local round
workspace.ChildAdded:Connect(function(child)
	round = child
end)
workspace.ChildAdded:Wait()
print(round.Name) --! failing-line: fine | the function above can have set it
--@@ ServerScriptService.FirstRound (Script)
local before
for _, part in workspace.Path:GetChildren() do
	if before then
		part.CFrame = before.CFrame --! failing-line: fine | in the second round there is one
	end
	before = part
end
print(before.Name) --! failing-line: fine | nobody knows whether the folder is empty
--@@ ServerScriptService.OneBranch (Script)
local door
if workspace:GetAttribute("Open") then
	door = workspace.Door
end
door.Transparency = 1 --! failing-line: fine | it only fails if the attribute is off, so it isn't certain
--@@ ServerScriptService.EveryBranch (Script)
local door = workspace.Door
if workspace:GetAttribute("Open") then
	door:Destroy()
	door = nil
else
	door = nil
end
door.Transparency = 1 --! failing-line: confirmed | both branches take it away
--@@ ServerScriptService.Asserted (Script)
local door
if workspace:GetAttribute("Open") then
	door = workspace.Door
end
assert(door, "no door")
door.Transparency = 1 --! failing-line: fine
--@@ ServerScriptService.SwitchedOff (Script)
local pet = nil
if pet then
	pet.Name = "Dog" --! failing-line: fine | it never runs
end
--@@ ServerScriptService.Forward (Script)
local start
local function restart()
	start() --! failing-line: fine | by the time somebody calls this, it is there
end
function start()
	task.delay(60, restart)
end
start()
