-- One checked game: its scripts, its problems, and every change that was made to it. Knows nothing about the window.
-- The only thing in this plugin that changes a script is replaceSource, and it only runs after the person agreed.

local ChangeHistoryService = game:GetService("ChangeHistoryService")
local ScriptEditorService = game:GetService("ScriptEditorService")

local Paths = require("./Paths")
local Program = require("./Program")
local Report = require("./Report")
local Scanner = require("./Scanner")

local Session = {}
Session.__index = Session

local MOST_UNDO = 50

type Change = { target: any, before: string, after: string }
type Known = Scanner.Known
export type Session = typeof(setmetatable({} :: {
	check: string, -- The program's name for this check. Empty before the first one.
	known: { [number]: Known }, -- By the number that the program knows each script by.
	idOf: { [Instance]: number },
	lastId: number,
	numbers: { string },
	items: { Program.Item },
	objects: { Instance },
	events: { Program.Item }, -- From the last playtest.
	findings: { any },
	checked: boolean, -- Whether there was a check before, so that something can be new.
	scripts: number,
	unread: number,
	done: { { Change } }, -- For undo: what was changed together.
	undone: { { Change } }, -- For redo.
}, Session))

function Session.new(): Session
	return setmetatable({
		check = "", known = {}, idOf = {}, lastId = 0, numbers = {}, items = {}, objects = {}, events = {},
		findings = {}, checked = false, scripts = 0, unread = 0, done = {}, undone = {},
	}, Session) :: any
end

local function toSend(id: number, item: Known): Program.Script
	return { id = id, name = Program.clean(item.target.Name), path = item.path, source = Program.clean(item.source) }
end

