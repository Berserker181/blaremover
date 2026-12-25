-- Everything the person sees. It shows what it is given, and tells the plugin what was clicked.

local TextService = game:GetService("TextService")

local Fixes = require("./Fixes")
local Report = require("./Report")

local Window = {}

local PLACES_SHOWN, KINDS_SHOWN = 20, 30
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
	askAI: (place: any) -> string?,
	ignore: (findings: { any }) -> (),
	showIgnored: () -> (),
	select: (places: { any }) -> (),
	turnOff: (rule: string, title: string, off: boolean) -> (),
	report: (findings: { any }) -> string,
	details: () -> string,
	saveView: (view: any) -> (),
	removeView: (name: string) -> (),
	exportSettings: () -> string,
	importSettings: (text: string) -> (),
	getSetting: (name: string) -> boolean,
	setSetting: (name: string, value: boolean) -> (),
	selectionOnly: (on: boolean) -> (),
}
-- `off` has the checks that are turned off, and `views` the saved searches.
export type View = { shown: { any }, ignored: number, undo: number, redo: number, off: { { rule: string, title: string } }, views: { any } }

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
	local advice = newArea(page, 5, 0)
	local steps = newArea(page, 6, 16, true)
	local chips = newArea(page, 7, 6, true)
	local searchArea = newArea(page, 8, 6)
	local results = newArea(page, 9, 10)
	local footer = newArea(page, 10, 6)

	-- State of the page ------------------------------------------------------------

	local self = {}
	local view: View = { shown = {}, ignored = 0, undo = 0, redo = 0, off = {}, views = {} }
	local filter: Report.Filter = { text = "", label = nil, labels = nil, inside = nil, only = nil, new = false, fixable = false }
	local openScript: Instance? = nil -- The script whose tab is in front.
	local activeView: string? = nil -- The name of the preset or saved search that is on.
	local isOpen: { [string]: boolean } = {} -- By group. What the person opened stays open after the next check.
	local limit: { [string]: number } = {} -- How many places of a group are shown.
	local kindsShown = KINDS_SHOWN
	local newBefore: { [string]: boolean } = {} -- The new problems that were on the page already.
	-- Which fixes are being looked at. An update of the list must not close them.
	local isPreviewing: { [string]: boolean } = {}
	local countOfKey: { [string]: number } = {}
	local matching: { any } = {} -- The findings that fit the filter.
	local renderResults, renderChips, renderViews

	local search = newText("TextBox", "", TEXT, searchArea, 1)
	search.PlaceholderText = "Search problems, scripts and code"
	search.ClearTextOnFocus = false
	search.BackgroundTransparency = 0
	addPadding(search, 6, 8)
	round(search)
	useTheme(search, "BackgroundColor3", Enum.StudioStyleGuideColor.InputFieldBackground)
	useTheme(search, "PlaceholderColor3", Enum.StudioStyleGuideColor.DimmedText)
	local waitingToSearch = false
	local viewsArea = newArea(searchArea, 2, 6, true)
	search:GetPropertyChangedSignal("Text"):Connect(function()
		if filter.text == search.Text then
			return
		end
		filter.text = search.Text
		-- Typing fast must not build the whole list for each letter.
		if not waitingToSearch then
			waitingToSearch = true
			task.delay(0.15, function()
				waitingToSearch = false
				renderViews()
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
		if finding.fixable then
			local confirm = newArea(area, 1002, 14, true)
			-- The same code can be in a script twice.
			local key = Report.key(finding)
			countOfKey[key] = (countOfKey[key] or 0) + 1
			key ..= "#" .. countOfKey[key]
			local function setPreview(on: boolean)
				isPreviewing[key] = if on then true else nil
				if on then
					box.Text = Fixes.preview(finding.edits)
				end
				box.Visible, confirm.Visible = on, on
			end
			setPreview(isPreviewing[key] == true)
			newSmallLink("Fix it", links, 1, function()
				setPreview(true)
			end)
			newSmallLink("Apply this fix", confirm, 1, function()
				isPreviewing[key] = nil
				actions.fix({ finding })
			end)
			newSmallLink("Cancel", confirm, 2, function()
				setPreview(false)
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
			actions.ignore({ finding })
		end)
	end

	-- A link that shows what will happen, and asks once more.
	local function addFixAll(findings: { any }, what: string, parent: Instance, order: number)
		local area = newArea(parent, order, 4)
		local confirm = newArea(area, 2, 14, true)
		confirm.Visible = false
		newLink(`Fix all {#findings}{what}`, area, 1, function()
			confirm.Visible = true
		end)
		newText("TextLabel", `This changes up to {#findings} places in your scripts. "Fix it" under each place shows what it does. You can undo it.`, TEXT, confirm, 1)
		newSmallLink(`Apply {#findings} fixes`, confirm, 2, function()
			actions.fix(findings)
		end)
		newSmallLink("Cancel", confirm, 3, function()
			confirm.Visible = false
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
				if place.finding.fixable then
					table.insert(fixable, place.finding)
				end
			end
			if #fixable > 1 then
				addFixAll(fixable, "", body, 4)
			end
			local all = newArea(body, 5, 14, true)
			if #group.places > 1 then
				newSmallLink(`Select all {#group.places}`, all, 1, function()
					actions.select(group.places)
				end)
				newSmallLink(`Ignore all {#group.places}`, all, 2, function()
					local findings = {}
					for _, place in group.places do
						table.insert(findings, place.finding)
					end
					actions.ignore(findings)
				end)
			end
			newSmallLink("Turn this check off", all, 3, function()
				actions.turnOff(group.places[1].finding.rule, group.title, true)
			end)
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
		table.clear(countOfKey)
		local shown, fixable = {}, {}
		for _, finding in view.shown do
			if Report.matches(finding, filter) then
				table.insert(shown, finding)
				if finding.fixable then
					table.insert(fixable, finding)
				end
			end
		end
		matching = shown
		places, lastPlace = {}, 0
		local groups = Report.group(shown)
		local kindsWithFix = 0
		for order, group in groups do
			if order <= kindsShown then
				addGroup(group, order)
			end
			local hasFix = false
			for _, place in group.places do
				table.insert(places, place)
				hasFix = hasFix or place.finding.fixable
			end
			kindsWithFix += if hasFix then 1 else 0
		end
		if kindsWithFix > 1 then
			addFixAll(fixable, " problems that have a fix", results, 0)
		end
		if #groups > kindsShown then
			newLink(`Show more kinds ({#groups - kindsShown} left)`, results, #groups + 1, function()
				kindsShown += KINDS_SHOWN
				renderResults()
			end)
		end
		if #shown == 0 and #view.shown > 0 then
			newText("TextLabel", "Nothing here matches. Clear the search or choose All.", TEXT, results, 1)
		end
	end

	-- Buttons to show one kind of problem -------------------------------------------

	local function addChip(parent: Instance, text: string, order: number, color: Color3?, on: boolean, onClick: () -> ())
		local chip = newText("TextButton", text, SMALL, parent, order, if on then Enum.Font.SourceSansBold else nil)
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
		local new, fixable, inScript = 0, 0, 0
		for _, finding in view.shown do
			new += if finding.new then 1 else 0
			fixable += if finding.fixable then 1 else 0
			inScript += if openScript and finding.target == openScript then 1 else 0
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
		filter.fixable = filter.fixable and fixable > 0
		filter.only = if filter.only and inScript > 0 then openScript else nil
		if #view.shown == 0 then
			return
		end
		-- One of these at a time. A saved search can have more.
		local function choose(part: { label: string?, new: boolean?, fixable: boolean?, only: Instance? })
			filter.label, filter.labels, filter.new, filter.fixable, filter.only = part.label, nil, part.new == true, part.fixable == true, part.only
			activeView = nil
			renderChips()
			renderViews()
			renderResults()
		end
		addChip(chips, `All {#view.shown}`, 1, nil, not (filter.label or filter.labels or filter.new or filter.fixable or filter.only), function()
			choose({})
		end)
		if inScript > 0 then
			addChip(chips, `Open script {inScript}`, 2, nil, filter.only ~= nil, function()
				choose({ only = openScript })
			end)
		end
		if new > 0 then
			addChip(chips, `New {new}`, 3, nil, filter.new, function()
				choose({ new = true })
			end)
		end
		if fixable > 0 then
			addChip(chips, `Can be fixed {fixable}`, 4, nil, filter.fixable == true, function()
				choose({ fixable = true })
			end)
		end
		for index, entry in counts do
			addChip(chips, `{entry.label} {entry.count}`, 4 + index, LABEL_COLORS[entry.label], filter.label == entry.label, function()
				choose({ label = entry.label })
			end)
		end
	end

	-- Presets and saved searches -----------------------------------------------------

	local function useView(chosen: any?)
		activeView = if chosen then chosen.name else nil
		filter.text = if chosen then chosen.text else ""
		filter.label, filter.only = nil, nil
		filter.labels = if chosen and #chosen.labels > 0 then chosen.labels else nil
		filter.new, filter.fixable = chosen ~= nil and chosen.new, chosen ~= nil and chosen.fixable
		search.Text = filter.text
		renderChips()
		renderViews()
		renderResults()
	end
	function renderViews()
		clear(viewsArea)
		local isSaved = false
		local function addView(one: any, order: number): boolean
			local isOn = activeView == one.name and filter.text == one.text
			addChip(viewsArea, one.name, order, nil, isOn, function()
				useView(if isOn then nil else one)
			end)
			return isOn
		end
		local isPreset = false
		for order, one in Report.PRESETS do
			isPreset = addView(one, order) or isPreset
		end
		for index, one in view.views do
			isSaved = addView(one, 10 + index) or isSaved
		end
		if isSaved then
			newSmallLink("Remove this saved search", viewsArea, 100, function()
				actions.removeView(activeView :: string)
				useView(nil)
			end)
		elseif not isPreset and (filter.text ~= "" or filter.label or filter.labels or filter.new or filter.fixable) then
			newSmallLink("Save this search", viewsArea, 100, function()
				local labels = if filter.label then { filter.label } else filter.labels or {}
				local parts = { filter.text, table.concat(labels, ", "), if filter.new then "New" else "", if filter.fixable then "Can be fixed" else "" }
				for index = #parts, 1, -1 do
					if parts[index] == "" then
						table.remove(parts, index)
					end
				end
				activeView = table.concat(parts, ", ")
				actions.saveView({ name = activeView, text = filter.text, labels = labels, new = filter.new, fixable = filter.fixable == true })
			end)
		end
	end

	-- Below the results ------------------------------------------------------------

	local reportBox
	local copyLink = newLink("Copy report", footer, 1, function()
		selectAll(reportBox, actions.report(matching))
		self.say("Press Ctrl+C (Cmd+C on Mac) to copy the report.")
	end)
	reportBox = newBox(footer, 2)
	local ignoredLink = newLink("", footer, 3, function()
		actions.showIgnored()
	end)
	local detailsBox
	newLink("Copy details for help", footer, 6, function()
		selectAll(detailsBox, actions.details())
		self.say("Press Ctrl+C (Cmd+C on Mac), then paste it where you ask for help. It has no code and no names from your game.")
	end)
	detailsBox = newBox(footer, 7)
	local settingsArea = newArea(footer, 5, 6)
	settingsArea.Visible = false
	newLink("Settings", footer, 4, function()
		settingsArea.Visible = not settingsArea.Visible
	end)
	local showSettings: { () -> () } = {}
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
		table.insert(showSettings, show)
	end
	local offArea = newArea(settingsArea, 8, 4)
	local settingsBox
	newLink("Copy my settings, saved searches and ignored problems", settingsArea, 11, function()
		selectAll(settingsBox, actions.exportSettings())
		self.say("Press Ctrl+C (Cmd+C on Mac), then paste it on the other computer.")
	end)
	settingsBox = newBox(settingsArea, 12)
	local pasteArea = newArea(settingsArea, 14, 4)
	pasteArea.Visible = false
	local pasteBox = newBox(pasteArea, 1)
	pasteBox.Visible, pasteBox.TextEditable = true, true
	pasteBox.PlaceholderText = ""
	pasteBox.BackgroundTransparency = 0
	addPadding(pasteBox, 6, 8)
	useTheme(pasteBox, "BackgroundColor3", Enum.StudioStyleGuideColor.InputFieldBackground)
	newLink("Paste settings from another computer", settingsArea, 13, function()
		pasteArea.Visible = true
		pasteBox:CaptureFocus()
	end)
	newSmallLink("Use these settings", pasteArea, 2, function()
		actions.importSettings(pasteBox.Text)
	end)
	newText("TextLabel", "You can choose keys for checking, searching, undo and the next problem in File > Customize Shortcuts.", SMALL, settingsArea, 10)
	local selectionOn = false
	local selectionLink
	selectionLink = newLink("☐ Only what is selected in the Explorer", searchArea, 3, function()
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

	-- Opens the kinds of problems that just came up, and returns those problems.
	local function openNew(): { any }
		local arrived, new = {}, {}
		for _, finding in view.shown do
			if finding.new then
				local key = Report.key(finding)
				new[key] = true
				if not newBefore[key] then
					table.insert(arrived, finding)
				end
			end
		end
		newBefore = new
		for index, finding in arrived do
			if index <= OPEN_AT_FIRST then
				isOpen[Report.groupKey(finding)] = true
			end
		end
		return arrived
	end

	-- Shows all this. Returns the problems that weren't there before.
	function self.show(new: View): { any }
		view = new
		local arrived = openNew()
		searchArea.Visible = #view.shown > 0
		copyLink.Visible = #view.shown > 0
		reportBox.Visible = false
		ignoredLink.Visible = view.ignored > 0
		ignoredLink.Text = `{view.ignored} ignored. Show them again`
		for _, showSetting in showSettings do
			showSetting()
		end
		clear(offArea)
		for index, check in view.off do
			newText("TextLabel", `Turned off: {check.title}`, TEXT, offArea, index * 2)
			newLink("Turn on again", offArea, index * 2 + 1, function()
				actions.turnOff(check.rule, check.title, false)
			end)
		end
		clear(advice)
		local first = Report.advice(view.shown)
		if first then
			newLink(first.text, advice, 1, function()
				if first.fixable then
					useView({ name = "", text = "", labels = {}, new = false, fixable = true })
				else
					actions.open(first.place)
				end
			end)
		end
		clear(steps)
		if view.undo > 0 then
			newSmallLink("Undo last fix", steps, 1, actions.undo)
		end
		if view.redo > 0 then
			newSmallLink("Redo", steps, 2, actions.redo)
		end
		renderChips()
		renderViews()
		renderResults()
		return arrived
	end

	-- Says which script is open now.
	function self.setOpenScript(script: Instance?)
		if script == openScript then
			return
		end
		openScript = script
		local wasOnly = filter.only ~= nil
		renderChips()
		if wasOnly then
			renderResults()
		end
	end

	function self.search()
		if searchArea.Visible then
			search:CaptureFocus()
		else
			self.say("There is nothing to search yet. Check your game first.")
		end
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

	-- A message with buttons at the top of the page. It stays until the person answers it, or until the
	-- function that this returns is called.
	function self.alert(title: string, text: string, buttons: { { text: string, onClick: (() -> ())? } }): () -> ()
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
		return function()
			if card.Parent then
				remove(card)
			end
		end
	end

	return self
end

return Window
