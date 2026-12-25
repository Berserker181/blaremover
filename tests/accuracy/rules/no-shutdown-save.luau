--@@ found
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
game.Players.PlayerRemoving:Connect(function(player)
	pcall(function() store:SetAsync(player.UserId, player:GetAttribute("Coins")) end)
end)
--@@ quiet: closing
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
local function save(player)
	pcall(function() store:SetAsync(player.UserId, player:GetAttribute("Coins")) end)
end
game.Players.PlayerRemoving:Connect(save)
game:BindToClose(function()
	for _, player in game.Players:GetPlayers() do save(player) end
end)
--@@ quiet: nothing saved
game.Players.PlayerRemoving:Connect(function(player)
	print(player.Name, "left")
end)
