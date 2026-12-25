--@ family: event-driven
--@ about: A check counts only if it is on every path to the place, for the same variable with the same value.
--@@ ServerScriptService.OnePath (Script)
game.ReplicatedStorage.OnePath.OnServerEvent:Connect(function(player, amount)
	if player:GetAttribute("Vip") then
		if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
			return
		end
	end
	player.leaderstats.Coins.Value += amount --! client-amount: confirmed | only checked for some players
end)
--@@ ServerScriptService.OtherBranch (Script)
game.ReplicatedStorage.OtherBranch.OnServerEvent:Connect(function(player, amount)
	if #workspace:GetChildren() > 3 then
		print(1)
	else
		if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
			return
		end
	end
	player.leaderstats.Coins.Value += amount --! client-amount: confirmed | only checked in the other branch
end)
--@@ ServerScriptService.TooLate (Script)
game.ReplicatedStorage.TooLate.OnServerEvent:Connect(function(player, amount)
	player.leaderstats.Coins.Value += amount --! client-amount: confirmed | the check comes after it
	if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
		return
	end
end)
--@@ ServerScriptService.NeverRuns (Script)
game.ReplicatedStorage.NeverRuns.OnServerEvent:Connect(function(player, amount)
	if false then
		if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
			return
		end
	end
	player.leaderstats.Coins.Value += amount --! client-amount: confirmed | the check never runs
end)
--@@ ServerScriptService.OnlyPrints (Script)
game.ReplicatedStorage.OnlyPrints.OnServerEvent:Connect(function(player, amount)
	if amount < 1 or amount > 10 then
		print("odd amount")
	end
	player.leaderstats.Coins.Value += amount --! client-amount: confirmed | it goes on whatever the answer is
end)
--@@ ServerScriptService.SkippedInLoop (Script)
game.ReplicatedStorage.SkippedInLoop.OnServerEvent:Connect(function(player, amount)
	for _, rule in workspace.Rules:GetChildren() do
		if amount < 1 or amount > rule.Value then
			return
		end
	end
	player.leaderstats.Coins.Value += amount --! client-amount: confirmed | without rules nothing is checked
end)
--@@ ServerScriptService.LeavesEarly (Script)
game.ReplicatedStorage.LeavesEarly.OnServerEvent:Connect(function(player, amount)
	while true do
		if player:GetAttribute("Vip") then
			break
		end
		if amount < 1 or amount > 10 then
			return
		end
		task.wait()
	end
	player.leaderstats.Coins.Value += amount --! client-amount: confirmed | "break" goes past the check
end)
--@@ ServerScriptService.Checked (Script)
game.ReplicatedStorage.Checked.OnServerEvent:Connect(function(player, amount)
	if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
		return
	end
	player.leaderstats.Coins.Value += amount --! client-amount: fine | checked on the only path
end)
--@@ ServerScriptService.Shadow (Script)
game.ReplicatedStorage.Shadow.OnServerEvent:Connect(function(player, amount)
	do
		local amount = 5
		player.leaderstats.Coins.Value += amount --! client-amount: fine | another variable
	end
end)
--@@ ServerScriptService.Replaced (Script)
game.ReplicatedStorage.Replaced.OnServerEvent:Connect(function(player, amount)
	amount = 5
	player.leaderstats.Coins.Value += amount --! client-amount: fine | the server decides
end)
--@@ ServerScriptService.ReplacedCopy (Script)
game.ReplicatedStorage.ReplacedCopy.OnServerEvent:Connect(function(player, amount)
	local n = amount
	n = 5
	player.leaderstats.Coins.Value += n --! client-amount: fine | the server decides
end)
--@@ ServerScriptService.Clamped (Script)
game.ReplicatedStorage.Clamped.OnServerEvent:Connect(function(player, amount)
	if typeof(amount) ~= "number" or amount ~= amount then return end
	amount = math.clamp(amount, 1, 10)
	player.leaderstats.Coins.Value += amount --! client-amount: fine | it is in range now
end)
--@@ ServerScriptService.Rounded (Script)
game.ReplicatedStorage.Rounded.OnServerEvent:Connect(function(player, amount)
	if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
		return
	end
	amount = math.floor(amount)
	player.leaderstats.Coins.Value += amount --! client-amount: fine | made of the checked value
end)
--@@ ServerScriptService.Copied (Script)
game.ReplicatedStorage.Copied.OnServerEvent:Connect(function(player, amount)
	if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
		return
	end
	local gift = amount * 2
	player.leaderstats.Coins.Value += gift --! client-amount: fine | made of the checked value
end)
--@@ ServerScriptService.Inside (Script)
game.ReplicatedStorage.Inside.OnServerEvent:Connect(function(player, amount)
	if amount > 0 and amount < 10 then
		player.leaderstats.Coins.Value += amount --! client-amount: fine | only runs after a yes
	end
end)
--@@ ServerScriptService.NamedAnswer (Script)
game.ReplicatedStorage.NamedAnswer.OnServerEvent:Connect(function(player, amount)
	local good = amount > 0 and amount < 10
	if not good then
		return
	end
	player.leaderstats.Coins.Value += amount --! client-amount: fine | the name stands for the check
end)
--@@ ServerScriptService.NamedAnswers (Script)
game.ReplicatedStorage.NamedAnswers.OnServerEvent:Connect(function(player, amount)
	local isNumber = typeof(amount) == "number"
	local isSmall = isNumber and amount > 0 and amount < 10
	if player and isSmall then
		player.leaderstats.Coins.Value += amount --! client-amount: fine | the name stands for the check
	end
end)
--@@ ServerScriptService.Asserted (Script)
game.ReplicatedStorage.Asserted.OnServerEvent:Connect(function(player, amount)
	assert(amount > 0 and amount < 10, "odd amount")
	player.leaderstats.Coins.Value += amount --! client-amount: fine | it stops otherwise
end)
--@@ ServerScriptService.EachBranch (Script)
game.ReplicatedStorage.EachBranch.OnServerEvent:Connect(function(player, amount)
	if player:GetAttribute("Vip") then
		if amount < 1 or amount > 20 then return end
	else
		if amount < 1 or amount > 10 then return end
	end
	player.leaderstats.Coins.Value += amount --! client-amount: fine | each branch has its own check
end)
--@@ ServerScriptService.OneCorrects (Script)
game.ReplicatedStorage.OneCorrects.OnServerEvent:Connect(function(player, amount)
	if amount < 1 or amount > 10 then
		amount = 1
	end
	player.leaderstats.Coins.Value += amount --! client-amount: fine | checked or replaced
end)
--@@ ServerScriptService.Later (Script)
game.ReplicatedStorage.Later.OnServerEvent:Connect(function(player, amount)
	if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
		return
	end
	task.delay(1, function()
		player.leaderstats.Coins.Value += amount --! client-amount: fine | checked before
	end)
end)
--@@ ServerScriptService.LoopAfter (Script)
game.ReplicatedStorage.LoopAfter.OnServerEvent:Connect(function(player, amount)
	if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
		return
	end
	for _ = 1, 3 do
		player.leaderstats.Coins.Value += amount --! client-amount: fine | checked before
		task.wait(1)
	end
end)
--@@ ServerScriptService.InLoop (Script)
game.ReplicatedStorage.InLoop.OnServerEvent:Connect(function(player, amount)
	while amount > 0 and amount < 10 do
		player.leaderstats.Coins.Value += amount --! client-amount: fine | asked before each round
		amount += 1
	end
end)
--@@ ServerScriptService.Protected (Script)
game.ReplicatedStorage.Protected.OnServerEvent:Connect(function(player, amount)
	local good = pcall(function()
		assert(amount > 0 and amount < 10)
	end)
	if not good then
		return
	end
	player.leaderstats.Coins.Value += amount --! client-amount: fine | it only gets here without an error
end)
--@@ ServerScriptService.InTheValue (Script)
game.ReplicatedStorage.InTheValue.OnServerEvent:Connect(function(player, amount)
	player.leaderstats.Coins.Value += if amount > 0 and amount < 10 then amount else 0 --! client-amount: fine | checked in the same line
end)
--@@ ServerScriptService.Helper (Script)
local function isSmall(value)
	return type(value) == "number" and value > 0 and value < 10
