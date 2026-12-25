-- The window: the bar at the top with the pages and the main button, messages, progress, and one page at a time.
-- It shows what it is given, and tells the plugin what was clicked.

local TextService = game:GetService("TextService")

local Controls = require("./Controls")
local HelpPage = require("./HelpPage")
local Look = require("./Look")
local ProblemsPage = require("./ProblemsPage")
local SettingsPage = require("./SettingsPage")

local Window = {}

-- From this width on, the main button stands next to the pages. Lines of text don't get longer than PAGE_WIDTH.
-- Under TIGHT the names of the pages come closer together, to stay on one line.
local WIDE, PAGE_WIDTH, TIGHT = 460, 680, 250
local EDGE = 12

-- What the window asks the plugin to do.
export type Actions = {
	check: () -> (),
	cancel: () -> (),
	undo: () -> (),
	redo: () -> (),
	open: (place: any) -> boolean, -- Whether it could be opened.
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
	getSetting: (name: string) -> any,
	setSetting: (name: string, value: any) -> (),
	selectionOnly: (on: boolean) -> (),
}
-- `off` has the checks that are turned off, `views` the saved searches, and `note` a few words about this update.
export type View = {
	shown: { any },
	ignored: number,
	scripts: number,
	unread: number,
	undo: number,
	redo: number,
	off: { { rule: string, title: string } },
	views: { any },
	note: string?,
	tellsNew: boolean?, -- Whether the note names the problems that weren't there before.
}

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

