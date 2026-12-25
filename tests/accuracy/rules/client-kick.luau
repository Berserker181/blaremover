--@@ found
game.ReplicatedStorage.Kick.OnServerEvent:Connect(function(player, target)
	target:Kick("bye")
end)
--@@ quiet: rank
game.ReplicatedStorage.Kick.OnServerEvent:Connect(function(player, target)
	if player:GetRankInGroup(1234) < 200 then return end
	target:Kick("bye")
end)
--@@ still: existence
game.ReplicatedStorage.Kick.OnServerEvent:Connect(function(player, target)
	if not target then return end
	target:Kick("bye")
end)
