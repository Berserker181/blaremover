--@ family: types
--@ about: What stands in a type never runs, and a type says what a parameter is. Two modules can know each other's types without loading each other.
--@@ ReplicatedStorage.Round (ModuleScript)
local Round = {}
type Team = typeof(require(script.Parent.Team)) --! load-loop: fine | only the type is asked for
export type Listener = typeof(game:GetService("Players").LocalPlayer.Chatted) --! may-2027: fine | nobody listens
function Round.start(team: Team)
	return team.name
end
function Round.listener(): typeof(game:GetService("Players").LocalPlayer.Chatted)? --! may-2027: fine | nobody listens
	return nil
end
return Round
--@@ ReplicatedStorage.Team (ModuleScript)
local Round = require(script.Parent.Round)
return { name = "Red", start = Round.start }
--@@ ServerScriptService.Equip (Script)
type Amount = number
type Words = string
local remotes = game:GetService("ReplicatedStorage").Remotes
remotes.Equip.OnServerEvent:Connect(function(player: Player, tool: Tool, slot: Amount?)
	workspace.Board.Label.Text = tool --! unfiltered-text: fine | a tool
	workspace.Board.Slot.Text = slot --! unfiltered-text: fine | a number
end)
remotes.Say.OnServerEvent:Connect(function(player: Player, words: Words?)
	workspace.Board.Label.Text = words --! unfiltered-text: confirmed | text that a player typed
end)
remotes.Pick.OnServerEvent:Connect(function(player: Player, words: "Red" | "Blue")
	workspace.Board.Label.Text = words --! unfiltered-text: confirmed | nobody checks the type while the game runs, so a hacker can send any text
end)
remotes.Give.OnServerEvent:Connect(function(player: Player, coins: Amount?)
	player.leaderstats.Coins.Value += coins --! client-amount: confirmed | the player says how many
end)