function Window.new(widget: any, cleaner: any, given: Actions)
	local self = {}
	widget.ZIndexBehavior = Enum.ZIndexBehavior.Sibling
	local look = Look.new(cleaner)

	local root = Instance.new("Frame")
	root.Size = UDim2.fromScale(1, 1)
	root.BorderSizePixel = 0
	root.LayoutOrder = 1
	look.paint(root, "BackgroundColor3", "window")
	root.Parent = widget
	local layer = Instance.new("Frame")
	layer.Size = UDim2.fromScale(1, 1)
	layer.BackgroundTransparency = 1
	layer.LayoutOrder = 2
	layer.ZIndex = 2
	layer.Parent = widget
	local controls = Controls.new(look, layer)
	controls.list(root, 0)

	-- The bar at the top, which stays when the page scrolls ------------------------------

	local bar = controls.area(root, 1, 8)
	bar.AutomaticSize = Enum.AutomaticSize.Y
	local barPadding = controls.pad(bar, 8, EDGE)
	local tabs = controls.area(bar, 1, 18, true)
	local tabGap = tabs:FindFirstChildOfClass("UIListLayout")
	local busy = false
	local current = "Problems"
	local checkButton = controls.button("Check my game", "main", bar, 2, function()
		if busy then
			given.cancel()
		else
			given.check()
		end
	end)
	controls.divider(root, 2)

	local work = controls.area(root, 3, 6)
	local workPadding = controls.pad(work, 8, EDGE)
	work.Visible = false
	local workText = controls.small("", work, 1)
	local track = Instance.new("Frame")
	track.Size = UDim2.new(1, 0, 0, 4)
	track.BorderSizePixel = 0
	track.ClipsDescendants = true
	track.LayoutOrder = 2
	track.Parent = work
	look.paint(track, "BackgroundColor3", "line")
	local progress = Instance.new("Frame")
	progress.BorderSizePixel = 0
	progress.Parent = track
	look.paint(progress, "BackgroundColor3", "link")

	-- As high as the message, but never more than half of the window. Then it scrolls.
	local messageRoom, messageArea = controls.scroller(root, 0)
	messageRoom.Name = "Messages"
	messageRoom.LayoutOrder = 4
	messageRoom.Visible = false
	local function fitMessage()
		messageRoom.Size = UDim2.new(1, 0, 0, math.min(messageArea.AbsoluteSize.Y, math.max(80, root.AbsoluteSize.Y // 2)))
	end
	messageArea:GetPropertyChangedSignal("AbsoluteSize"):Connect(fitMessage)
	local messagePadding = controls.pad(messageArea, 8, EDGE)

	-- Messages ---------------------------------------------------------------------------

	local message: any, messageKind: string? = nil, nil
	function self.hush()
		if message then
			look.remove(message)
			message = nil
			messageRoom.Visible = false
		end
	end
	-- `kind` is info, success, warning or error. It stays until the next one, so that
	-- nobody has to be quick to read it. `offer` is something to do about it.
	function self.say(text: string, kind: string?, offer: Controls.Offer?)
		self.hush()
		controls.hideTip()
		messageKind = kind
		message = controls.message(kind or "info", text, messageArea, 1, offer, self.hush)
		messageRoom.Visible = true
	end

	-- Pages ------------------------------------------------------------------------------

	local body = Instance.new("Frame")
	body.BackgroundTransparency = 1
	body.Size = UDim2.fromScale(1, 0)
	body.LayoutOrder = 5
	body.Parent = root
	local fill = Instance.new("UIFlexItem")
	fill.FlexMode = Enum.UIFlexMode.Fill
	fill.Parent = body

	local function applyLooks()
		look.setMotion(given.getSetting("motion"))
		look.setTextSize(given.getSetting("textSize"))
		controls.setTips(given.getSetting("tips"))
	end
	applyLooks()
	self.applySettings = applyLooks
	local view: View? = nil
	local pages: { [string]: any } = {}
	local placeSides, renderTabs, refreshHidden
	local isTight = false
	local actions: any = table.clone(given :: any)
	function actions.setSetting(name: string, value: any)
		given.setSetting(name, value)
		applyLooks()
		if name == "textSize" then
			placeSides()
			refreshHidden()
		end
	end
	-- What was ignored isn't kept anywhere else.
	function actions.showIgnored()
		local count = if view then view.ignored else 0
		controls.ask("Show ignored problems again?", `Everything that you ignored in this game comes back to the list: {count}.`, "Show them", given.showIgnored)
	end

	local makers = { Problems = ProblemsPage, Settings = SettingsPage, Help = HelpPage }
	local paddings: { any } = {}
	function placeSides()
		local width = root.AbsoluteSize.X
		local side = math.max(EDGE, math.floor((width - PAGE_WIDTH) / 2))
		for _, padding in paddings do
			padding.PaddingLeft, padding.PaddingRight = UDim.new(0, side), UDim.new(0, side)
		end
		for _, padding in { barPadding, workPadding, messagePadding } do
			padding.PaddingLeft, padding.PaddingRight = UDim.new(0, side), UDim.new(0, side)
		end
		fitMessage()
		local wasTight = isTight
		isTight = width < TIGHT * look.scale()
		tabGap.Padding = UDim.new(0, if isTight then 10 else 18)
		if wasTight ~= isTight then
			renderTabs()
		end
		-- Next to each other when there is room, and below each other when there isn't.
		local isWide = width >= WIDE * look.scale()
		local list = bar:FindFirstChildOfClass("UIListLayout")
		list.FillDirection = if isWide then Enum.FillDirection.Horizontal else Enum.FillDirection.Vertical
		tabs.Size = if isWide then UDim2.new(0.6, 0, 0, 0) else UDim2.fromScale(1, 0)
		checkButton.Size = if isWide then UDim2.new(0.4, -8, 0, 0) else UDim2.fromScale(1, 0)
		checkButton.AutomaticSize = Enum.AutomaticSize.Y
	end
	-- Settings and help are only built when somebody looks at them.
	local function open(name: string): any
		local page = pages[name]
		if not page then
			local frame, inside = controls.scroller(body, 12)
			table.insert(paddings, controls.pad(inside, EDGE))
			page = { frame = frame, content = makers[name].new(inside, look, controls, actions, self.say) }
			pages[name] = page
			placeSides()
			if view then
				page.content.show(view)
			end
		end
		return page
	end

	function renderTabs()
		look.clear(tabs)
		for order, name in { "Problems", "Settings", "Help" } do
			local isOn = name == current
			local count = if name == "Problems" and not isTight and view and #view.shown > 0 then ` ({#view.shown})` else ""
			local tab = controls.tab(name .. count, tabs, order, isOn, function()
				-- Good news is old news on another page. An error isn't.
				if messageKind == "success" then
					self.hush()
				end
				self.go(name)
			end)
			look.size(tab, if isTight then "small" else "text")
		end
	end
	-- Opens "Problems", "Settings" or "Help".
	function self.go(name: string)
		controls.hideTip()
		current = name
		local page = open(name)
		for other, one in pages do
			one.frame.Visible = other == name
		end
		if page.isStale and view then
			page.content.show(view)
		end
		page.isStale = false
		renderTabs()
	end
	-- Studio doesn't always measure texts on a hidden page, and doesn't always draw the cards that were built there.
	-- So a page that changed while it was hidden is built again when it's shown.
	function refreshHidden()
		for name, page in pages do
			page.isStale = page.isStale or name ~= current
		end
	end
	-- Shows the list from its top, for example after a new check.
	function self.goToTop()
		self.go("Problems")
		pages.Problems.frame.CanvasPosition = Vector2.zero
	end
	self.go("Problems")
	root:GetPropertyChangedSignal("AbsoluteSize"):Connect(placeSides)

	-- What the plugin can do with the window ------------------------------------------------

	local waiting: any = nil
	-- `part` is how much is done, from 0 to 1, or nil if nobody can know. `text` says what is going on.
	function self.setBusy(on: boolean, part: number?, text: string?)
		if on and not busy then
			self.hush()
		end
		busy = on
		checkButton.Text = if on then "Cancel" else "Check my game"
		work.Visible = on
		workText.Text = text or ""
		if waiting and (not on or part) then
			waiting:Cancel()
			waiting = nil
		end
		if not on then
			progress.Size = UDim2.fromScale(0, 1)
		elseif part then
			progress.Position = UDim2.new()
			look.move(progress, 0.2, { Size = UDim2.fromScale(math.clamp(part, 0, 1), 1) })
		elseif not waiting then
			progress.Size, progress.Position = UDim2.fromScale(0.3, 1), UDim2.fromScale(-0.3, 0)
			waiting = look.move(progress, 1.2, { Position = UDim2.fromScale(1, 0) }, true)
			if not waiting then
				progress.Position = UDim2.new()
			end
		end
	end

	function self.show(new: View)
		view = new
		for _, page in pages do
			page.content.show(new)
		end
		refreshHidden()
		renderTabs()
	end

	local problems = pages.Problems.content
	self.setOpenScript = problems.setOpenScript
	self.setInside = problems.setInside
	self.step = problems.step
	function self.search()
		self.go("Problems")
		if not problems.search() then
			self.say("There is nothing to search yet. Check your game first.")
		end
	end
	-- Returns a function that takes the message away again.
	function self.alert(title: string, text: string, buttons: { any }): () -> ()
		self.go("Problems")
		return problems.alert(title, text, buttons)
	end

	return self
end

return Window
