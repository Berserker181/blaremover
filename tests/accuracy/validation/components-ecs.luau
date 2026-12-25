--@ family: component architecture
--@ about: A small entity component system with systems that run each frame.
--@@ ReplicatedStorage.World (ModuleScript)
local World = {}
World.__index = World
function World.new()
	return setmetatable({ next = 0, store = {} }, World)
end
function World:spawn(components)
	self.next += 1
	self.store[self.next] = components
	return self.next
end
function World:query(...)
	local names = { ... }
	local id, components = nil, nil
	return function()
		repeat --! freezing-loop: fine | ends at the last entity
			id, components = next(self.store, id)
			local all = id ~= nil
			for _, name in names do
				all = all and components[name] ~= nil
			end
		until id == nil or all
		return id, components
	end
end
function World:despawn(id)
	self.store[id] = nil
end
return World
--@@ ServerScriptService.Loop (Script)
local RunService = game:GetService("RunService")
local World = require(game.ReplicatedStorage.World)
local world = World.new()
local systems = {}
for _, module in script.Systems:GetChildren() do
	table.insert(systems, require(module)) --! hidden-code: fine
end
RunService.Heartbeat:Connect(function(step) --! stacking-loop: fine | connected once
	for _, system in systems do
		system(world, step)
	end
end)
for i = 1, 20 do
	world:spawn({ Health = { value = 100 }, Model = workspace.Rocks[i], Falls = true })
end
world:remove(3) --! missing-function: confirmed
--@@ ServerScriptService.Loop.Systems.Hurt (ModuleScript)
local remote = game.ReplicatedStorage.HurtRequest
local queue = {}
remote.OnServerEvent:Connect(function(player, id, amount)
	table.insert(queue, { player = player, id = id, amount = amount })
end)
return function(world)
	for _, request in queue do
		local entity = world.store[request.id]
		if entity and entity.Health then
			entity.Health.value -= request.amount --! client-hit #q: probable; client-amount #q: probable | the player says how much
		end
	end
	table.clear(queue)
end
--@@ ServerScriptService.Loop.Systems.Clean (ModuleScript)
return function(world)
	for id, entity in world:query("Health", "Model") do
		if entity.Health.value <= 0 then
			entity.Model:Destroy() --! client-delete: unclear | the player only gets there through the health
			world:despawn(id)
		end
	end
end
--@@ StarterPlayer.StarterPlayerScripts.Hit (LocalScript)
local mouse = game.Players.LocalPlayer:GetMouse()
mouse.Button1Down:Connect(function()
	game.ReplicatedStorage.HurtRequest:FireServer(1, 25)
end)
game.Players.LocalPlayer.CharacterAdded:Connect(function(character)
	local light = Instance.new("PointLight")
	light.Parent = character:WaitForChild("Head")
	game:GetService("RunService").RenderStepped:Connect(function() --! stacking-loop: confirmed
		light.Brightness = 1 + math.sin(os.clock())
	end)
end)