-- Asks the program to check everything that was sent, and keeps the answer. What is new stays marked until the
-- person starts the next check.
local function recheck(self: Session, started: boolean?)
	local items = table.clone(self.items)
	table.move(self.events, 1, #self.events, #items + 1, items)
	local answer = Program.check(self.check, self.numbers, items)
	local before = {}
	for _, finding in self.findings do
		before[Report.key(finding)] = finding.new
	end
	for _, finding in answer.findings do
		local item = self.known[finding.script]
		finding.target = if item then item.target else self.objects[finding.object]
		for _, step in finding.path or {} do
			step.target = self.known[step.script].target
		end
		local wasNew = before[Report.key(finding)]
		finding.new = self.checked and (wasNew == nil or (wasNew and not started))
	end
	self.checked = true
	self.findings, self.scripts = answer.findings, answer.scripts
end

-- Reads and checks the whole game. If it stops halfway, everything stays as it was.
function Session.scan(self: Session, step: (Scanner.Found) -> (), sent: (number, number) -> ())
	-- Ask this first, so that nobody waits for the reading if the program isn't there.
	local check = Program.start()
	local ok, problem = pcall(function()
		local found = Scanner.scan(step)
		local scripts, idOf = {}, {}
		for id, item in found.known do
			scripts[id] = toSend(id, item)
			idOf[item.target] = id
		end
		sent(0, #scripts)
		for _, refused in Program.send(check, scripts, function(count)
			sent(count, #scripts)
		end) do
			Scanner.note(found, "unread-script", found.known[refused.id].target)
		end
		local old = { check = self.check, known = self.known, idOf = self.idOf, lastId = self.lastId, numbers = self.numbers, items = self.items, objects = self.objects, unread = self.unread }
		self.check, self.known, self.idOf, self.lastId = check, found.known, idOf, #found.known
		self.numbers, self.items, self.objects, self.unread = found.numbers, found.items, found.objects, found.unread
		local answered, why = pcall(recheck, self, true)
		if not answered then
			for name, value in old :: any do
				(self :: any)[name] = value
			end
			error(why, 0)
		end
		check = old.check
	end)
	-- Now `check` is the one that isn't needed any more.
	if check ~= "" then
		pcall(Program.finish, check)
	end
	if not ok then
		error(problem, 0)
	end
end

function Session.isEmpty(self: Session): boolean
	return self.check == ""
end

-- Takes over what changed in the game since the last check. Returns whether anything did.
function Session.update(self: Session, changed: { [Instance]: boolean }): boolean
	if self.check == "" then
		return false
	end
	local scripts, gone = {}, {}
	for target in changed do
		local id = self.idOf[target]
		if not target:IsDescendantOf(game) then
			if id then
				table.insert(gone, id)
				self.known[id], self.idOf[target] = nil, nil
			end
			continue
		end
		local source = Scanner.read(target)
		local path = Program.clean(Paths.of(target))
		local old = if id then self.known[id] else nil
		if source and not (old and old.source == source and old.path == path) then
			if not id then
				self.lastId += 1
				id = self.lastId
				self.idOf[target] = id
			end
			self.known[id :: number] = { target = target, source = source, path = path }
			table.insert(scripts, toSend(id :: number, self.known[id :: number]))
		end
	end
	if #scripts == 0 and #gone == 0 then
		return false
	end
	if #gone > 0 then
		Program.remove(self.check, gone)
	end
	Program.send(self.check, scripts)
	recheck(self)
	return true
end

-- Adds what happened in a playtest to the list. Each playtest replaces the one before.
function Session.setEvents(self: Session, events: { any })
	local byPath: { [string]: number } = {}
	for id, item in self.known do
		byPath[item.path] = id
	end
	self.events = {}
	for _, event in events do
		if type(event) == "table" and type(event.rule) == "string" and type(event.where) == "string" then
			local where = Paths.original(event.where)
			table.insert(self.events, { rule = event.rule, where = where, line = tonumber(event.line), note = event.note, script = byPath[where] })
		end
	end
	if self.check ~= "" then
		recheck(self)
	end
end

-- Checks only what is inside one model, apart from everything else. Used for models that were just added.
function Session.inspect(root: Instance): { any }
	local found = Scanner.empty()
	local objects = root:GetDescendants()
	table.insert(objects, root)
	Scanner.look(objects, found, { bottom = -math.huge, teamColors = {} }, function() end)
	local check = Program.start()
	local ok, answer = pcall(function()
		local scripts = {}
		for id, item in found.known do
			scripts[id] = toSend(id, item)
		end
		Program.send(check, scripts)
		return Program.check(check, found.numbers, found.items)
	end)
	pcall(Program.finish, check)
	if not ok then
		error(answer, 0)
	end
	for _, finding in answer.findings do
		local item = found.known[finding.script]
		finding.target = if item then item.target else found.objects[finding.object]
	end
	return answer.findings
end

-- Changes ----------------------------------------------------------------------

-- Lets Studio's own Undo know about a change to the game. `work` returns whether it did anything.
function Session.record(name: string, work: () -> boolean): boolean
	-- This gives nothing during a playtest, or while another recording runs. The change is still fine.
	local asked, recording = pcall(function()
		return ChangeHistoryService:TryBeginRecording("ChatRuleChecker", name)
	end)
	local ok, changed = pcall(work)
	if asked and recording then
		pcall(function()
			ChangeHistoryService:FinishRecording(recording, if ok and changed then Enum.FinishRecordingOperation.Commit else Enum.FinishRecordingOperation.Cancel)
		end)
	end
	if not ok then
		error(changed, 0)
	end
	return changed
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
	return ok and matched and Scanner.read(target) == text
end

local function remember(self: Session, batch: { Change })
	table.insert(self.done, batch)
	if #self.done > MOST_UNDO then
		table.remove(self.done, 1)
	end
	-- After a new change, the old way forward no longer fits.
	table.clear(self.undone)
end

-- Whether this problem has a fix that can be used. A script with odd bytes was sent with question marks
-- instead, so its fix would damage it.
function Session.canFix(self: Session, finding: any): boolean
	local item = self.known[finding.script]
	return finding.fix ~= nil and item ~= nil and Program.clean(item.source) == item.source
end

local function fixOne(self: Session, finding: any): Change?
	local item = self.known[finding.script]
	if not item or not self:canFix(finding) or Scanner.read(item.target) ~= item.source then
		return nil
	end
	local fixed = Program.fix(self.check, finding.id)
	if not fixed or fixed == item.source or not replaceSource(item.target, item.source, fixed) then
		return nil
	end
	return { target = item.target, before = item.source, after = fixed }
end

-- Fixes these problems, and checks the game again after each one, because a fix can move or solve the others.
-- `step` runs before each fix and may stop with an error. What was fixed until then stays, and can be undone.
-- Returns how many were fixed, and what went wrong.
function Session.fix(self: Session, findings: { any }, step: ((number) -> ())?): (number, any)
	local wanted: { [string]: number } = {}
	for _, finding in findings do
		local key = Report.key(finding)
		wanted[key] = (wanted[key] or 0) + 1
	end
	local batch: { Change } = {}
	local ok, problem = true, nil
	Session.record(if #findings == 1 then "Fix a problem" else "Fix problems", function()
		ok, problem = pcall(function()
			while true do
				local nextOne
				for _, finding in self.findings do
					if (wanted[Report.key(finding)] or 0) > 0 and self:canFix(finding) then
						nextOne = finding
						break
					end
				end
				if not nextOne then
					break
				end
				if step then
					step(#batch)
				end
				wanted[Report.key(nextOne)] -= 1
				local change = fixOne(self, nextOne)
				if change then
					table.insert(batch, change)
					self:update({ [change.target] = true })
				end
			end
		end)
		return #batch > 0
	end)
	if #batch > 0 then
		remember(self, batch)
	end
	return #batch, if ok then nil else problem
end

-- Moves one batch of changes back (or forward again). Scripts that were edited since keep their edits.
local function move(self: Session, from: { { Change } }, to: { { Change } }, back: boolean): (number, number)
	local batch = table.remove(from)
	if not batch then
		return 0, 0
	end
	local moved: { Change } = {}
	Session.record(if back then "Undo a fix" else "Redo a fix", function()
		for index = if back then #batch else 1, if back then 1 else #batch, if back then -1 else 1 do
			local change = batch[index]
			local expected, text = change.after, change.before
			if not back then
				expected, text = change.before, change.after
			end
			-- Studio's own Undo may have been faster.
			if Scanner.read(change.target) == text or replaceSource(change.target, expected, text) then
				table.insert(moved, if back then 1 else #moved + 1, change)
			end
		end
		return #moved > 0
	end)
	if #moved > 0 then
		table.insert(to, moved)
		local targets = {}
		for _, change in moved do
			targets[change.target] = true
		end
		self:update(targets)
	end
	return #moved, #batch
end

-- Both return how many changes were moved, and how many there were.
function Session.undo(self: Session): (number, number)
	return move(self, self.done, self.undone, true)
end

function Session.redo(self: Session): (number, number)
	return move(self, self.undone, self.done, false)
end

-- Every script that a fix changed.
function Session.fixed(self: Session): { [Instance]: boolean }
	local targets = {}
	for _, list in { self.done, self.undone } do
		for _, batch in list do
			for _, change in batch do
				targets[change.target] = true
			end
		end
	end
	return targets
end

-- Takes something out of the game, in a way that Studio's own Undo brings back.
function Session.remove(object: Instance): boolean
	return Session.record("Remove a model", function()
		-- Not Destroy, which can't be undone.
		return (pcall(function()
			(object :: any).Parent = nil
		end))
	end)
end

return Session
