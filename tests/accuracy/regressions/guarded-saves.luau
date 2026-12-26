--@ family: data persistence
--@ about: What protects a save from an error, and what only looks like it. Written after changes to learn.rs that no test noticed.
--@@ ServerScriptService.Saves (Script)
local Promise = require(game.ReplicatedStorage.Promise)
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
local function retry(times, work)
	for _ = 1, times do
		if pcall(work) then
			return true
		end
		task.wait(1)
	end
	return false
end
local function later(seconds, work)
	task.wait(seconds)
	work()
end
local function save()
	store:SetAsync("named", 1) --! unprotected-save: fine | given to xpcall by its name
end
xpcall(save, warn)
Promise.new(function(resolve)
	resolve(store:SetAsync("new", 1)) --! unprotected-save: fine | a promise catches errors
end)
Promise.try(function()
	store:SetAsync("try", 1) --! unprotected-save: fine | a promise catches errors
end)
retry(3, function()
	store:SetAsync("retry", 1) --! unprotected-save: fine | the helper has a pcall
end)
later(3, function()
	store:SetAsync("later", 1) --! unprotected-save: confirmed | the helper only waits
end)
local Job = {}
function Job.new(work)
	task.spawn(work)
end
Job.new(function()
	store:SetAsync("job", 1) --! unprotected-save: confirmed | new, but not of a promise
end)
--@@ ServerScriptService.CheckedElsewhere (Script)
local store = game:GetService("DataStoreService"):GetDataStore("Notes")
local ready, notes
task.spawn(function()
	ready, notes = pcall(function() --! ignored-load-error: fine | the function below looks at ready
		return store:GetAsync("notes")
	end)
end)
game.ReplicatedStorage.Notes.OnServerInvoke = function()
	if not ready then
		return "Try again later"
	end
	return notes
end
--@@ ServerScriptService.CheckedNowhere (Script)
local store = game:GetService("DataStoreService"):GetDataStore("Notes")
local ready, notes
task.spawn(function()
	ready, notes = pcall(function() --! ignored-load-error: confirmed | nothing looks at this ready
		return store:GetAsync("notes")
	end)
end)
game.ReplicatedStorage.Titles.OnServerInvoke = function()
	local ready = #game.Players:GetPlayers() > 1
	return if ready then notes else nil
end
