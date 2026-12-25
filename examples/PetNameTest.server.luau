-- Paste this into a Script in ServerScriptService to try the plugin.
-- It should give one "Fix this" (line 8), one "Hackable" (line 14) and one "May 2027" (line 11).
local Players = game:GetService("Players")
local remote = Instance.new("RemoteEvent")
remote.Parent = game:GetService("ReplicatedStorage")

remote.OnServerEvent:Connect(function(player, petName)
	workspace.PetSign.SurfaceGui.TextLabel.Text = petName
end)
Players.PlayerAdded:Connect(function(player)
	player.Chatted:Connect(print)
end)
remote.OnServerEvent:Connect(function(player, reward)
	player.leaderstats.Coins.Value += reward
end)
