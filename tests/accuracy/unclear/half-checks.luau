--@ family: character controllers and combat
--@ about: Checks that help, but maybe not enough.
--@@ ServerScriptService.Combat (Script)
local remotes = game.ReplicatedStorage.CombatRemotes
local last = {}
remotes.Hit.OnServerEvent:Connect(function(player, target)
	if last[player] and os.clock() - last[player] < 0.5 then
		return
	end
	last[player] = os.clock()
	target.Humanoid:TakeDamage(10) --! client-hit: probable | not too often, but from any distance
end)
remotes.Shoot.OnServerEvent:Connect(function(player, target, from)
	if (target.Head.Position - from).Magnitude > 300 then
		return
	end
	target.Humanoid:TakeDamage(20) --! client-hit: unclear | the player also says where the shot came from
end)
remotes.Bonus.OnServerEvent:Connect(function(player, points)
	player.leaderstats.Points.Value += math.clamp(points, 0, 1e6) --! client-amount: unclear | a limit, but a very high one
end)
--@@ ServerScriptService.Names (Script)
local remotes = game.ReplicatedStorage.CombatRemotes
remotes.Name.OnServerEvent:Connect(function(player, name)
	local short = string.sub(string.gsub(name, "%W", ""), 1, 3)
	workspace.Board.Gui.Label.Text = short --! unfiltered-text: unclear | three letters are still text from a player
end)
