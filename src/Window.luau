-- Everything the person sees. It shows what it is given, and tells the plugin what was clicked.

local TextService = game:GetService("TextService")

local Report = require("./Report")

local Window = {}

local PLACES_SHOWN = 20
local OPEN_AT_FIRST = 2
local TEXT, SMALL, TITLE = 16, 14, 18
local LABEL_COLORS = {
	["Fix this"] = Color3.fromRGB(190, 50, 45),
	["Hackable"] = Color3.fromRGB(150, 45, 130),
	["Hidden code"] = Color3.fromRGB(95, 60, 160),
	["Bug"] = Color3.fromRGB(165, 75, 20),
	["Check this"] = Color3.fromRGB(140, 90, 0),
	["February 2027"] = Color3.fromRGB(20, 110, 120),
	["May 2027"] = Color3.fromRGB(46, 111, 204),
}
local WHITE = Color3.new(1, 1, 1)
local WELCOME = "Finds bugs, broken scripts, hackable code, hidden code and chat rule problems. It never changes anything without asking you."

-- What the window asks the plugin to do.
export type Actions = {
	check: () -> (),
	cancel: () -> (),
	undo: () -> (),
	redo: () -> (),
	open: (place: any) -> (),
	fix: (findings: { any }) -> (),
	canFix: (finding: any) -> boolean,
	askAI: (place: any) -> string?,
	ignore: (finding: any) -> (),
	showIgnored: () -> (),
	report: () -> string,
	getSetting: (name: string) -> boolean,
	setSetting: (name: string, value: boolean) -> (),
	selectionOnly: (on: boolean) -> (),
}
export type View = { findings: { any }, shown: { any }, ignored: number, undo: number, redo: number, checked: boolean }

-- Studio loads a font when it's first used, and doesn't measure a text again when the font arrives, so
-- the first results could be cut off.
function Window.loadFonts()
	for _, font in { Enum.Font.SourceSans, Enum.Font.SourceSansBold, Enum.Font.Code } do
		pcall(function()
			local params = Instance.new("GetTextBoundsParams")
			params.Text, params.Font, params.Size, params.Width = "a", Font.fromEnum(font), 14, 100
			TextService:GetTextBoundsAsync(params)
		end)
	end
end

