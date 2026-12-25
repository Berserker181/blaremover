-- Run from the project folder: luau tests/run.luau
local Tokenizer = require("../src/Tokenizer")
local Checker = require("../src/Checker")
local Report = require("../src/Report")
local Fixer = require("../src/Fixer")

local passed, failed = 0, 0
local function test(name: string, body: () -> ())
	local ok, message = pcall(body)
	if ok then
		passed += 1
	else
		failed += 1
		print("FAIL  " .. name .. "\n      " .. tostring(message))
	end
end

local function summary(findings): string
	local parts = {}
	for _, finding in findings do
		table.insert(parts, finding.rule .. "@" .. tostring(finding.line))
	end
	table.sort(parts)
	return table.concat(parts, " ")
end

local function expect(source: string, wanted: string)
	local actual = summary(Checker.checkScript(source))
	if actual ~= wanted then
		error(`expected [{wanted}] but got [{actual}]`, 0)
	end
end

local function values(source: string): string
	local parts = {}
	for _, token in Tokenizer.tokenize(source) do
		table.insert(parts, token.kind .. ":" .. token.value .. "@" .. token.line)
	end
	return table.concat(parts, " ")
end

local function expectTokens(source: string, wanted: string)
	local actual = values(source)
	if actual ~= wanted then
		error(`expected [{wanted}] but got [{actual}]`, 0)
	end
end

-- Reading code ---------------------------------------------------------------

test("reads names, symbols, numbers and strings with line numbers", function()
	expectTokens('a.b = "hi"\nc(1.5)', "name:a@1 symbol:.@1 name:b@1 symbol:=@1 string:hi@1 name:c@2 symbol:(@2 number:1.5@2 symbol:)@2")
end)
test("skips line comments and block comments", function()
	expectTokens("a -- b\n--[[ c\n d ]] e --[==[ ]] ]==] f", "name:a@1 name:e@3 name:f@3")
end)
test("reads long strings and escaped quotes", function()
	expectTokens('[[x\ny]] "a\\"b" z', 'string:x\ny@1 string:a\\"b@2 name:z@2')
end)
test("reads code inside interpolated strings", function()
	expectTokens("`hi {name}!` b", "string:hi @1 name:name@1 string:!@1 name:b@1")
end)
test("survives unfinished strings and comments", function()
	Tokenizer.tokenize('x = "abc')
	Tokenizer.tokenize("--[[ never closed")
	Tokenizer.tokenize("`a {b")
	expectTokens('x = "abc\ny', "name:x@1 symbol:=@1 string:abc@1 name:y@2")
end)

-- Player text shown without a filter -----------------------------------------

test("flags player text put straight on a sign", function()
	expect([[
remote.OnServerEvent:Connect(function(player, text)
	workspace.Sign.Gui.Label.Text = text
end)]], "unfiltered-text@2")
end)
test("flags player text sent to everyone", function()
	expect([[
remote.OnServerEvent:Connect(function(player: Player, message: string)
	remote:FireAllClients(player.Name, message)
end)]], "unfiltered-text@2")
end)
test("follows text through a variable and an interpolated string", function()
	expect([[
remote.OnServerEvent:Connect(function(player, data)
	local shown = `{player.Name}: {data.message}`
	label.Text = shown
end)]], "unfiltered-text@3")
end)
test("follows a handler that has its own name", function()
	expect([[
local function rename(player, petName)
	pet.Tag.Label.Text = petName
end
remote.OnServerEvent:Connect(rename)]], "unfiltered-text@2")
end)
test("flags text arriving through a RemoteFunction", function()
	expect([[
remote.OnServerInvoke = function(player, plate)
	car.Plate.Label.Text = plate
	return true
end]], "unfiltered-text@2")
end)
test("flags player text saved in a value everyone receives", function()
	expect([[
remote.OnServerEvent:Connect(function(player, petName)
	player.Pet.Title.Value = petName
	player:SetAttribute("PetName", petName)
end)]], "unfiltered-text@2 unfiltered-text@3")
end)
test("ignores numbers and objects sent to everyone", function()
	expect([[
remote.OnServerEvent:Connect(function(player, target, position)
	remote:FireAllClients(player, target, position)
	player.Selected.Value = target
end)]], "")
end)
test("ignores player input turned into a number", function()
	expect([[
remote.OnServerEvent:Connect(function(player, amount)
	local n = tonumber(amount)
	label.Text = n
end)]], "")
end)
test("ignores text the developer wrote", function()
	expect([[
remote.OnServerEvent:Connect(function(player, text)
	label.Text = "Round starting"
	remote:FireAllClients("Round starting")
end)]], "")
end)
test("ignores code that only appears in a comment or string", function()
	expect([[
-- remote.OnServerEvent:Connect(function(p, text) label.Text = text end)
local s = "player.Chatted:Connect(f)"]], "")
end)
test("ignores text changed outside the handler", function()
	expect([[
remote.OnServerEvent:Connect(function(player, text)
	if text then print("got it") end
end)
label.Text = text]], "")
end)
test("a one-line if does not end the handler early", function()
	expect([[
remote.OnServerEvent:Connect(function(player, text)
	local size = if #text > 5 then 1 else 2
	for i = 1, 3 do print(i) end
	repeat size += 1 until size > 9
	label.Text = text
end)]], "unfiltered-text@5")
end)

