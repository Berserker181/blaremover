-- Starts everything, and connects the window with the checked game.

local ChangeHistoryService = game:GetService("ChangeHistoryService")
local RunService = game:GetService("RunService")
local ScriptEditorService = game:GetService("ScriptEditorService")
local Selection = game:GetService("Selection")

local Cleaner = require("./Cleaner")
local Paths = require("./Paths")
local Playtest = require("./Playtest")
local Program = require("./Program")
local Report = require("./Report")
local Scanner = require("./Scanner")
local Session = require("./Session")
local Settings = require("./Settings")
local Watcher = require("./Watcher")
local Window = require("./Window")

-- build.mjs puts the version from sharp-luau/Cargo.toml here.
local VERSION = "unbuilt"
-- How long to work before Studio gets a turn. Less for what happens while the person does something else.
local SECONDS_PER_STEP, SECONDS_PER_QUIET_STEP = 0.03, 0.005
-- How often to look for what Studio doesn't tell, such as a new name. Looking may take a tenth of the time at most.
local LOOK_EVERY, LOOK_SHARE = 3, 10
-- What makes a model that was just added worth a warning.
local MODEL_LABELS = { ["Hidden code"] = true, ["Hackable"] = true }
local MOST_MODELS = 5

-- A plugin that isn't from the store can only show pictures that come with Studio.
local ICON = "rbxasset://textures/ui/LegacyRbxGui/popup_greenCheckCircle.png"
local toolbar = plugin:CreateToolbar("Chat Rule Checker")
local openButton = toolbar:CreateButton("ChatRuleCheckerOpen", "Find bugs, hackable code, hidden code and chat rule problems", ICON, "Check game")
openButton.ClickableWhenViewportHidden = true

local widget = plugin:CreateDockWidgetPluginGuiAsync(
	"ChatRuleChecker",
	DockWidgetPluginGuiInfo.new(Enum.InitialDockState.Right, false, false, 380, 560, 280, 240)
)
widget.Title = "Chat Rule Checker"

local cleaner = Cleaner.new()
plugin.Unloading:Connect(function()
	cleaner:clean()
end)

-- Games that were never published all have the number 0, so they are told apart by name.
local settingsStore = Settings.new(plugin, if game.GameId ~= 0 then tostring(game.GameId) else "0_" .. Settings.code(game.Name))
local session = Session.new()
local function applyInterpreter()
	session:setInterpreter(if settingsStore:get("evaluate") then string.lower(settingsStore:get("depth")) else "off")
	session:setLooksForNames(settingsStore:get("names"))
end
applyInterpreter()
local window

-- One thing at a time ----------------------------------------------------------

local busy, isQuiet, isWaiting, cancelled = false, false, false, false
local STOPPED = "Stopped."
local check
local lastProblem = "none" -- For the details that somebody can send when asking for help.

-- Runs something that takes a while. An error ends up on screen. Returns false if something else is running.
-- `quiet` is for work that nobody asked for. What the person clicks waits for it, instead of being ignored.
local function run(work: () -> (), quiet: boolean?): boolean
	if busy and isQuiet and not quiet and not isWaiting then
		isWaiting = true
		while busy do
			task.wait()
		end
		isWaiting = false
	end
	if busy then
		return false
	end
	busy, isQuiet, cancelled = true, quiet == true, false
	local ok, problem = pcall(work)
	busy, isQuiet = false, false
	if not quiet then
		window.setBusy(false)
	end
	if not ok then
		lastProblem = tostring(problem)
		if lastProblem == STOPPED then
			window.say(lastProblem, "info")
		elseif string.find(lastProblem, Program.NOT_RUNNING, 1, true) then
			window.say(lastProblem, "error", { text = "Try again", onClick = check })
		else
			window.say(lastProblem, "error")
		end
	end
	return true
end

local function stopIfCancelled()
	if cancelled then
		error(STOPPED, 0)
	end
end

-- Lets Studio breathe between small pieces of work. Returns whether there was a pause.
local function newBreather(seconds: number): () -> boolean
	local started = os.clock()
	return function()
		if os.clock() - started <= seconds then
			return false
		end
		task.wait()
		started = os.clock()
		return true
	end
