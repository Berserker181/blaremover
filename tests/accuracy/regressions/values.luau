--@ family: inventory and shop
--@ about: Lines that fail because of what a value is after all that happened before it.
--@@ ServerScriptService.Shop.Prices (Script)
local ITEMS = {
	Sword = { Price = 100, Name = "Sword" },
	Bow = { Price = 250 },
}
local bonus = 1.5
local sword = ITEMS.Sword.Price * bonus --! failing-line: fine
print("costs " .. ITEMS.Bow.Name) --! failing-line: confirmed | a bow has no name
print("costs " .. ITEMS.Sword.Name, sword) --! failing-line: fine
--@@ ServerScriptService.Shop.Buttons (Script)
local function button(text, color, whenClicked)
	local one = Instance.new("TextButton")
	one.Text = text
	one.BackgroundColor3 = color or Color3.new(1, 1, 1)
	if whenClicked then
		one.MouseButton1Click:Connect(whenClicked) --! failing-line: confirmed | every call gives a number here
	end
	return one
end
button("Sell all", Color3.new(1, 0, 0), 16)
button("Sell", nil, 13)
--@@ ServerScriptService.Shop.Totals (Script)
local function findBest(list)
	for _, item in list do
		if item.Value > 10 then
			print("best", item.Name)
		end
	end
end
local best = findBest(workspace.Items:GetChildren())
print(best.Name) --! failing-line: confirmed | the function only prints it
--@@ ServerScriptService.Shop.Packs (Script)
local packs = {}
game.ReplicatedStorage.Open.OnServerEvent:Connect(function(player)
	print(packs[player].Items) --! failing-line: confirmed | nothing ever puts a pack into the list
end)
local filled = {}
game.Players.PlayerAdded:Connect(function(player)
	filled[player] = { Items = {} }
end)
game.ReplicatedStorage.Look.OnServerEvent:Connect(function(player)
	print(filled[player].Items) --! failing-line: fine
end)
