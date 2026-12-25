-- The Studio window. The only thing here that changes the game is replaceSource, which runs when the
-- person presses "Apply this fix" or "Undo last fix".

local ScriptEditorService = game:GetService("ScriptEditorService")
local TextChatService = game:GetService("TextChatService")
local RunService = game:GetService("RunService")

local Checker = require("./Checker")
local Fixer = require("./Fixer")
local Report = require("./Report")

local PLACES_TO_SCAN = {
	"Workspace", "ReplicatedFirst", "ReplicatedStorage", "ServerScriptService", "ServerStorage",
	"StarterGui", "StarterPack", "StarterPlayer", "Chat", "TextChatService", "Lighting", "SoundService", "Teams",
	-- Nobody normally puts scripts in these, which makes them good places to hide one.
	"MaterialService", "JointsService", "LocalizationService", "TestService", "InsertService", "Players",
}
local SECONDS_PER_STEP = 0.03
local PLACES_SHOWN = 20
local LABEL_COLORS = {
	["Fix this"] = Color3.fromRGB(190, 50, 45),
	["Hackable"] = Color3.fromRGB(150, 45, 130),
	["Hidden code"] = Color3.fromRGB(95, 60, 160),
	["Bug"] = Color3.fromRGB(165, 75, 20),
	["Check this"] = Color3.fromRGB(140, 90, 0),
	["February 2027"] = Color3.fromRGB(20, 110, 120),
	["May 2027"] = Color3.fromRGB(46, 111, 204),
}

local toolbar = plugin:CreateToolbar("Chat Rule Checker")
local openButton = toolbar:CreateButton("ChatRuleCheckerOpen", "Find chat rule problems, hackable code, hidden code and serious bugs", "", "Check chat rules")
openButton.ClickableWhenViewportHidden = true

local widget = plugin:CreateDockWidgetPluginGuiAsync(
	"ChatRuleChecker",
	DockWidgetPluginGuiInfo.new(Enum.InitialDockState.Right, false, false, 380, 560, 280, 240)
)
widget.Title = "Chat Rule Checker"

-- Window ----------------------------------------------------------------------

local themed: { { object: any, property: string, color: Enum.StudioStyleGuideColor } } = {}
local function useTheme(object: any, property: string, color: Enum.StudioStyleGuideColor)
	object[property] = settings().Studio.Theme:GetColor(color)
	table.insert(themed, { object = object, property = property, color = color })
end

local function newText(className: string, text: string, size: number, parent: Instance, order: number): any
	local label = Instance.new(className) :: any
	label.BackgroundTransparency = 1
	label.BorderSizePixel = 0
	label.Size = UDim2.fromScale(1, 0)
	label.AutomaticSize = Enum.AutomaticSize.Y
	label.Font = Enum.Font.SourceSans
	label.TextSize = size
	label.TextWrapped = true
	label.TextXAlignment = Enum.TextXAlignment.Left
	label.TextYAlignment = Enum.TextYAlignment.Top
	label.LayoutOrder = order
	label.Text = text
	label.Parent = parent
	useTheme(label, "TextColor3", Enum.StudioStyleGuideColor.MainText)
	return label
end

local function addList(parent: Instance, gap: number)
	local layout = Instance.new("UIListLayout")
	layout.SortOrder = Enum.SortOrder.LayoutOrder
	layout.Padding = UDim.new(0, gap)
	layout.Parent = parent
end

local function addPadding(parent: Instance, amount: number)
	local padding = Instance.new("UIPadding")
	padding.PaddingTop = UDim.new(0, amount)
	padding.PaddingBottom = UDim.new(0, amount)
	padding.PaddingLeft = UDim.new(0, amount)
	padding.PaddingRight = UDim.new(0, amount)
	padding.Parent = parent
end

local page = Instance.new("ScrollingFrame")
page.Size = UDim2.fromScale(1, 1)
page.BorderSizePixel = 0
page.ScrollBarThickness = 8
page.CanvasSize = UDim2.new()
page.AutomaticCanvasSize = Enum.AutomaticSize.Y
page.ScrollingDirection = Enum.ScrollingDirection.Y
page.Parent = widget
useTheme(page, "BackgroundColor3", Enum.StudioStyleGuideColor.MainBackground)
addList(page, 10)
addPadding(page, 12)

local function newButton(text: string, order: number, main: boolean): any
	local button = newText("TextButton", text, 18, page, order)
	button.BackgroundTransparency = 0
	button.AutoButtonColor = true
	button.TextXAlignment = Enum.TextXAlignment.Center
	addPadding(button, 8)
	useTheme(button, "BackgroundColor3", if main then Enum.StudioStyleGuideColor.DialogMainButton else Enum.StudioStyleGuideColor.Button)
	useTheme(button, "TextColor3", if main then Enum.StudioStyleGuideColor.DialogMainButtonText else Enum.StudioStyleGuideColor.ButtonText)
	return button