end
game.ReplicatedStorage.Helper.OnServerEvent:Connect(function(player, amount)
	if not isSmall(amount) then
		return
	end
	player.leaderstats.Coins.Value += amount --! client-amount: fine | the helper checks it
end)
--@@ ServerScriptService.HelperOnePath (Script)
local function isSmall(value)
	return type(value) == "number" and value > 0 and value < 10
end
game.ReplicatedStorage.HelperOnePath.OnServerEvent:Connect(function(player, amount)
	if player:GetAttribute("Vip") and not isSmall(amount) then
		return
	end
	player.leaderstats.Coins.Value += amount --! client-amount: confirmed | the helper is only asked for some players
end)
--@@ ServerScriptService.Bank (ModuleScript)
local Bank = {}
function Bank.add(player, amount)
	if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
		return
	end
	player.leaderstats.Coins.Value += amount --! client-amount: fine
end
function Bank.gift(player, amount)
	if player:GetAttribute("Vip") then
		if amount < 1 or amount > 10 then
			return
		end
	end
	player.leaderstats.Coins.Value += amount --! client-amount #gift: confirmed | only checked for some players
end
return Bank
--@@ ServerScriptService.UsesBank (Script)
local Bank = require(script.Parent.Bank)
game.ReplicatedStorage.UsesBank.OnServerEvent:Connect(function(player, amount)
	Bank.add(player, amount) --! client-amount: fine
end)
game.ReplicatedStorage.UsesGift.OnServerEvent:Connect(function(player, amount)
	Bank.gift(player, amount) --! client-amount #gift: confirmed
end)
--@@ ServerScriptService.Delete (Script)
game.ReplicatedStorage.Delete.OnServerEvent:Connect(function(player, model)
	local plot = workspace.Plots[player.Name]
	if player:GetAttribute("Builder") then
		if not model:IsDescendantOf(plot) then
			return
		end
	end
	model:Destroy() --! client-delete: confirmed | nobody asks whose it is for other players
end)
game.ReplicatedStorage.DeleteOwn.OnServerEvent:Connect(function(player, model)
	local plot = workspace.Plots[player.Name]
	if not model:IsDescendantOf(plot) then
		return
	end
	model:Destroy() --! client-delete: fine
end)
--@@ ServerScriptService.Prices (ModuleScript)
local Prices = {}
Prices.List = { { id = "sword", price = 5, growth = 2 } }
function Prices.find(id)
	for _, item in Prices.List do
		if item.id == id then
			return item
		end
	end
	return nil
