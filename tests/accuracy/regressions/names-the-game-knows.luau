--@ family: inventory and shop
--@ about: A text that has to be a name that the game knows is no longer the player's own text, also if a function says so. Found in Barish Bash, Paintball Insanity and Survivor Core.
--@@ ServerStorage.Catalog (ModuleScript)
local Catalog = {}
local ITEMS = { Sword = { price = 5 }, Shield = { price = 7 } }
local maps = { "Forest", "Desert" }
function Catalog.get(id)
	return ITEMS[id]
end
function Catalog.isMap(name): boolean
	return typeof(name) == "string" and table.find(maps, name) ~= nil
end
function Catalog.isDrill(name)
	for _, drill in ipairs(maps) do
		if drill == name then
			return true
		end
	end
	return false
end
function Catalog.owns(data, id)
	if not data then
		return false
	end
	return data.items[id] == true
end
function Catalog.canUse(data, id)
	if not Catalog.owns(data, id) then
		return false, "You don't own it"
	end
	return true
end
function Catalog.asMode(value)
	if value == "easy" or value == "hard" then
		return value
	end
	return nil
end
function Catalog.isShort(name)
	return typeof(name) == "string" and #name < 20
end
function Catalog.isNew(name)
	return ITEMS[name] == nil
end
function Catalog.isMapOrShort(name)
	return table.find(maps, name) ~= nil or #name < 20
end
function Catalog.equip(player, id)
	if not ITEMS[id] then
		return false, "unknown item"
	end
	player:SetAttribute("Equipped", id)
	return true, "equipped"
end
function Catalog.weigh(id)
	print(id)
	return "heavy", 5
end
function Catalog.tidy(id)
	return true, string.upper(id)
end
function Catalog.words(id)
	local all = {}
	table.insert(all, id)
	return all
end
function Catalog.wear(player, data, id)
	if not Catalog.owns(data, id) then
		return
	end
	workspace.Sign.Gui.Label.Text = id
end
function Catalog.write(player, id)
	workspace.Sign.Gui.Label.Text = id
end
return Catalog
--@@ ServerScriptService.Main (Script)
local Catalog = require(game.ServerStorage.Catalog)
local Unread = require(game.ServerStorage.Packages.Unread)
local remotes = game.ReplicatedStorage.CatalogRemotes
local options = { "Red", "Blue" }
local dataOf = {}
game.Players.PlayerAdded:Connect(function(player)
	dataOf[player] = { items = { Sword = true }, Badges = { Winner = true }, Title = "" }
end)
local function show(words)
	workspace.Sign.Gui.Label.Text = words
end
local function isOption(name)
	return table.find(options, name) ~= nil