-- Filtered text and the one-minute limit --------------------------------------

test("asks about the limit when filtered text has none", function()
	expect([[
remote.OnServerEvent:Connect(function(player, text)
	local result = TextService:FilterStringAsync(text, player.UserId)
	label.Text = result:GetNonChatStringForBroadcastAsync()
end)]], "no-minute-limit@1")
end)
test("accepts filtered text with a one-minute limit", function()
	expect([[
local COOLDOWN_TIME = 60
local last = {}
remote.OnServerEvent:Connect(function(player, text)
	if last[player] and os.clock() - last[player] < COOLDOWN_TIME then return end
	last[player] = os.clock()
	local result = TextService:FilterStringAsync(text, player.UserId)
	label.Text = result:GetNonChatStringForBroadcastAsync()
end)]], "")
end)
test("finds the filter and the limit inside helper functions", function()
	expect([[
local function clean(player, text)
	return TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()
end
local function canPost(player)
	return os.time() - (last[player] or 0) >= 60
end
remote.OnServerEvent:Connect(function(player, text)
	if not canPost(player) then return end
	label.Text = clean(player, text)
end)]], "")
end)
test("flags the original text shown after filtering a copy", function()
	expect([[
remote.OnServerEvent:Connect(function(player, text)
	local clean = TextService:FilterStringAsync(text, player.UserId)
	label.Text = text
end)]], "unfiltered-text@3")
end)
test("accepts a filter wrapped in pcall", function()
	expect([[
remote.OnServerEvent:Connect(function(player, text)
	if os.clock() - last[player] < 60 then return end
	local ok, clean = pcall(function()
		return TextService:FilterStringAsync(text, player.UserId):GetNonChatStringForBroadcastAsync()
	end)
	if ok then label.Text = clean end
end)]], "")
end)
test("trusts a filter helper from another script by its name", function()
	expect([[
remote.OnServerEvent:Connect(function(player, text)
	if RateLimiter:isLimited(player) then return end
	label.Text = Util.filterText(player, text)
end)]], "")
end)
test("flags a limit shorter than a minute", function()
	expect([[
local COOLDOWN = 5
remote.OnServerEvent:Connect(function(player, text)
	if os.clock() - (last[player] or 0) < COOLDOWN then return end
	label.Text = Util.filterText(player, text)
end)]], "short-limit@1")
end)

-- Old chat calls --------------------------------------------------------------

test("asks about old chat calls", function()
	expect([[
game:GetService("Chat"):Chat(part, "hello")
StarterGui:SetCore("ChatMakeSystemMessage", { Text = "hi" })]], "old-chat-call@1 old-chat-call@2")
end)

-- May 2027 ----------------------------------------------------------------------

