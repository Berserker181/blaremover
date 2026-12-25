--@@ found
local answer = game.ReplicatedStorage.Ask:InvokeClient(game.Players:GetPlayers()[1])
print(answer)
--@@ quiet: event
game.ReplicatedStorage.Ask:FireClient(game.Players:GetPlayers()[1])
