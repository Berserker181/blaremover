--@ family: inventory and shop
--@ about: A player market with listings, an auction and developer products.
--@@ ServerScriptService.Market (Script)
local remotes = game.ReplicatedStorage.MarketRemotes
local listings, nextId = {}, 0
local MAX_PRICE = 1_000_000
local function isPrice(value)
	return type(value) == "number" and value == value and value >= 1 and value <= MAX_PRICE and value % 1 == 0
end
remotes.List.OnServerEvent:Connect(function(player, itemName, price)
	local tool = player.Backpack:FindFirstChild(itemName)
	if tool and isPrice(price) then
		nextId += 1
		listings[nextId] = { seller = player, tool = tool, price = price }
		tool.Parent = game.ServerStorage.Market
	end
end)
remotes.Buy.OnServerEvent:Connect(function(player, id)
	local listing = listings[id]
	if not listing or player.leaderstats.Cash.Value < listing.price then
		return
	end
	listings[id] = nil
	player.leaderstats.Cash.Value -= listing.price --! client-amount: fine | was checked when it was listed
	listing.seller.leaderstats.Cash.Value += listing.price --! client-amount: fine
	listing.tool.Parent = player.Backpack --! free-item: fine
end)
remotes.QuickBuy.OnServerEvent:Connect(function(player, product)
	local price = product.Price.Value
	if player.leaderstats.Cash.Value >= price then
		player.leaderstats.Cash.Value -= price --! client-amount #obj: confirmed | the price is read from the thing the player sent
		product.Tool:Clone().Parent = player.Backpack --! free-item #obj: probable
	end
end)
local best = { amount = 0, player = nil }
remotes.Bid.OnServerEvent:Connect(function(player, amount)
	if amount > best.amount and player.leaderstats.Cash.Value >= amount then
		best = { amount = amount, player = player }
		player.leaderstats.Cash.Value -= amount --! client-amount: fine | more than the highest bid, so never negative, and not more than the player has
	end
end)
--@@ ServerScriptService.Robux (Script)
local MarketplaceService = game:GetService("MarketplaceService")
local products = {}
products[90011] = function(player)
	player.leaderstats.Cash.Value += 500
end
MarketplaceService.ProcessReceipt = function(info)
	local player = game.Players:GetPlayerByUserId(info.PlayerId)
	local give = products[info.ProductId]
	if player and give then
		give(player) --! wrong-receipt: fine
		return Enum.ProductPurchaseDecision.PurchaseGranted
	end
	return Enum.ProductPurchaseDecision.NotProcessedYet
end
--@@ ServerScriptService.OldProducts (Script)
local ms = game:GetService("MarketplaceService")
ms.PromptProductPurchaseFinished:Connect(function(id, product, purchased) --! wrong-receipt #old: confirmed
	if purchased then
		local plr = game.Players:GetPlayerByUserId(id)
		local tool = game.ServerStorage.GoldSword:Clone()
		tool.Parent = plr.Backpack --! wrong-receipt #old: confirmed
	end
end)
--@@ StarterGui.Market.Client (LocalScript)
local remotes = game.ReplicatedStorage.MarketRemotes
remotes.List:FireServer("Sword", 50)
remotes.Buy:FireServer(1)
remotes.QuickBuy:FireServer(game.ReplicatedStorage.Products.Bow)
remotes.Bid:FireServer(10)
remotes.Cancel:FireServer(1) --! unheard-remote: confirmed
local cash = game.Players.LocalPlayer.leaderstats.Cash
cash.Changed:Connect(function(value)
	script.Parent.Cash.Text = value
end)
