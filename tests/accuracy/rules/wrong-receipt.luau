--@@ found
game:GetService("MarketplaceService").PromptProductPurchaseFinished:Connect(function(id, product, bought)
	local player = game.Players:GetPlayerByUserId(id)
	if bought then
		player.leaderstats.Coins.Value += 100
	end
end)
--@@ quiet: receipt
game:GetService("MarketplaceService").ProcessReceipt = function(info)
	local player = game.Players:GetPlayerByUserId(info.PlayerId)
	if not player then return Enum.ProductPurchaseDecision.NotProcessedYet end
	player.leaderstats.Coins.Value += 100
	return Enum.ProductPurchaseDecision.PurchaseGranted
end
--@@ quiet: nothing given
game:GetService("MarketplaceService").PromptProductPurchaseFinished:Connect(function(id, product, bought)
	print(id, product, bought)
end)
