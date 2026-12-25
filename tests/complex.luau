-- Connected systems, built the way big games are: problems start in one script and do harm in another.
-- `want` lists "Script:rule", and optionally "via A > B > C" for the path the person must be shown.
-- Run: luau tests/complex.luau
local Checker = require("../src/Checker")

local ROUTER = [[
local Router = {}
local routes = {}
function Router.on(action, callback)
	routes[action] = callback
end
script.Request.OnServerEvent:Connect(function(player, action, ...)
	local route = routes[action]
	if route then
		route(player, ...)
	end
end)
return Router]]
local LIMITED_ROUTER = string.gsub(ROUTER, "local route = routes%[action%]", "if RateLimiter.isLimited(player, action) then return end\n\tlocal route = routes[action]")

local cases = {
	-- Following values ------------------------------------------------------------------------------
	{
		name = "a pet name goes router > service > class > billboard",
		want = { "PetHandlers:unfiltered-text via PetHandlers > PetService > Pet > PetBillboard" },
		scripts = {
			Router = LIMITED_ROUTER,
			PetHandlers = "local Router = require(script.Parent.Router)\nlocal PetService = require(script.Parent.PetService)\nRouter.on('Rename', function(player, request)\n\tif type(request) ~= 'table' then return end\n\tPetService:Rename(player, request.petId, request.nickname)\nend)",
			PetService = "local Pet = require(script.Parent.Pet)\nlocal PetService = { sessions = {} }\nfunction PetService:Add(player, id)\n\tself.sessions[player][id] = Pet.new(player)\nend\nfunction PetService:Rename(player, id, nickname)\n\tlocal pet = self.sessions[player][id]\n\tif not pet then return end\n\tpet:SetNickname(nickname)\nend\nreturn PetService",
			Pet = "local Pet = {}\nPet.__index = Pet\nfunction Pet.new(owner)\n\treturn setmetatable({ owner = owner, nickname = 'Pet' }, Pet)\nend\nfunction Pet:SetNickname(nickname)\n\tself.nickname = nickname\nend\nreturn Pet",
			PetBillboard = "local Pet = require(script.Parent.Pet)\nlocal Billboard = {}\nfunction Billboard.refresh(gui, pet)\n\tgui.Frame.Title.Text = pet.nickname\nend\nreturn Billboard",
			House = "local House = {}\nfunction House:SetNickname(nickname)\n\tself.tag = #nickname\nend\nreturn House",
		},
	},
	{
		name = "the same pet system done right",
		want = {},
		scripts = {
			Router = LIMITED_ROUTER,
			TextGuard = "local TextService = game:GetService('TextService')\nlocal Guard = {}\nfunction Guard.clean(player, text)\n\tlocal ok, result = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then result else nil\nend\nreturn Guard",
			PetHandlers = "local Router = require(script.Parent.Router)\nlocal PetService = require(script.Parent.PetService)\nRouter.on('Rename', function(player, request)\n\tPetService:Rename(player, request.petId, request.nickname)\nend)",
			PetService = "local Pet = require(script.Parent.Pet)\nlocal Guard = require(script.Parent.TextGuard)\nlocal PetService = { sessions = {} }\nfunction PetService:Rename(player, id, nickname)\n\tlocal pet = self.sessions[player][id]\n\tlocal clean = Guard.clean(player, nickname)\n\tif pet and clean then pet:SetNickname(clean) end\nend\nreturn PetService",
			Pet = "local Pet = {}\nPet.__index = Pet\nfunction Pet:SetNickname(nickname)\n\tself.nickname = nickname\nend\nreturn Pet",
			PetBillboard = "local Pet = require(script.Parent.Pet)\nlocal Billboard = {}\nfunction Billboard.refresh(gui, pet)\n\tgui.Frame.Title.Text = pet.nickname\nend\nreturn Billboard",
		},
	},
	{
		name = "a guild motto travels over an event bus",
		want = { "GuildRemotes:unfiltered-text via GuildRemotes > GuildBoard" },
		scripts = {
			EventBus = "local EventBus = { listeners = {} }\nfunction EventBus:Subscribe(topic, callback)\n\tself.listeners[topic] = callback\nend\nfunction EventBus:Publish(topic, ...)\n\tself.listeners[topic](...)\nend\nreturn EventBus",
			GuildRemotes = "local EventBus = require(script.Parent.EventBus)\nremotes.SetMotto.OnServerEvent:Connect(function(player, motto)\n\tif type(motto) ~= 'string' then return end\n\tEventBus:Publish('MottoChanged', guilds[player], motto)\nend)",
			GuildBoard = "local EventBus = require(script.Parent.EventBus)\nEventBus:Subscribe('MottoChanged', function(guild, motto)\n\tboards[guild].Label.Text = motto\nend)\nEventBus:Subscribe('GuildLevel', function(guild, level)\n\tboards[guild].Level.Text = level\nend)",
		},
	},
	{
		name = "a BindableEvent carries text to another script",
		want = { "SignRemote:unfiltered-text via SignRemote > SignWriter" },
		scripts = {
			SignRemote = "local signChanged = game.ServerStorage.Events:WaitForChild('SignChanged')\nremotes.EditSign.OnServerEvent:Connect(function(player, text)\n\tsignChanged:Fire(player, text)\nend)",
			SignWriter = "game.ServerStorage.Events.SignChanged.Event:Connect(function(player, text)\n\tsigns[player].Label.Text = text\nend)",
		},
	},
	{
		name = "announcements wait in a queue and are shown later",
		want = { "Announcer:unfiltered-text via Announcer > Announcer" },
		scripts = {
			Announcer = "local queue = {}\nremotes.Announce.OnServerEvent:Connect(function(player, message)\n\tif not passes[player] then return end\n\ttable.insert(queue, { from = player, message = message })\nend)\ntask.spawn(function()\n\twhile true do\n\t\ttask.wait(3)\n\t\tlocal job = table.remove(queue, 1)\n\t\tif job then\n\t\t\tremotes.ShowBanner:FireAllClients(job.message)\n\t\tend\n\tend\nend)",
		},
	},
	{
		name = "a profile bio is saved by one service and shown by another",
		want = { "ProfileRemotes:unfiltered-text via ProfileRemotes > BioBoard" },
		scripts = {
			Profiles = "local Profiles = {}\nlocal loaded = {}\nfunction Profiles.get(player)\n\treturn loaded[player]\nend\nreturn Profiles",
			ProfileRemotes = "local Profiles = require(script.Parent.Profiles)\nremotes.SetBio.OnServerEvent:Connect(function(player, bio)\n\tif typeof(bio) ~= 'string' or #bio > 100 then return end\n\tlocal profile = Profiles.get(player)\n\tprofile.Data.Bio = bio\nend)",
			BioBoard = "local Profiles = require(script.Parent.Profiles)\nlocal Board = {}\nfunction Board.show(player, gui)\n\tlocal profile = Profiles.get(player)\n\tgui.Bio.Text = profile.Data.Bio\nend\nreturn Board",
		},
	},
	{
		name = "handlers loaded by a loop, each in its own script",
		want = { "Announce:unfiltered-text", "Give:client-amount" },
		scripts = {
			Dispatcher = "local commands = {}\nfor _, module in script.Commands:GetChildren() do\n\tcommands[module.Name] = require(module)\nend\nremote.OnServerEvent:Connect(function(player, name, ...)\n\tlocal command = commands[name]\n\tif command then command.run(player, ...) end\nend)",
			Announce = "return {\n\trun = function(player, text)\n\t\tremotes.Banner:FireAllClients(text)\n\tend,\n}",
			Give = "local Give = {}\nfunction Give.run(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\nend\nreturn Give",
			Dance = "local Dance = {}\nfunction Dance.run(player, id)\n\tlocal track = TRACKS[id]\n\tif track then animate(player, track) end\nend\nreturn Dance",
		},
	},
	{
		name = "services started by a loader are not handlers",
		want = {},
		scripts = {
			Loader = "for _, module in script.Services:GetChildren() do\n\tlocal service = require(module)\n\tif service.Start then service:Start() end\nend",
			CoinService = "local CoinService = {}\nfunction CoinService.add(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\nend\nfunction CoinService:Start()\n\ttask.spawn(function()\n\t\twhile task.wait(60) do\n\t\t\tfor _, player in game.Players:GetPlayers() do CoinService.add(player, 10) end\n\t\tend\n\tend)\nend\nreturn CoinService",
		},
	},
	{
		name = "a trade offer is stored first and paid out later",
		want = { "TradeRemotes:client-amount via TradeRemotes > Trade > TradeService" },
		scripts = {
			TradeRemotes = "local TradeService = require(script.Parent.TradeService)\nremotes.Offer.OnServerEvent:Connect(function(player, coins)\n\tif type(coins) ~= 'number' then return end\n\tlocal trade = TradeService.current(player)\n\ttrade:SetOffer(player, coins)\nend)",
			Trade = "local Trade = {}\nTrade.__index = Trade\nfunction Trade.new(a, b)\n\treturn setmetatable({ a = a, b = b, offered = 0 }, Trade)\nend\nfunction Trade:SetOffer(player, coins)\n\tself.offered = coins\n\tself.accepted = false\nend\nreturn Trade",
			TradeService = "local Trade = require(script.Parent.Trade)\nlocal TradeService = {}\nlocal trades = {}\nfunction TradeService.start(a, b)\n\ttrades[a] = Trade.new(a, b)\nend\nfunction TradeService.current(player)\n\treturn trades[player]\nend\nfunction TradeService.finish(trade)\n\ttrade.a.leaderstats.Coins.Value -= trade.offered\n\ttrade.b.leaderstats.Coins.Value += trade.offered\nend\nreturn TradeService",
		},
	},
	{
		name = "a trade offer is checked when it is stored",
		want = {},
		scripts = {
			TradeRemotes = "local TradeService = require(script.Parent.TradeService)\nremotes.Offer.OnServerEvent:Connect(function(player, coins)\n\tlocal trade = TradeService.current(player)\n\ttrade:SetOffer(player, coins)\nend)",
			Trade = "local Trade = {}\nTrade.__index = Trade\nfunction Trade:SetOffer(player, coins)\n\tif typeof(coins) ~= 'number' or coins < 0 or coins > player.leaderstats.Coins.Value then return end\n\tself.offered = coins\nend\nreturn Trade",
			TradeService = "local Trade = require(script.Parent.Trade)\nlocal TradeService = {}\nfunction TradeService.current(player)\n\treturn Trade.active[player]\nend\nfunction TradeService.finish(trade)\n\ttrade.a.leaderstats.Coins.Value -= trade.offered\n\ttrade.b.leaderstats.Coins.Value += trade.offered\nend\nreturn TradeService",
		},
	},
	{
		name = "a reward size is passed down to a shared data module",
		want = { "Quests:client-amount via Quests > PlayerData" },
		scripts = {
			Quests = "local PlayerData = require(script.Parent.PlayerData)\nremotes.Finish.OnServerEvent:Connect(function(player, quest, reward)\n\tif reward <= 0 then return end\n\tPlayerData.increment(player, 'Gems', reward)\nend)",
			PlayerData = "local PlayerData = {}\nlocal profiles = {}\nfunction PlayerData.increment(player, key, amount)\n\tlocal profile = profiles[player]\n\tprofile[key] = (profile[key] or 0) + amount\nend\nreturn PlayerData",
			Settings = "local PlayerData = require(script.Parent.PlayerData)\nremotes.Volume.OnServerEvent:Connect(function(player, volume)\n\tPlayerData.increment(player, 'Volume', volume)\nend)",
		},
	},
	{
		name = "a store that never checks the price, two scripts deep",
		want = { "ShopRemotes:free-item via ShopRemotes > Inventory" },
		scripts = {
			ShopRemotes = "local Inventory = require(script.Parent.Inventory)\nremotes.Purchase.OnServerEvent:Connect(function(player, itemName)\n\tif type(itemName) ~= 'string' then return end\n\tInventory.give(player, itemName)\nend)",
			Inventory = "local Inventory = {}\nfunction Inventory.give(player, itemName)\n\tlocal template = items:FindFirstChild(itemName)\n\tif not template then return false end\n\tlocal tool = template:Clone()\n\ttool.Parent = player:WaitForChild('Backpack')\n\treturn true\nend\nreturn Inventory",
		},
	},
	{
		name = "a store that takes payment in a third script",
		want = {},
		scripts = {
			ShopRemotes = "local Inventory = require(script.Parent.Inventory)\nlocal Wallet = require(script.Parent.Wallet)\nremotes.Purchase.OnServerEvent:Connect(function(player, itemName)\n\tlocal price = PRICES[itemName]\n\tif not price or not Wallet.trySpend(player, price) then return end\n\tInventory.give(player, itemName)\nend)",
			Wallet = "local Wallet = {}\nfunction Wallet.trySpend(player, price)\n\tlocal coins = player.leaderstats.Coins\n\tif coins.Value < price then return false end\n\tcoins.Value -= price\n\treturn true\nend\nreturn Wallet",
			Inventory = "local Inventory = {}\nfunction Inventory.give(player, itemName)\n\tlocal tool = items[itemName]:Clone()\n\ttool.Parent = player.Backpack\nend\nreturn Inventory",
		},
	},
	{
		name = "a combat system that believes the player's device",
		want = { "CombatRemotes:client-hit via CombatRemotes > CombatService > Health" },
		scripts = {
			CombatRemotes = "local CombatService = require(script.Parent.CombatService)\nremotes.Hit.OnServerEvent:Connect(function(player, target, weaponName)\n\tCombatService:Hit(player, target, weaponName)\nend)",
			CombatService = "local Health = require(script.Parent.Health)\nlocal CombatService = {}\nfunction CombatService:Hit(attacker, target, weaponName)\n\tlocal weapon = WEAPONS[weaponName]\n\tif not weapon then return end\n\tHealth.damage(target, weapon.damage)\nend\nreturn CombatService",
			Health = "local Health = {}\nfunction Health.damage(character, amount)\n\tlocal humanoid = character:FindFirstChildOfClass('Humanoid')\n\tif humanoid then humanoid:TakeDamage(amount) end\nend\nreturn Health",
		},
	},
	{
		name = "a combat system with a distance check in the middle",
		want = {},
		scripts = {
			CombatRemotes = "local CombatService = require(script.Parent.CombatService)\nremotes.Hit.OnServerEvent:Connect(function(player, target, weaponName)\n\tCombatService:Hit(player, target, weaponName)\nend)",
			CombatService = "local Health = require(script.Parent.Health)\nlocal CombatService = {}\nfunction CombatService:Hit(attacker, target, weaponName)\n\tlocal weapon = WEAPONS[weaponName]\n\tlocal gap = (attacker.Character:GetPivot().Position - target:GetPivot().Position).Magnitude\n\tif not weapon or gap > weapon.reach then return end\n\tHealth.damage(target, weapon.damage)\nend\nreturn CombatService",
			Health = "local Health = {}\nfunction Health.damage(character, amount)\n\tcharacter.Humanoid:TakeDamage(amount)\nend\nreturn Health",
		},
	},
	{
		name = "building tools delete whatever the player picks",
		want = { "BuildRemotes:client-delete via BuildRemotes > BuildService" },
		scripts = {
			BuildRemotes = "local BuildService = require(script.Parent.BuildService)\nremotes.Remove.OnServerEvent:Connect(function(player, part)\n\tif typeof(part) == 'Instance' and part:IsDescendantOf(workspace) then\n\t\tBuildService.remove(part)\n\tend\nend)",
			BuildService = "local BuildService = {}\nfunction BuildService.remove(part)\n\teffects(part.Position)\n\tpart:Destroy()\nend\nreturn BuildService",
		},
	},
	{
		name = "building tools that check the owner",
		want = {},
		scripts = {
			BuildRemotes = "local BuildService = require(script.Parent.BuildService)\nremotes.Remove.OnServerEvent:Connect(function(player, part)\n\tif not BuildService.ownsPart(player, part) then return end\n\tBuildService.remove(part)\nend)",
			BuildService = "local BuildService = {}\nfunction BuildService.ownsPart(player, part)\n\treturn part:GetAttribute('Owner') == player.UserId\nend\nfunction BuildService.remove(part)\n\tpart:Destroy()\nend\nreturn BuildService",
		},
	},
	{
		name = "an admin panel with no admin check, two scripts deep",
		want = { "Panel:client-kick via Panel > Moderation" },
		scripts = {
			Panel = "local Moderation = require(script.Parent.Moderation)\nremotes.Kick.OnServerEvent:Connect(function(player, target, reason)\n\tModeration.kick(target)\nend)",
			Moderation = "local Moderation = {}\nfunction Moderation.kick(target)\n\ttarget:Kick('Removed by a moderator')\nend\nreturn Moderation",
		},
	},
	{
		name = "one of two classes with the same function name is clean",
		want = { "PetRemote:unfiltered-text via PetRemote > Pet" },
		scripts = {
			Pet = "local Pet = {}\nPet.__index = Pet\nfunction Pet.new() return setmetatable({}, Pet) end\nfunction Pet:SetName(text)\n\tself.gui.Label.Text = text\nend\nreturn Pet",
			House = "local Filter = require(script.Parent.Filter)\nlocal House = {}\nHouse.__index = House\nfunction House.new() return setmetatable({}, House) end\nfunction House:SetName(text)\n\tself.gui.Label.Text = Filter.clean(text)\nend\nreturn House",
			PetRemote = "local Pet = require(script.Parent.Pet)\nlocal pet = Pet.new()\nremotes.Pet.OnServerEvent:Connect(function(player, text)\n\tif cooldown[player] then return end\n\tpet:SetName(text)\nend)",
			HouseRemote = "local House = require(script.Parent.House)\nlocal house = House.new()\nremotes.House.OnServerEvent:Connect(function(player, text)\n\tif cooldown[player] then return end\n\thouse:SetName(text)\nend)",
		},
	},
	{
		name = "a filter that shows the raw text when it fails",
		want = { "Status:unfiltered-text" },
		scripts = {
			Filter = "local Filter = {}\nfunction Filter.clean(player, text)\n\tlocal ok, result = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\tif not ok then\n\t\twarn(result)\n\t\treturn text\n\tend\n\treturn result\nend\nreturn Filter",
			Status = "local Filter = require(script.Parent.Filter)\nremotes.Status.OnServerEvent:Connect(function(player, text)\n\tif cooldown[player] then return end\n\tlabel.Text = Filter.clean(player, text)\nend)",
		},
	},

	{
		name = "moves looked up by name, with one that never checks the distance",
		want = { "Fight:client-hit via Fight > Moves > Hurt" },
		scripts = {
			Fight = "local Moves = require(script.Parent.Moves)\nremotes.Fight.OnServerEvent:Connect(function(player, name, data)\n\tif type(data) ~= \"table\" or cooldown[player] then return end\n\tlocal move = Moves[name]\n\tif not move then return end\n\tmove.run(player, data)\nend)",
			Moves = "local Bus = require(script.Parent.Bus)\nlocal Moves = {}\nlocal function modelFrom(value)\n\tif typeof(value) ~= \"Instance\" then return nil end\n\treturn value\nend\nMoves.Bite = {\n\tpower = 5,\n\trun = function(player, data)\n\t\tlocal enemy = modelFrom(data.enemy)\n\t\tif not enemy then return end\n\t\tBus.Emit(\"Hurt\", player, enemy)\n\tend,\n}\nMoves.Kick = {\n\tpower = 9,\n\trun = function(player, data)\n\t\tlocal enemy = modelFrom(data.enemy)\n\t\tif not enemy or (enemy.Position - player.Character.Position).Magnitude > 8 then return end\n\t\tBus.Emit(\"Hurt\", player, enemy)\n\tend,\n}\nreturn Moves",
			Bus = "local Bus = {}\nlocal lists = {}\nfunction Bus.On(topic, fn)\n\tlists[topic] = lists[topic] or {}\n\ttable.insert(lists[topic], fn)\nend\nfunction Bus.Emit(topic, ...)\n\tfor _, fn in lists[topic] or {} do\n\t\ttask.spawn(fn, ...)\n\tend\nend\nreturn Bus",
			Hurt = "local Bus = require(script.Parent.Bus)\nlocal Hurt = {}\nfunction Hurt.apply(attacker, enemy)\n\tlocal humanoid = enemy:FindFirstChildOfClass(\"Humanoid\")\n\tif not humanoid then return end\n\thumanoid:TakeDamage(10)\nend\nfunction Hurt.start()\n\tBus.On(\"Hurt\", Hurt.apply)\nend\nreturn Hurt",
		},
	},
	{
		name = "moves looked up by name that all check the distance",
		want = {  },
		scripts = {
			Fight = "local Moves = require(script.Parent.Moves)\nremotes.Fight.OnServerEvent:Connect(function(player, name, data)\n\tif type(data) ~= \"table\" or cooldown[player] then return end\n\tlocal move = Moves[name]\n\tif not move then return end\n\tmove.run(player, data)\nend)",
			Moves = "local Bus = require(script.Parent.Bus)\nlocal Moves = {}\nlocal function modelFrom(value)\n\tif typeof(value) ~= \"Instance\" then return nil end\n\treturn value\nend\nMoves.Bite = {\n\tpower = 5,\n\trun = function(player, data)\n\t\tlocal enemy = modelFrom(data.enemy)\n\t\tif not enemy or (enemy.Position - player.Character.Position).Magnitude > 6 then return end\n\t\tBus.Emit(\"Hurt\", player, enemy)\n\tend,\n}\nMoves.Kick = {\n\tpower = 9,\n\trun = function(player, data)\n\t\tlocal enemy = modelFrom(data.enemy)\n\t\tif not enemy or (enemy.Position - player.Character.Position).Magnitude > 8 then return end\n\t\tBus.Emit(\"Hurt\", player, enemy)\n\tend,\n}\nreturn Moves",
			Bus = "local Bus = {}\nlocal lists = {}\nfunction Bus.On(topic, fn)\n\tlists[topic] = lists[topic] or {}\n\ttable.insert(lists[topic], fn)\nend\nfunction Bus.Emit(topic, ...)\n\tfor _, fn in lists[topic] or {} do\n\t\ttask.spawn(fn, ...)\n\tend\nend\nreturn Bus",
			Hurt = "local Bus = require(script.Parent.Bus)\nlocal Hurt = {}\nfunction Hurt.apply(attacker, enemy)\n\tlocal humanoid = enemy:FindFirstChildOfClass(\"Humanoid\")\n\tif not humanoid then return end\n\thumanoid:TakeDamage(10)\nend\nfunction Hurt.start()\n\tBus.On(\"Hurt\", Hurt.apply)\nend\nreturn Hurt",
		},
	},
	{
		name = "text saved by key and shown by another script",
		want = { "Settings:unfiltered-text via Settings > Data > Page" },
		scripts = {
			Settings = "local Data = require(script.Parent.Data)\nremotes.Slogan.OnServerEvent:Connect(function(player, slogan)\n\tif type(slogan) ~= \"string\" or cooldown[player] then return end\n\tData.Set(player, \"slogan\", slogan)\nend)",
			Data = "local Data = {}\nlocal profiles = {}\nfunction Data.Get(player)\n\treturn profiles[player]\nend\nfunction Data.Set(player, key, value)\n\tprofiles[player][key] = value\nend\nreturn Data",
			Page = "local Data = require(script.Parent.Data)\nlocal Page = {}\nfunction Page.draw(gui, owner)\n\tlocal profile = Data.Get(owner)\n\tgui.Slogan.Text = profile.slogan\n\tgui.Level.Text = \"Level \" .. profile.level\nend\nreturn Page",
		},
	},
	{
		name = "filtered text saved by key",
		want = {  },
		scripts = {
			Settings = "local Filter = require(script.Parent.Filter)\nlocal Data = require(script.Parent.Data)\nremotes.Slogan.OnServerEvent:Connect(function(player, slogan)\n\tif type(slogan) ~= \"string\" or cooldown[player] then return end\n\tslogan = Filter.clean(player, slogan)\n\tData.Set(player, \"slogan\", slogan)\nend)",
			Data = "local Data = {}\nlocal profiles = {}\nfunction Data.Get(player)\n\treturn profiles[player]\nend\nfunction Data.Set(player, key, value)\n\tprofiles[player][key] = value\nend\nreturn Data",
			Page = "local Data = require(script.Parent.Data)\nlocal Page = {}\nfunction Page.draw(gui, owner)\n\tlocal profile = Data.Get(owner)\n\tgui.Slogan.Text = profile.slogan\n\tgui.Level.Text = \"Level \" .. profile.level\nend\nreturn Page",
			Filter = "local Filter = {}\nfunction Filter.clean(player, text)\n\tlocal ok, result = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then result else \"\"\nend\nreturn Filter",
		},
	},
	{
		name = "a chosen setting saved by key that is never shown",
		want = {  },
		scripts = {
			Settings = "local Data = require(script.Parent.Data)\nremotes.Slogan.OnServerEvent:Connect(function(player, slogan)\n\tif type(slogan) ~= \"string\" or cooldown[player] then return end\n\tData.Set(player, \"theme\", slogan)\nend)",
			Data = "local Data = {}\nlocal profiles = {}\nfunction Data.Get(player)\n\treturn profiles[player]\nend\nfunction Data.Set(player, key, value)\n\tprofiles[player][key] = value\nend\nreturn Data",
			Page = "local Data = require(script.Parent.Data)\nlocal Page = {}\nfunction Page.draw(gui, owner)\n\tlocal profile = Data.Get(owner)\n\tgui.Slogan.Text = profile.slogan\n\tgui.Level.Text = \"Level \" .. profile.level\nend\nreturn Page",
		},
	},
	{
		name = "a house waits in a queue and is deleted without an owner check",
		want = { "Sell:client-delete via Sell > Queue > Queue" },
		scripts = {
			Sell = "local Queue = require(script.Parent.Queue)\nlocal CollectionService = game:GetService(\"CollectionService\")\nlocal Sell = {}\nlocal function isHouse(value)\n\treturn typeof(value) == \"Instance\" and CollectionService:HasTag(value, \"House\")\nend\nfunction Sell.run(player, house)\n\tif not isHouse(house) then return end\n\tQueue.add(\"clear\", house)\nend\nfunction Sell.start()\n\tremotes.Sell.OnServerEvent:Connect(Sell.run)\nend\nreturn Sell",
			Queue = "local Queue = {}\nlocal jobs = {}\nfunction Queue.add(kind, thing)\n\ttable.insert(jobs, { kind = kind, thing = thing })\nend\nfunction Queue.step()\n\tlocal job = table.remove(jobs)\n\tif job and job.kind == \"clear\" then\n\t\tjob.thing:Destroy()\n\tend\nend\nreturn Queue",
		},
	},
	{
		name = "a house in a queue after an owner check",
		want = {  },
		scripts = {
			Sell = "local Queue = require(script.Parent.Queue)\nlocal CollectionService = game:GetService(\"CollectionService\")\nlocal Sell = {}\nlocal function isHouse(value)\n\treturn typeof(value) == \"Instance\" and CollectionService:HasTag(value, \"House\")\nend\nfunction Sell.run(player, house)\n\tif not isHouse(house) or house:GetAttribute(\"OwnerId\") ~= player.UserId then return end\n\tQueue.add(\"clear\", house)\nend\nfunction Sell.start()\n\tremotes.Sell.OnServerEvent:Connect(Sell.run)\nend\nreturn Sell",
			Queue = "local Queue = {}\nlocal jobs = {}\nfunction Queue.add(kind, thing)\n\ttable.insert(jobs, { kind = kind, thing = thing })\nend\nfunction Queue.step()\n\tlocal job = table.remove(jobs)\n\tif job and job.kind == \"clear\" then\n\t\tjob.thing:Destroy()\n\tend\nend\nreturn Queue",
		},
	},
	{
		name = "a class looks the item up but deletes it anyway",
		want = { "PlotRemotes:client-delete via PlotRemotes > Plot" },
		scripts = {
			PlotRemotes = "local Plot = require(script.Parent.Plot)\nlocal function withPlot(callback)\n\treturn function(player, ...)\n\t\tlocal plot = Plot.of(player)\n\t\tif plot then\n\t\t\tcallback(plot, ...)\n\t\tend\n\tend\nend\nremotes.Remove.OnServerEvent:Connect(withPlot(function(plot, house)\n\tif typeof(house) == \"Instance\" then\n\t\tplot:Remove(house)\n\tend\nend))",
			Plot = "local Plot = {}\nPlot.__index = Plot\nlocal byOwner = {}\nfunction Plot.of(player)\n\treturn byOwner[player]\nend\nfunction Plot:Remove(house)\n\tlocal lamp = self.lamps[house]\n\tif lamp then\n\t\tlamp:Stop()\n\tend\n\thouse:Destroy()\nend\nreturn Plot",
		},
	},
	{
		name = "a class deletes only what is on its own list",
		want = {  },
		scripts = {
			PlotRemotes = "local Plot = require(script.Parent.Plot)\nlocal function withPlot(callback)\n\treturn function(player, ...)\n\t\tlocal plot = Plot.of(player)\n\t\tif plot then\n\t\t\tcallback(plot, ...)\n\t\tend\n\tend\nend\nremotes.Remove.OnServerEvent:Connect(withPlot(function(plot, house)\n\tif typeof(house) == \"Instance\" then\n\t\tplot:Remove(house)\n\tend\nend))",
			Plot = "local Plot = {}\nPlot.__index = Plot\nlocal byOwner = {}\nfunction Plot.of(player)\n\treturn byOwner[player]\nend\nfunction Plot:Remove(house)\n\tlocal lamp = self.lamps[house]\n\tif lamp then\n\t\tlamp:Stop()\n\tend\n\tif not self.houses[house] then return end\n\thouse:Destroy()\nend\nreturn Plot",
		},
	},
	{
		name = "a negative number passes the balance check",
		want = { "SkillRemotes:client-amount via SkillRemotes > Skills" },
		scripts = {
			SkillRemotes = "local Players = require(script.Parent.Sessions)\nlocal function whole(value)\n\tif type(value) ~= \"number\" then return nil end\n\treturn math.floor(value)\nend\nremotes.Spend.OnServerEvent:Connect(function(player, name, count)\n\tlocal amount = whole(count)\n\tif not amount then return end\n\tPlayers.of(player):Get(\"Skills\"):Spend(name, amount)\nend)",
			Skills = "local Skills = {}\nSkills.__index = Skills\nfunction Skills:Spend(name, count)\n\tif count > self.left then return end\n\tself.left -= count\n\tself.levels[name] += count\nend\nreturn Skills",
			Sessions = "local Sessions = {}\nfunction Sessions.of(player)\n\treturn Sessions[player]\nend\nreturn Sessions",
		},
	},
	{
		name = "a balance check that also stops negative numbers",
		want = {  },
		scripts = {
			SkillRemotes = "local Players = require(script.Parent.Sessions)\nlocal function whole(value)\n\tif type(value) ~= \"number\" then return nil end\n\treturn math.floor(value)\nend\nremotes.Spend.OnServerEvent:Connect(function(player, name, count)\n\tlocal amount = whole(count)\n\tif not amount then return end\n\tPlayers.of(player):Get(\"Skills\"):Spend(name, amount)\nend)",
			Skills = "local Skills = {}\nSkills.__index = Skills\nfunction Skills:Spend(name, count)\n\tif count < 1 or count > self.left then return end\n\tself.left -= count\n\tself.levels[name] += count\nend\nreturn Skills",
			Sessions = "local Sessions = {}\nfunction Sessions.of(player)\n\treturn Sessions[player]\nend\nreturn Sessions",
		},
	},
	{
		name = "another script starts a new loop on every respawn",
		want = { "Spawn:stacking-loop via Spawn > Spawn > Breath" },
		scripts = {
			Spawn = "local Breath = require(script.Parent.Breath)\nlocal function onCharacter(player, character)\n\tcharacter:WaitForChild(\"Humanoid\")\n\tBreath.attach(character)\nend\nPlayers.PlayerAdded:Connect(function(player)\n\tplayer.CharacterAdded:Connect(function(character)\n\t\tonCharacter(player, character)\n\tend)\nend)",
			Breath = "local Breath = {}\nfunction Breath.attach(character)\n\tRunService.Heartbeat:Connect(function(dt)\n\t\tcharacter:SetAttribute(\"Air\", dt)\n\tend)\nend\nreturn Breath",
		},
	},
	{
		name = "another script starts a loop on every respawn and stops it",
		want = {  },
		scripts = {
			Spawn = "local Breath = require(script.Parent.Breath)\nlocal function onCharacter(player, character)\n\tcharacter:WaitForChild(\"Humanoid\")\n\tBreath.attach(character)\nend\nPlayers.PlayerAdded:Connect(function(player)\n\tplayer.CharacterAdded:Connect(function(character)\n\t\tonCharacter(player, character)\n\tend)\nend)",
			Breath = "local Breath = {}\nfunction Breath.attach(character)\n\tlocal link = RunService.Heartbeat:Connect(function(dt)\n\t\tcharacter:SetAttribute(\"Air\", dt)\n\tend)\n\tcharacter.Destroying:Once(function() link:Disconnect() end)\nend\nreturn Breath",
		},
	},
	{
		name = "a screen effect changes the real coins on the player's device",
		want = { "Hud:client-stats via Hud > Fx" },
		scripts = {
			Hud = "local Fx = require(script.Parent.Fx)\nlocal player = game.Players.LocalPlayer\nlocal stats = player:WaitForChild(\"leaderstats\")\nremotes.Won.OnClientEvent:Connect(function(prize)\n\tFx.countUp(stats.Coins, prize)\nend)",
			Fx = "local Fx = {}\nfunction Fx.countUp(counter, extra)\n\tfor step = 1, 10 do\n\t\tcounter.Value += extra / 10\n\t\ttask.wait()\n\tend\nend\nfunction Fx.pop(object)\n\tobject.Size = UDim2.fromScale(1, 1)\nend\nreturn Fx",
		},
	},
	{
		name = "a screen effect with its own number",
		want = {  },
		scripts = {
			Hud = "local Fx = require(script.Parent.Fx)\nlocal player = game.Players.LocalPlayer\nlocal stats = player:WaitForChild(\"leaderstats\")\nremotes.Won.OnClientEvent:Connect(function(prize)\n\tFx.countUp(script.ShownCoins, prize)\n\tFx.pop(stats.Coins)\nend)",
			Fx = "local Fx = {}\nfunction Fx.countUp(counter, extra)\n\tfor step = 1, 10 do\n\t\tcounter.Value += extra / 10\n\t\ttask.wait()\n\tend\nend\nfunction Fx.pop(object)\n\tobject.Size = UDim2.fromScale(1, 1)\nend\nreturn Fx",
		},
	},
	{
		name = "one report from any player gets another player kicked",
		want = { "Reports:client-kick via Reports > Judge" },
		scripts = {
			Kit = "local Kit = {}\nlocal all = {}\nfunction Kit.CreateService(service)\n\tall[service.Name] = service\n\treturn service\nend\nfunction Kit.GetService(name)\n\treturn all[name]\nend\nreturn Kit",
			Reports = "local Kit = require(game.ReplicatedStorage.Kit)\nlocal Reports = Kit.CreateService({ Name = \"Reports\", Client = {}, waiting = {} })\nfunction Reports.Client:Send(player, badUserId)\n\tif type(badUserId) ~= \"number\" or badUserId == player.UserId then return end\n\ttable.insert(self.Server.waiting, { badUserId = badUserId, by = player.UserId })\nend\nfunction Reports:Next()\n\treturn table.remove(self.waiting)\nend\nreturn Reports",
			Judge = "local Kit = require(game.ReplicatedStorage.Kit)\nlocal Judge = Kit.CreateService({ Name = \"Judge\", Client = {} })\nfunction Judge:Start()\n\tlocal Reports = Kit.GetService(\"Reports\")\n\twhile true do\n\t\tlocal report = Reports:Next()\n\t\tif report then\n\t\t\tlocal bad = Players:GetPlayerByUserId(report.badUserId)\n\t\t\tif bad then\n\t\t\t\tbad:Kick(\"Bye\")\n\t\t\tend\n\t\tend\n\t\ttask.wait(1)\n\tend\nend\nreturn Judge",
		},
	},
	{
		name = "reports that a moderator has to approve",
		want = {  },
		scripts = {
			Kit = "local Kit = {}\nlocal all = {}\nfunction Kit.CreateService(service)\n\tall[service.Name] = service\n\treturn service\nend\nfunction Kit.GetService(name)\n\treturn all[name]\nend\nreturn Kit",
			Reports = "local Kit = require(game.ReplicatedStorage.Kit)\nlocal Reports = Kit.CreateService({ Name = \"Reports\", Client = {}, waiting = {} })\nfunction Reports.Client:Send(player, badUserId)\n\tif type(badUserId) ~= \"number\" or badUserId == player.UserId then return end\n\ttable.insert(self.Server.waiting, { badUserId = badUserId, by = player.UserId })\nend\nfunction Reports:Next()\n\treturn table.remove(self.waiting)\nend\nreturn Reports",
			Judge = "local Kit = require(game.ReplicatedStorage.Kit)\nlocal Judge = Kit.CreateService({ Name = \"Judge\", Client = {} })\nfunction Judge:Start()\n\tlocal Reports = Kit.GetService(\"Reports\")\n\twhile true do\n\t\tlocal report = Reports:Next()\n\t\tif report and self:ApprovedByModerator(report) then\n\t\t\tlocal bad = Players:GetPlayerByUserId(report.badUserId)\n\t\t\tif bad then\n\t\t\t\tbad:Kick(\"Bye\")\n\t\t\tend\n\t\tend\n\t\ttask.wait(1)\n\tend\nend\nreturn Judge",
		},
	},
	{
		name = "one raw store function is called without protection",
		want = { "Raw:unprotected-save" },
		scripts = {
			Raw = "local Raw = {}\nlocal stores = {\n\tPlayers = DataStoreService:GetDataStore(\"P\"),\n\tClans = DataStoreService:GetDataStore(\"C\"),\n}\nfunction Raw.Read(name, key)\n\treturn stores[name]:GetAsync(key)\nend\nfunction Raw.Add(name, key, by)\n\treturn stores[name]:IncrementAsync(key, by)\nend\nreturn Raw",
			Retry = "local Retry = {}\nRetry.__index = Retry\nfunction Retry.new(times)\n\treturn setmetatable({ times = times }, Retry)\nend\nfunction Retry:Call(work, ...)\n\tfor try = 1, self.times do\n\t\tlocal ok, result = pcall(work, ...)\n\t\tif ok then return true, result end\n\t\ttask.wait(try)\n\tend\n\treturn false, nil\nend\nreturn Retry",
			Load = "local Raw = require(script.Parent.Raw)\nlocal retry = require(script.Parent.Retry).new(4)\nlocal function load(player)\n\tlocal ok, data = retry:Call(Raw.Read, \"Players\", player.UserId)\n\tif not ok then player:Kick(\"Try again\") return end\n\tapply(data)\nend\nPlayers.PlayerAdded:Connect(load)",
			Clan = "local Raw = require(script.Parent.Raw)\nreturn function(clan)\n\treturn Raw.Add(\"Clans\", clan, 1)\nend",
		},
	},
	{
		name = "a load failure is thrown away by its caller",
		want = { "Load:ignored-load-error" },
		scripts = {
			Raw = "local Raw = {}\nlocal stores = {\n\tPlayers = DataStoreService:GetDataStore(\"P\"),\n\tClans = DataStoreService:GetDataStore(\"C\"),\n}\nfunction Raw.Read(name, key)\n\treturn stores[name]:GetAsync(key)\nend\nreturn Raw",
			Retry = "local Retry = {}\nRetry.__index = Retry\nfunction Retry.new(times)\n\treturn setmetatable({ times = times }, Retry)\nend\nfunction Retry:Call(work, ...)\n\tfor try = 1, self.times do\n\t\tlocal ok, result = pcall(work, ...)\n\t\tif ok then return true, result end\n\t\ttask.wait(try)\n\tend\n\treturn false, nil\nend\nreturn Retry",
			Load = "local Raw = require(script.Parent.Raw)\nlocal Retry = require(script.Parent.Retry)\nlocal retry = Retry.new(4)\nlocal function load(player)\n\tlocal _, data = retry:Call(Raw.Read, \"Players\", player.UserId)\n\tapply(data or {})\nend\nPlayers.PlayerAdded:Connect(load)",
		},
	},
	{
		name = "an asset number in pieces, loaded through another name for require",
		want = { "Extras:hidden-code" },
		scripts = {
			Extras = "local Options = require(script.Parent.Options)\nlocal bring = require\nlocal function join(parts)\n\treturn tonumber(table.concat(parts))\nend\nfor _, extra in Options.extras do\n\tpcall(bring, join(extra.parts))\nend",
			Options = "return { extras = { { parts = { \"12\", \"3456\", \"789\" } } } }",
		},
	},
	{
		name = "a sales text in an object, with only a homemade word list",
		want = { "Market:unfiltered-text via Market > Board" },
		scripts = {
			Market = "local Board = require(script.Parent.Board)\nlocal Tidy = require(script.Parent.Tidy)\nremotes.Offer.OnServerEvent:Connect(function(player, blurb, price)\n\tif type(blurb) ~= \"string\" or type(price) ~= \"number\" or cooldown[player] then return end\n\tlocal offer = { seller = player, blurb = Tidy.clean(blurb), price = price }\n\tBoard.add(offer)\nend)",
			Board = "local Board = {}\nlocal function view(offer)\n\treturn { seller = offer.seller.Name, blurb = offer.blurb, price = offer.price }\nend\nfunction Board.add(offer)\n\tfeed:FireAllClients(\"Add\", view(offer))\nend\nreturn Board",
			Tidy = "local Tidy = {}\nfunction Tidy.clean(text)\n\tfor _, word in BAD do\n\t\ttext = string.gsub(text, word, \"#\")\n\tend\n\treturn text\nend\nreturn Tidy",
		},
	},
	{
		name = "a sales object with a fixed text",
		want = {  },
		scripts = {
			Market = "local Board = require(script.Parent.Board)\nlocal Tidy = require(script.Parent.Tidy)\nremotes.Offer.OnServerEvent:Connect(function(player, blurb, price)\n\tif type(blurb) ~= \"string\" or type(price) ~= \"number\" or cooldown[player] then return end\n\tlocal offer = { seller = player, blurb = TEXTS[blurb], price = price }\n\tBoard.add(offer)\nend)",
			Board = "local Board = {}\nlocal function view(offer)\n\treturn { seller = offer.seller.Name, blurb = offer.blurb, price = offer.price }\nend\nfunction Board.add(offer)\n\tfeed:FireAllClients(\"Add\", view(offer))\nend\nreturn Board",
			Tidy = "local Tidy = {}\nfunction Tidy.clean(text)\n\tfor _, word in BAD do\n\t\ttext = string.gsub(text, word, \"#\")\n\tend\n\treturn text\nend\nreturn Tidy",
		},
	},
	{
		name = "a router whose limit lives in another script",
		want = {  },
		scripts = {
			Router = "local Router = {}\nlocal routes, checks = {}, {}\nfunction Router.on(action, callback)\n\troutes[action] = callback\nend\nfunction Router.use(check)\n\ttable.insert(checks, check)\nend\nlocal remote = Instance.new(\"RemoteEvent\")\nremote.Name = \"Net\"\nremote.OnServerEvent:Connect(function(player, action, ...)\n\tfor _, check in checks do\n\t\tif not check(player, action) then return end\n\tend\n\tlocal route = routes[action]\n\tif route then route(player, ...) end\nend)\nreturn Router",
			Limits = "local Router = require(script.Parent.Router)\nlocal last = {}\nRouter.use(function(player, action)\n\tlocal now = os.clock()\n\tif last[player] and now - last[player] < 60 then return false end\n\tlast[player] = now\n\treturn true\nend)",
			Shout = "local Router = require(script.Parent.Router)\nlocal Filter = require(script.Parent.Filter)\nRouter.on(\"Shout\", function(player, text)\n\tlocal clean = Filter.clean(player, text)\n\tif clean then remote:FireAllClients(clean) end\nend)",
			Filter = "local Filter = {}\nfunction Filter.clean(player, text)\n\tlocal ok, result = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then result else nil\nend\nreturn Filter",
			Client = "local net = game.ReplicatedStorage:WaitForChild(\"Net\")\nbutton.Activated:Connect(function()\n\tnet:FireServer(\"Shout\", box.Text)\nend)",
		},
	},

	{
		name = "strictly typed code without a filter",
		want = { "Wall:unfiltered-text" },
		scripts = {
			Wall = "type Post = { id: number, text: string }\nlocal remote: RemoteEvent = game.ReplicatedStorage:WaitForChild(\"Wall\") :: RemoteEvent\nlocal last: { [Player]: number } = {}\nremote.OnServerEvent:Connect(function(player: Player, words: unknown)\n\tif type(words) ~= \"string\" or os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\tlocal line: string = words :: string\n\tlocal post: Post, seen: { [string]: boolean }? = { id = 1, text = line }, nil\n\tlocal label = workspace.Wall.Gui.Label :: TextLabel\n\tlabel.Text = line :: string\nend)",
			Send = "local net: RemoteEvent = game.ReplicatedStorage:WaitForChild(\"Wall\") :: RemoteEvent\nbutton.Activated:Connect(function()\n\tnet:FireServer(box.Text :: string)\nend)",
		},
	},
	{
		name = "strictly typed code with a filter",
		want = {  },
		scripts = {
			Wall = "local Filter = require(script.Parent.Filter)\ntype Post = { id: number, text: string }\nlocal remote: RemoteEvent = game.ReplicatedStorage:WaitForChild(\"Wall\") :: RemoteEvent\nlocal last: { [Player]: number } = {}\nremote.OnServerEvent:Connect(function(player: Player, words: unknown)\n\tif type(words) ~= \"string\" or os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\tlocal line: string = Filter.clean(player, words)\n\tlocal post: Post, seen: { [string]: boolean }? = { id = 1, text = line }, nil\n\tlocal label = workspace.Wall.Gui.Label :: TextLabel\n\tlabel.Text = line :: string\nend)",
			Filter = "local Filter = {}\nfunction Filter.clean(player: Player, text: string): string\n\tlocal ok: boolean, result: any = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then result :: string else \"\"\nend\nreturn Filter",
			Send = "local net: RemoteEvent = game.ReplicatedStorage:WaitForChild(\"Wall\") :: RemoteEvent\nbutton.Activated:Connect(function()\n\tnet:FireServer(box.Text :: string)\nend)",
		},
	},
	{
		name = "a typed table of stores with one raw call",
		want = { "Stores:unprotected-save" },
		scripts = {
			Stores = "local Stores = {}\nlocal handles: { [string]: GlobalDataStore } = {\n\tClans = DataStoreService:GetDataStore(\"C\"),\n}\nfunction Stores.Add(name: string, key: string, by: number): number\n\treturn handles[name]:IncrementAsync(key, by)\nend\nreturn Stores",
			Clan = "local Stores = require(script.Parent.Stores)\nreturn function(clan: string)\n\treturn Stores.Add(\"Clans\", clan, 1)\nend",
		},
	},
	{
		name = "local functions handed to a retry object",
		want = {  },
		scripts = {
			Retry = "local Retry = {}\nRetry.__index = Retry\nfunction Retry.new(times)\n\treturn setmetatable({ times = times }, Retry)\nend\nfunction Retry:Call(work, ...)\n\tfor try = 1, self.times do\n\t\tlocal ok, result = pcall(work, ...)\n\t\tif ok then return true, result end\n\t\ttask.wait(try)\n\tend\n\treturn false, nil\nend\nreturn Retry",
			Data = "local Retry = require(script.Parent.Retry)\nlocal store = DataStoreService:GetDataStore(\"P\")\nlocal retry = Retry.new(4)\nlocal function read(key)\n\treturn store:GetAsync(key)\nend\nlocal Data = {}\nfunction Data.open(player)\n\tlocal ok, saved = retry:Call(read, player.UserId)\n\tif not ok then player:Kick(\"Try again\") end\n\treturn saved\nend\nreturn Data",
		},
	},
	{
		name = "a retry in another script around code from a third one",
		want = {  },
		scripts = {
			Retry = "local Retry = {}\nfunction Retry.run(work)\n\tlocal ok, result = pcall(work)\n\tif not ok then warn(result) end\n\treturn ok, result\nend\nreturn Retry",
			Raw = "local store = DataStoreService:GetDataStore(\"P\")\nlocal Raw = {}\nfunction Raw.fetch(key)\n\treturn store:GetAsync(key)\nend\nreturn Raw",
			Data = "local Retry = require(script.Parent.Retry)\nlocal Raw = require(script.Parent.Raw)\nreturn function(player)\n\tlocal ok, saved = Retry.run(function()\n\t\treturn Raw.fetch(player.UserId)\n\tend)\n\tif not ok then player:Kick(\"Try again\") end\n\treturn saved\nend",
		},
	},
	{
		name = "a limit in the middle of a router, given by name",
		want = {  },
		scripts = {
			Router = "local Router = {}\nlocal routes, checks = {}, {}\nfunction Router.on(action: string, callback)\n\troutes[action] = callback\nend\nfunction Router.use(check: (Player, string) -> boolean)\n\ttable.insert(checks, check)\nend\nremotes.Net.OnServerEvent:Connect(function(player: Player, action: string, ...)\n\tfor _, check in checks do\n\t\tif not check(player, action) then return end\n\tend\n\tlocal route = routes[action]\n\tif route then route(player, ...) end\nend)\nreturn Router",
			Limits = "local Router = require(script.Parent.Router)\nlocal Limits = {}\nlocal last: { [Player]: number } = {}\nfunction Limits.check(player: Player): boolean\n\tlocal now = os.clock()\n\tif last[player] and now - last[player] < 60 then return false end\n\tlast[player] = now\n\treturn true\nend\nfunction Limits.start()\n\tRouter.use(Limits.check)\nend\nreturn Limits",
			Shout = "local Router = require(script.Parent.Router)\nlocal Filter = require(script.Parent.Filter)\nRouter.on(\"Shout\", function(player: Player, text: string)\n\tlocal clean = Filter.clean(player, text)\n\tremotes.Shouts:FireAllClients(clean)\nend)",
			Filter = "local Filter = {}\nfunction Filter.clean(player: Player, text: string): string\n\tlocal ok: boolean, result: any = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then result :: string else \"\"\nend\nreturn Filter",
		},
	},
	{
		name = "a report that travels through two services before the kick",
		want = { "Safety:client-kick via Safety > Safety > Worker" },
		scripts = {
			Safety = "local Kit = require(game.ReplicatedStorage.Kit)\nlocal Safety = Kit.CreateService({ Name = \"Safety\", Client = {}, waiting = {} })\nfunction Safety:Open(sender, badId)\n\tif type(badId) ~= \"number\" or badId == sender.UserId then return false end\n\ttable.insert(self.waiting, { badId = badId, senderId = sender.UserId })\n\treturn true\nend\nfunction Safety:Take()\n\treturn table.remove(self.waiting, 1)\nend\nfunction Safety.Client:Report(player, badId)\n\treturn self.Server:Open(player, badId)\nend\nreturn Safety",
			Worker = "local Kit = require(game.ReplicatedStorage.Kit)\nlocal Worker = Kit.CreateService({ Name = \"Worker\" })\nfunction Worker:Handle(case)\n\tlocal bad = Players:GetPlayerByUserId(case.badId)\n\tif bad then\n\t\tbad:Kick(\"Bye\")\n\tend\nend\nfunction Worker:KitStart()\n\tlocal Safety = Kit.GetService(\"Safety\")\n\twhile true do\n\t\tlocal case = Safety:Take()\n\t\tif case then self:Handle(case) end\n\t\ttask.wait(1)\n\tend\nend\nreturn Worker",
			Kit = "local Kit = {}\nlocal all = {}\nfunction Kit.CreateService(service)\n\tall[service.Name] = service\n\treturn service\nend\nfunction Kit.GetService(name)\n\treturn all[name]\nend\nreturn Kit",
		},
	},
	{
		name = "jobs by name, where one destroys what the player picked",
		want = { "Build:client-delete via Build > Jobs > Jobs" },
		scripts = {
			Build = "local Jobs = require(script.Parent.Jobs)\nlocal Build = {}\nfunction Build.Remove(player, house)\n\tif typeof(house) ~= \"Instance\" or house:GetAttribute(\"Busy\") then return end\n\thouse:SetAttribute(\"Busy\", true)\n\tJobs.Push(\"clear\", house)\nend\nfunction Build.Init()\n\tremotes.Remove.OnServerEvent:Connect(Build.Remove)\nend\nreturn Build",
			Jobs = "local Jobs = {}\nlocal jobs, run = {}, {}\nfunction run.clear(job)\n\tlocal target = job.target\n\tif not target.Parent then return end\n\ttask.delay(1, function()\n\t\ttarget:Destroy()\n\tend)\nend\nfunction Jobs.Push(kind, target)\n\ttable.insert(jobs, { kind = kind, target = target })\nend\nfunction Jobs.Step()\n\tlocal job = table.remove(jobs)\n\tif job then run[job.kind](job) end\nend\nreturn Jobs",
		},
	},
	{
		name = "a request object that carries the text to another script",
		want = { "Gate:unfiltered-text via Gate > House > Board" },
		scripts = {
			Gate = "local House = require(script.Parent.House)\nlocal Ask = require(script.Parent.Ask)\nlocal last = {}\nlocal routes = {\n\tSell = House.Sell,\n\tStop = House.Stop,\n}\nremotes.Market.OnServerInvoke = function(player, raw)\n\tif os.clock() - (last[player] or 0) < 1 then return end\n\tlast[player] = os.clock()\n\tlocal ask = Ask.new(player, raw)\n\tif not ask then return end\n\treturn routes[ask.kind](ask)\nend",
			Ask = "local Ask = {}\nAsk.__index = Ask\nfunction Ask.new(player, raw)\n\tif type(raw) ~= \"table\" then return nil end\n\tlocal self = setmetatable({ player = player, kind = raw.kind, fields = {} }, Ask)\n\tfor name, value in raw.body do\n\t\tself.fields[name] = value\n\tend\n\treturn self\nend\nfunction Ask:Get(name)\n\treturn self.fields[name]\nend\nreturn Ask",
			House = "local Board = require(script.Parent.Board)\nlocal Tidy = require(script.Parent.Tidy)\nlocal House = {}\nfunction House.Sell(ask)\n\tlocal offer = { seller = ask.player, blurb = Tidy.clean(ask:Get(\"blurb\")) }\n\tBoard.add(offer)\nend\nfunction House.Stop(ask)\n\tprint(ask.player)\nend\nreturn House",
			Tidy = "local Tidy = {}\nfunction Tidy.clean(text)\n\tlocal clean = string.gsub(text, \"%s+\", \" \")\n\treturn clean\nend\nreturn Tidy",
			Board = "local Board = {}\nlocal function view(offer)\n\treturn { seller = offer.seller.Name, blurb = offer.blurb }\nend\nfunction Board.add(offer)\n\tfeed:FireAllClients(\"Add\", view(offer))\nend\nreturn Board",
		},
	},

	{
		name = "a helper in a third script lets negative numbers through",
		want = { "Remotes:client-amount via Remotes > Shop" },
		scripts = {
			Remotes = "local Shop = require(script.Parent.Shop)\nremotes.Buy.OnServerEvent:Connect(function(player, count)\n\tShop.buy(player, count)\nend)",
			Shop = "local Numbers = require(script.Parent.Numbers)\nlocal Shop = {}\nfunction Shop.buy(player, count)\n\tlocal amount = Numbers.whole(count)\n\tif not amount then return end\n\tplayer.leaderstats.Coins.Value -= amount * 10\nend\nreturn Shop",
			Numbers = "local Numbers = {}\nfunction Numbers.whole(value)\n\tif type(value) ~= \"number\" then return nil end\n\treturn math.floor(value)\nend\nreturn Numbers",
		},
	},
	{
		name = "a helper in a third script that stops negative numbers",
		want = {  },
		scripts = {
			Remotes = "local Shop = require(script.Parent.Shop)\nremotes.Buy.OnServerEvent:Connect(function(player, count)\n\tShop.buy(player, count)\nend)",
			Shop = "local Numbers = require(script.Parent.Numbers)\nlocal Shop = {}\nfunction Shop.buy(player, count)\n\tlocal amount = Numbers.whole(count)\n\tif not amount then return end\n\tplayer.leaderstats.Coins.Value -= amount * 10\nend\nreturn Shop",
			Numbers = "local Numbers = {}\nfunction Numbers.whole(value)\n\tif type(value) ~= \"number\" or value < 1 then return nil end\n\treturn math.floor(value)\nend\nreturn Numbers",
		},
	},
	{
		name = "a helper in a third script that uses the number to look up a price",
		want = {  },
		scripts = {
			Remotes = "local Shop = require(script.Parent.Shop)\nremotes.Buy.OnServerEvent:Connect(function(player, count)\n\tShop.buy(player, count)\nend)",
			Shop = "local Numbers = require(script.Parent.Numbers)\nlocal Shop = {}\nfunction Shop.buy(player, count)\n\tlocal amount = Numbers.whole(count)\n\tif not amount then return end\n\tplayer.leaderstats.Coins.Value -= amount * 10\nend\nreturn Shop",
			Numbers = "local Numbers = {}\nlocal PRICES = { 5, 10, 25 }\nfunction Numbers.whole(value)\n\treturn PRICES[value]\nend\nreturn Numbers",
		},
	},

	{
		name = "a network wrapper, a saved name and a banner",
		want = { "Boats:unfiltered-text via Boats > News > Wire" },
		scripts = {
			Wire = "local Wire = {}\nWire.__index = Wire\nfunction Wire.event(name)\n\treturn setmetatable({ remote = folder:WaitForChild(name) }, Wire)\nend\nfunction Wire.listen(self, fn)\n\treturn self.remote.OnServerEvent:Connect(function(player, ...)\n\t\tif self:valid(...) then\n\t\t\tfn(player, ...)\n\t\tend\n\tend)\nend\nfunction Wire.valid(self, ...)\n\treturn select(\"#\", ...) < 5\nend\nfunction Wire.sendAll(self, ...)\n\tself.remote:FireAllClients(...)\nend\nreturn Wire",
			Packets = "local Wire = require(script.Parent.Wire)\nreturn { Rename = Wire.event(\"Rename\"), Banner = Wire.event(\"Banner\") }",
			Boats = "local Packets = require(game.ReplicatedStorage.Packets)\nlocal Data = require(script.Parent.Data)\nlocal Boats = {}\nlocal last = {}\nfunction Boats.Rename(player, name)\n\tif os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\tlocal data = Data.Get(player)\n\tdata.boatName = name\nend\nfunction Boats.Start()\n\tPackets.Rename:listen(Boats.Rename)\nend\nreturn Boats",
			News = "local Packets = require(game.ReplicatedStorage.Packets)\nlocal Data = require(script.Parent.Data)\nlocal News = {}\nfunction News.Won(player)\n\tlocal data = Data.Get(player)\n\tlocal boat = if data.boatName ~= \"\" then data.boatName else \"a boat\"\n\tPackets.Banner:sendAll(player.DisplayName .. \" won with \" .. boat)\nend\nreturn News",
			Data = "local Data = {}\nlocal all = {}\nfunction Data.Get(player)\n\treturn all[player]\nend\nreturn Data",
		},
	},
	{
		name = "a network wrapper with a filtered name",
		want = {  },
		scripts = {
			Wire = "local Wire = {}\nWire.__index = Wire\nfunction Wire.event(name)\n\treturn setmetatable({ remote = folder:WaitForChild(name) }, Wire)\nend\nfunction Wire.listen(self, fn)\n\treturn self.remote.OnServerEvent:Connect(function(player, ...)\n\t\tif self:valid(...) then\n\t\t\tfn(player, ...)\n\t\tend\n\tend)\nend\nfunction Wire.valid(self, ...)\n\treturn select(\"#\", ...) < 5\nend\nfunction Wire.sendAll(self, ...)\n\tself.remote:FireAllClients(...)\nend\nreturn Wire",
			Packets = "local Wire = require(script.Parent.Wire)\nreturn { Rename = Wire.event(\"Rename\"), Banner = Wire.event(\"Banner\") }",
			Boats = "local Packets = require(game.ReplicatedStorage.Packets)\nlocal Data = require(script.Parent.Data)\nlocal Filter = require(script.Parent.Filter)\nlocal Boats = {}\nlocal last = {}\nfunction Boats.Rename(player, name)\n\tif os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\tlocal data = Data.Get(player)\n\tdata.boatName = Filter.clean(player, name)\nend\nfunction Boats.Start()\n\tPackets.Rename:listen(Boats.Rename)\nend\nreturn Boats",
			News = "local Packets = require(game.ReplicatedStorage.Packets)\nlocal Data = require(script.Parent.Data)\nlocal News = {}\nfunction News.Won(player)\n\tlocal data = Data.Get(player)\n\tlocal boat = if data.boatName ~= \"\" then data.boatName else \"a boat\"\n\tPackets.Banner:sendAll(player.DisplayName .. \" won with \" .. boat)\nend\nreturn News",
			Data = "local Data = {}\nlocal all = {}\nfunction Data.Get(player)\n\treturn all[player]\nend\nreturn Data",
			Filter = "local Filter = {}\nfunction Filter.clean(player, text)\n\tlocal ok, result = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then result else \"\"\nend\nreturn Filter",
		},
	},
	{
		name = "a weight from the player that is sold later",
		want = { "Dig:client-amount via Dig > Sell > Data" },
		scripts = {
			Wire = "local Wire = {}\nWire.__index = Wire\nfunction Wire.event(name)\n\treturn setmetatable({ remote = folder:WaitForChild(name) }, Wire)\nend\nfunction Wire.listen(self, fn)\n\treturn self.remote.OnServerEvent:Connect(function(player, ...)\n\t\tif self:valid(...) then\n\t\t\tfn(player, ...)\n\t\tend\n\tend)\nend\nfunction Wire.valid(self, ...)\n\treturn select(\"#\", ...) < 5\nend\nfunction Wire.sendAll(self, ...)\n\tself.remote:FireAllClients(...)\nend\nreturn Wire",
			Packets = "local Wire = require(script.Parent.Wire)\nreturn { Rename = Wire.event(\"Rename\"), Banner = Wire.event(\"Banner\") }",
			Dig = "local Packets = require(game.ReplicatedStorage.Packets)\nlocal Data = require(script.Parent.Data)\nlocal Dig = {}\nfunction Dig.Found(player, weight)\n\tif type(weight) ~= \"number\" or weight <= 0 then return end\n\tlocal data = Data.Get(player)\n\ttable.insert(data.bag, { kilos = math.floor(weight) })\nend\nfunction Dig.Start()\n\tPackets.Rename:listen(Dig.Found)\nend\nreturn Dig",
			Sell = "local Data = require(script.Parent.Data)\nlocal Sell = {}\nfunction Sell.all(player)\n\tlocal total = 0\n\tfor _, item in Data.Get(player).bag do\n\t\ttotal += item.kilos * 3\n\tend\n\tData.AddCoins(player, math.floor(total))\nend\nreturn Sell",
			Data = "local Data = {}\nlocal all = {}\nfunction Data.Get(player)\n\treturn all[player]\nend\nfunction Data.AddCoins(player, amount)\n\tall[player].coins += amount\nend\nreturn Data",
		},
	},
	{
		name = "a limited weight that is sold later",
		want = {  },
		scripts = {
			Wire = "local Wire = {}\nWire.__index = Wire\nfunction Wire.event(name)\n\treturn setmetatable({ remote = folder:WaitForChild(name) }, Wire)\nend\nfunction Wire.listen(self, fn)\n\treturn self.remote.OnServerEvent:Connect(function(player, ...)\n\t\tif self:valid(...) then\n\t\t\tfn(player, ...)\n\t\tend\n\tend)\nend\nfunction Wire.valid(self, ...)\n\treturn select(\"#\", ...) < 5\nend\nfunction Wire.sendAll(self, ...)\n\tself.remote:FireAllClients(...)\nend\nreturn Wire",
			Packets = "local Wire = require(script.Parent.Wire)\nreturn { Rename = Wire.event(\"Rename\"), Banner = Wire.event(\"Banner\") }",
			Dig = "local Packets = require(game.ReplicatedStorage.Packets)\nlocal Data = require(script.Parent.Data)\nlocal Dig = {}\nfunction Dig.Found(player, weight)\n\tif type(weight) ~= \"number\" or weight <= 0 or weight > 90 then return end\n\tlocal data = Data.Get(player)\n\ttable.insert(data.bag, { kilos = math.floor(weight) })\nend\nfunction Dig.Start()\n\tPackets.Rename:listen(Dig.Found)\nend\nreturn Dig",
			Sell = "local Data = require(script.Parent.Data)\nlocal Sell = {}\nfunction Sell.all(player)\n\tlocal total = 0\n\tfor _, item in Data.Get(player).bag do\n\t\ttotal += item.kilos * 3\n\tend\n\tData.AddCoins(player, math.floor(total))\nend\nreturn Sell",
			Data = "local Data = {}\nlocal all = {}\nfunction Data.Get(player)\n\treturn all[player]\nend\nfunction Data.AddCoins(player, amount)\n\tall[player].coins += amount\nend\nreturn Data",
		},
	},
	{
		name = "handlers connected in a loop, without a time limit",
		want = { "Handlers:no-minute-limit", "Client:unheard-remote" },
		scripts = {
			Handlers = "local Radio = require(script.Parent.Radio)\nlocal handlers = {}\nfunction handlers.Talk(player, text)\n\tif type(text) == \"string\" then\n\t\tRadio.say(player, text)\n\tend\nend\nfunction handlers.Honk(player)\n\tprint(player)\nend\nlocal folder = game.ReplicatedStorage:WaitForChild(\"Events\")\nfor name, handler in handlers do\n\tfolder:WaitForChild(name).OnServerEvent:Connect(handler)\nend",
			Radio = "local Clean = require(script.Parent.Clean)\nlocal Radio = {}\nfunction Radio.say(player, text)\n\tlocal shown = Clean.forAll(player.UserId, text)\n\tif shown then\n\t\tworkspace:SetAttribute(\"Radio\", shown)\n\tend\nend\nreturn Radio",
			Clean = "local Clean = {}\nfunction Clean.forAll(id, text)\n\tlocal ok, shown = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, id):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then shown else nil\nend\nreturn Clean",
			Client = "local events = game.ReplicatedStorage:WaitForChild(\"Events\")\nbutton.Activated:Connect(function()\n\tevents.Talk:FireServer(box.Text)\n\tevents:WaitForChild(\"Cancel\"):FireServer()\nend)",
		},
	},
	{
		name = "handlers connected in a loop, all correct",
		want = {  },
		scripts = {
			Handlers = "local Radio = require(script.Parent.Radio)\nlocal handlers = {}\nfunction handlers.Talk(player, text)\n\tif type(text) == \"string\" then\n\t\tRadio.say(player, text)\n\tend\nend\nfunction handlers.Honk(player)\n\tprint(player)\nend\nlocal folder = game.ReplicatedStorage:WaitForChild(\"Events\")\nfor name, handler in handlers do\n\tfolder:WaitForChild(name).OnServerEvent:Connect(handler)\nend",
			Radio = "local Clean = require(script.Parent.Clean)\nlocal Radio = {}\nlocal last = {}\nfunction Radio.say(player, text)\n\tif os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\tlocal shown = Clean.forAll(player.UserId, text)\n\tif shown then\n\t\tworkspace:SetAttribute(\"Radio\", shown)\n\tend\nend\nreturn Radio",
			Clean = "local Clean = {}\nfunction Clean.forAll(id, text)\n\tlocal ok, shown = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, id):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then shown else nil\nend\nreturn Clean",
			Client = "local events = game.ReplicatedStorage:WaitForChild(\"Events\")\nbutton.Activated:Connect(function()\n\tevents.Talk:FireServer(box.Text)\n\tevents:WaitForChild(\"Honk\"):FireServer()\nend)",
		},
	},
	{
		name = "pay kept in a value object and paid out by another script",
		want = { "Shift:client-amount via Shift > Payday" },
		scripts = {
			Shift = "rs.Done.OnServerEvent:Connect(function(plr, boxes)\n\tlocal hidden = plr:FindFirstChild(\"Hidden\")\n\tif not hidden or type(boxes) ~= \"number\" then return end\n\thidden.Pending.Value = hidden.Pending.Value + boxes * 5\nend)",
			Payday = "while true do\n\twait(60)\n\tfor i, plr in pairs(game.Players:GetPlayers()) do\n\t\tlocal hidden = plr:FindFirstChild(\"Hidden\")\n\t\tplr.leaderstats.Money.Value = plr.leaderstats.Money.Value + hidden.Pending.Value\n\t\thidden.Pending.Value = 0\n\tend\nend",
		},
	},
	{
		name = "pay kept in a value object, counted by the server",
		want = {  },
		scripts = {
			Shift = "rs.Done.OnServerEvent:Connect(function(plr, boxes)\n\tlocal hidden = plr:FindFirstChild(\"Hidden\")\n\tif not hidden or type(boxes) ~= \"number\" then return end\n\thidden.Pending.Value = hidden.Pending.Value + hidden.Boxes.Value * 5\n\thidden.LastGuess.Value = boxes\nend)",
			Payday = "while true do\n\twait(60)\n\tfor i, plr in pairs(game.Players:GetPlayers()) do\n\t\tlocal hidden = plr:FindFirstChild(\"Hidden\")\n\t\tplr.leaderstats.Money.Value = plr.leaderstats.Money.Value + hidden.Pending.Value\n\t\thidden.Pending.Value = 0\n\tend\nend",
		},
	},
	{
		name = "a wanted tool in a value object, given by another script",
		want = { "Locker:free-item via Locker > Giver" },
		scripts = {
			Locker = "local tools = game.ServerStorage.Tools\nrs.Open.OnServerEvent:Connect(function(plr, thing)\n\tlocal hidden = plr:FindFirstChild(\"Hidden\")\n\tif not hidden or type(thing) ~= \"string\" then return end\n\tlocal tool = tools:FindFirstChild(thing)\n\tif tool then\n\t\thidden.Wanted.Value = tool\n\tend\nend)",
			Giver = "local function hasTool(plr, name)\n\treturn plr.Backpack:FindFirstChild(name) ~= nil\nend\ngame.Players.PlayerAdded:Connect(function(plr)\n\tlocal wanted = plr:WaitForChild(\"Hidden\"):WaitForChild(\"Wanted\")\n\twanted.Changed:Connect(function(tool)\n\t\tif tool == nil then return end\n\t\tif not hasTool(plr, tool.Name) then\n\t\t\tlocal copy = tool:Clone()\n\t\t\tcopy.Parent = plr.Backpack\n\t\tend\n\tend)\nend)",
		},
	},
	{
		name = "a wanted tool that the player owns",
		want = {  },
		scripts = {
			Locker = "local tools = game.ServerStorage.Tools\nrs.Open.OnServerEvent:Connect(function(plr, thing)\n\tlocal hidden = plr:FindFirstChild(\"Hidden\")\n\tif not hidden or type(thing) ~= \"string\" then return end\n\tlocal tool = tools:FindFirstChild(thing)\n\tif tool and plr.OwnedItems:FindFirstChild(thing) then\n\t\thidden.Wanted.Value = tool\n\tend\nend)",
			Giver = "local function hasTool(plr, name)\n\treturn plr.Backpack:FindFirstChild(name) ~= nil\nend\ngame.Players.PlayerAdded:Connect(function(plr)\n\tlocal wanted = plr:WaitForChild(\"Hidden\"):WaitForChild(\"Wanted\")\n\twanted.Changed:Connect(function(tool)\n\t\tif tool == nil then return end\n\t\tif not hasTool(plr, tool.Name) then\n\t\t\tlocal copy = tool:Clone()\n\t\t\tcopy.Parent = plr.Backpack\n\t\tend\n\tend)\nend)",
		},
	},
	{
		name = "raw text in a shared table, filtered only for the preview",
		want = { "Titles:unfiltered-text via Titles > Tags > Tags" },
		scripts = {
			Titles = "_G.Titles = {}\nlocal last = {}\nlocal function clean(player, text)\n\tlocal ok, result = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\tif ok then return result end\n\treturn nil\nend\nremotes.Title.OnServerEvent:Connect(function(player, text)\n\tif typeof(text) ~= \"string\" or tick() - (last[player] or 0) < 60 then return end\n\tlast[player] = tick()\n\tlocal filtered = clean(player, text)\n\tif filtered then\n\t\t_G.Titles[player.UserId] = text\n\t\tremotes.Preview:FireClient(player, filtered)\n\tend\nend)",
			Tags = "local function getTitle(player)\n\tlocal titles = _G.Titles\n\tif titles and titles[player.UserId] then\n\t\treturn titles[player.UserId]\n\tend\n\treturn \"New\"\nend\nwhile true do\n\twait(2)\n\tfor _, player in Players:GetPlayers() do\n\t\tplayer.Character.Head.Tag.Title.Text = getTitle(player)\n\tend\nend",
		},
	},
	{
		name = "filtered text in a shared table",
		want = {  },
		scripts = {
			Titles = "_G.Titles = {}\nlocal last = {}\nlocal function clean(player, text)\n\tlocal ok, result = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\tif ok then return result end\n\treturn nil\nend\nremotes.Title.OnServerEvent:Connect(function(player, text)\n\tif typeof(text) ~= \"string\" or tick() - (last[player] or 0) < 60 then return end\n\tlast[player] = tick()\n\tlocal filtered = clean(player, text)\n\tif filtered then\n\t\t_G.Titles[player.UserId] = filtered\n\tend\nend)",
			Tags = "local function getTitle(player)\n\tlocal titles = _G.Titles\n\treturn titles[player.UserId]\nend\nwhile true do\n\twait(2)\n\tfor _, player in Players:GetPlayers() do\n\t\tplayer.Character.Head.Tag.Title.Text = getTitle(player)\n\tend\nend",
		},
	},
	{
		name = "a shared function that starts a loop on every respawn",
		want = { "Setup:stacking-loop via Setup > Setup > Trail" },
		scripts = {
			Setup = "local function onSpawn(player, character)\n\ttask.wait(0.1)\n\t_G.StartTrail(character)\nend\nPlayers.PlayerAdded:Connect(function(player)\n\tplayer.CharacterAdded:Connect(function(character)\n\t\tonSpawn(player, character)\n\tend)\nend)",
			Trail = "_G.StartTrail = function(character)\n\tlocal hue = 0\n\tRunService.Heartbeat:Connect(function(dt)\n\t\thue += dt\n\t\tcharacter.Trail.Color = hue\n\tend)\nend",
		},
	},
	{
		name = "text read back with a getter from another script",
		want = { "MottoRemote:unfiltered-text via MottoRemote > Mottos > Mottos > Card" },
		scripts = {
			Mottos = "local Mottos = {}\nlocal mottos = {}\nfunction Mottos.set(player, motto)\n\tmottos[player] = motto\nend\nfunction Mottos.get(player)\n\treturn mottos[player]\nend\nreturn Mottos",
			MottoRemote = "local Mottos = require(script.Parent.Mottos)\nlocal last = {}\nremotes.Motto.OnServerEvent:Connect(function(player, motto)\n\tif type(motto) ~= \"string\" or os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\tMottos.set(player, motto)\nend)",
			Card = "local Mottos = require(script.Parent.Mottos)\nreturn function(gui, player)\n\tgui.Card.Line.Text = Mottos.get(player)\nend",
		},
	},
	{
		name = "filtered text read back with a getter",
		want = {  },
		scripts = {
			Mottos = "local Filter = require(script.Parent.Filter)\nlocal Mottos = {}\nlocal mottos = {}\nfunction Mottos.set(player, motto)\n\tmottos[player] = Filter.clean(player, motto)\nend\nfunction Mottos.get(player)\n\treturn mottos[player]\nend\nreturn Mottos",
			MottoRemote = "local Mottos = require(script.Parent.Mottos)\nlocal last = {}\nremotes.Motto.OnServerEvent:Connect(function(player, motto)\n\tif type(motto) ~= \"string\" or os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\tMottos.set(player, motto)\nend)",
			Card = "local Mottos = require(script.Parent.Mottos)\nreturn function(gui, player)\n\tgui.Card.Line.Text = Mottos.get(player)\nend",
			Filter = "local Filter = {}\nfunction Filter.clean(player, text)\n\tlocal ok, result = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then result else \"\"\nend\nreturn Filter",
		},
	},
	{
		name = "a subclass that never checks the distance",
		want = { "CastRemote:client-hit via CastRemote > Wizards > Spell > Curse" },
		scripts = {
			CastRemote = "local Wizards = require(script.Parent.Wizards)\nremotes.Cast.OnServerEvent:Connect(function(player, name, request)\n\tif type(name) ~= \"string\" or type(request) ~= \"table\" then return end\n\tWizards.cast(player, name, request)\nend)",
			Wizards = "local Wizards = {}\nlocal wizards = {}\nfunction Wizards.cast(player, name, request)\n\tlocal wizard = wizards[player]\n\tlocal spell = wizard and wizard.spells[name]\n\tif spell then\n\t\tspell:Cast(request)\n\tend\nend\nreturn Wizards",
			Spell = "local Spell = {}\nSpell.__index = Spell\nfunction Spell.extend(name)\n\tlocal class = setmetatable({}, { __index = Spell })\n\tclass.__index = class\n\treturn class\nend\nfunction Spell:CanCast()\n\treturn os.clock() >= self.readyAt\nend\nfunction Spell:Cast(request)\n\tif not self:CanCast() then return end\n\tself.readyAt = os.clock() + 3\n\tself:Perform(request)\nend\nfunction Spell:Perform(request)\n\terror(\"no Perform\")\nend\nreturn Spell",
			Curse = "local Spell = require(script.Parent.Spell)\nlocal Curse = Spell.extend(\"Curse\")\nfunction Curse:Perform(request)\n\tlocal target = request.target\n\tif typeof(target) ~= \"Instance\" then return end\n\tlocal humanoid = target:FindFirstChildOfClass(\"Humanoid\")\n\tif humanoid then\n\t\thumanoid:TakeDamage(20)\n\tend\nend\nreturn Curse",
		},
	},
	{
		name = "a subclass that checks the distance",
		want = {  },
		scripts = {
			CastRemote = "local Wizards = require(script.Parent.Wizards)\nremotes.Cast.OnServerEvent:Connect(function(player, name, request)\n\tif type(name) ~= \"string\" or type(request) ~= \"table\" then return end\n\tWizards.cast(player, name, request)\nend)",
			Wizards = "local Wizards = {}\nlocal wizards = {}\nfunction Wizards.cast(player, name, request)\n\tlocal wizard = wizards[player]\n\tlocal spell = wizard and wizard.spells[name]\n\tif spell then\n\t\tspell:Cast(request)\n\tend\nend\nreturn Wizards",
			Spell = "local Spell = {}\nSpell.__index = Spell\nfunction Spell.extend(name)\n\tlocal class = setmetatable({}, { __index = Spell })\n\tclass.__index = class\n\treturn class\nend\nfunction Spell:CanCast()\n\treturn os.clock() >= self.readyAt\nend\nfunction Spell:Cast(request)\n\tif not self:CanCast() then return end\n\tself.readyAt = os.clock() + 3\n\tself:Perform(request)\nend\nfunction Spell:Perform(request)\n\terror(\"no Perform\")\nend\nreturn Spell",
			Curse = "local Spell = require(script.Parent.Spell)\nlocal Curse = Spell.extend(\"Curse\")\nfunction Curse:Perform(request)\n\tlocal target = request.target\n\tif typeof(target) ~= \"Instance\" or (target:GetPivot().Position - self.owner.Position).Magnitude > 30 then return end\n\tlocal humanoid = target:FindFirstChildOfClass(\"Humanoid\")\n\tif humanoid then\n\t\thumanoid:TakeDamage(20)\n\tend\nend\nreturn Curse",
		},
	},
	{
		name = "a kick command that forgot the permission field",
		want = { "Kick:client-kick" },
		scripts = {
			Dispatcher = "local Ranks = require(script.Parent.Ranks)\nlocal Dispatcher = {}\nlocal commands = {}\nfunction Dispatcher.load(folder)\n\tfor _, module in folder:GetChildren() do\n\t\tlocal command = require(module)\n\t\tcommands[command.Name] = command\n\tend\nend\nfunction Dispatcher.run(executor, name, args)\n\tlocal command = commands[name]\n\tif not command then return end\n\tif command.Permission and not Ranks.has(executor, command.Permission) then return end\n\tlocal ok, answer = pcall(command.Run, executor, args)\n\tif not ok then warn(answer) end\nend\nreturn Dispatcher",
			CommandRemote = "local Dispatcher = require(script.Parent.Dispatcher)\nremotes.Command.OnServerEvent:Connect(function(player, line)\n\tif type(line) ~= \"string\" then return end\n\tlocal words = string.split(line, \" \")\n\tDispatcher.run(player, table.remove(words, 1), words)\nend)",
			Kick = "return {\n\tName = \"kick\",\n\tGroup = \"Moderator\",\n\tRun = function(executor, args)\n\t\tlocal target = Players:FindFirstChild(args[1])\n\t\tif target then\n\t\t\ttarget:Kick(\"Bye\")\n\t\tend\n\tend,\n}",
			Ranks = "local Ranks = {}\nfunction Ranks.has(player, rank)\n\treturn player:GetRankInGroup(1) >= LEVELS[rank]\nend\nreturn Ranks",
		},
	},
	{
		name = "a kick command with the permission field",
		want = {  },
		scripts = {
			Dispatcher = "local Ranks = require(script.Parent.Ranks)\nlocal Dispatcher = {}\nlocal commands = {}\nfunction Dispatcher.load(folder)\n\tfor _, module in folder:GetChildren() do\n\t\tlocal command = require(module)\n\t\tcommands[command.Name] = command\n\tend\nend\nfunction Dispatcher.run(executor, name, args)\n\tlocal command = commands[name]\n\tif not command then return end\n\tif command.Permission and not Ranks.has(executor, command.Permission) then return end\n\tlocal ok, answer = pcall(command.Run, executor, args)\n\tif not ok then warn(answer) end\nend\nreturn Dispatcher",
			CommandRemote = "local Dispatcher = require(script.Parent.Dispatcher)\nremotes.Command.OnServerEvent:Connect(function(player, line)\n\tif type(line) ~= \"string\" then return end\n\tlocal words = string.split(line, \" \")\n\tDispatcher.run(player, table.remove(words, 1), words)\nend)",
			Kick = "return {\n\tName = \"kick\",\n\tPermission = \"Moderator\",\n\tRun = function(executor, args)\n\t\tlocal target = Players:FindFirstChild(args[1])\n\t\tif target then\n\t\t\ttarget:Kick(\"Bye\")\n\t\tend\n\tend,\n}",
			Ranks = "local Ranks = {}\nfunction Ranks.has(player, rank)\n\treturn player:GetRankInGroup(1) >= LEVELS[rank]\nend\nreturn Ranks",
		},
	},
	{
		name = "a shout command without a time limit",
		want = { "Shout:no-minute-limit" },
		scripts = {
			Dispatcher = "local Ranks = require(script.Parent.Ranks)\nlocal Dispatcher = {}\nlocal commands = {}\nfunction Dispatcher.load(folder)\n\tfor _, module in folder:GetChildren() do\n\t\tlocal command = require(module)\n\t\tcommands[command.Name] = command\n\tend\nend\nfunction Dispatcher.run(executor, name, args)\n\tlocal command = commands[name]\n\tif not command then return end\n\tif command.Permission and not Ranks.has(executor, command.Permission) then return end\n\tlocal ok, answer = pcall(command.Run, executor, args)\n\tif not ok then warn(answer) end\nend\nreturn Dispatcher",
			CommandRemote = "local Dispatcher = require(script.Parent.Dispatcher)\nremotes.Command.OnServerEvent:Connect(function(player, line)\n\tif type(line) ~= \"string\" then return end\n\tlocal words = string.split(line, \" \")\n\tDispatcher.run(player, table.remove(words, 1), words)\nend)",
			Shout = "local last = {}\nreturn {\n\tName = \"shout\",\n\tRun = function(executor, args)\n\t\tlocal message = table.concat(args, \" \")\n\t\tlocal ok, clean = pcall(function()\n\t\t\treturn TextService:FilterStringAsync(message, executor.UserId):GetNonChatStringForBroadcastAsync()\n\t\tend)\n\t\tif ok then\n\t\t\tremotes.Shout:FireAllClients(clean)\n\t\tend\n\tend,\n}",
			Ranks = "local Ranks = {}\nfunction Ranks.has(player, rank)\n\treturn player:GetRankInGroup(1) >= LEVELS[rank]\nend\nreturn Ranks",
		},
	},
	{
		name = "a shout command with a time limit",
		want = {  },
		scripts = {
			Dispatcher = "local Ranks = require(script.Parent.Ranks)\nlocal Dispatcher = {}\nlocal commands = {}\nfunction Dispatcher.load(folder)\n\tfor _, module in folder:GetChildren() do\n\t\tlocal command = require(module)\n\t\tcommands[command.Name] = command\n\tend\nend\nfunction Dispatcher.run(executor, name, args)\n\tlocal command = commands[name]\n\tif not command then return end\n\tif command.Permission and not Ranks.has(executor, command.Permission) then return end\n\tlocal ok, answer = pcall(command.Run, executor, args)\n\tif not ok then warn(answer) end\nend\nreturn Dispatcher",
			CommandRemote = "local Dispatcher = require(script.Parent.Dispatcher)\nremotes.Command.OnServerEvent:Connect(function(player, line)\n\tif type(line) ~= \"string\" then return end\n\tlocal words = string.split(line, \" \")\n\tDispatcher.run(player, table.remove(words, 1), words)\nend)",
			Shout = "local last = {}\nreturn {\n\tName = \"shout\",\n\tRun = function(executor, args)\n\t\tif os.clock() - (last[executor] or 0) < 60 then return end\n\t\tlast[executor] = os.clock()\n\t\tlocal message = table.concat(args, \" \")\n\t\tlocal ok, clean = pcall(function()\n\t\t\treturn TextService:FilterStringAsync(message, executor.UserId):GetNonChatStringForBroadcastAsync()\n\t\tend)\n\t\tif ok then\n\t\t\tremotes.Shout:FireAllClients(clean)\n\t\tend\n\tend,\n}",
			Ranks = "local Ranks = {}\nfunction Ranks.has(player, rank)\n\treturn player:GetRankInGroup(1) >= LEVELS[rank]\nend\nreturn Ranks",
		},
	},
	{
		name = "one caller forgets the safe version",
		want = { "Autosave:unprotected-save via Autosave > Store" },
		scripts = {
			Store = "local Store = {}\nlocal store = DataStoreService:GetDataStore(\"V5\")\nfunction Store.write(id, data)\n\tstore:SetAsync(id, data)\nend\nfunction Store.tryWrite(id, data)\n\tlocal ok, problem = pcall(Store.write, id, data)\n\tif not ok then warn(problem) end\n\treturn ok\nend\nreturn Store",
			Leave = "local Store = require(script.Parent.Store)\ngame.Players.PlayerRemoving:Connect(function(player)\n\tStore.tryWrite(player.UserId, data[player])\nend)\ngame:BindToClose(function() task.wait(3) end)",
			Autosave = "local Store = require(script.Parent.Store)\nwhile true do\n\ttask.wait(60)\n\tfor player, saved in data do\n\t\tStore.write(player.UserId, saved)\n\tend\nend",
		},
	},
	{
		name = "every caller uses the safe version",
		want = {  },
		scripts = {
			Store = "local Store = {}\nlocal store = DataStoreService:GetDataStore(\"V5\")\nfunction Store.write(id, data)\n\tstore:SetAsync(id, data)\nend\nfunction Store.tryWrite(id, data)\n\tlocal ok, problem = pcall(Store.write, id, data)\n\tif not ok then warn(problem) end\n\treturn ok\nend\nreturn Store",
			Leave = "local Store = require(script.Parent.Store)\ngame.Players.PlayerRemoving:Connect(function(player)\n\tStore.tryWrite(player.UserId, data[player])\nend)\ngame:BindToClose(function() task.wait(3) end)",
			Autosave = "local Store = require(script.Parent.Store)\nwhile true do\n\ttask.wait(60)\n\tfor player, saved in data do\n\t\tpcall(Store.write, player.UserId, saved)\n\t\ttask.spawn(function()\n\t\t\tlocal ok = pcall(function()\n\t\t\t\tStore.write(player.UserId, saved)\n\t\t\tend)\n\t\t\tprint(ok)\n\t\tend)\n\tend\nend",
		},
	},
	{
		name = "a component found by its tag gives items for free",
		want = { "Snacks:free-item via Snacks > SnackMachine" },
		scripts = {
			Snacks = "local Tags = require(game.ReplicatedStorage.Tags)\nremotes.Sample.OnServerEvent:Connect(function(player, model, item)\n\tlocal machine = Tags.get(\"SnackMachine\", model)\n\tif machine and type(item) == \"string\" then\n\t\tmachine:Drop(player, item)\n\tend\nend)",
			SnackMachine = "local Machine = { Tag = \"SnackMachine\" }\nMachine.__index = Machine\nfunction Machine:Drop(player, item)\n\tlocal template = game.ServerStorage.Snacks:FindFirstChild(item)\n\tif not template then return false end\n\ttemplate:Clone().Parent = player.Backpack\n\treturn true\nend\nfunction Machine:Buy(player, item)\n\tif Wallet.charge(player, PRICES[item]) then\n\t\tself:Drop(player, item)\n\tend\nend\nreturn Machine",
			Tags = "local Tags = {}\nlocal found = {}\nfunction Tags.get(tag, model)\n\treturn found[tag] and found[tag][model]\nend\nreturn Tags",
		},
	},
	{
		name = "a component found by its tag that charges first",
		want = {  },
		scripts = {
			Snacks = "local Tags = require(game.ReplicatedStorage.Tags)\nremotes.Buy.OnServerEvent:Connect(function(player, model, item)\n\tlocal machine = Tags.get(\"SnackMachine\", model)\n\tif machine and type(item) == \"string\" then\n\t\tmachine:Buy(player, item)\n\tend\nend)",
			SnackMachine = "local Machine = { Tag = \"SnackMachine\" }\nMachine.__index = Machine\nfunction Machine:Drop(player, item)\n\tlocal template = game.ServerStorage.Snacks:FindFirstChild(item)\n\tif not template then return false end\n\ttemplate:Clone().Parent = player.Backpack\n\treturn true\nend\nfunction Machine:Buy(player, item)\n\tif Wallet.charge(player, PRICES[item]) then\n\t\tself:Drop(player, item)\n\tend\nend\nreturn Machine",
			Tags = "local Tags = {}\nlocal found = {}\nfunction Tags.get(tag, model)\n\treturn found[tag] and found[tag][model]\nend\nreturn Tags",
		},
	},
	{
		name = "a beginner hat shop that is correct",
		want = {  },
		scripts = {
			Hats = "local hats = game.ServerStorage.Hats\nrs.BuyHat.OnServerEvent:Connect(function(player, hatName)\n\tlocal hat = type(hatName) == \"string\" and hats:FindFirstChild(hatName)\n\tlocal data = player:FindFirstChild(\"Data\")\n\tif not hat or not data then return end\n\tlocal tickets = player.leaderstats.Tickets\n\tif tickets.Value >= hat.Price.Value then\n\t\ttickets.Value = tickets.Value - hat.Price.Value\n\t\tlocal owned = Instance.new(\"BoolValue\")\n\t\towned.Name = hat.Name\n\t\towned.Parent = data.Hats\n\tend\nend)\nrs.WearHat.OnServerEvent:Connect(function(player, hatName)\n\tlocal hat = type(hatName) == \"string\" and hats:FindFirstChild(hatName)\n\tlocal data = player:FindFirstChild(\"Data\")\n\tif not hat or not data then return end\n\tif data.Hats:FindFirstChild(hat.Name) and not player.Backpack:FindFirstChild(hat.Name) then\n\t\tlocal copy = hat:Clone()\n\t\tcopy.Parent = player.Backpack\n\tend\nend)",
		},
	},

	{
		name = "a gift with a limit on the rounded number, and only your own rides",
		want = {  },
		scripts = {
			Remotes = "local Park = require(script.Parent.Park)\nlocal handlers = {}\nfunction handlers.Gift(player, friend, amount)\n\tif typeof(friend) ~= \"Instance\" or type(amount) ~= \"number\" then return end\n\tlocal gift = math.floor(amount)\n\tlocal mine, theirs = Park.Of(player), Park.Of(friend)\n\tif mine == nil or theirs == nil or gift < 1 or gift > MAX_GIFT then return end\n\tif mine:Spend(gift) then\n\t\ttheirs:Earn(gift)\n\tend\nend\nfunction handlers.Remove(player, model)\n\tlocal park = Park.Of(player)\n\tif park == nil or typeof(model) ~= \"Instance\" then return end\n\tlocal ride = park:FromModel(model)\n\tif ride then\n\t\tpark:Remove(ride)\n\tend\nend\nfor name, handler in handlers do\n\tremotes[name].OnServerEvent:Connect(handler)\nend",
			Park = "local Park = {}\nPark.__index = Park\nlocal parks = {}\nfunction Park.Of(player)\n\treturn parks[player]\nend\nfunction Park:Earn(amount)\n\tself.money += amount\nend\nfunction Park:Spend(price)\n\tif price < 0 or self.money < price then return false end\n\tself.money -= price\n\treturn true\nend\nfunction Park:FromModel(model)\n\tfor _, ride in self.rides do\n\t\tif ride.model == model then return ride end\n\tend\n\treturn nil\nend\nfunction Park:Remove(ride)\n\tself.rides[ride.id] = nil\n\tride:Destroy()\nend\nreturn Park",
		},
	},
	{
		name = "routes with a guard that checks every argument",
		want = {  },
		scripts = {
			Net = "local Net = {}\nlocal guards = {}\nfunction Net.Guard(fn)\n\ttable.insert(guards, fn)\nend\nfunction Net.Route(name, handler)\n\teventFor(name).OnServerEvent:Connect(function(player, ...)\n\t\tlocal arguments = { ... }\n\t\tfor _, guard in guards do\n\t\t\tif not guard(player, name, arguments) then return end\n\t\tend\n\t\thandler(player, table.unpack(arguments))\n\tend)\nend\nreturn Net",
			Sell = "local Net = require(script.Parent.Net)\nlocal Sell = {}\nfunction Sell.Sell(player, ore, count)\n\tlocal ores = data[player].ores\n\tif (ores[ore] or 0) < count then return end\n\tores[ore] -= count\n\tplayer.leaderstats.Coins.Value += VALUE[ore] * count\nend\nfunction Sell.Init()\n\tNet.Route(\"Sell\", Sell.Sell)\nend\nreturn Sell",
			Guards = "local Net = require(script.Parent.Net)\nlocal Shapes = require(script.Parent.Shapes)\nlocal Guards = {}\nfunction Guards.Shape(player, route, arguments)\n\tfor index, check in Shapes[route] do\n\t\tif not check(arguments[index]) then return false end\n\tend\n\treturn true\nend\nfunction Guards.Init()\n\tNet.Guard(Guards.Shape)\nend\nreturn Guards",
		},
	},
	{
		name = "routes with a guard that only counts requests",
		want = { "Sell:client-amount" },
		scripts = {
			Net = "local Net = {}\nlocal guards = {}\nfunction Net.Guard(fn)\n\ttable.insert(guards, fn)\nend\nfunction Net.Route(name, handler)\n\teventFor(name).OnServerEvent:Connect(function(player, ...)\n\t\tlocal arguments = { ... }\n\t\tfor _, guard in guards do\n\t\t\tif not guard(player, name, arguments) then return end\n\t\tend\n\t\thandler(player, table.unpack(arguments))\n\tend)\nend\nreturn Net",
			Sell = "local Net = require(script.Parent.Net)\nlocal Sell = {}\nfunction Sell.Sell(player, ore, count)\n\tlocal ores = data[player].ores\n\tif (ores[ore] or 0) < count then return end\n\tores[ore] -= count\n\tplayer.leaderstats.Coins.Value += VALUE[ore] * count\nend\nfunction Sell.Init()\n\tNet.Route(\"Sell\", Sell.Sell)\nend\nreturn Sell",
			Guards = "local Net = require(script.Parent.Net)\nlocal Shapes = require(script.Parent.Shapes)\nlocal Guards = {}\nfunction Guards.Rate(player, route, arguments)\n\tcounts[player] = (counts[player] or 0) + 1\n\treturn counts[player] < 60\nend\nfunction Guards.Init()\n\tNet.Guard(Guards.Rate)\nend\nreturn Guards",
		},
	},
	{
		name = "equipment that anybody can take",
		want = { "Remotes:free-item via Remotes > Equipment" },
		scripts = {
			Remotes = "local Equipment = require(script.Parent.Equipment)\nremotes.Take.OnServerEvent:Connect(function(player, itemName)\n\tif type(itemName) ~= \"string\" then return end\n\tEquipment:Give(player, itemName)\nend)",
			Equipment = "local Equipment = { templates = {} }\nfunction Equipment:IsHolding(player, itemName)\n\tlocal backpack = player:FindFirstChildOfClass(\"Backpack\")\n\treturn backpack ~= nil and backpack:FindFirstChild(itemName) ~= nil\nend\nfunction Equipment:Give(player, itemName)\n\tlocal template = self.templates[itemName]\n\tlocal backpack = player:FindFirstChildOfClass(\"Backpack\")\n\tif template == nil or backpack == nil or self:IsHolding(player, itemName) then\n\t\treturn false\n\tend\n\ttemplate:Clone().Parent = backpack\n\treturn true\nend\nreturn Equipment",
		},
	},

	{
		name = "a negative offer in a trade",
		want = { "Trade:client-amount" },
		scripts = {
			Trade = "local Settle = require(script.Parent.Settle)\nlocal Trade = {}\nlocal sessions = {}\nremotes.Offer.OnServerEvent:Connect(function(player, amount)\n\tlocal session = sessions[player]\n\tif session == nil or type(amount) ~= \"number\" then return end\n\tlocal whole = math.floor(amount)\n\tif whole > data[player].coins then return end\n\tsession.offers[player].coins = whole\nend)\nfunction Trade.Confirm(player)\n\tSettle.apply(sessions[player])\nend\nreturn Trade",
			Settle = "local Settle = {}\nlocal function move(from, to, amount)\n\tif amount == 0 then\n\t\treturn\n\tend\n\tfrom.coins -= amount\n\tto.coins += amount\nend\nfunction Settle.apply(session)\n\tlocal a, b = session.a, session.b\n\tlocal offerA = session.offers[a]\n\tif not Pets.stillOwns(a, offerA.pets) then return false end\n\tif offerA.coins > data[a].coins then return false end\n\tmove(data[a], data[b], offerA.coins)\n\treturn true\nend\nreturn Settle",
		},
	},
	{
		name = "a trade offer that must be positive",
		want = {  },
		scripts = {
			Trade = "local Settle = require(script.Parent.Settle)\nlocal Trade = {}\nlocal sessions = {}\nremotes.Offer.OnServerEvent:Connect(function(player, amount)\n\tlocal session = sessions[player]\n\tif session == nil or type(amount) ~= \"number\" then return end\n\tlocal whole = math.floor(amount)\n\tif whole > data[player].coins or whole < 0 then return end\n\tsession.offers[player].coins = whole\nend)\nfunction Trade.Confirm(player)\n\tSettle.apply(sessions[player])\nend\nreturn Trade",
			Settle = "local Settle = {}\nlocal function move(from, to, amount)\n\tif amount == 0 then\n\t\treturn\n\tend\n\tfrom.coins -= amount\n\tto.coins += amount\nend\nfunction Settle.apply(session)\n\tlocal a, b = session.a, session.b\n\tlocal offerA = session.offers[a]\n\tif not Pets.stillOwns(a, offerA.pets) then return false end\n\tif offerA.coins > data[a].coins then return false end\n\tmove(data[a], data[b], offerA.coins)\n\treturn true\nend\nreturn Settle",
		},
	},

	{
		name = "a value that is set right before an else",
		want = { "Locker:free-item via Locker > Giver" },
		scripts = {
			Locker = "local tools = game.ServerStorage.Tools\nrs.Open.OnServerEvent:Connect(function(plr, thing)\n\tlocal hidden = plr:FindFirstChild(\"Hidden\")\n\tlocal tool = tools:FindFirstChild(thing)\n\tif tool then\n\t\thidden.Wanted.Value = tool\n\telse\n\t\trs.Show:FireClient(plr, \"That is not in your locker\")\n\tend\nend)",
			Giver = "game.Players.PlayerAdded:Connect(function(plr)\n\tlocal wanted = plr:WaitForChild(\"Hidden\"):WaitForChild(\"Wanted\")\n\twanted.Changed:Connect(function(tool)\n\t\tlocal copy = tool:Clone()\n\t\tcopy.Parent = plr.Backpack\n\tend)\nend)",
		},
	},
	{
		name = "two subclasses and only one of them checks the distance",
		want = { "CastRemote:client-hit via CastRemote > Spell > Curse" },
		scripts = {
			CastRemote = "local Spell = require(script.Parent.Spell)\nremotes.Cast.OnServerEvent:Connect(function(player, name, request)\n\tlocal spell = spells[player][name]\n\tspell:Cast(request)\nend)",
			Spell = "local Spell = {}\nSpell.__index = Spell\nfunction Spell.extend(name)\n\tlocal class = setmetatable({}, { __index = Spell })\n\tclass.__index = class\n\treturn class\nend\nfunction Spell:Cast(request)\n\tself:Perform(request)\nend\nfunction Spell:Perform(request)\n\terror(\"no Perform\")\nend\nreturn Spell",
			Curse = "local Spell = require(script.Parent.Spell)\nlocal Curse = Spell.extend(\"Curse\")\nfunction Curse:Perform(request)\n\tlocal humanoid = request.target:FindFirstChildOfClass(\"Humanoid\")\n\thumanoid:TakeDamage(20)\nend\nreturn Curse",
			Storm = "local Spell = require(script.Parent.Spell)\nlocal Storm = Spell.extend(\"Storm\")\nfunction Storm:Perform(request)\n\tfor _, other in Players:GetPlayers() do\n\t\tif (other.Character:GetPivot().Position - self.origin).Magnitude < 20 then\n\t\t\tother.Character.Humanoid:TakeDamage(20)\n\t\tend\n\tend\nend\nreturn Storm",
		},
	},
	{
		name = "a table of actions that only moderators can reach",
		want = {  },
		scripts = {
			Mod = "local MODERATORS = { [1] = true }\nlocal moderation = {\n\tkick = function(target)\n\t\ttarget:Kick(\"Bye\")\n\tend,\n}\nremotes.Moderate.OnServerEvent:Connect(function(player, actionName, targetName)\n\tif not MODERATORS[player.UserId] then return end\n\tlocal target = Players:FindFirstChild(targetName)\n\tlocal action = moderation[actionName]\n\tif target and action then\n\t\taction(target)\n\tend\nend)",
		},
	},
	{
		name = "a client script that listens with the same wrapper",
		want = {  },
		scripts = {
			Wire = "local Wire = {}\nWire.__index = Wire\nfunction Wire.event(name)\n\treturn setmetatable({ remote = folder:WaitForChild(name) }, Wire)\nend\nfunction Wire.listen(self, fn)\n\tif not IS_SERVER then\n\t\treturn self.remote.OnClientEvent:Connect(fn)\n\tend\n\treturn self.remote.OnServerEvent:Connect(function(player, ...)\n\t\tfn(player, ...)\n\tend)\nend\nreturn Wire",
			Packets = "local Wire = require(script.Parent.Wire)\nreturn { Bite = Wire.event(\"Bite\") }",
			AnglerClient = "local Packets = require(game.ReplicatedStorage.Packets)\nlocal player = game.Players.LocalPlayer\nPackets.Bite:listen(function(lineId, fishName)\n\tplayer.PlayerGui.Reel.Fish.Text = fishName .. \" on the hook!\"\nend)",
		},
	},
	{
		name = "a component that marks something to be destroyed later",
		want = { "DemolishRemote:client-delete via DemolishRemote > DemolitionSystem" },
		scripts = {
			Components = "local Components = {}\nfor _, name in { \"Doomed\", \"Model\", \"Owner\" } do\n\tComponents[name] = make(name)\nend\nreturn Components",
			DemolishRemote = "local Components = require(game.ReplicatedStorage.Components)\nreturn function(world)\n\tremotes.Demolish.OnServerEvent:Connect(function(player, model)\n\t\tlocal entity = entities[model]\n\t\tif entity then\n\t\t\tworld:Insert(entity, Components.Doomed())\n\t\tend\n\tend)\nend",
			DemolitionSystem = "local Components = require(game.ReplicatedStorage.Components)\nlocal System = {}\nfunction System.step(world)\n\tfor entity, _, model in world:Query(Components.Doomed, Components.Model) do\n\t\tmodel.instance:Destroy()\n\t\tworld:Despawn(entity)\n\tend\nend\nreturn System",
		},
	},
	{
		name = "a component that only the owner can add",
		want = {  },
		scripts = {
			Components = "local Components = {}\nfor _, name in { \"Doomed\", \"Model\", \"Owner\" } do\n\tComponents[name] = make(name)\nend\nreturn Components",
			DemolishRemote = "local Components = require(game.ReplicatedStorage.Components)\nreturn function(world)\n\tremotes.Demolish.OnServerEvent:Connect(function(player, model)\n\t\tlocal entity = entities[model]\n\t\tif entity and world:Get(entity, Components.Owner).userId == player.UserId then\n\t\t\tworld:Insert(entity, Components.Doomed())\n\t\tend\n\tend)\nend",
			DemolitionSystem = "local Components = require(game.ReplicatedStorage.Components)\nlocal System = {}\nfunction System.step(world)\n\tfor entity, _, model in world:Query(Components.Doomed, Components.Model) do\n\t\tmodel.instance:Destroy()\n\t\tworld:Despawn(entity)\n\tend\nend\nreturn System",
		},
	},
	{
		name = "a tag that marks something to be destroyed later",
		want = { "Scrap:client-delete via Scrap > Cleaner" },
		scripts = {
			Scrap = "remotes.Scrap.OnServerEvent:Connect(function(player, model)\n\tif typeof(model) ~= \"Instance\" then return end\n\tgame:GetService(\"CollectionService\"):AddTag(model, \"Scrap\")\nend)",
			Cleaner = "local CollectionService = game:GetService(\"CollectionService\")\nwhile true do\n\ttask.wait(5)\n\tfor _, model in CollectionService:GetTagged(\"Scrap\") do\n\t\tmodel:Destroy()\n\tend\nend",
		},
	},
	{
		name = "a tag that only the owner can add",
		want = {  },
		scripts = {
			Scrap = "remotes.Scrap.OnServerEvent:Connect(function(player, model)\n\tif typeof(model) ~= \"Instance\" or model:GetAttribute(\"OwnerId\") ~= player.UserId then return end\n\tgame:GetService(\"CollectionService\"):AddTag(model, \"Scrap\")\nend)",
			Cleaner = "local CollectionService = game:GetService(\"CollectionService\")\nwhile true do\n\ttask.wait(5)\n\tfor _, model in CollectionService:GetTagged(\"Scrap\") do\n\t\tmodel:Destroy()\n\tend\nend",
		},
	},
	{
		name = "a main loop whose scheduler never waits",
		want = { "Server:freezing-loop" },
		scripts = {
			Server = "local Scheduler = require(script.Parent.Scheduler)\nlocal scheduler = Scheduler.new(systems)\nwhile true do\n\tlocal dt = scheduler:NextFrame()\n\tscheduler:Step(dt)\nend",
			Scheduler = "local Scheduler = {}\nScheduler.__index = Scheduler\nfunction Scheduler.new(systems)\n\treturn setmetatable({ systems = systems, last = 0 }, Scheduler)\nend\nfunction Scheduler:NextFrame()\n\tlocal now = os.clock()\n\tlocal dt = now - self.last\n\tself.last = now\n\treturn dt\nend\nfunction Scheduler:Step(dt)\n\tfor _, system in self.systems do\n\t\tsystem.step(dt)\n\tend\nend\nreturn Scheduler",
			Saving = "local Store = require(script.Parent.Store)\nlocal Saving = {}\nlocal waited = 0\nfunction Saving.step(dt)\n\twaited += dt\n\tif waited < 30 then return end\n\twaited = 0\n\tStore.tryWrite(1, data)\nend\nreturn Saving",
			Store = "local Store = {}\nlocal store = DataStoreService:GetDataStore(\"V5\")\nfunction Store.tryWrite(id, value)\n\tlocal ok, problem = pcall(function()\n\t\tstore:SetAsync(id, value)\n\tend)\n\tif not ok then warn(problem) end\nend\nreturn Store",
		},
	},
	{
		name = "a main loop whose scheduler waits for a frame",
		want = {  },
		scripts = {
			Server = "local Scheduler = require(script.Parent.Scheduler)\nlocal scheduler = Scheduler.new(systems)\nwhile true do\n\tlocal dt = scheduler:NextFrame()\n\tscheduler:Step(dt)\nend",
			Scheduler = "local Scheduler = {}\nScheduler.__index = Scheduler\nfunction Scheduler.new(systems)\n\treturn setmetatable({ systems = systems, last = 0 }, Scheduler)\nend\nfunction Scheduler:NextFrame()\n\tRunService.Heartbeat:Wait()\n\tlocal now = os.clock()\n\tlocal dt = now - self.last\n\tself.last = now\n\treturn dt\nend\nfunction Scheduler:Step(dt)\n\tfor _, system in self.systems do\n\t\tsystem.step(dt)\n\tend\nend\nreturn Scheduler",
			Saving = "local Store = require(script.Parent.Store)\nlocal Saving = {}\nlocal waited = 0\nfunction Saving.step(dt)\n\twaited += dt\n\tif waited < 30 then return end\n\twaited = 0\n\tStore.tryWrite(1, data)\nend\nreturn Saving",
			Store = "local Store = {}\nlocal store = DataStoreService:GetDataStore(\"V5\")\nfunction Store.tryWrite(id, value)\n\tlocal ok, problem = pcall(function()\n\t\tstore:SetAsync(id, value)\n\tend)\n\tif not ok then warn(problem) end\nend\nreturn Store",
		},
	},
	{
		name = "a store whose filter only cleans one field",
		want = { "Gate:unfiltered-text via Gate > FarmReducer > Sign" },
		scripts = {
			Gate = "local Store = require(script.Parent.Store)\nlocal last = {}\nremotes.Action.OnServerEvent:Connect(function(player, action)\n\tif type(action) ~= \"table\" or os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\taction.userId = player.UserId\n\tStore:dispatch(action)\nend)",
			Store = "local Rodux = require(game.ReplicatedStorage.Rodux)\nlocal reducer = require(script.Parent.FarmReducer)\nreturn Rodux.Store.new(reducer, {}, { require(script.Parent.FilterMiddleware) })",
			FarmReducer = "local with = require(game.ReplicatedStorage.With)\nlocal handlers = {}\nfunction handlers.Rename(state, action)\n\treturn with(state, { name = action.name })\nend\nfunction handlers.Note(state, action)\n\treturn with(state, { note = action.text })\nend\nreturn function(state, action)\n\tlocal handler = handlers[action.type]\n\treturn if handler then handler(state, action) else state\nend",
			FilterMiddleware = "local TextService = game:GetService(\"TextService\")\nreturn function(nextDispatch)\n\treturn function(action)\n\t\tif action.text then\n\t\t\tlocal ok, clean = pcall(function()\n\t\t\t\treturn TextService:FilterStringAsync(action.text, action.userId):GetNonChatStringForBroadcastAsync()\n\t\t\tend)\n\t\t\tif not ok then return end\n\t\t\taction.text = clean\n\t\tend\n\t\tnextDispatch(action)\n\tend\nend",
			Sign = "local Store = require(script.Parent.Store)\nStore.changed:connect(function(new, old)\n\tfor id, farm in new.farms do\n\t\tlots[id].Sign.Title.Text = farm.name\n\t\tlots[id].Sign.Note.Text = farm.note\n\tend\nend)",
		},
	},
	{
		name = "a store whose filter cleans the field that is shown",
		want = {  },
		scripts = {
			Gate = "local Store = require(script.Parent.Store)\nlocal last = {}\nremotes.Action.OnServerEvent:Connect(function(player, action)\n\tif type(action) ~= \"table\" or os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\taction.userId = player.UserId\n\tStore:dispatch(action)\nend)",
			Store = "local Rodux = require(game.ReplicatedStorage.Rodux)\nlocal reducer = require(script.Parent.FarmReducer)\nreturn Rodux.Store.new(reducer, {}, { require(script.Parent.FilterMiddleware) })",
			FarmReducer = "local with = require(game.ReplicatedStorage.With)\nlocal handlers = {}\nfunction handlers.Rename(state, action)\n\treturn with(state, { name = action.text })\nend\nfunction handlers.Note(state, action)\n\treturn with(state, { note = action.text })\nend\nreturn function(state, action)\n\tlocal handler = handlers[action.type]\n\treturn if handler then handler(state, action) else state\nend",
			FilterMiddleware = "local TextService = game:GetService(\"TextService\")\nreturn function(nextDispatch)\n\treturn function(action)\n\t\tif action.text then\n\t\t\tlocal ok, clean = pcall(function()\n\t\t\t\treturn TextService:FilterStringAsync(action.text, action.userId):GetNonChatStringForBroadcastAsync()\n\t\t\tend)\n\t\t\tif not ok then return end\n\t\t\taction.text = clean\n\t\tend\n\t\tnextDispatch(action)\n\tend\nend",
			Sign = "local Store = require(script.Parent.Store)\nStore.changed:connect(function(new, old)\n\tfor id, farm in new.farms do\n\t\tlots[id].Sign.Title.Text = farm.name\n\t\tlots[id].Sign.Note.Text = farm.note\n\tend\nend)",
		},
	},
	{
		name = "a table whose text is filtered before it is passed on",
		want = {  },
		scripts = {
			Gate = "local Store = require(script.Parent.Store)\nlocal last = {}\nremotes.Action.OnServerEvent:Connect(function(player, action)\n\tif type(action) ~= \"table\" or os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\taction.userId = player.UserId\n\taction.name = Filter.clean(player, action.name)\n\tStore:dispatch(action)\nend)",
			Store = "local Rodux = require(game.ReplicatedStorage.Rodux)\nlocal reducer = require(script.Parent.FarmReducer)\nreturn Rodux.Store.new(reducer, {}, { require(script.Parent.FilterMiddleware) })",
			FarmReducer = "local with = require(game.ReplicatedStorage.With)\nlocal handlers = {}\nfunction handlers.Rename(state, action)\n\treturn with(state, { name = action.name })\nend\nfunction handlers.Note(state, action)\n\treturn with(state, { note = action.text })\nend\nreturn function(state, action)\n\tlocal handler = handlers[action.type]\n\treturn if handler then handler(state, action) else state\nend",
			FilterMiddleware = "local TextService = game:GetService(\"TextService\")\nreturn function(nextDispatch)\n\treturn function(action)\n\t\tif action.text then\n\t\t\tlocal ok, clean = pcall(function()\n\t\t\t\treturn TextService:FilterStringAsync(action.text, action.userId):GetNonChatStringForBroadcastAsync()\n\t\t\tend)\n\t\t\tif not ok then return end\n\t\t\taction.text = clean\n\t\tend\n\t\tnextDispatch(action)\n\tend\nend",
			Sign = "local Store = require(script.Parent.Store)\nStore.changed:connect(function(new, old)\n\tfor id, farm in new.farms do\n\t\tlots[id].Sign.Title.Text = farm.name\n\t\tlots[id].Sign.Note.Text = farm.note\n\tend\nend)",
			Filter = "local Filter = {}\nfunction Filter.clean(player, text)\n\tlocal ok, result = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then result else \"\"\nend\nreturn Filter",
		},
	},
	{
		name = "a store that trusts the count in an action",
		want = { "Gate:client-amount via Gate > FarmReducer" },
		scripts = {
			Gate = "local Store = require(script.Parent.Store)\nlocal last = {}\nremotes.Action.OnServerEvent:Connect(function(player, action)\n\tif type(action) ~= \"table\" or os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\taction.userId = player.UserId\n\tStore:dispatch(action)\nend)",
			Store = "local Rodux = require(game.ReplicatedStorage.Rodux)\nlocal reducer = require(script.Parent.FarmReducer)\nreturn Rodux.Store.new(reducer, {}, { require(script.Parent.FilterMiddleware) })",
			FarmReducer = "return function(state, action)\n\tif action.type == \"Sell\" then\n\t\treturn { coins = state.coins + action.count * 5, fish = state.fish - action.count }\n\tend\n\treturn state\nend",
		},
	},
	{
		name = "a store that compares the count with what the player has",
		want = {  },
		scripts = {
			Gate = "local Store = require(script.Parent.Store)\nlocal last = {}\nremotes.Action.OnServerEvent:Connect(function(player, action)\n\tif type(action) ~= \"table\" or os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\taction.userId = player.UserId\n\tStore:dispatch(action)\nend)",
			Store = "local Rodux = require(game.ReplicatedStorage.Rodux)\nlocal reducer = require(script.Parent.FarmReducer)\nreturn Rodux.Store.new(reducer, {}, { require(script.Parent.FilterMiddleware) })",
			FarmReducer = "return function(state, action)\n\tif action.type == \"Sell\" then\n\t\tif action.count < 1 or action.count > state.fish then return state end\n\t\treturn { coins = state.coins + action.count * 5, fish = state.fish - action.count }\n\tend\n\treturn state\nend",
		},
	},

	{
		name = "a wallet that is paid for a count which is only checked to be whole",
		want = { "Gate:client-amount via Gate > WalletReducer" },
		scripts = {
			Gate = "local Store = require(script.Parent.Store)\nlocal function isCount(value)\n\treturn type(value) == \"number\" and value % 1 == 0 and value >= 1\nend\nlocal checks = {\n\tSell = function(action, player)\n\t\treturn Catalogue[action.kind] ~= nil and isCount(action.count)\n\tend,\n\tHarvest = function(action)\n\t\treturn isCount(action.bed)\n\tend,\n}\nremotes.Action.OnServerEvent:Connect(function(player, action)\n\tif type(action) ~= \"table\" then return end\n\tlocal check = checks[action.type]\n\tif check == nil or not check(action, player) then return end\n\taction.userId = player.UserId\n\tStore:Dispatch(action)\nend)",
			Store = "local Mini = require(game.ReplicatedStorage.Mini)\nreturn Mini.new(require(script.Parent.WalletReducer), {}, {})",
			WalletReducer = "local handlers = {}\nfunction handlers.PlayerJoined(state, action)\n\treturn with(state, { [action.userId] = 40 })\nend\nfunction handlers.Sell(state, action)\n\tlocal worth = Catalogue[action.kind].sellPrice * action.count\n\treturn with(state, { [action.userId] = state[action.userId] + worth })\nend\nreturn function(state, action)\n\tlocal handler = handlers[action.type]\n\tif handler then return handler(state or {}, action) end\n\treturn state or {}\nend",
		},
	},
	{
		name = "a wallet that is paid for a count which the player really has",
		want = {  },
		scripts = {
			Gate = "local Store = require(script.Parent.Store)\nlocal function isCount(value)\n\treturn type(value) == \"number\" and value % 1 == 0 and value >= 1\nend\nlocal checks = {\n\tSell = function(action, player)\n\t\treturn Catalogue[action.kind] ~= nil and isCount(action.count) and action.count <= Selectors.owned(player.UserId, action.kind)\n\tend,\n\tHarvest = function(action)\n\t\treturn isCount(action.bed)\n\tend,\n}\nremotes.Action.OnServerEvent:Connect(function(player, action)\n\tif type(action) ~= \"table\" then return end\n\tlocal check = checks[action.type]\n\tif check == nil or not check(action, player) then return end\n\taction.userId = player.UserId\n\tStore:Dispatch(action)\nend)",
			Store = "local Mini = require(game.ReplicatedStorage.Mini)\nreturn Mini.new(require(script.Parent.WalletReducer), {}, {})",
			WalletReducer = "local handlers = {}\nfunction handlers.PlayerJoined(state, action)\n\treturn with(state, { [action.userId] = 40 })\nend\nfunction handlers.Sell(state, action)\n\tlocal worth = Catalogue[action.kind].sellPrice * action.count\n\treturn with(state, { [action.userId] = state[action.userId] + worth })\nend\nreturn function(state, action)\n\tlocal handler = handlers[action.type]\n\tif handler then return handler(state or {}, action) end\n\treturn state or {}\nend",
		},
	},
	{
		name = "a list of scores by seat that is not money",
		want = {  },
		scripts = {
			Gate = "local Store = require(script.Parent.Store)\nlocal function isCount(value)\n\treturn type(value) == \"number\" and value % 1 == 0 and value >= 1\nend\nlocal checks = {\n\tSell = function(action, player)\n\t\treturn Catalogue[action.kind] ~= nil and isCount(action.count)\n\tend,\n\tHarvest = function(action)\n\t\treturn isCount(action.bed)\n\tend,\n}\nremotes.Action.OnServerEvent:Connect(function(player, action)\n\tif type(action) ~= \"table\" then return end\n\tlocal check = checks[action.type]\n\tif check == nil or not check(action, player) then return end\n\taction.userId = player.UserId\n\tStore:Dispatch(action)\nend)",
			Store = "local Mini = require(game.ReplicatedStorage.Mini)\nreturn Mini.new(require(script.Parent.SeatReducer), {}, {})",
			SeatReducer = "local handlers = {}\nfunction handlers.PlayerJoined(state, action)\n\treturn with(state, { [action.userId] = 40 })\nend\nfunction handlers.Sell(state, action)\n\tlocal worth = Catalogue[action.kind].sellPrice * action.count\n\treturn with(state, { [action.userId] = state[action.userId] + worth })\nend\nreturn function(state, action)\n\tlocal handler = handlers[action.type]\n\tif handler then return handler(state or {}, action) end\n\treturn state or {}\nend",
		},
	},

	{
		name = "text inside a request object that is never filtered",
		want = { "Gate:unfiltered-text" },
		scripts = {
			Gate = "local Request = require(script.Parent.Request)\nlocal House = require(script.Parent.House)\nlocal routes = {\n\tList = House.HandleList,\n\tTip = House.HandleTip,\n}\nlocal last = {}\napi.OnServerInvoke = function(player, raw)\n\tif os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\tlocal request, problem = Request.new(player, raw)\n\tif request == nil then return problem end\n\treturn routes[request.kind](request)\nend",
			Request = "local Request = {}\nRequest.__index = Request\nfunction Request.new(player, raw)\n\tif type(raw) ~= \"table\" or type(raw.body) ~= \"table\" then return nil, \"Bad\" end\n\tlocal self = setmetatable({ player = player, kind = raw.kind, fields = {} }, Request)\n\tfor name, value in raw.body do\n\t\tself.fields[name] = value\n\tend\n\treturn self, nil\nend\nfunction Request:Get(name)\n\treturn self.fields[name]\nend\nreturn Request",
			House = "local Board = require(script.Parent.Board)\nlocal House = {}\nfunction House.HandleList(request)\n\tlocal listing = { seller = request.player, blurb = request:Get(\"blurb\") }\n\tBoard.Add(listing)\nend\nfunction House.HandleTip(request)\n\tlocal profile = profiles[request.player]\n\tlocal amount = request:Get(\"amount\")\n\tif type(amount) ~= \"number\" or amount < 1 or amount > profile.coins then return end\n\tprofile.coins -= amount\nend\nreturn House",
			Board = "local Board = {}\nlocal function view(listing)\n\treturn { seller = listing.seller.Name, blurb = listing.blurb }\nend\nfunction Board.Add(listing)\n\tfeed:FireAllClients(\"Add\", view(listing))\nend\nreturn Board",
		},
	},
	{
		name = "text inside a request object that is filtered",
		want = {  },
		scripts = {
			Gate = "local Request = require(script.Parent.Request)\nlocal House = require(script.Parent.House)\nlocal routes = {\n\tList = House.HandleList,\n\tTip = House.HandleTip,\n}\nlocal last = {}\napi.OnServerInvoke = function(player, raw)\n\tif os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\tlocal request, problem = Request.new(player, raw)\n\tif request == nil then return problem end\n\treturn routes[request.kind](request)\nend",
			Request = "local Request = {}\nRequest.__index = Request\nfunction Request.new(player, raw)\n\tif type(raw) ~= \"table\" or type(raw.body) ~= \"table\" then return nil, \"Bad\" end\n\tlocal self = setmetatable({ player = player, kind = raw.kind, fields = {} }, Request)\n\tfor name, value in raw.body do\n\t\tself.fields[name] = value\n\tend\n\treturn self, nil\nend\nfunction Request:Get(name)\n\treturn self.fields[name]\nend\nreturn Request",
			House = "local Board = require(script.Parent.Board)\nlocal House = {}\nfunction House.HandleList(request)\n\tlocal listing = { seller = request.player, blurb = Filter.clean(request.player, request:Get(\"blurb\")) }\n\tBoard.Add(listing)\nend\nfunction House.HandleTip(request)\n\tlocal profile = profiles[request.player]\n\tlocal amount = request:Get(\"amount\")\n\tif type(amount) ~= \"number\" or amount < 1 or amount > profile.coins then return end\n\tprofile.coins -= amount\nend\nreturn House",
			Board = "local Board = {}\nlocal function view(listing)\n\treturn { seller = listing.seller.Name, blurb = listing.blurb }\nend\nfunction Board.Add(listing)\n\tfeed:FireAllClients(\"Add\", view(listing))\nend\nreturn Board",
			Filter = "local Filter = {}\nfunction Filter.clean(player, text)\n\tlocal ok, result = pcall(function()\n\t\treturn TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()\n\tend)\n\treturn if ok then result else \"\"\nend\nreturn Filter",
		},
	},
	{
		name = "an amount inside a request object that may be negative",
		want = { "Gate:client-amount" },
		scripts = {
			Gate = "local Request = require(script.Parent.Request)\nlocal House = require(script.Parent.House)\nlocal routes = {\n\tList = House.HandleList,\n\tTip = House.HandleTip,\n}\nlocal last = {}\napi.OnServerInvoke = function(player, raw)\n\tif os.clock() - (last[player] or 0) < 60 then return end\n\tlast[player] = os.clock()\n\tlocal request, problem = Request.new(player, raw)\n\tif request == nil then return problem end\n\treturn routes[request.kind](request)\nend",
			Request = "local Request = {}\nRequest.__index = Request\nfunction Request.new(player, raw)\n\tif type(raw) ~= \"table\" or type(raw.body) ~= \"table\" then return nil, \"Bad\" end\n\tlocal self = setmetatable({ player = player, kind = raw.kind, fields = {} }, Request)\n\tfor name, value in raw.body do\n\t\tself.fields[name] = value\n\tend\n\treturn self, nil\nend\nfunction Request:Get(name)\n\treturn self.fields[name]\nend\nreturn Request",
			House = "local Board = require(script.Parent.Board)\nlocal House = {}\nfunction House.HandleList(request)\n\tlocal listing = { seller = request.player, blurb = \"For sale\" }\n\tBoard.Add(listing)\nend\nfunction House.HandleTip(request)\n\tlocal profile = profiles[request.player]\n\tlocal amount = request:Get(\"amount\")\n\tif amount > profile.coins then return end\n\tprofile.coins -= amount\nend\nreturn House",
			Board = "local Board = {}\nlocal function view(listing)\n\treturn { seller = listing.seller.Name, blurb = listing.blurb }\nend\nfunction Board.Add(listing)\n\tfeed:FireAllClients(\"Add\", view(listing))\nend\nreturn Board",
		},
	},

	-- Mistakes between scripts ------------------------------------------------------------------------
	{
		name = "calling a function that was renamed",
		want = { "Main:missing-function" },
		scripts = {
			Economy = "local Economy = {}\nfunction Economy.AddCoins(player, amount) end\nfunction Economy.GetCoins(player) end\nreturn Economy",
			Main = "local Economy = require(script.Parent.Economy)\nEconomy.AddCoins(p, 5)\nEconomy.GiveCoins(p, 5)",
		},
	},
	{
		name = "functions that exist in less obvious ways",
		want = {},
		scripts = {
			Base = "local Base = {}\nBase.__index = Base\nfunction Base:Init() end\nreturn Base",
			Car = "local Base = require(script.Parent.Base)\nlocal Car = setmetatable({}, Base)\nfunction Car:Drive() end\nreturn Car",
			Maths = "local Maths = {}\nfor _, name in NAMES do\n\tMaths[name] = make(name)\nend\nreturn Maths",
			Frozen = "return table.freeze({ start = function() end, STOP = stop })",
			Literal = "return {\n\tstart = function() end,\n\tstop = halt,\n}",
			Extended = "local Extended = {}\nfunction Extended.a() end\nreturn Extended",
			Patch = "local Extended = require(script.Parent.Extended)\nfunction Extended.b() end\nExtended.c = function() end",
			Main = "local Car = require(a.Car)\nlocal Maths = require(a.Maths)\nlocal Frozen = require(a.Frozen)\nlocal Literal = require(a.Literal)\nlocal Extended = require(a.Extended)\nCar:Init()\nCar:Drive()\nMaths.double(2)\nFrozen.start()\nLiteral.stop()\nExtended.b()\nExtended.c()",
		},
	},
	{
		name = "dots and colons mixed up",
		want = { "Main:wrong-call" },
		scripts = {
			Doors = "local Doors = {}\nfunction Doors:Open(door, speed)\n\tself.count += 1\nend\nfunction Doors.close(door) end\nreturn Doors",
			Main = "local Doors = require(script.Parent.Doors)\nDoors.Open(door, 5)\nDoors.Open(Doors, door, 5)\nDoors:Open(door, 5)\nDoors.close(door)",
			Other = "local Doors = require(script.Parent.Doors)\nDoors:Open(door)\nDoors.close(door)",
		},
	},
	{
		name = "modules waiting for each other",
		want = { "Combat:load-loop via Combat > Weapons > Players > Combat" },
		scripts = {
			Combat = "local Weapons = require(script.Parent.Weapons)\nreturn {}",
			Weapons = "local Players = require(script.Parent.Players)\nreturn {}",
			Players = "local Combat = require(script.Parent.Combat)\nreturn {}",
			Main = "local Combat = require(script.Parent.Combat)",
		},
	},
	{
		name = "modules that only need each other later",
		want = {},
		scripts = {
			Combat = "local Weapons = require(script.Parent.Weapons)\nreturn { hit = function() end }",
			Weapons = "local Weapons = {}\nfunction Weapons.fire()\n\tlocal Combat = require(script.Parent.Combat)\n\tCombat.hit()\nend\nreturn Weapons",
		},
	},
	{
		name = "a remote from a shared list that nobody listens to",
		want = { "Client:unheard-remote" },
		scripts = {
			Remotes = "local Remotes = {}\nlocal NAMES = { \"Jump\", \"Dance\" }\nlocal folder = Instance.new(\"Folder\")\nfor _, name in NAMES do\n\tlocal remote = Instance.new(\"RemoteEvent\")\n\tremote.Name = name\n\tremote.Parent = folder\nend\nfunction Remotes.Get(name)\n\treturn folder:WaitForChild(name)\nend\nreturn Remotes",
			Client = "local Remotes = require(game.ReplicatedStorage.Remotes)\nlocal dance = Remotes.Get(\"Dance\")\nbutton.Activated:Connect(function()\n\tdance:FireServer()\nend)\nRemotes.Get(\"Jump\"):FireServer()",
			Server = "local Remotes = require(game.ReplicatedStorage.Remotes)\nRemotes.Get(\"Jump\").OnServerEvent:Connect(function(player)\n\tprint(player)\nend)",
		},
	},
	{
		name = "a class used through a field with a dot",
		want = { "Shop:wrong-call" },
		scripts = {
			Purse = "local Purse = {}\nPurse.__index = Purse\nfunction Purse.new()\n\treturn setmetatable({ coins = 0 }, Purse)\nend\nfunction Purse:Put(count)\n\tself.coins += count\nend\nreturn Purse",
			Shop = "local Shop = {}\nfunction Shop:Close()\n\tself.purse.Put(5)\n\tself.purse:Put(5)\nend\nreturn Shop",
		},
	},
	{
		name = "functions made in a loop",
		want = {  },
		scripts = {
			Values = "local Values = {}\nfor _, key in { \"Coins\", \"Level\" } do\n\tValues[\"Get\" .. key] = function(player)\n\t\treturn player:GetAttribute(key)\n\tend\nend\nfunction Values.start() end\nreturn Values",
			Use = "local Values = require(script.Parent.Values)\nprint(Values.GetCoins(player))",
		},
	},
	{
		name = "the player is sent to a function from another script",
		want = { "Client:player-sent-twice" },
		scripts = {
			Client = "local player = game.Players.LocalPlayer\nremotes.Build:FireServer(player, \"Wall\")",
			Builder = "local Builder = {}\nfunction Builder.place(player, kind)\n\tprint(kind)\nend\nremotes.Build.OnServerEvent:Connect(Builder.place)\nreturn Builder",
		},
	},
	{
		name = "a main loop that pauses inside the state it runs",
		want = {  },
		scripts = {
			Main = "local states = {}\nstates.Wait = function()\n\ttask.wait(5)\n\treturn \"Play\"\nend\nstates.Play = function()\n\ttask.wait(60)\n\treturn \"Wait\"\nend\nlocal state = \"Wait\"\nwhile true do\n\tstate = states[state]()\nend",
		},
	},
	{
		name = "a method of an object called with a dot",
		want = { "Sessions:wrong-call" },
		scripts = {
			Vault = "local Session = {}\nSession.__index = Session\nfunction Session:Save()\n\tself.saved = true\nend\nfunction Session:Close()\n\tself:Save()\nend\nlocal Vault = {}\nfunction Vault.open(key)\n\treturn setmetatable({ key = key }, Session)\nend\nreturn Vault",
			Sessions = "local Vault = require(script.Parent.Vault)\nlocal sessions = {}\ngame.Players.PlayerAdded:Connect(function(player)\n\tsessions[player] = Vault.open(player.UserId)\nend)\ngame.Players.PlayerRemoving:Connect(function(player)\n\tlocal session = sessions[player]\n\tif session then\n\t\tsession.Close()\n\t\tsession.Save(session)\n\t\ttask.spawn(session.Save, session)\n\tend\nend)",
		},
	},
	{
		name = "a remote that nobody listens to",
		want = { "Menu:unheard-remote" },
		scripts = {
			Menu = "local remotes = game.ReplicatedStorage.Remotes\nbutton.Activated:Connect(function()\n\tremotes.ClaimDaily:FireServer()\n\tremotes.OpenShop:FireServer()\nend)",
			Server = "local remotes = game.ReplicatedStorage.Remotes\nremotes.OpenShop.OnServerEvent:Connect(function(player) end)",
		},
	},
	{
		name = "remotes that are listened to in a loop",
		want = {},
		scripts = {
			Menu = "local remotes = game.ReplicatedStorage.Remotes\nremotes.ClaimDaily:FireServer()",
			Server = "for _, remote in remotes:GetChildren() do\n\tremote.OnServerEvent:Connect(function(player) end)\nend",
		},
	},
	{
		name = "the player is sent when Roblox already does that",
		want = { "Menu:player-sent-twice" },
		scripts = {
			Menu = "local player = game.Players.LocalPlayer\nremotes.Equip:FireServer(player, 'Sword')\nremotes.Follow:FireServer(player)",
			Server = "remotes.Equip.OnServerEvent:Connect(function(player, itemName) equip(player, ALLOWED[itemName]) end)\nremotes.Follow.OnServerEvent:Connect(function(player, target) end)",
		},
	},
	{
		name = "a loop that trusts another script to pause",
		want = { "Rounds:freezing-loop" },
		scripts = {
			Rounds = "local Phase = require(script.Parent.Phase)\nwhile true do\n\tPhase.run()\nend",
			Phase = "local Phase = {}\nfunction Phase.run()\n\tcount += 1\nend\nreturn Phase",
			Lobby = "local Break = require(script.Parent.Break)\nwhile true do\n\tBreak.run()\nend",
			Break = "local Timer = require(script.Parent.Timer)\nlocal Break = {}\nfunction Break.run()\n\tTimer.hold(5)\nend\nreturn Break",
			Timer = "local Timer = {}\nfunction Timer.hold(seconds)\n\ttask.wait(seconds)\nend\nreturn Timer",
		},
	},
	{
		name = "saving through a retry module",
		want = {},
		scripts = {
			Retry = "local function retry(times, callback)\n\tfor try = 1, times do\n\t\tlocal ok, result = pcall(callback)\n\t\tif ok then return true, result end\n\t\ttask.wait(try)\n\tend\n\treturn false\nend\nreturn retry",
			Data = "local retry = require(script.Parent.Retry)\nlocal store = DataStoreService:GetDataStore('A')\nlocal Data = {}\nfunction Data.save(player)\n\tretry(4, function()\n\t\tstore:SetAsync(player.UserId, 1)\n\tend)\nend\nreturn Data",
			Main = "local Data = require(script.Parent.Data)\nPlayers.PlayerRemoving:Connect(Data.save)\ngame:BindToClose(function() end)",
		},
	},
}

