--@ family: beginner
--@ about: Old spellings of Roblox's own names still work, though the reference doesn't list them. Found in Super Nostalgia Zone and Maze World.
--@@ ServerScriptService.Old (Script)
Spawn(function() --! failing-line: fine | the same as spawn
	while Wait(1) do --! failing-line: fine | the same as wait
		print(ElapsedTime(), Version(), Stats().Name) --! failing-line: fine
	end
end)
Delay(5, function() --! failing-line: fine | the same as delay
	print(Workspace.Name) --! failing-line: fine | the same as workspace
end)
for _, player in pairs(Game.Players:GetChildren()) do --! failing-line: fine | the same as game
	print(player)
end
Game:GetChildern() --! failing-line: confirmed | a misspelled method
Gane.Players:GetPlayers() --! failing-line: confirmed | a misspelled name
