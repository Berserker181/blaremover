--@ family: inventory and shop
--@ about: Checks that sit in small functions of their own.
--@@ ServerScriptService.Market (Script)
local remotes = game.ReplicatedStorage.Remotes
local function isPrice(value)
	return type(value) == "number" and value == value and value >= 1 and value <= 1000
end
local function isNumber(value)
	return type(value) == "number"
end
remotes.Tip.OnServerEvent:Connect(function(player, price)
	if not isPrice(price) then
		return
	end
	player.leaderstats.Coins.Value += price --! client-amount: fine | between 1 and 1000
end)
remotes.Give.OnServerEvent:Connect(function(player, amount)
	if not isNumber(amount) then
		return
	end
	player.leaderstats.Coins.Value += amount --! client-amount: confirmed | any number
end)
