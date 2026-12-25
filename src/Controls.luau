-- The building blocks of the window: texts, buttons, switches, tips and questions. They know nothing about problems.

local Controls = {}

local ROUND = 6
local TALL = 1e5
local SECONDS_TO_TIP, TIP_WIDTH = 0.5, 260
-- Characters that every font has.
local BADGES = { info = "i", success = "✓", warning = "!", error = "!" }

-- What a message can offer to do.
export type Offer = { text: string, onClick: () -> () }

-- `look` is from Look.new. `layer` lies over the whole window, for tips and questions.
function Controls.new(look: any, layer: any)
	local self = {}

	-- Arranging --------------------------------------------------------------------

	function self.list(parent: Instance, gap: number, sideways: boolean?): any
		local layout = Instance.new("UIListLayout") :: any
		layout.SortOrder = Enum.SortOrder.LayoutOrder
		layout.Padding = UDim.new(0, gap)
		if sideways then
			layout.FillDirection = Enum.FillDirection.Horizontal
			layout.ItemLineAlignment = Enum.ItemLineAlignment.Center
			layout.Wraps = true
		end
		layout.Parent = parent
		return layout
	end
	function self.pad(parent: Instance, height: number, width: number?): any
		local padding = Instance.new("UIPadding")
		padding.PaddingTop = UDim.new(0, height)
		padding.PaddingBottom = UDim.new(0, height)
		padding.PaddingLeft = UDim.new(0, width or height)
		padding.PaddingRight = UDim.new(0, width or height)
		padding.Parent = parent
		return padding
	end
	function self.round(parent: Instance, size: number?)
		local corner = Instance.new("UICorner")
		corner.CornerRadius = UDim.new(0, size or ROUND)
		corner.Parent = parent
	end
	function self.outline(parent: Instance, color: string): any
		local stroke = Instance.new("UIStroke")
		stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
		look.paint(stroke, "Color", color)
		stroke.Parent = parent
		return stroke
	end
	-- As wide as its parent and as high as what is inside. `sideways` puts things next to each other, and goes on below.
	function self.area(parent: Instance, order: number, gap: number, sideways: boolean?): any
		local area = Instance.new("Frame")
		area.BackgroundTransparency = 1
		area.BorderSizePixel = 0
		area.Size = UDim2.fromScale(1, 0)
		area.AutomaticSize = Enum.AutomaticSize.Y
		area.LayoutOrder = order
		area.Parent = parent
		self.list(area, gap, sideways)
		return area
	end
	function self.card(parent: Instance, order: number, gap: number, color: string?): any
		local card = self.area(parent, order, gap)
		card.BackgroundTransparency = 0
		look.paint(card, "BackgroundColor3", if color then color .. "Back" else "card")
		self.round(card)
		self.pad(card, 12)
		if color then
			self.outline(card, color .. "Line")
		end
		return card
	end
	-- Something that scrolls: the frame, and the area inside that things go in. `centred` puts it in the middle
	-- when there is room.
	function self.scroller(parent: Instance, gap: number, centred: boolean?): (any, any)
		local frame = Instance.new("ScrollingFrame") :: any
		frame.Size = UDim2.fromScale(1, 1)
		frame.BackgroundTransparency = 1
		frame.BorderSizePixel = 0
		frame.ScrollBarThickness = 8
		frame.CanvasSize = UDim2.new()
		frame.ScrollingDirection = Enum.ScrollingDirection.Y
		look.paint(frame, "ScrollBarImageColor3", "inputLine")
		frame.Parent = parent
		-- Studio makes a text no higher than the nearest parent with a fixed height, and cuts off the rest. In
		-- a low window that would be the scrolling frame, so there is a very high one in between.
		local tall = Instance.new("Frame")
		tall.Name = if centred then "TallCentred" else "Tall"
		tall.BackgroundTransparency = 1
		tall.BorderSizePixel = 0
		tall.Size = UDim2.new(1, 0, 0, TALL)
		tall.Parent = frame
		local inside = self.area(tall, 1, gap)
		local function fit()
			local height = inside.AbsoluteSize.Y
			frame.CanvasSize = UDim2.fromOffset(0, height)
			if centred then
				inside.Position = UDim2.fromOffset(0, math.max(0, (frame.AbsoluteSize.Y - height) // 2))
				inside:FindFirstChildOfClass("UIListLayout").HorizontalAlignment = Enum.HorizontalAlignment.Center
			end
		end
		fit()
		inside:GetPropertyChangedSignal("AbsoluteSize"):Connect(fit)
		frame:GetPropertyChangedSignal("AbsoluteSize"):Connect(fit)
		-- What the tip is about moves away from the mouse, and Studio doesn't say so.
		frame:GetPropertyChangedSignal("CanvasPosition"):Connect(function()
			self.hideTip()
		end)
		return frame, inside
	end
	-- Scrolls until something that just appeared can be seen, but never past its top.
	function self.reveal(object: any)
		-- Studio needs a moment to work out where it is.
		task.delay(0.1, function()
			local frame = object.Parent
			while frame and frame.ClassName ~= "ScrollingFrame" do
				frame = frame.Parent
			end
			if not frame then
				return
			end
			local top = object.AbsolutePosition.Y - frame.AbsolutePosition.Y
			local below = top + object.AbsoluteSize.Y + 12 - frame.AbsoluteSize.Y
			local by = math.min(below, top - 12)
			if by > 0 then
				look.move(frame, 0.2, { CanvasPosition = Vector2.new(0, frame.CanvasPosition.Y + by) })
			end
		end)
	end
	function self.divider(parent: Instance, order: number)
		local line = Instance.new("Frame")
		line.BorderSizePixel = 0
		line.Size = UDim2.new(1, 0, 0, 1)
		line.LayoutOrder = order
		line.Parent = parent
		look.paint(line, "BackgroundColor3", "line")
	end

	-- Text ---------------------------------------------------------------------------

	local function newText(className: string, text: string, size: string, parent: Instance, order: number, font: Enum.Font?): any
		local label = Instance.new(className) :: any
		label.BackgroundTransparency = 1
		label.BorderSizePixel = 0
		label.Size = UDim2.fromScale(1, 0)
		label.AutomaticSize = Enum.AutomaticSize.Y
		label.Font = font or Enum.Font.SourceSans
		label.TextWrapped = true
		label.TextXAlignment = Enum.TextXAlignment.Left
		label.TextYAlignment = Enum.TextYAlignment.Top
		label.LayoutOrder = order
		label.Text = text
		look.size(label, size)
		look.paint(label, "TextColor3", "text")
		label.Parent = parent
		return label
	end
	-- Only as wide as the text, to stand next to other things.
	local function shrink(label: any): any
		label.Size = UDim2.new()
		label.AutomaticSize = Enum.AutomaticSize.XY
		label.TextWrapped = false
		return label
	end
	function self.text(text: string, parent: Instance, order: number, color: string?): any
		local label = newText("TextLabel", text, "text", parent, order)
		look.paint(label, "TextColor3", color or "text")
		return label
	end
	-- `short` makes it only as wide as the text.
	function self.small(text: string, parent: Instance, order: number, short: boolean?): any
		local label = newText("TextLabel", text, "small", parent, order)
		look.paint(label, "TextColor3", "dim")
		return if short then shrink(label) else label
	end
	function self.title(text: string, parent: Instance, order: number, size: string?): any
		return newText("TextLabel", text, size or "title", parent, order, Enum.Font.SourceSansBold)
	end
	-- A small word on a coloured background, such as the label of a problem.
	function self.pill(text: string, color: string, parent: Instance, order: number): any
		local pill = shrink(newText("TextLabel", text, "small", parent, order, Enum.Font.SourceSansBold))
		pill.BackgroundTransparency = 0
		look.paint(pill, "BackgroundColor3", color .. "Back")
		look.paint(pill, "TextColor3", color .. "Text")
		self.pad(pill, 2, 7)
		self.round(pill, 4)
		return pill
	end
	function self.code(text: string, parent: Instance, order: number): any
		local label = newText("TextLabel", text, "small", parent, order, Enum.Font.Code)
		label.BackgroundTransparency = 0
		look.paint(label, "BackgroundColor3", "code")
		self.pad(label, 5, 8)
		self.round(label, 4)
		return label
	end

	-- Tips -----------------------------------------------------------------------------

	local tipsOn = true
	local tipFor: any = nil
	local tip = newText("TextLabel", "", "small", layer, 1)
	tip.Visible = false
	tip.BackgroundTransparency = 0
	tip.AutomaticSize = Enum.AutomaticSize.XY
	tip.Size = UDim2.new()
	tip.ZIndex = 3
	look.paint(tip, "BackgroundColor3", "tip")
	self.pad(tip, 5, 8)
	self.round(tip, 4)
	self.outline(tip, "line")
	local widest = Instance.new("UISizeConstraint")
	widest.MaxSize = Vector2.new(TIP_WIDTH, math.huge)
	widest.Parent = tip
	-- Under what it is about, or above it when there is no room, and never over the edge.
	local function placeTip()
		if not tipFor then
			return
		end
		local at, room, size = tipFor.AbsolutePosition - layer.AbsolutePosition, layer.AbsoluteSize, tip.AbsoluteSize
		local below = at.Y + tipFor.AbsoluteSize.Y + 4
		local y = if below + size.Y <= room.Y then below else math.max(0, at.Y - size.Y - 4)
		tip.Position = UDim2.fromOffset(math.max(4, math.min(at.X, room.X - size.X - 4)), y)
	end
	tip:GetPropertyChangedSignal("AbsoluteSize"):Connect(placeTip)
	function self.hideTip()
		tipFor = nil
		tip.Visible = false
	end
	function self.setTips(on: boolean)
		tipsOn = on
		self.hideTip()
	end
	-- Shows a tip when the mouse rests on `object`.
	function self.tip(object: any, text: string): any
		object.MouseEnter:Connect(function()
			if not tipsOn then
				return
			end
			tipFor = object
			task.delay(SECONDS_TO_TIP, function()
				if tipFor == object then
					widest.MaxSize = Vector2.new(math.min(TIP_WIDTH, math.max(80, layer.AbsoluteSize.X - 8)), math.huge)
					tip.Text = text
					placeTip()
					tip.Visible = true
				end
			end)
		end)
		local function leave()
			if tipFor == object then
				self.hideTip()
			end
		end
		object.MouseLeave:Connect(leave)
		-- What is pressed often goes away, and then the mouse never leaves it.
		object.Activated:Connect(leave)
		return object
	end

	-- Buttons ----------------------------------------------------------------------------

	-- A long text on a button goes on below when the window is narrow. Most buttons are short and don't need it.
	local LONG = 14
	local kept: { [any]: boolean } = setmetatable({}, { __mode = "k" }) :: any
	local function mostWidth(): Vector2
		return Vector2.new(math.max(80, layer.AbsoluteSize.X - 64), math.huge)
	end
	local function keepInside(button: any)
		button.TextWrapped = true
		local most = Instance.new("UISizeConstraint")
		most.MaxSize = mostWidth()
		most.Parent = button
		kept[most] = true
	end
	layer:GetPropertyChangedSignal("AbsoluteSize"):Connect(function()
		for most in kept do
			most.MaxSize = mostWidth()
		end
	end)

	-- Shows what the mouse does. `name` is the colour without the mouse, or nil if there is none.
	local function followMouse(button: any, name: string?, hover: string, pressed: string)
		local function set(color: string?)
			button.BackgroundTransparency = if color then 0 else 1
			look.paint(button, "BackgroundColor3", color or hover)
		end
		set(name)
		button.AutoButtonColor = false
		button.MouseEnter:Connect(function()
			set(hover)
		end)
		button.MouseLeave:Connect(function()
			set(name)
		end)
		button.MouseButton1Down:Connect(function()
			set(pressed)
		end)
		button.MouseButton1Up:Connect(function()
			set(hover)
		end)
	end
	self.followMouse = followMouse
	-- `kind` is "main" for the one most important thing to do, or "button".
	function self.button(text: string, kind: string, parent: Instance, order: number, onClick: () -> (), tipText: string?): any
		local button = shrink(newText("TextButton", text, "text", parent, order, if kind == "main" then Enum.Font.SourceSansBold else nil))
		button.TextXAlignment = Enum.TextXAlignment.Center
		look.paint(button, "TextColor3", kind .. "Text")
		followMouse(button, kind, kind .. "Hover", kind .. "Pressed")
		if #text > LONG then
			keepInside(button)
		end
		self.pad(button, 5, 12)
		self.round(button)
		button.Activated:Connect(onClick)
		if tipText then
			self.tip(button, tipText)
		end
		return button
	end
	-- A button for things that matter less. It looks like a link.
	function self.quiet(text: string, parent: Instance, order: number, onClick: () -> (), tipText: string?): any
		local button = shrink(newText("TextButton", text, "text", parent, order))
		look.paint(button, "TextColor3", "link")
		button.AutoButtonColor = false
		button.MouseEnter:Connect(function()
			look.paint(button, "TextColor3", "text")
		end)
		button.MouseLeave:Connect(function()
			look.paint(button, "TextColor3", "link")
		end)
		self.pad(button, 5, 0)
		button.Activated:Connect(onClick)
		if tipText then
			self.tip(button, tipText)
		end
		return button
	end
	-- The name of a page, with a line under the one that is open.
	function self.tab(text: string, parent: Instance, order: number, on: boolean, onClick: () -> ()): any
		local tab = shrink(newText("TextButton", text, "text", parent, order, if on then Enum.Font.SourceSansBold else nil))
		look.paint(tab, "TextColor3", if on then "text" else "dim")
		tab.AutoButtonColor = false
		self.pad(tab, 5, 0)
		tab.Activated:Connect(onClick)
		if on then
			local line = Instance.new("Frame")
			line.BorderSizePixel = 0
			line.AnchorPoint = Vector2.new(0, 1)
			line.Position = UDim2.new(0, 0, 1, 5)
			line.Size = UDim2.new(1, 0, 0, 2)
			line.Parent = tab
			look.paint(line, "BackgroundColor3", "link")
		else
			tab.MouseEnter:Connect(function()
				look.paint(tab, "TextColor3", "text")
			end)
			tab.MouseLeave:Connect(function()
				look.paint(tab, "TextColor3", "dim")
			end)
		end
		return tab
	end
	-- A link that can be longer than one line.
	function self.link(text: string, parent: Instance, order: number, onClick: () -> (), tipText: string?): any
		local link = newText("TextButton", text, "text", parent, order)
		look.paint(link, "TextColor3", "link")
		link.AutoButtonColor = false
		link.Activated:Connect(onClick)
		if tipText then
			self.tip(link, tipText)
		end
		return link
	end
	-- One of several choices. `color` is the name of a label, which gives the chip that colour when it's on.
	function self.chip(text: string, parent: Instance, order: number, on: boolean, color: string?, onClick: () -> (), tipText: string?): any
		local chip = shrink(newText("TextButton", text, "small", parent, order, if on then Enum.Font.SourceSansBold else nil))
		if on and color then
			look.paint(chip, "TextColor3", color .. "Text")
			followMouse(chip, color .. "Back", color .. "Back", color .. "Back")
			self.outline(chip, color .. "Text")
		else
			local kind = if on then "main" else "button"
			look.paint(chip, "TextColor3", kind .. "Text")
			followMouse(chip, kind, kind .. "Hover", kind .. "Pressed")
		end
		self.pad(chip, 4, 9)
		self.round(chip, 12)
		chip.Activated:Connect(onClick)
		if tipText then
			self.tip(chip, tipText)
		end
		return chip
	end

	-- A line with a switch. "On" and "Off" are written out, so that nobody has to tell colours apart.
	function self.switch(text: string, parent: Instance, order: number, isOn: () -> boolean, onChange: (on: boolean) -> ()): () -> ()
		local row = Instance.new("TextButton") :: any
		row.Text = ""
		row.BorderSizePixel = 0
		row.Size = UDim2.fromScale(1, 0)
		row.AutomaticSize = Enum.AutomaticSize.Y
		row.LayoutOrder = order
		row.Parent = parent
		row.BackgroundTransparency = 1
		row.AutoButtonColor = false
		self.pad(row, 6, 0)
		local label = newText("TextLabel", text, "text", row, 1)
		label.Size = UDim2.new(1, -84, 0, 0)
		local state = shrink(newText("TextLabel", "", "small", row, 2))
		state.AnchorPoint = Vector2.new(1, 0.5)
		state.Position = UDim2.new(1, -44, 0.5, 0)
		look.paint(state, "TextColor3", "dim")
		local track = Instance.new("Frame")
		track.AnchorPoint = Vector2.new(1, 0.5)
		track.Position = UDim2.fromScale(1, 0.5)
		track.Size = UDim2.fromOffset(36, 20)
		track.BorderSizePixel = 0
		track.Parent = row
		self.round(track, 10)
		local edge = self.outline(track, "inputLine")
		local knob = Instance.new("Frame")
		knob.AnchorPoint = Vector2.new(0, 0.5)
		knob.Size = UDim2.fromOffset(12, 12)
		knob.BorderSizePixel = 0
		knob.Parent = track
		self.round(knob, 6)
		local function show(moving: boolean?)
			local on = isOn()
			state.Text = if on then "On" else "Off"
			look.paint(track, "BackgroundColor3", if on then "main" else "window")
			look.paint(edge, "Color", if on then "main" else "inputLine")
			look.paint(knob, "BackgroundColor3", if on then "mainText" else "inputLine")
			local goal = { Position = UDim2.new(0, if on then 20 else 4, 0.5, 0) }
			if moving then
				look.move(knob, 0.12, goal)
			else
				knob.Position = goal.Position
			end
		end
		row.MouseEnter:Connect(function()
			look.paint(edge, "Color", "link")
		end)
		row.MouseLeave:Connect(function()
			look.paint(edge, "Color", if isOn() then "main" else "inputLine")
		end)
		row.Activated:Connect(function()
			onChange(not isOn())
			show(true)
		end)
		show()
		return function()
			show()
		end
	end

	-- Places to type and to copy from -------------------------------------------------------

	function self.input(parent: Instance, order: number, hint: string, code: boolean?): any
		local box = newText("TextBox", "", if code then "small" else "text", parent, order, if code then Enum.Font.Code else nil)
		box.PlaceholderText = hint
		box.ClearTextOnFocus = false
		box.BackgroundTransparency = 0
		look.paint(box, "BackgroundColor3", "input")
		look.paint(box, "PlaceholderColor3", "dim")
		self.pad(box, 6, 9)
		self.round(box)
		local edge = self.outline(box, "inputLine")
		box.Focused:Connect(function()
			look.paint(edge, "Color", "link")
		end)
		box.FocusLost:Connect(function()
			look.paint(edge, "Color", "inputLine")
		end)
		return box
	end
	-- Text to look at or to copy. Hidden until it has something.
	function self.box(parent: Instance, order: number): any
		local box = self.input(parent, order, "", true)
		box.TextEditable = false
		box.MultiLine = true
		box.Visible = false
		return box
	end
	-- Plugins can't write to the clipboard, so this shows the text already selected.
	function self.selectAll(box: any, text: string)
		box.Text = text
		box.Visible = true
		box:CaptureFocus()
		box.SelectionStart = 1
		box.CursorPosition = #text + 1
	end

	-- Messages and questions ------------------------------------------------------------------

	-- A message of a kind that Look has colours for, with an × to close it.
	function self.message(kind: string, text: string, parent: Instance, order: number, offer: Offer?, onClose: () -> ()): any
		local card = self.card(parent, order, 4, kind)
		local top = Instance.new("Frame")
		top.BackgroundTransparency = 1
		top.Size = UDim2.fromScale(1, 0)
		top.AutomaticSize = Enum.AutomaticSize.Y
		top.LayoutOrder = 1
		top.Parent = card
		local badge = newText("TextLabel", BADGES[kind], "small", top, 1, Enum.Font.SourceSansBold)
		badge.AutomaticSize = Enum.AutomaticSize.None
		badge.Size = UDim2.fromOffset(20, 20)
		badge.TextWrapped = false
		badge.TextXAlignment = Enum.TextXAlignment.Center
		badge.TextYAlignment = Enum.TextYAlignment.Center
		look.paint(badge, "TextColor3", kind .. "Text")
		self.round(badge, 10)
		self.outline(badge, kind .. "Text")
		local label = newText("TextLabel", text, "text", top, 2)
		label.Position = UDim2.fromOffset(28, 0)
		label.Size = UDim2.new(1, -56, 0, 0)
		look.paint(label, "TextColor3", kind .. "Body")
		local close = newText("TextButton", "×", "title", top, 3, Enum.Font.SourceSansBold)
		close.AutomaticSize = Enum.AutomaticSize.None
		close.AnchorPoint = Vector2.new(1, 0)
		close.Position = UDim2.fromScale(1, 0)
		close.Size = UDim2.fromOffset(24, 24)
		close.TextWrapped = false
		close.TextXAlignment = Enum.TextXAlignment.Center
		close.TextYAlignment = Enum.TextYAlignment.Center
		look.paint(close, "TextColor3", kind .. "Body")
		close.Activated:Connect(onClose)
		self.tip(close, "Close this message")
		if offer then
			local row = self.area(card, 2, 0, true)
			self.pad(row, 0, 28)
			self.outline(self.button(offer.text, "button", row, 1, function()
				onClose()
				offer.onClick()
			end), kind .. "Line")
		end
		return card
	end

	local question: any = nil
	function self.closeQuestion()
		if question then
			look.remove(question)
			question = nil
		end
	end
	-- Asks before something that is hard to take back. Nothing happens without a yes.
	function self.ask(title: string, text: string, yes: string, onYes: () -> ())
		self.closeQuestion()
		self.hideTip()
		local scrim = Instance.new("TextButton") :: any
		scrim.Text = ""
		scrim.AutoButtonColor = false
		scrim.BorderSizePixel = 0
		scrim.Size = UDim2.fromScale(1, 1)
		scrim.BackgroundTransparency = 1
		scrim.ZIndex = 2
		look.paint(scrim, "BackgroundColor3", "scrim")
		scrim.Parent = layer
		question = scrim
		scrim.Activated:Connect(self.closeQuestion)
		-- In a very small window the question can be longer than the window. Then it scrolls.
		local room, inside = self.scroller(scrim, 0, true)
		room.Active = false
		self.pad(inside, 8)
		-- A button itself, so that a click between the texts doesn't close the question.
		local card = Instance.new("TextButton") :: any
		card.Text = ""
		card.AutoButtonColor = false
		card.BorderSizePixel = 0
		card.Size = UDim2.fromScale(1, 0)
		card.AutomaticSize = Enum.AutomaticSize.Y
		look.paint(card, "BackgroundColor3", "window")
		card.Parent = inside
		local most = Instance.new("UISizeConstraint")
		most.MaxSize = Vector2.new(380, math.huge)
		most.Parent = card
		self.list(card, 10)
		self.pad(card, 16)
		self.round(card, 8)
		self.outline(card, "line")
		self.title(title, card, 1)
		self.text(text, card, 2)
		local row = self.area(card, 3, 8, true)
		self.button(yes, "main", row, 1, function()
			self.closeQuestion()
			onYes()
		end)
		self.button("Cancel", "button", row, 2, self.closeQuestion)
		look.move(scrim, 0.12, { BackgroundTransparency = 0.45 })
	end

	return self
end

return Controls
