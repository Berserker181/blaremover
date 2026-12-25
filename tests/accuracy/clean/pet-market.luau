--@ family: inventory and shop
--@ about: A careful pet market. The server decides everything, so nothing here is a problem.
--@@ ServerStorage.Catalog (ModuleScript)
return {
	Dog = { price = 50, model = "Dog" },
	Cat = { price = 80, model = "Cat" },
}
--@@ ServerStorage.Wallet (ModuleScript)
local Wallet = {}
Wallet.__index = Wallet
function Wallet.new(player)
	return setmetatable({ player = player, coins = 0 }, Wallet)
end
function Wallet:canPay(price)
	return self.coins >= price
end
function Wallet:pay(price)
	assert(self:canPay(price), "not enough coins")
	self.coins -= price
	self.player:SetAttribute("Coins", self.coins)
end
function Wallet:earn(amount)
	self.coins += amount
	self.player:SetAttribute("Coins", self.coins)
end
return Wallet
--@@ ServerStorage.Store (ModuleScript)
local DataStoreService = game:GetService("DataStoreService")
local store = DataStoreService:GetDataStore("Pets")
local Store = {}
function Store.load(player)
	for _ = 1, 3 do
		local ok, data = pcall(store.GetAsync, store, player.UserId)
		if ok then
			return true, data
		end
		task.wait(2)
	end
	return false
end
function Store.save(player, data)
	local ok, problem = pcall(store.SetAsync, store, player.UserId, data)
	if not ok then
		warn("Could not save", player.Name, problem)
	end
	return ok
end
return Store
--@@ ServerScriptService.Market (Script)
local Players = game:GetService("Players")
local Catalog = require(game.ServerStorage.Catalog)
local Wallet = require(game.ServerStorage.Wallet)
local Store = require(game.ServerStorage.Store)
local remotes = game.ReplicatedStorage.MarketRemotes
local wallets = {}
Players.PlayerAdded:Connect(function(player)
	local ok, data = Store.load(player)
	if not ok then
		player:Kick("Your pets could not be loaded. Please join again.")
		return
	end
	local wallet = Wallet.new(player)
	wallet:earn(data and data.coins or 100)
	wallets[player] = wallet
end)
local function leave(player)
	local wallet = wallets[player]
	if wallet then
		wallets[player] = nil
		Store.save(player, { coins = wallet.coins })
	end
end
Players.PlayerRemoving:Connect(leave)
game:BindToClose(function()
	for _, player in Players:GetPlayers() do
		task.spawn(leave, player)
	end
	task.wait(3)
end)
remotes.Buy.OnServerEvent:Connect(function(player, name)
	local info = type(name) == "string" and Catalog[name]
	local wallet = wallets[player]
	if not info or not wallet or not wallet:canPay(info.price) then
		return
	end
	wallet:pay(info.price)
	game.ServerStorage.Pets[info.model]:Clone().Parent = player.Backpack
end)
--@@ StarterGui.Market.Client (LocalScript)
local player = game:GetService("Players").LocalPlayer
local remotes = game:GetService("ReplicatedStorage"):WaitForChild("MarketRemotes")
for _, button in script.Parent.List:GetChildren() do
	if button:IsA("TextButton") then
		button.Activated:Connect(function()
			remotes.Buy:FireServer(button.Name)
		end)
	end
end
player:GetAttributeChangedSignal("Coins"):Connect(function()
	script.Parent.Coins.Text = tostring(player:GetAttribute("Coins"))
end)