test("lists chat code that stops working in May 2027", function()
	expect([[
player.Chatted:Connect(print)
channel:SendAsync("gg")
TextChatService.OnIncomingMessage = function(message)
	local props = Instance.new("TextChatMessageProperties")
	props.PrefixText = "[VIP] " .. message.PrefixText
	log(message.Text)
	return props
end]], "may-2027@1 may-2027@2 may-2027@3 may-2027@5 may-2027@6")
end)
test("finds message text read in MessageReceived", function()
	expect([[
TextChatService.MessageReceived:Connect(function(msg: TextChatMessage)
	addLine(msg.TextSource.Name, msg.Text, msg.Translation)
end)]], "may-2027@2")
end)
test("does not confuse a label's Text with a chat message", function()
	expect([[
local box = script.Parent
print(box.Text, frame.Translation)]], "")
end)

-- Whole game ------------------------------------------------------------------

local function expectPlace(place, wanted: string)
	local actual = summary(Checker.checkPlace(place))
	if actual ~= wanted then
		error(`expected [{wanted}] but got [{actual}]`, 0)
	end
end
test("flags the old chat system setting", function()
	expectPlace({ chatVersion = "LegacyChatService", adminTools = {}, textBoxes = {} }, "old-chat-system@nil")
	expectPlace({ chatVersion = "TextChatService", adminTools = {}, textBoxes = {} }, "")
end)
test("asks about admin tools and lists text boxes", function()
	expectPlace({ chatVersion = "TextChatService", adminTools = { "Adonis_Loader" }, textBoxes = { "StarterGui.Shop.Search" } }, "admin-tool@nil text-box@nil")
end)
test("recognises common admin tools by name only", function()
	assert(Checker.isAdminTool("Adonis_Loader") and Checker.isAdminTool("Kohl's Admin Infinite") and Checker.isAdminTool("HD Admin"), "missed an admin tool")
	assert(not Checker.isAdminTool("AdminDoor") and not Checker.isAdminTool("Shop"), "wrong match")
end)

-- Every finding is useful ------------------------------------------------------

