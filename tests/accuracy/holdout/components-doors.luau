--@ family: component architecture
--@ about: CollectionService components with Construct, Start and Stop, and a cleaner for each.
--@@ ReplicatedStorage.Lib.Trove (ModuleScript)
local Trove = {}
Trove.__index = Trove
function Trove.new()
	return setmetatable({ _items = {} }, Trove)
end
function Trove:Add(item)
	table.insert(self._items, item)
	return item
end
function Trove:Connect(signal, callback)
	return self:Add(signal:Connect(callback))
end
function Trove:Clean()
	for _, item in self._items do
		if typeof(item) == "RBXScriptConnection" then
			item:Disconnect()
		elseif typeof(item) == "Instance" then
			item:Destroy() --! client-delete: fine | the game's own things
		elseif type(item) == "function" then
			item() --! hidden-code: fine
		end
	end
	table.clear(self._items)
end
return Trove
--@@ ReplicatedStorage.Lib.Component (ModuleScript)
local CollectionService = game:GetService("CollectionService")
local Trove = require(script.Parent.Trove)
local Component = {}
function Component.define(tag, class)
	local living = {}
	local function add(instance)
		local object = setmetatable({ Instance = instance, Trove = Trove.new() }, { __index = class })
		living[instance] = object
		object:Start()
	end
	local function remove(instance)
		local object = living[instance]
		if object then
			object.Trove:Clean()
			living[instance] = nil
		end
	end
	CollectionService:GetInstanceAddedSignal(tag):Connect(add)
	CollectionService:GetInstanceRemovedSignal(tag):Connect(remove)
	for _, instance in CollectionService:GetTagged(tag) do
		task.spawn(add, instance)
	end
	return class
end
return Component
--@@ ServerScriptService.Components.Door (Script)
local Component = require(game.ReplicatedStorage.Lib.Component)
local Door = {}
function Door:Start()
	self.open = false
	self.Trove:Connect(self.Instance.ProximityPrompt.Triggered, function()
		self:Toggle()
	end)
end
function Door:Toggle()
	self.open = not self.open
	self.Instance.CanCollide = not self.open
	self.Instance.Transparency = if self.open then 0.8 else 0
end
Component.define("Door", Door)
--@@ ServerScriptService.Components.Turret (Script)
local Component = require(game.ReplicatedStorage.Lib.Component)
local Turret = {}
function Turret:Start()
	self.Trove:Add(task.spawn(function()
		while true do --! freezing-loop: fine | Fire waits
			self:Fire()
		end
	end))
end
function Turret:Fire()
	local target = self:Nearest()
	if target then
		target:TakeDamage(5) --! client-hit: fine | the server chooses the target
	end
	task.wait(1)
end
function Turret:Nearest()
	for _, player in game.Players:GetPlayers() do
		local character = player.Character
		if character and (character:GetPivot().Position - self.Instance.Position).Magnitude < 40 then
			return character:FindFirstChildOfClass("Humanoid")
		end
	end
	return nil
end
Component.define("Turret", Turret)
--@@ ServerScriptService.Components.Sign (Script)
local Component = require(game.ReplicatedStorage.Lib.Component)
local Sign = {}
function Sign:Start()
	self.Trove:Connect(self.Instance.Write.OnServerEvent, function(player, text)
		if type(text) == "string" and #text < 40 then
			self.Instance.SurfaceGui.TextLabel.Text = text --! unfiltered-text: confirmed
		end
	end)
	self.Trove:Connect(self.Instance.Smash.OnServerEvent, function(player, what)
		what:Destroy() --! client-delete: confirmed
	end)
end
Component.define("Sign", Sign)
--@@ StarterPlayer.StarterCharacterScripts.Outline (LocalScript)
local RunService = game:GetService("RunService")
local CollectionService = game:GetService("CollectionService")
local character = script.Parent
RunService.RenderStepped:Connect(function() --! stacking-loop: unclear | runs again for each character, but Roblox removes this script together with the character
	for _, door in CollectionService:GetTagged("Door") do
		local near = (door.Position - character:GetPivot().Position).Magnitude < 12
		door.Highlight.Enabled = near
	end
end)