local wrong = 0
for _, case in cases do
	local context = Checker.newContext()
	for name, source in case.scripts do
		Checker.collect(source, context, name)
	end
	local got: { [string]: string } = {}
	for name, source in case.scripts do
		for _, finding in Checker.checkScript(source, context, name) do
			local steps = {}
			for _, step in finding.path or {} do
				table.insert(steps, step.where)
			end
			got[name .. ":" .. finding.rule] = table.concat(steps, " > ")
		end
	end
	local problems = {}
	for _, wanted in case.want do
		local key, path = string.match(wanted, "^(%S+) via (.+)$")
		key = key or wanted
		if not got[key] then
			table.insert(problems, "missed " .. key)
		elseif path and got[key] ~= path then
			table.insert(problems, `{key} showed the path [{got[key]}] instead of [{path}]`)
		end
		got[key] = nil :: any
	end
	for key in got do
		table.insert(problems, "false alarm " .. key)
	end
	if #problems > 0 then
		wrong += 1
		table.sort(problems)
		print(`WRONG  {case.name}: {table.concat(problems, "; ")}`)
	end
end
print(`{#cases - wrong} of {#cases} complex systems right`)

-- People check games with half-written scripts in them, so damaged code must never stop the checker.
local PIECES = { "end", "(", ")", "{", "}", "[", "]", "function", "if", "then", "=", ",", "local", '"', "[[", "--[[", "..", ":", ".", "return", "for", "while true do", "elseif", "`{", "@", "::" }
local seed, damaged, stopped = 2027, 0, 0
local function random(most: number): number
	seed = (seed * 1103515245 + 12345) % 2147483648
	return seed // 65536 % most + 1
end
for _, case in cases do
	for _ = 1, 25 do
		local context, scripts = Checker.newContext(), {}
		for name, source in case.scripts do
			for _ = 1, random(3) do
				local at, kind = random(math.max(#source, 1)), random(4)
				if kind == 1 then
					source = string.sub(source, 1, at)
				elseif kind == 2 then
					source = string.sub(source, 1, at) .. string.sub(source, at + random(40))
				elseif kind == 3 then
					source = `{string.sub(source, 1, at)} {PIECES[random(#PIECES)]} {string.sub(source, at + 1)}`
				else
					source = string.sub(source, at)
				end
			end
			scripts[name] = source
		end
		for _, step in { Checker.collect, Checker.checkScript } :: { any } do
			for name, source in scripts do
				damaged += 1
				local ok, problem = pcall(step, source, context, name)
				if not ok then
					stopped += 1
					if stopped <= 3 then
						print(`STOPPED by a damaged script: {problem}`)
					end
				end
			end
		end
	end
end
print(`{damaged - stopped} of {damaged} damaged scripts read`)
if wrong + stopped > 0 then
	error("complex systems failed", 0)
end
