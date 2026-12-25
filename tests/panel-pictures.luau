-- Opens the plugin in the stand-in for Studio, brings it into a few states, and prints each one as a tree of
-- everything on screen. tests/panel-pictures.mjs draws them.
do
	local function value(it: any): any
		if type(it) ~= "table" then return it end
		-- Enums in the stand-in make up any member that is asked for.
		local kind = rawget(it, "kind")
		if kind == "Color3" then return { it.R, it.G, it.B } end
		if kind == "Vector2" then return { math.min(it.X, 1e6), math.min(it.Y, 1e6) } end
		if kind then
			local list = {}
			for index, part in ipairs(it) do list[index] = part end
			return list
		end
		return rawget(it, "Name")
	end
	local NAMES = { "Size", "Position", "AnchorPoint", "AutomaticSize", "BackgroundColor3", "BackgroundTransparency", "Visible", "ZIndex", "LayoutOrder", "Text", "Font", "TextSize", "TextWrapped",
		"TextXAlignment", "TextYAlignment", "TextColor3", "PlaceholderText", "PlaceholderColor3", "Padding", "FillDirection", "Wraps", "PaddingTop", "PaddingBottom", "PaddingLeft", "PaddingRight",
		"CornerRadius", "Color", "MaxSize", "FlexMode", "VerticalAlignment", "ScrollBarImageColor3" }
	local function dump(object: any): any
		local made: any = { class = object.ClassName, name = object.Name, children = {} }
		for _, name in NAMES do
			local ok, found = pcall(function() return object[name] end)
			if ok and found ~= "" then made[name] = value(found) end
		end
		for index, child in object:GetChildren() do made.children[index] = dump(child) end
		return made
	end
	local function picture(name: string, studio: any, width: number, height: number)
		print("PICTURE " .. Json.encode({ name = name, width = width, height = height, tree = dump(studio.widget) }))
	end
	local function open(theme: string, width: number, height: number): any
		local studio = newStudio({ theme = theme })
		local s, new = studio.services, studio.new
		new("SpawnLocation", "Spawn", s.Workspace, { Anchored = true })
		new("Script", "PetNames", s.ServerScriptService, { Source = "local remote, pet = script.Rename, workspace.Pet\nremote.OnServerEvent:Connect(function(player, petName)\n\tpet.Label.Text = petName\nend)" })
		new("Script", "ShopRemote", s.ServerScriptService, { Source = "local r, Wallet = script.Buy, require(script.Wallet)\nr.OnServerEvent:Connect(function(player, amount)\n\tWallet.add(player, amount)\nend)" })
		new("ModuleScript", "Wallet", s.ServerScriptService, { Source = "local Wallet = {}\nfunction Wallet.add(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\nend\nreturn Wallet" })
		new("Script", "Setup", new("Model", "Sword", s.Workspace), { Source = "require(1234567890)" })
		new("Script", "Lock", new("Model", "Door", s.Workspace), { Source = "if script.Parent.Locked.Value then\n\tprint('locked')" })
		new("Script", "Spin", new("Model", "Fan", s.Workspace), { Source = "while true do\n\tscript.Parent.Blade.CFrame *= turn\nend" })
		new("TextBox", "Search", new("ScreenGui", "Shop", s.StarterGui))
		startPlugin(studio)
		studio.button.Click.fire()
		studio.resize(width, height)
		studio.wait(2)
		return studio
	end
	for _, theme in { "Dark", "Light" } do
		local name = string.lower(theme)
		local studio = open(theme, 380, 900)
		picture("1-start-" .. name, studio, 380, 900)
		studio.press("Check my game")
		picture("2-problems-" .. name, studio, 380, 900)
		studio.press("Fix it")
		picture("3-preview-" .. name, studio, 380, 900)
		studio.press("Apply this fix")
		picture("4-fixed-" .. name, studio, 380, 900)
		studio.press("More filters")
		studio.press("Security")
		picture("5-filters-" .. name, studio, 380, 900)
		studio.press("Show everything")
		studio.press("Settings")
		picture("6-settings-" .. name, studio, 380, 900)
		studio.press("Help")
		picture("7-help-" .. name, studio, 380, 900)
		studio.press("Problems")
		local model = studio.new("Model", "Free Car")
		studio.new("Script", "Engine", model, { Source = "require(987654321)" })
		model.Parent = studio.services.Workspace
		studio.wait(5)
		picture("8-warning-" .. name, studio, 380, 900)
		studio.press("Remove it")
		picture("9-question-" .. name, studio, 380, 900)
		studio.press("Cancel", "from your game?")
		studio.programRuns = false
		studio.press("Check my game")
		picture("10-error-" .. name, studio, 380, 900)
		studio.programRuns, studio.latency = true, 3
		studio.press("Check my game", nil, 4)
		picture("11-busy-" .. name, studio, 380, 900)
	end
	local narrow = open("Dark", 280, 700)
	narrow.press("Check my game")
	picture("12-narrow-dark", narrow, 280, 700)
	local tiny = open("Dark", 174, 224)
	picture("15-tiny-start-dark", tiny, 174, 224)
	tiny.press("Check my game")
	picture("16-tiny-problems-dark", tiny, 174, 224)
	tiny.programRuns = false
	tiny.press("Check my game")
	picture("17-tiny-error-dark", tiny, 174, 224)
	local wide = open("Light", 760, 700)
	wide.press("Check my game")
	picture("13-wide-light", wide, 760, 700)
	local large = open("Dark", 380, 900)
	large.press("Settings")
	large.press("Extra large")
	large.press("Check my game")
	picture("14-large-text-dark", large, 380, 900)
end