test("every finding explains itself and never promises safety", function()
	local all = Checker.checkScript("player.Chatted:Connect(print)\nr.OnServerEvent:Connect(function(p, text) l.Text = text end)")
	assert(#all == 2, "expected 2 findings, got " .. #all)
	for _, finding in all do
		assert(table.find(Checker.LABELS, finding.label), "bad label")
		assert(#finding.title > 0 and #finding.why > 0 and #finding.todo > 0, "missing text")
		local words = string.lower(finding.title .. finding.why .. finding.todo)
		assert(not string.find(words, "compliant") and not string.find(words, "safe"), "promises safety")
	end
end)
test("does not crash on broken code", function()
	for _, source in { "", "end end end", "function(", "r.OnServerEvent:Connect(function(p, text", "r.OnServerEvent:Connect(", ".OnServerInvoke =" } do
		Checker.checkScript(source)
	end
end)

-- Hackable code ------------------------------------------------------------------

test("flags coins, damage and stats decided by the player", function()
	expect([[
remote.OnServerEvent:Connect(function(player, amount, target)
	player.leaderstats.Coins.Value += amount
	target.Humanoid:TakeDamage(amount)
	target.Humanoid.Health = amount
	player.leaderstats.Coins.Value = player.leaderstats.Coins.Value - amount
end)]], "client-amount@2 client-amount@3 client-amount@4 client-amount@5")
end)
test("follows a player's amount through a variable", function()
	expect([[
remote.OnServerEvent:Connect(function(player, data)
	local reward = tonumber(data.reward)
	player.leaderstats.Coins.Value += reward
end)]], "client-amount@3")
end)
test("accepts amounts the server checks or looks up", function()
	expect([[
a.OnServerEvent:Connect(function(player, amount)
	if amount > 0 and amount <= player.leaderstats.Coins.Value then
		player.leaderstats.Coins.Value -= amount
	end
end)
b.OnServerEvent:Connect(function(player, item)
	player.leaderstats.Coins.Value -= PRICES[item]
end)
c.OnServerEvent:Connect(function(player, amount)
	player.leaderstats.Coins.Value += math.clamp(amount, 0, 10)
end)
d.OnServerEvent:Connect(function(player)
	player.leaderstats.Coins.Value += 10
end)]], "")
end)

-- Hidden code ----------------------------------------------------------------------

test("flags code loaded from somewhere you can't see", function()
	expect("require(1234567890)\nrequire(0x4995FF)\nloadstring(code)()\ngetfenv(1).x = 1\ngame:GetService('InsertService'):LoadAsset(5)",
		"hidden-code@1 hidden-code@2 hidden-code@3 hidden-code@4 hidden-code@5")
end)
test("accepts normal requires", function()
	expect("local m = require(script.Parent.Module)\nlocal n = require('./Other')", "")
end)
test("flags code pushed far off the side of the screen", function()
	expect("local a = 1" .. string.rep(" ", 200) .. "evil()", "off-screen-code@1")
	expect("local a = 1" .. string.rep(" ", 200) .. "\nlocal b = 2", "")
end)
test("flags scrambled code but not long tables of data", function()
	expect('local s = "' .. string.rep("\\104", 60) .. '"', "scrambled-code@1")
	expect("local s = string.char(" .. string.rep("104, ", 40) .. "1)", "scrambled-code@1")
	expect("local levels = {" .. string.rep("104, ", 400) .. "1}", "")
end)
test("notices scripts with blank or known virus names", function()
	assert(Checker.isSuspiciousName("   ") and Checker.isSuspiciousName("") and Checker.isSuspiciousName("Vaccine") and Checker.isSuspiciousName("Anti-Lag"), "missed a name")
	assert(not Checker.isSuspiciousName("Main") and not Checker.isSuspiciousName("SpreadShot"), "wrong match")
end)

-- Serious bugs ----------------------------------------------------------------------

test("flags save data requests that can stop the script", function()
	expect([[
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
game.Players.PlayerRemoving:Connect(function(player)
	store:SetAsync(player.UserId, 5)
end)
local coins = store:GetAsync("a")]], "no-shutdown-save@3 unprotected-save@3 unprotected-save@5")
end)
test("accepts protected save data requests", function()
	expect([[
local store = game:GetService("DataStoreService"):GetDataStore("Coins")
local ok, coins = pcall(function() return store:GetAsync("a") end)
if not ok then warn(coins) end
local function load(id) return store:GetAsync(id) end
pcall(load, 1)
pcall(store.SetAsync, store, "a", 1)
local page = HttpService:GetAsync("https://example.com")]], "")
end)
test("ignores GetAsync when the script has no data store", function()
	expect('local page = http:GetAsync("x")', "")
end)
test("flags loops that freeze the game", function()
	expect("while true do\n\tspin()\nend", "freezing-loop@1")
	expect("while true do\n\tspin()\n\ttask.wait()\nend", "")
	expect("local function step() task.wait(1) end\nwhile true do step() end", "")
	expect("while true do if done then break end end", "")
	expect("while true do RunService.Heartbeat:Wait() end", "")
end)

-- Helpers in other scripts -------------------------------------------------------------

test("trusts a filter and a limit kept in another script", function()
	local context = Checker.newContext()
	Checker.collect("local M = {}\nfunction M.tidy(player, text)\n\treturn TextService:FilterStringAsync(text, player.UserId)\nend\nfunction M.mayWrite(p) return os.clock() - last[p] > 60 end\nreturn M", context)
	local source = "r.OnServerEvent:Connect(function(player, text)\n\tif not Lib.mayWrite(player) then return end\n\tlabel.Text = Lib.tidy(player, text)\nend)"
	assert(summary(Checker.checkScript(source)) == "unfiltered-text@3", "alone it can't know")
	assert(summary(Checker.checkScript(source, context)) == "", summary(Checker.checkScript(source, context)))
end)
test("finds player text handed to a function in another script", function()
	local context = Checker.newContext()
	Checker.collect("local Signs = {}\nfunction Signs.write(sign, words)\n\tsign.Label.Text = words\nend\nreturn Signs", context)
	local source = "r.OnServerEvent:Connect(function(player, text)\n\tSigns.write(sign, text)\nend)"
	assert(summary(Checker.checkScript(source, context)) == "unfiltered-text@2", summary(Checker.checkScript(source, context)))
	assert(summary(Checker.checkScript("Signs.write(sign, 'Welcome')", context)) == "", "developer text is fine")
end)

test("follows an amount into another script", function()
	local context = Checker.newContext()
	Checker.collect("local Bank = {}\nfunction Bank.give(player, n)\n\tplayer.leaderstats.Cash.Value += n\nend\nreturn Bank", context, "Bank")
	local bad = "r.OnServerEvent:Connect(function(player, amount)\n\tBank.give(player, amount)\nend)"
	assert(summary(Checker.checkScript(bad, context)) == "client-amount@2", summary(Checker.checkScript(bad, context)))
	local good = "r.OnServerEvent:Connect(function(player, amount)\n\tif amount > 50 then return end\n\tBank.give(player, amount)\nend)"
	assert(summary(Checker.checkScript(good, context)) == "", summary(Checker.checkScript(good, context)))
end)
test("checks a handler that lives in another script", function()
	local context = Checker.newContext()
	Checker.collect("local H = {}\nfunction H.rename(player, words)\n\tpet.Label.Text = words\nend\nreturn H", context, "Handlers")
	local source = "local H = require(script.Handlers)\nr.OnServerEvent:Connect(H.rename)"
	assert(summary(Checker.checkScript(source, context)) == "unfiltered-text@2", summary(Checker.checkScript(source, context)))
end)
test("tells apart helpers with the same name in different scripts", function()
	local context = Checker.newContext()
	Checker.collect("local A = {}\nfunction A.set(label, words) label.Text = words end\nreturn A", context, "RawSigns")
	Checker.collect("local B = {}\nfunction B.set(label, words) label.Text = TextService:FilterStringAsync(words, 1) end\nreturn B", context, "CleanSigns")
	local function use(module) return `local S = require(script.{module})\nr.OnServerEvent:Connect(function(player, text)\n\tif limiter:isLimited(player) then return end\n\tS.set(label, text)\nend)` end
	assert(summary(Checker.checkScript(use("RawSigns"), context)) == "unfiltered-text@4", "missed the raw one")
	assert(summary(Checker.checkScript(use("CleanSigns"), context)) == "", "blamed the clean one")
end)
test("knows a save function is protected by the script that calls it", function()
	local context = Checker.newContext()
	Checker.collect("game.Players.PlayerRemoving:Connect(function(p) pcall(Data.save, p) end)\ngame:BindToClose(saveAll)", context, "Main")
	local source = 'local store = game:GetService("DataStoreService"):GetDataStore("C")\nfunction Data.save(p)\n\tstore:SetAsync(p.UserId, 1)\nend'
	assert(summary(Checker.checkScript(source, context)) == "", summary(Checker.checkScript(source, context)))
	assert(summary(Checker.checkScript(source)) == "unprotected-save@3", "alone it is unprotected")
end)

-- Harder cases ------------------------------------------------------------------------

test("catches half-finished amount checks", function()
	-- A negative price gives coins away; a check that is only "above zero" allows a billion.
	expect("r.OnServerEvent:Connect(function(p, cost)\n\tif p.leaderstats.Coins.Value >= cost then\n\t\tp.leaderstats.Coins.Value -= cost\n\tend\nend)", "client-amount@3")
	expect("r.OnServerEvent:Connect(function(p, amount)\n\tif amount > 0 then\n\t\tprofile.Data.Cash += amount\n\tend\nend)", "client-amount@3")
	expect("r.OnServerEvent:Connect(function(p, amount)\n\tif typeof(amount) ~= 'number' then return end\n\tp:SetAttribute('Coins', amount)\nend)", "client-amount@3")
end)
-- From Roblox's "Securing the client-server boundary": a hacker can send a table that looks like an item.
test("flags a price read from an item the player sent", function()
	expect("r.OnServerEvent:Connect(function(p, item)\n\tif p.leaderstats.Coins.Value >= item.Price.Value then\n\t\tp.leaderstats.Coins.Value -= item.Price.Value\n\tend\nend)", "client-amount@3")
end)
test("accepts a price once the item is known to be real", function()
	expect("r.OnServerEvent:Connect(function(p, item)\n\tif typeof(item) ~= 'Instance' or not item:IsDescendantOf(itemFolder) then return end\n\tp.leaderstats.Coins.Value -= item.Price.Value\nend)", "")
	expect("r.OnServerEvent:Connect(function(p, item)\n\tp.leaderstats.Coins.Value -= Shop.getPrice(item)\nend)", "")
end)
test("flags letting players delete any object", function()
	expect("r.OnServerEvent:Connect(function(p, target: Instance)\n\ttarget:Destroy()\nend)", "client-delete@2")
	expect("r.OnServerEvent:Connect(function(p, target)\n\tif target:IsA('Part') then Debris:AddItem(target, 1) end\nend)", "client-delete@2")
	expect("r.OnServerEvent:Connect(function(p, target)\n\tif target:IsDescendantOf(plots[p]) then target:Destroy() end\nend)", "")
	expect("r.OnServerEvent:Connect(function(p, target)\n\tif target:GetAttribute('Owner') == p.UserId then target:Destroy() end\n\tlocal old = make()\n\told:Destroy()\nend)", "")
end)
test("flags the old filter that now returns blank text", function()
	expect("local shown = result:GetChatForUserAsync(player.UserId)", "blank-filter@1")
end)
test("lists code that breaks with the February 2027 avatar joints", function()
	expect("if j:IsA('Motor6D') then end\nlocal k = arm:FindFirstChildOfClass('Motor6D')\nhead.Neck.C0 = x", "feb-2027@1 feb-2027@2 feb-2027@3")
	expect("local weld = Instance.new('Motor6D')\nweld.C0 = CFrame.new()", "")
end)
test("flags a private message sent to another player", function()
	expect("r.OnServerEvent:Connect(function(player, target, message)\n\tr:FireClient(target, message)\nend)", "unfiltered-text@2")
	expect("r.OnServerEvent:Connect(function(player, message)\n\tr:FireClient(player, message)\nend)", "")
end)
test("ignores server lookups and object names", function()
	expect("r.OnServerEvent:Connect(function(player, id, target)\n\tlabel.Text = ITEMS[id].Title\n\tlabel.Text = getTitle(id)\n\tlabel.Text = target.Name\nend)", "")
end)
test("handles several values on one line", function()
	expect("r.OnServerEvent:Connect(function(player, data)\n\tlocal words, size = data.text, data.size\n\tremote:FireAllClients(size)\n\tlabel.Text = words\nend)", "unfiltered-text@4")
end)
test("a table field does not replace a variable with the same name", function()
	expect("r.OnServerEvent:Connect(function(player, text)\n\tlocal t = { text = 'x' }\n\tlabel.Text = text\nend)", "unfiltered-text@3")
end)
test("reads nested if values without losing its place", function()
	expect("r.OnServerEvent:Connect(function(player, text)\n\tlocal a = if x then 1 else if y then 2 else 3\n\tlabel.Text = text\nend)\nlabel.Text = text", "unfiltered-text@3")
end)
test("sees a hidden asset number kept in a variable", function()
	expect("local id = 1234567\nrequire(id)", "hidden-code@2")
end)
test("a wait in a separate thread does not stop a freeze", function()
	expect("while true do\n\ttask.spawn(function() task.wait(1) end)\nend", "freezing-loop@1")
	expect("while true do\n\tpcall(function() task.wait(1) end)\nend", "")
end)
test("lists odd script names and scripts it couldn't read", function()
	expectPlace({ chatVersion = "TextChatService", adminTools = {}, textBoxes = {}, oddNames = { "Workspace.Tree.(blank name)" }, unread = { "ServerStorage.Locked" } }, "odd-name@nil unread-script@nil")
end)

-- Fixes ------------------------------------------------------------------------------

local function fixFirst(source: string): (string?, any)
	local finding = Checker.checkScript(source)[1]
	return Fixer.apply(source, finding), finding
end
local function expectFixed(source: string, parts: { string })
	local fixed, finding = fixFirst(source)
	assert(fixed, "no fix offered for " .. finding.rule)
	for _, part in parts do
		assert(string.find(fixed, part, 1, true), `missing [{part}] in:\n{fixed}`)
	end
	local left = summary(Checker.checkScript(fixed))
	assert(left == "", "still finds: " .. left)
	assert(#Fixer.preview(finding) > 0, "no preview")
end
test("adds a filter and a one-minute limit", function()
	expectFixed("--!strict\nremote.OnServerEvent:Connect(function(player, petName)\n\tlabel.Text = petName\nend)",
		{ "--!strict\n", "FilterStringAsync", "< 60", 'petName = ChatRules_filter(player, petName, "petName")', "\tlabel.Text = petName\nend)" })
end)
test("fixes a handler written on one line", function()
	expectFixed("r.OnServerEvent:Connect(function(p, text) l.Text = text end)", { "if not text then return end l.Text = text end)" })
end)
test("adds only a limit when the text is already filtered", function()
	expectFixed("r.OnServerEvent:Connect(function(player, text)\n\tl.Text = Util.filterText(player, text)\nend)", { "ChatRules_tooSoon(player" })
end)
test("fixing two handlers adds the helper once", function()
	local source = "a.OnServerEvent:Connect(function(p, text) l.Text = text end)\nb.OnServerEvent:Connect(function(p, note) m.Text = note end)"
	local once = fixFirst(source) :: string
	local twice = fixFirst(once) :: string
	local _, count = string.gsub(twice, "local function ChatRules_filter", "")
	assert(count == 1 and summary(Checker.checkScript(twice)) == "", twice)
end)
test("raises a short limit to 60 seconds", function()
	expectFixed("local COOLDOWN = 5\nr.OnServerEvent:Connect(function(player, text)\n\tif os.clock() - (last[player] or 0) < COOLDOWN then return end\n\tl.Text = Util.filterText(player, text)\nend)", { "local COOLDOWN = 60\n" })
end)
test("adds a wait to a freezing loop", function()
	expectFixed("while true do\n\tspin()\nend", { "while true do task.wait()\n\tspin()" })
end)
test("swaps the blank filter for the working one", function()
	expectFixed("local shown = result:GetChatForUserAsync(player.UserId)", { "result:GetNonChatStringForUserAsync(player.UserId)" })
end)
test("protects a save request", function()
	expectFixed('local store = game:GetService("DataStoreService"):GetDataStore("C")\nif x then\n\tstore:SetAsync(id, { a = 1 })\nend', { "pcall(function() store:SetAsync(id, { a = 1 }) end)", "warn(" })
end)
test("does not offer a fix it can't be sure of", function()
	for _, source in {
		"r.OnServerEvent:Connect(function(p, data) l.Text = data.message end)", -- text inside a table
		"r.OnServerEvent:Connect(function(p, name, bio) l.Text = name m.Text = bio end)", -- two texts
		"r.OnServerEvent:Connect(function(p, amount) p.Coins.Value += amount end)", -- only the owner knows the right amount
		'local s = game:GetService("DataStoreService"):GetDataStore("C")\nlocal v = s:GetAsync("a")', -- a failed load needs a decision
		"require(1234567890)",
	} do
		local fixed, finding = fixFirst(source)
		assert(fixed == nil, "should not fix: " .. source)
		assert(finding.edits == nil, "should not show a Fix button")
	end
end)
test("refuses to fix a script that changed since the check", function()
	local source = "while true do\n\tspin()\nend"
	local finding = Checker.checkScript(source)[1]
	assert(Fixer.apply("-- new line\n" .. source, finding) == nil, "used an old position")
end)
test("writes a message for the user's AI", function()
	local source = "r.OnServerEvent:Connect(function(p, amount)\n\tp.Coins.Value += amount\nend)"
	local finding = Checker.checkScript(source)[1]
	finding.where = "ServerScriptService.Shop"
	local text = Fixer.askAI(source, finding)
	for _, part in { "ServerScriptService.Shop", "line 2", "p.Coins.Value += amount", "Explain the cause before changing anything" } do
		assert(string.find(text, part, 1, true), "missing: " .. part)
	end
end)

-- The report ------------------------------------------------------------------

local function sample()
	local findings = Checker.checkScript("a.Chatted:Connect(f)\nb.Chatted:Connect(f)\nr.OnServerEvent:Connect(function(p, text) l.Text = text end)")
	for _, finding in findings do
		finding.where = "ServerScriptService.Main"
	end
	return findings
end
test("groups repeated findings and puts the most urgent first", function()
	local groups = Report.group(sample())
	assert(#groups == 2, "expected 2 groups, got " .. #groups)
	assert(groups[1].label == "Fix this" and #groups[1].places == 1, "urgent group should be first")
	assert(groups[2].label == "May 2027" and #groups[2].places == 2, "repeats should share a group")
	assert(groups[2].places[2].line == 2 and groups[2].places[2].where == "ServerScriptService.Main", "place lost its details")
end)
test("sums up the result in one sentence", function()
	assert(Report.summary(sample(), 4, 0) == "Checked 4 scripts. 1 to fix, 2 to change by May 2027.", Report.summary(sample(), 4, 0))
	assert(Report.summary({}, 1, 0) == "Checked 1 script. Nothing found by these checks. That doesn't mean Roblox will agree.", Report.summary({}, 1, 0))
	assert(string.find(Report.summary({}, 3, 2), "2 scripts couldn't be read.", 1, true), "hides unread scripts")
end)
test("writes a report that can be pasted elsewhere", function()
	local text = Report.toText(sample(), 4, 0)
	for _, part in { "FIX THIS: Player text is shown without a filter", "ServerScriptService.Main, line 3", "What to do:", "It can't tell you how Roblox will judge your game." } do
		assert(string.find(text, part, 1, true), "missing: " .. part)
	end
end)

-- Problems that travel through several scripts ----------------------------------

local BOARD = "local Board = {}\nfunction Board.show(words)\n\tBoard.sign.Text = words\nend\nreturn Board"
local function handler(name: string): string
	return `local Board = require(script.Parent.Board)\nremotes.{name}.OnServerEvent:Connect(function(player, words)\n\tif cooldown[player] then return end\n\tBoard.show(words)\nend)`
end
local function connected()
	local context, findings, files = Checker.newContext(), {}, {}
	local scripts = { Board = BOARD, News = handler("News"), Shout = handler("Shout"), Motto = handler("Motto") }
	for name, source in scripts do
		files[name] = Checker.collect(source, context, name, "Game." .. name, name)
	end
	for _, name in { "News", "Shout", "Motto" } do
		for _, finding in Checker.checkScript(scripts[name], context, name, "Game." .. name, name) do
			finding.where = "Game." .. name
			table.insert(findings, finding)
		end
	end
	return findings, context, files, scripts
end
test("shows every script a problem passes through", function()
	local findings = connected()
	assert(#findings == 3, "expected 3 findings, got " .. #findings)
	local path = findings[1].path
	assert(path and #path == 2, "expected a path with 2 steps")
	assert(path[1].where == "Game.News" and path[1].line == 4, "should start at the player's message")
	assert(path[2].where == "Game.Board" and path[2].line == 3 and path[2].code == "Board.sign.Text = words" and path[2].target == "Board", "should end where the text is shown")
end)
test("says when many problems meet in one place", function()
	local findings = connected()
	local meet = Report.group(findings)[1].meet
	assert(meet and meet.count == 3 and meet.where == "Game.Board" and meet.line == 3 and meet.target == "Board", "did not find the shared line")
	assert(Report.group({ findings[1], findings[2] })[1].meet == nil, "two is not many")
	local text = Report.toText(findings, 4, 0)
	assert(string.find(text, "3 of these meet at Game.Board, line 3", 1, true), "the report hides the shared line")
	assert(string.find(text, "then Game.Board, line 3\n        Board.sign.Text = words", 1, true), "the report hides the way there")
end)
test("gives the user's AI the code from every script on the way", function()
	local findings, _, _, scripts = connected()
	local text = Fixer.askAI(scripts.News, findings[1])
	for _, part in { "Script: Game.News, line 4", "Game.Board, line 3", "function Board.show(words)" } do
		assert(string.find(text, part, 1, true), "missing: " .. part)
	end
end)
test("forgets the old version of a script when it changes", function()
	local _, context, files, scripts = connected()
	Checker.forget(context, files.Board)
	Checker.collect(string.gsub(BOARD, "= words", "= Filter.clean(words)"), context, "Board")
	local found = Checker.checkScript(scripts.News, context, "News")
	assert(#found == 0, "still used the old script: " .. summary(found))
end)
test("cuts long lines without breaking a letter in half", function()
	local finding = Checker.checkScript("while true do local a = '" .. string.rep("é", 60) .. "' end")[1]
	assert(finding.code and utf8.len(finding.code), "broke a letter")
end)

print(`{passed} passed, {failed} failed`)
if failed > 0 then
	error("tests failed", 0)
end
