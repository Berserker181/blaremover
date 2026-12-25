-- Notices changes while the person works: edited scripts, things that come and go, and models that were just added.
-- Studio has no event for a changed name or a moved spawn. Session.update looks for those.

local ScriptEditorService = game:GetService("ScriptEditorService")

local Cleaner = require("./Cleaner")
local Scanner = require("./Scanner")

local Watcher = {}

-- Long enough to finish a word, short enough to feel immediate.
local PAUSE = 1.5

-- Returns whether changes are still coming in, for example because the person is typing.
-- `onChange` gets everything worth a look that changed, and the outermost new things that have scripts in them.
function Watcher.start(cleaner: Cleaner.Cleaner, onChange: ({ [Instance]: boolean }, { Instance }) -> ()): () -> boolean
	local changed: { [Instance]: boolean } = {}
	local added: { [Instance]: boolean } = {}
	local due, waiting, stopped = 0, false, false

	local function flush()
		local all, new = changed, added
		changed, added = {}, {}
		local roots, seen = {}, {}
		for object in all do
			if new[object] and Scanner.isScript(object) and object:IsDescendantOf(game) then
				local root = object
				while root.Parent and new[root.Parent] do
					root = root.Parent
				end
				if not seen[root] then
					seen[root] = true
					table.insert(roots, root)
				end
			end
		end
		if next(all) then
			onChange(all, roots)
		end
	end
	-- Waits for the end of a row of changes. One timer is enough, however many things are added at once.
	local function soon()
		due = os.clock() + PAUSE
		if waiting then
			return
		end
		waiting = true
		task.spawn(function()
			while os.clock() < due do
				task.wait(due - os.clock())
			end
			waiting = false
			if not stopped then
				flush()
			end
		end)
	end

	for _, name in Scanner.PLACES do
		local ok, service = pcall(function()
			return game:GetService(name)
		end)
		if ok then
			cleaner:listen(service.DescendantAdded, function(object)
				added[object] = true
				if Scanner.isWorthALook(object) then
					changed[object] = true
				end
				soon()
			end)
			cleaner:listen(service.DescendantRemoving, function(object)
				added[object] = nil
				if Scanner.isWorthALook(object) then
					changed[object] = true
					soon()
				end
			end)
		end
	end
	cleaner:listen(ScriptEditorService.TextDocumentDidChange, function(document)
		local target = if document:IsCommandBar() then nil else document:GetScript()
		if target then
			changed[target] = true
			soon()
		end
	end)
	cleaner:add(function()
		stopped = true
	end)
	return function()
		return waiting
	end
end

return Watcher