function Window.new(widget: any, cleaner: any, actions: Actions)
	-- Theme ------------------------------------------------------------------------

	local themed: { [any]: { [string]: Enum.StudioStyleGuideColor } } = {}
	local function useTheme(object: any, property: string, color: Enum.StudioStyleGuideColor)
		object[property] = settings().Studio.Theme:GetColor(color)
		local colors = themed[object] or {}
		themed[object] = colors
		colors[property] = color
	end
	cleaner:listen(settings().Studio.ThemeChanged, function()
		local theme = settings().Studio.Theme
		for object, colors in themed do
			for property, color in colors do
				object[property] = theme:GetColor(color)
			end
		end
	end)
	-- Also forgets what is inside, so that a theme change doesn't touch it and its memory is freed.
	local function remove(object: Instance)
		themed[object] = nil
		for _, inner in object:GetDescendants() do
			themed[inner] = nil
		end
		object:Destroy()
	end
	local function clear(parent: Instance)
		for _, child in parent:GetChildren() do
			if not child:IsA("UIListLayout") and not child:IsA("UIPadding") then
				remove(child)
			end
		end
	end

	-- Building blocks --------------------------------------------------------------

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
	local function addList(parent: Instance, gap: number, sideways: boolean?)
		local layout = Instance.new("UIListLayout") :: any
		layout.SortOrder = Enum.SortOrder.LayoutOrder
		layout.Padding = UDim.new(0, gap)
		if sideways then
			layout.FillDirection = Enum.FillDirection.Horizontal
			layout.Wraps = true
		end
		layout.Parent = parent
	end
	local function addPadding(parent: Instance, height: number, width: number?)
		local padding = Instance.new("UIPadding")
		padding.PaddingTop = UDim.new(0, height)
		padding.PaddingBottom = UDim.new(0, height)
		padding.PaddingLeft = UDim.new(0, width or height)
		padding.PaddingRight = UDim.new(0, width or height)
		padding.Parent = parent
	end
	local function round(parent: Instance)
		local corner = Instance.new("UICorner")
		corner.CornerRadius = UDim.new(0, 4)
		corner.Parent = parent
	end
	local function newArea(parent: Instance, order: number, gap: number, sideways: boolean?): any
		local area = Instance.new("Frame")
		area.BackgroundTransparency = 1
		area.Size = UDim2.fromScale(1, 0)
		area.AutomaticSize = Enum.AutomaticSize.Y
		area.LayoutOrder = order
		area.Parent = parent
		addList(area, gap, sideways)
		return area
	end
	local function newButton(text: string, parent: Instance, order: number, main: boolean, onClick: () -> ()): any
		local button = newText("TextButton", text, TITLE, parent, order)
		button.BackgroundTransparency = 0
		button.AutoButtonColor = true
		button.TextXAlignment = Enum.TextXAlignment.Center
		addPadding(button, 8)
		round(button)
		useTheme(button, "BackgroundColor3", if main then Enum.StudioStyleGuideColor.DialogMainButton else Enum.StudioStyleGuideColor.Button)
		useTheme(button, "TextColor3", if main then Enum.StudioStyleGuideColor.DialogMainButtonText else Enum.StudioStyleGuideColor.ButtonText)
		button.Activated:Connect(onClick)
		return button
	end
	local function newLink(text: string, parent: Instance, order: number, onClick: () -> ()): any
		local link = newText("TextButton", text, TEXT, parent, order)
		useTheme(link, "TextColor3", Enum.StudioStyleGuideColor.LinkText)
		link.Activated:Connect(onClick)
		return link
	end
	-- A link that is only as wide as its text, to stand next to others.
	local function newSmallLink(text: string, parent: Instance, order: number, onClick: () -> ()): any
		local link = newLink(text, parent, order, onClick)
		link.Size = UDim2.new()
		link.AutomaticSize = Enum.AutomaticSize.XY
		link.TextWrapped = false
		return link
	end
	-- A box of text the person can read or copy.
	local function newBox(parent: Instance, order: number): any
		local box = newText("TextBox", "", SMALL, parent, order, Enum.Font.Code)
		box.Visible = false
		box.ClearTextOnFocus = false
		box.TextEditable = false
		box.MultiLine = true
		return box
	end
	local function selectAll(box: any, text: string)
		-- Plugins can't write to the clipboard, so show the text already selected.
		box.Text = text
		box.Visible = true
		box:CaptureFocus()
		box.SelectionStart = 1
		box.CursorPosition = #text + 1
	end

	-- The page ---------------------------------------------------------------------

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

	local busy = false
	local checkButton = newButton("Check my game", page, 1, true, function()
		if busy then
			actions.cancel()
		else
			actions.check()
		end
	end)
	local progress = Instance.new("Frame")
	progress.Size = UDim2.new(1, 0, 0, 4)
	progress.BorderSizePixel = 0
	progress.LayoutOrder = 2
	progress.Visible = false
	progress.Parent = page
	useTheme(progress, "BackgroundColor3", Enum.StudioStyleGuideColor.InputFieldBackground)
	local progressBar = Instance.new("Frame")
	progressBar.Size = UDim2.fromScale(0, 1)
	progressBar.BorderSizePixel = 0
	progressBar.Parent = progress
	useTheme(progressBar, "BackgroundColor3", Enum.StudioStyleGuideColor.DialogMainButton)

	local alerts = newArea(page, 3, 8)
	local status = newText("TextLabel", WELCOME, 17, page, 4)
	local steps = newArea(page, 5, 16, true)
	local chips = newArea(page, 6, 6, true)
	local searchArea = newArea(page, 7, 4)
	local results = newArea(page, 8, 10)
	local footer = newArea(page, 9, 6)

	-- State of the page ------------------------------------------------------------

	local self = {}
	local view: View = { findings = {}, shown = {}, ignored = 0, undo = 0, redo = 0, checked = false }
	local filter: Report.Filter = { text = "", label = nil, inside = nil, new = false }
	local isOpen: { [string]: boolean } = {} -- By group. What the person opened stays open after the next check.
	local limit: { [string]: number } = {} -- How many places of a group are shown.
	local renderResults, renderChips

	local search = newText("TextBox", "", TEXT, searchArea, 1)
	search.PlaceholderText = "Search problems, scripts and code"
	search.ClearTextOnFocus = false
	search.BackgroundTransparency = 0
	addPadding(search, 6, 8)
	round(search)
	useTheme(search, "BackgroundColor3", Enum.StudioStyleGuideColor.InputFieldBackground)
	useTheme(search, "PlaceholderColor3", Enum.StudioStyleGuideColor.DimmedText)
	local waitingToSearch = false
	search:GetPropertyChangedSignal("Text"):Connect(function()
		filter.text = search.Text
		-- Typing fast must not build the whole list for each letter.
		if not waitingToSearch then
			waitingToSearch = true
			task.delay(0.15, function()
				waitingToSearch = false
				renderResults()
			end)
		end
	end)
	searchArea.Visible = false

	-- One problem ------------------------------------------------------------------

	local function addPlace(place: Report.Place, parent: Instance, order: number)
		local finding = place.finding
		local area = newArea(parent, order, 3)
		newLink((if finding.new then "NEW: " else "") .. Report.placeText(place), area, 1, function()
			actions.open(place)
		end)
		if finding.note then
			newText("TextLabel", finding.note, TEXT, area, 2)
		end
		if finding.code then
			newText("TextLabel", finding.code, SMALL, area, 3, Enum.Font.Code)
		end
		-- Every script the problem passes through on its way, each one a click away.
		for index, step in finding.path or {} do
			if index > 1 then
				newLink("    " .. Report.stepText(step), area, 2 + index * 2, function()
					actions.open({ target = step.target, line = step.line })
				end)
				newText("TextLabel", "    " .. step.code, SMALL, area, 3 + index * 2, Enum.Font.Code)
			end
		end
		local links = newArea(area, 1000, 14, true)
		local box = newBox(area, 1001)
		if place.line and actions.canFix(finding) then
			local confirm = newArea(area, 1002, 14, true)
			confirm.Visible = false
			newSmallLink("Fix it", links, 1, function()
				box.Text = finding.fix
				box.Visible, confirm.Visible = true, true
			end)
			newSmallLink("Apply this fix", confirm, 1, function()
				actions.fix({ finding })
			end)
			newSmallLink("Cancel", confirm, 2, function()
				box.Visible, confirm.Visible = false, false
			end)
		end
		if place.line and finding.script then
			newSmallLink("Ask your AI", links, 2, function()
				local question = actions.askAI(place)
				if question then
					selectAll(box, question)
					self.say("Press Ctrl+C (Cmd+C on Mac), then paste it into your AI.")
				end
			end)
		end
		newSmallLink("Ignore", links, 3, function()
			actions.ignore(finding)
		end)
	end

	-- One kind of problem ----------------------------------------------------------

	local function addGroup(group: Report.Group, order: number)
		local card = Instance.new("Frame")
		card.Size = UDim2.fromScale(1, 0)
		card.AutomaticSize = Enum.AutomaticSize.Y
		card.BorderSizePixel = 0
		card.LayoutOrder = order
		card.Parent = results
		useTheme(card, "BackgroundColor3", Enum.StudioStyleGuideColor.InputFieldBackground)
		addList(card, 6)
		addPadding(card, 10)
		round(card)

		local tag = newText("TextLabel", `{group.label} ({#group.places})`, SMALL, card, 1, Enum.Font.SourceSansBold)
		tag.TextColor3 = WHITE
		themed[tag] = nil -- The tag keeps white text in every theme.
		tag.BackgroundTransparency = 0
		tag.BackgroundColor3 = LABEL_COLORS[group.label]
		tag.Size = UDim2.new()
		tag.AutomaticSize = Enum.AutomaticSize.XY
		tag.TextWrapped = false
		addPadding(tag, 2, 6)
		round(tag)

		local title = newText("TextButton", "", TITLE, card, 2, Enum.Font.SourceSansBold)
		local body: any = nil
		-- The inside is only built when it's opened. A big game can have thousands of places.
		local function setOpen(open: boolean)
			isOpen[group.key] = open
			title.Text = (if open then "▼ " else "▶ ") .. group.title
			if body then
				remove(body)
				body = nil
			end
			if not open then
				return
			end
			body = newArea(card, 3, 8)
			newText("TextLabel", group.why, TEXT, body, 1)
			newText("TextLabel", "What to do: " .. group.todo, TEXT, body, 2)
			local meet = group.meet
			if meet then
				newLink(Report.meetText(meet), body, 3, function()
					actions.open(meet)
				end)
			end
			local fixable = {}
			for _, place in group.places do
				if place.line and actions.canFix(place.finding) then
					table.insert(fixable, place.finding)
				end
			end
			if #fixable > 1 then
				local confirm = newArea(body, 5, 14, true)
				confirm.Visible = false
				newLink(`Fix all {#fixable}`, body, 4, function()
					confirm.Visible = true
				end)
				newText("TextLabel", `This changes up to {#fixable} scripts. "Fix it" under each place shows what it does. You can undo it.`, TEXT, confirm, 1)
				newSmallLink(`Apply {#fixable} fixes`, confirm, 2, function()
					actions.fix(fixable)
				end)
				newSmallLink("Cancel", confirm, 3, function()
					confirm.Visible = false
				end)
			end
			local shown = limit[group.key] or PLACES_SHOWN
			for index, place in group.places do
				if index > shown then
					newLink(`Show more ({#group.places - shown} left)`, body, 10 + index, function()
						limit[group.key] = shown + PLACES_SHOWN
						setOpen(true)
					end)
					break
				end
				addPlace(place, body, 10 + index)
			end
		end
		title.Activated:Connect(function()
			setOpen(not isOpen[group.key])
		end)
		if isOpen[group.key] == nil then
			isOpen[group.key] = order <= OPEN_AT_FIRST
		end
		setOpen(isOpen[group.key])
	end

	-- What is shown now, in the order of the page.
	local places: { Report.Place } = {}
	local lastPlace = 0

	function renderResults()
		clear(results)
		local shown = {}
		for _, finding in view.shown do
			if Report.matches(finding, filter) then
				table.insert(shown, finding)
			end
		end
		places, lastPlace = {}, 0
		for order, group in Report.group(shown) do
			addGroup(group, order)
			for _, place in group.places do
				table.insert(places, place)
			end
		end
		if #shown == 0 and #view.shown > 0 then
			newText("TextLabel", "Nothing here matches. Clear the search or choose All.", TEXT, results, 1)
		end
	end

	-- Buttons to show one kind of problem -------------------------------------------

	local function addChip(text: string, order: number, color: Color3?, on: boolean, onClick: () -> ())
		local chip = newText("TextButton", text, SMALL, chips, order, if on then Enum.Font.SourceSansBold else nil)
		chip.Size = UDim2.new()
		chip.AutomaticSize = Enum.AutomaticSize.XY
		chip.TextWrapped = false
		chip.BackgroundTransparency = 0
		addPadding(chip, 3, 8)
		round(chip)
		if on and color then
			themed[chip] = nil
			chip.TextColor3, chip.BackgroundColor3 = WHITE, color
		else
			useTheme(chip, "BackgroundColor3", if on then Enum.StudioStyleGuideColor.DialogMainButton else Enum.StudioStyleGuideColor.Button)
			useTheme(chip, "TextColor3", if on then Enum.StudioStyleGuideColor.DialogMainButtonText else Enum.StudioStyleGuideColor.ButtonText)
		end
		chip.Activated:Connect(onClick)
	end
	function renderChips()
		clear(chips)
		local counts = Report.count(view.shown)
		local new = 0
		for _, finding in view.shown do
			new += if finding.new then 1 else 0
		end
		-- A filter that no longer has anything would leave an empty page.
		local exists = false
		for _, entry in counts do
			exists = exists or entry.label == filter.label
		end
		if not exists then
			filter.label = nil
		end
		filter.new = filter.new and new > 0
		if #view.shown == 0 then
			return
		end
		local function choose(label: string?, onlyNew: boolean)
			filter.label, filter.new = label, onlyNew
			renderChips()
			renderResults()
		end
		addChip(`All {#view.shown}`, 1, nil, filter.label == nil and not filter.new, function()
			choose(nil, false)
		end)
		if new > 0 then
			addChip(`New {new}`, 2, nil, filter.new, function()
				choose(nil, true)
			end)
		end
		for index, entry in counts do
			addChip(`{entry.label} {entry.count}`, 2 + index, LABEL_COLORS[entry.label], filter.label == entry.label, function()
				choose(entry.label, false)
			end)
		end
	end

	-- Below the results ------------------------------------------------------------

	local reportBox
	local copyLink = newLink("Copy report", footer, 1, function()
		selectAll(reportBox, actions.report())
		self.say("Press Ctrl+C (Cmd+C on Mac) to copy the report.")
	end)
	reportBox = newBox(footer, 2)
	local ignoredLink = newLink("", footer, 3, function()
		actions.showIgnored()
	end)
	local settingsArea = newArea(footer, 5, 6)
	settingsArea.Visible = false
	newLink("Settings", footer, 4, function()
		settingsArea.Visible = not settingsArea.Visible
	end)
	for index, option in {
		{ name = "watch", text = "Check again by itself when a script changes" },
		{ name = "models", text = "Warn me when a model I add has hidden code" },
		{ name = "playtest", text = "Collect errors and wrong spawns during playtests" },
	} do
		local link
		local function show()
			link.Text = (if actions.getSetting(option.name) then "☑ " else "☐ ") .. option.text
		end
		link = newLink("", settingsArea, index, function()
			actions.setSetting(option.name, not actions.getSetting(option.name))
			show()
		end)
		show()
	end
	newText("TextLabel", "You can choose keys for checking and for the next problem in File > Customize Shortcuts.", SMALL, settingsArea, 10)
	local selectionOn = false
	local selectionLink
	selectionLink = newLink("☐ Only what is selected in the Explorer", searchArea, 2, function()
		selectionOn = not selectionOn
		selectionLink.Text = (if selectionOn then "☑" else "☐") .. " Only what is selected in the Explorer"
		actions.selectionOnly(selectionOn)
	end)
	copyLink.Visible, ignoredLink.Visible = false, false

	-- What the plugin can do with the window -----------------------------------------

	function self.say(text: string)
		status.Text = text
	end

	-- `part` is how much is done, from 0 to 1.
	function self.setBusy(on: boolean, part: number?)
		busy = on
		checkButton.Text = if on then "Cancel" else "Check my game"
		progress.Visible = on
		progressBar.Size = UDim2.fromScale(math.clamp(part or 0, 0, 1), 1)
	end

	function self.show(new: View)
		view = new
		searchArea.Visible = #view.shown > 0
		copyLink.Visible = #view.shown > 0
		reportBox.Visible = false
		ignoredLink.Visible = view.ignored > 0
		ignoredLink.Text = `{view.ignored} ignored. Show them again`
		clear(steps)
		if view.undo > 0 then
			newSmallLink("Undo last fix", steps, 1, actions.undo)
		end
		if view.redo > 0 then
			newSmallLink("Redo", steps, 2, actions.redo)
		end
		renderChips()
		renderResults()
	end

	-- Only shows what is inside these objects, or everything without them.
	function self.setInside(objects: { Instance }?)
		filter.inside = objects
		renderResults()
	end

	-- Opens the next problem on the page, or the one before it.
	function self.step(by: number)
		if #places == 0 then
			self.say("There is no problem to go to. Check your game first.")
			return
		end
		local index = if lastPlace == 0 and by < 0 then #places - 1 else lastPlace - 1 + by
		lastPlace = index % #places + 1
		local place = places[lastPlace]
		self.say(`{lastPlace} of {#places}: {place.finding.title}`)
		actions.open(place)
	end

	-- A message with buttons at the top of the page. It stays until the person answers it.
	function self.alert(title: string, text: string, buttons: { { text: string, onClick: (() -> ())? } })
		local card = Instance.new("Frame")
		card.Size = UDim2.fromScale(1, 0)
		card.AutomaticSize = Enum.AutomaticSize.Y
		card.BorderSizePixel = 0
		card.BackgroundColor3 = LABEL_COLORS["Hidden code"]
		card.LayoutOrder = -#alerts:GetChildren()
		card.Parent = alerts
		addList(card, 6)
		addPadding(card, 10)
		round(card)
		for order, line in { title, text } do
			local label = newText("TextLabel", line, if order == 1 then TITLE else TEXT, card, order, if order == 1 then Enum.Font.SourceSansBold else nil)
			label.TextColor3 = WHITE
			themed[label] = nil
		end
		local row = newArea(card, 3, 8, true)
		for order, button in buttons do
			local link = newButton(button.text, row, order, false, function()
				remove(card)
				if button.onClick then
					button.onClick()
				end
			end)
			link.TextSize = TEXT
			link.Size = UDim2.new()
			link.AutomaticSize = Enum.AutomaticSize.XY
			link.TextWrapped = false
		end
	end

	return self
end

return Window
