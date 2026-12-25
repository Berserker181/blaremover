--@@ found
game.ReplicatedStorage.Buy:FireServer(game.Players.LocalPlayer, "Sword")
--@@@ ServerScriptService.Buy
game.ReplicatedStorage.Buy.OnServerEvent:Connect(function(player, name) print(player, name) end)
--@@ quiet: left out
game.ReplicatedStorage.Buy:FireServer("Sword")
--@@@ ServerScriptService.Buy
game.ReplicatedStorage.Buy.OnServerEvent:Connect(function(player, name) print(player, name) end)
--@@ quiet: another player
game.ReplicatedStorage.Buy:FireServer(game.Players.LocalPlayer, "Sword")
--@@@ ServerScriptService.Buy
game.ReplicatedStorage.Buy.OnServerEvent:Connect(function(player, target) print(player, target) end)
