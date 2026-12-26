--@ family: hits
--@ about: A player who can only reach what is their own can't hurt everyone. Found in Ability Codex, once types were understood.
--@@ ServerScriptService.Deaths (Script)
local Holder = require(script.Parent.Holder)
local remotes = game:GetService("ReplicatedStorage").Remotes
remotes.Death.OnServerEvent:Connect(function(plr, id)
	local entity = Holder.get(id)
	if not entity then return end
	if entity.networkOwner ~= plr then return end
	local model = entity.model
	local humanoid: Humanoid? = model:FindFirstChildWhichIsA("Humanoid")
	if humanoid then
		humanoid.Health = 0 --! client-hit: fine | only their own character
	end
end)
remotes.Pet.OnServerEvent:Connect(function(plr, pet)
	if pet.Owner.Value == plr then
		pet.Humanoid:TakeDamage(10) --! client-hit: fine | only their own pet
	end
	pet.Humanoid:TakeDamage(10) --! client-hit: confirmed | any pet
end)
remotes.Hit.OnServerEvent:Connect(function(plr, target)
	if target.Owner.Value == nil then return end
	target.Humanoid.Health = 0 --! client-hit: confirmed | says nothing about who owns it
end)
remotes.Kill.OnServerEvent:Connect(function(plr, target, pet)
	if pet.Owner.Value ~= plr then return end
	target.Humanoid.Health = 0 --! client-hit: confirmed | the pet is theirs, but not the target
end)
--@@ ServerScriptService.Holder (ModuleScript)
local Holder = {}
local all = {}
function Holder.get(id)
	return all[id]
end
return Holder
