--@ family: framework
--@ about: A React-like interface with a store, reducers and a networking layer with typed packets.
--@@ ReplicatedStorage.Store (ModuleScript)
local Store = {}
Store.__index = Store
function Store.new(reducer, state)
	return setmetatable({ reducer = reducer, state = state, listeners = {} }, Store)
end
function Store:dispatch(action)
	self.state = self.reducer(self.state, action)
	for _, listener in self.listeners do
		listener(self.state)
	end
end
function Store:getState()
	return self.state
end
function Store:subscribe(listener)
	table.insert(self.listeners, listener)
end
return Store
--@@ ReplicatedStorage.Packets (ModuleScript)
local Packets = {}
local function define(name)
	local remote = script:WaitForChild(name)
	return {
		sendToServer = function(value)
			remote:FireServer(value)
		end,
		onServer = function(callback)
			remote.OnServerEvent:Connect(callback)
		end,
		sendTo = function(player, value)
			remote:FireClient(player, value)
		end,
		onClient = function(callback)
			remote.OnClientEvent:Connect(callback)
		end,
	}
end
Packets.Redeem = define("Redeem")
Packets.Donate = define("Donate")
Packets.State = define("State")
return Packets
--@@ ServerScriptService.Economy (Script)
local Store = require(game.ReplicatedStorage.Store)
local Packets = require(game.ReplicatedStorage.Packets)
local CODES = { WELCOME = 100, SUMMER = 250 }
local used = {}
local function reducer(state, action)
	if action.type == "add" then
		local copy = table.clone(state)
		copy[action.player] = (copy[action.player] or 0) + action.amount
		return copy
	end
	return state
end
local store = Store.new(reducer, {})
Packets.Redeem.onServer(function(player, code)
	local reward = CODES[string.upper(tostring(code))]
	local key = `{player.UserId}/{code}`
	if reward and not used[key] then
		used[key] = true
		store:dispatch({ type = "add", player = player, amount = reward }) --! client-amount: fine | from the list
	end
end)
Packets.Donate.onServer(function(player, amount)
	store:dispatch({ type = "add", player = player, amount = amount }) --! client-amount #donate: confirmed
	player.leaderstats.Donated.Value += amount --! client-amount #donate: confirmed
end)
store:subscribe(function(state)
	for player, coins in state do
		Packets.State.sendTo(player, coins)
	end
end)
--@@ StarterGui.App.Main (LocalScript)
local React = require(game.ReplicatedStorage.Vendor.React)
local Packets = require(game.ReplicatedStorage.Packets)
local e = React.createElement
local function CodeBox(props)
	local text, setText = React.useState("")
	return e("Frame", {}, {
		Box = e("TextBox", {
			Text = text,
			[React.Change.Text] = function(box)
				setText(box.Text)
			end,
		}),
		Go = e("TextButton", {
			Text = "Redeem " .. text, --! unfiltered-text: fine | only on this screen
			[React.Event.Activated] = function()
				Packets.Redeem.sendToServer(text)
			end,
		}),
	})
end
Packets.Donate.sendToServer(10)
Packets.State.onClient(function(coins)
	print("coins", coins, CodeBox)
end)
Packets.Trade.sendToServer(1) --! missing-function #trade: probable | Packets has no Trade, so this line stops the script; failing-line #trade: probable
