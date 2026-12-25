--@@ found
game.ReplicatedStorage.Rename.OnServerEvent:Connect(function(player, name)
	local filtered = game:GetService("TextService"):FilterStringAsync(name, player.UserId)
	workspace.Sign.Gui.Label.Text = filtered:GetNonChatStringForBroadcastAsync()
end)
--@@ quiet: time
local lastTime = {}
game.ReplicatedStorage.Rename.OnServerEvent:Connect(function(player, name)
	if lastTime[player] and os.clock() - lastTime[player] < 60 then return end
	lastTime[player] = os.clock()
	local filtered = game:GetService("TextService"):FilterStringAsync(name, player.UserId)
	workspace.Sign.Gui.Label.Text = filtered:GetNonChatStringForBroadcastAsync()
end)
