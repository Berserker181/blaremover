--@ family: promises
--@ about: Loading and matchmaking written with chained promises.
--@@ ReplicatedStorage.Promise (ModuleScript)
local Promise = {}
Promise.__index = Promise
function Promise.new(executor)
	local self = setmetatable({ status = "Started", queue = {} }, Promise)
	local function settle(status, value)
		if self.status ~= "Started" then
			return
		end
		self.status, self.value = status, value
		for _, item in self.queue do
			item()
		end
	end
	task.spawn(function()
		local ok, problem = pcall(executor, function(value)
			settle("Resolved", value)
		end, function(value)
			settle("Rejected", value)
		end)
		if not ok then
			settle("Rejected", problem)
		end
	end)
	return self
end
function Promise:andThen(callback)
	return Promise.new(function(resolve, reject)
		local function run()
			if self.status == "Resolved" then
				resolve(callback(self.value))
			else
				reject(self.value)
			end
		end
		if self.status == "Started" then
			table.insert(self.queue, run)
		else
			run()
		end
	end)
end
function Promise:catch(callback)
	return Promise.new(function(resolve)
		table.insert(self.queue, function()
			resolve(if self.status == "Rejected" then callback(self.value) else self.value)
		end)
	end)
end
function Promise.delay(seconds)
	return Promise.new(function(resolve)
		task.delay(seconds, resolve)
	end)
end
return Promise
--@@ ServerScriptService.Profiles (ModuleScript)
local DataStoreService = game:GetService("DataStoreService")
local Promise = require(game.ReplicatedStorage.Promise)
local store = DataStoreService:GetDataStore("Profiles")
local Profiles = { loaded = {} }
function Profiles.load(player)
	return Promise.new(function(resolve)
		resolve(store:GetAsync("p" .. player.UserId) or { Wins = 0 }) --! unprotected-save: fine | the promise runs this inside pcall
	end):andThen(function(data)
		Profiles.loaded[player] = data
		return data
	end)
end
function Profiles.save(player)
	local data = Profiles.loaded[player]
	return Promise.new(function(resolve)
		store:SetAsync("p" .. player.UserId, data) --! unprotected-save: fine | the promise runs this inside pcall
		resolve()
	end)
end
return Profiles
--@@ ServerScriptService.Join (Script)
local Players = game:GetService("Players")
local Profiles = require(script.Parent.Profiles)
Players.PlayerAdded:Connect(function(player)
	Profiles.load(player)
		:andThen(function(data)
			player:SetAttribute("Wins", data.Wins)
		end)
		:catch(function(problem)
			warn(problem)
			player:Kick("Your progress could not be loaded. Please join again.") --! client-kick: fine | the server decides
		end)
end)
Players.PlayerRemoving:Connect(Profiles.save) --! no-shutdown-save: fine | see below
game:BindToClose(function()
	for _, player in Players:GetPlayers() do
		Profiles.save(player)
	end
	task.wait(3)
end)
--@@ ServerScriptService.Matchmaking (Script)
local HttpService = game:GetService("HttpService")
local Promise = require(game.ReplicatedStorage.Promise)
local remotes = game.ReplicatedStorage.MatchRemotes
local function region(player)
	return Promise.new(function(resolve)
		resolve(remotes.AskRegion:InvokeClient(player)) --! invoke-client: confirmed
	end)
end
local function report(player, place)
	return Promise.new(function(resolve)
		resolve(HttpService:PostAsync("https://stats.example.com/match", HttpService:JSONEncode({ id = player.UserId, place = place }))) --! sends-data: confirmed
	end)
end
remotes.Queue.OnServerEvent:Connect(function(player)
	region(player):andThen(function(place)
		return report(player, place)
	end)
end)
Promise.retry(region, 3) --! missing-function: confirmed
--@@ StarterPlayer.StarterPlayerScripts.Match (LocalScript)
local remotes = game.ReplicatedStorage.MatchRemotes
local LocalizationService = game:GetService("LocalizationService")
remotes.AskRegion.OnClientInvoke = function()
	return LocalizationService.RobloxLocaleId
end
remotes.Queue:FireServer()
