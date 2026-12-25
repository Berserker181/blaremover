--@ family: beginner
--@ about: Loops that look endless and are not, next to ones that really never stop.
--@@ ServerScriptService.Rounds (Script)
local running = true
local steps = 0
while running do --! freezing-loop: fine | something below changes running
	steps += 1
	if steps > 100 then
		running = false
	end
end
--@@ ServerScriptService.Stuck (Script)
local always = true
while always do --! freezing-loop: confirmed | nothing changes always, and nothing waits
	workspace.Fan.Size *= 1.001
end
--@@ ServerScriptService.Same (Script)
while 1 == 1 do --! freezing-loop: confirmed
	workspace.Fan.Size *= 1.001
end
--@@ ServerScriptService.NotFalse (Script)
while not false do --! freezing-loop: confirmed
	workspace.Fan.Size *= 1.001
end
--@@ ServerScriptService.Asks (Script)
local open = true
local function shut(open)
	while open do --! freezing-loop: fine | this one is the value that the caller gives
		open = workspace.Gate:GetAttribute("Open")
	end
end
shut(open)
--@@ ServerScriptService.Glow (Script)
game.Players.PlayerAdded:Connect(function(player)
	player.CharacterAdded:Connect(function(character)
		game:GetService("RunService").Heartbeat:Connect(function() --! stacking-loop: confirmed
			character.Head.Size *= 1
		end)
	end)
	local glow = game:GetService("RunService").Heartbeat:Connect(function() --! stacking-loop: fine | it is stopped below
		player:SetAttribute("Glow", os.clock())
	end)
	player.Destroying:Once(function()
		glow:Disconnect()
	end)
end)
