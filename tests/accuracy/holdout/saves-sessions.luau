--@ family: data persistence
--@ about: Three ways to save in one game: one careful, one that ignores errors, one without any care.
--@@ ServerScriptService.CarefulSave (Script)
local DataStoreService = game:GetService("DataStoreService")
local Players = game:GetService("Players")
local store = DataStoreService:GetDataStore("Main_v2")
local sessions = {}
local function retry(tries, fn)
	local ok, result
	for attempt = 1, tries do
		ok, result = pcall(fn)
		if ok then
			return true, result
		end
		task.wait(attempt)
	end
	return false, result
end
local function load(player)
	local ok, data = retry(3, function()
		return store:GetAsync(player.UserId) --! unprotected-save: fine | retry uses pcall
	end)
	if not ok then
		player:Kick("Loading failed") --! client-kick: fine
		return
	end
	sessions[player] = data or { level = 1 }
end
local function save(player)
	local data = sessions[player]
	if data then
		retry(3, function()
			store:UpdateAsync(player.UserId, function() --! unprotected-save: fine | retry uses pcall
				return data
			end)
		end)
	end
end
Players.PlayerAdded:Connect(load)
Players.PlayerRemoving:Connect(function(player)
	save(player) --! no-shutdown-save: fine
	sessions[player] = nil
end)
game:BindToClose(function()
	for player in sessions do
		task.spawn(save, player)
	end
	task.wait(5)
end)
--@@ ServerScriptService.Coins (Script)
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
game.Players.PlayerAdded:Connect(function(player)
	local coins = Instance.new("IntValue")
	coins.Name = "Coins"
	coins.Parent = player
	local success, saved = pcall(function() --! ignored-load-error #coins: confirmed
		return store:GetAsync(player.UserId) --! ignored-load-error #coins: confirmed
	end)
	coins.Value = saved or 0 --! ignored-load-error #coins: confirmed
end)
game.Players.PlayerRemoving:Connect(function(player)
	pcall(function()
		store:SetAsync(player.UserId, player.Coins.Value) --! no-shutdown-save: unclear | another script of this game saves at shutdown, but not these coins
	end)
end)
--@@ ServerScriptService.DailyReward (Script)
local store = game:GetService("DataStoreService"):GetDataStore("Daily")
local remote = game.ReplicatedStorage.Daily
remote.OnServerEvent:Connect(function(player)
	local last = store:GetAsync("d" .. player.UserId) --! unprotected-save: confirmed
	if not last or os.time() - last > 86400 then
		store:SetAsync("d" .. player.UserId, os.time()) --! unprotected-save: confirmed
		player.Coins.Value += 50 --! client-amount: fine
	end
end)
--@@ ServerScriptService.Top (Script)
local ordered = game:GetService("DataStoreService"):GetOrderedDataStore("Top")
while task.wait(120) do --! freezing-loop: fine | waits in its condition
	local ok, pages = pcall(ordered.GetSortedAsync, ordered, false, 10) --! unprotected-save: fine | this is pcall too
	if ok then
		for rank, entry in pages:GetCurrentPage() do
			workspace.Top.SurfaceGui[tostring(rank)].Text = entry.key .. " " .. entry.value --! unfiltered-text: fine | numbers
		end
	end
end
--@@ StarterGui.Daily.Button (LocalScript)
script.Parent.Activated:Connect(function()
	game.ReplicatedStorage.Daily:FireServer()
end)
