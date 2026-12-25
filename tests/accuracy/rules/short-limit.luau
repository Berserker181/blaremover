--@@ found
local COOLDOWN = 10
local lastTime = {}
game.ReplicatedStorage.Rename.OnServerEvent:Connect(function(player, name)
	if lastTime[player] and os.clock() - lastTime[player] < COOLDOWN then return end
	lastTime[player] = os.clock()
	local filtered = game:GetService("TextService"):FilterStringAsync(name, player.UserId)
	workspace.Sign.Gui.Label.Text = filtered:GetNonChatStringForBroadcastAsync()
end)
--@@ quiet: time
local COOLDOWN = 60
local lastTime = {}
game.ReplicatedStorage.Rename.OnServerEvent:Connect(function(player, name)
	if lastTime[player] and os.clock() - lastTime[player] < COOLDOWN then return end
	lastTime[player] = os.clock()
	local filtered = game:GetService("TextService"):FilterStringAsync(name, player.UserId)
	workspace.Sign.Gui.Label.Text = filtered:GetNonChatStringForBroadcastAsync()
end)
