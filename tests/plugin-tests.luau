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
		studio.find("Checked 8 scripts. 2 to fix, 1 hackable, 2 with hidden code, 1 likely to cause bugs, 3 to check, 1 to change by February 2027. 1 script couldn't be read.")
		studio.find("Player text is shown without a filter")
		studio.find("The game uses the old chat system")
		studio.find("Players can type here")
		studio.find("ServerScriptService.Shop, line 2") -- Only visible by following the call into Bank.
		studio.find("Workspace.Tree.(blank name), line 1")
		studio.find("ServerScriptService.Locked")
		studio.find("Expected 'end'", "ServerScriptService.Half")
		equal(studio.writes, 0, "changes to the game")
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
			if object.ClassName == "TextButton" and object.Text == "StarterGui.Name" then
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
		local found, world = studio.modules.Scanner.empty(), studio.modules.Objects.world()
		studio.modules.Scanner.look(studio.services.Workspace:GetDescendants(), found, world, function() end)
		local rules = {}
		for _, item in found.items do table.insert(rules, item.rule) end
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
		studio.openAll()
		studio.find("Workspace.Tree.(blank name), line 1")
		equal(studio.sees("ignored."), false)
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
		studio.press("☑ Check again by itself")
		studio.find("☐ Check again by itself")
		studio = start({ files = files }, onlyScript("print(1)"))
		studio.press("Settings")
		studio.find("☐ Check again by itself")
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
		studio.press("▼ Players can type here")
		equal(studio.sees("StarterGui.PetMenu.NameBox"), false)
		check(studio)
		equal(studio.sees("StarterGui.PetMenu.NameBox"), false)
		studio.press("▶ Players can type here")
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
		studio.theme = "Light"
		studio.themeChanged.fire()
		for _, object in studio.widget:GetDescendants() do
			for _, name in { "TextColor3", "BackgroundColor3" } do
				local ok, color = pcall(function() return object[name] end)
				if ok and type(color) == "table" and color.theme then equal(color.theme, "Light", object.ClassName) end
			end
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
	test("integration", "the warnings can be switched off", function()
		local studio = start()
		studio.press("Settings")
		studio.press("☑ Warn me when a model")
		addModel(studio, BACKDOOR)
		equal(studio.sees("may not be safe"), false)
		equal(studio.requests, {})
	end)

	-- Playtests -------------------------------------------------------------------------------------------------

	-- Plays the game that is open in `edit`, in a second Studio that shares the checker program.
	local function play(edit: any, run: (any) -> ())
		edit.setEditMode(false)
		edit.wait(2)
		local game = start({ running = true, files = edit.files }, function(studio, s)
			studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
		end)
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
	test("end to end", "a playtest before the first check starts the check by itself", function()
		local edit = start(nil, onlyScript("print(1)"))
		play(edit, function(studio)
			studio.services.ScriptContext.Error.fire("ServerScriptService.Main:1: oops", "", nil)
		end)
		edit.find("oops")
		finish(edit)
	end)
	test("end to end", "players who appear far from a spawn, or fall, are reported", function()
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
		studio.wait(9)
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
		for seed = 1, 4 do
			local random = Random.new(seed)
			local studio = start(nil, function(studio, s)
				for index = 1, 6 do studio.new("Script", "S" .. index, s.ServerScriptService, { Source = PETS }) end
				studio.new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
			end)
			check(studio)
			local s = studio.services
			for _ = 1, 150 do
				local scripts = s.ServerScriptService:GetChildren()
				local one = scripts[random:NextInteger(1, math.max(1, #scripts))]
				local action = random:NextInteger(1, 8)
				if action == 1 then
					studio.new("Script", "New" .. random:NextInteger(1, 5), s.ServerScriptService, { Source = if random:NextInteger(1, 2) == 1 then PETS else LOOP })
				elseif action == 2 and one and #scripts > 2 then
					one:Destroy()
				elseif action == 3 and one then
					studio.type(one, if random:NextInteger(1, 2) == 1 then "print(1)" else PETS)
				elseif action <= 5 then
					if studio.sees("Fix it") then
						studio.press("Fix it", nil, 0.1)
						studio.find("Apply this fix").Activated.fire()
					end
				elseif action == 6 and studio.sees("Undo last fix") then
					studio.press("Undo last fix", nil, 0.1)
				elseif action == 7 and studio.sees("Redo") then
					studio.press("Redo", nil, 0.1)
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
end
