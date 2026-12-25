--@ family: large modular project
--@ about: A tycoon with one loader, services with Init and Start, and one remote per action.
--@@ ServerScriptService.Main (Script)
local Services = script.Parent.Services
local loaded = {}
for _, module in Services:GetChildren() do
	if module:IsA("ModuleScript") then
		loaded[module.Name] = require(module) --! hidden-code: fine | modules of this game
	end
end
for name, service in loaded do
	if service.Init then
		service:Init(loaded)
	end
end
for name, service in loaded do
	if service.Start then
		task.spawn(service.Start, service)
	end
end
--@@ ServerScriptService.Services.PlotService (ModuleScript)
local Players = game:GetService("Players")
local PlotService = {}
PlotService.Owned = {}

function PlotService:Init(services)
	self.Cash = services.CashService
end

function PlotService:GetPlot(player: Player): Model?
	return self.Owned[player]
end

function PlotService:Claim(player: Player, plot: Model)
	if self.Owned[player] or plot:GetAttribute("Owner") then
		return
	end
	plot:SetAttribute("Owner", player.UserId)
	self.Owned[player] = plot
end

function PlotService:Start()
	for _, plot in workspace.Plots:GetChildren() do
		plot.Door.Touched:Connect(function(hit)
			local player = Players:GetPlayerFromCharacter(hit.Parent)
			if player then
				self:Claim(player, plot)
			end
		end)
	end
	Players.PlayerRemoving:Connect(function(player)
		local plot = self.Owned[player]
		if plot then
			plot:SetAttribute("Owner", nil)
			plot.Buildings:ClearAllChildren()
			self.Owned[player] = nil
		end
	end)
end
return PlotService
--@@ ServerScriptService.Services.CashService (ModuleScript)
local CashService = { balance = {} }
function CashService:Get(player)
	return self.balance[player] or 0
end
function CashService:Add(player, amount)
	self.balance[player] = self:Get(player) + amount
	player.leaderstats.Cash.Value = self.balance[player] --! client-amount #cash: confirmed
end
function CashService:Spend(player, amount)
	if self:Get(player) < amount then
		return false
	end
	self:Add(player, -amount)
	return true
end
return CashService
--@@ ServerScriptService.Services.BuildService (ModuleScript)
local ReplicatedStorage = game:GetService("ReplicatedStorage")
local Catalog = require(ReplicatedStorage.Shared.Catalog)
local Remotes = ReplicatedStorage.Remotes
local BuildService = {}

function BuildService:Init(services)
	self.Plots = services.PlotService
	self.Cash = services.CashService
end

function BuildService:Start()
	Remotes.PlaceBuilding.OnServerEvent:Connect(function(player, id, cell)
		if typeof(id) ~= "string" or typeof(cell) ~= "Vector3" then
			return
		end
		local entry = Catalog[id]
		local plot = self.Plots:GetPlot(player)
		if not entry or not plot then
			return
		end
		if self.Cash:Spend(player, entry.Price) then --! client-amount: fine | the price comes from the server's list
			local building = ReplicatedStorage.Buildings[id]:Clone() --! free-item: fine | it was paid
			building:PivotTo(plot:GetPivot() * CFrame.new(cell))
			building.Parent = plot.Buildings
		end
	end)

	Remotes.SellBuilding.OnServerEvent:Connect(function(player, building, refund)
		local plot = self.Plots:GetPlot(player)
		if not plot or typeof(building) ~= "Instance" or not building:IsDescendantOf(plot.Buildings) then
			return
		end
		building:Destroy() --! client-delete: fine | only inside the player's own plot
		self.Cash:Add(player, refund) --! client-amount #cash: confirmed | the player says how much money comes back
	end)

	Remotes.ClearRubble.OnServerEvent:Connect(function(player, rubble)
		if rubble then
			rubble:Destroy() --! client-delete: confirmed
		end
	end)
end
return BuildService
--@@ ReplicatedStorage.Shared.Catalog (ModuleScript)
return {
	Dropper = { Price = 100, Rate = 5 },
	Conveyor = { Price = 25, Rate = 0 },
	Upgrader = { Price = 750, Rate = 2 },
}
--@@ StarterPlayer.StarterPlayerScripts.BuildController (LocalScript)
local ReplicatedStorage = game:GetService("ReplicatedStorage")
local Catalog = require(ReplicatedStorage.Shared.Catalog)
local Remotes = ReplicatedStorage.Remotes
local UserInputService = game:GetService("UserInputService")
local selected = "Dropper"
UserInputService.InputBegan:Connect(function(input, processed)
	if processed then
		return
	end
	if input.KeyCode == Enum.KeyCode.R then
		Remotes.RotateBuilding:FireServer(selected) --! unheard-remote: confirmed | no script receives RotateBuilding
	elseif input.UserInputType == Enum.UserInputType.MouseButton1 then
		Remotes.PlaceBuilding:FireServer(selected, Vector3.new(0, 0, 0))
	elseif input.KeyCode == Enum.KeyCode.X then
		Remotes.SellBuilding:FireServer(nil, Catalog.Refund(selected)) --! missing-function: confirmed
	end
end)
