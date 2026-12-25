--@ family: inventory and shop
--@ about: Coins, a shop, trading, gear and real purchases.
--@@ ReplicatedStorage.Items (ModuleScript)
return {
	Sword = { price = 200, tool = "Sword" },
	Bow = { price = 350, tool = "Bow" },
	Potion = { price = 20, tool = "Potion" },
}
--@@ ServerScriptService.Shop (Script)
local Items = require(game.ReplicatedStorage.Items)
local remotes = game.ReplicatedStorage.ShopRemotes
local ServerStorage = game:GetService("ServerStorage")

remotes.Buy.OnServerInvoke = function(player, itemName)
	local item = Items[itemName]
	if not item then
		return false, "unknown item"
	end
	local coins = player.leaderstats.Coins
	if coins.Value < item.price then
		return false, "too expensive"
	end
	coins.Value -= item.price --! client-amount: fine | the price is the server's
	ServerStorage.Tools[item.tool]:Clone().Parent = player.Backpack --! free-item: fine | paid
	return true
end

remotes.BuyMany.OnServerEvent:Connect(function(player, itemName, count)
	local item = Items[itemName]
	if not item or type(count) ~= "number" then
		return
	end
	local total = item.price * count
	if player.leaderstats.Coins.Value >= total then
		player.leaderstats.Coins.Value -= total --! client-amount: confirmed | a negative count gives money
	end
end)

remotes.BuyBundle.OnServerEvent:Connect(function(player, itemName, count)
	local item = Items[itemName]
	if not item or type(count) ~= "number" or count ~= count then
		return
	end
	count = math.clamp(math.floor(count), 1, 10)
	local total = item.price * count
	if player.leaderstats.Coins.Value >= total then
		player.leaderstats.Coins.Value -= total --! client-amount: fine | limited to 1 to 10
	end
end)

remotes.Equip.OnServerEvent:Connect(function(player, toolName)
	local tool = ServerStorage.Tools:FindFirstChild(toolName)
	if tool then
		tool:Clone().Parent = player.Backpack --! free-item: confirmed
	end
end)

remotes.Gift.OnServerEvent:Connect(function(player, target, amount)
	if typeof(target) ~= "Instance" or not target:IsA("Player") or typeof(amount) ~= "number" then
		return
	end
	if amount <= 0 or player.leaderstats.Coins.Value < amount then
		return
	end
	player.leaderstats.Coins.Value -= amount --! client-amount: unclear | not more than the player has, but NaN passes both checks
	target.leaderstats.Coins.Value += amount --! client-amount: unclear | the same
end)
--@@ ServerScriptService.Purchases (Script)
local MarketplaceService = game:GetService("MarketplaceService")
local Players = game:GetService("Players")
MarketplaceService.PromptProductPurchaseFinished:Connect(function(userId, productId, bought)
	local player = Players:GetPlayerByUserId(userId)
	if bought and player and productId == 1188211 then
		player.leaderstats.Coins.Value += 1000 --! wrong-receipt #paid: confirmed
	end
end) --! wrong-receipt #paid: confirmed
MarketplaceService.PromptGamePassPurchaseFinished:Connect(function(player, passId, bought)
	if bought and passId == 55512 then
		player:SetAttribute("Vip", true) --! wrong-receipt: unclear | normal for game passes when joining checks ownership too
	end
end)
--@@ ServerScriptService.Receipts (Script)
local MarketplaceService = game:GetService("MarketplaceService")
local Players = game:GetService("Players")
MarketplaceService.ProcessReceipt = function(receipt)
	local player = Players:GetPlayerByUserId(receipt.PlayerId)
	if not player then
		return Enum.ProductPurchaseDecision.NotProcessedYet
	end
	if receipt.ProductId == 1188212 then
		player.leaderstats.Coins.Value += 5000 --! wrong-receipt: fine | the right place
	end
	return Enum.ProductPurchaseDecision.PurchaseGranted
end
--@@ StarterGui.Shop.ShopClient (LocalScript)
local player = game.Players.LocalPlayer
local remotes = game.ReplicatedStorage.ShopRemotes
local coins = player:WaitForChild("leaderstats"):WaitForChild("Coins")
script.Parent.Sword.Activated:Connect(function()
	local ok, why = remotes.Buy:InvokeServer("Sword")
	if not ok then
		script.Parent.Message.Text = why --! unfiltered-text: fine | the server's words, for this player
	end
end)
script.Parent.Hack.Activated:Connect(function()
	coins.Value = coins.Value + 100 --! client-stats: confirmed
end)
remotes.BuyMany:FireServer("Potion", 3)
remotes.BuyBundle:FireServer("Potion", 3)
remotes.Equip:FireServer("Sword")
remotes.Gift:FireServer(player, 5) --! player-sent-twice: unclear | the player is meant here as the one who gets the gift
