-- One checked game: its scripts, its problems, and every change that was made to it. Knows nothing about the window.
-- The only thing in this plugin that changes a script is replaceSource, and it only runs after the person agreed.

local ChangeHistoryService = game:GetService("ChangeHistoryService")
local ScriptEditorService = game:GetService("ScriptEditorService")

local Fixes = require("./Fixes")
local Objects = require("./Objects")
local Paths = require("./Paths")
local Program = require("./Program")
local Report = require("./Report")
local Scanner = require("./Scanner")

local Session = {}
Session.__index = Session

local MOST_UNDO = 50

type Change = { target: any, before: string, after: string }
-- What was changed together. `name` is what Studio's own history calls the step.
type Batch = { name: string, changes: { Change } }
type Known = Scanner.Known
type Set = { [Instance]: boolean }
export type Session = typeof(setmetatable({} :: {
	-- What the last scan found. `update` keeps it the same as the game.
	check: string, -- The program's name for this check. Empty before the first one.
	known: { [number]: Known }, -- By the number that the program knows each script by.
	idOf: { [Instance]: number },
	lastId: number,
	watched: { Instance },
	isWatched: Set,
	unreadable: Set,
	things: Scanner.Things,
	-- What the program and the list of findings don't know yet. This is kept until both do, so nothing gets lost
	-- when the program is away.
	changed: Set,
	unsent: { [number]: boolean },
	unremoved: { [number]: boolean },
	isStale: boolean,

	events: { Program.Item }, -- From the last playtest.
	findings: { any },
	checked: boolean, -- Whether there was a check before, so that something can be new.
	scripts: number,
	unread: number,
	done: { Batch }, -- For undo.
	undone: { Batch }, -- For redo.
	steps: { [string]: { batch: string, back: boolean } }, -- What each step in Studio's own history did to which batch.
	lastStep: number,
}, Session))

-- The part of a session that belongs to one scan.
local function newScan(): any
	return {
		check = "", known = {}, idOf = {}, lastId = 0, watched = {}, isWatched = {}, unreadable = {}, things = { items = {}, objects = {}, numbers = {} },
		changed = {}, unsent = {}, unremoved = {}, isStale = false,
	}
end

function Session.new(): Session
	local self = newScan()
	self.events, self.findings, self.checked, self.scripts, self.unread, self.done, self.undone = {}, {}, false, 0, 0, {}, {}
	self.steps, self.lastStep = {}, 0
	return setmetatable(self, Session) :: any
end

local function doNothing() end

local function watch(self: Session, object: Instance)
	if not self.isWatched[object] then
		self.isWatched[object] = true
		table.insert(self.watched, object)
	end
end

