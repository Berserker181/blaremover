--@ family: object-oriented
--@ about: Classes written with closures and with metatables next to each other.
--@@ ServerStorage.Backpack (ModuleScript)
local Backpack = {}
Backpack.__index = Backpack
function Backpack.new(owner, size)
	local self = setmetatable({}, Backpack)
	self.owner = owner
	self.size = size
	self.items = {}
	return self
end
function Backpack:add(item)
	if #self.items >= self.size then
		return false
	end
	table.insert(self.items, item)
	return true
end
function Backpack:has(item)
	return table.find(self.items, item) ~= nil
end
function Backpack:drop(item)
	local at = table.find(self.items, item)
	if at then
		table.remove(self.items, at)
		item.Parent = workspace
	end
end
return Backpack
--@@ ServerStorage.Counter (ModuleScript)
return function(start)
	local value = start
	local object = {}
	function object.up()
		value += 1
		return value
	end
	function object.get()
		return value
	end
	return object
end
--@@ ServerScriptService.Backpacks (Script)
local Backpack = require(game.ServerStorage.Backpack)
local Counter = require(game.ServerStorage.Counter)
local remotes = game.ReplicatedStorage.BackpackRemotes
local packs = {}
local given = Counter(0)
game.Players.PlayerAdded:Connect(function(player)
	packs[player] = Backpack.new(player, 20)
end)
remotes.PickUp.OnServerEvent:Connect(function(player, item)
	local pack = packs[player]
	if typeof(item) ~= "Instance" or not item:IsDescendantOf(workspace.Loot) then
		return
	end
	if (item:GetPivot().Position - player.Character:GetPivot().Position).Magnitude > 10 then
		return
	end
	if pack:add(item) then
		item.Parent = player.Backpack --! free-item: fine | it lies on the ground next to the player
		given.up()
	end
end)
remotes.Take.OnServerEvent:Connect(function(player, name)
	local item = game.ServerStorage.Items[name]:Clone()
	item.Parent = player.Backpack --! free-item: confirmed
	packs[player].add(item) --! wrong-call: confirmed
end)
remotes.Trash.OnServerEvent:Connect(function(player, item)
	if packs[player]:has(item) then
		packs[player]:drop(item)
		item:Destroy() --! client-delete: fine | only what is in the player's own backpack
	end
end)
remotes.Repair.OnServerEvent:Connect(function(player, item)
	packs[player]:repair(item) --! missing-function: confirmed
end)
remotes.Burn.OnServerEvent:Connect(function(player, item)
	if typeof(item) == "Instance" then
		item:Destroy() --! client-delete: confirmed
	end
end)
--@@ StarterGui.Backpack.Client (LocalScript)
local remotes = game.ReplicatedStorage.BackpackRemotes
for name, button in { Take = script.Parent.Take, Trash = script.Parent.Trash, Repair = script.Parent.Repair, Burn = script.Parent.Burn } do
	button.Activated:Connect(function()
		remotes[name]:FireServer(script.Parent:GetAttribute("Selected"))
	end)
end
