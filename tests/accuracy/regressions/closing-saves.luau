--@ family: data persistence
--@ about: Saves that have nothing to do with leaving, next to one that does.
--@@ ServerScriptService.Visits (Script)
local store = game:GetService("DataStoreService"):GetDataStore("Visits")
pcall(function()
	store:IncrementAsync("all", 1) --! no-shutdown-save: fine | not a player's progress
end)
--@@ ServerStorage.Commands.SetVar (ModuleScript)
local store = game:GetService("DataStoreService"):GetDataStore("Vars")
return function(context, key, value)
	pcall(function()
		store:SetAsync(key, value) --! no-shutdown-save: fine | an admin's command
	end)
end
--@@ ServerStorage.Profiles (ModuleScript)
local store = game:GetService("DataStoreService"):GetDataStore("Profiles")
local Profiles = { loaded = {} }
function Profiles.load(player)
	local ok, data = pcall(function()
		return store:UpdateAsync(player.UserId, function(old) --! no-shutdown-save: fine | this is the loading
			return old or {}
		end)
	end)
	Profiles.loaded[player] = ok and data
end
function Profiles.save(player)
	pcall(function()
		store:SetAsync(player.UserId, Profiles.loaded[player]) --! no-shutdown-save #leave: confirmed
	end)
end
return Profiles
--@@ ServerScriptService.Players (Script)
local Players = game:GetService("Players")
local Profiles = require(game.ServerStorage.Profiles)
Players.PlayerAdded:Connect(Profiles.load)
Players.PlayerRemoving:Connect(function(player) --! no-shutdown-save #leave: confirmed
	Profiles.save(player) --! no-shutdown-save #leave: confirmed
end)
