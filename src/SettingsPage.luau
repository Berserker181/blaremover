-- The page with the settings, in groups of things that belong together.

local Look = require("./Look")

local SettingsPage = {}

local WORK = {
	{ name = "watch", text = "Check again by itself when a script changes" },
	{ name = "models", text = "Warn me when a model I add has hidden code" },
	{ name = "playtest", text = "Collect errors and wrong spawns during playtests" },
}
local WINDOW = {
	{ name = "tips", text = "Explain buttons when I point at them" },
	{ name = "motion", text = "Animations" },
}

local DEPTHS = {
	{ name = "Fast", says = "Simple calculations inside one script." },
	{ name = "Balanced", says = "Also small functions, and values that come from your module scripts." },
	{ name = "Deep", says = "The same, but it tries harder and follows more module scripts. Checks can take longer." },
}

-- `actions` is Window.Actions, and `say` shows a message at the top of the window.
function SettingsPage.new(page: any, look: any, controls: any, actions: any, say: (text: string, kind: string?) -> ())
	local self = {}
	local view: any = { off = {}, ignored = 0 }
	local refreshers: { () -> () } = {}

	local function section(name: string, order: number): any
		local card = controls.card(page, order, 6)
		controls.title(name, card, 1)
		return card
	end
	local function addSwitches(list: { { name: string, text: string } }, card: any)
		for index, option in list do
			table.insert(refreshers, controls.switch(option.text, card, 10 + index, function()
				return actions.getSetting(option.name)
			end, function(on)
				actions.setSetting(option.name, on)
			end))
		end
	end

	addSwitches(WORK, section("While you work", 1))

	local work = section("Find more mistakes (experimental)", 2)
	controls.text("The checker program can work out safe calculations in your scripts, like 16 * 2, and use the results to find mistakes before you press Play. Your scripts never run for this.", work, 2)
	table.insert(refreshers, controls.switch("Work out safe calculations", work, 3, function()
		return actions.getSetting("evaluate")
	end, function(on)
		actions.setSetting("evaluate", on)
	end))
	local depths = controls.area(work, 4, 6, true)
	local depthSays = controls.small("", work, 5)
	local function showDepths()
		look.clear(depths)
		for index, depth in DEPTHS do
			local isChosen = actions.getSetting("depth") == depth.name
			controls.chip(depth.name, depths, index, isChosen, nil, function()
				actions.setSetting("depth", depth.name)
				showDepths()
			end)
			if isChosen then
				depthSays.Text = depth.says
			end
		end
	end
	showDepths()
	table.insert(refreshers, showDepths)
	controls.text("Scripts go to things by their names, like workspace.Door.Handle. This looks whether something with that name is there right now.", work, 6)
	addSwitches({ { name = "names", text = "Look for names that aren't in the game (new)" } }, work)

	local window = section("This window", 3)
	controls.text("Text size", window, 2)
	local sizes = controls.area(window, 3, 6, true)
	local function showSizes()
		look.clear(sizes)
		for index, choice in Look.TEXT_SIZES do
			controls.chip(choice, sizes, index, actions.getSetting("textSize") == choice, nil, function()
				actions.setSetting("textSize", choice)
				showSizes()
			end)
		end
	end
	showSizes()
	table.insert(refreshers, showSizes)
	addSwitches(WINDOW, window)
	controls.small("The colours follow the theme that you chose for Studio.", window, 20)

	local hidden = section("Hidden problems", 4)
	local hiddenList = controls.area(hidden, 2, 6)

	local move = section("On another computer", 5)
	controls.text("Settings, saved searches and what you ignored in this game, as text.", move, 2)
	local settingsBox, pasteArea, pasteBox
	local row = controls.area(move, 3, 8, true)
	controls.button("Copy my settings", "button", row, 1, function()
		controls.selectAll(settingsBox, actions.exportSettings())
		say("Press Ctrl+C (Cmd+C on Mac), then paste it on the other computer.")
	end)
	controls.button("Paste settings", "button", row, 2, function()
		pasteArea.Visible = true
		pasteBox:CaptureFocus()
	end)
	settingsBox = controls.box(move, 4)
	pasteArea = controls.area(move, 5, 6)
	pasteArea.Visible = false
	pasteBox = controls.input(pasteArea, 1, "", true)
	pasteBox.MultiLine = true
	controls.small("What you ignored and saved here stays.", pasteArea, 2)
	controls.button("Use these settings", "main", pasteArea, 3, function()
		actions.importSettings(pasteBox.Text)
	end)

	local function refresh()
		for _, showSetting in refreshers do
			showSetting()
		end
		look.clear(hiddenList)
		if #view.off == 0 and view.ignored == 0 then
			controls.text("Nothing. What you ignore and the checks that you turn off are listed here.", hiddenList, 1, "dim")
		end
		if view.ignored > 0 then
			controls.text(`Ignored in this game: {view.ignored}`, hiddenList, 1)
			controls.button("Show ignored problems", "button", hiddenList, 2, actions.showIgnored)
		end
		for index, check in view.off do
			controls.text(`Turned off: {check.title}`, hiddenList, index * 2 + 1)
			controls.button("Turn on again", "button", hiddenList, index * 2 + 2, function()
				actions.turnOff(check.rule, check.title, false)
			end)
		end
	end
	function self.show(new: any)
		view = new
		refresh()
	end
	refresh()

	return self
end

return SettingsPage