end

local checkButton = newButton("Check my game", 1, true)
local status = newText("TextLabel", "Finds places that may break Roblox's chat rules, hackable code, hidden code and serious bugs. It never changes anything without asking you.", 17, page, 2)
local undoButton = newButton("Undo last fix", 3, false)
undoButton.Visible = false
local results = Instance.new("Frame")
results.BackgroundTransparency = 1
results.Size = UDim2.fromScale(1, 0)
results.AutomaticSize = Enum.AutomaticSize.Y
results.LayoutOrder = 4
results.Parent = page
addList(results, 10)

-- Results ---------------------------------------------------------------------

type Change = { target: any, before: string, after: string }
local changes: { Change } = {}
-- `known` is what we remember about one script, so it can be learned again after a fix.
type Known = { target: any, source: string, path: string, file: any }
local current = { findings = {} :: { any }, scripts = 0, unread = 0, context = Checker.newContext(), known = {} :: { [any]: Known } }
local showResults

-- Findings the person said to ignore, kept for each game in Studio's own settings, not in the game.
local IGNORED = "ChatRuleChecker_Ignored_" .. tostring(game.GameId)
local ignored: { [string]: boolean } = {}

-- Studio shows the script's path, but a blank name would be invisible, so spell it out.
local function pathOf(object: Instance): string
	local names, at = {}, object :: Instance?
	while at and at ~= game do
		table.insert(names, 1, if string.find(at.Name, "%S") then at.Name else "(blank name)")
		at = at.Parent
	end
	return table.concat(names, ".")
end

-- Replaces a script's text, but only if it is still exactly what we expect.
local function replaceSource(target: any, expected: string, text: string): boolean
	local matched = false
	local ok = pcall(function()
		ScriptEditorService:UpdateSourceAsync(target, function(old)
			matched = old == expected
			return if matched then text else nil
		end)
	end)
	return ok and matched
end

local function checkOne(item: Known): { any }
	local found = Checker.checkScript(item.source, current.context, item.target.Name, item.path, item.target)
	for _, finding in found do
		(finding :: any).where = item.path;
		(finding :: any).target = item.target
	end
	return found
end
local function learn(item: Known)
	item.file = Checker.collect(item.source, current.context, item.target.Name, item.path, item.target)
end

-- Learns and checks one script again after its text changed, along with every script whose problem
-- passes through it, and keeps all other results.
local function refresh(target: any, source: string, message: string)
	local changed = current.known[target]
	changed.source = source
	if changed.file then
		Checker.forget(current.context, changed.file)
	end
	learn(changed)
	local again = { [target] = changed }
	for _, finding in current.findings do
		for _, step in finding.path or {} do
			if step.target == target then
				again[finding.target] = current.known[finding.target]
			end
		end
	end
	local kept = {}
	for _, finding in current.findings do
		if not again[finding.target] or not finding.line then
			table.insert(kept, finding)
		end
	end
	for _, item in again do
		for _, finding in checkOne(item) do
			table.insert(kept, finding)
		end
	end
	current.findings = kept
	showResults()
	status.Text = message .. " " .. status.Text
end

undoButton.Activated:Connect(function()
	local change = table.remove(changes)
	undoButton.Visible = #changes > 0
	if not change then
		return
	end
	if replaceSource(change.target, change.after, change.before) then
		refresh(change.target, change.before, "Undone.")
	else
		status.Text = "Couldn't undo: that script was edited after the fix. Your edits are still there."
	end
end)

local function openPlace(place)
	local target = place.target
	if not target or not target.Parent then
		status.Text = "That item isn't in the game any more. Check again to refresh the list."
		return
	end
	if target:IsA("LuaSourceContainer") and place.line then
		local options = { HighlightRange = { Start = { Line = place.line, Character = 1 }, End = { Line = place.line, Character = 1 } } }
		local ok, opened, problem = pcall(function()
			return ScriptEditorService:OpenScriptDocumentAsync(target, options)
		end)
		if not ok or not opened then
			status.Text = "Studio couldn't open that script: " .. tostring(if ok then problem else opened)
		end
	else
		game:GetService("Selection"):Set({ target })
	end
end

local function clearResults()
	for _, child in results:GetChildren() do
		if not child:IsA("UIListLayout") then
			child:Destroy()
		end
	end
	-- Forget the removed labels, so a theme change doesn't touch them.
	for index = #themed, 1, -1 do
		local object = themed[index].object
		if object ~= page and not object:IsDescendantOf(page) then
			table.remove(themed, index)
		end
	end
end

-- A box of text the person can read or copy, with buttons under it.
local function newBox(parent: Instance, order: number): any
	local box = newText("TextBox", "", 14, parent, order)
	box.Visible = false
	box.ClearTextOnFocus = false
	box.TextEditable = false
	box.MultiLine = true
	return box
