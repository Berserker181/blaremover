--@ family: admin tools
--@ about: Commands in modules that a loader runs for whoever typed them. Written after changes to learn.rs that no test noticed.
--@@ ServerScriptService.Commands (Script)
local Players = game:GetService("Players")
local remotes = game.ReplicatedStorage.CommandRemotes
local ADMINS = { [1] = true }
local commands = {}
for _, module in script:GetChildren() do
	commands[module.Name] = require(module)
end
local function isAdmin(player)
	return ADMINS[player.UserId] == true
end
remotes.Run.OnServerEvent:Connect(function(player, name, ...)
	local command = commands[name]
	if not command then
		return
	end
	if command.AdminOnly and not isAdmin(player) then
		return
	end
	command.Run(player, ...)
end)
--@@ ServerScriptService.Commands.Kick (ModuleScript)
return {
	AdminOnly = true,
	Run = function(player, target)
		target:Kick("An admin removed you.") --! client-kick: fine | only for admins
	end,
}
--@@ ServerScriptService.Commands.VoteKick (ModuleScript)
return {
	Run = function(player, target)
		target:Kick("You were voted out.") --! client-kick: confirmed | forgot AdminOnly, so anybody can do it
	end,
}
--@@ ServerScriptService.Commands.Coins (ModuleScript)
return {
	Run = function(player, amount)
		player.leaderstats.Coins.Value += amount --! client-amount: confirmed | anybody can take coins
	end,
}
--@@ ServerScriptService.Commands.Give (ModuleScript)
return {
	AdminOnly = true,
	Run = function(player, target, amount)
		target.leaderstats.Coins.Value += amount --! client-amount: fine | only for admins
	end,
}
