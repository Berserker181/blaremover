--@ family: GUI
--@ about: Houses with names, letters between players, and an own chat window.
--@@ ServerScriptService.TextGuard (ModuleScript)
local TextService = game:GetService("TextService")
local TextGuard = { last = {} }
function TextGuard.ready(player)
	local before = TextGuard.last[player]
	return not before or os.time() - before >= 60
end
function TextGuard.clean(player, text)
	TextGuard.last[player] = os.time()
	local ok, filtered = pcall(function()
		return TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()
	end)
	return if ok then filtered else "###"
end
return TextGuard
--@@ ServerScriptService.Houses (Script)
local TextGuard = require(script.Parent.TextGuard)
local remotes = game.ReplicatedStorage.HouseRemotes
remotes.Rename.OnServerEvent:Connect(function(player, name)
	if not TextGuard.ready(player) then
		return
	end
	workspace.Houses[player.Name].Sign.Gui.Label.Text = TextGuard.clean(player, name) --! unfiltered-text: fine; no-minute-limit: fine
end)
remotes.Doormat.OnServerEvent:Connect(function(player, words)
	workspace.Houses[player.Name].Mat.Gui.Label.Text = TextGuard.clean(player, words) --! unfiltered-text: fine; no-minute-limit: confirmed
end)
remotes.Letter.OnServerEvent:Connect(function(player, receiver, words)
	remotes.ShowLetter:FireClient(receiver, player.Name, words) --! unfiltered-text: confirmed
end)
remotes.Shout.OnServerEvent:Connect(function(player, words)
	remotes.ShowShout:FireAllClients(player.DisplayName, words) --! unfiltered-text: confirmed
end)
remotes.Emote.OnServerEvent:Connect(function(player, number)
	local emotes = { "waves", "dances", "sits" }
	local emote = emotes[number]
	if emote then
		remotes.ShowShout:FireAllClients(player.DisplayName, emote) --! unfiltered-text: fine | one of three words
	end
end)
--@@ ServerScriptService.Billboard (Script)
local TextService = game:GetService("TextService")
local remote = game.ReplicatedStorage.HouseRemotes.Billboard
local COOLDOWN = 5 --! short-limit #bb: confirmed
local ready = {}
remote.OnServerEvent:Connect(function(player, text)
	if ready[player] then --! short-limit #bb: confirmed
		return
	end
	ready[player] = true
	task.delay(COOLDOWN, function() --! short-limit #bb: confirmed
		ready[player] = nil
	end)
	local result = TextService:FilterStringAsync(text, player.UserId)
	workspace.Billboard.Gui.Label.Text = result:GetChatForUserAsync(player.UserId) --! blank-filter: confirmed; short-limit #bb: confirmed
end)
--@@ StarterPlayer.StarterPlayerScripts.ChatWindow (LocalScript)
local TextChatService = game:GetService("TextChatService")
local channel = TextChatService:WaitForChild("TextChannels"):WaitForChild("RBXGeneral")
channel.MessageReceived:Connect(function(message)
	script.Log.Text ..= "\n" .. message.Text --! may-2027 #window: confirmed; unfiltered-text: fine | Roblox filtered it
end)
channel:SendAsync("Hello!") --! may-2027: confirmed
--@@ StarterGui.House.Client (LocalScript)
local remotes = game.ReplicatedStorage.HouseRemotes
local gui = script.Parent
gui.NameBox.FocusLost:Connect(function()
	remotes.Rename:FireServer(gui.NameBox.Text)
end)
remotes.Doormat:FireServer("welcome")
remotes.Letter:FireServer(game.Players:FindFirstChild("Ana"), "hi")
remotes.Shout:FireServer(gui.ShoutBox.Text)
remotes.Emote:FireServer(2)
remotes.Billboard:FireServer("buy here")
remotes.ShowLetter.OnClientEvent:Connect(function(from, words)
	gui.Letter.Text = from .. ": " .. words
end)
remotes.ShowShout.OnClientEvent:Connect(function(from, words)
	gui.Shouts.Text = from .. " " .. words
end)
local ticks = 0
gui.Enabled = true
if gui.Enabled then
	ticks = ticks + --! broken-script #cut: confirmed
end --! broken-script #cut: confirmed
