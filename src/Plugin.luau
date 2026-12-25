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

local SECONDS_PER_STEP = 0.03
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
local window

-- One thing at a time ----------------------------------------------------------

local busy, cancelled = false, false

-- Runs something that takes a while. An error ends up on screen. Returns false if something else is running.
local function run(work: () -> ()): boolean
	if busy then
		return false
	end
	busy, cancelled = true, false
	local ok, problem = pcall(work)
	busy = false
	window.setBusy(false)
	if not ok then
		window.say(tostring(problem))
	end
	return true
end

local function stopIfCancelled()
	if cancelled then
		error("Stopped.", 0)
	end
end

local function show(first: string?)
	local shown, ignored = {}, 0
	for _, finding in session.findings do
		if settingsStore:isIgnored(Report.key(finding)) then
			ignored += 1
		else
			table.insert(shown, finding)
		end
	end
	window.show({ findings = session.findings, shown = shown, ignored = ignored, undo = #session.done, redo = #session.undone, checked = not session:isEmpty() })
	window.say((if first then first .. " " else "") .. Report.summary(shown, session.scripts, session.unread))
end

-- Checking ---------------------------------------------------------------------

local function scan()
	Window.loadFonts()
	settingsStore:load()
	window.setBusy(true, 0)
	window.say("Checking...")
	local started = os.clock()
	local ok, problem = pcall(session.scan, session, function(found)
		-- Big games take a while, so let Studio breathe between small pieces of work.
		if os.clock() - started > SECONDS_PER_STEP then
			window.say(`Reading... {#found.known} scripts so far`)
			task.wait()
			stopIfCancelled()
			started = os.clock()
		end
	end, function(sent, all)
		stopIfCancelled()
		window.setBusy(true, sent / all)
		window.say(`Checking... {sent} of {all} scripts sent`)
	end)
	if not ok then
		error(tostring(problem) .. (if session:isEmpty() then "" else " The results below are from the check before."), 0)
	end
	show()
end

local function check()
	run(function()
		if RunService:IsRunning() then
			window.say("Stop the playtest first, then check again.")
			return
		end
		scan()
	end)
end

local function openPlace(place: any)
	local target = place.target
	if not target or (target ~= workspace and not target.Parent) then
		window.say("That item isn't in the game any more. Check again to refresh the list.")
		return
	end
	if target:IsA("LuaSourceContainer") and place.line then
		local options = { HighlightRange = { Start = { Line = place.line, Character = 1 }, End = { Line = place.line, Character = 1 } } }
		local ok, opened, problem = pcall(function()
			return ScriptEditorService:OpenScriptDocumentAsync(target, options)
		end)
		if not ok or not opened then
			window.say("Studio couldn't open that script: " .. tostring(if ok then problem else opened))
		end
	else
		Selection:Set({ target })
	end
end

-- Moves changes back or forward, and says how it went.
local function move(back: boolean)
	run(function()
		local moved, all
		if back then
			moved, all = session:undo()
		else
			moved, all = session:redo()
		end
		if all == 0 then
			return
		end
		local word = if back then "Undone." else "Done again."
		if moved == all then
			show(word)
		else
			show()
			window.say((if moved > 0 then word .. " " else "") .. `Couldn't change {all - moved} {if all - moved == 1 then "script" else "scripts"} back: edited after the fix. Your edits are still there.`)
		end
	end)
end

local selectionOnly = false
local function applySelection()
	window.setInside(if selectionOnly then Selection:Get() else nil)
end

window = Window.new(widget, cleaner, {
	check = check,
	cancel = function()
		cancelled = true
		window.say("Stopping...")
	end,
	undo = function()
		move(true)
	end,
	redo = function()
		move(false)
	end,
	open = openPlace,
	canFix = function(finding)
		return session:canFix(finding)
	end,
	fix = function(findings)
		run(function()
			local fixed, problem = session:fix(findings, function(done)
				if #findings > 1 then
					window.setBusy(true, done / #findings)
					window.say(`Fixing... {done} of {#findings}`)
					task.wait()
					stopIfCancelled()
				end
			end)
			if fixed > 0 then
				show(if #findings == 1 then "Fixed. Playtest it to make sure it works." else `Fixed {fixed} of {#findings}. Playtest your game to make sure it works.`)
			end
			if problem then
				window.say(tostring(problem) .. (if fixed > 0 then ` {fixed} of {#findings} are fixed. You can undo that.` else ""))
			elseif fixed == 0 then
				window.say("Nothing was changed: the script may have changed since the check. Check your game again.")
			end
		end)
	end,
	askAI = function(place)
		local source = Scanner.read(place.target)
		if not source then
			window.say("That script can't be read any more. Check your game again.")
			return nil
		end
		return Report.askAI(source, place.finding, function(step)
			return Scanner.read(step.target)
		end)
	end,
	ignore = function(finding)
		settingsStore:ignore(Report.key(finding))
		show()
	end,
	showIgnored = function()
		settingsStore:showIgnored()
		show()
	end,
	report = function()
		local shown = {}
		for _, finding in session.findings do
			if not settingsStore:isIgnored(Report.key(finding)) then
				table.insert(shown, finding)
			end
		end
		return Report.toText(shown, session.scripts, session.unread)
	end,
	getSetting = function(name)
		return settingsStore:get(name)
	end,
	setSetting = function(name, value)
		settingsStore:set(name, value)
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
	Previous = { "Previous problem", "Open the problem before this one", function()
		window.step(-1)
	end },
} do
	local created = plugin:CreatePluginAction("ChatRuleChecker_" .. id, action[1], action[2], ICON, true)
	cleaner:listen(created.Triggered, action[3])
end

-- While the person works ---------------------------------------------------------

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
	window.alert(
		`"{root.Name}", which you just added, may not be safe`,
		`{table.concat(reasons, ". ")}. It is in {Paths.of(first.target)}{if first.line then `, line {first.line}` else ""}.{if first.code then "\n" .. first.code else ""}`,
		{
			{ text = "Show me", onClick = function()
				openPlace(first)
			end },
			{ text = "Remove it", onClick = function()
				if root.Parent and Session.remove(root) then
					window.say(`Removed "{root.Name}". Press Ctrl+Z in Studio to bring it back.`)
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
	local function catchUp()
		local changed = missed
		if session:isEmpty() or not next(changed) or not settingsStore:get("watch") then
			return
		end
		missed = {}
		local updated = false
		local free = run(function()
			updated = session:update(changed)
			if updated then
				show("Updated.")
			end
		end)
		if not free then
			for target in changed do
				missed[target] = true
			end
			task.delay(1, catchUp)
		end
	end
	Watcher.start(cleaner, function(changed, roots)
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
	-- Studio's own Undo can take a fix back without a word about the script.
	local function lookAgain()
		for target in session:fixed() do
			missed[target] = true
		end
		catchUp()
	end
	cleaner:listen(ChangeHistoryService.OnUndo, lookAgain)
	cleaner:listen(ChangeHistoryService.OnRedo, lookAgain)

	-- Studio says when a playtest starts and ends.
	local found, StudioTestService = pcall(function()
		return game:GetService("StudioTestService" :: any) :: any
	end)
	if found then
		cleaner:listen(StudioTestService:GetPropertyChangedSignal("EditModeActive"), function()
			if not settingsStore:get("playtest") then
				return
			end
			if StudioTestService.EditModeActive then
				task.wait(1) -- The last news may still be on its way.
			end
			local ok, events = pcall(Program.reports, Playtest.place())
			-- At the start this only throws away what is left of an older playtest.
			if not ok or not StudioTestService.EditModeActive or #events == 0 then
				return
			end
			while busy do
				task.wait(0.5)
			end
			run(function()
				if session:isEmpty() then
					scan()
				end
				session:setEvents(events)
				widget.Enabled = true
				show(`Your playtest had {#events} {if #events == 1 then "problem" else "problems"}.`)
			end)
		end)
	end
end
