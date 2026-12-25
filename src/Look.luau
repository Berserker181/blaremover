-- Colours, text sizes and movement of the window. Every colour starts from Studio's own theme, so the window fits
-- in with a light, dark or any future theme. Text is made lighter or darker where it would be hard to read.

local GuiService = game:GetService("GuiService")
local TweenService = game:GetService("TweenService")

local Look = {}

-- What people with normal sight need to read small text (WCAG 2, level AA).
local READABLE = 4.5
-- Text sizes, and how much bigger each choice in the settings makes them.
local SIZES = { small = 14, text = 16, title = 18, head = 22 }
Look.TEXT_SIZES = { "Normal", "Large", "Extra large" }
local SCALES = { ["Normal"] = 1, ["Large"] = 1.2, ["Extra large"] = 1.45 }

local BLACK, WHITE = Color3.new(0, 0, 0), Color3.new(1, 1, 1)
local LABELS = {
	["Fix this"] = Color3.fromRGB(214, 60, 52),
	["Hackable"] = Color3.fromRGB(190, 60, 165),
	["Hidden code"] = Color3.fromRGB(130, 90, 215),
	["Bug"] = Color3.fromRGB(205, 95, 25),
	["Check this"] = Color3.fromRGB(170, 115, 0),
	["February 2027"] = Color3.fromRGB(20, 140, 150),
	["May 2027"] = Color3.fromRGB(50, 120, 215),
}
local KINDS = {
	info = Color3.fromRGB(50, 120, 215),
	success = Color3.fromRGB(30, 145, 75),
	warning = Color3.fromRGB(190, 125, 0),
	error = Color3.fromRGB(214, 60, 52),
}

-- How light a colour looks, from 0 to 1.
local function lightness(color: Color3): number
	local function part(value: number): number
		return if value <= 0.03928 then value / 12.92 else ((value + 0.055) / 1.055) ^ 2.4
	end
	return 0.2126 * part(color.R) + 0.7152 * part(color.G) + 0.0722 * part(color.B)
end

-- How well one colour can be read on another: 1 is not at all, 21 is black on white.
function Look.contrast(one: Color3, other: Color3): number
	local first, second = lightness(one), lightness(other)
	return (math.max(first, second) + 0.05) / (math.min(first, second) + 0.05)
end

-- The same colour, only as much lighter or darker as it takes to be readable on all these backgrounds.
function Look.readable(color: Color3, backgrounds: { Color3 }): Color3
	local function worst(candidate: Color3): number
		local least = math.huge
		for _, background in backgrounds do
			least = math.min(least, Look.contrast(candidate, background))
		end
		return least
	end
	local goal = if worst(WHITE) > worst(BLACK) then WHITE else BLACK
	for step = 0, 20 do
		local candidate = color:Lerp(goal, step / 20)
		if worst(candidate) >= READABLE then
			return candidate
		end
	end
	return goal
end

