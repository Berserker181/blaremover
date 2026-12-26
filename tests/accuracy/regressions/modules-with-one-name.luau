--@ family: several frameworks in one game
--@ about: Which module a name means is decided by its place, its types count, and one loop over remotes hears only those.
--@@ ReplicatedStorage.Shop.Config (ModuleScript)
local Config = {}
function Config.price(name)
	return #name * 10
end
return Config
--@@ ReplicatedStorage.Pets.Config (ModuleScript)
local Config = {}
function Config.hatchTime(name)
	return #name
end
return Config
--@@ ReplicatedStorage.Types (ModuleScript)
export type Amount = number
export type Words = string
return {}
--@@ ServerScriptService.Shop (Script)
local ReplicatedStorage = game:GetService("ReplicatedStorage")
local Config = require(ReplicatedStorage.Shop.Config)
print(Config.price("Sword")) --! missing-function: fine
print(Config.hatchTime("Egg")) --! missing-function: confirmed | only the Config of the pets has it
--@@ ServerScriptService.Pets (Script)
local ReplicatedStorage = game:GetService("ReplicatedStorage")
local Config = require(ReplicatedStorage:WaitForChild("Pets"):WaitForChild("Config"))
print(Config.hatchTime("Egg")) --! missing-function: fine
print(Config.price("Egg")) --! missing-function: confirmed | only the Config of the shop has it
--@@ ServerScriptService.Signs (Script)
local Types = require(game.ReplicatedStorage.Types)
script.Count.OnServerEvent:Connect(function(player, given: Types.Amount)
	workspace.Counter.Label.Text = given --! unfiltered-text: fine
end)
script.Say.OnServerEvent:Connect(function(player, given: Types.Words)
	workspace.Sign.Label.Text = given --! unfiltered-text: confirmed | the type of another script says that it's text
end)
--@@ ServerScriptService.Factory (ModuleScript)
local Factory = {}
function Factory.build(name)
	local model = Instance.new("Model")
	model.Name = name
	return model
end
return Factory
--@@ ServerScriptService.Builder (Script)
local Factory = require(script.Parent.Factory)
script.Preview.OnServerEvent:Connect(function(player, name)
	local model = Factory.build(name)
	task.wait(1)
	model:Destroy() --! client-delete: fine
end)
script.Remove.OnServerEvent:Connect(function(player, model)
	model:Destroy() --! client-delete: confirmed | a player can send anything
end)
--@@ ServerScriptService.Listeners (Script)
local ReplicatedStorage = game:GetService("ReplicatedStorage")
for _, remote in ReplicatedStorage.Remotes.Shop:GetChildren() do
	remote.OnServerEvent:Connect(function(player)
		print(player.Name)
	end)
end
--@@ StarterPlayer.StarterPlayerScripts.Clicks (LocalScript)
local ReplicatedStorage = game:GetService("ReplicatedStorage")
ReplicatedStorage.Remotes.Shop.Open:FireServer() --! unheard-remote: fine
ReplicatedStorage.Remotes.Pets.Feed:FireServer() --! unheard-remote: confirmed | the loop only hears the remotes of the shop
