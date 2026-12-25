--@ family: GUI
--@ about: Signs, name tags, chat tags and filters.
--@@ ServerScriptService.Signs (Script)
local TextService = game:GetService("TextService")
local remotes = game.ReplicatedStorage.SignRemotes
local changed = {}

local function filter(text, player)
	local ok, result = pcall(TextService.FilterStringAsync, TextService, text, player.UserId)
	return if ok then result else nil
end

remotes.Booth.OnServerEvent:Connect(function(player, text)
	local result = filter(text, player)
	if result then
		workspace.Booths[player.Name].Sign.Gui.Label.Text = result:GetNonChatStringForBroadcastAsync() --! no-minute-limit: confirmed; unfiltered-text: fine
	end
end)

remotes.Flag.OnServerEvent:Connect(function(player, text)
	if changed[player] and os.clock() - changed[player] < 10 then --! short-limit #flag: confirmed
		return
	end
	changed[player] = os.clock()
	local result = filter(text, player)
	if result then
		workspace.Flags[player.Name].Gui.Label.Text = result:GetNonChatStringForBroadcastAsync() --! short-limit #flag: confirmed; unfiltered-text: fine
	end
end)

remotes.Bio.OnServerEvent:Connect(function(player, text, reader)
	local result = filter(text, player)
	if result then
		remotes.ShowBio:FireClient(reader, result:GetChatForUserAsync(reader.UserId)) --! blank-filter: confirmed; no-minute-limit: unclear | only the reader sees it
	end
end)

remotes.Color.OnServerEvent:Connect(function(player, name)
	local color = BrickColor.new(name)
	workspace.Flags[player.Name].Cloth.BrickColor = color --! unfiltered-text: fine | a colour, no text
end)
--@@ StarterPlayer.StarterPlayerScripts.ChatTags (LocalScript)
local TextChatService = game:GetService("TextChatService")
local Players = game:GetService("Players")
TextChatService.OnIncomingMessage = function(message) --! may-2027 #tags: confirmed
	local properties = Instance.new("TextChatMessageProperties")
	local source = message.TextSource
	if source then
		local player = Players:GetPlayerByUserId(source.UserId)
		if player and player:GetAttribute("Vip") then
			properties.PrefixText = "[VIP] " .. message.PrefixText --! may-2027 #tags: confirmed
		end
	end
	return properties
end
--@@ StarterGui.Main.Search (LocalScript)
local box = script.Parent.SearchBox
local list = script.Parent.List
box:GetPropertyChangedSignal("Text"):Connect(function()
	local wanted = string.lower(box.Text)
	for _, row in list:GetChildren() do
		if row:IsA("TextLabel") then
			row.Visible = string.find(string.lower(row.Text), wanted, 1, true) ~= nil
		end
	end
	script.Parent.Title.Text = "Results for " .. box.Text --! unfiltered-text: fine | only this player sees it
end)
--@@ StarterGui.Main.Booth (LocalScript)
local remotes = game.ReplicatedStorage.SignRemotes
local gui = script.Parent
gui.BoothBox.FocusLost:Connect(function()
	remotes.Booth:FireServer(gui.BoothBox.Text)
end)
gui.FlagBox.FocusLost:Connect(function()
	remotes.Flag:FireServer(gui.FlagBox.Text)
end)
gui.Red.Activated:Connect(function()
	remotes.Color:FireServer("Bright red")
end)
remotes.Bio:FireServer("hi", game.Players.LocalPlayer)
remotes.ShowBio.OnClientEvent:Connect(function(text)
	gui.Bio.Text = text
end)
--@@ StarterGui.Main.Broken (LocalScript)
local gui = script.Parent
gui.Close.Activated:Connect(function()
	gui.Enabled = false
end --! broken-script #paren: confirmed
gui.Open.Activated:Connect(function() --! broken-script #paren: confirmed
	gui.Enabled = true
end)
