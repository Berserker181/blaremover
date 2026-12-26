-- Added after the plugin and the shared tests by tests/studio-test.mjs. Runs in the real Studio, only in the test
-- place, and prints what it finds, because a script can't press a plugin's buttons for us.
-- "CRC WANT off" and "CRC WANT on" ask tests/studio-run.mjs to stop and start the checker program.
local marker = game:GetService("ServerStorage"):FindFirstChild("ChatRuleCheckerTestPlace")
local StudioTestService: any = game:GetService("StudioTestService" :: any)
if marker and RunService:IsRunning() then
	-- This copy of the plugin is inside the playtest that the one below starts.
	if RunService:IsServer() then
		task.delay(8, function() StudioTestService:EndTest("done") end)
	end
elseif marker then
	task.spawn(function()
		local s = { game = game:GetService("ServerScriptService"), gui = game:GetService("StarterGui") }
		local failures, passes = 0, 0
		local function report(name: string, ok: boolean, detail: any?)
			if ok then passes += 1 else failures += 1 end
			print(`CRC {if ok then "PASS" else "FAIL"} {name}{if detail ~= nil then ": " .. tostring(detail) else ""}`)
		end
		local function isShown(object: any): boolean
			while object ~= widget do
				if object:IsA("GuiObject") and not object.Visible then return false end
				object = object.Parent
			end
			return true
		end
		local function texts(): { any }
			local list = {}
			for _, object: any in widget:GetDescendants() do
				if (object:IsA("TextLabel") or object:IsA("TextButton") or object:IsA("TextBox")) and isShown(object) then table.insert(list, object) end
			end
			return list
		end
		local function onScreen(text: string): any
			for _, object in texts() do
				if string.find(object.Text, text, 1, true) then return object end
			end
			return nil
		end
		-- Waits for something, because Studio needs its time.
		local function waitFor(what: string, ready: () -> any, seconds: number?): number
			local started = os.clock()
			while not ready() do
				if os.clock() - started > (seconds or 15) then error(`waited in vain for {what}`, 0) end
				task.wait(0.05)
			end
			return os.clock() - started
		end
		local function waitForText(text: string, seconds: number?): number
			return waitFor(`"{text}"`, function() return onScreen(text) end, seconds)
		end
		local function idle() waitFor("the end of the work", function() return not busy end, 60) end
		local function has(rule: string, where: string?): any
			for _, finding in session.findings do
				if finding.rule == rule and (not where or finding.where == where) then return finding end
			end
			return nil
		end
		-- The link to a problem in the list. The line above the list that says where to start names scripts too.
		local function inList(where: string): boolean
			for _, object in texts() do
				if string.find(object.Text, where, 1, true) == 1 or string.find(object.Text, "NEW: " .. where, 1, true) == 1 then return true end
			end
			return false
		end
		local function newScript(name: string, source: string, parent: Instance): any
			local made = Instance.new("Script") :: any
			made.Name, made.Source, made.Parent = name, source, parent
			return made
		end
		local LOOP = "while true do\n\tscript.Parent.Transparency += 0.1\nend"

		-- Each step starts with the same game, whatever became of the step before.
		local PLACES = { s.game, s.gui, workspace, game:GetService("ServerStorage") }
		local original, atStart = {}, {}
		for _, place in PLACES do
			for _, object in place:GetChildren() do original[object] = { parent = place, name = object.Name } end
		end
		for _, object: any in s.game:GetDescendants() do
			if object:IsA("LuaSourceContainer") then atStart[object] = object.Source end
		end
		local send = Program.send
		local usual: { string } = {}
		local function list(): { string }
			local all = {}
			for _, finding in session.findings do table.insert(all, `{finding.rule} {finding.where}:{finding.line}`) end
			table.sort(all)
			return all
		end
		local function fresh()
			Program.send = send
			print("CRC WANT on")
			waitFor("the program", function() return (pcall(Program.start)) end, 60)
			idle()
			for _, document in ScriptEditorService:GetScriptDocuments() do
				if not document:IsCommandBar() then document:CloseAsync() end
			end
			for _, place in PLACES do
				for _, object in place:GetChildren() do
					if not original[object] and not object:IsA("Terrain") and not object:IsA("Camera") then object:Destroy() end
				end
			end
			for object, was in original do
				if object.Name ~= was.name then object.Name = was.name end
				if object.Parent ~= was.parent then object.Parent = was.parent end
			end
			for object, source in atStart do
				if object.Source ~= source then object.Source = source end
			end
			settingsStore.values.watch = true
			table.clear(session.done)
			table.clear(session.undone)
			session.events, session.isStale = {}, true
			session:setLooksForNames(false)
			window.setInside(nil)
			Selection:Set({})
			if #usual > 0 then
				waitFor("the usual problems", function() return not busy and table.concat(list(), "|") == table.concat(usual, "|") end, 30)
			end
		end
		-- A step that fails doesn't change what the next one finds.
		local function step(name: string, body: () -> any)
			local clean, problem = pcall(fresh)
			if not clean then
				report(name, false, `couldn't start with a fresh game: {problem}`)
				return
			end
			local ok, detail = pcall(body)
			report(name, ok, detail)
			if not ok then
				local seen = {}
				for _, object in texts() do table.insert(seen, (string.gsub(string.sub(object.Text, 1, 80), "\n", " / "))) end
				print("CRC SCREEN " .. table.concat(seen, " | "))
			end
		end

		task.wait(3)
		widget.Enabled = true
		task.wait(1)
		print("CRC INFO " .. string.gsub(details(), "\n", " | "))
		local before = { off = settingsStore.off, views = settingsStore.views }
		report("shared tests", runTests("CRC SHARED ") == 0)

		step("a check finds what is in the test place", function()
			local started = os.clock()
			check()
			idle()
			local took = math.round((os.clock() - started) * 1000)
			for _, finding in session.findings do
				local way = {}
				for _, place in finding.path or {} do table.insert(way, `{place.where}:{place.line}`) end
				print(`CRC FOUND {finding.rule} {finding.where}:{finding.line} {table.concat(way, " > ")}`)
			end
			for _, rule in { "unfiltered-text", "client-amount", "missing-function", "freezing-loop", "broken-script", "failing-line" } do
				assert(has(rule), rule .. " wasn't found")
			end
			assert(not has("broken-script", "ServerScriptService.NewSyntax"), "if local is called broken")
			usual = list()
			return `{session.scripts} scripts, {#session.findings} problems, {took} ms`
		end)
		task.wait(1)
		step("no text is cut off", function()
			settingsStore:turnOff("odd-name", false)
			local squeezed, count = 0, 0
			-- With the rare filters open and closed. A run before this one can have left them open.
			for _, isOpen in { true, false } do
				settingsStore:set("filters", isOpen)
				show()
				task.wait(0.5)
				assert(onScreen(if isOpen then "Fewer filters" else "More filters"), "the filters didn't change")
				for _, object in texts() do
					count += 1
					local size, needs = object.AbsoluteSize, object.TextBounds
					local isThin = size.X < 20 and needs.Y > object.TextSize * 1.5 -- A letter or two on each line.
					if object.Text ~= "" and size.Y > 0 and (size.Y < needs.Y - 1 or size.X < needs.X - 1 or isThin) then
						squeezed += 1
						print(`CRC SQUEEZED "{object.Text}" {tostring(size)} needs {tostring(needs)}`)
					end
				end
			end
			assert(squeezed == 0 and count > 40, `{squeezed} of {count}`)
			return `{count} texts`
		end)
		step("the page says where to start", function() return assert(onScreen("Start here: "), "no advice").Text end)
		step("opens a script at the right line, and shows only its problems", function()
			local finding = assert(has("client-amount"))
			local place = finding.path and finding.path[#finding.path] or finding
			openPlace({ target = finding.target, line = finding.line })
			waitFor("the script", function() return ScriptEditorService:FindScriptDocument(finding.target) end)
			task.wait(1)
			local line = ScriptEditorService:FindScriptDocument(finding.target):GetSelectionStart()
			assert(line == finding.line, `the cursor is on line {line}, not {finding.line}`)
			waitForText("Open script ")
			assert(place)
		end)
		step("typing in an open script updates the list", function()
			local made = newScript("Typed", "print(1)", s.game)
			waitFor("the script in the list", function() return session.idOf[made] end)
			ScriptEditorService:OpenScriptDocumentAsync(made)
			waitFor("the script", function() return ScriptEditorService:FindScriptDocument(made) end)
			ScriptEditorService:FindScriptDocument(made):EditTextAsync(LOOP, 1, 1, 1, 9)
			local took = waitFor("the problem", function() return has("freezing-loop", "ServerScriptService.Typed") end)
			waitForText("NEW: ServerScriptService.Typed")
			ScriptEditorService:FindScriptDocument(made):CloseAsync()
			made.Parent = nil
			waitFor("its end", function() return not has("freezing-loop", "ServerScriptService.Typed") end)
			return string.format("after %.1f s", took)
		end)
		step("a script that something else changes updates the list", function()
			local made = newScript("Quiet", "print(1)", s.game)
			waitFor("the script in the list", function() return session.idOf[made] end)
			made.Source = LOOP
			local took = waitFor("the problem", function() return has("freezing-loop", "ServerScriptService.Quiet") end)
			made.Name = "Renamed"
			waitFor("the new name", function() return has("freezing-loop", "ServerScriptService.Renamed") end)
			made:Destroy()
			waitFor("its end", function() return not has("freezing-loop", "ServerScriptService.Renamed") end)
			return string.format("after %.1f s", took)
		end)
		step("what counts is what happens on every path", function()
			local CHECK = 'if typeof(amount) ~= "number" or amount ~= amount or amount < 1 or amount > 10 then return end'
			local function remote(check: string): string
				return `game.ReplicatedStorage.Paid.OnServerEvent:Connect(function(player, amount)\n\t{check}\n\tplayer.leaderstats.Coins.Value += amount\nend)`
			end
			local made = {
				newScript("Always", remote(CHECK), s.game),
				newScript("Sometimes", remote(`if player:GetAttribute("Vip") then {CHECK} end`), s.game),
				newScript("NeverWaits", "while true do\n\tif false then task.wait() end\nend", s.game),
				newScript("MayWait", 'while true do\n\tif script:GetAttribute("Slow") then task.wait() end\nend', s.game),
			}
			waitFor("the two problems", function()
				return has("client-amount", "ServerScriptService.Sometimes") and has("freezing-loop", "ServerScriptService.NeverWaits")
			end)
			idle()
			assert(not has("client-amount", "ServerScriptService.Always"), "the check on every path was not seen")
			assert(not has("freezing-loop", "ServerScriptService.MayWait"), "a loop that may wait was called a freeze")
			for _, object in made do object:Destroy() end
			waitFor("their end", function() return not has("client-amount", "ServerScriptService.Sometimes") end)
			return nil
		end)
		step("a mistake says which lines lead to it", function()
			local made = newScript("Prices", "local prices = { Sword = 100 }\nlocal bow = prices.Bow\nprint(bow * 2)", s.game)
			waitFor("the mistake", function() return has("failing-line", "ServerScriptService.Prices") end)
			local says = {}
			for _, finding in session.findings do
				if finding.where == "ServerScriptService.Prices" then
					for _, one in finding.path or {} do
						if one.says then table.insert(says, `{one.line}: {one.says}`) end
					end
				end
			end
			-- The last one is what the interpreter said when it tried.
			local WANTED = "1: This table has no 'Bow'|2: 'bow' is nil from here on|3: Luau stops here: attempt to perform arithmetic (mul) on nil and number"
			assert(table.concat(says, "|") == WANTED, table.concat(says, "|"))
			made:Destroy()
			waitFor("its end", function() return not has("failing-line", "ServerScriptService.Prices") end)
			return nil
		end)
		step("the names of Roblox are as Studio has them, and a wrong one is found", function()
			local RIGHT = 'local Players = game:GetService("Players")\nfor _, player in Players:GetPlayers() do\n\tplayer:Kick()\nend\nPlayers.PlayerAdded:Connect(function(player)\n\tprint(player.UserId, Enum.FontWeight.Bold)\nend)'
			local made = newScript("Kicks", string.gsub(RIGHT, "Kick", "Kik"), s.game)
			local WHERE = "ServerScriptService.Kicks"
			waitFor("the mistake", function() return has("failing-line", WHERE) end)
			local finding = has("failing-line", WHERE)
			assert(finding.line == 3 and string.find(finding.note, "Kick", 1, true), finding.note)
			made.Source = RIGHT
			waitFor("its end", function() return not has("failing-line", WHERE) end)
			made:Destroy()
			if typeof(Enum) ~= "Enums" then return "only the real Studio can say more" end
			-- What sharp-luau/tools/roblox-corrections.txt says against Roblox's documentation, or without it.
			local wrong = {}
			local function holds(name: string, ask: () -> any)
				local ok, answer = pcall(ask)
				if not (ok and answer) then table.insert(wrong, `{name}: {answer}`) end
			end
			local enums: any, part: any, mesh: any = Enum, Instance.new("Part"), Instance.new("MeshPart")
			holds("EnumItem:IsA", function() return enums.KeyCode.E:IsA("KeyCode") and not enums.KeyCode.E:IsA("Material") end)
			for name, value in { Delay = Delay, ElapsedTime = ElapsedTime, Spawn = Spawn, Stats = Stats, Version = Version, Wait = Wait } :: any do
				holds(name, function() return type(value) == "function" end)
			end
			holds("Game and Workspace", function() return Game == game and Workspace == workspace end)
			holds("Enum.FontWeight.Bold", function() return enums.FontWeight.Bold end)
			holds("Enum.EasingStyle.Bezier", function() return enums.EasingStyle.Bezier end)
			holds("Enum.PartType.Capsule", function() return enums.PartType.Capsule end)
			holds("Path3D", function() return Instance.new("Path3D" :: any) end)
			holds("no Enum.FileMode", function() return not pcall(function() return enums.FileMode end) end)
			holds("AssemblyMass can't be set", function() return not pcall(function() part.AssemblyMass = 5 end) end)
			holds("MeshId can't be set by scripts", function() return not pcall(function() mesh.MeshId = "rbxassetid://1" end) end)
			for _, one in wrong do print(`CRC NAME {one}`) end
			return if #wrong == 0 then "all as expected" else `{#wrong} are different: {table.concat(wrong, ", ")}`
		end)
		step("a value from another script shows a mistake, which goes away with the correction", function()
			local RIGHT = "local Config = {\n\tFolder = \"Items\",\n\tStep = 20,\n}\nfunction Config.cost(count: number)\n\tlocal sum = 0\n\tfor index = 1, count do\n\t\tsum += index * Config.Step\n\tend\n\treturn sum\nend\nreturn Config"
			local config = Instance.new("ModuleScript") :: any
			config.Name, config.Source, config.Parent = "ShopConfig", RIGHT, s.game
			-- 20 + 40 + 60 is 120. The name of the module has to be worked out too.
			local main = newScript("UsesConfig", 'local Config = require(script.Parent["Shop" .. "Config"])\nlocal rows = { [120] = { Coins = 5 } }\nprint(rows[Config.cost(3)].Coins)', s.game)
			local WHERE = "ServerScriptService.UsesConfig"
			local function isShown(): any return has("failing-line", WHERE) end
			waitFor("the script in the list", function() return session.idOf[main] end)
			task.wait(2)
			idle()
			assert(not isShown(), "the right one was called a mistake")
			config.Source = string.gsub(RIGHT, "Step = 20", "Step = 30")
			local shown = waitFor("the mistake", isShown)
			idle()
			local finding = isShown()
			assert(finding.line == 3 and string.find(finding.note, "This is nil", 1, true), finding.note)
			print(`CRC VALUE {finding.where}:{finding.line} {finding.note}`)
			for _, one in finding.path or {} do
				if one.says then print(`CRC VALUE because of {one.where}:{one.line}: {one.says}`) end
			end
			config.Source = RIGHT
			local gone = waitFor("its end", function() return not isShown() end)
			-- Without the interpreter nobody knows what the function gives.
			config.Source = string.gsub(RIGHT, "Step = 20", "Step = 30")
			waitFor("the mistake again", isShown)
			idle()
			session:setInterpreter("off")
			config.Source ..= "\n"
			waitFor("no calculations", function() return not isShown() end)
			idle()
			session:setInterpreter("balanced")
			config.Source ..= "\n"
			waitFor("the calculations", isShown)
			main:Destroy()
			config:Destroy()
			waitFor("the end of both", function() return not isShown() end)
			idle()
			return string.format("shown after %.1f s, gone after %.1f s", shown, gone)
		end)
		-- What the program knows about the game.
		local function known(): any
			local HttpService = game:GetService("HttpService")
			local answer = HttpService:RequestAsync({
				Url = "http://localhost:34911/snapshot",
				Method = "POST",
				Headers = { ["Content-Type"] = "application/json", ["X-Sharp-Luau"] = "1" },
				Body = HttpService:JSONEncode({ check = session.check }),
			})
			return HttpService:JSONDecode(answer.Body)
		end
		step("two scripts with one name stay two, also when the folder gets a new name", function()
			local folder = Instance.new("Folder")
			folder.Name = "Twins"
			local first, second = newScript("Main", "print(1)", folder), newScript("Main", LOOP, folder)
			folder.Parent = s.game
			waitFor("the problem", function() return has("freezing-loop", "ServerScriptService.Twins.Main") end)
			local id = session.idOf[second]
			local finding = has("freezing-loop", "ServerScriptService.Twins.Main")
			assert(finding.target == second and finding.script == id, "it is at the wrong script")
			assert(finding.twin == 2, `the second one has the number {finding.twin}`)
			waitForText("ServerScriptService.Twins.Main, line 1 (number 2 with this name)")
			folder.Name = "Renamed"
			waitFor("the new name", function() return has("freezing-loop", "ServerScriptService.Renamed.Main") end)
			assert(session.idOf[second] == id and session.idOf[first] ~= id, "a number changed")
			folder.Parent = nil
			waitFor("their end", function() return not has("freezing-loop", "ServerScriptService.Renamed.Main") end)
			folder.Parent = s.game
			waitFor("them again", function() return has("freezing-loop", "ServerScriptService.Renamed.Main") end)
			assert(has("freezing-loop", "ServerScriptService.Renamed.Main").script == id, "it came back as another one")
		end)
		step("scripts with one name that arrive together are numbered in the order of the game", function()
			local all, made = Instance.new("Folder"), {}
			all.Name = "Pairs"
			for index = 1, 20 do
				local folder = Instance.new("Folder")
				folder.Name, folder.Parent = "Pair" .. index, all
				for number = 1, 3 do table.insert(made, { script = newScript("Main", "print(1)", folder), number = number }) end
			end
			all.Parent = s.game
			local function areInOrder(what: string)
				local wrong = 0
				for _, one in made do wrong += if session.known[session.idOf[one.script]].twin == one.number then 0 else 1 end
				assert(wrong == 0, `{wrong} of {#made} have the wrong number {what}`)
			end
			waitFor("all scripts", function()
				for _, one in made do
					if not session.known[session.idOf[one.script] or 0] then return false end
				end
				return not busy
			end)
			areInOrder("when they are new")
			all.Name = "Renamed"
			waitFor("the new name", function() return session.known[session.idOf[made[1].script]].path == "ServerScriptService.Renamed.Pair1.Main" and not busy end)
			areInOrder("in a renamed folder")
		end)
		step("the program knows the kind, the switch, tags, attributes and references", function()
			local folder = Instance.new("Folder")
			folder.Name = "Kinds"
			local made = newScript("Kind", "script.Give.OnServerEvent:Connect(function(player, amount)\n\tplayer.leaderstats.Cash.Value += amount\nend)", folder)
			made:AddTag("CrcTag")
			made:SetAttribute("Price", 5)
			made:SetAttribute("Colour", Color3.new())
			local pointer = Instance.new("ObjectValue")
			pointer.Value, pointer.Parent = made, folder
			folder.Parent = s.game
			waitFor("the problem of a server script", function() return has("client-amount", "ServerScriptService.Kinds.Kind") end)
			made.RunContext, made.Enabled = Enum.RunContext.Client, false
			waitFor("the problem of a player's script", function() return has("client-stats", "ServerScriptService.Kinds.Kind") end)
			assert(not has("client-amount", "ServerScriptService.Kinds.Kind"), "it is still taken for a server script")
			waitForText("This script is switched off")
			idle()
			local id = session.idOf[made]
			local entry, value
			local answer = known()
			for _, script in answer.scripts do entry = if script.id == id then script else entry end
			for _, object in answer.objects do value = if object.id == session.idOf[pointer] then object.value else value end
			local attributes = 0
			for _ in entry.attributes do attributes += 1 end
			assert(entry.run == "Client" and entry.enabled == false and entry.class == "Script", "kind")
			assert(entry.path == "ServerScriptService.Kinds.Kind" and entry.tags[1] == "CrcTag", "name or tag")
			assert(entry.attributes.Price == 5 and attributes == 1, "attributes")
			assert(value == id, "reference")
			return `{#answer.scripts} scripts, {#answer.objects} other things, revision {answer.revision}`
		end)
		step("moved spawns and deleted text boxes update the list", function()
			local spawn = Instance.new("SpawnLocation")
			spawn.Name, spawn.Anchored, spawn.Position, spawn.Parent = "TestSpawn", true, Vector3.new(200, 10, 200), workspace
			local box = Instance.new("TextBox")
			box.Name, box.Parent = "TestBox", s.gui
			waitFor("the box", function() return has("text-box", "StarterGui.TestBox") end)
			assert(not has("spawn-in-void", "Workspace.TestSpawn"), "a good spawn is reported")
			spawn.Position = Vector3.new(0, workspace.FallenPartsDestroyHeight - 50, 0)
			waitFor("the spawn", function() return has("spawn-in-void", "Workspace.TestSpawn") end)
			spawn.Position = Vector3.new(200, 10, 200)
			local block = Instance.new("Part")
			block.Anchored, block.Size, block.Position, block.Parent = true, Vector3.new(8, 8, 8), Vector3.new(200, 14, 200), workspace
			waitFor("the blocked spawn", function() return has("spawn-blocked", "Workspace.TestSpawn") end)
			block:Destroy()
			spawn:Destroy()
			box:Destroy()
			waitFor("their end", function() return not has("spawn-blocked", "Workspace.TestSpawn") and not has("text-box", "StarterGui.TestBox") end)
		end)
		step("a fix is written, and Studio's own undo and redo know it", function()
			local finding = assert(has("freezing-loop"))
			local target, source = finding.target, Scanner.read(finding.target)
			fix({ finding })
			idle()
			local fixed = Scanner.read(target)
			assert(fixed ~= source, "nothing was written: " .. session.scripts)
			assert(not has("freezing-loop", finding.where), "the problem is still listed")
			ChangeHistoryService:Undo()
			waitFor("Studio's undo", function() return Scanner.read(target) == source end)
			waitFor("the problem again", function() return has("freezing-loop", finding.where) end)
			ChangeHistoryService:Redo()
			waitFor("Studio's redo", function() return Scanner.read(target) == fixed end)
			waitFor("the solved problem", function() return not has("freezing-loop", finding.where) end)
			idle()
			move(true)
			idle()
			assert(Scanner.read(target) == source, "the plugin's undo didn't work")
			move(false)
			idle()
			assert(Scanner.read(target) == fixed, "the plugin's redo didn't work")
			move(true)
			idle()
		end)
		step("many fixes are one step for Studio's undo", function()
			local folder, made = Instance.new("Folder"), {}
			folder.Name = "Many"
			for index = 1, 100 do made[index] = newScript("Many" .. index, LOOP, folder) end
			folder.Parent = s.game
			waitFor("all scripts", function() return session.idOf[made[100]] and has("freezing-loop", "ServerScriptService.Many.Many100") end)
			idle()
			local wanted = {}
			for _, finding in session.findings do
				if finding.rule == "freezing-loop" and finding.target.Parent == folder then table.insert(wanted, finding) end
			end
			local started = os.clock()
			fix(wanted)
			idle()
			local took = math.round((os.clock() - started) * 1000)
			local function changed(): number
				local count = 0
				for _, one in made do count += if Scanner.read(one) ~= LOOP then 1 else 0 end
				return count
			end
			assert(changed() == 100, `{changed()} of 100 are fixed`)
			ChangeHistoryService:Undo()
			waitFor("Studio's undo", function() return changed() == 0 end)
			folder:Destroy()
			waitFor("their end", function() return not has("freezing-loop", "ServerScriptService.Many.Many1") end)
			return `100 fixes in {took} ms`
		end)
		local function looped(name: string): (any, any)
			local made = newScript(name, LOOP, s.game)
			waitFor("the problem", function() return not busy and has("freezing-loop", "ServerScriptService." .. name) end)
			return made, has("freezing-loop", "ServerScriptService." .. name)
		end
		step("Studio's undo of a fix leaves the person's own changes alone, and no trace in the game", function()
			local target, finding = looped("Mine")
			local part = Instance.new("Part")
			part.Parent = workspace -- Nobody records this.
			fix({ finding })
			idle()
			local fixed = Scanner.read(target)
			assert(fixed ~= LOOP, "nothing was written")
			for _ = 1, 3 do
				ChangeHistoryService:Undo()
				waitFor("Studio's undo", function() return Scanner.read(target) == LOOP end)
				assert(part.Parent == workspace and target.Parent == s.game, "the person's own change is gone")
				idle()
				ChangeHistoryService:Redo()
				waitFor("Studio's redo", function() return Scanner.read(target) == fixed end)
				idle()
			end
			-- Only names like ours: other plugins leave things in the game too.
			for _, place in PLACES do
				local all = place:GetDescendants()
				table.insert(all, place)
				for _, object: any in all do
					assert(not string.find(object.Name, "ChatRuleChecker", 1, true) or original[object], `{Paths.of(object)} was left`)
					for name in object:GetAttributes() do assert(not string.find(name, "ChatRuleChecker", 1, true), `{name} was left in {Paths.of(object)}`) end
				end
			end
		end)
		step("a fix in an open script can be undone in Studio, and typed text is never lost", function()
			local target, finding = looped("Open")
			ScriptEditorService:OpenScriptDocumentAsync(target)
			waitFor("the script", function() return ScriptEditorService:FindScriptDocument(target) end)
			local document = ScriptEditorService:FindScriptDocument(target)
			fix({ finding })
			idle()
			local fixed = Scanner.read(target)
			assert(fixed ~= LOOP and document:GetText() == fixed, "the editor doesn't show the fix")
			ChangeHistoryService:Undo()
			waitFor("Studio's undo", function() return document:GetText() == LOOP and Scanner.read(target) == LOOP end)
			idle()
			ChangeHistoryService:Redo()
			waitFor("Studio's redo", function() return document:GetText() == fixed end)
			idle()
			document:EditTextAsync("-- typed\n", 1, 1, 1, 1)
			waitFor("the typed text", function() return Scanner.read(target) == "-- typed\n" .. fixed end)
			ChangeHistoryService:Undo()
			waitForText("Your edits are still there")
			assert(document:GetText() == "-- typed\n" .. fixed, "the typed text is lost")
		end)
		step("fixing many can be stopped halfway, and Studio's undo takes back what was written", function()
			local folder, made = Instance.new("Folder"), {}
			folder.Name = "Half"
			for index = 1, 100 do made[index] = newScript("Half" .. index, LOOP, folder) end
			folder.Parent = s.game
			waitFor("all scripts", function() return not busy and session.idOf[made[100]] and has("freezing-loop", "ServerScriptService.Half.Half100") end)
			local wanted = {}
			for _, finding in session.findings do
				if finding.rule == "freezing-loop" and finding.target.Parent == folder then table.insert(wanted, finding) end
			end
			local function changed(): number
				local count = 0
				for _, one in made do count += if Scanner.read(one) ~= LOOP then 1 else 0 end
				return count
			end
			task.spawn(fix, wanted)
			waitFor("some fixes", function() return changed() >= 20 end)
			cancelled = true
			idle()
			local written = changed()
			assert(written >= 20 and written < 100, `{written} of 100 were fixed`)
			waitForText("You can undo that")
			ChangeHistoryService:Undo()
			waitFor("Studio's undo", function() return changed() == 0 end)
			idle()
			return `stopped after {written} of 100`
		end)
		step("a model with hidden code gives a warning, and can be removed and brought back", function()
			local model = Instance.new("Model")
			model.Name = "Free Car"
			newScript("Engine", "require(1234567890)", model)
			model.Parent = workspace
			waitForText('"Free Car", which you just added, may not be safe')
			assert(Session.remove(model) and model.Parent == nil, "not removed")
			ChangeHistoryService:Undo()
			waitFor("Studio's undo", function() return model.Parent == workspace end)
			model:Destroy()
		end)
		step("the filters, presets and the selection work", function()
			idle()
			show()
			-- The kinds "The player decides the amount" and "Bug" can be closed, so look at their titles.
			local PETS, SIGNS, AMOUNT = "ServerScriptService.PetNames, line", "ServerScriptService.SignRemote, line", "The player decides the amount"
			local function shown(): string return `{inList(PETS)} {inList(SIGNS)} {onScreen(AMOUNT) ~= nil}` end
			assert(shown() == "true true true", "not everything is shown at first: " .. shown())
			Selection:Set({ assert(has("unfiltered-text", "ServerScriptService.PetNames")).target })
			window.setInside(Selection:Get())
			assert(shown() == "true false false", "PetNames is selected: " .. shown())
			Selection:Set({ assert(has("client-amount")).target })
			window.setInside(Selection:Get())
			assert(shown() == "false false true", "Reward is selected: " .. shown())
			window.setInside(nil)
			assert(shown() == "true true true", "not everything is shown afterwards: " .. shown())

			settingsStore:set("filters", true)
			show()
			for _, name in { "Security", "Roblox rules", "Broken things" } do assert(onScreen(name), name) end
		end)
		step("a name that isn't in the game shows a mistake, which goes away when the thing is there", function()
			local door = Instance.new("Model")
			door.Name = "CheckerDoor"
			door.Parent = workspace
			local handle = Instance.new("Part")
			handle.Name = "Handle"
			handle.Anchored = true
			handle.Parent = door
			local one = newScript("Opener", "local door = workspace.CheckerDoor\ndoor.Handel.Anchored = true\nprint(door.Handle.Position, door.Name, door.PrimaryPart)", s.game)
			session:setLooksForNames(true)
			local function noted(): any
				local found = has("missing-thing", "ServerScriptService.Opener")
				return found and found.note
			end
			waitFor("the wrong name", noted, 20)
			local note = noted()
			handle.Name = "Handel"
			-- Now the third line is the wrong one.
			waitFor("the other wrong name", function() return noted() and noted() ~= note end, 20)
			local other = noted()
			local both = Instance.new("Part")
			both.Name = "Handle"
			both.Anchored = true
			both.Parent = door
			waitFor("no wrong name", function() return not noted() end, 20)
			session:setLooksForNames(false)
			one:Destroy()
			door:Destroy()
			equal(note, 'Workspace.CheckerDoor has no "Handel". Did you mean "Handle"?')
			equal(other, 'Workspace.CheckerDoor has no "Handle". Did you mean "Handel"?')
			return note
		end)
		step("settings stay in Studio's own file, also with difficult text", function()
			local view = { name = 'a "b" \\ c.d', text = 'x "y z" \\', labels = { "Bug", "Hackable" }, new = true, fixable = false }
			settingsStore:saveView(view)
			settingsStore:turnOff("odd-name", true)
			local again = Settings.new(plugin, "SelfTest")
			local found
			for _, one in again.views do if one.name == view.name then found = one end end
			local isOff = again:isOff("odd-name")
			again:ignore('r|A.B|print("a.b")\n\\')
			local kept = Settings.new(plugin, "SelfTest"):isIgnored('r|A.B|print("a.b")\n\\')
			local text = again:export()
			local moved = again:import(text)
			settingsStore:removeView(view.name)
			settingsStore:turnOff("odd-name", false)
			again:showIgnored()
			equal(found, view)
			assert(isOff and kept and moved, `{isOff} {kept} {moved}`)
			assert(before)
		end)
		step("the program stops in the middle of a fix: undo works, and the list recovers", function()
			local finding = assert(has("freezing-loop"))
			local target, source = finding.target, Scanner.read(finding.target)
			Program.send = function(...)
				-- The fix is written now, and the program doesn't know it yet.
				Program.send = send
				print("CRC WANT off")
				waitFor("the program to stop", function() return not pcall(Program.start) end, 60)
				return send(...)
			end
			fix({ finding })
			idle()
			assert(Scanner.read(target) ~= source, "nothing was written")
			waitForText("The checker program isn't running")
			waitForText("Undo last fix")
			move(true)
			idle()
			assert(Scanner.read(target) == source, "undo didn't work without the program")
			local made = newScript("Meanwhile", LOOP, s.game)
			task.wait(4)
			assert(not has("freezing-loop", "ServerScriptService.Meanwhile"))
			print("CRC WANT on")
			local took = waitFor("the edit from the meantime", function() return has("freezing-loop", "ServerScriptService.Meanwhile") end, 60)
			made:Destroy()
			waitFor("its end", function() return not has("freezing-loop", "ServerScriptService.Meanwhile") end)
			return string.format("up to date %.1f s after asking for the program", took)
		end)
		step("the program stops before a fix: nothing is written, and it works again afterwards", function()
			local target, finding = looped("Before")
			settingsStore.values.watch = false -- The list has to stay as it is.
			print("CRC WANT off")
			waitFor("the program to stop", function() return not pcall(Program.start) end, 60)
			fix({ finding })
			idle()
			assert(Scanner.read(target) == LOOP, "something was written")
			waitForText("The checker program isn't running")
			print("CRC WANT on")
			waitFor("the program", function() return (pcall(Program.start)) end, 60)
			fix({ assert(has("freezing-loop", "ServerScriptService.Before")) })
			idle()
			assert(Scanner.read(target) ~= LOOP, "nothing was written")
			ChangeHistoryService:Undo()
			waitFor("Studio's undo", function() return Scanner.read(target) == LOOP end)
			idle()
		end)
		step("a big game: time, freezes and quiet work", function()
			idle()
			for _, size in { { 10000, 1000 }, { 50000, 5000 } } do
				local folder = Instance.new("Folder")
				folder.Name = "Big"
				local at: Instance, one: any = folder, nil
				local BODY = string.rep("local part = script.Parent\npart.Touched:Connect(function(hit)\n\tprint(hit.Name)\nend)\n", 10)
				for index = 1, size[1] do
					if index % 50 == 1 then
						at = Instance.new("Model")
						at.Parent = folder
					end
					if index % (size[1] // size[2]) == 0 then
						one = newScript("S" .. index, BODY, at)
					else
						Instance.new("Part").Parent = at
					end
				end
				settingsStore.values.watch = false
				folder.Parent = game:GetService("ServerStorage")
				task.wait(3)
				local longest = 0
				local connection = RunService.Heartbeat:Connect(function(passed) longest = math.max(longest, passed) end)
				task.wait(0.5)
				longest = 0
				local started = os.clock()
				check()
				idle()
				local took, frame = os.clock() - started, longest
				task.wait(1)
				longest = 0
				started = os.clock()
				session:update({}, newBreather(SECONDS_PER_QUIET_STEP))
				local quiet, quietFrame = os.clock() - started, longest
				task.wait(1)
				local base = 0
				longest = 0
				task.wait(1)
				base = longest
				-- One edit, as when somebody types: read it, send it, and hear what is wrong now.
				local ask, work = Program.check, nil :: any
				Program.check = function(...)
					local answer = ask(...)
					work = (answer :: any).work
					return answer
				end
				one.Source ..= "\nprint(1)"
				longest = 0
				started = os.clock()
				local fine, problem = pcall(session.update, session, { [one] = true }, newBreather(SECONDS_PER_QUIET_STEP))
				local edit, editFrame = os.clock() - started, longest
				Program.check = ask
				assert(fine, problem)
				assert(work, "the edit wasn't checked")
				print(string.format("CRC EDIT %d scripts: one edit %d ms, of these %.1f ms in the program, longest frame %d ms; %d changed, %d checked, %d kept", session.scripts, edit * 1000, work.milliseconds, editFrame * 1000, work.changed, work.checked, work.reused))
				assert(work.changed == 1 and not work.complete and work.reused >= session.scripts - 10, `after one edit, {work.checked} of {session.scripts} scripts were checked`)
				print(string.format("CRC SIZE %d things, %d scripts: check %d ms, longest frame %d ms; quiet look %d ms, longest frame %d ms; doing nothing, longest frame %d ms", size[1], session.scripts, took * 1000, frame * 1000, quiet * 1000, quietFrame * 1000, base * 1000))
				-- It takes 0.2 and 0.6 s. A version that needed 7 s passed every other test.
				assert(took < size[2] / 2000 + 1, `checking {session.scripts} scripts took {took} s`)
				assert(work.milliseconds < size[2] / 20 + 50, `the program took {work.milliseconds} ms for one edit`)
				-- The new setting. A Model has no "Touched", so here every script has a wrong name: more can't happen.
				session:setLooksForNames(true)
				task.wait(1)
				local function look(changed: { [Instance]: boolean }): (number, number)
					longest = 0
					started = os.clock()
					session:update(changed, newBreather(SECONDS_PER_QUIET_STEP))
					local passed = os.clock() - started
					task.wait() -- What was done last only counts with the next frame.
					return passed, longest
				end
				local turnedOn, turnedOnFrame = look({})
				local again, againFrame = look({})
				one.Source ..= "\nprint(2)"
				local typed, typedFrame = look({ [one] = true })
				connection:Disconnect()
				local missing = 0
				for _, finding in session.findings do
					if finding.rule == "missing-thing" then missing += 1 end
				end
				session:setLooksForNames(false)
				print(string.format("CRC NAMES %d scripts: %d wrong names in %d ms, longest frame %d ms; a quiet look %d ms, longest frame %d ms; one edit %d ms, longest frame %d ms", session.scripts, missing, turnedOn * 1000, turnedOnFrame * 1000, again * 1000, againFrame * 1000, typed * 1000, typedFrame * 1000))
				assert(missing >= size[2], `only {missing} wrong names in {session.scripts} scripts`)
				assert(turnedOn < size[2] / 1000 + 1, `looking for names took {turnedOn} s`)
				assert(math.max(turnedOnFrame, againFrame, typedFrame) < 0.2, "Studio was frozen while it looked for names")
				folder:Destroy()
				task.wait(1)
				settingsStore.values.watch = true
				waitFor("the small game again", function() return not busy and session.scripts < 100 end, 60)
			end
		end)
		step("a playtest brings its errors back to the list", function()
			local result = StudioTestService:ExecutePlayModeAsync("CRC")
			waitFor("errors from the playtest", function() return has("test-error") end, 30)
			idle()
			local times: { [string]: number } = {}
			for _, finding in session.findings do
				if finding.rule == "test-error" then
					print(`CRC TOLD {finding.where}:{finding.line} {finding.note}`)
					local place = `{finding.where}:{finding.line}`
					times[place] = (times[place] or 0) + 1
					assert(finding.target, place .. " can't be opened")
				end
			end
			local wrong, count = {}, 0
			local function expect(place: string)
				count += 1
				if times[place] ~= 1 then table.insert(wrong, `{place} {times[place] or 0} times`) end
			end
			for _, folder in { "ServerScriptService.Playtest", "StarterPlayer.StarterPlayerScripts" } do
				for _, time in { 0, 10, 50, 100, 500, 1000, 4000 } do expect(`{folder}.Fails{time}:{if time == 0 then 2 else 3}`) end
			end
			expect("ServerScriptService.Playtest.FailsInside:2")
			expect("ServerScriptService.Playtest.Asks:1")
			assert(#wrong == 0, "not told once: " .. table.concat(wrong, ", "))
			return `{tostring(result)}: all {count} errors, from the first moment to 4 s later, once each`
		end)
		print("CRC LOOK")
		task.wait(10) -- Time to take a picture of the panel.
		step("a plugin that stops leaves nothing behind", function()
			cleaner:clean()
			local requests = 0
			local send = Program.send
			Program.send = function(...)
				requests += 1
				return send(...)
			end
			newScript("After", LOOP, s.game)
			task.wait(6)
			assert(requests == 0, "it still works")
		end)
		print(`CRC DONE {passes} passed, {failures} failed`)
	end)
end
