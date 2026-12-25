--@ family: event-driven
--@ about: A round system with lights and a timer. Nothing here is a problem.
--@@ ReplicatedStorage.Signal (ModuleScript)
local Signal = {}
Signal.__index = Signal
function Signal.new()
	return setmetatable({ callbacks = {} }, Signal)
end
function Signal:Connect(callback)
	self.callbacks[callback] = true
	return {
		Disconnect = function()
			self.callbacks[callback] = nil
		end,
	}
end
function Signal:Fire(...)
	for callback in self.callbacks do
		task.spawn(callback, ...)
	end
end
return Signal
--@@ ServerScriptService.Rounds (Script)
local Players = game:GetService("Players")
local Signal = require(game:GetService("ReplicatedStorage").Signal)
local started = Signal.new()
local LENGTH = 90
started:Connect(function(number)
	workspace.Board.Gui.Label.Text = "Round " .. number
end)
local round = 0
while true do
	repeat
		task.wait(1)
	until #Players:GetPlayers() >= 2
	round += 1
	started:Fire(round)
	for left = LENGTH, 0, -1 do
		workspace:SetAttribute("TimeLeft", left)
		task.wait(1)
	end
	for _, player in Players:GetPlayers() do
		player:LoadCharacterAsync()
	end
end
--@@ StarterPlayer.StarterPlayerScripts.Lights (LocalScript)
local RunService = game:GetService("RunService")
local player = game:GetService("Players").LocalPlayer
local glow = nil
local function follow(character)
	if glow then
		glow:Disconnect()
	end
	local root = character:WaitForChild("HumanoidRootPart")
	glow = RunService.RenderStepped:Connect(function(step)
		workspace.Lamp.Position = workspace.Lamp.Position:Lerp(root.Position, math.min(1, step * 4))
	end)
end
player.CharacterAdded:Connect(follow)
if player.Character then
	follow(player.Character)
end
