--@ family: admin tools
--@ about: A field called Text is only a label's text if the table describes a label. Found in Adonis and Cmdr.
--@@ ReplicatedStorage.Command (ModuleScript)
local Command = {}
Command.__index = Command
function Command.new(options)
	return setmetatable({ RawText = options.Text, Executor = options.Executor }, Command)
end
return Command
--@@ ServerScriptService.Commands (Script)
local Command = require(game.ReplicatedStorage.Command)
local remotes = game.ReplicatedStorage.AdminRemotes
local service = require(game.ServerStorage.Service)
local admins = { [1] = true }
remotes.Run.OnServerEvent:Connect(function(player, text)
	local command = Command.new({
		Text = text, --! unfiltered-text: fine | what the command is made of, not a label
		Executor = player,
	})
	print(command)
end)
remotes.Select.OnServerInvoke = function(player, selection)
	if not admins[player.UserId] then
		return
	end
	local list = {
		{ Text = `Specified: "{selection}"` }, --! unfiltered-text: fine | a list for the admin who typed it
	}
	for _, other in service.GetPlayers(player, selection) do
		table.insert(list, { Text = `[{other.UserId}] {other.Name}` }) --! unfiltered-text: fine | names of players
	end
	return list
end
--@@ ServerScriptService.Signs (Script)
local Fusion = require(game.ReplicatedStorage.Fusion)
local Roact = require(game.ReplicatedStorage.Roact)
local Shared = require(game.ReplicatedStorage.Shared)
local remotes = game.ReplicatedStorage.AdminRemotes
local New = Fusion.New
remotes.SignA.OnServerEvent:Connect(function(player, text)
	New "TextLabel" {
		Text = text, --! unfiltered-text: confirmed
	}
end)
remotes.SignB.OnServerEvent:Connect(function(player, text)
	Roact.mount(Roact.createElement("TextLabel", {
		Text = text, --! unfiltered-text: confirmed
	}), workspace.SignB)
end)
remotes.SignC.OnServerEvent:Connect(function(player, text)
	Shared.make({
		Text = text, --! unfiltered-text: confirmed
		TextColor3 = Color3.new(1, 1, 1),
		Parent = workspace.SignC.Gui,
	})
end)
remotes.SignD.OnServerEvent:Connect(function(player, text)
	Shared.TextLabel({ Text = text }) --! unfiltered-text: confirmed
end)
