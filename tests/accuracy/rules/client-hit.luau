--@@ found
game.ReplicatedStorage.Hit.OnServerEvent:Connect(function(player, target)
	target.Humanoid:TakeDamage(10)
end)
--@@ quiet: distance
game.ReplicatedStorage.Hit.OnServerEvent:Connect(function(player, target)
	if (target:GetPivot().Position - player.Character:GetPivot().Position).Magnitude > 10 then return end
	target.Humanoid:TakeDamage(10)
end)
--@@ still: existence
game.ReplicatedStorage.Hit.OnServerEvent:Connect(function(player, target)
	if not target then return end
	target.Humanoid:TakeDamage(10)
end)