end
local function newLink(text: string, parent: Instance, order: number, onClick: () -> ()): any
	local link = newText("TextButton", text, 16, parent, order)
	useTheme(link, "TextColor3", Enum.StudioStyleGuideColor.LinkText)
	link.Activated:Connect(onClick)
	return link
end
local function selectAll(box: any, text: string)
	-- Plugins can't write to the clipboard, so show the text already selected.
	box.Text = text
	box.Visible = true
	box:CaptureFocus()
	box.SelectionStart = 1
	box.CursorPosition = #text + 1
end

local function readSource(target: any): string?
	local ok, source = pcall(function()
		return ScriptEditorService:GetEditorSource(target)
	end)
	return if ok then source else nil
end

-- The "Fix it" or "Ask your AI" part under one place.
local function addHelp(place, parent: Instance, order: number)
	local finding, target = place.finding, place.target
	local area = Instance.new("Frame")
	area.BackgroundTransparency = 1
	area.Size = UDim2.fromScale(1, 0)
	area.AutomaticSize = Enum.AutomaticSize.Y
	area.LayoutOrder = order
	area.Parent = parent
	addList(area, 4)
	if finding.code then
		newText("TextLabel", finding.code, 14, area, -100).Font = Enum.Font.Code
	end
	-- Every script the problem passes through on its way, each one a click away.
	for index, step in finding.path or {} do
		if index > 1 then
			newLink("    " .. Report.stepText(step), area, index * 2 - 100, function()
				openPlace({ target = step.target, line = step.line })
			end)
			newText("TextLabel", "    " .. step.code, 14, area, index * 2 - 99).Font = Enum.Font.Code
		end
	end
	newLink("    Ignore", area, 6, function()
		ignored[Report.key(finding)] = true
		plugin:SetSetting(IGNORED, ignored)
		showResults()
	end)
	if not place.line then
		return
	end
	local box
	if finding.edits then
		local apply, cancel
		local function setOpen(open: boolean)
			box.Visible, apply.Visible, cancel.Visible = open, open, open
		end
		newLink("    Fix it", area, 1, function()
			box.Text = Fixer.preview(finding)
			setOpen(true)
		end)
		box = newBox(area, 3)
		apply = newLink("    Apply this fix", area, 4, function()
			local source = readSource(target)
			local fixed = if source then Fixer.apply(source, finding, current.context) else nil
			if source and fixed and replaceSource(target, source, fixed) then
				table.insert(changes, { target = target, before = source, after = fixed })
				undoButton.Visible = true
				refresh(target, fixed, "Fixed. Playtest it to make sure it works.")
			else
				setOpen(false)
				status.Text = "Nothing was changed: the script may have changed since the check. Check your game again."
			end
		end)
		cancel = newLink("    Cancel", area, 5, function()
			setOpen(false)
		end)
		setOpen(false)
	else
		box = newBox(area, 3)
	end
	newLink("    Ask your AI", area, 2, function()
		local source = readSource(target)
		if source then
			selectAll(box, Fixer.askAI(source, finding))
			status.Text = "Press Ctrl+C (Cmd+C on Mac), then paste it into your AI."
		end
	end)
end

function showResults()
	clearResults()
	local findings, scripts, unread = {}, current.scripts, current.unread
	local hidden = 0
	for _, finding in current.findings do
		if ignored[Report.key(finding)] then
			hidden += 1
		else
			table.insert(findings, finding)
		end
	end
	status.Text = Report.summary(findings, scripts, unread)
	if hidden > 0 then
		newLink(`{hidden} ignored. Show them again`, results, 998, function()
			ignored = {}
			plugin:SetSetting(IGNORED, ignored)
			showResults()
		end)
	end
	for order, group in Report.group(findings) do
		local card = Instance.new("Frame")
		card.Size = UDim2.fromScale(1, 0)
		card.AutomaticSize = Enum.AutomaticSize.Y
		card.BorderSizePixel = 0
		card.LayoutOrder = order
		card.Parent = results
		useTheme(card, "BackgroundColor3", Enum.StudioStyleGuideColor.InputFieldBackground)
		addList(card, 4)
		addPadding(card, 10)

		local tag = newText("TextLabel", `{group.label} ({#group.places})`, 16, card, 1)
		tag.Font = Enum.Font.SourceSansBold
		tag.TextColor3 = Color3.new(1, 1, 1)
		table.remove(themed) -- The tag keeps white text in every theme.
		tag.BackgroundTransparency = 0
		tag.BackgroundColor3 = LABEL_COLORS[group.label]
		addPadding(tag, 4)
		newText("TextLabel", group.title, 19, card, 2).Font = Enum.Font.SourceSansBold
		newText("TextLabel", group.why, 16, card, 3)
		newText("TextLabel", "What to do: " .. group.todo, 16, card, 4)
		local meet = group.meet
		if meet then
			newLink(Report.meetText(meet), card, 5, function()
				openPlace(meet)
			end)
		end
		for index, place in group.places do
			if index > PLACES_SHOWN then
				newText("TextLabel", `and {#group.places - PLACES_SHOWN} more (use Copy report to see all)`, 16, card, 5 + index * 2)
				break
			end
			newLink(Report.placeText(place), card, 5 + index * 2, function()
				openPlace(place)
			end)
			addHelp(place, card, 6 + index * 2)
		end
	end
	if #findings > 0 then
		local box = newBox(results, 1000)
		newLink("Copy report", results, 999, function()
			selectAll(box, Report.toText(findings, scripts, unread))
			status.Text = "Press Ctrl+C (Cmd+C on Mac) to copy the report."
		end)
	end
