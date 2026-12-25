--@@ found
game.ReplicatedStorage.Tip.OnServerEvent:Connect(function(player, amount)
	player.leaderstats.Coins.Value += amount
end)
--@@ quiet: limit
game.ReplicatedStorage.Tip.OnServerEvent:Connect(function(player, amount)
	if type(amount) ~= "number" or amount ~= amount or amount < 0 or amount > 10 then return end
	player.leaderstats.Coins.Value += amount
end)
--@@ quiet: check in a function
local function isTip(value)
	return type(value) == "number" and value == value and value >= 0 and value <= 10
end
game.ReplicatedStorage.Tip.OnServerEvent:Connect(function(player, amount)
	if not isTip(amount) then return end
	player.leaderstats.Coins.Value += amount
end)
--@@ still: type
game.ReplicatedStorage.Tip.OnServerEvent:Connect(function(player, amount)
	if type(amount) ~= "number" then return end
	player.leaderstats.Coins.Value += amount
end)
--@@ still: lowest number only
game.ReplicatedStorage.Tip.OnServerEvent:Connect(function(player, amount)
	if type(amount) ~= "number" or amount < 0 then return end
	player.leaderstats.Coins.Value += amount
end)
