--@@ found
game.ReplicatedStorage.Take.OnServerEvent:Connect(function(player, name)
	game.ServerStorage.Items[name]:Clone().Parent = player.Backpack
end)
--@@ quiet: price
game.ReplicatedStorage.Take.OnServerEvent:Connect(function(player, name)
	local item = game.ServerStorage.Items[name]
	local price = item:GetAttribute("Price")
	if player.leaderstats.Coins.Value < price then return end
	player.leaderstats.Coins.Value -= price
	item:Clone().Parent = player.Backpack
end)
--@@ still: existence
game.ReplicatedStorage.Take.OnServerEvent:Connect(function(player, name)
	local item = game.ServerStorage.Items:FindFirstChild(name)
	if not item then return end
	item:Clone().Parent = player.Backpack
end)
