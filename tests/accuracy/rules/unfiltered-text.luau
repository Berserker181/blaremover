--@@ found
game.ReplicatedStorage.Rename.OnServerEvent:Connect(function(player, name)
	workspace.Sign.Gui.Label.Text = name
end)
--@@ quiet: filter
local lastTime = {}
game.ReplicatedStorage.Rename.OnServerEvent:Connect(function(player, name)
	if lastTime[player] and os.clock() - lastTime[player] < 60 then return end
	lastTime[player] = os.clock()
	local filtered = game:GetService("TextService"):FilterStringAsync(name, player.UserId)
	workspace.Sign.Gui.Label.Text = filtered:GetNonChatStringForBroadcastAsync()
end)
--@@ quiet: list of allowed names
local NAMES = { Lions = "Lions", Bears = "Bears" }
game.ReplicatedStorage.Rename.OnServerEvent:Connect(function(player, name)
	local known = NAMES[name]
	if known then
		workspace.Sign.Gui.Label.Text = known
	end
end)
--@@ still: length
game.ReplicatedStorage.Rename.OnServerEvent:Connect(function(player, name)
	if #name > 20 then return end
	workspace.Sign.Gui.Label.Text = name
end)
