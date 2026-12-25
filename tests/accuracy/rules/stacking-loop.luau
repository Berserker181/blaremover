--@@ found
local RunService = game:GetService("RunService")
game.Players.LocalPlayer.CharacterAdded:Connect(function(character)
	RunService.RenderStepped:Connect(function()
		character.Head.Transparency = 0
	end)
end)
--@@ quiet: connection kept
local RunService = game:GetService("RunService")
local connection
game.Players.LocalPlayer.CharacterAdded:Connect(function(character)
	if connection then connection:Disconnect() end
	connection = RunService.RenderStepped:Connect(function()
		character.Head.Transparency = 0
	end)
end)
--@@ quiet: once
local RunService = game:GetService("RunService")
RunService.RenderStepped:Connect(function()
	workspace.Fan.Transparency = 0
end)
