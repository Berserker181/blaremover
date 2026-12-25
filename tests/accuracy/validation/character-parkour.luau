--@ family: character controller
--@ about: Wall running, double jump, ragdoll and a grappling gun with server checks.
--@@ StarterPlayer.StarterCharacterScripts.DoubleJump (LocalScript)
local UserInputService = game:GetService("UserInputService")
local character = script.Parent
local humanoid = character:WaitForChild("Humanoid")
local jumps = 0
humanoid.StateChanged:Connect(function(_, new)
	if new == Enum.HumanoidStateType.Landed then
		jumps = 0
	end
end)
UserInputService.JumpRequest:Connect(function()
	if jumps < 1 and humanoid:GetState() == Enum.HumanoidStateType.Freefall then
		jumps += 1
		humanoid:ChangeState(Enum.HumanoidStateType.Jumping)
	end
end)
--@@ StarterPlayer.StarterPlayerScripts.Camera (LocalScript)
local RunService = game:GetService("RunService")
local player = game.Players.LocalPlayer
local connection
local function follow(character)
	if connection then
		connection:Disconnect()
	end
	local root = character:WaitForChild("HumanoidRootPart")
	connection = RunService.RenderStepped:Connect(function() --! stacking-loop: fine | the old one is disconnected
		workspace.CurrentCamera.FieldOfView = 70 + math.min(root.AssemblyLinearVelocity.Magnitude / 4, 20)
	end)
end
player.CharacterAdded:Connect(follow)
if player.Character then
	follow(player.Character)
end
--@@ ServerScriptService.Trail (Script)
game.Players.PlayerAdded:Connect(function(player)
	player.CharacterAdded:Connect(function(character)
		while true do --! stacking-loop: confirmed
			task.wait(0.1)
			local dot = Instance.new("Part")
			dot.Position = character:GetPivot().Position
			dot.Parent = workspace.Trails
			game:GetService("Debris"):AddItem(dot, 2)
		end
	end)
end)
--@@ ServerScriptService.Grapple (Script)
local remotes = game.ReplicatedStorage.GrappleRemotes
local function inReach(player, target)
	local root = player.Character and player.Character:FindFirstChild("HumanoidRootPart")
	return root and target and (root.Position - target.Position).Magnitude <= 60
end
remotes.Pull.OnServerEvent:Connect(function(player, target)
	local victim = target and target.Parent:FindFirstChildOfClass("Humanoid")
	if victim and inReach(player, target) then
		victim:TakeDamage(10) --! client-hit: unclear | distance is checked, speed isn't
	end
end)
remotes.Shoot.OnServerEvent:Connect(function(player, victim, damage)
	victim.Humanoid.Health = victim.Humanoid.Health - damage --! client-hit #shoot: confirmed; client-amount #shoot: confirmed
end)
remotes.Speed.OnServerEvent:Connect(function(player, speed)
	player.Character.Humanoid.WalkSpeed = speed --! uncovered: the player chooses their own speed; client-amount: unclear
end)
--@@ ServerScriptService.Ragdoll (Script)
local function ragdoll(character)
	for _, joint in character:GetDescendants() do
		if joint.ClassName == "Motor6D" then --! feb-2027 #rag: confirmed
			local socket = Instance.new("BallSocketConstraint")
			socket.Attachment0 = Instance.new("Attachment", joint.Part0)
			socket.Attachment1 = Instance.new("Attachment", joint.Part1)
			socket.Parent = joint.Parent
			joint.Enabled = false
		end
	end
end
game.Players.PlayerAdded:Connect(function(player)
	player.CharacterAdded:Connect(function(character)
		character.Humanoid.Died:Connect(function()
			ragdoll(character) --! feb-2027 #rag: confirmed
		end)
	end)
end)
--@@ StarterGui.Grapple.Client (LocalScript)
local remotes = game.ReplicatedStorage.GrappleRemotes
local mouse = game.Players.LocalPlayer:GetMouse()
mouse.Button1Down:Connect(function()
	remotes.Pull:FireServer(mouse.Target)
	remotes.Shoot:FireServer(mouse.Target.Parent, 10)
end)
remotes.Speed:FireServer(50)
script.Parent.Stage.Text = mouse:GetStage() --! uncovered: Mouse has no GetStage
