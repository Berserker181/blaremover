--@ family: event-driven
--@ about: BindableEvents and attributes connect the parts of a capture the flag game.
--@@ ServerScriptService.Teams (Script)
local Teams = game:GetService("Teams")
local captured = game.ServerStorage.FlagCaptured
captured.Event:Connect(function(player, points)
	player.Team:SetAttribute("Score", (player.Team:GetAttribute("Score") or 0) + points) --! client-amount #cap: confirmed
end)
for _, team in Teams:GetTeams() do
	team:GetAttributeChangedSignal("Score"):Connect(function()
		workspace.Score[team.Name].Gui.Label.Text = team:GetAttribute("Score") --! unfiltered-text: fine
	end)
end
--@@ ServerScriptService.Flags (Script)
local captured = game.ServerStorage.FlagCaptured
local remotes = game.ReplicatedStorage.FlagRemotes
for _, flag in workspace.Flags:GetChildren() do
	flag.Zone.Touched:Connect(function(hit)
		local player = game.Players:GetPlayerFromCharacter(hit.Parent)
		if player and player:GetAttribute("Carrying") then
			player:SetAttribute("Carrying", false)
			captured:Fire(player, 10) --! client-amount: fine
		end
	end)
end
remotes.Bonus.OnServerEvent:Connect(function(player, points)
	captured:Fire(player, points) --! client-amount #cap: confirmed
end)
remotes.TeamName.OnServerEvent:Connect(function(player, name)
	player.Team.Name = name --! unfiltered-text: confirmed | everybody sees the name in the player list
end)
remotes.Kick.OnServerEvent:Connect(function(player, target)
	if player.Team and player.Team:GetAttribute("Captain") == player.UserId then
		target:Kick("Your captain removed you") --! client-kick: unclear | captains may remove people from every team
	end
end)
remotes.Remove.OnServerEvent:Connect(function(player, name)
	local target = game.Players:FindFirstChild(name)
	if target then
		target:Kick() --! client-kick: confirmed
	end
end)
--@@ ServerScriptService.Commands (Script)
game.Players.PlayerAdded:Connect(function(player)
	player.Chatted:Connect(function(message) --! may-2027: confirmed
		if message == "/score" then
			game.ReplicatedStorage.FlagRemotes.ShowScore:FireClient(player)
		end
	end)
end)
--@@ StarterGui.Flags.Client (LocalScript)
local remotes = game.ReplicatedStorage.FlagRemotes
remotes.ShowScore.OnClientEvent:Connect(function()
	script.Parent.Score.Visible = true
end)
remotes.Bonus:FireServer(1)
remotes.TeamName:FireServer("Lions")
remotes.Remove:FireServer("Someone")
game:GetService("StarterGui"):SetCore("ChatMakeSystemMessage", { Text = "Welcome!" }) --! old-chat-call: confirmed