end
function Prices.cost(id, level)
	local item = Prices.find(id)
	if not item then
		return math.huge
	end
	return item.price * item.growth ^ level
end
return Prices
--@@ ServerScriptService.BuysByName (Script)
local Prices = require(script.Parent.Prices)
local levels = {}
game.ReplicatedStorage.BuysByName.OnServerEvent:Connect(function(player, id)
	local item = Prices.find(id)
	if not item then
		return
	end
	local level = levels[id] or 0
	local cost = Prices.cost(id, level)
	player.leaderstats.Coins.Value -= cost --! client-amount: fine | the id is only used to look up the price
	levels[id] = level + 1
end)
--@@ ServerScriptService.SwitchedOff (Script)
local strict = false
game.ReplicatedStorage.SwitchedOff.OnServerEvent:Connect(function(player, amount)
	if strict then
		if amount < 1 or amount > 10 then
			return
		end
	end
	player.leaderstats.Coins.Value += amount --! client-amount: confirmed | the check is switched off
end)
--@@ ServerScriptService.SwitchedOn (Script)
local strict = true
game.ReplicatedStorage.SwitchedOn.OnServerEvent:Connect(function(player, amount)
	if strict then
		if type(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then
			return
		end
	end
	player.leaderstats.Coins.Value += amount --! client-amount: fine
end)
