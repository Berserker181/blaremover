--@ family: shared module library
--@ about: Wally link modules, classes with the same name in two folders, and modules that may lack a function.
--@@ ReplicatedStorage.Packages.promise (ModuleScript)
return require(script.Parent._Index["evaera_promise@4.0.0"]["promise"]) --! load-loop: fine | hands on another module of the same name
--@@ ReplicatedStorage.Api.DamageSource (ModuleScript)
local Shared = game:GetService("ReplicatedStorage")
local _DamageSource = require(Shared.RoundRule.DamageSource) --! load-loop: fine | another module of the same name
export type DamageSource = _DamageSource.DamageSource
return {}
--@@ ReplicatedStorage.Selfish (ModuleScript)
local again = require(script) --! load-loop: confirmed
return again
--@@ ReplicatedStorage.Replica.Maid (ModuleScript)
local Maid = {}
function Maid.new()
	return {}
end
return Maid
--@@ ReplicatedStorage.Replica.Client (ModuleScript)
local Maid = require(script.Parent.Maid)
export type Replica = {
	Id: number,
	Maid: typeof(Maid), --! missing-function: fine | a type
	Cleaner: typeof(Maid.new()),
}
return {}
--@@ ReplicatedStorage.Whisper (ModuleScript)
return {
	Run = function() end,
}
--@@ StarterGui.ChatBar (LocalScript)
local Whisper = require(game.ReplicatedStorage.Whisper)
if Whisper.CustomState then
	Whisper.CustomState("x") --! missing-function: fine | it asks first
end
local state = Whisper.Other and Whisper.Other("x") --! missing-function: fine | it asks first
Whisper.Stop() --! missing-function: confirmed
--@@ ReplicatedStorage.Loader (ModuleScript)
local Loader = {}
function Loader.load(name)
	return require(script[name])
end
return Loader
--@@ ReplicatedStorage.PlayerData (ModuleScript)
local PlayerData = {}
PlayerData.client = {}
function PlayerData.start() end
return PlayerData
--@@ StarterGui.UsesParts (LocalScript)
local network = require(game.ReplicatedStorage.Loader).load("network")
network:invoke("weapons") --! missing-function: fine | network is what load gives back
local net = require(game.ReplicatedStorage.PlayerData).client
net:fire("Report") --! missing-function: fine | net is a part of the module
