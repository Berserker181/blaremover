--@@ found
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
game.Players.PlayerAdded:Connect(function(player)
	store:SetAsync(player.UserId, 5)
end)
--@@ quiet: pcall
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
game.Players.PlayerAdded:Connect(function(player)
	pcall(function()
		store:SetAsync(player.UserId, 5)
	end)
end)
