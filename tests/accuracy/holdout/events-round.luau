--@ family: event-driven
--@ about: A round game where everything talks through a home-made signal and an event bus.
--@@ ReplicatedStorage.Signal (ModuleScript)
local Signal = {}
Signal.__index = Signal
function Signal.new()
	return setmetatable({ handlers = {} }, Signal)
end
function Signal:Connect(fn)
	self.handlers[fn] = true
	return {
		Disconnect = function()
			self.handlers[fn] = nil
		end,
	}
end
function Signal:Fire(...)
	for fn in self.handlers do
		task.spawn(fn, ...)
	end
end
return Signal
--@@ ServerScriptService.Bus (ModuleScript)
local Signal = require(game.ReplicatedStorage.Signal)
return {
	RoundStarted = Signal.new(),
	RoundEnded = Signal.new(),
	Announce = Signal.new(),
	Reward = Signal.new(),
}
--@@ ServerScriptService.Round (Script)
local Players = game:GetService("Players")
local Bus = require(script.Parent.Bus)
while true do
	repeat
		task.wait(1)
	until #Players:GetPlayers() >= 2
	Bus.RoundStarted:Fire()
	for left = 90, 1, -1 do
		workspace:SetAttribute("TimeLeft", left)
		task.wait(1)
	end
	Bus.RoundEnded:Fire()
end
--@@ ServerScriptService.Announcer (Script)
local Bus = require(script.Parent.Bus)
local label = workspace.Arena.Board.SurfaceGui.Message
Bus.Announce:Connect(function(message)
	label.Text = message --! unfiltered-text #say: confirmed
end)
Bus.RoundStarted:Connect(function()
	Bus.Announce:Fire("The round begins!")
end)
--@@ ServerScriptService.Requests (Script)
local Bus = require(script.Parent.Bus)
local events = game.ReplicatedStorage.Events
events.Shout.OnServerEvent:Connect(function(player, message)
	Bus.Announce:Fire(player.Name .. ": " .. tostring(message)) --! unfiltered-text #say: confirmed
end)
events.Claim.OnServerEvent:Connect(function(player, points)
	Bus.Reward:Fire(player, points) --! client-amount #points: confirmed
end)
events.Vote.OnServerEvent:Connect(function(player, choice)
	if choice == 1 or choice == 2 then
		workspace.Votes:SetAttribute(player.Name, choice) --! client-amount: fine | one of two known values, no money
	end
end)
--@@ ServerScriptService.Points (Script)
local Bus = require(script.Parent.Bus)
Bus.Reward:Connect(function(player, points)
	player.leaderstats.Points.Value += points --! client-amount #points: confirmed
end)
--@@ StarterGui.Hud.Controller (LocalScript)
local events = game.ReplicatedStorage.Events
local gui = script.Parent
workspace:GetAttributeChangedSignal("TimeLeft"):Connect(function()
	gui.Timer.Text = workspace:GetAttribute("TimeLeft")
end)
gui.VoteA.Activated:Connect(function()
	events.Vote:FireServer(1)
end)
gui.Shout.FocusLost:Connect(function(enter)
	if enter then
		events.Shout:FireServer(gui.Shout.Text)
	end
end)
events.RoundWon.OnClientEvent:Connect(function(points)
	events.Claim:FireServer(points)
end)
events.Leave:FireServer() --! unheard-remote: confirmed
