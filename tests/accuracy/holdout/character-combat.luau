--@ family: character controller
--@ about: Sprinting, a sword, dashing and body tilting.
--@@ ServerScriptService.Combat (Script)
local remotes = game.ReplicatedStorage.CombatRemotes
local RANGE = 12
local lastSwing = {}
remotes.Swing.OnServerEvent:Connect(function(player, target)
	if typeof(target) ~= "Instance" then
		return
	end
	local humanoid = target:FindFirstChildOfClass("Humanoid")
	if humanoid then
		humanoid:TakeDamage(20) --! client-hit: confirmed
	end
end)
remotes.HeavySwing.OnServerEvent:Connect(function(player, target)
	local now = os.clock()
	if now - (lastSwing[player] or 0) < 1 then
		return
	end
	lastSwing[player] = now
	local mine, theirs = player.Character, target
	if not mine or typeof(theirs) ~= "Instance" or not theirs:IsA("Model") then
		return
	end
	if (mine:GetPivot().Position - theirs:GetPivot().Position).Magnitude > RANGE then
		return
	end
	theirs.Humanoid.Health -= 45 --! client-hit: fine | distance and speed are checked
end)
remotes.Slam.OnServerEvent:Connect(function(player)
	local character = player.Character
	for _, part in workspace:GetPartBoundsInRadius(character:GetPivot().Position, RANGE) do
		local humanoid = part.Parent:FindFirstChildOfClass("Humanoid")
		if humanoid and part.Name == "Head" and part.Parent ~= character then
			humanoid:TakeDamage(15) --! client-hit: fine | the server finds the targets
		end
	end
end)
remotes.VoteKick.OnServerEvent:Connect(function(player, target)
	target:Kick("Voted out by " .. player.Name) --! client-kick: confirmed
end)
--@@ ServerScriptService.Tilt (Script)
local Players = game:GetService("Players")
local RunService = game:GetService("RunService")
Players.PlayerAdded:Connect(function(player)
	player.CharacterAdded:Connect(function(character)
		local waist = character:WaitForChild("UpperTorso"):WaitForChild("Waist") :: Motor6D --! feb-2027 #waist: confirmed
		local rest = waist.C0
		RunService.Heartbeat:Connect(function() --! stacking-loop: confirmed
			waist.C0 = rest * CFrame.Angles(0, math.sin(os.clock()), 0) --! feb-2027 #waist: confirmed
		end)
	end)
end)
--@@ ServerScriptService.Regen (Script)
game.Players.PlayerAdded:Connect(function(player)
	player.CharacterAdded:Connect(function(character)
		local humanoid = character:WaitForChild("Humanoid")
		while humanoid.Parent and humanoid.Health > 0 do --! stacking-loop: fine | ends with the character; freezing-loop: fine
			humanoid.Health += 1
			task.wait(1)
		end
	end)
end)
--@@ StarterPlayer.StarterCharacterScripts.Sprint (LocalScript)
local UserInputService = game:GetService("UserInputService")
local humanoid = script.Parent:WaitForChild("Humanoid")
local remotes = game.ReplicatedStorage.CombatRemotes
UserInputService.InputBegan:Connect(function(input, busy)
	if busy then
		return
	end
	if input.KeyCode == Enum.KeyCode.LeftShift then
		humanoid.WalkSpeed = 24 --! client-stats: fine | the way every sprint works
	elseif input.KeyCode == Enum.KeyCode.F then
		remotes.HeavySwing:FireServer(workspace.Dummy)
	elseif input.KeyCode == Enum.KeyCode.G then
		remotes.Slam:FireServer()
	elseif input.UserInputType == Enum.UserInputType.MouseButton1 then
		remotes.Swing:FireServer(workspace.Dummy)
	end
end)
UserInputService.InputEnded:Connect(function(input)
	if input.KeyCode == Enum.KeyCode.LeftShift then
		humanoid.WalkSpeed = 16 --! client-stats: fine
	end
end)
remotes.VoteKick:FireServer(game.Players:GetPlayers()[2])
