--@ family: event-driven
--@ about: A freeze is only reported if every round goes by without waiting, and nothing in the loop can end it.
--@@ ServerScriptService.Spinner (Script)
while true do --! freezing-loop: confirmed
	for _, part in workspace.Coins:GetChildren() do
		if part.Name == "Skip" then
			break
		end
		part.CFrame *= CFrame.Angles(0, 0.1, 0)
	end
end
--@@ ServerScriptService.WaitsElsewhere (Script)
while true do --! freezing-loop: confirmed | only the new thread waits
	task.spawn(function()
		task.wait(1)
		workspace.Lamp.Enabled = false
	end)
end
--@@ ServerScriptService.NeverChanges (Script)
local queue = workspace.Queue:GetChildren()
local first = queue[1]
if first ~= nil then
	repeat --! freezing-loop: confirmed | nothing in the loop changes first
		first.Transparency = 1
	until first == nil
end
--@@ ServerScriptService.Changes (Script)
local queue = workspace.Queue:GetChildren()
local first = queue[1]
if first ~= nil then
	repeat --! freezing-loop: fine | the list gets shorter
		first.Transparency = 1
		table.remove(queue, 1)
		first = queue[1]
	until first == nil
end
--@@ ServerScriptService.BothBranches (Script)
while true do --! freezing-loop: fine | each branch waits
	if workspace:GetAttribute("Night") then
		workspace.Lamp.Enabled = true
		task.wait(1)
	else
		workspace:GetAttributeChangedSignal("Night"):Wait()
	end
end
--@@ ServerScriptService.SomeRounds (Script)
while true do --! freezing-loop: fine | it doesn't freeze as long as there are players, so nobody can say
	for _, player in game.Players:GetPlayers() do
		player:SetAttribute("Seen", os.clock())
		task.wait(1)
	end
end
--@@ ServerScriptService.Leaves (Script)
local function nextFree(taken)
	local number = 0
	while true do --! freezing-loop: fine | it returns as soon as it has one
		number += 1
		if not taken[number] then
			return number
		end
	end
end
print(nextFree({ true, true }))
--@@ ServerScriptService.Asks (Script)
local function run(step)
	while true do --! freezing-loop: fine | whoever calls it decides what step does
		step()
	end
end
run(task.wait)
--@@ ServerScriptService.Stops (Script)
local left = 100
local function take()
	left -= 1
	if left == 0 then
		error("empty")
	end
end
pcall(function()
	while true do --! freezing-loop: fine | the error ends it
		take()
	end
end)
--@@ ServerScriptService.Rests (Script)
local function rest()
	workspace.Clock.Value += 1
	task.wait(1)
end
while true do --! freezing-loop: fine
	rest()
end
--@@ ServerScriptService.SwitchedOff (Script)
do
	return
end
while true do --! freezing-loop: fine | nobody comes here
	workspace.Fan.Size *= 1.001
end
