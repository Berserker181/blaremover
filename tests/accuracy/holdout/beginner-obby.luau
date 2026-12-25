--@ family: beginner
--@ about: A first obby. Scripts sit inside parts, everything is a global, and old habits from videos.
--@@ Workspace.Lava.KillScript (Script)
function onTouch(part)
	local h = part.Parent:findFirstChild("Humanoid")
	if h ~= nil then
		h.Health = 0
	end
end
script.Parent.Touched:connect(onTouch)
--@@ Workspace.Checkpoint1.Script (Script)
local db = {}
script.Parent.Touched:Connect(function(hit)
	local plr = game.Players:GetPlayerFromCharacter(hit.Parent)
	if plr and not db[plr] then
		db[plr] = true
		plr.leaderstats.Stage.Value = 1 --! client-amount: fine | the server gives the amount
		wait(1)
		db[plr] = nil
	end
end)
--@@ ServerScriptService.Leaderboard (Script)
local ds = game:GetService("DataStoreService"):GetDataStore("Stages")
game.Players.PlayerAdded:Connect(function(plr)
	local ls = Instance.new("Folder", plr)
	ls.Name = "leaderstats"
	local stage = Instance.new("IntValue", ls)
	stage.Name = "Stage"
	stage.Value = ds:GetAsync(plr.UserId) or 0 --! unprotected-save: confirmed
end)
game.Players.PlayerRemoving:Connect(function(plr) --! no-shutdown-save #end: confirmed
	ds:SetAsync(plr.UserId, plr.leaderstats.Stage.Value) --! unprotected-save: confirmed; no-shutdown-save #end: confirmed
end)
--@@ Workspace.Spinner.Spin (Script)
while true do
	script.Parent.CFrame = script.Parent.CFrame * CFrame.Angles(0, 0.05, 0)
	wait() --! freezing-loop: fine | it waits
end
--@@ Workspace.ColorPart.Rainbow (Script)
local p = script.Parent
while true do --! freezing-loop: confirmed
	p.BrickColor = BrickColor.Random()
	p.Transparency = math.random()
end
--@@ StarterGui.SkipStage.LocalScript (LocalScript)
local plr = game.Players.LocalPlayer
script.Parent.MouseButton1Click:Connect(function()
	plr.leaderstats.Stage.Value = plr.leaderstats.Stage.Value + 1 --! client-stats: confirmed
end)