end

-- Scan ------------------------------------------------------------------------

local function scan()
	local place = { chatVersion = TextChatService.ChatVersion.Name, adminTools = {}, textBoxes = {}, oddNames = {}, unread = {} }
	local targets: { [string]: Instance } = { TextChatService = TextChatService }
	local sources: { Known } = {}
	local numbers: { [string]: boolean } = {}
	ignored = plugin:GetSetting(IGNORED) or {}
	local started = os.clock()
	-- Big games take a while, so let Studio breathe between small pieces of work.
	local function breathe(message: string)
		if os.clock() - started > SECONDS_PER_STEP then
			status.Text = message
			task.wait()
			started = os.clock()
		end
	end
	local function note(list: { string }, object: Instance)
		local path = pathOf(object)
		table.insert(list, path)
		targets[path] = object
	end

	for _, serviceName in PLACES_TO_SCAN do
		local ok, service = pcall(function()
			return game:GetService(serviceName)
		end)
		for _, object in if ok then service:GetDescendants() else {} do
			breathe(`Reading... {#sources} scripts so far`)
			if object:IsA("ValueBase") and (object:IsA("IntValue") or object:IsA("NumberValue") or object:IsA("StringValue")) then
				-- A back door can keep its asset number in a value object instead of in the code.
				if string.find(tostring((object :: any).Value), "^%d%d%d%d%d%d+$") then
					numbers[object.Name] = true
				end
			elseif object:IsA("TextBox") then
				note(place.textBoxes, object)
			elseif Checker.isAdminTool(object.Name) and not (object.Parent and Checker.isAdminTool(object.Parent:GetFullName())) then
				note(place.adminTools, object)
			end
			if object:IsA("LuaSourceContainer") then
				if Checker.isSuspiciousName(object.Name) then
					note(place.oddNames, object)
				end
				local source = readSource(object)
				if source then
					table.insert(sources, { target = object, source = source, path = pathOf(object), file = nil })
				else
					note(place.unread, object)
				end
			end
		end
	end

	-- First learn what every function does, then check each script knowing that.
	local context = Checker.newContext()
	context.numbers = numbers
	current = { findings = {}, scripts = 0, unread = 0, context = context, known = {} }
	for index, item in sources do
		breathe(`Learning how your scripts connect... {index} of {#sources}`)
		pcall(learn, item)
		current.known[item.target] = item
	end
	for index, item in sources do
		breathe(`Checking... {index} of {#sources}`)
		local ok, found = pcall(checkOne, item)
		if ok then
			current.scripts += 1
			for _, finding in found do
				table.insert(current.findings, finding)
			end
		else
			note(place.unread, item.target)
		end
	end
	current.unread = #place.unread
	for _, finding in Checker.checkPlace(place) do
		(finding :: any).target = targets[finding.where :: string]
		table.insert(current.findings, finding)
	end
end

local busy = false
checkButton.Activated:Connect(function()
	if busy then
		return
	end
	if RunService:IsRunning() then
		status.Text = "Stop the playtest first, then check again."
		return
	end
	busy = true
	clearResults()
	status.Text = "Checking..."
	local ok, problem = pcall(scan)
	if ok then
		showResults()
	else
		status.Text = "The check stopped because of an error: " .. tostring(problem)
	end
	busy = false
end)

openButton.Click:Connect(function()
	widget.Enabled = not widget.Enabled
end)
widget:GetPropertyChangedSignal("Enabled"):Connect(function()
	openButton:SetActive(widget.Enabled)
end)
openButton:SetActive(widget.Enabled)

local themeChanged = settings().Studio.ThemeChanged:Connect(function()
	for _, item in themed do
		item.object[item.property] = settings().Studio.Theme:GetColor(item.color)
	end
end)
plugin.Unloading:Connect(function()
	themeChanged:Disconnect()
end)
