-- The page that explains the labels, the search and the shortcuts, and helps when something doesn't work.

local Report = require("./Report")

local HelpPage = {}

local TROUBLE = {
	{ "It says the checker program isn't running", "Open ChatRuleChecker.exe on your computer and leave it open while you use Studio. Then check again." },
	{ "A script couldn't be read", "It is locked, or too large to send. Everything else was checked." },
	{ "A problem isn't really a problem", "Press Ignore under it. If it's the whole check that doesn't fit your game, press Turn this check off." },
	{ "A fix did something wrong", "Press Undo last fix on the page with the problems. What you typed yourself after the fix is never overwritten." },
}
local SEARCHES = {
	{ "door loop", "has both words, in any order" },
	{ '"wait for"', "has these words together" },
	{ "-shop", "doesn't have this word" },
}
local KEYS = "Check my game, Search problems, Next problem, Previous problem, Undo last fix and Redo fix can each have a key. Choose them in File > Customize Shortcuts, and search for the name there."

-- `actions` is Window.Actions, and `say` shows a message at the top of the window.
function HelpPage.new(page: any, _look: any, controls: any, actions: any, say: (text: string, kind: string?) -> ())
	local self = {}
	local function section(name: string, order: number): any
		local card = controls.card(page, order, 6)
		controls.title(name, card, 0)
		return card
	end

	local labels = section("What the labels mean", 1)
	for index, label in Report.LABELS do
		controls.pill(label.name, label.name, labels, index * 2 - 1)
		controls.text(label.meaning, labels, index * 2)
	end

	local trouble = section("When something goes wrong", 2)
	for index, entry in TROUBLE do
		controls.title(entry[1], trouble, index * 2 - 1, "text")
		controls.text(entry[2], trouble, index * 2)
	end
	local detailsBox
	controls.button("Copy details for help", "button", trouble, 20, function()
		controls.selectAll(detailsBox, actions.details())
		say("Press Ctrl+C (Cmd+C on Mac), then paste it where you ask for help. It has no code and no names from your game.")
	end)
	detailsBox = controls.box(trouble, 21)

	local searches = section("Searching", 3)
	for index, entry in SEARCHES do
		controls.code(entry[1], searches, index * 2 - 1)
		controls.text(entry[2], searches, index * 2)
	end

	controls.text(KEYS, section("Keys", 4), 1)
	controls.text("It reads your scripts and can miss things. It can't tell you how Roblox will judge your game.", section("What it can't do", 5), 1)

	-- It explains the plugin, not this game.
	function self.show() end
	return self
end

return HelpPage
