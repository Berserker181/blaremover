-- Realistic code meant to fool the checker, including clean code it must not flag.
-- Each case: what it is, the rules it should give ("" means it must stay quiet), the code, and other scripts in the game.
local Checker = require("./Checker")

local cases: { any } = {
	-- Back doors and hidden code --------------------------------------------------------
	{ "require under another name", "hidden-code", "local r = require\nr(1234567)" },
	{ "loadstring under another name", "hidden-code", "local run = loadstring\nrun(x)()" },
	{ "asset number in brackets", "hidden-code", "require((1234567))" },
	{ "asset number in a table", "hidden-code", "local Config = { Module = 1234567 }\nrequire(Config.Module)" },
	{ "asset number in a list", "hidden-code", "local ids = { 1234567, 7654321 }\nrequire(ids[1])" },
	{ "asset number built from text", "hidden-code", "local id = tonumber('123' .. '4567')\nrequire(id)" },
	{ "asset number in an attribute", "hidden-code", "require(script:GetAttribute('Id'))" },
	{ "asset number in a value object", "hidden-code", "require(script.Settings.Value)", numbers = { Settings = true } },
	{ "module in an ObjectValue", "", "local M = require(script.Settings.Value)" },
	{ "waiting for a normal module", "", "local M = require(script:WaitForChild('Shop', 10))" },
	{ "GetObjects", "hidden-code", "local thing = game:GetObjects('rbxassetid://123')[1]" },
	{ "a script that copies itself", "self-copy", "for _, part in workspace:GetDescendants() do\n\tscript:Clone().Parent = part\nend" },
	{ "running copies in parallel is normal", "", "if not script:GetActor() then\n\tfor i = 1, 8 do\n\t\tscript:Clone().Parent = workers[i]\n\tend\nend" },
	{ "copying a child script is normal", "", "script.Effect:Clone().Parent = character" },
	{ "backwards text", "scrambled-code", "local word = ('eriuqer'):reverse()" },
	{ "letters stored as numbers", "scrambled-code", "local t = {" .. string.rep("104,", 60) .. "}\nlocal s = ''\nfor _, b in t do s ..= string.char(b) end" },
	{ "long coded text", "scrambled-code", "local data = '" .. string.rep("aGVsbG8gd29ybGQ", 80) .. "'" },
	{ "names made of lookalike letters", "scrambled-code", "local IlIlIlIl, lIlIlIlI, IIllIIll, llIIllII = 1, 2, 3, 4\nlocal IllIIllI, lIIllIIl, IlllIlll, lIIIlIII = 1, 2, 3, 4" },
	{ "code pushed far down", "off-screen-code", "print('door')" .. string.rep("\n", 150) .. "evil()" },
	{ "a long comment is normal", "", "print('door')\n--[[" .. string.rep("notes\n", 150) .. "]]\nprint('ok')" },
	{ "sends data to a website", "sends-data", "HttpService:PostAsync(url, HttpService:JSONEncode(info))" },
	{ "a runner remote", "hidden-code", "r.OnServerEvent:Connect(function(p, code)\n\tloadstring(code)()\nend)" },

	-- Player text -------------------------------------------------------------------------
	{ "shows the original when the filter fails", "unfiltered-text", "r.OnServerEvent:Connect(function(player, text)\n\tlocal ok, clean = pcall(function() return TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync() end)\n\tlabel.Text = if ok then clean else text\nend)" },
	{ "varargs in a table", "unfiltered-text", "r.OnServerEvent:Connect(function(player, ...)\n\tlocal args = { ... }\n\tsign.Label.Text = args[1]\nend)" },
	{ "varargs straight in", "unfiltered-text", "r.OnServerEvent:Connect(function(player, ...)\n\tlocal words = ...\n\tsign.Label.Text = words\nend)" },
	{ "event kept in a variable", "unfiltered-text", "local event = remotes.Sign.OnServerEvent\nevent:Connect(function(player, text)\n\tsign.Label.Text = text\nend)" },
	{ "handler inside a wrapper", "unfiltered-text", "r.OnServerEvent:Connect(debounce(function(player, text)\n\tsign.Label.Text = text\nend, 1))" },
	{ "a table of actions", "unfiltered-text", "local actions = {}\nfunction actions.rename(player, text)\n\tpet.Label.Text = text\nend\nr.OnServerEvent:Connect(function(player, action, ...)\n\tif actions[action] then\n\t\tactions[action](player, ...)\n\tend\nend)" },
	{ "a table of actions that get the server's own data", "", "local states = {}\nlocal actions = {}\nactions.look = function(state)\n\tstate.player.leaderstats.Coins.Value += state.data.diamonds\nend\nr.OnServerEvent:Connect(function(player, action, arg)\n\tlocal state = states[player]\n\tif state and actions[action] then\n\t\tactions[action](state, arg)\n\tend\nend)" },
	{ "the same inside pcall", "", "local states = {}\nlocal actions = {}\nactions.look = function(state)\n\tstate.player.leaderstats.Coins.Value += state.data.diamonds\nend\nr.OnServerEvent:Connect(function(player, action, arg)\n\tlocal state = getState(player)\n\tpcall(actions[action], state, arg)\nend)" },
	{ "a table of actions that get the server's own data and an amount", "client-amount", "local states = {}\nlocal actions = {}\nactions.buy = function(state, count)\n\tstate.player.leaderstats.Coins.Value += count\nend\nr.OnServerEvent:Connect(function(player, action, arg)\n\tlocal state = states[player]\n\tactions[action](state, arg)\nend)" },
	{ "a table of actions that get what the player sent first", "client-amount", "local states = {}\nlocal actions = {}\nactions.buy = function(order)\n\tlocal c = order.owner.leaderstats.Coins\n\tc.Value += order.count\nend\nr.OnServerEvent:Connect(function(player, action, arg)\n\tactions[action](arg)\nend)" },
	{ "a table of actions that get something the player chose", "client-amount", "local states = {}\nlocal actions = {}\nactions.buy = function(order)\n\tlocal c = order.owner.leaderstats.Coins\n\tc.Value += order.count\nend\nr.OnServerEvent:Connect(function(player, action, arg)\n\tlocal order = arg\n\tactions[action](order)\nend)" },
	{ "a table of actions that sometimes get what the player sent", "client-amount", "local states = {}\nlocal actions = {}\nactions.buy = function(order)\n\tlocal c = order.owner.leaderstats.Coins\n\tc.Value += order.count\nend\nr.OnServerEvent:Connect(function(player, action, arg)\n\tlocal order = states[player]\n\tactions[action](order)\n\tactions[action](arg)\nend)" },
	{ "actions written inside the table", "unfiltered-text", "local actions = {\n\trename = function(player, text)\n\t\tpet.Label.Text = text\n\tend,\n}\nr.OnServerEvent:Connect(function(player, action, data)\n\tlocal run = actions[action]\n\tif run then run(player, data) end\nend)" },
	{ "handler that passes everything on", "unfiltered-text", "function Signs:Write(player, text)\n\tself.Label.Text = text\nend\nr.OnServerEvent:Connect(function(...)\n\tSigns:Write(...)\nend)" },
	{ "Knit service", "unfiltered-text", "function PetService.Client:Rename(player, text)\n\tself.Server.Label.Text = text\nend" },
	{ "a networking library", "unfiltered-text", "Net:On('Rename', function(player, text)\n\tpet.Label.Text = text\nend)" },
	{ "a server-only signal is trusted", "", "Signals.CoinsEarned:Connect(function(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\nend)" },
	{ "Text set in square brackets", "unfiltered-text", "r.OnServerEvent:Connect(function(player, text)\n\tlabel['Text'] = text\nend)" },
	{ "Text set while creating the label", "unfiltered-text", "r.OnServerEvent:Connect(function(player, text)\n\tcreate('TextLabel', { Text = text, Parent = gui })\nend)" },
	{ "chat remote with a vague name for the text", "unfiltered-text", "r.ChatRemote.OnServerEvent:Connect(function(player, data)\n\tr.ChatRemote:FireAllClients(player, data)\nend)" },
	{ "removing words is not filtering", "unfiltered-text", "r.OnServerEvent:Connect(function(player, text)\n\tlabel.Text = text:gsub('bad', '***')\nend)" },
	{ "voting from a list", "", "r.OnServerEvent:Connect(function(player, mapName)\n\tif not MAPS[mapName] then return end\n\tlabel.Text = mapName .. ' got a vote'\nend)" },
	{ "picking from a list with table.find", "", "r.OnServerEvent:Connect(function(player, title)\n\tif not table.find(TITLES, title) then return end\n\tplayer.Character.Tag.Label.Text = title\nend)" },
	{ "checking for empty text is not a list", "unfiltered-text", "r.OnServerEvent:Connect(function(player, text)\n\tif text == '' or #text > 50 then return end\n\tlabel.Text = text\nend)" },
	{ "a filter module with its own name", "", "r.OnServerEvent:Connect(function(player, text)\n\tif onCooldown[player] or tick() - last[player] < 60 then return end\n\tlabel.Text = TextFilter.Process(text, player)\nend)" },
	{ "showing the player's own name", "", "r.OnServerEvent:Connect(function(player, choice)\n\tlabel.Text = player.DisplayName .. ' is ready'\nend)" },
	{ "showing how long the text is", "", "r.OnServerEvent:Connect(function(player, text)\n\tlabel.Text = tostring(#text)\nend)" },

	-- Cheating ------------------------------------------------------------------------------
	{ "coins through a short name", "client-amount", "r.OnServerEvent:Connect(function(player, amount)\n\tlocal c = player.leaderstats.Coins\n\tc.Value += amount\nend)" },
	{ "the player picks the stat too", "client-amount", "r.OnServerEvent:Connect(function(player, stat, amount)\n\tdata[player][stat] += amount\nend)" },
	{ "stat in square brackets", "client-amount", "r.OnServerEvent:Connect(function(player, amount)\n\tprofile['Coins'] += amount\nend)" },
	{ "a money module we can't read", "client-amount", "r.OnServerEvent:Connect(function(player, amount)\n\tMoneyService:Add(player, amount)\nend)" },
	{ "a stat module named in text", "client-amount", "r.OnServerEvent:Connect(function(player, amount)\n\tStats.Increment(player, 'Coins', amount)\nend)" },
	{ "min does not stop negatives", "client-amount", "r.OnServerEvent:Connect(function(player, amount)\n\tcoins.Value -= math.min(amount, coins.Value)\nend)" },
	{ "min and max together", "", "r.OnServerEvent:Connect(function(player, amount)\n\tcoins.Value -= math.max(0, math.min(amount, coins.Value))\nend)" },
	{ "assert with limits", "", "r.OnServerEvent:Connect(function(player, amount)\n\tassert(typeof(amount) == 'number' and amount > 0 and amount <= 10)\n\tcoins.Value += amount\nend)" },
	{ "a proper shop", "", "r.OnServerEvent:Connect(function(player, itemName)\n\tlocal item = ITEMS[itemName]\n\tif not item then return end\n\tlocal coins = player.leaderstats.Coins\n\tif coins.Value < item.Price then return end\n\tcoins.Value -= item.Price\n\tServerStorage.Tools[itemName]:Clone().Parent = player.Backpack\nend)" },
	{ "a remote that hands out any tool", "free-item", "r.OnServerEvent:Connect(function(player, toolName)\n\tlocal tool = ServerStorage.Tools:FindFirstChild(toolName)\n\tif tool then\n\t\ttool:Clone().Parent = player.Backpack\n\tend\nend)" },
	{ "hitting anyone from anywhere", "client-hit", "r.OnServerEvent:Connect(function(player, target)\n\tlocal humanoid = target:FindFirstChild('Humanoid')\n\tif humanoid then humanoid:TakeDamage(20) end\nend)" },
	{ "a hit with a distance check", "", "r.OnServerEvent:Connect(function(player, target)\n\tlocal gap = (target.Position - player.Character.PrimaryPart.Position).Magnitude\n\tif gap > 10 then return end\n\ttarget.Parent.Humanoid:TakeDamage(20)\nend)" },
	{ "anyone can kick", "client-kick", "r.OnServerEvent:Connect(function(player, target, reason)\n\ttarget:Kick('Removed')\nend)" },
	{ "only admins can kick", "", "r.OnServerEvent:Connect(function(player, target)\n\tif not ADMINS[player.UserId] then return end\n\ttarget:Kick('Removed')\nend)" },
	{ "kicking the cheater themself", "", "r.OnServerEvent:Connect(function(player, amount)\n\tif amount ~= 1 then player:Kick('Cheating') end\nend)" },
	{ "waiting on a player's device", "invoke-client", "local answer = question:InvokeClient(player)" },
	{ "products given out in the wrong event", "wrong-receipt", "MarketplaceService.PromptProductPurchaseFinished:Connect(function(userId, productId, bought)\n\tif bought then Players:GetPlayerByUserId(userId).leaderstats.Coins.Value += 100 end\nend)" },

	{ "an asset number from an attribute, kept in a variable", "hidden-code", "local build = script:GetAttribute('Build')\nlocal ok, setup = pcall(require, build)" },
	{ "an attribute that is only read", "", "local build = script:GetAttribute('Build')\nprint(build)" },

	-- Avatar joints -----------------------------------------------------------------------------
	{ "both kinds of joints in one function", "", "local function joints(model)\n\tfor _, item in model:GetDescendants() do\n\t\tif item:IsA('Motor6D') then\n\t\t\tlocal part = item.Part1\n\t\t\tif part then\n\t\t\t\tout[part.Name] = item\n\t\t\tend\n\t\telseif item:IsA('AnimationConstraint') then\n\t\t\tout[item.Attachment1.Parent.Name] = item\n\t\tend\n\tend\nend" },
	{ "the new joints only in another function", "feb-2027", "local function old(model)\n\tfor _, item in model:GetDescendants() do\n\t\tif item:IsA('Motor6D') then item.Enabled = false end\n\tend\nend\nlocal function new(item)\n\treturn item:IsA('AnimationConstraint')\nend" },
	{ "both shoulders by their names", "feb-2027", "local new = arm:FindFirstChild('RightShoulder')\nif new and new:IsA('Motor6D') then return new end\nlocal old = torso and torso:FindFirstChild('Right Shoulder')\nif old and old:IsA('Motor6D') then return old end" },
	{ "the shoulder of an R6 avatar", "", "local new = arm:FindFirstChild('RightUpperArm')\nlocal old = torso and torso:FindFirstChild('Right Shoulder')\nif old and old:IsA('Motor6D') then old.Transform = turn end" },
	{ "one variable for the shoulders of both avatars", "feb-2027", "local joint = arm:FindFirstChild('RightShoulder')\nif not joint then joint = torso:FindFirstChild('Right Shoulder') end\nif joint:IsA('Motor6D') then joint.Transform = turn end" },
	{ "one line for the shoulders of both avatars", "feb-2027", "local joint = arm:FindFirstChild('RightShoulder') or torso:FindFirstChild('Right Shoulder')\nif joint:IsA('Motor6D') then joint.Transform = turn end" },
	{ "a neck joint kept in a variable", "feb-2027", "local neck = torso:WaitForChild('Neck')\nneck.C0 = original * tilt" },
	{ "a door joint kept in a variable", "", "local hinge = door:WaitForChild('Hinge')\nhinge.C0 = original * tilt" },

	-- Bugs ----------------------------------------------------------------------------------
	{ "coins changed on the player's device", "client-stats", "local player = game.Players.LocalPlayer\nbutton.Activated:Connect(function()\n\tplayer.leaderstats.Coins.Value += 10\nend)" },
	{ "reading coins on the player's device", "", "local player = game.Players.LocalPlayer\nlabel.Text = player.leaderstats.Coins.Value" },
	{ "a failed load treated as a new player", "ignored-load-error", "local store = DataStoreService:GetDataStore('C')\nPlayers.PlayerAdded:Connect(function(player)\n\tlocal ok, data = pcall(function() return store:GetAsync(player.UserId) end)\n\tcoins.Value = data or 0\nend)" },
	{ "a failed load handled", "", "local store = DataStoreService:GetDataStore('C')\nPlayers.PlayerAdded:Connect(function(player)\n\tlocal ok, data = pcall(function() return store:GetAsync(player.UserId) end)\n\tif not ok then player:Kick('Try again') return end\n\tcoins.Value = data or 0\nend)" },
	{ "no save when the server closes", "no-shutdown-save", "local store = DataStoreService:GetDataStore('C')\nPlayers.PlayerRemoving:Connect(function(player)\n\tpcall(function() store:SetAsync(player.UserId, 1) end)\nend)" },
	{ "server closing handled in another script", "", "local store = DataStoreService:GetDataStore('C')\nPlayers.PlayerRemoving:Connect(function(player)\n\tpcall(function() store:SetAsync(player.UserId, 1) end)\nend)", modules = { Closer = "game:BindToClose(function() saveAll() end)" } },
	{ "a new loop on every respawn", "stacking-loop", "player.CharacterAdded:Connect(function(character)\n\tRunService.Heartbeat:Connect(function() update(character) end)\nend)" },
	{ "a respawn loop that is cleaned up", "", "player.CharacterAdded:Connect(function(character)\n\tlocal link = RunService.Heartbeat:Connect(function() update(character) end)\n\tcharacter.Destroying:Once(function() link:Disconnect() end)\nend)" },
	{ "damage that the client reports", "client-amount", "remote.OnServerEvent:Connect(function(player, damage)\n\tlocal char = player.Character\n\tif not char then return end\n\tlocal hum = char:FindFirstChild('Humanoid')\n\tif not hum or hum.Health <= 0 then return end\n\thum.Health = hum.Health - damage\nend)" },
	{ "damage with a checked amount", "", "remote.OnServerEvent:Connect(function(player, damage)\n\tlocal hum = player.Character:FindFirstChild('Humanoid')\n\tlocal whole = math.floor(damage)\n\tif not hum or whole <= 0 then return end\n\thum.Health = hum.Health - whole\nend)" },
	{ "a reward that is stored inside a real object", "", "remote.OnServerEvent:Connect(function(player, animal)\n\tif typeof(animal) ~= 'Instance' or animal.Parent ~= animals then return end\n\tlocal coins = player.leaderstats.Coins\n\tcoins.Value = coins.Value + animal.Reward.Value\nend)" },
	{ "a small bonus added to stored coins", "", "remote.OnServerEvent:Connect(function(player, bonus)\n\tlocal data = profiles[player]\n\tdata.coins = data.coins + math.clamp(bonus, 0, 10)\n\tdata.gems = data.gems + math.min(bonus, 10)\nend)" },
	{ "repeat until false", "freezing-loop", "repeat\n\tspin()\nuntil false" },
	{ "while 1", "freezing-loop", "while 1 do\n\tspin()\nend" },
	{ "a retry helper", "", "local store = DataStoreService:GetDataStore('C')\nlocal function retry(work)\n\tfor try = 1, 3 do\n\t\tlocal ok, result = pcall(work)\n\t\tif ok then return result end\n\t\ttask.wait(try)\n\tend\nend\nlocal value = retry(function() return store:GetAsync('k') end)" },
}

local wrong = 0
for _, case in cases do
	local context = Checker.newContext()
	context.numbers = case.numbers or {}
	Checker.collect(case[3], context, "This")
	for name, source in case.modules or {} do
		Checker.collect(source, context, name)
	end
	local rules, seen = {}, {}
	for _, finding in Checker.checkScript(case[3], context) do
		if not seen[finding.rule] then
			seen[finding.rule] = true
			table.insert(rules, finding.rule)
		end
	end
	table.sort(rules)
	local got = table.concat(rules, " ")
	if got ~= case[2] then
		wrong += 1
		print(`WRONG  {case[1]}: expected [{case[2]}], got [{got}]`)
	end
end
print(`{#cases - wrong} of {#cases} tricky cases right`)
if wrong > 0 then
	error("tricky cases failed", 0)
end
