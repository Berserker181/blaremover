--@ family: framework
--@ about: A pet game on a Knit-like framework: services with Client tables, controllers that call them.
--@@ ReplicatedStorage.Packages.Knit (ModuleScript)
local Knit = { Services = {}, Controllers = {} }
function Knit.CreateService(definition)
	definition.Client = definition.Client or {}
	definition.Client.Server = definition
	Knit.Services[definition.Name] = definition
	return definition
end
function Knit.CreateController(definition)
	Knit.Controllers[definition.Name] = definition
	return definition
end
function Knit.GetService(name)
	return Knit.Services[name]
end
function Knit.CreateSignal()
	return newproxy(true)
end
function Knit.Start()
	for _, service in Knit.Services do
		if service.KnitStart then
			task.spawn(service.KnitStart, service)
		end
	end
end
return Knit
--@@ ServerScriptService.Services.PetService (ModuleScript)
local TextService = game:GetService("TextService")
local ServerStorage = game:GetService("ServerStorage")
local Knit = require(game.ReplicatedStorage.Packages.Knit)
local PetService = Knit.CreateService({
	Name = "PetService",
	Client = { PetAdded = Knit.CreateSignal() },
	Pets = {},
	LastRename = {},
})
function PetService:Give(player, petName)
	local pet = ServerStorage.Pets:FindFirstChild(petName)
	if pet then
		local copy = pet:Clone() --! free-item #pet: probable | any client can call AskForPet with any pet
		copy:SetAttribute("Owner", player.UserId)
		copy.Parent = workspace.Pets --! free-item #pet: probable
		self.Pets[player] = copy
	end
end
function PetService.Client:AskForPet(player, petName)
	self.Server:Give(player, petName) --! free-item #pet: probable
end
function PetService.Client:Rename(player, name)
	local pet = self.Server.Pets[player]
	if pet and typeof(name) == "string" then
		pet.Head.NameTag.Label.Text = name --! unfiltered-text: confirmed | Knit makes every Client method callable by players
	end
end
function PetService.Client:SetMotto(player, motto)
	local now = os.clock()
	if now - (self.Server.LastRename[player] or -math.huge) < 60 then
		return false
	end
	self.Server.LastRename[player] = now
	local ok, result = pcall(function()
		return TextService:FilterStringAsync(motto, player.UserId)
	end)
	if ok then
		self.Server.Pets[player].Head.NameTag.Motto.Text = result:GetNonChatStringForBroadcastAsync() --! unfiltered-text: fine | filtered; no-minute-limit: fine
	end
	return ok
end
return PetService
--@@ StarterPlayer.StarterPlayerScripts.PetController (ModuleScript)
local Knit = require(game.ReplicatedStorage.Packages.Knit)
local PetController = Knit.CreateController({ Name = "PetController" })
function PetController:KnitStart()
	local PetService = Knit.GetService("PetService")
	PetService.PetAdded:Connect(function(pet)
		self:Animate(pet)
	end)
	PetService:AskForPet("Dog")
end
function PetController:Animate(pet)
	local info = TweenInfo.new(1, Enum.EasingStyle.Sine, Enum.EasingDirection.InOut, -1, true)
	game:GetService("TweenService"):Create(pet.PrimaryPart, info, { Transparency = 0.2 }):Play()
end
return PetController
