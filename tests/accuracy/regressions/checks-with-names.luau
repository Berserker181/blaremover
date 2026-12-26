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
local packs = {}
local trash = { items = {} }
function trash:has(item)
	return self.items[item] ~= nil
end
remotes.Trash.OnServerEvent:Connect(function(player, item)
	if packs[player]:has(item) then
		item:Destroy() --! client-delete: fine | only what is in the player's own backpack
	end
end)
remotes.Sweep.OnServerEvent:Connect(function(player, item)
	if trash:has(item) then
		item:Destroy() --! client-delete: unclear | anybody can remove what lies on the list
	end
end)
remotes.Burn.OnServerEvent:Connect(function(player, item)
	print(packs[player]:has(item))
	item:Destroy() --! client-delete: confirmed | the answer is not used
end)
game.Players.PlayerAdded:Connect(function(player)
	packs[player] = setmetatable({ items = {} }, { __index = trash })
end)
