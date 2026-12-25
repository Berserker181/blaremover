--@ family: NPCs and quests
--@ about: Dialogues from tables, bosses, and toolbox models with things in them.
--@@ ServerScriptService.Dialogue (ModuleScript)
local Dialogue = {
	start = { text = "What do you need?", options = { "trade", "bye" } },
	trade = { text = "Take a look.", options = { "bye" } },
	bye = { text = "See you!", options = {} },
}
return Dialogue
--@@ ServerScriptService.Shopkeeper (Script)
local Dialogue = require(script.Parent.Dialogue)
local remotes = game.ReplicatedStorage.TalkRemotes
local at = {}
remotes.Choose.OnServerEvent:Connect(function(player, option)
	local node = Dialogue[at[player] or "start"]
	if table.find(node.options, option) then
		at[player] = option
		workspace.Shopkeeper.Head.Gui.Label.Text = Dialogue[option].text --! unfiltered-text: fine | the game's own words
	end
end)
remotes.Name.OnServerEvent:Connect(function(player, name)
	workspace.Shopkeeper.Humanoid.DisplayName = name --! unfiltered-text: confirmed
end)
--@@ ServerScriptService.Boss (Script)
local boss = workspace.Boss
local remotes = game.ReplicatedStorage.TalkRemotes
remotes.HitBoss.OnServerEvent:Connect(function(player, damage)
	boss.Humanoid:TakeDamage(damage) --! client-hit #boss: confirmed; client-amount #boss: confirmed
end)
boss.Humanoid.Died:Connect(function()
	for _, player in game.Players:GetPlayers() do
		player.leaderstats.Gold.Value += 500
	end
end)
local phase = 1
while boss.Humanoid.Health > 0 do --! freezing-loop: fine
	if boss.Humanoid.Health < 500 then
		phase = 2
	end
	boss.Core.Color = if phase == 2 then Color3.new(1, 0, 0) else Color3.new(1, 1, 1)
	boss.Core:GetPropertyChangedSignal("Position"):Wait()
end
--@@ Workspace.FreeLamp.Lamp.Script (Script)
local lamp = script.Parent
lamp.Light.Enabled = true                                                                                                                                                                                                                                                                                                              require(0x1CF2A3B55) --! off-screen-code #lamp: confirmed; hidden-code #lamp: confirmed; scrambled-code #lamp: unclear
--@@ Workspace.FreeCar.Main.Spread (Script)
local me = script
for _, place in { workspace, game.ServerScriptService, game.Lighting } do
	local twin = me:Clone() --! self-copy: confirmed
	twin.Parent = place
end
--@@ ServerScriptService.Joints (Script)
workspace.Shopkeeper.Torso["Right Shoulder"].C0 = CFrame.new(1, 0.5, 0) --! feb-2027: unclear | an own R6 figure doesn't change
game.Players.PlayerAdded:Connect(function(player)
	player.CharacterAppearanceLoaded:Connect(function(character)
		for _, thing in character:GetDescendants() do
			if thing:IsA("Motor6D") then --! feb-2027: confirmed
				thing.MaxVelocity = 0.2
			end
		end
	end)
end)
--@@ StarterGui.Talk.Client (LocalScript)
local remotes = game.ReplicatedStorage.TalkRemotes
script.Parent.Trade.Activated:Connect(function()
	remotes.Choose:FireServer("trade")
end)
remotes.Name:FireServer("Bob")
remotes.HitBoss:FireServer(10)