-- All colours of the window, by what they are for.
function Look.colors(theme: any): { [string]: Color3 }
	local function studio(name: string): Color3
		return theme:GetColor((Enum.StudioStyleGuideColor :: any)[name])
	end
	local window, text = studio("MainBackground"), studio("MainText")
	local colors = {
		window = window,
		-- Mixed from two of Studio's colours, because Studio has no colour that always differs a little from the background.
		card = window:Lerp(text, 0.05),
		cardHover = window:Lerp(text, 0.09),
		code = window:Lerp(text, 0.12),
		line = window:Lerp(text, 0.2),
		input = studio("InputFieldBackground"),
		inputLine = window:Lerp(text, 0.45),
		tip = window:Lerp(text, 0.16),
		scrim = BLACK,
	}
	local surfaces = { window, colors.card, colors.cardHover, colors.code }
	colors.text = Look.readable(text, { window, colors.card, colors.cardHover, colors.code, colors.input, colors.tip })
	colors.dim = Look.readable(studio("DimmedText"), { window, colors.card, colors.cardHover, colors.code, colors.input })
	colors.link = Look.readable(studio("LinkText"), surfaces)
	-- `towards` is where the background goes with the mouse on it.
	local function button(name: string, back: Color3, front: Color3, towards: Color3)
		colors[name], colors[name .. "Hover"], colors[name .. "Pressed"] = back, back:Lerp(towards, 0.1), back:Lerp(towards, 0.2)
		colors[name .. "Text"] = Look.readable(front, { back, colors[name .. "Hover"], colors[name .. "Pressed"] })
	end
	-- Away from the text, so that it only gets easier to read.
	local main = studio("DialogMainButton")
	local mainText = Look.readable(studio("DialogMainButtonText"), { main })
	button("main", main, mainText, if lightness(mainText) > lightness(main) then BLACK else WHITE)
	button("button", window:Lerp(text, 0.14), text, text)
	-- A coloured text on a hint of the same colour.
	local function tinted(name: string, color: Color3)
		local back = colors.card:Lerp(color, 0.16)
		colors[name .. "Back"], colors[name .. "Line"] = back, back:Lerp(color, 0.6)
		colors[name .. "Text"] = Look.readable(color, { back, colors.card, colors.cardHover })
	end
	for _, list in { LABELS, KINDS } do
		for name, color in list do
			tinted(name, color)
			-- The other text on the same background.
			colors[name .. "Body"] = Look.readable(text, { colors[name .. "Back"] })
		end
	end
	return colors
end

-- `cleaner` stops listening to Studio when the plugin stops.
function Look.new(cleaner: any)
	local self = {}
	local colors = Look.colors(settings().Studio.Theme)
	local painted: { [any]: { [string]: string } } = {}
	local sized: { [any]: string } = {}
	local scale, moves = 1, true

	-- Gives something a colour, and keeps it right when the theme changes.
	function self.paint(object: any, property: string, name: string)
		local mine = painted[object] or {}
		painted[object] = mine
		if mine[property] ~= name then
			mine[property] = name
			object[property] = assert(colors[name], name)
		end
	end
	cleaner:listen(settings().Studio.ThemeChanged, function()
		colors = Look.colors(settings().Studio.Theme)
		for object, mine in painted do
			for property, name in mine do
				object[property] = colors[name]
			end
		end
	end)

	local function sizeOf(name: string): number
		return math.round(SIZES[name] * scale)
	end
	function self.size(object: any, name: string)
		sized[object] = name
		object.TextSize = sizeOf(name)
	end
	-- How much bigger than normal the text is.
	function self.scale(): number
		return scale
	end
	-- One of Look.TEXT_SIZES.
	function self.setTextSize(choice: string)
		scale = SCALES[choice] or 1
		for object, name in sized do
			object.TextSize = sizeOf(name)
		end
	end

	-- Destroys something, and forgets it and what is inside, so that its memory is freed.
	function self.remove(object: Instance)
		painted[object], sized[object] = nil, nil
		for _, inner in object:GetDescendants() do
			painted[inner], sized[inner] = nil, nil
		end
		object:Destroy()
	end
	function self.clear(parent: Instance)
		for _, child in parent:GetChildren() do
			if child:IsA("GuiObject") then
				self.remove(child)
			end
		end
	end

	function self.setMotion(on: boolean)
		moves = on
	end
	-- Moves something there, or puts it there at once for people who don't want movement. `again` goes on forever.
	function self.move(object: any, seconds: number, goal: { [string]: any }, again: boolean?): any?
		if not moves or GuiService.ReducedMotionEnabled then
			if not again then
				for property, value in goal do
					object[property] = value
				end
			end
			return nil
		end
		local info = TweenInfo.new(seconds, if again then Enum.EasingStyle.Linear else Enum.EasingStyle.Quad, Enum.EasingDirection.Out, if again then -1 else 0)
		local tween = TweenService:Create(object, info, goal)
		tween:Play()
		return tween
	end

	return self
end

return Look
