--!optimize 2
-- Chat Rule Checker. Free and open source (MIT OR Apache-2.0). It only changes a script when you press Apply.

local ProgramModule = (function()
-- Talks to the checker program (sharp-luau), which runs next to Studio on the same computer.
-- It says what it needs and what it answers in sharp-luau/src/server.rs.

local HttpService = game:GetService("HttpService")

local Program = {}

-- Studio refuses the address written as numbers.
local ADDRESS = "http://localhost:34910"
local PROTOCOL = 1
-- Studio refuses requests over 1 MB. Quotes and line ends take twice the space once they're packed.
local LARGEST_REQUEST, USUAL_BATCH = 1_000_000, 400_000

Program.NOT_RUNNING = "The checker program isn't running. Open ChatRuleChecker, the program you downloaded, then press Check my game again. If Studio asks whether this plugin may use localhost, allow it: that is your own computer."

type Script = { id: number, name: string, path: string, source: string }
type Item = { rule: string, where: string }

-- Sends one request. Stops with an error in plain words if there is no good answer.
local function ask(path: string, body: string): any
	local ok, response = pcall(function()
		return HttpService:RequestAsync({
			Url = ADDRESS .. path,
			Method = "POST",
			Headers = { ["Content-Type"] = "application/json", ["X-Sharp-Luau"] = "1" },
			Body = body,
		})
	end)
	if not ok then
		local problem = tostring(response)
		error(if string.find(problem, "ConnectFail", 1, true) then Program.NOT_RUNNING else `{Program.NOT_RUNNING} (Studio said: {problem})`, 0)
	end
	local read, answer = pcall(function()
		return HttpService:JSONDecode(response.Body)
	end)
	if not read or type(answer) ~= "table" then
		error("Something else than the checker program answered. Is another program using port 34910?", 0)
	end
	if not response.Success then
		error(tostring(answer.error), 0)
	end
	return answer
end

-- Only valid text can be sent. Old scripts sometimes hold other bytes, mostly in comments.
function Program.clean(text: string): string
	return if utf8.len(text) then text else (string.gsub(text, "[\128-\255]", "?"))
end

function Program.start(): string
	return ask("/start", HttpService:JSONEncode({ protocol = PROTOCOL })).check
end

-- Sends scripts in as few requests as possible. Returns the ones that are too large to send.
function Program.send(check: string, scripts: { Script }, progress: ((number) -> ())?): { Script }
	local refused: { Script } = {}
	local function send(batch: { Script })
		local body = HttpService:JSONEncode({ check = check, scripts = batch })
		if #body <= LARGEST_REQUEST then
			ask("/scripts", body)
		elseif #batch == 1 then
			table.insert(refused, batch[1])
		else
			local half = #batch // 2
			send(table.move(batch, 1, half, 1, {}))
			send(table.move(batch, half + 1, #batch, 1, {}))
		end
	end
	local batch: { Script }, size = {}, 0
	for index, item in scripts do
		table.insert(batch, item)
		size += #item.source + 200
		if size >= USUAL_BATCH or index == #scripts then
			send(batch)
			batch, size = {}, 0
			if progress then
				progress(index)
			end
		end
	end
	return refused
end

function Program.check(check: string, numbers: { string }, items: { Item }): { scripts: number, findings: { any } }
	return ask("/check", HttpService:JSONEncode({ check = check, numbers = numbers, items = items }))
end

-- Returns the text of the script with this problem fixed, or nil if that didn't work.
function Program.fix(check: string, finding: number): string?
	return ask("/fix", HttpService:JSONEncode({ check = check, finding = finding })).source
end

return Program
end)()

local ReportModule = (function()
-- Turns findings into groups, a one-line summary, plain text and a question for an AI.

local Report = {}

-- Most urgent first, with how the summary counts them.
local LABELS = {
	{ name = "Fix this", count = "to fix" },
	{ name = "Hackable", count = "hackable" },
	{ name = "Hidden code", count = "with hidden code" },
	{ name = "Bug", count = "likely to cause bugs" },
	{ name = "Check this", count = "to check" },
	{ name = "February 2027", count = "to change by February 2027" },
	{ name = "May 2027", count = "to change by May 2027" },
}
local MANY = 3
local LINES_AROUND, STEP_LINES_AROUND = 15, 8
local ORDER = {}
for index, label in LABELS do
	ORDER[label.name] = index
end

type Place = { where: string?, line: number?, target: any, finding: any }
-- `meet` is one line where many of the problems in a group come together.
type Meet = { where: string, line: number, count: number, target: any }
type Group = { label: string, title: string, why: string, todo: string, places: { Place }, meet: Meet? }

-- In a big game, twenty problems can all pass through one function. Fixing it there is far less work.
local function findMeet(places: { Place }): Meet?
	local count: { [string]: Meet } = {}
	local best: Meet? = nil
	for _, place in places do
		local path = place.finding.path
		local step = if path then path[#path] else nil
		if step then
			local key = step.where .. ":" .. step.line
			local meet = count[key] or { where = step.where, line = step.line, count = 0, target = step.target }
			count[key] = meet
			meet.count += 1
			if meet.count >= MANY and (not best or meet.count > best.count) then
				best = meet
			end
		end
	end
	return best
end

function Report.meetText(meet: Meet): string
	return `{meet.count} of these meet at {meet.where}, line {meet.line}. Look there first: one fix there may solve them all.`
end

function Report.group(findings): { Group }
	local groups: { Group } = {}
	local byKey: { [string]: Group } = {}
	for _, finding in findings do
		local key = finding.rule .. finding.why .. finding.todo
		local group = byKey[key]
		if not group then
			group = { label = finding.label, title = finding.title, why = finding.why, todo = finding.todo, places = {}, meet = nil }
			byKey[key] = group
			table.insert(groups, group)
		end
		table.insert(group.places, { where = finding.where, line = finding.line, target = finding.target, finding = finding })
	end
	local position = {}
	for index, group in groups do
		position[group] = index
		group.meet = findMeet(group.places)
	end
	table.sort(groups, function(a, b)
		if ORDER[a.label] ~= ORDER[b.label] then
			return ORDER[a.label] < ORDER[b.label]
		end
		return position[a] < position[b]
	end)
	return groups
end

-- Names a finding in a way that survives edits elsewhere in the script, so it can be ignored for good.
function Report.key(finding): string
	return `{finding.rule}|{finding.where or ""}|{finding.code or ""}`
end

function Report.summary(findings, scripts: number, unread: number): string
	local count = {}
	for _, finding in findings do
		count[finding.label] = (count[finding.label] or 0) + 1
	end
	local text = `Checked {scripts} {if scripts == 1 then "script" else "scripts"}. `
	if #findings == 0 then
		text ..= "Nothing found by these checks. That doesn't mean Roblox will agree."
	else
		local parts = {}
		for _, label in LABELS do
			if count[label.name] then
				table.insert(parts, `{count[label.name]} {label.count}`)
			end
		end
		text ..= table.concat(parts, ", ") .. "."
	end
	if unread > 0 then
		text ..= ` {unread} {if unread == 1 then "script" else "scripts"} couldn't be read.`
	end
	return text
end

function Report.placeText(place: Place): string
	return (place.where or "?") .. (if place.line then `, line {place.line}` else "")
end

function Report.stepText(step): string
	return `then {step.where}, line {step.line}`
end

function Report.toText(findings, scripts: number, unread: number): string
	local lines = { "Chat Rule Checker", Report.summary(findings, scripts, unread), "" }
	for _, group in Report.group(findings) do
		table.insert(lines, `{string.upper(group.label)}: {group.title}`)
		table.insert(lines, group.why)
		table.insert(lines, "What to do: " .. group.todo)
		if group.meet then
			table.insert(lines, Report.meetText(group.meet))
		end
		for _, place in group.places do
			table.insert(lines, "- " .. Report.placeText(place))
			for _, text in { place.finding.note or "", place.finding.code or "" } do
				if text ~= "" then
					table.insert(lines, "    " .. text)
				end
			end
			for index, step in place.finding.path or {} do
				if index > 1 then
					table.insert(lines, "    " .. Report.stepText(step))
					table.insert(lines, "        " .. step.code)
				end
			end
		end
		table.insert(lines, "")
	end
	table.insert(lines, "This tool reads your scripts and can miss things. It can't tell you how Roblox will judge your game.")
	return table.concat(lines, "\n")
end

local function excerpt(source: string, line: number, around: number): string
	local lines = string.split(source, "\n")
	local first, last = math.max(1, line - around), math.min(#lines, line + around)
	return `Lines {first} to {last}:\n\`\`\`lua\n{table.concat(lines, "\n", first, last)}\n\`\`\``
end

-- A question about one problem. `sourceOf` gives the text of a script that the problem passes through.
function Report.askAI(source: string, finding, sourceOf: (any) -> string?): string
	local line = finding.line or 1
	-- The AI can only judge a problem that travels if it sees every script on the way.
	local way = ""
	for index, step in finding.path or {} do
		local text = if index > 1 then sourceOf(step) else nil
		if text then
			way ..= `\n\nThen it goes to {step.where}, line {step.line}:\n{step.code}\n{excerpt(text, step.line, STEP_LINES_AROUND)}`
		end
	end
	return table.concat({
		"I'm making a Roblox game and I'm a beginner. A checker found a possible problem in my code.",
		"",
		`Script: {finding.where or "?"}, line {line}`,
		`Problem: {finding.title}` .. (if finding.note then ` ({finding.note})` else ""),
		finding.why,
		`Suggested fix: {finding.todo}`,
		"",
		excerpt(source, line, LINES_AROUND) .. way,
		"",
		"Explain the cause before changing anything. If this isn't really a problem, tell me why.",
		"If it is, show me the smallest change that fixes it, and tell me how to test it in Studio.",
	}, "\n")
end

return Report
end)()

-- The Studio window. It sends the scripts to the checker program on this computer, and shows the answer. The only thing here that changes the game is replaceSource, which runs when the
-- person presses "Apply this fix" or "Undo last fix".

local ScriptEditorService = game:GetService("ScriptEditorService")
local TextChatService = game:GetService("TextChatService")
local TextService = game:GetService("TextService")
local RunService = game:GetService("RunService")

local Program = ProgramModule
local Report = ReportModule

local PLACES_TO_SCAN = {
	"Workspace", "ReplicatedFirst", "ReplicatedStorage", "ServerScriptService", "ServerStorage",
	"StarterGui", "StarterPack", "StarterPlayer", "Chat", "TextChatService", "Lighting", "SoundService", "Teams",
	-- Nobody normally puts scripts in these, which makes them good places to hide one.
	"MaterialService", "JointsService", "LocalizationService", "TestService", "InsertService", "Players",
}
-- Things that are noticed by their name.
local ADMIN_TOOLS = { "adonis", "kohl's admin", "kohls admin", "hd admin", "hdadmin" }
local VIRUS_NAMES = { "vaccine", "anti-lag", "anti lag", "antilag", "infected", "infection", "virus", "4d being", "spread", "wildfire" }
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

-- A plugin that isn't from the store can only show pictures that come with Studio.
local ICON = "rbxasset://textures/ui/LegacyRbxGui/popup_greenCheckCircle.png"
local toolbar = plugin:CreateToolbar("Chat Rule Checker")
local openButton = toolbar:CreateButton("ChatRuleCheckerOpen", "Find chat rule problems, hackable code, hidden code and serious bugs", ICON, "Check game")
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

local function newText(className: string, text: string, size: number, parent: Instance, order: number, font: Enum.Font?): any
	local label = Instance.new(className) :: any
	label.BackgroundTransparency = 1
	label.BorderSizePixel = 0
	label.Size = UDim2.fromScale(1, 0)
	label.AutomaticSize = Enum.AutomaticSize.Y
	label.Font = font or Enum.Font.SourceSans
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
-- One script, as the checker program knows it. Its number is its place in `known`.
type Known = { target: any, source: string, path: string }
local current = {
	check = "", -- The program's name for this check.
	known = {} :: { Known },
	numbers = {} :: { string },
	items = {} :: { any }, -- Things other than lines of code that a person should look at.
	targets = {} :: { [string]: Instance }, -- Where those things are.
	findings = {} :: { any },
	scripts = 0,
	unread = 0,
}
local busy = false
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

local function toSend(id: number): any
	local item = current.known[id]
	return { id = id, name = Program.clean(item.target.Name), path = item.path, source = Program.clean(item.source) }
end

-- Asks the program to check everything that was sent, and keeps the answer.
local function check()
	local answer = Program.check(current.check, current.numbers, current.items)
	for _, finding in answer.findings do
		local item = current.known[finding.script]
		finding.target = if item then item.target else current.targets[finding.where]
		for _, step in finding.path or {} do
			step.target = current.known[step.script].target
		end
	end
	current.findings, current.scripts = answer.findings, answer.scripts
end

-- Runs something that takes a while, one thing at a time. An error ends up on screen.
local function run(work: () -> ())
	if busy then
		return
	end
	busy = true
	local ok, problem = pcall(work)
	if not ok then
		status.Text = tostring(problem)
	end
	busy = false
end

-- Changes one script in the game, then checks the whole game again with the new text.
local function change(target: any, before: string, after: string): boolean
	if not replaceSource(target, before, after) then
		return false
	end
	for id, item in current.known do
		if item.target == target then
			item.source = after
			Program.send(current.check, { toSend(id) })
			check()
		end
	end
	return true
end

undoButton.Activated:Connect(function()
	run(function()
		local last = table.remove(changes)
		undoButton.Visible = #changes > 0
		if not last then
			return
		end
		if change(last.target, last.after, last.before) then
			showResults()
			status.Text = "Undone. " .. status.Text
		else
			status.Text = "Couldn't undo: that script was edited after the fix. Your edits are still there."
		end
	end)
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
	if finding.note then
		newText("TextLabel", finding.note, 16, area, -101)
	end
	if finding.code then
		newText("TextLabel", finding.code, 14, area, -100, Enum.Font.Code)
	end
	-- Every script the problem passes through on its way, each one a click away.
	for index, step in finding.path or {} do
		if index > 1 then
			newLink("    " .. Report.stepText(step), area, index * 2 - 100, function()
				openPlace({ target = step.target, line = step.line })
			end)
			newText("TextLabel", "    " .. step.code, 14, area, index * 2 - 99, Enum.Font.Code)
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
	-- A script with odd bytes was sent with question marks instead, so its fix must not be used.
	local item = current.known[finding.script]
	if finding.fix and Program.clean(item.source) == item.source then
		local apply, cancel
		local function setOpen(open: boolean)
			box.Visible, apply.Visible, cancel.Visible = open, open, open
		end
		newLink("    Fix it", area, 1, function()
			box.Text = finding.fix
			setOpen(true)
		end)
		box = newBox(area, 3)
		apply = newLink("    Apply this fix", area, 4, function()
			run(function()
				local before = item.source
				local fixed = Program.fix(current.check, finding.id)
				if not fixed or readSource(target) ~= before then
					setOpen(false)
					status.Text = "Nothing was changed: the script may have changed since the check. Check your game again."
					return
				end
				table.insert(changes, { target = target, before = before, after = fixed })
				if change(target, before, fixed) then
					showResults()
					status.Text = "Fixed. Playtest it to make sure it works. " .. status.Text
				else
					table.remove(changes)
					status.Text = "Nothing was changed: Studio didn't let the plugin edit that script."
				end
				undoButton.Visible = #changes > 0
			end)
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
			selectAll(box, Report.askAI(source, finding, function(step)
				return readSource(step.target)
			end))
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

		local tag = newText("TextLabel", `{group.label} ({#group.places})`, 16, card, 1, Enum.Font.SourceSansBold)
		tag.TextColor3 = Color3.new(1, 1, 1)
		table.remove(themed) -- The tag keeps white text in every theme.
		tag.BackgroundTransparency = 0
		tag.BackgroundColor3 = LABEL_COLORS[group.label]
		addPadding(tag, 4)
		newText("TextLabel", group.title, 19, card, 2, Enum.Font.SourceSansBold)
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

local function isAdminTool(name: string): boolean
	local lower = string.lower(name)
	for _, tool in ADMIN_TOOLS do
		if string.find(lower, tool, 1, true) then
			return true
		end
	end
	return false
end

local function isSuspiciousName(name: string): boolean
	return not string.find(name, "%S") or table.find(VIRUS_NAMES, string.lower(name)) ~= nil
end

-- Studio loads a font when it's first used, and doesn't measure a text again when the font arrives, so
-- the first results could be cut off.
local function loadFonts()
	for _, font in { Enum.Font.SourceSans, Enum.Font.SourceSansBold, Enum.Font.Code } do
		pcall(function()
			local params = Instance.new("GetTextBoundsParams")
			params.Text, params.Font, params.Size, params.Width = "a", Font.fromEnum(font), 14, 100
			TextService:GetTextBoundsAsync(params)
		end)
	end
end

local function scan()
	loadFonts()
	ignored = plugin:GetSetting(IGNORED) or {}
	-- Ask this first, so that nobody waits for the reading if the program isn't there.
	local name = Program.start()
	local known: { Known }, targets: { [string]: Instance } = {}, {}
	local numbers: { [string]: boolean } = {}
	local found = { ["odd-name"] = {}, ["admin-tool"] = {}, ["unread-script"] = {}, ["text-box"] = {} } :: { [string]: { string } }
	local started = os.clock()
	-- Big games take a while, so let Studio breathe between small pieces of work.
	local function breathe(message: string)
		if os.clock() - started > SECONDS_PER_STEP then
			status.Text = message
			task.wait()
			started = os.clock()
		end
	end
	local function note(rule: string, object: Instance)
		local path = Program.clean(pathOf(object))
		table.insert(found[rule], path)
		targets[path] = object
	end

	for _, serviceName in PLACES_TO_SCAN do
		local ok, service = pcall(function()
			return game:GetService(serviceName)
		end)
		for _, object in if ok then service:GetDescendants() else {} do
			breathe(`Reading... {#known} scripts so far`)
			if object:IsA("ValueBase") and (object:IsA("IntValue") or object:IsA("NumberValue") or object:IsA("StringValue")) then
				-- A back door can keep its asset number in a value object instead of in the code.
				if string.find(tostring((object :: any).Value), "^%d%d%d%d%d%d+$") then
					numbers[Program.clean(object.Name)] = true
				end
			elseif object:IsA("TextBox") then
				note("text-box", object)
			elseif isAdminTool(object.Name) and not (object.Parent and isAdminTool(object.Parent:GetFullName())) then
				note("admin-tool", object)
			end
			if object:IsA("LuaSourceContainer") then
				if isSuspiciousName(object.Name) then
					note("odd-name", object)
				end
				local source = readSource(object)
				if source then
					table.insert(known, { target = object, source = source, path = Program.clean(pathOf(object)) })
				else
					note("unread-script", object)
				end
			end
		end
	end

	current = { check = name, known = known, numbers = {}, items = {}, targets = targets, findings = {}, scripts = 0, unread = 0 }
	for number in numbers do
		table.insert(current.numbers, number)
	end
	local scripts = {}
	for id in known do
		table.insert(scripts, toSend(id))
	end
	local refused = Program.send(name, scripts, function(sent)
		status.Text = `Checking... {sent} of {#scripts} scripts sent`
	end)
	for _, item in refused do
		note("unread-script", known[item.id].target)
	end
	if TextChatService.ChatVersion == Enum.ChatVersion.LegacyChatService then
		table.insert(current.items, { rule = "old-chat-system", where = "TextChatService" })
		targets.TextChatService = TextChatService
	end
	for _, rule in { "odd-name", "admin-tool", "unread-script", "text-box" } do
		for _, path in found[rule] do
			table.insert(current.items, { rule = rule, where = path })
		end
	end
	current.unread = #found["unread-script"]
	check()
end

checkButton.Activated:Connect(function()
	run(function()
		if RunService:IsRunning() then
			status.Text = "Stop the playtest first, then check again."
			return
		end
		clearResults()
		status.Text = "Checking..."
		scan()
		showResults()
	end)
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
