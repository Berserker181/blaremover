--@@ found
game.ReplicatedStorage.Trash.OnServerEvent:Connect(function(player, item)
	item:Destroy()
end)
--@@ quiet: owner
game.ReplicatedStorage.Trash.OnServerEvent:Connect(function(player, item)
	if item.Parent ~= player.Backpack then return end
	item:Destroy()
end)
--@@ quiet: own list
local packs = {}
game.Players.PlayerAdded:Connect(function(player) packs[player] = require(script.Pack).new() end)
game.ReplicatedStorage.Trash.OnServerEvent:Connect(function(player, item)
	if not packs[player]:has(item) then return end
	item:Destroy()
end)
--@@ still: type
game.ReplicatedStorage.Trash.OnServerEvent:Connect(function(player, item)
	if typeof(item) ~= "Instance" then return end
	item:Destroy()
end)