-- Sends the program what it doesn't know yet. A script that is too large to send counts as one that can't be read.
local function sendChanges(self: Session, sent: ((number, number) -> ())?)
	local gone, scripts = {}, {}
	for id in self.unremoved do
		table.insert(gone, id)
	end
	for id in self.unsent do
		local item = self.known[id]
		table.insert(scripts, { id = id, name = Program.clean(item.target.Name), path = item.path, source = Program.clean(item.source) })
	end
	table.sort(scripts, function(a, b)
		return a.id < b.id
	end)
	if #gone > 0 then
		Program.remove(self.check, gone)
		table.clear(self.unremoved)
	end
	local refused = Program.send(self.check, scripts, if sent then function(count)
		sent(count, #scripts)
	end else nil)
	table.clear(self.unsent)
	for _, script in refused do
		local target = self.known[script.id].target
		self.known[script.id], self.idOf[target] = nil, nil
		self.unreadable[target] = true
	end
end

-- Asks the program to check everything that was sent, and keeps the answer. What is new stays marked until the
-- person starts the next check.
local function recheck(self: Session, started: boolean?)
	local items = table.clone(self.things.items)
	table.move(self.events, 1, #self.events, #items + 1, items)
	local answer = Program.check(self.check, self.things.numbers, items)
	local before = {}
	for _, finding in self.findings do
		before[Report.key(finding)] = finding.new
	end
	for _, finding in answer.findings do
		local item = self.known[finding.script]
		finding.item = item
		finding.target = if item then item.target else self.things.objects[finding.object]
		for _, step in finding.path or {} do
			step.target = self.known[step.script].target
		end
		-- A script with odd bytes was sent with question marks instead, so its fix would damage it.
		finding.fixable = finding.edits ~= nil and item ~= nil and Program.clean(item.source) == item.source
		local wasNew = before[Report.key(finding)]
		finding.new = self.checked and (wasNew == nil or (wasNew and not started))
	end
	self.checked, self.isStale = true, false
	self.findings, self.scripts, self.unread = answer.findings, answer.scripts, 0
	for _, item in self.things.items do
		self.unread += if item.rule == "unread-script" then 1 else 0
	end
end

-- Reads and checks the whole game. If it stops halfway, everything stays as it was.
function Session.scan(self: Session, step: (number) -> (), sent: (number, number) -> ())
	-- Ask this first, so that nobody waits for the reading if the program isn't there.
	local check = Program.start()
	local old: any = {}
	local ok, problem = pcall(function()
		local found = Scanner.scan(function(found)
			step(#found.known)
		end)
		local scan = newScan()
		scan.check, scan.lastId, scan.unreadable = check, #found.known, found.unreadable
		for id, item in found.known do
			scan.known[id], scan.idOf[item.target], scan.unsent[id] = item, id, true
		end
		for name, value in scan do
			old[name] = (self :: any)[name];
			(self :: any)[name] = value
		end
		for _, object in found.watched do
			watch(self, object)
		end
		sent(0, #found.known)
		sendChanges(self, sent)
		self.things = Scanner.check(self.watched, self.unreadable, Objects.world(), function()
			step(#found.known)
		end)
		recheck(self, true)
	end)
	if ok then
		check = old.check
	else
		for name, value in old do
			(self :: any)[name] = value
		end
	end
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

-- Whether something changed that isn't in the list of findings yet.
function Session.isBehind(self: Session): boolean
	return self.isStale or next(self.changed) ~= nil
end

-- Notes what became of one thing in the game.
local function takeOver(self: Session, target: Instance)
	local id = self.idOf[target]
	local isHere = target:IsDescendantOf(game)
	local source = if isHere and Scanner.isScript(target) then Scanner.read(target) else nil
	if isHere and Scanner.isWorthALook(target) then
		watch(self, target)
	end
	self.unreadable[target] = if isHere and Scanner.isScript(target) and not source then true else nil
	if source then
		local old, path = self.known[id or 0], Scanner.pathOf(target)
		if old and old.source == source and old.path == path then
			return
		end
		if not id then
			self.lastId += 1
			id = self.lastId
			self.idOf[target] = id
		end
		self.known[id], self.unsent[id] = { target = target, source = source, path = path }, true
		self.isStale = true
	elseif id then
		self.known[id], self.idOf[target], self.unsent[id] = nil, nil, nil
		self.unremoved[id] = true
		self.isStale = true
	end
end

-- The program was opened again and knows nothing, so it gets everything once more.
local function startAgain(self: Session)
	self.check = Program.start()
	self.isStale = true
	table.clear(self.unremoved)
	for id in self.known do
		self.unsent[id] = true
	end
end

-- Runs something that needs the program, and once more if the program was restarted.
local function withProgram(self: Session, work: () -> ())
	local ok, problem = pcall(work)
	if not ok and problem == Program.RESTARTED then
		startAgain(self)
		work()
	elseif not ok then
		error(problem, 0)
	end
end

-- Makes the list fit the game again. `changed` is what surely needs a look, but everything that Studio can be
-- quiet about is compared too: names, spawns, and scripts that other tools write to. `step` runs between small
-- pieces of work and may wait.
-- Returns whether the findings changed. If it stops with an error, the next call carries on where this one stopped.
function Session.update(self: Session, changed: { [Instance]: boolean }, step: (() -> ())?): boolean
	if self.check == "" then
		return false
	end
	local pause = step or doNothing
	for target in changed do
		self.changed[target] = true
	end
	for _, item in self.known do
		pause()
		if not item.target:IsDescendantOf(game) or Scanner.pathOf(item.target) ~= item.path or Scanner.read(item.target) ~= item.source then
			self.changed[item.target] = true
		end
	end
	for target in self.changed do
		takeOver(self, target)
	end
	table.clear(self.changed)
	local watched = {}
	for _, object in self.watched do
		pause()
		if object:IsDescendantOf(game) then
			table.insert(watched, object)
		else
			self.isWatched[object], self.unreadable[object] = nil, nil
		end
	end
	self.watched = watched
	local updated = false
	withProgram(self, function()
		if self.isStale then
			sendChanges(self)
		end
		local things = Scanner.check(self.watched, self.unreadable, Objects.world(), pause)
		if not Scanner.isSame(things, self.things) then
			self.things, self.isStale = things, true
		end
		if self.isStale then
			recheck(self)
			updated = true
		end
	end)
	return updated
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
	self.isStale = true
	self:update({})
end

-- Checks only what is inside one model, apart from everything else. Used for models that were just added.
function Session.inspect(root: Instance): { any }
	local found = Scanner.empty()
	local objects = root:GetDescendants()
	table.insert(objects, root)
	Scanner.collect(objects, found, doNothing)
	local things = Scanner.check(found.watched, found.unreadable, nil, doNothing)
	local check = Program.start()
	local ok, answer = pcall(function()
		local scripts = {}
		for id, item in found.known do
			scripts[id] = { id = id, name = Program.clean(item.target.Name), path = item.path, source = Program.clean(item.source) }
		end
		Program.send(check, scripts)
		return Program.check(check, things.numbers, things.items)
	end)
	pcall(Program.finish, check)
	if not ok then
		error(answer, 0)
	end
	for _, finding in answer.findings do
		local item = found.known[finding.script]
		finding.target = if item then item.target else things.objects[finding.object]
	end
	return answer.findings
end

-- Changes ----------------------------------------------------------------------

-- Studio's history never keeps the text of a script, so its own Undo can't bring that back. But it tells the name of
-- the step that it undoes, and then `follow` moves the text. For a step there has to be a change that Studio does keep:
-- an attribute that is there for a moment. Nothing of it stays in the game.
local MARK, MARK_SECONDS = "ChatRuleCheckerStep", 0.1

local function mark(name: string)
	local place = game:GetService("ServerStorage")
	place:SetAttribute(MARK, name)
	pcall(task.wait, MARK_SECONDS)
	place:SetAttribute(MARK, nil)
end

-- Makes a change to the game one step for Studio's own Undo. `work` returns whether it did anything.
-- `step` is the name for a change of script text, which needs a mark.
function Session.record(title: string, work: () -> boolean, step: string?): boolean
	-- This gives nothing during a playtest, or while another recording runs. The change is still fine.
	local asked, recording = pcall(function()
		-- What nobody recorded until now would be undone together with this change.
		if not ChangeHistoryService:IsRecordingInProgress() then
			ChangeHistoryService:SetWaypoint("Before Chat Rule Checker")
		end
		return ChangeHistoryService:TryBeginRecording(step or "ChatRuleChecker", title)
	end)
	local ok, changed = pcall(work)
	if asked and recording then
		pcall(function()
			if ok and changed and step then
				mark(step)
			end
		end)
		pcall(function()
			ChangeHistoryService:FinishRecording(recording, if ok and changed then Enum.FinishRecordingOperation.Commit else Enum.FinishRecordingOperation.Cancel)
		end)
	end
	if not ok then
		error(changed, 0)
	end
	return changed
end

-- A name for the next step. The time is in it, because Studio's history can still have steps from before the plugin was
-- started again.
local function nextStep(self: Session): string
	self.lastStep += 1
	return `ChatRuleChecker {os.time()} {self.lastStep}`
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

local function remember(self: Session, batch: Batch)
	table.insert(self.done, batch)
	self.steps[batch.name] = { batch = batch.name, back = false }
	if #self.done > MOST_UNDO then
		table.remove(self.done, 1)
	end
	-- After a new change, the old way forward no longer fits.
	table.clear(self.undone)
end

-- Writes one fix. Returns nil if the script isn't the one that was checked any more.
local function fixOne(self: Session, finding: any): Change?
	local item: Known = finding.item
	if self.known[finding.script] ~= item or Scanner.read(item.target) ~= item.source then
		return nil
	end
	local fixed = Fixes.apply(item.source, finding.edits)
	if not fixed or fixed == item.source or not replaceSource(item.target, item.source, fixed) then
		return nil
	end
	return { target = item.target, before = item.source, after = fixed }
end

-- Fixes these problems. Fixes in one script can move or solve each other, so each round fixes at most one problem in
-- each script, and then the game is checked again. `step` runs before each fix and may stop with an error.
-- What was fixed until then stays, and can be undone. Returns how many were fixed, and what went wrong.
function Session.fix(self: Session, findings: { any }, step: ((number) -> ())?): (number, any)
	local wanted: { [string]: number } = {}
	for _, finding in findings do
		local key = Report.key(finding)
		wanted[key] = (wanted[key] or 0) + 1
	end
	local batch: { Change } = {}
	local wasRestarted = false

	local function writeRound(round: { any }, good: { boolean }, changed: { [Instance]: boolean })
		for index, finding in round do
			if step then
				step(#batch)
			end
			wanted[Report.key(finding)] -= 1
			local change = if good[index] then fixOne(self, finding) else nil
			if change then
				table.insert(batch, change)
				changed[change.target] = true
			end
		end
	end
	local function fixRound(): boolean
		local round, ids, seen = {}, {}, {}
		for _, finding in self.findings do
			if finding.fixable and not seen[finding.script] and (wanted[Report.key(finding)] or 0) > 0 then
				seen[finding.script] = true
				table.insert(round, finding)
				table.insert(ids, finding.id)
			end
		end
		if #round == 0 then
			return false
		end
		local answered, good = pcall(Program.tryFixes, self.check, ids)
		if not answered then
			if good ~= Program.RESTARTED or wasRestarted then
				error(good, 0)
			end
			wasRestarted = true
			startAgain(self)
			self:update({})
			return true
		end
		local changed = {}
		local ok, problem = pcall(writeRound, round, good, changed)
		if next(changed) then
			self:update(changed)
		end
		if not ok then
			error(problem, 0)
		end
		return true
	end

	local ok, problem = true, nil
	local name = nextStep(self)
	Session.record(if #findings == 1 then "Fix a problem" else "Fix problems", function()
		ok, problem = pcall(function()
			while fixRound() do
			end
		end)
		return #batch > 0
	end, name)
	if #batch > 0 then
		remember(self, { name = name, changes = batch })
	end
	return #batch, if ok then nil else problem
end

-- Moves one batch of changes back (or forward again). Scripts that were edited since keep their edits, and can be
-- tried again later. `step` is the name of the new step in Studio's history, if there should be one.
-- Returns how many changes were moved, how many there were, and what went wrong afterwards.
local function move(self: Session, back: boolean, name: string?, step: string?): (number, number, any)
	local from, to = self.done, self.undone
	if not back then
		from, to = to, from
	end
	local index = #from
	while name and index > 0 and from[index].name ~= name do
		index -= 1
	end
	local batch = from[index]
	if not batch then
		return 0, 0, nil
	end
	local changes = batch.changes
	local moved: { Change }, left: { Change } = {}, {}
	local isEdited = false
	local function write(): boolean
		-- One script can be in a batch more than once, so undo has to go backwards.
		for at = if back then #changes else 1, if back then 1 else #changes, if back then -1 else 1 do
			local change = changes[at]
			local expected, text = change.after, change.before
			if not back then
				expected, text = change.before, change.after
			end
			-- The person may have been faster, with Undo in the script itself.
			local now = Scanner.read(change.target)
			local isMoved = now == text or replaceSource(change.target, expected, text)
			isEdited = isEdited or (not isMoved and now ~= expected)
			local list = if isMoved then moved else left
			table.insert(list, if back then 1 else #list + 1, change)
		end
		return #moved > 0
	end
	if step then
		Session.record(if back then "Undo a fix" else "Redo a fix", write, step)
		self.steps[step] = { batch = batch.name, back = back }
	else
		write()
	end
	table.remove(from, index)
	if #left > 0 then
		-- What the person edited may never fit again, so it must not stand in the way of older changes.
		table.insert(from, if isEdited then 1 else index, { name = batch.name, changes = left })
	end
	if #moved == 0 then
		return 0, #changes, nil
	end
	table.insert(to, { name = batch.name, changes = moved })
	local targets = {}
	for _, change in moved do
		targets[change.target] = true
	end
	local ok, problem = pcall(self.update, self, targets)
	return #moved, #changes, if ok then nil else problem
end

function Session.undo(self: Session): (number, number, any)
	return move(self, true, nil, nextStep(self))
end

function Session.redo(self: Session): (number, number, any)
	return move(self, false, nil, nextStep(self))
end

-- Whether a step in Studio's history is about script text that this plugin changed.
function Session.isStep(self: Session, name: string): boolean
	return self.steps[name] ~= nil
end

-- Studio undid (or did again) the step with this name, so the text of the scripts has to follow.
-- Returns whether that means back, and then the same as `undo`.
function Session.follow(self: Session, name: string, undone: boolean): (boolean, number, number, any)
	local step = self.steps[name]
	-- To undo an undo is to do it again.
	local back = step.back ~= undone
	return back, move(self, back, step.batch)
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
