-- Tests of the whole plugin in the stand-in for Studio, against the real checker program.
do
	local PETS = "local r, pet = script.Rename, workspace.Pet r.OnServerEvent:Connect(function(player, petName)\n\tpet.Label.Text = petName\nend)"
	local LOOP = "while true do\n\tscript.Parent.Transparency += 0.1\nend"
	local BACKDOOR = "require(1234567890)"

	-- Starts the plugin in a game and opens its window. `fill` puts things in the game first.
	local function start(options: any?, fill: ((any, any) -> ())?): any
		local studio = newStudio(options)
		if fill then fill(studio, studio.services) end
		studio.writes = 0
		studio.modules = startPlugin(studio)
		if not (options and options.running) then
			studio.button.Click.fire()
		end
		studio.wait(2) -- What was there at the start isn't a change.
		return studio
	end
	local function check(studio: any) studio.press("Check my game") end
	local function finish(studio: any) equal(studio.errors, {}, "errors in the background") end
	-- Whether the switch with this text is on.
	local function isOn(studio: any, text: string): boolean
		local row = studio.buttonOf(text)
		for _, object in row:GetChildren() do
			if object.ClassName == "TextLabel" and (object.Text == "On" or object.Text == "Off") then return object.Text == "On" end
		end
		error("no switch: " .. text)
	end
	-- A small game with one of everything.
	local function sample(studio, s)
		local new = studio.new
		s.TextChatService.ChatVersion = studio.globals.Enum.ChatVersion.LegacyChatService
		new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
		new("Script", "PetNames", s.ServerScriptService, { Source = PETS })
		new("Script", "Shop", s.ServerScriptService, { Source = "local r, Bank = script.Buy, require(script.Bank) r.OnServerEvent:Connect(function(player, amount)\n\tBank.give(player, amount)\nend)" })
		new("ModuleScript", "Bank", s.ServerStorage, { Source = "local Bank = {}\nfunction Bank.give(player, n)\n\tplayer.leaderstats.Cash.Value += n\nend\nreturn Bank" })
		new("Script", "  ", new("Part", "Tree", s.Workspace, { Anchored = true, Position = Vector3.new(50, 0, 50) }), { Source = BACKDOOR })
		new("LocalScript", "Lean", s.StarterPlayer, { Source = "local torso = script.Parent.Torso local neck = torso.Neck\ntorso.Neck.C0 = tilt" })
		new("Script", "Half", s.ServerScriptService, { Source = "if ready then\n\tprint('hi')" })
		new("Script", "Clean", s.ServerScriptService, { Source = "print('hi')" })
		new("Script", "Locked", s.ServerScriptService, { unreadable = true })
		new("TextBox", "NameBox", new("ScreenGui", "PetMenu", s.StarterGui))
		new("ModuleScript", "Adonis_Client", new("Model", "Adonis_Loader", s.ServerScriptService), { Source = "return 1" })
	end
	local function startSample(options: any?): any
		local studio = start(options, sample)
		check(studio)
		-- Everything open, so that the tests can see it.
		studio.openAll()
		return studio
	end
	local function onlyScript(source: string): any
		return function(studio, s)
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			studio.script = studio.new("Script", "Main", s.ServerScriptService, { Source = source })
		end
	end

	-- End to end --------------------------------------------------------------------------

	test("end to end", "a check shows every kind of problem, and changes nothing", function()
		local studio = startSample()
		assert(studio.widget.Enabled, "the button should open the window")
		studio.find("10 problems")
		studio.find("Checked 8 scripts. 1 script couldn't be read.")
		for _, count in { "Fix this 2", "Hackable 1", "Hidden code 2", "Bug 1", "Check this 3", "February 2027 1" } do studio.find(count) end
		studio.find("Player text is shown without a filter")
		studio.find("The game uses the old chat system")
		studio.find("Players can type here")
		studio.find("ServerScriptService.Shop, line 2") -- Only visible by following the call into Bank.
		studio.find("Workspace.Tree.(blank name), line 1")
		studio.find("ServerScriptService.Locked")
		studio.find("Expected 'end'", "ServerScriptService.Half")
		equal({ studio.writes, studio.marks }, { 0, 0 }, "changes to the game")
		finish(studio)
	end)
	test("regression", "the quick way to the full names gives the same ones", function()
		local studio = startSample()
		local find, count = studio.modules.Paths.finder(), 0
		for _, name in studio.modules.Scanner.PLACES do
			for _, object in studio.services[name] and studio.services[name]:GetDescendants() or {} do
				equal(find(object), studio.modules.Paths.of(object))
				count += 1
			end
		end
		assert(count > 10, "only " .. count .. " things")
		finish(studio)
	end)
	test("end to end", "checking twice gives exactly the same page", function()
		local studio = startSample()
		local function page()
			local texts = {}
			for _, object in studio.widget:GetDescendants() do
				if object:IsA("TextLabel") or object:IsA("TextButton") then table.insert(texts, object.Text) end
			end
			return texts
		end
		local first = page()
		check(studio)
		equal(page(), first)
		finish(studio)
	end)
	test("end to end", "every place and every step opens", function()
		local studio = startSample()
		studio.press("ServerScriptService.PetNames, line 2")
		equal(studio.opened, "PetNames:2")
		studio.find("player.leaderstats.Cash.Value += n", "ServerScriptService.Shop, line 2")
		studio.press("then ServerStorage.Bank, line 3", "ServerScriptService.Shop, line 2")
		equal(studio.opened, "Bank:3")
		studio.press("StarterGui.PetMenu.NameBox")
		equal(studio.services.Selection:Get()[1].Name, "NameBox")
		finish(studio)
	end)
	test("end to end", "a mistake shows the lines that lead to it, and each of them opens", function()
		local studio = start(nil, onlyScript("local prices = { Sword = 100 }\nlocal bow = prices.Bow\nlocal total = bow * 2\nprint(total)"))
		check(studio)
		studio.openAll()
		studio.press("because of line 1: This table has no 'Bow'", "ServerScriptService.Main, line 3")
		equal(studio.opened, "Main:1")
		studio.press("because of line 2: 'bow' is nil from here on", "ServerScriptService.Main, line 3")
		equal(studio.opened, "Main:2")
		finish(studio)
	end)
	test("end to end", "the report and the question for an AI are shown selected, ready to copy", function()
		local studio = startSample()
		studio.press("Copy report")
		assert(string.find(studio.focus.Text, "FIX THIS: Player text is shown without a filter", 1, true))
		equal({ studio.focus.SelectionStart, studio.focus.CursorPosition }, { 1, #studio.focus.Text + 1 })
		studio.press("Ask your AI")
		assert(string.find(studio.focus.Text, "Explain the cause before changing anything", 1, true))
		finish(studio)
	end)
	test("edge case", "an empty game gives a clear answer", function()
		local studio = start()
		check(studio)
		studio.find("Checked 0 scripts.")
		studio.find("spawn")
		finish(studio)
	end)
	test("accuracy", "a game with nothing wrong shows no problems", function()
		local studio = start(nil, onlyScript("print('hi')"))
		check(studio)
		studio.find("Checked 1 script. Nothing found")
		equal(studio.sees("Copy report"), false)
		finish(studio)
	end)
	test("accuracy", "two scripts with the same name and place each open their own script", function()
		local first, second
		local studio = start(nil, function(studio, s)
			first = studio.new("Script", "Same", s.ServerScriptService, { Source = LOOP })
			second = studio.new("Script", "Same", s.ServerScriptService, { Source = "\n" .. LOOP })
		end)
		check(studio)
		studio.press("ServerScriptService.Same, line 1")
		equal(studio.opened, "Same:1")
		studio.press("ServerScriptService.Same, line 2")
		equal(studio.opened, "Same:2")
		assert(first ~= second)
	end)
	test("regression", "two things with the same path each select their own thing", function()
		local boxes = {}
		local studio = start(nil, function(studio, s)
			for index = 1, 2 do boxes[index] = studio.new("TextBox", "Name", s.StarterGui) end
		end)
		check(studio)
		studio.openAll()
		local picked = {}
		for _, object in studio.widget:GetDescendants() do
			if object.ClassName == "TextButton" and (object.Text == "StarterGui.Name" or object.Text == "StarterGui.Name (number 2 with this name)") then
				object.Activated.fire()
				picked[studio.services.Selection:Get()[1]] = true
			end
		end
		assert(picked[boxes[1]] and picked[boxes[2]], "one of the boxes can't be reached")
	end)

	-- Spawns and tools --------------------------------------------------------------------

	local function spawnRules(props: any, more: ((any, any) -> ())?): any
		local studio = start(nil, function(studio, s)
			studio.new("SpawnLocation", "Spawn", s.Workspace, props)
			if more then more(studio, s) end
		end)
		local Scanner = studio.modules.Scanner
		local rules = {}
		for _, item in Scanner.check(studio.services.Workspace:GetDescendants(), {}, studio.modules.Objects.world(), function() end).items do
			if item.rule ~= "no-spawn" then table.insert(rules, item.rule) end
		end
		return rules
	end
	test("accuracy", "a normal spawn is fine, at any place and size", function()
		for _, position in { Vector3.new(0, 0, 0), Vector3.new(1e6, 1e5, -1e6), Vector3.new(0, -499, 0) } do
			equal(spawnRules({ Anchored = true, Position = position }), {})
		end
		equal(spawnRules({ Anchored = true, Size = Vector3.new(2000, 1, 2000) }), {})
		equal(spawnRules({ Anchored = true, Size = Vector3.new(0.05, 0.05, 0.05) }), {})
	end)
	test("accuracy", "a spawn inside a block is reported, but not one under a tree's leaves", function()
		local function above(props)
			return spawnRules({ Anchored = true }, function(studio, s) studio.new(props.class or "Part", "Block", s.Workspace, props) end)
		end
		equal(above({ Position = Vector3.new(0, 4, 0), Size = Vector3.new(6, 6, 6) }), { "spawn-blocked" })
		equal(above({ Position = Vector3.new(0, 4, 0), Size = Vector3.new(6, 6, 6), CanCollide = false }), {})
		equal(above({ Position = Vector3.new(0, 30, 0), Size = Vector3.new(6, 6, 6) }), {}, "a roof")
		equal(above({ Position = Vector3.new(0, -1, 0), Size = Vector3.new(500, 1, 500) }), {}, "the ground")
	end)
	test("accuracy", "a hollow house around a spawn is not reported", function()
		local studio = start(nil, function(studio, s)
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			studio.new("MeshPart", "House", s.Workspace, { Size = Vector3.new(50, 50, 50) })
			studio.new("UnionOperation", "Walls", s.Workspace, { Size = Vector3.new(50, 50, 50) })
		end)
		check(studio)
		studio.find("Nothing found")
	end)
	test("accuracy", "spawns below the world, without a team, or loose are reported", function()
		equal(spawnRules({ Anchored = true, Position = Vector3.new(0, -600, 0) }), { "spawn-in-void" })
		equal(spawnRules({ Anchored = true, Neutral = false }), { "spawn-without-team" })
		equal(spawnRules({ Anchored = true, Neutral = false }, function(studio, s) studio.new("Team", "Red", s.Teams) end), {})
		equal(spawnRules({}), { "spawn-loose" })
		equal(spawnRules({ attached = true }), {}, "welded")
		equal(spawnRules({ Enabled = false, Position = Vector3.new(0, -600, 0) }), {}, "switched off")
	end)
	test("accuracy", "a game without a usable spawn is reported, unless it places players itself", function()
		local studio = start(nil, function(studio, s) studio.new("SpawnLocation", "Spawn", s.Workspace, { Enabled = false, Anchored = true }) end)
		check(studio)
		studio.find("spawn")
		studio.services.Players.CharacterAutoLoads = false
		check(studio)
		studio.find("Nothing found")
	end)
	test("accuracy", "a LocalScript that can never run is reported only where that is certain", function()
		local studio = start(nil, function(studio, s)
			studio.new("LocalScript", "Never", s.ServerScriptService, { Source = "print(1)" })
			studio.new("LocalScript", "Off", s.ServerScriptService, { Source = "print(1)", Enabled = false })
			studio.new("LocalScript", "Copied", s.ReplicatedStorage, { Source = "print(1)" })
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
		end)
		check(studio)
		studio.find("ServerScriptService.Never")
		equal({ studio.sees("ServerScriptService.Off"), studio.sees("ReplicatedStorage.Copied") }, { false, false })
	end)

	-- Every rule about things, and one that is almost the same and fine. The accuracy test looks for the names here.
	local THINGS: { [string]: { any } } = {
		["text-box"] = { { "TextBox", "Name" }, { "TextLabel", "Name" } },
		["odd-name"] = { { "Script", "Vaccine" }, { "Script", "Vaccines for pets" } },
		["tool-handle"] = { { "Tool", "Sword", { RequiresHandle = true } }, { "Tool", "Sword", { RequiresHandle = false } } },
		["admin-tool"] = { { "Folder", "HD Admin" }, { "Folder", "Administration" } },
		["unread-script"] = { { "Script", "Main", { unreadable = true } }, { "Script", "Main", { Source = "print(1)" } } },
		["wrong-place-script"] = { { "LocalScript", "Never", { Source = "print(1)" } }, { "Script", "Never", { Source = "print(1)" } } },
	}
	for rule, pair in THINGS do
		test("accuracy", `{rule} speaks up for the one, and not for the other`, function()
			for index, thing in pair do
				local studio = start(nil, function(studio, s) studio.new(thing[1], thing[2], s.ServerScriptService, thing[3] or {}) end)
				local found = {}
				check(studio)
				for _, finding in studio.modules.session.findings do found[finding.rule] = true end
				equal(found[rule] == true, index == 1, `{thing[1]} {thing[2]}`)
			end
		end)
	end
	test("accuracy", "old-chat-system speaks up for the old chat only", function()
		for _, isOld in { true, false } do
			local studio = start({ legacyChat = isOld }, onlyScript("print(1)"))
			check(studio)
			local found = false
			for _, finding in studio.modules.session.findings do found = found or finding.rule == "old-chat-system" end
			equal(found, isOld)
		end
	end)

	-- Fix, undo, redo ------------------------------------------------------------------------

	local function applyFix(studio: any)
		studio.press("Fix it", "ServerScriptService")
		studio.press("Apply this fix")
	end
	test("end to end", "a fix is shown first and only changes the script after a yes", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		equal(studio.sees("Undo last fix"), false)
		studio.press("Fix it")
		studio.find("ChatRules_filter(player, petName")
		equal(studio.script.Source, PETS)
		studio.press("Cancel")
		equal(studio.sees("Apply this fix"), false)
		applyFix(studio)
		assert(string.find(studio.script.Source, "FilterStringAsync", 1, true), "not fixed")
		equal(studio.sees("Player text is shown without a filter"), false)
		equal(studio.writes, 1)
		finish(studio)
	end)
	test("undo and redo", "a fix can be undone and done again, ten times", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		applyFix(studio)
		local fixed = studio.script.Source
		for _ = 1, 10 do
			studio.press("Undo last fix")
			equal(studio.script.Source, PETS)
			studio.find("Player text is shown without a filter")
			studio.press("Redo")
			equal(studio.script.Source, fixed)
			equal(studio.sees("Player text is shown without a filter"), false)
		end
		equal(studio.sees("Redo"), false)
		finish(studio)
	end)
	test("undo and redo", "undo and redo never throw away the person's own edits", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		applyFix(studio)
		studio.setSource(studio.script, studio.script.Source .. "\n-- my own edit")
		studio.press("Undo last fix")
		assert(string.find(studio.script.Source, "my own edit", 1, true), "the edit is gone")
		studio.find("Your edits are still there")
		finish(studio)
	end)
	test("undo and redo", "Studio's own Ctrl+Z and Ctrl+Y update the page", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		applyFix(studio)
		equal(studio.undoSteps(), 1)
		studio.undo()
		studio.wait(5)
		equal(studio.script.Source, PETS)
		studio.find("Player text is shown without a filter")
		studio.redo()
		studio.wait(5)
		equal(studio.sees("Player text is shown without a filter"), false)
		finish(studio)
	end)
	test("regression", "Ctrl+Z and Ctrl+Y move a fix back and forward, and nothing else", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		-- Studio would undo this together with the fix, because nobody recorded it.
		local part = studio.new("Part", "Mine", studio.services.Workspace, { Anchored = true, Position = Vector3.new(90, 0, 90) })
		applyFix(studio)
		local fixed = studio.script.Source
		for _ = 1, 3 do
			studio.undo()
			studio.wait(5)
			equal(studio.script.Source, PETS)
			equal(part.Parent.Name, "Workspace")
			studio.find("Undone.")
			studio.find("Redo")
			studio.redo()
			studio.wait(5)
			equal(studio.script.Source, fixed)
			studio.find("Undo last fix")
		end
		equal(studio.services.ServerStorage:GetAttribute("ChatRuleCheckerStep"), nil, "left in the game")
		finish(studio)
	end)
	test("regression", "Ctrl+Z, Ctrl+Y and the plugin's own undo can be mixed", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		applyFix(studio)
		local fixed = studio.script.Source
		studio.press("Undo last fix")
		equal(studio.script.Source, PETS)
		studio.undo() -- Takes back the undo.
		studio.wait(5)
		equal(studio.script.Source, fixed)
		studio.undo() -- Takes back the fix.
		studio.wait(5)
		equal(studio.script.Source, PETS)
		studio.press("Redo")
		equal(studio.script.Source, fixed)
		studio.undo()
		studio.wait(5)
		equal(studio.script.Source, PETS)
		finish(studio)
	end)
	test("regression", "three quick Ctrl+Z take three fixes back, in the right order", function()
		local studio = start(nil, onlyScript(LOOP .. "\n" .. LOOP .. "\n" .. LOOP))
		check(studio)
		local texts = { studio.script.Source }
		for index = 1, 3 do
			applyFix(studio)
			texts[index + 1] = studio.script.Source
			assert(texts[index + 1] ~= texts[index], "nothing was fixed")
		end
		for _ = 1, 3 do studio.undo() end
		studio.wait(5)
		equal(studio.script.Source, texts[1])
		studio.redo()
		studio.redo()
		studio.wait(5)
		equal(studio.script.Source, texts[3])
		finish(studio)
	end)
	test("regression", "Ctrl+Z leaves a script alone that was edited after the fix", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		applyFix(studio)
		studio.type(studio.script, studio.script.Source .. "\n-- my own edit")
		studio.undo()
		studio.wait(5)
		assert(string.find(studio.script.Source, "my own edit", 1, true), "the edit is gone")
		studio.find("Your edits are still there")
		finish(studio)
	end)
	test("regression", "Ctrl+Z after a fix that was stopped halfway takes back what was written", function()
		local scripts = {}
		local studio = start(nil, function(studio, s)
			for index = 1, 40 do scripts[index] = studio.new("Script", "Pet" .. index, s.ServerScriptService, { Source = PETS }) end
		end)
		check(studio)
		studio.press("Fix all 40")
		studio.press("Apply 40 fixes", nil, 0.2)
		studio.press("Cancel")
		local function fixed(): number
			local count = 0
			for _, one in scripts do count += if one.Source ~= PETS then 1 else 0 end
			return count
		end
		assert(fixed() > 0 and fixed() < 40, `{fixed()} were fixed`)
		studio.undo()
		studio.wait(5)
		equal(fixed(), 0)
		finish(studio)
	end)
	test("regression", "Ctrl+Z works without the checker program", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		applyFix(studio)
		studio.programRuns = false
		studio.undo()
		studio.wait(5)
		equal(studio.script.Source, PETS)
		finish(studio)
	end)
	test("undo and redo", "the plugin's undo works after Studio's undo was faster", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		applyFix(studio)
		studio.undo()
		studio.press("Undo last fix")
		equal(studio.script.Source, PETS)
		equal(studio.sees("edited after the fix"), false)
		finish(studio)
	end)
	test("undo and redo", "a new fix removes the old way forward", function()
		local studio = start(nil, function(studio, s)
			onlyScript(PETS)(studio, s)
			studio.other = studio.new("Script", "Other", s.ServerScriptService, { Source = PETS })
		end)
		check(studio)
		studio.press("Fix it", "ServerScriptService.Main")
		studio.press("Apply this fix")
		studio.press("Undo last fix")
		studio.find("Redo")
		studio.press("Fix it", "ServerScriptService.Main")
		studio.press("Apply this fix")
		equal(studio.sees("Redo"), false)
	end)
	test("undo and redo", "fixing many is one step to undo, here and in Studio", function()
		local scripts = {}
		local studio = start(nil, function(studio, s)
			for index = 1, 12 do scripts[index] = studio.new("Script", "Pet" .. index, s.ServerScriptService, { Source = PETS }) end
		end)
		check(studio)
		studio.press("Fix all 12")
		equal(studio.writes, 0)
		studio.press("Apply 12 fixes")
		studio.find("Fixed 12 of 12")
		for _, one in scripts do assert(one.Source ~= PETS) end
		equal(studio.undoSteps(), 1)
		studio.press("Undo last fix")
		for _, one in scripts do equal(one.Source, PETS) end
		finish(studio)
	end)
	test("accuracy", "a fixed script gives no fix again, so repeating changes nothing", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		applyFix(studio)
		local fixed, writes = studio.script.Source, studio.writes
		check(studio)
		check(studio)
		equal(studio.sees("Fix it"), false)
		equal({ studio.script.Source, studio.writes }, { fixed, writes })
	end)
	test("failure recovery", "a fix for older code is not used", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		studio.press("Fix it")
		studio.setSource(studio.script, "-- changed\n" .. PETS)
		studio.press("Apply this fix")
		equal(studio.script.Source, "-- changed\n" .. PETS)
		studio.find("Nothing was changed")
		equal(studio.isRecording(), false)
		equal(studio.undoSteps(), 0, "steps to undo in Studio")
	end)
	test("failure recovery", "a script that Studio won't change is left alone, with a message", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		studio.refuseEdits = true
		applyFix(studio)
		studio.find("Nothing was changed")
		equal(studio.sees("Undo last fix"), false)
		studio.refuseEdits = false
		applyFix(studio)
		studio.find("Undo last fix")
		finish(studio)
	end)
	test("failure recovery", "a fix still works when Studio can't record it", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		studio.refuseRecording = true
		applyFix(studio)
		studio.press("Undo last fix")
		equal(studio.script.Source, PETS)
		finish(studio)
	end)
	test("invalid input", "a script with odd bytes is checked but gets no fix that could damage it", function()
		local studio = start(nil, onlyScript("-- caf\233\n" .. PETS))
		check(studio)
		studio.find("Player text is shown without a filter")
		equal(studio.sees("Fix it"), false)
	end)

	-- Ignoring and settings ----------------------------------------------------------------------

	test("persistence", "an ignored problem stays hidden after a check and after a restart", function()
		local files = {}
		local studio = startSample({ files = files, game = 5 })
		studio.press("Ignore", "Workspace.Tree.(blank name), line 1")
		equal(studio.sees("Workspace.Tree.(blank name), line 1"), false)
		studio.find("1 ignored")
		check(studio)
		equal(studio.sees("Workspace.Tree.(blank name), line 1"), false)
		equal(studio.writes, 0)
		studio = startSample({ files = files, game = 5 })
		equal(studio.sees("Workspace.Tree.(blank name), line 1"), false)
		studio.press("1 ignored")
		equal(studio.sees("Workspace.Tree.(blank name), line 1"), false, "before a yes")
		studio.press("Show them", "comes back to the list")
		studio.openAll()
		studio.find("Workspace.Tree.(blank name), line 1")
		equal(studio.sees("1 ignored"), false)
		finish(studio)
	end)
	test("regression", "unpublished games don't share what is ignored", function()
		local files = {}
		local studio = start({ files = files, name = "My first" }, onlyScript(LOOP))
		check(studio)
		studio.press("Ignore")
		equal(studio.sees("ServerScriptService.Main, line"), false)
		studio = start({ files = files, name = "Another" }, onlyScript(LOOP))
		check(studio)
		studio.find("ServerScriptService.Main, line")
	end)
	test("persistence", "settings can be switched, and stay after a restart", function()
		local files = {}
		local studio = start({ files = files }, onlyScript("print(1)"))
		studio.press("Settings")
		equal(isOn(studio, "Check again by itself"), true)
		studio.press("Check again by itself")
		equal(isOn(studio, "Check again by itself"), false)
		studio = start({ files = files }, onlyScript("print(1)"))
		studio.press("Settings")
		equal(isOn(studio, "Check again by itself"), false)
		check(studio)
		studio.type(studio.script, LOOP)
		studio.wait(5)
		equal(studio.sees("ServerScriptService.Main, line"), false)
		finish(studio)
	end)
	test("failure recovery", "ignoring still works while Studio can't save settings", function()
		local studio = start(nil, onlyScript(LOOP))
		studio.refuseSettings = true
		check(studio)
		studio.press("Ignore")
		equal(studio.sees("ServerScriptService.Main, line"), false)
		finish(studio)
	end)

	-- The page ---------------------------------------------------------------------------------------

	test("user interface", "searching and filtering show only what fits, and can be cleared", function()
		local studio = startSample()
		local search
		for _, object in studio.widget:GetDescendants() do
			if object.ClassName == "TextBox" and object.PlaceholderText ~= "" then search = object end
		end
		studio.fill(search, "cat names filter")
		equal(studio.sees("Player text is shown without a filter"), false)
		studio.fill(search, "petnames FILTER")
		studio.find("Player text is shown without a filter")
		equal(studio.sees("This script is broken"), false)
		studio.fill(search, "nothing has this text")
		studio.find("Nothing here matches")
		studio.fill(search, "")
		studio.find("This script is broken")
		studio.press("Hackable 1")
		studio.find("ServerScriptService.Shop")
		equal(studio.sees("This script is broken"), false)
		studio.press("All 10")
		studio.find("This script is broken")
		finish(studio)
	end)
	test("user interface", "a filter that has nothing left goes back to All", function()
		local studio = start(nil, function(studio, s)
			onlyScript(PETS)(studio, s)
			studio.new("Script", "Loop", s.ServerScriptService, { Source = LOOP })
		end)
		check(studio)
		studio.press("Fix this 1")
		equal(studio.sees("ServerScriptService.Loop"), false)
		applyFix(studio)
		studio.find("ServerScriptService.Loop")
		finish(studio)
	end)
	test("user interface", "only what is selected can be shown, and follows the selection", function()
		local studio = startSample()
		local s = studio.services
		s.Selection:Set({ s.StarterGui })
		studio.press("More filters")
		studio.press("Only what is selected")
		studio.find("Players can type here")
		equal(studio.sees("This script is broken"), false)
		s.Selection:Set({ s.StarterGui, s.ServerScriptService })
		studio.find("This script is broken")
		s.Selection:Set({})
		studio.find("Nothing here matches")
		studio.press("Only what is selected")
		studio.find("This script is broken")
		finish(studio)
	end)
	test("user interface", "groups open and close, and stay that way after the next check", function()
		local studio = startSample()
		studio.press("Players can type here")
		equal(studio.sees("StarterGui.PetMenu.NameBox"), false)
		check(studio)
		equal(studio.sees("StarterGui.PetMenu.NameBox"), false)
		studio.press("Players can type here")
		studio.find("StarterGui.PetMenu.NameBox")
		finish(studio)
	end)
	test("user interface", "shortcuts check, and go through all problems and around", function()
		local studio = start(nil, function(studio, s)
			for index = 1, 3 do studio.new("Script", "Loop" .. index, s.ServerScriptService, { Source = LOOP }) end
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
		end)
		studio.widget.Enabled = false
		studio.actions.ChatRuleChecker_Next.Triggered.fire()
		studio.find("There is no problem to go to")
		studio.actions.ChatRuleChecker_Check.Triggered.fire()
		studio.wait(5)
		equal(studio.widget.Enabled, true)
		local opened = {}
		for _, action in { "Previous", "Next", "Next", "Next", "Next", "Previous" } do
			studio.actions["ChatRuleChecker_" .. action].Triggered.fire()
			studio.wait(0.1)
			table.insert(opened, studio.opened)
		end
		equal(opened, { "Loop3:1", "Loop1:1", "Loop2:1", "Loop3:1", "Loop1:1", "Loop3:1" })
		finish(studio)
	end)
	test("user interface", "a changed theme changes the colour of everything on the page", function()
		local studio = startSample()
		local function colors(of: any?)
			local list = {}
			for index, object in (of or studio).widget:GetDescendants() do
				for _, name in { "TextColor3", "BackgroundColor3", "PlaceholderColor3", "ScrollBarImageColor3", "Color" } do
					local ok, color = pcall(function() return object[name] end)
					if ok then table.insert(list, `{index} {object.ClassName} {name} {if type(color) == "table" then `{color.R} {color.G} {color.B}` else "none"}`) end
				end
			end
			return list
		end
		local dark = colors()
		studio.setTheme("Light")
		local light = colors()
		-- Studio's main button has the same blue and the same white text in both themes. The next check
		-- finds out if something else has them by mistake.
		local function isShared(color: string): boolean
			return string.find(color, "none") ~= nil or string.find(color, `{51 / 255} {95 / 255} 1`, 1, true) ~= nil or string.find(color, " 1 1 1$") ~= nil
		end
		local same = 0
		for index, color in dark do same += if light[index] == color and not isShared(color) then 1 else 0 end
		equal(same, 0, "colours that didn't change")
		local fresh = startSample({ theme = "Light" })
		equal(light, colors(fresh))
		studio.setTheme("Dark")
		equal(colors(), dark)
		finish(studio)
	end)
	-- Found in the real Studio, where other plugins can leave this little room.
	test("regression", "in a tiny window the pages stay on one line and long buttons stay inside", function()
		local studio = start(nil, function(studio, s)
			for index = 1, 25 do studio.new("Script", "S" .. index, s.ServerScriptService, { Source = PETS }) end
		end)
		check(studio)
		equal(studio.sees("Problems ("), true)
		studio.resize(174, 224)
		equal(studio.sees("Problems ("), false)
		local long = 0
		for _, object in studio.widget:GetDescendants() do
			if object.ClassName ~= "TextButton" or #object.Text <= 14 or object.AutomaticSize.Name ~= "XY" or object.BackgroundTransparency == 1 or object.TextSize < 16 then continue end
			long += 1
			equal(object.TextWrapped, true, object.Text)
			equal(object:FindFirstChildOfClass("UISizeConstraint").MaxSize.X, 110, object.Text)
		end
		equal(long > 0, true, "no long button on the page")
		studio.resize(380, 560)
		equal(studio.sees("Problems ("), true)
		finish(studio)
	end)
	test("regression", "a filter that leaves one kind opens it, unless the person closed it", function()
		local studio = start(nil, sample)
		check(studio)
		studio.press("February 2027 1")
		equal(studio.sees("▶"), false)
		studio.press("▼")
		studio.press("Show everything")
		studio.press("February 2027 1")
		equal(studio.sees("▼"), false)
		finish(studio)
	end)
	test("regression", "a preview that opens below the window scrolls into view, but not past its top", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		local frame = studio.buttonOf("Fix it")
		local area = frame.Parent.Parent
		while frame.ClassName ~= "ScrollingFrame" do frame = frame.Parent end
		-- 560 high, and the panel is 560 high too.
		area.AbsolutePosition = newFlat(0, 300)
		studio.press("Fix it")
		equal(frame.CanvasPosition.Y, 288)
		area.AbsolutePosition, area.AbsoluteSize = newFlat(0, 100), newFlat(300, 200)
		studio.press("Cancel")
		studio.press("Fix it")
		equal(frame.CanvasPosition.Y, 288)
		-- A new check starts at the top again.
		studio.press("Check my game")
		equal(frame.CanvasPosition.Y, 0)
		finish(studio)
	end)
	test("regression", "the text of the main button stays white, because Studio's blue is dark enough", function()
		local studio = startSample()
		for _, theme in { "Dark", "Light" } do
			studio.setTheme(theme)
			local color = studio.buttonOf("Check my game").TextColor3
			equal({ color.R, color.G, color.B }, { 1, 1, 1 }, theme)
		end
		finish(studio)
	end)
	test("user interface", "the button shows whether the window is open", function()
		local studio = start()
		equal({ studio.widget.Enabled, studio.active }, { true, true })
		studio.button.Click.fire()
		equal({ studio.widget.Enabled, studio.active }, { false, false })
		studio.widget.Enabled = true -- As if it was closed with its own X and opened again.
		equal(studio.active, true)
	end)
	test("invalid input", "problems in deleted things don't open, and say why", function()
		local studio = start(nil, onlyScript(LOOP))
		check(studio)
		studio.services.ScriptEditorService.TextDocumentDidChange.close()
		local link = studio.find("ServerScriptService.Main, line 1")
		studio.script:Destroy()
		link.Activated.fire()
		studio.find("isn't in the game any more")
		finish(studio)
	end)
	test("failure recovery", "when Studio can't open a script, the reason is shown", function()
		local studio = start(nil, onlyScript(LOOP))
		check(studio)
		studio.refuseOpening = true
		studio.press("ServerScriptService.Main, line 1")
		studio.find("too many tabs")
		finish(studio)
	end)

	-- While working ----------------------------------------------------------------------------------------

	test("integration", "typing a mistake shows it, marked as new, and fixing it removes it", function()
		local studio = start(nil, onlyScript("print(1)"))
		check(studio)
		studio.find("Nothing found")
		studio.type(studio.script, LOOP)
		studio.wait(5)
		studio.find("NEW: ServerScriptService.Main, line 1")
		studio.find("New 1")
		studio.type(studio.script, "print(2)")
		studio.wait(5)
		studio.find("Nothing found")
		finish(studio)
	end)
	test("integration", "a script that is added, moved or removed updates the page", function()
		local studio = start(nil, onlyScript("print(1)"))
		check(studio)
		local s = studio.services
		local added = studio.new("Script", "Added", s.ServerScriptService, { Source = LOOP })
		studio.wait(5)
		studio.find("ServerScriptService.Added, line 1")
		added.Parent = s.Workspace
		studio.wait(5)
		studio.find("Workspace.Added, line 1")
		equal(studio.sees("ServerScriptService.Added"), false)
		added:Destroy()
		studio.wait(5)
		studio.find("Checked 1 script. Nothing found")
		finish(studio)
	end)
	test("performance", "fast typing gives one check, not one for each letter", function()
		local studio = start(nil, onlyScript("print(1)"))
		check(studio)
		studio.requests = {}
		for index = 1, 200 do
			studio.type(studio.script, "print(" .. index .. ")")
			studio.wait(0.05)
		end
		studio.wait(5)
		equal(studio.requests, { "/scripts", "/check" })
		finish(studio)
	end)
	test("integration", "nothing is sent before the person asked for the first check", function()
		local studio = start(nil, onlyScript("print(1)"))
		studio.type(studio.script, LOOP)
		studio.wait(5)
		equal(studio.requests, {})
	end)
	test("concurrency", "a change during a check is not lost", function()
		local studio = start(nil, onlyScript("print(1)"))
		check(studio)
		studio.latency = 3
		studio.find("Check my game").Activated.fire()
		studio.wait(1)
		studio.type(studio.script, LOOP)
		studio.wait(60)
		studio.find("ServerScriptService.Main, line 1")
		finish(studio)
	end)

	-- Models that are added -----------------------------------------------------------------------------------

	local function addModel(studio: any, source: string): any
		local model = studio.new("Model", "Free Car")
		studio.new("Script", "Engine", studio.new("Part", "Wheel", model), { Source = source })
		model.Parent = studio.services.Workspace
		studio.wait(5)
		return model
	end
	test("end to end", "a model with hidden code gives a warning, before any check", function()
		local studio = start()
		studio.widget.Enabled = false
		addModel(studio, BACKDOOR)
		equal(studio.widget.Enabled, true)
		studio.find('"Free Car", which you just added, may not be safe')
		studio.find("Workspace.Free Car.Wheel.Engine, line 1")
		studio.press("Show me")
		equal(studio.opened, "Engine:1")
		finish(studio)
	end)
	test("undo and redo", "a bad model can be removed, and Studio's undo brings it back", function()
		local studio = start()
		local model = addModel(studio, BACKDOOR)
		studio.press("Remove it")
		equal(model.Parent.Name, "Workspace", "before a yes")
		studio.press("Yes, remove it")
		equal(model.Parent, nil)
		equal(studio.sees("may not be safe"), false)
		studio.undo()
		equal(model.Parent.Name, "Workspace")
		finish(studio)
	end)
	test("accuracy", "a good model gives no warning", function()
		local studio = start()
		addModel(studio, "script.Parent.Touched:Connect(function(hit)\n\tprint(hit.Name)\nend)")
		equal(studio.sees("may not be safe"), false)
		finish(studio)
	end)
	test("failure recovery", "without the program, adding a model shows no error", function()
		local studio = start()
		studio.programRuns = false
		addModel(studio, BACKDOOR)
		equal(studio.sees("isn't running"), false)
		finish(studio)
	end)
	test("edge case", "a model that is gone again before the check gives no warning", function()
		local studio = start()
		studio.latency = 3
		local model = addModel(studio, BACKDOOR)
		model.Parent = nil
		studio.wait(60)
		equal(studio.sees("may not be safe"), false)
		finish(studio)
	end)
	test("regression", "the warning about a model goes away with the model", function()
		local studio = start()
		local model = addModel(studio, BACKDOOR)
		studio.find("may not be safe")
		model.Parent = nil
		studio.wait(5)
		equal(studio.sees("may not be safe"), false)
		finish(studio)
	end)
	test("integration", "the warnings can be switched off", function()
		local studio = start()
		studio.press("Settings")
		studio.press("Warn me when a model")
		addModel(studio, BACKDOOR)
		equal(studio.sees("may not be safe"), false)
		equal(studio.requests, {})
	end)

	-- Playtests -------------------------------------------------------------------------------------------------

	-- Plays the game that is open in `edit`, in a second Studio that shares the checker program.
	-- Studio starts the game's scripts before the plugins. `before` is what happens until the plugin is there.
	local function play(edit: any, run: (any) -> (), before: ((any) -> ())?, isLate: boolean?)
		if not isLate then
			edit.setEditMode(false)
			edit.wait(2)
		end
		local game = start({ running = true, files = edit.files, process = edit.process, startsAt = edit.now() }, function(studio, s)
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			if before then before(studio) end
		end)
		if isLate then
			edit.setEditMode(false)
			edit.wait(2)
		end
		run(game)
		game.wait(10)
		finish(game)
		game.unloading.fire()
		edit.setEditMode(true)
		edit.wait(10)
	end
	local function addPlayer(studio: any, position: any): (any, any)
		local character = studio.new("Model", "Ann", studio.services.Workspace)
		local root = studio.new("Part", "HumanoidRootPart", character, { Position = position })
		studio.new("Humanoid", "Humanoid", character)
		local player = studio.new("Player", "Ann", nil, { Character = character })
		player.Parent = studio.services.Players
		studio.services.Players.PlayerAdded.fire(player)
		return player, root
	end
	test("end to end", "errors in a playtest are on the page afterwards, at their line", function()
		local edit = start(nil, onlyScript("local shop = nil\nprint(shop)"))
		check(edit)
		play(edit, function(studio)
			studio.new("Script", "Main", studio.services.ServerScriptService)
			for _ = 1, 50 do studio.services.ScriptContext.Error.fire("ServerScriptService.Main:2: attempt to call nil", "", nil) end
		end)
		edit.find("Your playtest had 1 problem.")
		edit.find("attempt to call nil", "ServerScriptService.Main, line 2")
		edit.press("ServerScriptService.Main, line 2")
		equal(edit.opened, "Main:2")
		finish(edit)
	end)
	test("regression", "errors from before the plugin starts in a playtest are found", function()
		local edit = start(nil, onlyScript("print(1)\nprint(2)"))
		check(edit)
		play(edit, function() end, function(studio)
			studio.log("ServerScriptService.Main:1: only printed", "MessageOutput")
			studio.scriptFails("ServerScriptService.Main:1: too early", { { "ServerScriptService.Main", 1 } })
			studio.scriptFails("Requested module experienced an error while loading", { { "ServerScriptService.Main", 2 } })
			studio.scriptFails("Failed to load a sound")
			studio.scriptFails("user_Other.rbxmx.Main:3: not from the game", { { "user_Other.rbxmx.Main", 3 } })
		end)
		edit.find("Your playtest had 2 problems.")
		edit.openAll()
		edit.find("too early", "ServerScriptService.Main, line 1")
		edit.find("Requested module experienced an error while loading", "ServerScriptService.Main, line 2")
		finish(edit)
	end)
	test("regression", "errors in the player's own scripts are found, although only the server can send news", function()
		local edit = start(nil, function(studio, s)
			onlyScript("print(1)")(studio, s)
			studio.new("LocalScript", "Hud", studio.new("StarterPlayerScripts", "StarterPlayerScripts", s.StarterPlayer), { Source = "print(1)\nprint(2)" })
		end)
		check(edit)
		play(edit, function(server)
			local client = newStudio({ running = true, server = server, files = edit.files, process = edit.process, startsAt = edit.now() })
			client.scriptFails("Players.Ann.PlayerScripts.Hud:1: at the start")
			startPlugin(client)
			client.wait(1)
			client.scriptFails("Players.Ann.PlayerScripts.Hud:2: later")
			client.scriptFails("Players.Ann.PlayerScripts.Hud:2: later")
			client.wait(2)
			finish(client)
			-- A player of the game could send anything.
			local remote = client.services.LocalizationService:FindFirstChild("ChatRuleCheckerPlaytest")
			for _, wrong in { 1, "x", { 1, "x" }, { { rule = "test-error" } }, { { rule = "other", where = "ServerScriptService.Main", note = "wrong" } }, { { rule = "test-error", where = 1, note = {} } } } :: { any } do
				remote:FireServer(wrong)
			end
			client.unloading.fire()
		end)
		edit.find("Your playtest had 2 problems.")
		edit.openAll()
		edit.find("at the start", "StarterPlayer.StarterPlayerScripts.Hud, line 1")
		edit.find("later", "StarterPlayer.StarterPlayerScripts.Hud, line 2")
		equal(edit.sees("Ann"), false, "the player's name")
		finish(edit)
	end)
	test("failure recovery", "news from a playtest waits until the checker program is back", function()
		local edit = start(nil, onlyScript("print(1)"))
		check(edit)
		play(edit, function(studio)
			studio.programRuns = false
			studio.scriptFails("ServerScriptService.Main:1: nobody listens")
			studio.wait(3)
			studio.programRuns = true
		end)
		edit.find("Your playtest had 1 problem.")
		finish(edit)
	end)
	test("regression", "the same error before and after the plugin starts is told once", function()
		local edit = start(nil, onlyScript("print(1)\nprint(2)"))
		check(edit)
		local function fail(studio)
			studio.scriptFails("ServerScriptService.Main:1: again", { { "ServerScriptService.Main", 1 } })
			studio.scriptFails("Requested module experienced an error while loading", { { "ServerScriptService.Main", 2 } })
		end
		play(edit, fail, fail)
		edit.find("Your playtest had 2 problems.")
		finish(edit)
	end)
	test("regression", "an error that is told before Studio says that the playtest started stays", function()
		local edit = start(nil, onlyScript("print(1)"))
		check(edit)
		play(edit, function() end, function(studio)
			studio.scriptFails("ServerScriptService.Main:1: too early")
		end, true)
		edit.find("Your playtest had 1 problem.")
		finish(edit)
	end)
	test("regression", "news that nobody fetched from a much older playtest isn't shown", function()
		local edit = start(nil, onlyScript("print(1)"))
		check(edit)
		local old = start({ running = true, files = edit.files, process = edit.process, startsAt = edit.now() })
		old.scriptFails("ServerScriptService.Main:1: long ago")
		old.wait(2)
		edit.wait(60)
		play(edit, function(studio) studio.scriptFails("ServerScriptService.Main:1: just now") end)
		edit.find("Your playtest had 1 problem.")
		edit.find("just now")
		equal(edit.sees("long ago"), false)
		finish(edit)
	end)
	test("end to end", "a playtest before the first check starts the check by itself", function()
		local edit = start(nil, onlyScript("print(1)"))
		play(edit, function(studio)
			studio.services.ScriptContext.Error.fire("ServerScriptService.Main:1: oops", "", nil)
		end)
		edit.find("oops")
		finish(edit)
	end)
	test("end to end", "players who appear far from a spawn, or fall, are reported", function()
		-- "test-far-spawn" and "test-fell"
		local edit = start(nil, onlyScript("print(1)"))
		check(edit)
		play(edit, function(studio)
			local _, root = addPlayer(studio, Vector3.new(500, 3, 0))
			studio.wait(1.5)
			root.Position = Vector3.new(500, -900, 0)
		end)
		edit.openAll()
		edit.find("Your playtest had 2 problems.")
		edit.find("498 studs away from the nearest spawn")
		edit.find("After 1.")
		finish(edit)
	end)
	test("accuracy", "a normal playtest reports nothing", function()
		local edit = start(nil, onlyScript("print(1)"))
		check(edit)
		play(edit, function(studio) addPlayer(studio, Vector3.new(1, 3, 1)) end)
		equal(edit.sees("Your playtest"), false)
		edit.find("Nothing found")
		finish(edit)
	end)
	test("accuracy", "a player who leaves early didn't fall", function()
		local edit = start(nil, onlyScript("print(1)"))
		check(edit)
		play(edit, function(studio)
			local player, root = addPlayer(studio, Vector3.new(1, 3, 1))
			studio.wait(1)
			player.Parent = nil
			root.Parent:Destroy()
		end)
		equal(edit.sees("Your playtest"), false)
		finish(edit)
	end)
	test("integration", "each playtest replaces the news of the one before", function()
		local edit = start(nil, onlyScript("print(1)"))
		check(edit)
		for _, message in { "first problem", "second problem" } do
			play(edit, function(studio)
				studio.services.ScriptContext.Error.fire("ServerScriptService.Main:1: " .. message, "", nil)
			end)
		end
		edit.find("second problem")
		equal(edit.sees("first problem"), false)
		finish(edit)
	end)
	test("stress", "a playtest with 5,000 different errors sends at most 100", function()
		local edit = start(nil, onlyScript("print(1)"))
		check(edit)
		play(edit, function(studio)
			for index = 1, 5000 do studio.services.ScriptContext.Error.fire(`ServerScriptService.Main:1: error {index}`, "", nil) end
		end)
		edit.find("Your playtest had 100 problems.")
		finish(edit)
	end)
	test("integration", "during a playtest, checking says to stop it first", function()
		local studio = start(nil, onlyScript("print(1)"))
		studio.setRunning(true)
		check(studio)
		studio.find("Stop the playtest first")
		equal(studio.requests, {})
	end)
	test("compatibility", "a Studio without playtest news still checks", function()
		local studio = newStudio()
		studio.missing = { StudioTestService = true }
		onlyScript(LOOP)(studio, studio.services)
		startPlugin(studio)
		studio.button.Click.fire()
		check(studio)
		studio.find("ServerScriptService.Main, line 1")
		finish(studio)
	end)

	-- Interruptions ------------------------------------------------------------------------------------------------

	test("cancellation", "a check can be stopped while reading, and what was there stays", function()
		local studio = start(nil, function(studio, s)
			onlyScript(LOOP)(studio, s)
			for index = 1, 500 do studio.new("Folder", "F" .. index, s.Workspace) end
		end)
		check(studio)
		studio.clockCost = 0.01
		studio.find("Check my game").Activated.fire()
		studio.wait(0.1)
		studio.find("Reading...")
		equal(studio.moving, 1, "bars that move")
		studio.press("Cancel")
		studio.find("Stopped. The results below are from the check before.")
		studio.find("ServerScriptService.Main, line 1")
		studio.find("Check my game")
		studio.clockCost = 0
		check(studio)
		studio.find("Checked 1 script.")
		finish(studio)
	end)
	test("cancellation", "the first check can be stopped while sending", function()
		local studio = start(nil, function(studio, s)
			for index = 1, 10 do studio.new("Script", "Big" .. index, s.ServerScriptService, { Source = string.rep("-- text\n", 40000) }) end
		end)
		studio.latency = 1
		studio.find("Check my game").Activated.fire()
		studio.wait(2.5)
		studio.find("Checking...")
		studio.press("Cancel", nil, 60)
		studio.find("Stopped.")
		equal(studio.sees("results below"), false)
		finish(studio)
	end)
	test("cancellation", "fixing many can be stopped, and what was fixed can be undone", function()
		local scripts = {}
		local studio = start(nil, function(studio, s)
			for index = 1, 10 do scripts[index] = studio.new("Script", "Pet" .. index, s.ServerScriptService, { Source = PETS }) end
		end)
		check(studio)
		studio.latency = 1
		studio.press("Fix all 10")
		studio.find("Apply 10 fixes").Activated.fire()
		studio.wait(1.05) -- The program has answered, and the scripts are written one by one.
		studio.press("Cancel", nil, 30)
		studio.latency = 0.01
		local function fixed()
			local count = 0
			for _, one in scripts do count += if one.Source ~= PETS then 1 else 0 end
			return count
		end
		local count = fixed()
		assert(count > 0 and count < 10, count)
		equal(studio.isRecording(), false)
		studio.press("Undo last fix")
		equal(fixed(), 0)
		finish(studio)
	end)
	test("concurrency", "pressing the button 50 times fast runs one thing at a time", function()
		local studio = start(nil, onlyScript(LOOP))
		local most, active = 0, 0
		studio.answer = function(path, status, body)
			if path == "/start" then active += 1 end
			if path == "/check" then active -= 1 end
			most = math.max(most, active)
			return status, body
		end
		for _ = 1, 25 do
			studio.actions.ChatRuleChecker_Check.Triggered.fire()
			studio.wait(0.001)
		end
		studio.wait(10)
		equal(most, 1)
		studio.find("ServerScriptService.Main, line 1")
		finish(studio)
	end)
	test("concurrency", "applying the same fix twice changes the script once", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		studio.press("Fix it")
		local apply = studio.find("Apply this fix")
		apply.Activated.fire()
		apply.Activated.fire()
		studio.wait(5)
		equal(studio.writes, 1)
		finish(studio)
	end)
	test("failure recovery", "without the program, the message says what to do, and the next check works", function()
		local studio = start(nil, onlyScript(LOOP))
		studio.programRuns = false
		check(studio)
		studio.find("The checker program isn't running")
		studio.programRuns = true
		check(studio)
		studio.find("ServerScriptService.Main, line 1")
		finish(studio)
	end)
	test("failure recovery", "when the program stops during a check, the old results stay", function()
		local studio = start(nil, onlyScript(LOOP))
		check(studio)
		studio.onRequest = function(path) if path == "/check" then studio.programRuns = false end end
		check(studio)
		studio.find("The checker program isn't running")
		studio.find("ServerScriptService.Main, line 1")
		studio.onRequest, studio.programRuns = nil, true
		check(studio)
		studio.find("Checked 1 script.")
		finish(studio)
	end)
	test("failure recovery", "after the program was restarted, a check works again", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		-- A restarted program knows nothing about checks from before.
		studio.answer = function(path, status, body)
			return if path == "/start" then status else 404, if path == "/start" then body else '{"error":"This check is no longer known. Press Check my game again."}'
		end
		studio.press("Fix it")
		studio.press("Apply this fix")
		studio.find("Check my game again")
		equal(studio.script.Source, PETS)
		equal(studio.isRecording(), false)
		studio.answer = nil
		check(studio)
		studio.find("Player text is shown without a filter")
		finish(studio)
	end)
	test("invalid input", "strange answers on the port give a message, not a crash", function()
		for _, body in { "", "<html>", "[]", "5", '{"error":"no"}' } do
			local studio = start(nil, onlyScript(LOOP))
			studio.answer = function() return if body == '{"error":"no"}' then 400 else 200, body end
			check(studio)
			studio.find("Check my game")
			equal(studio.sees("Checked"), false, body)
			finish(studio)
		end
	end)

	-- Start and stop --------------------------------------------------------------------------------------------------

	test("lifecycle", "a stopped plugin leaves no connection behind", function()
		local before = newStudio().connections
		local studio = start(nil, onlyScript(LOOP))
		assert(studio.connections > before)
		studio.unloading.fire()
		studio.type(studio.script, "print(1)")
		studio.services.Selection:Set({})
		studio.wait(5)
		equal(studio.requests, {})
		-- What is left belongs to the window and the button, which Studio removes with the plugin.
		studio.widget:Destroy()
		studio.button:Destroy()
		for _, connection in { studio.themeChanged, studio.services.ScriptEditorService.TextDocumentDidChange } do connection.fire() end
		assert(studio.connections <= before + 1, `{studio.connections} connections are left`)
		finish(studio)
	end)
	test("memory", "50 checks leave no more objects, connections or colours than one", function()
		local studio = startSample()
		local function measure()
			studio.colors = 0
			studio.themeChanged.fire()
			return { objects = #studio.widget:GetDescendants(), connections = studio.connections, colors = studio.colors }
		end
		local before = measure()
		for _ = 1, 50 do check(studio) end
		equal(measure(), before)
		finish(studio)
	end)
	test("memory", "adding and removing 2,000 things leaves nothing to do", function()
		local studio = start(nil, onlyScript("print(1)"))
		check(studio)
		local connections = studio.connections
		studio.requests = {}
		for index = 1, 2000 do studio.new("Folder", "F" .. index, studio.services.Workspace):Destroy() end
		studio.wait(10)
		equal({ studio.connections, #studio.requests }, { connections, 0 })
		finish(studio)
	end)

	-- Size ------------------------------------------------------------------------------------------------------------------

	for _, count in { 1, 100, 1000, 10000 } do
		test("scalability", `a game with {count} things is checked completely`, function()
			local studio = start(nil, function(studio, s)
				local at = s.Workspace
				for index = 1, count do
					if index % 100 == 0 then
						studio.new("Script", "Loop", at, { Source = LOOP })
					elseif index % 100 == 1 then
						at = studio.new("Model", "Model", s.Workspace)
					else
						studio.new("Part", "Part", at)
					end
				end
			end)
			check(studio)
			studio.find(`Checked {count // 100} {if count // 100 == 1 then "script" else "scripts"}.`)
			assert(#studio.widget:GetDescendants() < 600, "too much on the page: " .. #studio.widget:GetDescendants())
			finish(studio)
		end)
	end
	test("stress", "3,000 problems of one kind show 20 at a time", function()
		local studio = start(nil, function(studio, s)
			for index = 1, 3000 do studio.new("TextBox", "Box" .. index, s.StarterGui) end
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
		end)
		check(studio)
		studio.find("StarterGui.Box20")
		equal(studio.sees("StarterGui.Box21"), false)
		studio.press("Show more (2980 left)")
		studio.find("StarterGui.Box40")
		studio.find("Show more (2960 left)")
		finish(studio)
	end)
	test("edge case", "a script 500 folders deep is found", function()
		local studio = start(nil, function(studio, s)
			local at = s.Workspace
			for _ = 1, 500 do at = studio.new("Folder", "F", at) end
			studio.new("Script", "Deep", at, { Source = LOOP })
		end)
		check(studio)
		studio.press(".Deep, line 1")
		equal(studio.opened, "Deep:1")
		finish(studio)
	end)
	test("edge case", "a script that is too large to send is counted as not read", function()
		local studio = start(nil, function(studio, s)
			onlyScript(LOOP)(studio, s)
			studio.new("Script", "Huge", s.ServerScriptService, { Source = string.rep("-- text \"\n", 150000) })
		end)
		check(studio)
		studio.find("1 script couldn't be read.")
		studio.openAll()
		studio.find("ServerScriptService.Huge")
		finish(studio)
	end)
	test("randomized", "after 150 random actions, the page shows the same as a fresh check", function()
		for seed = FIRST_SEED, FIRST_SEED + 3 do
			local random = Random.new(seed)
			local studio = start(nil, function(studio, s)
				for index = 1, 6 do studio.new("Script", "S" .. index, s.ServerScriptService, { Source = PETS }) end
				studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			end)
			check(studio)
			local s = studio.services
			for _ = 1, 150 do
				local scripts = {}
				for _, object in s.ServerScriptService:GetDescendants() do
					if object.ClassName == "Script" then table.insert(scripts, object) end
				end
				local one = scripts[random:NextInteger(1, math.max(1, #scripts))]
				local action = random:NextInteger(1, 13)
				if action == 1 then
					studio.new("Script", "New" .. random:NextInteger(1, 5), s.ServerScriptService, { Source = if random:NextInteger(1, 2) == 1 then PETS else LOOP })
				elseif action == 2 and one and #scripts > 2 then
					one.Parent = nil -- As when somebody presses Delete. After Destroy, undo could not move it.
				elseif action == 3 and one then
					studio.type(one, if random:NextInteger(1, 2) == 1 then "print(1)" else PETS)
				elseif action <= 5 then
					if studio.sees("Fix it") then
						studio.press("Fix it", nil, 0.1)
						-- A Ctrl+Z from just before can bring a new page at this moment.
						if studio.sees("Apply this fix") then studio.find("Apply this fix").Activated.fire() end
					end
				elseif action == 6 and studio.sees("Undo last fix") then
					studio.press("Undo last fix", nil, 0.1)
				elseif action == 7 and studio.sees("Redo") then
					studio.press("Redo", nil, 0.1)
				elseif action == 8 and one then
					one.Name = "New" .. random:NextInteger(1, 5)
				elseif action == 9 and one and #scripts > 2 then
					one.Parent = s.ServerStorage
				elseif action == 10 then
					-- A model from the Toolbox, sometimes with the same names again.
					local model = studio.new("Model", "Model", nil)
					for index = 1, random:NextInteger(1, 3) do studio.new("Script", "New" .. index, model, { Source = if index == 2 then LOOP else PETS }) end
					model.Parent = if random:NextInteger(1, 2) == 1 then s.ServerScriptService else s.Workspace
				elseif action == 11 then
					for _, model in s.Workspace:GetChildren() do
						if model.Name == "Model" then model.Parent = nil end
					end
				elseif action == 12 and random:NextInteger(1, 3) == 1 then
					studio.restartProgram()
				else
					studio.undo()
				end
				studio.wait(random:NextNumber() * 3)
			end
			studio.wait(10)
			local function problems()
				local keys = {}
				for _, group in studio.modules.Report.group(studio.modules.session.findings) do
					for _, place in group.places do table.insert(keys, `{place.finding.rule} {place.where} {place.line}`) end
				end
				table.sort(keys)
				return keys
			end
			local before = problems()
			check(studio)
			equal(before, problems(), "seed " .. seed)
			finish(studio)
		end
	end)

	test("randomized", "1,000 edits that don't matter make nothing new", function()
		local random = Random.new(FIRST_SEED)
		local studio = start(nil, sample)
		check(studio)
		local Report = studio.modules.Report
		local function keys(): { string }
			local all = {}
			for _, finding in studio.modules.session.findings do
				equal(finding.new or false, false, `{Report.key(finding)} is marked as new`)
				table.insert(all, Report.key(finding))
			end
			table.sort(all)
			return all
		end
		local before = keys()
		equal(#before > 8, true, "there are problems to follow")
		local scripts = {}
		for _, service in { "ServerScriptService", "ServerStorage", "StarterPlayer", "Workspace" } do
			for _, object in studio.services[service]:GetDescendants() do
				if object:IsA("LuaSourceContainer") then table.insert(scripts, object) end
			end
		end
		for edit = 1, 1000 do
			local one = scripts[random:NextInteger(1, #scripts)]
			local lines = string.split(one.Source, "\n")
			local at, kind = random:NextInteger(1, #lines + 1), random:NextInteger(1, 4)
			if kind == 1 then
				table.insert(lines, at, "")
			elseif kind == 2 then
				table.insert(lines, at, "-- a note")
			elseif kind == 3 and lines[at] then
				lines[at] = `\t{lines[at]} `
			elseif lines[at] and #lines > 1 and (lines[at] == "" or lines[at] == "-- a note") then
				table.remove(lines, at)
			end
			studio.type(one, table.concat(lines, "\n"))
			-- A few edits in a row are often checked together. While a script changes, its problems can be missing for a
			-- moment, but there is never one that wasn't there before.
			if edit % 4 == 0 then
				studio.wait(random:NextNumber() * 3)
				for _, key in keys() do equal(table.find(before, key) ~= nil, true, `{key} after {edit} edits, seed {FIRST_SEED}`) end
			end
			if edit % 40 == 0 then
				studio.wait(10)
				equal(keys(), before, `after {edit} edits, seed {FIRST_SEED}`)
			end
		end
		equal(studio.sees("NEW: "), false, "something is marked as new")
		finish(studio)
	end)

	-- Keeping up with the game --------------------------------------------------------------------------------------------------

	local function withSpawn(fill: (any, any) -> ()): any
		return function(studio, s)
			studio.spawn = studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			fill(studio, s)
		end
	end
	local function many(count: number, source: string): any
		return withSpawn(function(studio, s)
			studio.scripts = {}
			for index = 1, count do studio.scripts[index] = studio.new("Script", "S" .. index, s.ServerScriptService, { Source = source }) end
		end)
	end
	local function countRequests(studio: any, path: string): () -> number
		local count = 0
		studio.onRequest = function(asked) if asked == path then count += 1 end end
		return function() return count end
	end
	local function searchBox(studio: any): any
		for _, object in studio.widget:GetDescendants() do
			if object.ClassName == "TextBox" and object.PlaceholderText ~= "" then return object end
		end
		error("no search box")
	end

	test("regression", "a deleted text box leaves the list, and a new one appears", function()
		local studio = start(nil, withSpawn(function(studio, s) studio.box = studio.new("TextBox", "Box", s.StarterGui) end))
		check(studio)
		studio.find("StarterGui.Box")
		studio.box:Destroy()
		studio.wait(8)
		studio.find("Nothing found")
		studio.new("TextBox", "Another", studio.services.StarterGui)
		studio.wait(8)
		studio.find("NEW: StarterGui.Another")
		finish(studio)
	end)
	test("regression", "a spawn that is moved below the world and back is noticed", function()
		local studio = start(nil, onlyScript("print(1)"))
		check(studio)
		local spawn = studio.services.Workspace:FindFirstChild("Spawn")
		spawn.Position = Vector3.new(0, -900, 0)
		studio.wait(8)
		studio.find("NEW: Workspace.Spawn")
		spawn.Position = Vector3.new(0, 5, 0)
		studio.wait(8)
		studio.find("Nothing found")
		finish(studio)
	end)
	test("regression", "renaming a script or the folder around it changes the name on the list", function()
		local studio = start(nil, withSpawn(function(studio, s)
			studio.folder = studio.new("Folder", "Game", s.ServerScriptService)
			studio.script = studio.new("Script", "Main", studio.folder, { Source = LOOP })
		end))
		check(studio)
		studio.script.Name = "Renamed"
		studio.wait(8)
		studio.find("ServerScriptService.Game.Renamed, line 1")
		equal(studio.sees("Game.Main"), false)
		studio.folder.Name = "Core"
		studio.wait(8)
		studio.find("ServerScriptService.Core.Renamed, line 1")
		finish(studio)
	end)
	test("integration", "a script that another tool changes without a word is noticed", function()
		local studio = start(nil, onlyScript("print(1)"))
		check(studio)
		studio.setSource(studio.script, LOOP)
		studio.wait(8)
		studio.find("NEW: ServerScriptService.Main, line 1")
		finish(studio)
	end)
	-- Found in the real Studio: the list had the new problem, but in a kind that was closed.
	test("regression", "a problem that comes up while you work is on screen, also if its kind was closed", function()
		local studio = start(nil, sample)
		check(studio)
		local spinner = studio.new("Script", "Spinner", studio.services.ServerScriptService, { Source = "print(1)" })
		studio.wait(5)
		equal(studio.sees("Expected 'end'"), false, "the kind of ServerScriptService.Half is open")
		studio.type(spinner, "if ready then\n\tprint('hi')")
		studio.wait(5)
		studio.find("NEW: ServerScriptService.Spinner, line")
		studio.find("Updated. 1 new problem: This script is broken.")
		finish(studio)
	end)
	test("regression", "a new problem comes first in a kind with many places", function()
		local many = {}
		local studio = start(nil, function(studio, s)
			for index = 1, 40 do many[index] = studio.new("Script", "S" .. index, s.ServerScriptService, { Source = if index == 40 then "print(1)" else LOOP }) end
		end)
		check(studio)
		studio.type(many[40], LOOP)
		studio.wait(5)
		studio.find("NEW: ServerScriptService.S40, line 1")
		studio.find("ServerScriptService.S1,", "NEW: ServerScriptService.S40, line 1")
		finish(studio)
	end)
	test("user interface", "a kind that the person closes stays closed until something new is in it", function()
		local studio = start(nil, onlyScript(LOOP))
		check(studio)
		studio.press("▼")
		equal(studio.sees("What to do"), false)
		studio.type(studio.script, LOOP .. "\nprint(1)")
		studio.wait(5)
		equal(studio.sees("What to do"), false)
		studio.new("Script", "Other", studio.services.ServerScriptService, { Source = LOOP })
		studio.wait(5)
		studio.find("NEW: ServerScriptService.Other, line 1")
		studio.press("▼")
		studio.type(studio.script, LOOP .. "\nprint(2)")
		studio.wait(5)
		equal(studio.sees("NEW: ServerScriptService.Other, line 1"), false)
		finish(studio)
	end)
	test("performance", "a game where nothing changes causes no requests", function()
		local studio = startSample()
		studio.requests = {}
		studio.wait(120)
		equal(studio.requests, {})
		finish(studio)
	end)
	test("performance", "a closed window doesn't look for changes, and catches up when it opens", function()
		local studio = start(nil, onlyScript("print(1)"))
		check(studio)
		studio.widget.Enabled = false
		studio.services.Workspace:FindFirstChild("Spawn").Position = Vector3.new(0, -900, 0)
		studio.requests = {}
		studio.wait(30)
		equal(studio.requests, {})
		studio.widget.Enabled = true
		studio.wait(8)
		studio.find("Workspace.Spawn")
		finish(studio)
	end)
	test("concurrency", "a click while the list updates itself is not lost", function()
		local studio = start(nil, onlyScript("print(1)"))
		check(studio)
		studio.latency = 2
		studio.type(studio.script, LOOP)
		studio.wait(2.5) -- Now it updates by itself.
		studio.requests = {}
		studio.press("Check my game", nil, 60)
		assert(table.find(studio.requests, "/start"), "the check never started")
		studio.find("ServerScriptService.Main, line 1")
		finish(studio)
	end)

	-- Interrupted work ------------------------------------------------------------------------------------------------------------

	test("regression", "a fix can be undone when the program stops right after it was written", function()
		for _, stopsAt in { "/scripts", "/check" } do
			local studio = start(nil, onlyScript(PETS))
			check(studio)
			studio.onRequest = function(path) if path == stopsAt then studio.programRuns = false end end
			applyFix(studio)
			assert(studio.script.Source ~= PETS, "it was written")
			studio.find("The checker program isn't running")
			studio.press("Undo last fix")
			equal(studio.script.Source, PETS)
			studio.find("Redo")
			equal(studio.isRecording(), false)
			studio.onRequest, studio.programRuns = nil, true
			studio.wait(20)
			studio.find("Player text is shown without a filter")
			finish(studio)
		end
	end)
	test("regression", "an undo that Studio refuses can be tried again", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		applyFix(studio)
		studio.refuseEdits = true
		studio.press("Undo last fix")
		studio.find("Undo last fix")
		studio.refuseEdits = false
		studio.press("Undo last fix")
		equal(studio.script.Source, PETS)
		finish(studio)
	end)
	test("undo and redo", "undoing many fixes keeps the ones that were edited since for later", function()
		local studio = start(nil, many(3, PETS))
		check(studio)
		studio.press("Fix all 3")
		studio.press("Apply 3 fixes")
		local fixed = studio.scripts[2].Source
		studio.setSource(studio.scripts[2], fixed .. "\n-- mine")
		studio.press("Undo last fix")
		studio.find("Couldn't change 1 script")
		equal({ studio.scripts[1].Source, studio.scripts[3].Source }, { PETS, PETS })
		studio.setSource(studio.scripts[2], fixed)
		studio.press("Undo last fix")
		equal(studio.scripts[2].Source, PETS)
		finish(studio)
	end)
	test("regression", "an edit made while the program is away is checked when it is back", function()
		local studio = start(nil, onlyScript(LOOP))
		check(studio)
		studio.programRuns = false
		studio.type(studio.script, "print(1)")
		studio.wait(10)
		studio.find("The checker program isn't running")
		studio.programRuns = true
		studio.wait(20)
		studio.find("Nothing found")
		finish(studio)
	end)
	test("failure recovery", "a restarted program gets the whole game again, without a click", function()
		local studio = start(nil, many(5, LOOP))
		check(studio)
		studio.restartProgram()
		studio.type(studio.scripts[1], "print(1)")
		studio.wait(20)
		studio.find("Checked 5 scripts.")
		studio.find("Bug 4")
		studio.restartProgram()
		studio.press("Fix it")
		studio.press("Apply this fix", nil, 10)
		studio.find("Checked 5 scripts.")
		studio.find("Bug 3")
		finish(studio)
	end)
	test("regression", "a fix preview stays open while the list updates itself", function()
		local studio = start(nil, many(2, PETS))
		check(studio)
		studio.press("Fix it", "ServerScriptService.S1")
		studio.find("ChatRules_filter(player, petName")
		studio.type(studio.scripts[2], LOOP)
		studio.wait(8)
		studio.find("ServerScriptService.S2, line 1")
		studio.press("Apply this fix")
		assert(studio.scripts[1].Source ~= PETS, "not fixed")
		equal(studio.sees("Apply this fix"), false)
		finish(studio)
	end)
	test("invalid input", "what the program says to change is written exactly as shown, or not at all", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		studio.modules.session.findings[1].edits[1].old = "something else"
		applyFix(studio)
		equal(studio.script.Source, PETS)
		studio.find("Nothing was changed")
		finish(studio)
	end)
	test("concurrency", "nothing is fixed or undone while the game runs in this window", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		studio.setRunning(true)
		applyFix(studio)
		equal(studio.script.Source, PETS)
		studio.find("Stop the playtest first")
		studio.setRunning(false)
		applyFix(studio)
		studio.setRunning(true)
		studio.press("Undo last fix")
		assert(studio.script.Source ~= PETS)
		finish(studio)
	end)

	-- Many at once --------------------------------------------------------------------------------------------------------------------

	test("regression", "fixing 100 problems checks the game once, not 100 times", function()
		local studio = start(nil, many(100, LOOP))
		check(studio)
		local count = countRequests(studio, "/check")
		studio.press("Fix all 100")
		studio.press("Apply 100 fixes", nil, 20)
		studio.find("Fixed 100 of 100")
		equal(count(), 1)
		equal(studio.undoSteps(), 1)
		finish(studio)
	end)
	test("integration", "several problems in one script are all fixed", function()
		local studio = start(nil, onlyScript(LOOP .. "\n" .. LOOP .. "\n" .. PETS))
		check(studio)
		studio.press("Fix all 3 problems")
		studio.press("Apply 3 fixes")
		studio.find("Fixed 3 of 3")
		equal(studio.sees("Fix it"), false)
		studio.press("Undo last fix")
		equal(studio.script.Source, LOOP .. "\n" .. LOOP .. "\n" .. PETS)
		finish(studio)
	end)
	test("integration", "fixing everything only touches what the filter shows", function()
		local studio = start(nil, withSpawn(function(studio, s)
			studio.first = studio.new("Script", "Shop", s.ServerScriptService, { Source = LOOP .. "\n" .. PETS })
			studio.second = studio.new("Script", "Door", s.ServerScriptService, { Source = LOOP .. "\n" .. PETS })
		end))
		check(studio)
		studio.find("Fix all 4 problems")
		studio.fill(searchBox(studio), "shop")
		studio.press("Fix all 2 problems")
		studio.press("Apply 2 fixes")
		assert(studio.first.Source ~= LOOP .. "\n" .. PETS)
		equal(studio.second.Source, LOOP .. "\n" .. PETS)
		finish(studio)
	end)
	test("integration", "all places of one kind can be selected or ignored together", function()
		local studio = start(nil, many(30, LOOP))
		check(studio)
		studio.press("Select all 30")
		equal(#studio.services.Selection:Get(), 30)
		studio.press("Ignore all 30")
		studio.find("30 problems", "Show more")
		studio.press("Ignore them")
		studio.find("Nothing found")
		studio.find("30 ignored")
		equal(studio.writes, 0)
		finish(studio)
	end)
	test("persistence", "a check that is turned off stays off, in every game, until it's turned on", function()
		local files = {}
		local studio = start({ files = files, game = 1 }, onlyScript(LOOP))
		check(studio)
		studio.press("Turn this check off")
		studio.find("Nothing found")
		studio = start({ files = files, game = 2 }, onlyScript(LOOP))
		check(studio)
		studio.find("Nothing found")
		studio.press("Settings")
		studio.press("Turn on again")
		studio.press("Problems")
		studio.find("ServerScriptService.Main, line 1")
		finish(studio)
	end)

	-- Working out safe calculations -------------------------------------------------------------------------------------------------

	local STEPS = "local Config = require(script.Parent.Config)\nprint(Config.Speed.Value.X)"
	local SAYS = "This is a number, so getting 'Value' from it fails"
	local function withConfig(studio, s)
		studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
		studio.config = studio.new("ModuleScript", "Config", s.ServerScriptService, { Source = "return {\n\tSpeed = 16 * 2,\n}" })
		studio.script = studio.new("Script", "Main", s.ServerScriptService, { Source = STEPS })
	end
	test("integration", "a value from another script shows a mistake, which goes away with the correction", function()
		local studio = start(nil, withConfig)
		check(studio)
		studio.find(SAYS)
		studio.config.Source = "return {\n\tSpeed = { Value = Vector3.zero },\n}"
		studio.wait(5)
		equal(studio.sees(SAYS), false)
		studio.config.Source = "return {\n\tSpeed = 16 * 2,\n}"
		studio.wait(5)
		studio.find(SAYS)
		finish(studio)
	end)
	test("persistence", "working things out can be switched off, and how much of it can be chosen", function()
		local files = {}
		local studio = start({ files = files }, withConfig)
		check(studio)
		studio.press("Settings")
		equal(isOn(studio, "Work out safe calculations"), true)
		studio.press("Fast")
		studio.find("Simple calculations inside one script.")
		studio.wait(5)
		studio.press("Problems")
		equal(studio.sees(SAYS), false, "fast")
		studio.press("Settings")
		studio.press("Deep")
		studio.wait(5)
		studio.press("Problems")
		studio.find(SAYS)
		studio.press("Settings")
		studio.press("Work out safe calculations")
		studio.wait(5)
		studio.press("Problems")
		equal(studio.sees(SAYS), false, "off")
		-- The next time Studio opens it is still off.
		studio = start({ files = files }, withConfig)
		check(studio)
		equal(studio.sees(SAYS), false, "still off")
		studio.press("Settings")
		equal(isOn(studio, "Work out safe calculations"), false)
		finish(studio)
	end)

	-- Names that lead nowhere ----------------------------------------------------------------------------------------------------------

	local NAMES = "Look for names that aren't in the game (new)"
	local NOWHERE = "This isn't in the game right now"
	local function withDoor(source: string): any
		return function(studio, s)
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			studio.door = studio.new("Model", "Door", s.Workspace)
			studio.handle = studio.new("Part", "Handle", studio.door, { Anchored = true })
			studio.script = studio.new("Script", "Main", s.ServerScriptService, { Source = source })
		end
	end
	-- What is said about the names in this script. `fill` puts more things in the game.
	local function missing(source: string, fill: ((any, any) -> ())?): { string }
		local studio = start(nil, function(studio, s)
			withDoor(source)(studio, s)
			if fill then fill(studio, s) end
		end)
		studio.modules.session:setLooksForNames(true)
		check(studio)
		local notes = {}
		for _, finding in studio.modules.session.findings do
			if finding.rule == "missing-thing" then table.insert(notes, `{finding.line}: {finding.note}`) end
		end
		finish(studio)
		return notes
	end
	test("accuracy", "a name that isn't there is told, with the one that was meant", function()
		equal(missing("print(1)\nworkspace.Door.Handel.Anchored = true"), { '2: Workspace.Door has no "Handel". Did you mean "Handle"?' })
		equal(missing("workspace.Door.Handle.Anchored = true"), {})
		equal(missing("workspace.Door:WaitForChild('Knob').Anchored = true"), { '1: Workspace.Door has no "Knob".' })
		equal(missing("workspace.Handle.Anchored = true"), { '1: Workspace has no "Handle". There is one in Workspace.Door.' })
		-- One mistake, wherever it is used.
		equal(missing("local door = workspace.Dor\ndoor.Handle.Anchored = true\nprint(workspace.Dor)"), { '1: Workspace has no "Dor". Did you mean "Door"?' })
		equal(missing("require(script.Parent.Shop)", function(studio, s) studio.new("ModuleScript", "Shops", s.ServerScriptService, { Source = "return 1" }) end), { '1: ServerScriptService has no "Shop". Did you mean "Shops"?' })
	end)
	test("accuracy", "a name that can be missing for a good reason isn't told", function()
		equal(missing("workspace.Door.Handle.Position = Vector3.zero"), {}, "a property")
		equal(missing("local knob = workspace.Door:FindFirstChild('Knob')\nif knob then knob:Destroy() end"), {}, "asked first")
		equal(missing("local new = Instance.new('Part')\nnew.Name = 'Knob'\nnew.Parent = workspace.Door\nworkspace.Door.Knob:Destroy()"), {}, "made here")
		equal(missing("workspace.Map:Destroy()", function(studio, s) studio.new("Model", "Map", s.ServerStorage) end), {}, "a copy comes later")
		equal(missing("script.Parent.Door:Destroy()", function(studio, s)
			studio.new("LocalScript", "Copied", studio.new("Folder", "Kit", s.ReplicatedStorage), { Source = "script.Parent.Parent.Humanoid:Destroy()" })
		end), { '1: ServerScriptService has no "Door". There is one in Workspace.' })
	end)
	test("integration", "a new name for a thing shows the mistake, and the old name ends it", function()
		local studio = start(nil, withDoor("workspace.Door.Handle.Anchored = true"))
		check(studio)
		equal(studio.modules.session.looksForNames, false)
		studio.handle.Name = "Knob"
		studio.wait(5)
		equal(studio.sees(NOWHERE), false, "it starts switched off")
		studio.press("Settings")
		equal(isOn(studio, NAMES), false)
		studio.press(NAMES)
		studio.wait(5)
		studio.press("Problems")
		studio.find(NOWHERE)
		studio.handle.Name = "Handle"
		studio.wait(5)
		equal(studio.sees(NOWHERE), false)
		studio.script.Source = "workspace.Door.Handles.Anchored = true"
		studio.wait(5)
		studio.find('Did you mean "Handle"?')
		studio.press("Settings")
		studio.press(NAMES)
		studio.wait(5)
		studio.press("Problems")
		equal(studio.sees(NOWHERE), false, "switched off again")
		finish(studio)
	end)

	test("performance", "looking for names after a check can pause between any two of them", function()
		local studio = start(nil, function(studio, s)
			for index = 1, 40 do
				studio.new("Script", "S" .. index, s.ServerScriptService, { Source = `workspace.Door{index}.Anchored = true` })
			end
		end)
		local session = studio.modules.session
		session:setLooksForNames(true)
		-- How many chances to pause there were after the program's first answer.
		local function chances(work: (() -> ()) -> ()): number
			local count, asked = 0, false
			local ask = studio.modules.Program.check
			studio.modules.Program.check = function(...)
				local answer = ask(...)
				asked = true
				return answer
			end
			local done = false
			studio.globals.task.spawn(function()
				work(function() count += if asked then 1 else 0 end)
				done = true
			end)
			studio.wait(60)
			studio.modules.Program.check = ask
			equal(done, true)
			equal(#session.findings >= 40, true)
			return count
		end
		equal(chances(function(step) session:scan(step, function() end) end) >= 40, true, "a complete check")
		equal(chances(function(step)
			local one = studio.services.ServerScriptService:FindFirstChild("S1")
			one.Source ..= "\nprint(1)"
			session:update({ [one] = true }, step)
		end) >= 40, true, "one edit")
		equal(chances(function(step) session:setEvents({}, step) end) >= 40, true, "after a playtest")
		finish(studio)
	end)

	test("performance", "a name that is nowhere is looked for with pauses, and all of them in one go", function()
		-- How many chances to pause a look has if this many names are nowhere, with 300 things in the game.
		local function chances(names: number): number
			local source = ""
			for index = 1, names do source ..= `workspace.Nowhere{string.rep("x", index * 4)}.Anchored = true\n` end
			local studio = start(nil, function(studio, s)
				local at = s.ServerStorage
				for index = 1, 300 do
					at = studio.new("Folder", "F" .. index, if index % 10 == 1 then s.ServerStorage else at)
				end
				studio.new("Script", "Main", s.ServerScriptService, { Source = source })
			end)
			local session = studio.modules.session
			session:setLooksForNames(true)
			check(studio)
			local missing = 0
			for _, finding in session.findings do
				if finding.rule == "missing-thing" then missing += 1 end
			end
			equal(missing, names)
			local count = 0
			studio.modules.Ways.look(session.ways, function(id)
				return session.known[id].target
			end, function() return "" end, function() count += 1 end)
			finish(studio)
			return count
		end
		local one = chances(1)
		equal(one >= 300, true, "between two things")
		equal(chances(20) - one < 100, true, "not everything again for each name")
	end)

	-- Finding the right problem ------------------------------------------------------------------------------------------------------

	test("user interface", "problems that can be fixed have their own filter", function()
		local studio = startSample()
		studio.press("Can be fixed 1")
		studio.find("Player text is shown without a filter")
		equal(studio.sees("This script is broken"), false)
		finish(studio)
	end)
	test("integration", "the script that is open has its own filter, which follows along", function()
		local studio = start(nil, many(3, LOOP))
		check(studio)
		equal(studio.sees("Open script"), false)
		studio.openScript(studio.scripts[2])
		studio.press("Open script 1")
		studio.find("ServerScriptService.S2")
		equal(studio.sees("ServerScriptService.S1"), false)
		studio.openScript(studio.scripts[3])
		studio.find("ServerScriptService.S3")
		equal(studio.sees("ServerScriptService.S2"), false)
		studio.openScript(nil)
		studio.find("ServerScriptService.S1")
		finish(studio)
	end)
	test("user interface", "the presets show their kinds, and pressing one again shows everything", function()
		local studio = startSample()
		studio.press("More filters")
		studio.press("Security")
		studio.find("ServerScriptService.Shop, line 2")
		studio.find("Workspace.Tree.(blank name), line 1")
		equal({ studio.sees("This script is broken"), studio.sees("Players can type here") }, { false, false })
		studio.press("Security")
		studio.find("This script is broken")
		finish(studio)
	end)
	test("persistence", "a search can be saved, used after a restart, and removed", function()
		local files = {}
		local studio = startSample({ files = files })
		equal(studio.sees("Save this search"), false)
		studio.press("Hackable 1")
		studio.fill(searchBox(studio), 'bank "give(player"')
		studio.press("Save this search")
		studio = startSample({ files = files })
		studio.press('bank "give(player", Hackable')
		equal(searchBox(studio).Text, 'bank "give(player"')
		studio.find("ServerScriptService.Shop")
		equal(studio.sees("This script is broken"), false)
		studio.press("Remove this saved search")
		studio.press("All")
		equal(studio.sees('bank "give(player"'), false)
		studio = startSample({ files = files })
		equal(studio.sees('bank "give(player"'), false)
		finish(studio)
	end)
	test("user interface", "the page says where to start, and leads there", function()
		local studio = startSample()
		studio.press("Start here: ServerScriptService.Half")
		equal(studio.opened, "Half:2")
		studio = start(nil, many(4, PETS))
		check(studio)
		studio.find("Start here: 4 problems can be fixed for you")
		studio = start(nil, onlyScript("print(1)"))
		check(studio)
		equal(studio.sees("Start here"), false)
		finish(studio)
	end)
	test("user interface", "shortcuts search, undo and redo", function()
		local studio = start(nil, onlyScript(PETS))
		check(studio)
		local function press(name)
			studio.actions["ChatRuleChecker_" .. name].Triggered.fire()
			studio.wait(5)
		end
		studio.widget.Enabled = false
		press("Search")
		equal({ studio.widget.Enabled, studio.focus == searchBox(studio) }, { true, true })
		applyFix(studio)
		press("Undo")
		equal(studio.script.Source, PETS)
		press("Redo")
		assert(studio.script.Source ~= PETS)
		finish(studio)
	end)
	test("stress", "300 kinds of problems don't fill the page", function()
		local lines = { "local Lib = require(script.Parent.Lib)" }
		for index = 1, 300 do table.insert(lines, "Lib.missing" .. index .. "()") end
		local studio = start(nil, withSpawn(function(studio, s)
			studio.new("ModuleScript", "Lib", s.ServerScriptService, { Source = "local Lib = {}\nfunction Lib.go() end\nreturn Lib" })
			studio.new("Script", "Caller", s.ServerScriptService, { Source = table.concat(lines, "\n") })
		end))
		check(studio)
		assert(#studio.widget:GetDescendants() < 600, #studio.widget:GetDescendants())
		studio.press("Show more kinds (270 left)")
		studio.find("Show more kinds (240 left)")
		finish(studio)
	end)

	-- Taking settings along ---------------------------------------------------------------------------------------------------------------

	test("end to end", "settings, saved searches and ignored problems can be taken to another computer", function()
		local first = start({ game = 5 }, many(2, LOOP))
		check(first)
		first.press("Ignore", "ServerScriptService.S1")
		first.press("Settings")
		first.press("Warn me when a model")
		first.press("Problems")
		first.fill(searchBox(first), "s2")
		first.press("Save this search")
		first.press("Settings")
		first.press("Copy my settings")
		local text = first.focus.Text
		local second = start({ game = 5 }, many(2, LOOP))
		check(second)
		second.press("Settings")
		second.press("Paste settings")
		second.focus.Text = text
		second.press("Use these settings")
		equal(isOn(second, "Warn me when a model"), false)
		second.press("Problems")
		second.find("1 ignored")
		second.find("s2")
		equal(second.sees("ServerScriptService.S1"), false)
		finish(first)
		finish(second)
	end)
	test("invalid input", "text that isn't settings changes nothing and says so", function()
		local studio = start(nil, onlyScript(LOOP))
		check(studio)
		studio.press("Settings")
		studio.press("Paste settings")
		for _, text in { "", "hello", "[]", "{}", "5", '{"chatRuleChecker":99}' } do
			studio.focus.Text = text
			studio.press("Use these settings")
			studio.find("These aren't settings of this plugin")
		end
		equal(isOn(studio, "Warn me when a model"), true)
		studio.press("Problems")
		studio.find("ServerScriptService.Main, line 1")
		finish(studio)
	end)
	test("end to end", "the details for help say what works, without any code", function()
		local studio = start({ name = "Secret game" }, onlyScript(LOOP))
		check(studio)
		studio.press("Help")
		studio.press("Copy details for help")
		for _, part in { "Checker program: answers", "1 script", "Studio" } do
			assert(string.find(studio.focus.Text, part, 1, true), studio.focus.Text)
		end
		for _, part in { "Transparency", "Secret", "Main" } do
			assert(not string.find(studio.focus.Text, part, 1, true), studio.focus.Text)
		end
		studio.programRuns = false
		studio.press("Copy details for help")
		assert(string.find(studio.focus.Text, "Checker program: doesn't answer", 1, true), studio.focus.Text)
		finish(studio)
	end)
	test("user interface", "the report has only what the filter shows", function()
		local studio = startSample()
		studio.press("Hackable 1")
		studio.press("Copy report")
		assert(string.find(studio.focus.Text, "HACKABLE", 1, true) and not string.find(studio.focus.Text, "FIX THIS", 1, true))
		finish(studio)
	end)

	-- How the window looks and answers ----------------------------------------------------------------------------------------------------

	-- Every text on screen that is hard to read on what is behind it.
	local function hardToRead(studio: any): { string }
		local contrast = studio.modules.Look.contrast
		local bad = {}
		local function look(object: any, behind: any)
			local ok, visible = pcall(function() return object.Visible end)
			if ok and not visible then return end
			local see, solid = pcall(function() return object.BackgroundTransparency end)
			if see and solid < 0.1 then behind = object.BackgroundColor3 end
			if pcall(function() return object.Text end) then
				if object.Text ~= "" and contrast(object.TextColor3, behind) < 4.5 then
					table.insert(bad, string.format("%.2f %s", contrast(object.TextColor3, behind), object.Text))
				end
				if object.ClassName == "TextBox" and contrast(object.PlaceholderColor3, behind) < 4.5 then table.insert(bad, "hint " .. object.PlaceholderText) end
			end
			for _, child in object:GetChildren() do look(child, behind) end
		end
		look(studio.widget, nil)
		return bad
	end
	test("user interface", "every text is easy to read, in the light and the dark theme, in every state", function()
		for _, theme in { "Dark", "Light" } do
			local studio = start({ theme = theme }, sample)
			local function readable(state: string) equal(hardToRead(studio), {}, `{theme}, {state}`) end
			readable("start")
			check(studio)
			studio.openAll()
			studio.press("More filters")
			readable("problems")
			for _, label in { "Fix this 2", "Hackable 1", "Hidden code 2", "Bug 1", "Check this 3", "February 2027 1" } do
				studio.press(label)
				studio.hover(label)
				readable(label)
			end
			studio.press("All 10")
			studio.press("Fix it")
			readable("preview")
			studio.press("Ignore")
			readable("message")
			studio.press("1 ignored")
			readable("question")
			studio.press("Cancel", "comes back to the list")
			addModel(studio, BACKDOOR)
			readable("warning")
			for _, page in { "Settings", "Help", "Problems" } do
				studio.press(page)
				readable(page)
			end
			studio.setRunning(true)
			check(studio)
			readable("playtest")
			studio.setRunning(false)
			studio.programRuns = false
			check(studio)
			readable("no program")
			finish(studio)
		end
	end)
	test("user interface", "a narrow window puts the button below the pages, a wide one next to them", function()
		local studio = startSample()
		local bar = studio.buttonOf("Check my game").Parent
		local function shape()
			local list = bar:FindFirstChildOfClass("UIListLayout")
			return { list.FillDirection.Name, studio.buttonOf("Check my game").Size[1] }
		end
		studio.resize(280, 400)
		equal(shape(), { "Vertical", 1 })
		studio.resize(900, 400)
		equal(shape(), { "Horizontal", 0.4 })
		local side = bar:FindFirstChildOfClass("UIPadding").PaddingLeft[2]
		equal(side, 110, "lines of text don't get longer than 680")
		studio.press("Settings")
		studio.press("Extra large")
		studio.resize(500, 400)
		equal(shape()[1], "Vertical", "large text needs more room")
		finish(studio)
	end)
	test("regression", "a list that changed on a hidden page is built again when the page is shown", function()
		-- Studio leaves out the background of cards that were built on a hidden page.
		local studio = startSample()
		local function card() return studio.find("Player text is shown without a filter") end
		local first = card()
		studio.press("Settings")
		studio.press("Problems")
		equal(card() == first, true, "nothing changed")
		local function builtHidden(change: () -> ()): any
			local list = card()
			while list.ClassName ~= "ScrollingFrame" do list = list.Parent end
			studio.press("Settings")
			change()
			for _, object in list:GetDescendants() do
				if object.ClassName == "TextLabel" and object.Text == "Player text is shown without a filter" then return object end
			end
			error("no card")
		end
		local hidden = builtHidden(function() studio.press("Extra large") end)
		studio.press("Problems")
		equal(card() == hidden, false, "the text size")
		hidden = builtHidden(function()
			studio.press("Check my game")
			studio.press("Settings")
			studio.press("Normal")
		end)
		studio.press("Problems")
		local again = card()
		equal(again == hidden, false, "a new check")
		studio.press("Help")
		studio.press("Problems")
		equal(card() == again, true, "only once")
		finish(studio)
	end)
	test("persistence", "the text size changes everything at once, and stays after a restart", function()
		local files = {}
		local function sizes(studio)
			local least, most = math.huge, 0
			for _, object in studio.widget:GetDescendants() do
				if pcall(function() return object.TextSize end) and object.Text ~= "" then
					least, most = math.min(least, object.TextSize), math.max(most, object.TextSize)
				end
			end
			return { least, most }
		end
		local studio = startSample({ files = files })
		equal(sizes(studio), { 14, 22 })
		studio.press("Settings")
		studio.press("Extra large")
		equal(sizes(studio), { 20, 32 })
		equal(sizes(startSample({ files = files })), { 20, 32 })
		studio.press("Normal")
		equal(sizes(studio), { 14, 22 })
		finish(studio)
	end)
	test("invalid input", "damaged settings of the window fall back to the first ones", function()
		for _, bad in { '{"textSize":"Huge","tips":"yes","motion":5,"filters":[]}', '{"textSize":true}', '[]', '"text"' } do
			local studio = startSample({ files = { ChatRuleChecker_Settings = bad } })
			studio.press("Settings")
			equal({ isOn(studio, "Explain buttons"), isOn(studio, "Animations"), studio.find("Settings").TextSize }, { true, true, 16 }, bad)
			finish(studio)
		end
	end)
	test("user interface", "a tip shows when the mouse rests, and goes away with it", function()
		local studio = startSample()
		local TIP = "Nothing is changed yet"
		local button = studio.buttonOf("Fix it")
		button.MouseEnter.fire()
		studio.wait(0.2)
		equal(studio.sees(TIP), false, "too early")
		studio.wait(0.5)
		studio.find(TIP)
		button.MouseLeave.fire()
		equal(studio.sees(TIP), false)
		-- Gone before the tip came.
		button.MouseEnter.fire()
		button.MouseLeave.fire()
		studio.wait(2)
		equal(studio.sees(TIP), false)
		-- It scrolls away under a mouse that doesn't move.
		studio.hover("Fix it")
		studio.find(TIP)
		local list = studio.buttonOf("Fix it")
		repeat list = list.Parent until list.ClassName == "ScrollingFrame"
		list.CanvasPosition = newFlat(0, 40)
		equal(studio.sees(TIP), false, "scrolled")
		-- What it is about goes away.
		studio.hover("Fix it")
		check(studio)
		equal(studio.sees(TIP), false)
		studio.hover("Hackable 1")
		studio.find("A cheater could probably abuse this")
		studio.press("Settings")
		studio.press("Explain buttons")
		studio.press("Problems")
		studio.hover("Fix it")
		equal(studio.sees(TIP), false, "switched off")
		finish(studio)
	end)
	test("user interface", "a question does nothing without a yes", function()
		local scripts
		local studio = start(nil, function(studio, s)
			scripts = {}
			for index = 1, 3 do scripts[index] = studio.new("Script", "S" .. index, s.ServerScriptService, { Source = PETS }) end
		end)
		check(studio)
		studio.press("Fix all 3")
		studio.press("Cancel", "Fix 3 problems?")
		equal(studio.sees("Fix 3 problems?"), false)
		studio.press("Ignore all 3")
		-- A click next to the question closes it, a click on its text doesn't.
		studio.press("Ignore 3 problems?")
		studio.find("Ignore 3 problems?")
		local at = studio.buttonOf("Ignore 3 problems?")
		repeat at = at.Parent until at.ClassName == "TextButton"
		at.Activated.fire()
		equal(studio.sees("Ignore 3 problems?"), false)
		equal(studio.writes, 0)
		equal(studio.sees("3 ignored"), false)
		studio.find("S3, line")
		finish(studio)
	end)
	test("undo and redo", "ignoring, turning a check off and removing a saved search can be taken back at once", function()
		local files = {}
		local studio = start({ files = files }, onlyScript(LOOP))
		check(studio)
		for _, press in { "Ignore", "Turn this check off" } do
			studio.press(press)
			studio.find("Nothing found")
			studio.press("Undo")
			studio.find("ServerScriptService.Main, line 1")
			equal(studio.sees("ignored"), false)
		end
		studio.press("Bug 1")
		studio.press("Save this search")
		studio.press("Remove this saved search")
		equal(studio.sees("Your saved searches"), false)
		studio.press("Undo")
		studio.find("Your saved searches")
		studio = start({ files = files }, onlyScript(LOOP))
		check(studio)
		studio.find("ServerScriptService.Main, line 1")
		studio.find("Your saved searches")
		finish(studio)
	end)
	test("user interface", "messages stay until they are closed or something new happens", function()
		local studio = start(nil, onlyScript("print(1)"))
		studio.setRunning(true)
		check(studio)
		studio.wait(120)
		studio.find("Stop the playtest first")
		studio.press("×")
		equal(studio.sees("Stop the playtest first"), false)
		check(studio)
		studio.setRunning(false)
		check(studio)
		equal(studio.sees("Stop the playtest first"), false)
		finish(studio)
	end)
	test("concurrency", "an update of the list doesn't wipe the answer to a click", function()
		local studio = start(nil, function(studio, s)
			onlyScript(PETS)(studio, s)
			studio.other = studio.new("Script", "Other", s.ServerScriptService, { Source = "print(1)" })
		end)
		check(studio)
		applyFix(studio)
		studio.type(studio.other, LOOP)
		studio.wait(8)
		studio.find("ServerScriptService.Other, line 1")
		studio.find("Fixed. Playtest it")
		finish(studio)
	end)
	test("failure recovery", "Try again checks again", function()
		local studio = start(nil, onlyScript(LOOP))
		studio.programRuns = false
		check(studio)
		studio.programRuns = true
		studio.press("Try again")
		studio.find("ServerScriptService.Main, line 1")
		equal(studio.sees("isn't running"), false)
		finish(studio)
	end)
	test("user interface", "a check shows how far it is, and nothing moves afterwards or when animations are off", function()
		for _, animated in { true, false } do
			local studio = start(nil, function(studio, s)
				for index = 1, 10 do studio.new("Script", "Big" .. index, s.ServerScriptService, { Source = string.rep("-- text\n", 40000) }) end
			end)
			if not animated then
				studio.press("Settings")
				studio.press("Animations")
			end
			studio.latency = 1
			studio.press("Check my game", nil, 0)
			local most = 0
			for _ = 1, 400 do
				studio.wait(0.05)
				most = math.max(most, studio.moving)
				if studio.sees("scripts sent") and not studio.sees(" 0 of 10") then break end
			end
			studio.find("of 10 scripts sent")
			local bar
			for _, object in studio.widget:GetDescendants() do
				if object.ClassName == "Frame" and object.ClipsDescendants then bar = object:FindFirstChildOfClass("Frame") end
			end
			assert(bar.Size[1] > 0 and bar.Size[1] <= 1, bar.Size[1])
			studio.wait(60)
			equal(studio.sees("scripts sent"), false)
			equal(studio.moving, 0)
			if not animated then equal(most, 0) end
			finish(studio)
		end
	end)
	test("user interface", "a filtered page says so, and one click shows everything", function()
		local studio = startSample()
		equal(studio.sees("Showing "), false)
		studio.press("Hackable 1")
		studio.fill(searchBox(studio), "shop")
		studio.find("Showing 1 of 10")
		studio.press("Show everything")
		equal({ studio.sees("Showing "), searchBox(studio).Text }, { false, "" })
		studio.press("More filters")
		studio.press("Only what is selected")
		studio.find("Showing 0 of 10")
		studio.press("Show everything")
		equal(isOn(studio, "Only what is selected"), false)
		studio.find("This script is broken")
		studio.fill(searchBox(studio), "shop")
		studio.press("×")
		equal(searchBox(studio).Text, "")
		finish(studio)
	end)
	test("persistence", "more filters stay open after a restart", function()
		local files = {}
		local studio = startSample({ files = files })
		equal(studio.sees("Security"), false)
		studio.press("More filters")
		startSample({ files = files }).find("Security")
		studio.press("Fewer filters")
		equal(startSample({ files = files }).sees("Security"), false)
	end)
	test("compatibility", "settings of the version before keep working, and that version can read ours", function()
		local files = { ChatRuleChecker_Settings = '{"watch":false,"models":true,"playtest":true}' }
		local studio = startSample({ files = files })
		studio.press("Settings")
		equal({ isOn(studio, "Check again by itself"), isOn(studio, "Explain buttons") }, { false, true })
		studio.press("Large")
		local saved = Json.decode(files.ChatRuleChecker_Settings)
		equal({ saved.watch, saved.models, saved.playtest, saved.textSize }, { false, true, true, "Large" })
		finish(studio)
	end)
	test("lifecycle", "opening every page many times builds each only once", function()
		local studio = startSample()
		local function visit() for _, page in { "Settings", "Help", "Problems" } do studio.press(page, nil, 0.1) end end
		visit()
		local before = { #studio.widget:GetDescendants(), studio.connections }
		for _ = 1, 30 do visit() end
		equal({ #studio.widget:GetDescendants(), studio.connections }, before)
		finish(studio)
	end)

	-- Which script, which text, which window ----------------------------------------------------------------------------------------------

	-- Asks the program directly, without the plugin.
	local function askProgram(path: string, body: any): (number, any)
		local status, answer = coroutine.yield(path, Json.encode(body))
		return status, Json.decode(answer)
	end
	local function snapshot(studio: any): any
		local status, answer = askProgram("/snapshot", { check = studio.modules.session.check })
		equal(status, 200)
		return answer
	end
	-- Keeps the requests of this kind, as the plugin sends them.
	local function keepRequests(studio: any, wanted: string): { any }
		local kept: { any } = {}
		studio.answer = function(path, status, body, asked)
			if path == wanted then table.insert(kept, Json.decode(asked)) end
			return status, body
		end
		return kept
	end
	-- What the program should know, straight from the game.
	local function equalToGame(studio: any, what: string)
		local session = studio.modules.session
		local wanted: { any } = {}
		local seen = {}
		local function add(object: any): number
			local id = assert(session.idOf[object], object.Name .. " has no number")
			if not seen[id] then
				seen[id] = true
				local isRunning = object.ClassName == "Script" or object.ClassName == "LocalScript"
				local tags = object:GetTags()
				table.sort(tags)
				local entry = {
					id = id, name = object.Name, class = object.ClassName,
					parent = if object.Parent ~= studio.game then add(object.Parent) else nil,
					run = if isRunning then object.RunContext.Name else nil,
					enabled = if isRunning then object.Enabled else nil,
					value = if object.ClassName == "ObjectValue" and object.Value and object.Value:IsDescendantOf(studio.game) then add(object.Value) else nil,
					tags = if #tags > 0 then tags else nil,
					attributes = if next(object:GetAttributes()) then object:GetAttributes() else nil,
				}
				if object:IsA("LuaSourceContainer") then
					entry.path = studio.modules.Paths.of(object);
					(entry :: any).text = session.known[id].text
				end
				table.insert(wanted, entry)
			end
			return id
		end
		for _, object in studio.game:GetDescendants() do
			if object:IsA("LuaSourceContainer") or object.ClassName == "RemoteEvent" or object.ClassName == "ObjectValue" then add(object) end
		end
		local known = snapshot(studio)
		local got = table.move(known.objects, 1, #known.objects, #known.scripts + 1, known.scripts)
		local function byId(a, b) return a.id < b.id end
		table.sort(got, byId)
		table.sort(wanted, byId)
		equal(got, wanted, what)
	end

	-- Two scripts with the same name in the same folder, with the same problem.
	local function twins(studio: any, s: any)
		studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
		local folder = studio.new("Folder", "Doors", s.ServerScriptService)
		studio.first = studio.new("Script", "Main", folder, { Source = LOOP })
		studio.second = studio.new("Script", "Main", folder, { Source = LOOP })
	end
	local FIRST, SECOND = "ServerScriptService.Doors.Main, line 1", "ServerScriptService.Doors.Main, line 1 (number 2 with this name)"

	test("regression", "of two scripts with one name, ignoring one leaves the other, also after a restart", function()
		for _, ignored in { FIRST, SECOND } do
			local studio = start(nil, twins)
			check(studio)
			studio.find("2 problems")
			studio.press("Ignore", ignored)
			local function onlyOther(where: any)
				where.find("1 problem")
				local session = where.modules.session
				local settings = 0
				for _, finding in session.findings do
					if finding.target == (if ignored == FIRST then where.second else where.first) then
						equal(where.sees(where.modules.Report.placeText(finding)), true)
						settings += 1
					end
				end
				equal(settings, 1)
			end
			onlyOther(studio)
			check(studio)
			onlyOther(studio)
			finish(studio)
			local again = start({ files = studio.files }, twins)
			check(again)
			onlyOther(again)
			finish(again)
		end
	end)
	test("regression", "of two scripts with one name, the right one opens and is fixed", function()
		local studio = start(nil, twins)
		check(studio)
		studio.press(SECOND)
		equal(studio.services.StudioService.ActiveScript, studio.second)
		studio.press("Fix it", SECOND)
		studio.press("Apply this fix")
		equal({ studio.first.Source, studio.second.Source ~= LOOP }, { LOOP, true })
		studio.find(FIRST)
		equal(studio.sees("number 2"), false)
		-- The first one goes. What is left keeps its number, so nothing that was ignored comes to mean another script.
		studio.press("Undo last fix")
		studio.first:Destroy()
		studio.wait(10)
		studio.find(SECOND)
		finish(studio)
	end)
	test("regression", "scripts with one name that arrive together are numbered in the order of the game", function()
		local studio = start(nil, onlyScript("print(1)"))
		check(studio)
		local session = studio.modules.session
		for round = 1, 5 do
			-- Between other new things, and one of them deeper than the others.
			local folder = studio.new("Folder", "Round" .. round)
			local made = {}
			for index = 1, 8 do
				made[index] = studio.new("Script", "Main", studio.new("Folder", "Same", folder), { Source = LOOP })
				studio.new("Script", "Other" .. index, folder, { Source = "print(1)" })
			end
			-- Studio goes through a set of things in any order, and this one from the first to the last. So it gets the last first.
			local function updateBackwards()
				local changed = {}
				for index = #made, 1, -1 do changed[made[index]] = true end
				studio.globals.task.spawn(session.update, session, changed)
				studio.wait(6)
			end
			folder.Parent = studio.services.ServerScriptService
			updateBackwards()
			local function areInOrder(what: string)
				for index, script in made do equal(session.known[session.idOf[script]].twin, index, `round {round}, {what}`) end
			end
			areInOrder("new")
			-- Every one of them has another path now.
			folder.Name = "Renamed" .. round
			updateBackwards()
			areInOrder("in a renamed folder")
			folder:Destroy()
			studio.wait(6)
		end
		finish(studio)
	end)
	test("regression", "of two scripts with one name, a new problem in the second is shown at the second", function()
		local studio = start(nil, function(studio, s)
			twins(studio, s)
			studio.first.Source, studio.second.Source = "print(1)", "print(1)"
		end)
		check(studio)
		studio.type(studio.second, LOOP)
		studio.wait(10)
		studio.find("NEW: " .. SECOND)
		equal(studio.modules.session.findings[1].target, studio.second)
		finish(studio)
	end)
	test("edge case", "a problem that goes through two scripts with one name shows which is which", function()
		local studio = start(nil, function(studio, s)
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			local folder = studio.new("Folder", "Shop", s.ServerStorage)
			studio.new("ModuleScript", "Bank", folder, { Source = "return {}" })
			studio.new("Script", "Shop", s.ServerScriptService, { Source = "local Money = require(game.ServerStorage.Shop.Money)\nscript.Buy.OnServerEvent:Connect(function(player, amount)\n\tMoney.give(player, amount)\nend)" })
			studio.new("ModuleScript", "Bank", folder, { Source = "return {}" })
			studio.bank = studio.new("ModuleScript", "Money", folder, { Source = "local Bank = {}\nfunction Bank.give(player, n)\n\tplayer.leaderstats.Cash.Value += n\nend\nreturn Bank" })
		end)
		check(studio)
		studio.find("then ServerStorage.Shop.Money, line 3")
		studio.bank.Name = "Bank"
		studio.script = studio.services.ServerScriptService:FindFirstChild("Shop")
		studio.type(studio.script, string.gsub(studio.script.Source, "Shop.Money", "Shop.Bank"))
		studio.wait(10)
		-- Which of the three is meant can't be known. If the program follows the call into one, it says into which.
		for _, finding in studio.modules.session.findings do
			for _, step in finding.path or {} do
				equal(step.where, studio.modules.Paths.of(step.target))
				equal(step.twin, if step.target == studio.bank then 3 else 1)
			end
		end
		finish(studio)
	end)
	test("persistence", "a script that is deleted and comes back with Undo is still the same one", function()
		local studio = start(nil, twins)
		check(studio)
		local id = studio.modules.session.idOf[studio.second]
		studio.press("Ignore", SECOND)
		studio.services.ChangeHistoryService:SetWaypoint("before")
		studio.second.Parent = nil
		studio.services.ChangeHistoryService:SetWaypoint("deleted")
		studio.wait(10)
		studio.undo()
		studio.wait(10)
		equal(studio.modules.session.idOf[studio.second], id)
		equal(studio.modules.session.known[id].target, studio.second)
		studio.find("1 problem")
		check(studio)
		equal(studio.modules.session.idOf[studio.second], id, "after another check")
		studio.find("1 problem")
		finish(studio)
	end)
	test("memory", "things that left the game are forgotten in the end", function()
		local studio = start(nil, onlyScript(LOOP))
		check(studio)
		for _ = 1, 8 do
			local made = {}
			for index = 1, 200 do made[index] = studio.new("Script", "Gone", studio.services.ServerStorage, { Source = "print(1)" }) end
			studio.wait(6)
			for _, one in made do one:Destroy() end
			studio.wait(6)
		end
		local count = 0
		for _ in studio.modules.session.idOf do count += 1 end
		assert(count < 1100, `it still knows {count} things`)
		equal(#snapshot(studio).scripts, 1)
		finish(studio)
	end)

	test("performance", "a renamed folder is one small message, without the texts in it", function()
		local folder
		local studio = start(nil, function(studio, s)
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			folder = studio.new("Folder", "Old", s.ServerScriptService)
			for index = 1, 200 do studio.new("Script", "S" .. index, folder, { Source = LOOP }) end
		end)
		check(studio)
		local sent = keepRequests(studio, "/scripts")
		folder.Name = "New"
		studio.wait(10)
		studio.find("ServerScriptService.New.S1, line 1")
		equal({ #sent, #sent[1].scripts, #sent[1].objects, sent[1].objects[1].name }, { 1, 0, 1, "New" })
		-- A script with a new name keeps its text too, and a new text is the only one that is sent.
		local one = folder:GetChildren()[7]
		one.Name = "Seven"
		studio.wait(10)
		equal({ #sent, #sent[2].scripts, sent[2].scripts[1].name, sent[2].scripts[1].source == nil }, { 2, 1, "Seven", true })
		studio.type(one, "print(1)")
		studio.wait(10)
		equal({ #sent, #sent[3].scripts, sent[3].scripts[1].source }, { 3, 1, "print(1)" })
		finish(studio)
	end)
	test("integration", "the program knows the kind, the switch, the tags and what points where", function()
		local studio = start(nil, function(studio, s)
			local new = studio.new
			new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			local door = new("Model", "Door", s.Workspace)
			door:AddTag("Lava")
			door:AddTag("Door")
			door:SetAttribute("Price", 5)
			door:SetAttribute("Broken", 0 / 0 * 0 ~= 0)
			studio.script = new("Script", "Main", door, { Source = "print(1)", Enabled = false, RunContext = studio.globals.Enum.RunContext.Client })
			new("RemoteEvent", "Open", s.ReplicatedStorage)
			-- They point to each other, and one to something that is not in the game any more.
			local one, two = new("ObjectValue", "One", door), new("ObjectValue", "Two", s.ReplicatedStorage)
			one.Value, two.Value = two, one
			new("ObjectValue", "Lost", door).Value = new("Part", "Part")
			new("ObjectValue", "Empty", door)
		end)
		check(studio)
		equalToGame(studio, "after the check")
		local script = snapshot(studio).scripts[1]
		equal({ script.run, script.enabled, script.path }, { "Client", false, "Workspace.Door.Main" })
		studio.script.Enabled = true
		studio.script.Parent:SetAttribute("Price", 6)
		studio.script.Parent:AddTag("Third")
		studio.wait(10)
		equalToGame(studio, "after a change")
		-- What can't be sent or is too long is left out.
		studio.script:SetAttribute("Endless", math.huge)
		studio.script:SetAttribute("Long", string.rep("x", 201))
		studio.wait(10)
		equal(snapshot(studio).scripts[1].attributes, nil)
		finish(studio)
	end)
	test("accuracy", "the same text is judged by where it runs, also after that changed", function()
		local GIVE = "script.Buy.OnServerEvent:Connect(function(player, amount)\n\tplayer.leaderstats.Cash.Value += amount\nend)"
		local studio = start(nil, onlyScript(GIVE))
		check(studio)
		local function rules(): string
			local all = {}
			for _, finding in studio.modules.session.findings do table.insert(all, finding.rule) end
			return table.concat(all, " ")
		end
		equal(rules(), "client-amount")
		studio.script.RunContext = studio.globals.Enum.RunContext.Client
		studio.wait(10)
		equal(rules(), "client-stats", "RunContext Client")
		studio.script.RunContext = studio.globals.Enum.RunContext.Server
		studio.script.Enabled = false
		studio.wait(10)
		equal(rules(), "client-amount", "RunContext Server")
		studio.find("This script is switched off")
		studio.script.Enabled = true
		studio.wait(10)
		equal(studio.sees("This script is switched off"), false)
		finish(studio)
	end)
	test("randomized", "after random changes to the tree, the program knows the game as it is", function()
		for seed = FIRST_SEED, FIRST_SEED + 5 do
			local random = Random.new(seed)
			local studio = start(nil, function(studio, s)
				studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
				studio.new("Script", "A", s.ServerScriptService, { Source = LOOP })
			end)
			check(studio)
			local s, new = studio.services, studio.new
			local CLASSES = { "Folder", "Script", "LocalScript", "ModuleScript", "RemoteEvent", "ObjectValue" }
			local function pick(): any
				local all = { s.ServerScriptService, s.ReplicatedStorage, s.Workspace }
				for _, service in table.clone(all) do
					for _, object in service:GetDescendants() do
						if object.ClassName ~= "SpawnLocation" then table.insert(all, object) end
					end
				end
				return all[random:NextInteger(1, #all)]
			end
			local lastName = 0
			for round = 1, 60 do
				local one, other, action = pick(), pick(), random:NextInteger(1, 10)
				local isService = one.Parent == studio.game
				if action <= 4 then
					-- Few names, so that many are the same.
					local class = CLASSES[random:NextInteger(1, #CLASSES)]
					local made = new(class, string.sub("ABC", random:NextInteger(1, 3), -1), one)
					if made:IsA("LuaSourceContainer") then studio.setSource(made, if random:NextInteger(1, 2) == 1 then LOOP else "print(1)") end
				elseif action == 5 and not isService then
					lastName = lastName % 3 + 1
					one.Name = ({ "A", " ", "caf\u{e9}" })[lastName]
				elseif action == 6 and not isService and other ~= one and not other:IsDescendantOf(one) then
					one.Parent = other
				elseif action == 7 and not isService then
					one:Destroy()
				elseif action == 8 then
					one:AddTag("T" .. round)
				elseif action == 9 and one.ClassName == "ObjectValue" then
					one.Value = other
				elseif action == 10 and one:IsA("LuaSourceContainer") then
					studio.type(one, if random:NextInteger(1, 2) == 1 then LOOP else PETS)
				end
				if random:NextInteger(1, 25) == 1 then studio.restartProgram() end
				if random:NextInteger(1, 4) == 1 then studio.wait(random:NextNumber() * 5) end
				if round % 20 == 0 then
					studio.wait(12)
					equalToGame(studio, `seed {seed}, round {round}`)
					-- Each problem names the script that it is in.
					for _, finding in studio.modules.session.findings do
						if finding.item then
							equal(finding.where, studio.modules.Paths.of(finding.target))
							equal(finding.target.Source, finding.item.source)
						end
					end
				end
			end
			finish(studio)
		end
	end)

	-- Answers that come late

	test("concurrency", "a problem in a text that changed during the check never shows at the old line", function()
		local studio = start(nil, onlyScript(LOOP))
		local isTyped = false
		-- The answer to this is about the text from before.
		studio.onRequest = function(path)
			if path == "/check" and not isTyped then
				isTyped = true
				studio.type(studio.script, "print(1)\nprint(2)\n" .. LOOP)
			end
		end
		studio.press("Check my game", nil, 0.5)
		assert(isTyped, "the check is over")
		equal(#studio.modules.session.findings, 0)
		equal(studio.modules.session:isBehind(), true)
		studio.wait(10)
		studio.find("ServerScriptService.Main, line 3")
		equal(#studio.modules.session.findings, 1)
		finish(studio)
	end)
	test("concurrency", "a problem that was there before isn't called new because its answer came late", function()
		local studio = start(nil, onlyScript(LOOP))
		check(studio)
		local isTyped = false
		studio.onRequest = function(path, body)
			-- Not the look at the new script on its own.
			if path == "/check" and Json.decode(body).count == 2 and not isTyped then
				isTyped = true
				studio.type(studio.script, "print(1)\n" .. LOOP)
			end
		end
		studio.new("Script", "Other", studio.services.ServerScriptService, { Source = PETS })
		studio.wait(15)
		assert(isTyped)
		studio.find("NEW: ServerScriptService.Other")
		studio.find("ServerScriptService.Main, line 2")
		equal(studio.sees("NEW: ServerScriptService.Main"), false)
		finish(studio)
	end)
	test("concurrency", "a step in another script that changed during the check counts too", function()
		local bank
		local studio = start(nil, function(studio, s)
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			studio.new("Script", "Shop", s.ServerScriptService, { Source = "local Bank = require(game.ServerStorage.Bank)\nscript.Buy.OnServerEvent:Connect(function(player, amount)\n\tBank.give(player, amount)\nend)" })
			bank = studio.new("ModuleScript", "Bank", s.ServerStorage, { Source = "local Bank = {}\nfunction Bank.give(player, n)\n\tplayer.leaderstats.Cash.Value += n\nend\nreturn Bank" })
		end)
		studio.onRequest = function(path)
			if path == "/check" then
				studio.onRequest = nil
				studio.type(bank, "-- mine\n" .. bank.Source)
			end
		end
		studio.press("Check my game", nil, 0.5)
		equal(#studio.modules.session.findings, 0)
		studio.wait(10)
		studio.find("then ServerStorage.Bank, line 4")
		finish(studio)
	end)
	test("concurrency", "answers that arrive in the wrong order are not taken for new ones", function()
		local studio = start(nil, onlyScript(LOOP))
		local first: string? = nil
		local isSwapped = false
		studio.answer = function(path, status, body)
			if path == "/check" and not first then
				first = body
			elseif path == "/check" and not isSwapped then
				isSwapped = true
				return status, first
			end
			return status, body
		end
		check(studio)
		studio.type(studio.script, "print(1)\n" .. LOOP)
		studio.wait(10)
		assert(isSwapped)
		studio.find("ServerScriptService.Main, line 2")
		equal(studio.sees("ServerScriptService.Main, line 1"), false)
		-- If it goes on like that, the list from before stays, with a message.
		studio.answer = function(path, status, body) return status, if path == "/check" then first else body end
		studio.type(studio.script, "print(1)\nprint(2)\n" .. LOOP)
		studio.wait(10)
		studio.find("lost track of each other")
		studio.find("ServerScriptService.Main, line 2")
		studio.answer = nil
		studio.wait(20)
		studio.find("ServerScriptService.Main, line 3")
		finish(studio)
	end)
	test("failure recovery", "a change that was only half sent when the program went away is complete afterwards", function()
		local studio = start(nil, many(5, LOOP))
		check(studio)
		local isCut = false
		-- The new name arrives, but the plugin never hears that, and then the name is as before.
		studio.answer = function(path, status, body, asked)
			if path == "/scripts" and not isCut and string.find(asked, "Gone", 1, true) then
				isCut = true
				studio.scripts[1].Name = "S1"
				return 500, '{"error":"cable"}'
			end
			return status, body
		end
		studio.scripts[1].Name = "Gone"
		studio.scripts[2]:Destroy()
		studio.wait(20)
		assert(isCut)
		equalToGame(studio, "afterwards")
		studio.find("ServerScriptService.S1, line 1")
		finish(studio)
	end)

	test("failure recovery", "waiting in vain for the program doesn't put off the next look", function()
		local studio = start(nil, onlyScript(LOOP))
		check(studio)
		-- On Windows it can take two seconds until a connection fails.
		studio.programRuns, studio.latency = false, 2
		studio.type(studio.script, "print(1)\n" .. LOOP)
		studio.wait(6)
		studio.find("The checker program isn't running")
		studio.programRuns, studio.latency = true, 0.01
		studio.wait(8)
		studio.find("ServerScriptService.Main, line 2")
		finish(studio)
	end)

	test("failure recovery", "a slow answer that says no doesn't put off the next look", function()
		local studio = start(nil, onlyScript(LOOP))
		check(studio)
		studio.latency = 2
		studio.answer = function() return 500, '{"error":"not now"}' end
		studio.type(studio.script, "print(1)\n" .. LOOP)
		studio.wait(6)
		studio.find("not now")
		studio.answer, studio.latency = nil, 0.01
		studio.wait(8)
		studio.find("ServerScriptService.Main, line 2")
		finish(studio)
	end)

	-- Several windows at once. They all share one checker program, as on a real computer.

	test("concurrency", "two windows with the same names in them never mix their problems", function()
		local files = {}
		local loops = start({ files = files }, many(5, LOOP))
		local pets = start({ files = files }, many(5, PETS))
		local function areApart(what: string)
			for studio, rule in { [loops] = "freezing-loop", [pets] = "unfiltered-text" } :: { [any]: string } do
				assert(#studio.modules.session.findings > 0, what)
				for _, finding in studio.modules.session.findings do
					equal(finding.rule, rule, what)
					assert(finding.target:IsDescendantOf(studio.game), what)
				end
			end
		end
		check(loops)
		check(pets)
		areApart("after a check in each")
		for index = 1, 3 do
			loops.type(loops.scripts[index], "print(1)\n" .. LOOP)
			pets.type(pets.scripts[index], "print(1)\n" .. PETS)
			loops.wait(1)
			pets.wait(4)
			loops.wait(4)
			areApart("while typing in both")
		end
		loops.find("ServerScriptService.S1, line 2")
		pets.find("ServerScriptService.S1, line 3")
		pets.press("Fix all 5")
		pets.press("Apply 5 fixes")
		equal(#pets.modules.session.findings, 0)
		equal(#loops.modules.session.findings, 5)
		equalToGame(loops, "first window")
		equalToGame(pets, "second window")
		finish(loops)
		finish(pets)
	end)
	test("concurrency", "a window that checks again and again leaves the other windows alone", function()
		local quiet, busy = start(nil, onlyScript(LOOP)), start(nil, onlyScript(PETS))
		check(quiet)
		for _ = 1, 12 do check(busy) end
		quiet.requests = {}
		quiet.type(quiet.script, "print(1)\n" .. LOOP)
		quiet.wait(10)
		quiet.find("ServerScriptService.Main, line 2")
		equal(quiet.requests, { "/scripts", "/check" }, "it had to start again")
		finish(quiet)
		finish(busy)
	end)
	-- Two windows and a playtest in each, at the same time. `between` runs while both play.
	local function playBoth(first: any, second: any, between: (any, any) -> ())
		local games = {}
		for index, edit in { first, second } do
			edit.setEditMode(false)
			edit.wait(2)
			games[index] = start({ running = true, files = edit.files, process = edit.process, startsAt = edit.now() }, function(studio, s)
				studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			end)
		end
		between(games[1], games[2])
		for _, game in games do
			game.wait(3)
			finish(game)
			game.unloading.fire()
		end
		for _, edit in { first, second } do
			edit.setEditMode(true)
			edit.wait(10)
		end
	end
	local function failBoth(first: any, second: any)
		first.scriptFails("ServerScriptService.Main:1: error of the first")
		second.scriptFails("ServerScriptService.Main:1: error of the second")
	end
	test("concurrency", "playtests in two windows at once each tell their own window", function()
		local files = {}
		local first, second = start({ files = files }, onlyScript("print(1)")), start({ files = files }, onlyScript("print(1)"))
		check(first)
		check(second)
		playBoth(first, second, failBoth)
		first.find("error of the first")
		second.find("error of the second")
		equal({ first.sees("error of the second"), second.sees("error of the first") }, { false, false })
		finish(first)
		finish(second)
	end)
	test("concurrency", "if a playtest could be from two windows, nobody gets its errors, and that is said", function()
		-- Two processes of Studio never started within 6 ms of each other here, but it can't be ruled out.
		local process = { start = 500, clock = -900 }
		local first, second = start({ process = process }, onlyScript("print(1)")), start({ process = process }, onlyScript("print(1)"))
		check(first)
		check(second)
		playBoth(first, second, failBoth)
		first.find("could also be from another Studio window")
		for _, studio in { first, second } do
			equal(studio.sees("error of the"), false)
			finish(studio)
		end
	end)
	test("accuracy", "an error of a script that shares its name says so", function()
		local edit = start(nil, twins)
		check(edit)
		play(edit, function(studio) studio.scriptFails("ServerScriptService.Doors.Main:1: oh no") end)
		edit.find("oh no\n2 scripts have this name", FIRST)
		finish(edit)
	end)

	-- Old and new versions

	test("compatibility", "a program that is older than the plugin is named as the old one", function()
		local studio = start(nil, onlyScript(LOOP))
		-- What the program with protocol 3 answers.
		studio.answer = function() return 400, '{"error":"The plugin and the checker program don\'t fit together. Download both again."}' end
		check(studio)
		studio.find("The checker program is older than this plugin. Open the newest ChatRuleChecker")
		finish(studio)
	end)
	test("compatibility", "a plugin that is older than the program is told to restart Studio", function()
		local status, answer = askProgram("/start", { protocol = 2 })
		equal(status, 400)
		local studio = start(nil, onlyScript(LOOP))
		studio.answer = function() return status, Json.encode(answer) end
		check(studio)
		studio.find("This plugin is older than the checker program. Close Studio and open it again")
		finish(studio)
	end)
end
