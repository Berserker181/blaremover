--@ family: data persistence
--@ about: A profile module with session locks, auto-save, versions and a global counter.
--@@ ServerStorage.ProfileStore (ModuleScript)
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("Profile", "v7")
local ProfileStore = {}
ProfileStore.__index = ProfileStore
function ProfileStore.load(userId)
	local self = setmetatable({ key = "u" .. userId, data = nil, active = false }, ProfileStore)
	local ok, problem = pcall(store.UpdateAsync, store, self.key, function(old) --! unprotected-save: fine
		old = old or { data = {}, lock = nil }
		if old.lock and old.lock ~= game.JobId then
			return nil
		end
		old.lock = game.JobId
		self.data = old.data
		self.active = true
		return old
	end)
	if not ok then
		warn(problem)
		return nil
	end
	return if self.active then self else nil
end
function ProfileStore:save(release)
	return pcall(function()
		store:UpdateAsync(self.key, function(old) --! unprotected-save: fine
			old.data = self.data
			old.lock = if release then nil else game.JobId
			return old
		end)
	end)
end
return ProfileStore
--@@ ServerScriptService.Profiles (Script)
local Players = game:GetService("Players")
local ProfileStore = require(game.ServerStorage.ProfileStore)
local active = {}
Players.PlayerAdded:Connect(function(player)
	local profile = ProfileStore.load(player.UserId)
	if not profile then
		player:Kick("Try again in a minute.") --! client-kick: fine
		return
	end
	active[player] = profile
end)
Players.PlayerRemoving:Connect(function(player)
	if active[player] then
		active[player]:save(true) --! no-shutdown-save: confirmed
		active[player] = nil
	end
end)
task.spawn(function()
	while task.wait(300) do --! freezing-loop: fine
		for _, profile in active do
			profile:save(false)
		end
	end
end)
--@@ ServerScriptService.Visits (Script)
local store = game:GetService("DataStoreService"):GetGlobalDataStore()
local count = store:IncrementAsync("visits", 1) --! unprotected-save: confirmed
workspace.Visits.Gui.Label.Text = count --! unfiltered-text: fine
local success, best = pcall(function()
	return store:GetAsync("best")
end)
if success and best then
	workspace.Best.Gui.Label.Text = best --! ignored-load-error: fine; unfiltered-text: unclear | depends on what was saved
end
--@@ ServerScriptService.Quit (Script)
local store = game:GetService("DataStoreService"):GetDataStore("Time")
local start = {}
game.Players.PlayerAdded:Connect(function(player)
	start[player] = os.time()
	local _, before = pcall(store.GetAsync, store, player.UserId) --! ignored-load-error #time: confirmed
	player:SetAttribute("Played", tonumber(before) or 0) --! ignored-load-error #time: confirmed
end)
game.Players.PlayerRemoving:Connect(function(player)
	pcall(store.SetAsync, store, player.UserId, player:GetAttribute("Played") + os.time() - start[player]) --! no-shutdown-save: confirmed
end)
