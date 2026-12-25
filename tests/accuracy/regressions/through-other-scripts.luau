--@ family: shared module library
--@ about: Values that go through functions of other scripts, called in every way. Written after changes to follow.rs and known.rs that no test noticed.
--@@ ServerStorage.Signs (ModuleScript)
local Signs = {}
function Signs:Say(words)
	workspace.Sign.Gui.Label.Text = words
end
function Signs.write(count, words)
	workspace.Board.Gui.Label.Text = words
	print(count + 1)
end
return Signs
--@@ ServerStorage.Shout (ModuleScript)
local Shout = {}
function Shout.tidy(words)
	return string.upper(words)
end
return Shout
--@@ ServerStorage.Whisper (ModuleScript)
local TextService = game:GetService("TextService")
local Whisper = {}
function Whisper.tidy(words, player)
	local result = TextService:FilterStringAsync(words, player.UserId)
	return result:GetNonChatStringForBroadcastAsync()
end
return Whisper
--@@ ServerScriptService.Main (Script)
local Signs = require(game.ServerStorage.Signs)
local Shout = require(game.ServerStorage.Shout)
local Whisper = require(game.ServerStorage.Whisper)
local remotes = game.ReplicatedStorage.SignRemotes
remotes.Colon.OnServerEvent:Connect(function(player, words)
	Signs:Say(words) --! unfiltered-text: confirmed
end)
remotes.Dot.OnServerEvent:Connect(function(player, words)
	Signs.Say(Signs, words) --! unfiltered-text: confirmed | the same call, written with a dot
end)
remotes.Own.OnServerEvent:Connect(function(player, words)
	Signs.Say(words, "Welcome") --! unfiltered-text: fine | the text of the player is only self
end)
remotes.Second.OnServerEvent:Connect(function(player, words)
	Signs.write(1, words) --! unfiltered-text: confirmed
end)
remotes.First.OnServerEvent:Connect(function(player, words)
	Signs.write(#words, "Welcome") --! unfiltered-text: fine | only how long it is
end)
remotes.Shout.OnServerEvent:Connect(function(player, words)
	Signs:Say(Shout.tidy(words)) --! unfiltered-text: confirmed | this tidy only makes it loud
end)
remotes.Any.OnServerEvent:Connect(function(player, words, loud)
	local tool = if loud then Shout else Whisper
	Signs:Say(tool.tidy(words, player)) --! unfiltered-text: probable | one of the two doesn't filter
end)
--@@ ServerStorage.Saves (ModuleScript)
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
local Saves = {}
function Saves.save(player)
	pcall(store.SetAsync, store, player.UserId, player:GetAttribute("Coins")) --! no-shutdown-save: confirmed | nothing saves when the server closes
end
return Saves
--@@ ServerScriptService.Leaving (Script)
local Saves = require(game.ServerStorage.Saves)
game:GetService("Players").PlayerRemoving:Connect(function(player)
	Saves.save(player)
end)