end

-- What the person wants to see.
local function visible(): ({ any }, number)
	local shown, ignored = {}, 0
	for _, finding in session.findings do
		if settingsStore:isOff(finding.rule) then
			continue
		elseif settingsStore:isIgnored(Report.key(finding)) then
			ignored += 1
		else
			table.insert(shown, finding)
		end
	end
	return shown, ignored
end

-- Shows the list as it is now. `text` is the answer to what the person clicked, and `offer` something to do about it.
-- An update that nobody asked for has only a note, so that it doesn't wipe an answer.
local function show(text: string?, kind: string?, offer: any?, note: string?)
	local shown, ignored = visible()
	local titles, off = {}, {}
	for _, finding in session.findings do
		titles[finding.rule] = finding.title
	end
	for rule in settingsStore.off do
		table.insert(off, { rule = rule, title = titles[rule] or rule })
	end
	table.sort(off, function(one, other)
		return one.rule < other.rule
	end)
	window.show({ shown = shown, ignored = ignored, undo = #session.done, redo = #session.undone, off = off, views = settingsStore.views, scripts = session.scripts, unread = session.unread, note = note, tellsNew = isQuiet })
	if text then
		window.say(text, kind, offer)
	elseif not isQuiet then
		window.hush()
	end
end

-- Checking ---------------------------------------------------------------------

local function scan()
	Window.loadFonts()
	settingsStore:load()
	window.goToTop()
	window.setBusy(true, nil, "Reading...")
	local breathe = newBreather(SECONDS_PER_STEP)
	local ok, problem = pcall(session.scan, session, function(count)
		if breathe() then
			window.setBusy(true, nil, `Reading... {count} scripts so far`)
			stopIfCancelled()
		end
	end, function(sent, all)
		stopIfCancelled()
		window.setBusy(true, sent / math.max(all, 1), `Checking... {sent} of {all} scripts sent`)
	end)
	if not ok then
		error(tostring(problem) .. (if session:isEmpty() then "" else " The results below are from the check before."), 0)
	end
	show()
end

-- In a playtest the scripts are copies, and what is changed in them is gone afterwards.
local function isPlaying(): boolean
	if RunService:IsRunning() then
		window.say("Stop the playtest first, then try again.", "warning")
		return true
	end
	return false
end

function check()
	run(function()
		if not isPlaying() then
			scan()
		end
	end)
end

-- Returns whether it worked.
local function openPlace(place: any): boolean
	local target = place.target
	if not target or (target ~= workspace and not target.Parent) then
		window.say("That item isn't in the game any more. Check again to refresh the list.", "warning")
		return false
	end
	window.hush()
	if target:IsA("LuaSourceContainer") and place.line then
		local options = { HighlightRange = { Start = { Line = place.line, Character = 1 }, End = { Line = place.line, Character = 1 } } }
		local ok, opened, problem = pcall(function()
			return ScriptEditorService:OpenScriptDocumentAsync(target, options)
		end)
		if not ok or not opened then
			window.say("Studio couldn't open that script: " .. tostring(if ok then problem else opened), "error")
			return false
		end
	else
		Selection:Set({ target })
	end
	return true
end

-- Says how it went to move changes back or forward.
local function tellMoved(back: boolean, moved: number, all: number, problem: any)
	local word = if moved == 0 then nil elseif back then "Undone." else "Done again."
	if moved < all then
		local left = all - moved
		show((if word then word .. " " else "") .. `Couldn't change {left} {if left == 1 then "script" else "scripts"} back: edited after the fix, or locked. Your edits are still there.`, "warning")
	else
		show(if problem then `{word} The list below is older. {problem}` else word, if problem then "warning" else "success")
	end
end

local function move(back: boolean)
	run(function()
		if isPlaying() then
			return
		end
		local moved, all, problem
		if back then
			moved, all, problem = session:undo()
		else
			moved, all, problem = session:redo()
		end
		if all == 0 then
			window.say(if back then "There is no fix to undo." else "There is no fix to do again.")
			return
		end
		tellMoved(back, moved, all, problem)
	end)
end

local function fix(findings: { any })
	run(function()
		if isPlaying() then
			return
		end
		local fixed, problem = session:fix(findings, function(done)
			if #findings > 1 then
				window.setBusy(true, done / #findings, `Fixing... {done} of {#findings}`)
				task.wait()
				stopIfCancelled()
			end
		end)
		if problem then
			lastProblem = tostring(problem)
			show(lastProblem .. (if fixed > 0 then ` {fixed} of {#findings} {if fixed == 1 then "is" else "are"} fixed. You can undo that.` else ""), if lastProblem == STOPPED then "info" else "error")
		elseif fixed == 0 then
			show("Nothing was changed: the script may have changed since the check. Check your game again.", "warning")
		else
			show(if #findings == 1 then "Fixed. Playtest it to make sure it works." else `Fixed {fixed} of {#findings}. Playtest your game to make sure it works.`, "success")
		end
	end)
end

-- What somebody who helps needs to know. No code and no names from the game.
local function details(): string
	local answers, problem = pcall(function()
		Program.finish(Program.start())
	end)
	local studio = "unknown"
	pcall(function()
		studio = version()
	end)
	local fixes = 0
	for _, finding in session.findings do
		fixes += if finding.fixable then 1 else 0
	end
	return table.concat({
		`Chat Rule Checker {VERSION}`,
		`Studio {studio}`,
		`Checker program: {if answers then "answers" else "doesn't answer. " .. tostring(problem)}`,
		`Last check: {session.scripts} {if session.scripts == 1 then "script" else "scripts"}, {session.unread} not read, {#session.findings} problems, {fixes} with a fix`,
		`List is up to date: {if session:isBehind() then "no" else "yes"}`,
		`Settings: watch {settingsStore:get("watch")}, models {settingsStore:get("models")}, playtest {settingsStore:get("playtest")}, calculations {session.interpreter}, names {session.looksForNames}`,
		`Last message: {if string.find(lastProblem, "^The checker program") or lastProblem == STOPPED or lastProblem == "none" then lastProblem else "another error"}`,
	}, "\n")
end

local selectionOnly = false
local function applySelection()
	window.setInside(if selectionOnly then Selection:Get() else nil)
end

window = Window.new(widget, cleaner, {
	check = check,
	cancel = function()
		cancelled = true
		window.setBusy(true, nil, "Stopping...")
	end,
	undo = function()
		move(true)
	end,
	redo = function()
		move(false)
	end,
	open = openPlace,
	fix = fix,
	askAI = function(place)
		local source = Scanner.read(place.target)
		if not source then
			window.say("That script can't be read any more. Check your game again.", "warning")
			return nil
		end
		return Report.askAI(source, place.finding, function(step)
			return Scanner.read(step.target)
		end)
	end,
	ignore = function(findings)
		local keys = {}
		for _, finding in findings do
			table.insert(keys, Report.key(finding))
		end
		settingsStore:ignore(keys)
		show(if #keys == 1 then "Ignored." else `Ignored {#keys} problems.`, "success", { text = "Undo", onClick = function()
			settingsStore:stopIgnoring(keys)
			show()
		end })
	end,
	showIgnored = function()
		settingsStore:showIgnored()
		show()
	end,
	select = function(places)
		local objects = {}
		for _, place in places do
			if place.target and (place.target == workspace or place.target.Parent) then
				table.insert(objects, place.target)
			end
		end
		Selection:Set(objects)
		window.say(`Selected {#objects} in the Explorer.`, "success")
	end,
	turnOff = function(rule, title, off)
		settingsStore:turnOff(rule, off)
		show(if off then `"{title}" is turned off. You can turn it on again in Settings.` else `"{title}" is turned on again.`, "success", if off then { text = "Undo", onClick = function()
			settingsStore:turnOff(rule, false)
			show()
		end } else nil)
	end,
	report = function(findings)
		return Report.toText(findings, session.scripts, session.unread)
	end,
	details = details,
	saveView = function(view)
		settingsStore:saveView(view)
		show("Saved. It is under More filters.", "success")
	end,
	removeView = function(name)
		local removed
		for _, view in settingsStore.views do
			removed = if view.name == name then view else removed
		end
		settingsStore:removeView(name)
		show("Removed the saved search.", "success", if removed then { text = "Undo", onClick = function()
			settingsStore:saveView(removed)
			show()
		end } else nil)
	end,
	exportSettings = function()
		return settingsStore:export()
	end,
	importSettings = function(text)
		if settingsStore:import(text) then
			window.applySettings()
			applyInterpreter()
			show("These settings are used now.", "success")
		else
			window.say("These aren't settings of this plugin. Copy the whole text on the other computer, and paste it again.", "error")
		end
	end,
	getSetting = function(name)
		return settingsStore:get(name)
	end,
	setSetting = function(name, value)
		settingsStore:set(name, value)
		applyInterpreter()
	end,
	selectionOnly = function(on)
		selectionOnly = on
		applySelection()
	end,
})
cleaner:listen(Selection.SelectionChanged, function()
	if selectionOnly then
		applySelection()
	end
end)
-- Studio versions without this service just don't offer the filter.
pcall(function()
	local StudioService = game:GetService("StudioService")
	local function look()
		window.setOpenScript(StudioService.ActiveScript)
	end
	cleaner:listen(StudioService:GetPropertyChangedSignal("ActiveScript"), look)
	look()
end)

openButton.Click:Connect(function()
	widget.Enabled = not widget.Enabled
end)
widget:GetPropertyChangedSignal("Enabled"):Connect(function()
	openButton:SetActive(widget.Enabled)
end)
openButton:SetActive(widget.Enabled)

-- Actions can get a key in Studio's shortcut settings.
for id, action in {
	Check = { "Check my game", "Check the whole game with Chat Rule Checker", function()
		widget.Enabled = true
		check()
	end },
	Next = { "Next problem", "Open the next problem that Chat Rule Checker found", function()
		window.step(1)
	end },
	Search = { "Search problems", "Go to the search box of Chat Rule Checker", function()
		widget.Enabled = true
		window.search()
	end },
	Undo = { "Undo last fix", "Take back the last fix of Chat Rule Checker", function()
		move(true)
	end },
	Redo = { "Redo fix", "Do the last undone fix of Chat Rule Checker again", function()
		move(false)
	end },
	Previous = { "Previous problem", "Open the problem before this one", function()
		window.step(-1)
	end },
} do
	local created = plugin:CreatePluginAction("ChatRuleChecker_" .. id, action[1], action[2], ICON, true)
	cleaner:listen(created.Triggered, action[3])
end

-- While the person works ---------------------------------------------------------

-- Takes the warning about a model away again.
local warnings: { [Instance]: () -> () } = {}
-- Looks at a model that was just added, and warns before it can do harm.
local function inspectModel(root: Instance)
	local ok, findings = pcall(Session.inspect, root)
	-- Nobody asked for this check, so without the program it stays quiet.
	if not ok then
		return
	end
	local reasons, bad = {}, {}
	for _, finding in findings do
		if MODEL_LABELS[finding.label] then
			table.insert(bad, finding)
			if not table.find(reasons, finding.title) then
				table.insert(reasons, finding.title)
			end
		end
	end
	if #bad == 0 or not root.Parent then
		return
	end
	widget.Enabled = true
	local first = bad[1]
	warnings[root] = window.alert(
		`"{root.Name}", which you just added, may not be safe`,
		`{table.concat(reasons, ". ")}. It is in {Paths.of(first.target)}{if first.line then `, line {first.line}` else ""}.{if first.code then "\n" .. first.code else ""}`,
		{
			{ text = "Show me", onClick = function()
				openPlace(first)
			end },
			{ text = "Remove it", ask = `Remove "{root.Name}" from your game?`, onClick = function()
				if root.Parent and Session.remove(root) then
					window.say(`Removed "{root.Name}". Press Ctrl+Z in Studio to bring it back.`, "success")
				end
			end },
			{ text = "Keep it" },
		}
	)
end

if RunService:IsRunning() then
	if settingsStore:get("playtest") then
		Playtest.watch(cleaner)
	end
else
	local missed: { [Instance]: boolean } = {}
	local isAway, nextLook = false, 0
	-- Brings the list up to date, if nothing else is going on. What can't be done now is done at the next look.
	local function catchUp()
		if busy or session:isEmpty() or not settingsStore:get("watch") or os.clock() < nextLook or RunService:IsRunning() then
			return
		end
		local changed = missed
		missed = {}
		local started, waited, breathe = os.clock(), Program.waited, newBreather(SECONDS_PER_QUIET_STEP)
		local ok, updated = true, nil
		run(function()
			-- The session keeps what it couldn't tell the program.
			ok, updated = pcall(session.update, session, changed, breathe)
			if ok and isAway then
				window.hush() -- It says that the program is gone, but the program is back.
			end
			if ok and (updated or isAway) then
				show(nil, nil, nil, "Updated.")
			end
		end, true)
		-- Waiting for a program that isn't there is no work, and must not put off the look that finds it again.
		local worked = os.clock() - started - (Program.waited - waited)
		nextLook = os.clock() + worked * LOOK_SHARE
		if not ok and not isAway then
			lastProblem = tostring(updated)
			window.say(`{lastProblem} The list below is older than your game.`, "error")
		end
		isAway = not ok
	end
	local isChanging = Watcher.start(cleaner, function(changed, roots)
		for root, dismiss in warnings do
			if not root:IsDescendantOf(game) then
				dismiss()
				warnings[root] = nil
			end
		end
		if settingsStore:get("models") then
			for index, root in roots do
				if index <= MOST_MODELS then
					inspectModel(root)
				end
			end
		end
		for target in changed do
			missed[target] = true
		end
		catchUp()
	end)
	local isRunning = true
	cleaner:add(function()
		isRunning = false
	end)
	task.spawn(function()
		while isRunning do
			task.wait(LOOK_EVERY)
			-- Nobody sees a closed window, and a big game takes some work.
			-- Half a line of code isn't worth a check.
			if isRunning and not isChanging() and (widget.Enabled or next(missed)) then
				catchUp()
			end
		end
	end)
	-- Studio's own Undo and Redo. The person can be quicker than the work, so the steps wait in a row.
	local pressed: { { name: string, undone: boolean } } = {}
	local isFollowing = false
	local function follow(name: string, undone: boolean)
		if not session:isStep(name) then
			catchUp()
			return
		end
		table.insert(pressed, { name = name, undone = undone })
		if isFollowing then
			return
		end
		isFollowing = true
		while pressed[1] and isRunning do
			local isDone = run(function()
				local step = table.remove(pressed, 1) :: any
				local back, moved, all, problem = session:follow(step.name, step.undone)
				if all > 0 then
					tellMoved(back, moved, all, problem)
				end
			end)
			if not isDone then
				task.wait(0.1)
			end
		end
		isFollowing = false
	end
	cleaner:listen(ChangeHistoryService.OnUndo, function(name)
		follow(name, true)
	end)
	cleaner:listen(ChangeHistoryService.OnRedo, function(name)
		follow(name, false)
	end)

	-- Studio says when a playtest starts and ends.
	local found, StudioTestService = pcall(function()
		return game:GetService("StudioTestService" :: any) :: any
	end)
	if found then
		local started = os.time()
		cleaner:listen(StudioTestService:GetPropertyChangedSignal("EditModeActive"), function()
			if not settingsStore:get("playtest") then
				return
			end
			if not StudioTestService.EditModeActive then
				started = os.time()
				return
			end
			task.wait(1) -- The last news may still be on its way.
			local ok, answer, unclear = pcall(Program.reports)
			local events = if ok then Playtest.since(answer, started) else {}
			if ok and unclear > 0 then
				window.say("Your playtest told something, but it could also be from another Studio window that is open. Close the other one and playtest again.", "warning")
			end
			if #events == 0 then
				return
			end
			while busy do
				task.wait(0.5)
			end
			run(function()
				if session:isEmpty() then
					scan()
				end
				session:setEvents(events, newBreather(SECONDS_PER_STEP))
				widget.Enabled = true
				show(`Your playtest had {#events} {if #events == 1 then "problem" else "problems"}.`, "warning")
			end)
		end)
	end
end
