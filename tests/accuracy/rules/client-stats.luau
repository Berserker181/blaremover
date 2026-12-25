--@@ found
local player = game.Players.LocalPlayer
player.leaderstats.Coins.Value += 10
--@@ quiet: only read
local player = game.Players.LocalPlayer
print(player.leaderstats.Coins.Value + 10)
