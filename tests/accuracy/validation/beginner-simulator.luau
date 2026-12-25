--@ family: beginner
--@ about: A clicking simulator by somebody new: long scripts, everything sent from the button.
--@@ StarterGui.ScreenGui.Click.LocalScript (LocalScript)
local clicks = 0
script.Parent.MouseButton1Down:Connect(function()
	clicks = clicks + 1
	script.Parent.Text = "Clicks: " .. clicks
	game.ReplicatedStorage.AddClicks:FireServer(clicks)
end)
script.Parent.Parent.Rebirth.MouseButton1Down:Connect(function()
	game.ReplicatedStorage.Rebirth:FireServer(game.Players.LocalPlayer) --! player-sent-twice: unclear | sent twice, but the server reads nothing else
end)
script.Parent.Parent.Settings.MouseButton1Down:Connect(function()
	game.ReplicatedStorage.OpenSettngs:FireServer() --! unheard-remote: confirmed
end)
--@@ ServerScriptService.ClickServer (Script)
game.ReplicatedStorage.AddClicks.OnServerEvent:Connect(function(plr, amount)
	plr.leaderstats.Clicks.Value = plr.leaderstats.Clicks.Value + amount --! client-amount: confirmed
end)
game.ReplicatedStorage.Rebirth.OnServerEvent:Connect(function(plr)
	if plr.leaderstats.Clicks.Value >= 1000 then
		plr.leaderstats.Clicks.Value = 0 --! client-amount: fine
		plr.leaderstats.Rebirths.Value = plr.leaderstats.Rebirths.Value + 1 --! client-amount: fine
	end
end)
game.ReplicatedStorage.OpenSettings.OnServerEvent:Connect(function(plr)
	print(plr.Name .. " opened the settings")
end)
--@@ ServerScriptService.Stats (Script)
local DSS = game:GetService("DataStoreService")
local store = DSS:GetDataStore("Clicks1")
game.Players.PlayerAdded:Connect(function(plr)
	local folder = Instance.new("Folder")
	folder.Name = "leaderstats"
	folder.Parent = plr
	for i, name in ipairs({ "Clicks", "Rebirths" }) do
		local v = Instance.new("IntValue")
		v.Name = name
		v.Parent = folder
		local ok, err = pcall(function()
			v.Value = store:GetAsync(plr.UserId .. name) or 0
		end)
		if not ok then --! ignored-load-error: probable | prints the error, but goes on from zero and saves that later
			warn(err)
		end
	end
	while true do --! freezing-loop: fine
		wait(60)
		for i, v in pairs(folder:GetChildren()) do
			pcall(function()
				store:SetAsync(plr.UserId .. v.Name, v.Value) --! unprotected-save: fine
			end)
		end
	end
end)
--@@ Workspace.Shop.Sword.Script (Script)
script.Parent.ClickDetector.MouseClick:Connect(function(plr)
	if plr.leaderstats.Clicks.Value >= 50 then
		plr.leaderstats.Clicks.Value = plr.leaderstats.Clicks.Value - 50 --! client-amount: fine
		game.ServerStorage.Sword:Clone().Parent = plr.Backpack --! free-item: fine
	end
end)
--@@ Workspace.Fire.Script (Script)
local running = true
while running do --! freezing-loop: confirmed | nothing changes running, and nothing waits
	script.Parent.Size = script.Parent.Size * 1.001
end
