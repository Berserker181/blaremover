-- Added after the plugin by tests/run-all.mjs.
-- Finds something on screen. With `after`, it must come after that other text.
local function find(text: string, after: string?): any
	local ready = after == nil
	for _, object in widget:GetDescendants() do
		if not ready then
			ready = object.Text ~= nil and string.find(object.Text, after, 1, true) ~= nil
			continue
		end
		if object.Text and string.find(object.Text, text, 1, true) and object.Visible ~= false then return object end
	end
	error(`not on screen: {text}. The status is: {status.Text}`, 0)
end
local function missing(text: string) assert(not pcall(find, text), "should not be on screen: " .. text) end

toolbarButton.Click.fire()
assert(widget.Enabled, "toolbar button should open the window")
running = true
find("Check my game").Activated.fire()
find("Stop the playtest first")
running = false
for _ = 1, 2 do -- Checking twice must not double the results.
	find("Check my game").Activated.fire()
	find("Checked 8 scripts. 2 to fix, 1 hackable, 2 with hidden code, 1 likely to cause bugs, 3 to check, 1 to change by February 2027. 1 script couldn't be read.")
	find("Player text is shown without a filter")
	find("The game uses the old chat system")
	find("Players can type here")
	find("ServerScriptService.Shop, line 2") -- The mistake is only visible by following the call into Bank.
	find("Workspace.Tree.(blank name), line 1")
	find("ServerScriptService.Locked")
	find("Fix this (1)")
	find("This script is broken")
	find("Expected 'end'", "ServerScriptService.Half")
end
find("ServerScriptService.PetNames, line 2").Activated.fire()
assert(opened == "PetNames:2", "should open the script at line 2, got " .. tostring(opened))
-- The way through other scripts is on screen, and every step can be opened.
find("player.leaderstats.Cash.Value += n", "ServerScriptService.Shop, line 2")
find("then ServerStorage.Bank, line 3", "ServerScriptService.Shop, line 2").Activated.fire()
assert(opened == "Bank:3", "should open the next script on the way, got " .. tostring(opened))
find("StarterGui.PetMenu.NameBox").Activated.fire()
assert(selected and selected.Name == "NameBox", "should select the text box")
find("Copy report").Activated.fire()
find("FIX THIS: Player text is shown without a filter")
find("Ask your AI").Activated.fire()
find("Explain the cause before changing anything")
assert(writes == 0, "the plugin changed the game")

-- Ignoring: it stays hidden after checking again, and can come back.
find("Workspace.Tree.(blank name), line 1")
find("require(1234567890)") -- The line of code is shown, so nobody has to open the script to judge it.
missing("ignored")
find("Ignore", "Workspace.Tree.(blank name), line 1").Activated.fire()
missing("Workspace.Tree.(blank name), line 1")
find("1 ignored")
find("Check my game").Activated.fire()
missing("Workspace.Tree.(blank name), line 1")
find("Player text is shown without a filter")
find("1 ignored").Activated.fire()
find("Workspace.Tree.(blank name), line 1")
missing("ignored")
assert(writes == 0, "ignoring changed the game")

-- Fixing: nothing changes until the person agrees, and it can be undone.
local pets = services.ServerScriptService:GetChildren()[1]
local original = pets.Source
missing("Undo last fix")
find("Fix it").Activated.fire()
find("ChatRules_filter(player, petName")
assert(pets.Source == original, "changed the script before the person agreed")
find("Cancel").Activated.fire()
missing("Apply this fix")
find("Fix it").Activated.fire()
find("Apply this fix").Activated.fire()
assert(string.find(pets.Source, "FilterStringAsync", 1, true), "the fix was not applied")
missing("Player text is shown without a filter")
find("Workspace.Tree.(blank name), line 1") -- Other results stay on screen.
find("Undo last fix").Activated.fire()
assert(pets.Source == original, "undo did not restore the script")
find("Player text is shown without a filter")
missing("Undo last fix")

-- If the person edits the script after a fix, undo must not throw their work away.
find("Fix it").Activated.fire()
find("Apply this fix").Activated.fire()
pets._set("Source", pets.Source .. "\n-- my own edit")
find("Undo last fix").Activated.fire()
assert(string.find(pets.Source, "my own edit", 1, true), "undo threw away the person's own edit")

-- If the script changed after the check, the old fix must not be used.
pets._set("Source", original)
find("Check my game").Activated.fire()
find("Fix it").Activated.fire()
pets._set("Source", "-- changed\n" .. original)
find("Apply this fix").Activated.fire()
assert(pets.Source == "-- changed\n" .. original, "used a fix made for older code")
find("changed since")

-- The checker program can stop at any time.
local before = requests
find("Check my game").Activated.fire()
programRuns = false
find("Fix it").Activated.fire()
find("Apply this fix").Activated.fire()
find("The checker program isn't running")
find("Check my game").Activated.fire()
find("Open ChatRuleChecker, the program you downloaded")
missing("Player text is shown without a filter")
programRuns = true
find("Check my game").Activated.fire()
find("Player text is shown without a filter")
assert(requests - before == 3 + 1 + 1 + 3, "expected three requests for a check, got " .. requests - before)

-- Only names that are known to be trouble are pointed out.
assert(isAdminTool("Adonis_Loader") and isAdminTool("Kohl's Admin Infinite") and isAdminTool("HD Admin"), "missed an admin tool")
assert(not isAdminTool("AdminDoor") and not isAdminTool("Shop"), "wrong admin tool")
assert(isSuspiciousName("   ") and isSuspiciousName("") and isSuspiciousName("Vaccine") and isSuspiciousName("Anti-Lag"), "missed a name")
assert(not isSuspiciousName("Main") and not isSuspiciousName("SpreadShot"), "wrong name")
print("plugin run passed")
