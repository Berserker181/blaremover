--@@ found
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
game.Players.PlayerAdded:Connect(function(player)
	local ok, coins = pcall(function() return store:GetAsync(player.UserId) end)
	player:SetAttribute("Coins", coins or 0)
end)
--@@ quiet: answer used
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
game.Players.PlayerAdded:Connect(function(player)
	local ok, coins = pcall(function() return store:GetAsync(player.UserId) end)
	if not ok then player:Kick("Try again") return end
	player:SetAttribute("Coins", coins or 0)
end)