end
remotes.List.OnServerEvent:Connect(function(player, name)
	if table.find(options, name) then
		show(name) --! unfiltered-text: fine | Red or Blue
	end
	show(name) --! unfiltered-text: confirmed | after the "if" it can be anything
end)
remotes.OwnFunction.OnServerEvent:Connect(function(player, action, name)
	if action ~= "Vote" or not isOption(name) then
		return
	end
	player:SetAttribute("Vote", name)
	show(name) --! unfiltered-text: fine | isOption looks into the list
end)
remotes.TwoWays.OnServerEvent:Connect(function(player, name)
	local data = dataOf[player]
	if data and typeof(name) == "string" and (name == "" or data.Badges[name] == true) then
		data.Title = name
		show(name) --! unfiltered-text: fine | nothing, or the name of a badge
	end
end)
remotes.Map.OnServerEvent:Connect(function(player, name)
	if not Catalog.isMap(name) then return end
	show(name) --! unfiltered-text: fine | another script looks into the list
end)
remotes.Drill.OnServerEvent:Connect(function(player, name)
	if name ~= nil and not Catalog.isDrill(name) then return end
	show(name) --! unfiltered-text: fine | nothing, or one of the drills
end)
remotes.Item.OnServerEvent:Connect(function(player, id)
	local item = Catalog.get(id)
	if not item then
		return
	end
	show(id) --! unfiltered-text: fine | there is an item with this name
end)
remotes.ItemElse.OnServerEvent:Connect(function(player, id)
	local item = if typeof(id) == "string" then Catalog.get(id) else nil
	if not item or item.price > 100 then
		return
	end
	local itemId = id :: string
	show(itemId) --! unfiltered-text: fine | the same with another name
end)
remotes.Use.OnServerEvent:Connect(function(player, id)
	local ok, reason = Catalog.canUse(dataOf[player], id)
	if not ok then
		show(reason)
		return
	end
	show(id) --! unfiltered-text: fine | canUse asks owns
end)
remotes.Wear.OnServerEvent:Connect(function(player, id)
	Catalog.wear(player, dataOf[player], id) --! unfiltered-text: fine | wear asks before it shows anything
end)
remotes.Write.OnServerEvent:Connect(function(player, id)
	Catalog.write(player, id) --! unfiltered-text: confirmed | write asks nobody
end)
remotes.Mode.OnServerEvent:Connect(function(player, mode)
	show(Catalog.asMode(mode) or "easy") --! unfiltered-text: fine | only easy or hard come back
end)
remotes.Flag.OnServerEvent:Connect(function(player, name)
	local isKnown = false
	for _, option in options do
		if option == name then
			isKnown = true
			break
		end
	end
	if not isKnown then
		return
	end
	show(name) --! unfiltered-text: fine | the loop found it
end)
remotes.Field.OnServerEvent:Connect(function(player, request)
	if not Catalog.isMap(request.map) then
		return
	end
	show(request.map) --! unfiltered-text: fine | one of the maps
	show(request.note) --! unfiltered-text: confirmed | nobody looked at the note
end)
remotes.Later.OnServerEvent:Connect(function(player, name)
	if not isOption(name) then
		return
	end
	task.delay(1, function()
		show(name) --! unfiltered-text: fine | asked before
	end)
end)
remotes.Equip.OnServerEvent:Connect(function(player, id: string)
	local ok, reason = Catalog.equip(player, id)
	show(reason) --! unfiltered-text: fine | only what equip says
	show(Catalog.weigh(id)) --! unfiltered-text: fine | weigh says how heavy it is
	show(Unread.getTitle(id)) --! unfiltered-text: fine | the title of the item
end)
remotes.Tidy.OnServerEvent:Connect(function(player, message: string)
	local ok, words = Catalog.tidy(message)
	show(words) --! unfiltered-text: confirmed | the second result is the text
end)
remotes.Words.OnServerEvent:Connect(function(player, message: string)
	for _, word in Catalog.words(message) do
		show(word) --! unfiltered-text: confirmed | the text comes back in a list
	end
end)
remotes.Rewrite.OnServerEvent:Connect(function(player, message: string)
	show(Unread.format(message)) --! unfiltered-text: confirmed | nobody knows what it does
end)
remotes.Short.OnServerEvent:Connect(function(player, name)
	if not Catalog.isShort(name) then return end
	show(name) --! unfiltered-text: confirmed | short, but any text
end)
remotes.New.OnServerEvent:Connect(function(player, name)
	if not Catalog.isNew(name) then return end
	show(name) --! unfiltered-text: confirmed | everything but the names that the game knows
end)
remotes.Half.OnServerEvent:Connect(function(player, name)
	if not Catalog.isMapOrShort(name) then return end
	show(name) --! unfiltered-text: confirmed | one way in is enough
end)
remotes.Refused.OnServerEvent:Connect(function(player, name)
	if isOption(name) then return end
	show(name) --! unfiltered-text: confirmed | anything but the options
end)
remotes.Other.OnServerEvent:Connect(function(player, name, note)
	if not isOption(name) then return end
	show(note) --! unfiltered-text: confirmed | only the name was looked up
	show(name .. ": " .. note) --! unfiltered-text: confirmed | half of it is any text
end)
remotes.Again.OnServerEvent:Connect(function(player, name, note)
	if not isOption(name) then return end
	name = note
	show(name) --! unfiltered-text: confirmed | another text since
end)
remotes.NotAsked.OnServerEvent:Connect(function(player, name)
	if isOption(name) then
		print("an option")
	end
	show(name) --! unfiltered-text: confirmed | the answer changes nothing
end)
remotes.TheirList.OnServerEvent:Connect(function(player, name, list)
	if not table.find(list, name) then return end
	show(name) --! unfiltered-text: confirmed | the player sent the list too
end)
remotes.Same.OnServerEvent:Connect(function(player, name, again)
	if name ~= again then return end
	show(name) --! unfiltered-text: confirmed | typed twice
end)
remotes.Unread.OnServerEvent:Connect(function(player, id)
	local item = Unread.get(id)
	if not item then return end
	show(id) --! unfiltered-text: fine | get finds something under this name
end)
remotes.UnreadCheck.OnServerEvent:Connect(function(player, text)
	if not Unread.isValid(text) then return end
	show(text) --! unfiltered-text: confirmed | valid can mean anything
end)
remotes.Ok.OnServerInvoke = function(player, message)
	local ok = pcall(function()
		print(message)
	end)
	show(if ok then "Sent" else "Try again")
	show(if message then "Sent" else "Try again") --! unfiltered-text: fine | it only decides which one
	show(message ~= "" and "Sent" or "Try again")
end
--@@ ServerScriptService.Boards (Script)
local Catalog = require(game.ServerStorage.Catalog)
local Post = require(game.ServerStorage.Post)
local remotes = game.ReplicatedStorage.BoardRemotes
remotes.Known.OnServerEvent:Connect(function(player, kind)
	Post.known(kind) --! unfiltered-text: fine | Post asks the Catalog
end)
remotes.Both.OnServerEvent:Connect(function(player, kind, note)
	Post.both(kind, note) --! unfiltered-text: confirmed | the note is any text
end)
remotes.Kept.OnServerEvent:Connect(function(player, kind)
	Post.keep(player, kind) --! unfiltered-text: fine | Post keeps it only if the Catalog has it
end)
--@@ ServerStorage.Post (ModuleScript)
local Catalog = require(script.Parent.Catalog)
local Post = {}
function Post.known(kind)
	if not Catalog.isMap(kind) then return end
	workspace.Board.Gui.Label.Text = kind
end
function Post.both(kind, note)
	if not Catalog.isMap(kind) then return end
	workspace.Board.Gui.Label.Text = kind .. ": " .. note
end
function Post.keep(player, kind)
	if not Catalog.isMap(kind) then return end
	Post.nickname = kind
end
function Post.showAll()
	workspace.Board.Gui.Label.Text = Post.nickname
end
return Post
