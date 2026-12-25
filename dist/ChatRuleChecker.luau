--!optimize 2
-- Chat Rule Checker. Free and open source (MIT OR Apache-2.0). It only changes a script when you press Apply.

local CleanerModule = (function()
-- Remembers what has to be undone when the plugin stops, and undoes it in the opposite order.

local Cleaner = {}
Cleaner.__index = Cleaner

type Cleaner = typeof(setmetatable({} :: { work: { () -> () } }, Cleaner))

function Cleaner.new(): Cleaner
	return setmetatable({ work = {} }, Cleaner)
end

function Cleaner.add(self: Cleaner, work: () -> ())
	table.insert(self.work, work)
end

function Cleaner.listen(self: Cleaner, signal: any, handler: (...any) -> ())
	local connection = signal:Connect(handler)
	self:add(function()
		connection:Disconnect()
	end)
end

function Cleaner.clean(self: Cleaner)
	-- One failure must not keep the rest from being cleaned up.
	while #self.work > 0 do
		pcall(table.remove(self.work) :: () -> ())
	end
end

return Cleaner
end)()

local PathsModule = (function()
-- Names for things in the game, as people see them in the Explorer.

local Paths = {}

-- A blank name would be invisible on screen, so it is spelled out.
function Paths.of(object: Instance): string
	local names, at = {}, object :: Instance?
	while at and at ~= game do
		table.insert(names, 1, if string.find(at.Name, "%S") then at.Name else "(blank name)")
		at = at.Parent
	end
	return table.concat(names, ".")
end

-- While the game runs, a player has copies of what is in the Starter folders. This gives the original's path.
function Paths.original(path: string): string
	for from, to in {
		["^Players%.[^.]+%.PlayerGui%."] = "StarterGui.",
		["^Players%.[^.]+%.Backpack%."] = "StarterPack.",
		["^Players%.[^.]+%.PlayerScripts%."] = "StarterPlayer.StarterPlayerScripts.",
	} do
		local original, count = string.gsub(path, from, to)
		if count > 0 then
			return original
		end
	end
	return path
end

return Paths
end)()

local SettingsModule = (function()
-- What the plugin remembers after Studio is closed. Everything that is read is checked first, because the file can be damaged, and other versions of the plugin write to it too.

local HttpService = game:GetService("HttpService")

local Settings = {}
Settings.__index = Settings

local KEY = "ChatRuleChecker_Settings"
local OFF_KEY, VIEWS_KEY = "ChatRuleChecker_Off", "ChatRuleChecker_Views"
local MOST_VIEWS, LONGEST_TEXT = 20, 200
-- Goes up when older versions could no longer read what `export` makes.
local FORMAT = 1
local DEFAULTS = {
	watch = true, -- Check again by itself when a script changes.
	models = true, -- Look at models as they are added.
	playtest = true, -- Collect errors and wrong spawns during a playtest.
}

-- A saved search.
type View = { name: string, text: string, labels: { string }, new: boolean, fixable: boolean }
type Settings = typeof(setmetatable({} :: {
	plugin: any,
	values: { [string]: boolean },
	off: { [string]: boolean }, -- Names of the rules that the person turned off, in every game.
	views: { View },
	ignoredKey: string,
	ignored: { [string]: boolean },
}, Settings))

-- Studio's settings file can be damaged by keys with dots, quotes, line ends or backslashes, and code is full of those. So only a short code made from the text is kept.
function Settings.code(text: string): string
	local first, second = 7, 11
	for index = 1, #text do
		local byte = string.byte(text, index)
		first = (first * 31 + byte) % 4294967296
		second = (second * 131 + byte) % 4294967296
	end
	return string.format("%08x%08x", first, second)
end

-- Quotes and backslashes in values damage the file too, so everything unusual is written as its number.
local function pack(text: string): string
	return (string.gsub(text, "[^%w _-]", function(letter)
		return string.format("%%%02x", string.byte(letter))
	end))
end
local function unpack(text: string): string
	return (string.gsub(text, "%%(%x%x)", function(number)
		return string.char(tonumber(number, 16) :: number)
	end))
end

local function isRule(name: any): boolean
	return type(name) == "string" and string.find(name, "^[%w-]+$") ~= nil
end
local function isCode(key: any): boolean
	return type(key) == "string" and #key == 16 and not string.find(key, "%X")
end
-- Turns something that was saved or pasted into a saved search, or nil if it isn't one.
local function readView(value: any, read: (string) -> string): View?
	if type(value) ~= "table" or type(value.name) ~= "string" or type(value.text) ~= "string" or type(value.labels) ~= "table" then
		return nil
	end
	local labels = {}
	for _, label in value.labels do
		if type(label) == "string" then
			table.insert(labels, read(label))
		end
	end
	table.sort(labels)
	return { name = string.sub(read(value.name), 1, LONGEST_TEXT), text = string.sub(read(value.text), 1, LONGEST_TEXT), labels = labels, new = value.new == true, fixable = value.fixable == true }
end

-- `place` names the game, so that each game has its own list of ignored problems.
function Settings.new(plugin: any, place: string): Settings
	local self = setmetatable({ plugin = plugin, values = {}, off = {}, views = {}, ignoredKey = "ChatRuleChecker_Ignored_" .. place, ignored = {} }, Settings)
	self:load()
	return self
end

function Settings.load(self: Settings)
	local function read(key: string): { [any]: any }
		local ok, value = pcall(function()
			return self.plugin:GetSetting(key)
		end)
		return if ok and type(value) == "table" then value else {}
	end
	local values = read(KEY)
	for name, default in DEFAULTS do
		self.values[name] = if type(values[name]) == "boolean" then values[name] else default
	end
	self.off = {}
	for rule, value in read(OFF_KEY) do
		if isRule(rule) and value == true then
			self.off[rule] = true
		end
	end
	-- Studio gives lists back as maps, with numbers written as text.
	local saved, views = read(VIEWS_KEY), {}
	for index = 1, MOST_VIEWS do
		local view = readView(saved[tostring(index)] or saved[index], unpack)
		if view then
			table.insert(views, view)
		end
	end
	self.views = views
	self.ignored = {}
	for key, value in read(self.ignoredKey) do
		if type(key) == "string" and value == true then
			-- Versions before 2026-12-25 kept the text itself.
			self.ignored[if isCode(key) then key else Settings.code(key)] = true
		end
	end
end

local function write(self: Settings, key: string, value: any)
	-- Remembering is a convenience. If it fails, checking still works.
	pcall(function()
		self.plugin:SetSetting(key, value)
	end)
end

function Settings.get(self: Settings, name: string): boolean
	return self.values[name]
end

function Settings.set(self: Settings, name: string, value: boolean)
	assert(DEFAULTS[name] ~= nil and type(value) == "boolean", "unknown setting")
	self.values[name] = value
	write(self, KEY, self.values)
end

function Settings.isIgnored(self: Settings, key: string): boolean
	return self.ignored[Settings.code(key)] == true
end

function Settings.ignore(self: Settings, keys: string | { string })
	for _, key in if type(keys) == "table" then keys else { keys } do
		self.ignored[Settings.code(key)] = true
	end
	write(self, self.ignoredKey, self.ignored)
end

function Settings.showIgnored(self: Settings)
	self.ignored = {}
	write(self, self.ignoredKey, self.ignored)
end

function Settings.isOff(self: Settings, rule: string): boolean
	return self.off[rule] == true
end

function Settings.turnOff(self: Settings, rule: string, off: boolean)
	assert(isRule(rule), "not the name of a rule")
	self.off[rule] = if off then true else nil
	write(self, OFF_KEY, self.off)
end

local function writeViews(self: Settings)
	local list = {}
	for index, view in self.views do
		local labels = {}
		for place, label in view.labels do
			labels[tostring(place)] = pack(label)
		end
		list[tostring(index)] = { name = pack(view.name), text = pack(view.text), labels = labels, new = view.new, fixable = view.fixable }
	end
	write(self, VIEWS_KEY, list)
end

-- A search with the same name is replaced. The oldest one makes room.
function Settings.saveView(self: Settings, view: View)
	self:removeView(view.name)
	table.insert(self.views, view)
	if #self.views > MOST_VIEWS then
		table.remove(self.views, 1)
	end
	writeViews(self)
end

function Settings.removeView(self: Settings, name: string)
	for index, view in self.views do
		if view.name == name then
			table.remove(self.views, index)
			break
		end
	end
	writeViews(self)
end

local function names(set: { [string]: boolean }): { string }
	local list = {}
	for name in set do
		table.insert(list, name)
	end
	table.sort(list)
	return list
end

-- Everything as text, to use on another computer or to give to the rest of the team.
function Settings.export(self: Settings): string
	return HttpService:JSONEncode({ chatRuleChecker = FORMAT, values = self.values, off = names(self.off), views = self.views, ignored = names(self.ignored) })
end

-- Takes over what `export` made. What was ignored and saved here stays. Returns false if it isn't such a text.
function Settings.import(self: Settings, text: string): boolean
	local ok, data = pcall(function()
		return HttpService:JSONDecode(text)
	end)
	if not ok or type(data) ~= "table" or data.chatRuleChecker ~= FORMAT then
		return false
	end
	local function part(name: string): { [any]: any }
		return if type(data[name]) == "table" then data[name] else {}
	end
	for name in DEFAULTS do
		if type(part("values")[name]) == "boolean" then
			self:set(name, part("values")[name])
		end
	end
	for _, rule in part("off") do
		if isRule(rule) then
			self:turnOff(rule, true)
		end
	end
	for _, value in part("views") do
		local view = readView(value, function(same)
			return same
		end)
		if view then
			self:saveView(view)
		end
	end
	for _, code in part("ignored") do
		if isCode(code) then
			self.ignored[code] = true
		end
	end
	write(self, self.ignoredKey, self.ignored)
	return true
end

return Settings
end)()

local ProgramModule = (function()
-- Talks to the checker program (sharp-luau), which runs next to Studio on the same computer.
-- It says what it needs and what it answers in sharp-luau/src/server.rs.

local HttpService = game:GetService("HttpService")

local Program = {}

-- Studio refuses the address written as numbers.
local ADDRESS = "http://localhost:34910"
local PROTOCOL = 3
-- Studio refuses requests over 1 MB. Quotes and line ends take twice the space once they're packed.
local LARGEST_REQUEST, USUAL_BATCH = 1_000_000, 400_000

Program.NOT_RUNNING = "The checker program isn't running. Open ChatRuleChecker, the program you downloaded, then press Check my game again. If Studio asks whether this plugin may use localhost, allow it: that is your own computer."

-- The program doesn't know this check. It was opened again, or other games needed the room.
Program.RESTARTED = "The checker program was restarted. Check your game again."

type Script = { id: number, name: string, path: string, source: string }
-- Something the plugin noticed by itself. `object` is its place in the session's list of objects.
type Item = { rule: string, where: string, object: number?, script: number?, line: number?, note: string? }

-- Sends one request. Stops with an error in plain words if there is no good answer.
local function ask(path: string, body: string): any
	local ok, response = pcall(function()
		return HttpService:RequestAsync({
			Url = ADDRESS .. path,
			Method = "POST",
			Headers = { ["Content-Type"] = "application/json", ["X-Sharp-Luau"] = "1" },
			Body = body,
		})
	end)
	if not ok then
		local problem = tostring(response)
		error(if string.find(problem, "ConnectFail", 1, true) then Program.NOT_RUNNING else `{Program.NOT_RUNNING} (Studio said: {problem})`, 0)
	end
	local read, answer = pcall(function()
		return HttpService:JSONDecode(response.Body)
	end)
	if not read or type(answer) ~= "table" then
		error("Something else than the checker program answered. Is another program using port 34910?", 0)
	end
	if response.StatusCode == 410 then
		error(Program.RESTARTED, 0)
	end
	if not response.Success then
		error(tostring(answer.error), 0)
	end
	return answer
end

-- Only valid text can be sent. Old scripts sometimes hold other bytes, mostly in comments.
function Program.clean(text: string): string
	return if utf8.len(text) then text else (string.gsub(text, "[\128-\255]", "?"))
end

function Program.start(): string
	return ask("/start", HttpService:JSONEncode({ protocol = PROTOCOL })).check
end

-- Sends scripts in as few requests as possible. Returns the ones that are too large to send.
function Program.send(check: string, scripts: { Script }, progress: ((number) -> ())?): { Script }
	local refused: { Script } = {}
	local function send(batch: { Script })
		local body = HttpService:JSONEncode({ check = check, scripts = batch })
		if #body <= LARGEST_REQUEST then
			ask("/scripts", body)
		elseif #batch == 1 then
			table.insert(refused, batch[1])
		else
			local half = #batch // 2
			send(table.move(batch, 1, half, 1, {}))
			send(table.move(batch, half + 1, #batch, 1, {}))
		end
	end
	local batch: { Script }, size = {}, 0
	for index, item in scripts do
		table.insert(batch, item)
		size += #item.source + 200
		if size >= USUAL_BATCH or index == #scripts then
			send(batch)
			batch, size = {}, 0
			if progress then
				progress(index)
			end
		end
	end
	return refused
end

function Program.check(check: string, numbers: { string }, items: { Item }): { scripts: number, findings: { any } }
	return ask("/check", HttpService:JSONEncode({ check = check, numbers = numbers, items = items }))
end

-- Forgets scripts that are no longer in the game.
function Program.remove(check: string, ids: { number })
	ask("/scripts", HttpService:JSONEncode({ check = check, scripts = {}, remove = ids }))
end

-- Forgets a whole check. The program only has room for a few.
function Program.finish(check: string)
	ask("/finish", HttpService:JSONEncode({ check = check }))
end

-- During a playtest the plugin runs a second time, inside the running game. The program carries its news to the
-- plugin in the window where the game is made.
function Program.report(place: string, events: { any })
	ask("/report", HttpService:JSONEncode({ game = place, events = events }))
end
function Program.reports(place: string): { any }
	return ask("/reports", HttpService:JSONEncode({ game = place })).events
end

-- Tries the fixes of these findings. Returns whether each one solves its problem without making another.
function Program.tryFixes(check: string, findings: { number }): { boolean }
	return ask("/fix", HttpService:JSONEncode({ check = check, findings = findings })).good
end

return Program
end)()

local FixesModule = (function()
-- The changes that fix a problem. The checker program says what to change, and this makes the new text itself, so
-- that what is written is exactly what was shown.

local Fixes = {}

-- `start` and `end` are where the old text begins and ends, in bytes, counted from 0.
type Edit = { start: number, ["end"]: number, old: string, text: string, line: number }

-- Returns the fixed text, or nil if the edits don't fit this text.
function Fixes.apply(source: string, edits: { Edit }): string?
	local ordered = table.clone(edits)
	table.sort(ordered, function(a, b)
		return a.start < b.start
	end)
	local parts, done = {}, 0
	for _, edit in ordered do
		if edit.start < done or edit.start > #source or string.sub(source, edit.start + 1, edit["end"]) ~= edit.old or edit["end"] ~= edit.start + #edit.old then
			return nil
		end
		table.insert(parts, string.sub(source, done + 1, edit.start))
		table.insert(parts, edit.text)
		done = edit["end"]
	end
	table.insert(parts, string.sub(source, done + 1))
	return table.concat(parts)
end

local function trim(text: string): string
	return (string.gsub(text, "^%s*(.-)%s*$", "%1"))
end

-- The same changes in words.
function Fixes.preview(edits: { Edit }): string
	local parts = {}
	for _, edit in edits do
		local text = trim(edit.text)
		table.insert(parts, if edit.old == "" then `Line {edit.line}: add this\n{text}` else `Line {edit.line}: change this\n{edit.old}\nto this\n{text}`)
	end
	return table.concat(parts, "\n\n")
end

return Fixes
end)()

local ReportModule = (function()
-- Turns findings into groups, a one-line summary, plain text and a question for an AI.

local Report = {}

-- Most urgent first, with how the summary counts them.
local LABELS = {
	{ name = "Fix this", count = "to fix" },
	{ name = "Hackable", count = "hackable" },
	{ name = "Hidden code", count = "with hidden code" },
	{ name = "Bug", count = "likely to cause bugs" },
	{ name = "Check this", count = "to check" },
	{ name = "February 2027", count = "to change by February 2027" },
	{ name = "May 2027", count = "to change by May 2027" },
}
local MANY = 3
local LINES_AROUND, STEP_LINES_AROUND = 15, 8
local ORDER = {}
for index, label in LABELS do
	ORDER[label.name] = index
end

type Place = { where: string?, line: number?, target: any, finding: any }
-- `meet` is one line where many of the problems in a group come together.
type Meet = { where: string, line: number, count: number, target: any }
type Group = { key: string, label: string, title: string, why: string, todo: string, places: { Place }, meet: Meet? }

-- In a big game, twenty problems can all pass through one function. Fixing it there is far less work.
local function findMeet(places: { Place }): Meet?
	local count: { [string]: Meet } = {}
	local best: Meet? = nil
	for _, place in places do
		local path = place.finding.path
		local step = if path then path[#path] else nil
		if step then
			local key = step.where .. ":" .. step.line
			local meet = count[key] or { where = step.where, line = step.line, count = 0, target = step.target }
			count[key] = meet
			meet.count += 1
			if meet.count >= MANY and (not best or meet.count > best.count) then
				best = meet
			end
		end
	end
	return best
end

function Report.meetText(meet: Meet): string
	return `{meet.count} of these meet at {meet.where}, line {meet.line}. Look there first: one fix there may solve them all.`
end

-- Problems with the same reason and the same advice belong together.
function Report.groupKey(finding): string
	return finding.rule .. finding.why .. finding.todo
end

-- Most urgent kinds first, and what is new first in each kind.
function Report.group(findings): { Group }
	local groups: { Group } = {}
	local byKey: { [string]: Group } = {}
	for _, finding in findings do
		local key = Report.groupKey(finding)
		local group = byKey[key]
		if not group then
			group = { key = key, label = finding.label, title = finding.title, why = finding.why, todo = finding.todo, places = {}, meet = nil }
			byKey[key] = group
			table.insert(groups, group)
		end
		table.insert(group.places, { where = finding.where, line = finding.line, target = finding.target, finding = finding })
	end
	local position = {}
	for index, group in groups do
		position[group] = index
		local new, old = {}, {}
		for _, place in group.places do
			table.insert(if place.finding.new then new else old, place)
		end
		group.places = table.move(old, 1, #old, #new + 1, new)
		group.meet = findMeet(group.places)
	end
	table.sort(groups, function(a, b)
		if ORDER[a.label] ~= ORDER[b.label] then
			return ORDER[a.label] < ORDER[b.label]
		end
		return position[a] < position[b]
	end)
	return groups
end

-- Names a finding in a way that survives edits elsewhere in the script, so it can be ignored for good.
function Report.key(finding): string
	return `{finding.rule}|{finding.where or ""}|{finding.code or ""}`
end

-- Which findings to show. `text` is looked for in everything a person can read about a finding. `labels` and
-- `label` both have to fit, if they are there. `only` is one script.
type Filter = { text: string, label: string?, labels: { string }?, inside: { Instance }?, only: Instance?, new: boolean, fixable: boolean? }

-- Searches that are always there.
Report.PRESETS = {
	{ name = "Security", text = "", labels = { "Hackable", "Hidden code" }, new = false, fixable = false },
	{ name = "Roblox rules", text = "", labels = { "Fix this", "Check this", "February 2027", "May 2027" }, new = false, fixable = false },
	{ name = "Broken things", text = "", labels = { "Bug" }, new = false, fixable = false },
}

-- "door -shop "wait for"" has three parts. A part with a minus must not be there. Quotes keep words together.
local lastSearch, lastParts = "", {} :: { { text: string, isOut: boolean } }
local function readSearch(text: string): { { text: string, isOut: boolean } }
	if text == lastSearch then
		return lastParts -- The same search is used for every finding.
	end
	local parts, at = {}, 1
	while true do
		local start = string.find(text, "%S", at)
		if not start then
			break
		end
		at = start
		local isOut = string.sub(text, at, at) == "-"
		if isOut then
			at += 1
		end
		local part
		if string.sub(text, at, at) == '"' then
			local close = string.find(text, '"', at + 1, true) or #text + 1
			part = string.sub(text, at + 1, close - 1)
			at = close + 1
		else
			part = string.match(text, "^%S*", at) or ""
			at += #part
		end
		if part ~= "" then
			table.insert(parts, { text = string.lower(part), isOut = isOut })
		end
	end
	lastSearch, lastParts = text, parts
	return parts
end

function Report.matches(finding, filter: Filter): boolean
	if filter.label and finding.label ~= filter.label then
		return false
	end
	if filter.labels and #filter.labels > 0 and not table.find(filter.labels, finding.label) then
		return false
	end
	if (filter.new and not finding.new) or (filter.fixable and not finding.fixable) or (filter.only and finding.target ~= filter.only) then
		return false
	end
	if filter.inside then
		local found = false
		for _, object in filter.inside do
			found = found or (finding.target ~= nil and (finding.target == object or finding.target:IsDescendantOf(object)))
		end
		if not found then
			return false
		end
	end
	local parts = readSearch(filter.text)
	if #parts == 0 then
		return true
	end
	-- Every part has to be somewhere, in any order.
	local all = string.lower(table.concat({ finding.title, finding.why, finding.label, finding.where or "", finding.code or "", finding.note or "" }, "\n"))
	for _, part in parts do
		if (string.find(all, part.text, 1, true) ~= nil) == part.isOut then
			return false
		end
	end
	return true
end

-- What to do first, when there is more than one problem. `place` can be opened, `fixable` means all that have a fix.
type Advice = { text: string, place: Place?, fixable: boolean? }
function Report.advice(findings): Advice?
	if #findings < 2 then
		return nil
	end
	local function start(finding, why: string): Advice
		local place = { where = finding.where, line = finding.line, target = finding.target, finding = finding }
		return { text = `Start here: {Report.placeText(place)}. {why}`, place = place }
	end
	local fixable = 0
	for _, finding in findings do
		if finding.rule == "broken-script" then
			return start(finding, "Nothing in this script runs until this is fixed.")
		end
		fixable += if finding.fixable then 1 else 0
	end
	local groups = Report.group(findings)
	for _, group in groups do
		if group.label == "Hidden code" then
			return start(group.places[1].finding, "Hidden code can change everything else, so look at it first.")
		end
	end
	if fixable > 1 then
		return { text = `Start here: {fixable} problems can be fixed for you.`, fixable = true }
	end
	for _, group in groups do
		if group.meet then
			local meet = group.meet
			return { text = `Start here: {meet.where}, line {meet.line}. {meet.count} problems meet there, so one fix may solve them all.`, place = { where = meet.where, line = meet.line, target = meet.target, finding = group.places[1].finding } }
		end
	end
	return start(groups[1].places[1].finding, groups[1].title .. ".")
end

-- How many findings have each label, with the most urgent label first.
function Report.count(findings): { { label: string, count: number } }
	local count, list = {}, {}
	for _, finding in findings do
		count[finding.label] = (count[finding.label] or 0) + 1
	end
	for _, label in LABELS do
		if count[label.name] then
			table.insert(list, { label = label.name, count = count[label.name] })
		end
	end
	return list
end

function Report.summary(findings, scripts: number, unread: number): string
	local text = `Checked {scripts} {if scripts == 1 then "script" else "scripts"}. `
	if #findings == 0 then
		text ..= "Nothing found by these checks. That doesn't mean Roblox will agree."
	else
		local parts = {}
		for _, entry in Report.count(findings) do
			table.insert(parts, `{entry.count} {LABELS[ORDER[entry.label]].count}`)
		end
		text ..= table.concat(parts, ", ") .. "."
	end
	if unread > 0 then
		text ..= ` {unread} {if unread == 1 then "script" else "scripts"} couldn't be read.`
	end
	return text
end

function Report.placeText(place: Place): string
	return (place.where or "?") .. (if place.line then `, line {place.line}` else "")
end

function Report.stepText(step): string
	return `then {step.where}, line {step.line}`
end

function Report.toText(findings, scripts: number, unread: number): string
	local lines = { "Chat Rule Checker", Report.summary(findings, scripts, unread), "" }
	for _, group in Report.group(findings) do
		table.insert(lines, `{string.upper(group.label)}: {group.title}`)
		table.insert(lines, group.why)
		table.insert(lines, "What to do: " .. group.todo)
		if group.meet then
			table.insert(lines, Report.meetText(group.meet))
		end
		for _, place in group.places do
			table.insert(lines, "- " .. Report.placeText(place))
			for _, text in { place.finding.note or "", place.finding.code or "" } do
				if text ~= "" then
					table.insert(lines, "    " .. text)
				end
			end
			for index, step in place.finding.path or {} do
				if index > 1 then
					table.insert(lines, "    " .. Report.stepText(step))
					table.insert(lines, "        " .. step.code)
				end
			end
		end
		table.insert(lines, "")
	end
	table.insert(lines, "This tool reads your scripts and can miss things. It can't tell you how Roblox will judge your game.")
	return table.concat(lines, "\n")
end

local function excerpt(source: string, line: number, around: number): string
	local lines = string.split(source, "\n")
	local first, last = math.max(1, line - around), math.min(#lines, line + around)
	return `Lines {first} to {last}:\n\`\`\`lua\n{table.concat(lines, "\n", first, last)}\n\`\`\``
end

-- A question about one problem. `sourceOf` gives the text of a script that the problem passes through.
function Report.askAI(source: string, finding, sourceOf: (any) -> string?): string
	local line = finding.line or 1
	-- The AI can only judge a problem that travels if it sees every script on the way.
	local way = ""
	for index, step in finding.path or {} do
		local text = if index > 1 then sourceOf(step) else nil
		if text then
			way ..= `\n\nThen it goes to {step.where}, line {step.line}:\n{step.code}\n{excerpt(text, step.line, STEP_LINES_AROUND)}`
		end
	end
	return table.concat({
		"I'm making a Roblox game and I'm a beginner. A checker found a possible problem in my code.",
		"",
		`Script: {finding.where or "?"}, line {line}`,
		`Problem: {finding.title}` .. (if finding.note then ` ({finding.note})` else ""),
		finding.why,
		`Suggested fix: {finding.todo}`,
		"",
		excerpt(source, line, LINES_AROUND) .. way,
		"",
		"Explain the cause before changing anything. If this isn't really a problem, tell me why.",
		"If it is, show me the smallest change that fixes it, and tell me how to test it in Studio.",
	}, "\n")
end

return Report
end)()

local ObjectsModule = (function()
-- Problems with things that aren't scripts: spawns, tools, and scripts in places where they never run.
-- Only what is almost certainly wrong is reported, because a long list of doubts helps nobody.

local Workspace = game:GetService("Workspace")

local Objects = {}

-- Things that are noticed by their name.
local ADMIN_TOOLS = { "adonis", "kohl's admin", "kohls admin", "hd admin", "hdadmin" }
local VIRUS_NAMES = { "vaccine", "anti-lag", "anti lag", "antilag", "infected", "infection", "virus", "4d being", "spread", "wildfire" }
-- A character is about 5 studs tall and 2 deep. The space starts a little above the spawn.
local ROOM, ROOM_ABOVE = Vector3.new(2, 4.5, 2), 3
-- Bounding boxes of these are their real shape. A mesh or union can be hollow, like a house around a spawn.
local SOLID = { Part = true, WedgePart = true, CornerWedgePart = true, SpawnLocation = true, Seat = true, VehicleSeat = true, TrussPart = true }
local adminNames: { [string]: boolean } = {}

-- What the checks need to know about the rest of the game. Asked once for a whole check.
type World = { bottom: number, teamColors: { [any]: boolean } }

function Objects.world(): World
	table.clear(adminNames) -- Names that are gone must not stay in memory for ever.
	local teamColors = {}
	for _, team in game:GetService("Teams"):GetChildren() do
		if team:IsA("Team") then
			teamColors[team.TeamColor.Number] = true
		end
	end
	return { bottom = (Workspace :: any).FallenPartsDestroyHeight, teamColors = teamColors }
end

function Objects.isAdminTool(name: string): boolean
	-- Most things in a game share a few names, so each name is only looked at once.
	local known = adminNames[name]
	if known == nil then
		known = false
		local lower = string.lower(name)
		for _, tool in ADMIN_TOOLS do
			known = known or string.find(lower, tool, 1, true) ~= nil
		end
		adminNames[name] = known
	end
	return known
end

function Objects.isSuspiciousName(name: string): boolean
	return not string.find(name, "%S") or table.find(VIRUS_NAMES, string.lower(name)) ~= nil
end

-- Whether players can appear here at all, as far as the spawn itself says.
function Objects.isUsableSpawn(spawn: any, world: World): boolean
	return spawn.Enabled and (spawn.Neutral or world.teamColors[spawn.TeamColor.Number] == true)
end

local function isBlocked(spawn: any): boolean
	local middle = spawn.Position + Vector3.new(0, spawn.Size.Y / 2 + ROOM_ABOVE, 0)
	for _, part in Workspace:GetPartBoundsInBox(CFrame.new(middle), ROOM) do
		if part ~= spawn and part.CanCollide and SOLID[part.ClassName] then
			return true
		end
	end
	return false
end

-- The names of the rules that a spawn breaks.
function Objects.checkSpawn(spawn: any, world: World): { string }
	local rules = {}
	if not spawn.Enabled then
		return rules
	end
	if spawn.Position.Y <= world.bottom then
		table.insert(rules, "spawn-in-void")
	elseif isBlocked(spawn) then
		table.insert(rules, "spawn-blocked")
	end
	if not spawn.Neutral and not world.teamColors[spawn.TeamColor.Number] then
		table.insert(rules, "spawn-without-team")
	end
	-- A part that is attached to nothing is only connected to itself.
	if not spawn.Anchored and #spawn:GetConnectedParts() <= 1 then
		table.insert(rules, "spawn-loose")
	end
	return rules
end

function Objects.isToolWithoutHandle(tool: any): boolean
	return tool.RequiresHandle and tool:FindFirstChild("Handle") == nil
end

-- LocalScripts are often kept in ReplicatedStorage or a model to be copied, so only the one certain place counts.
function Objects.neverRuns(object: any): boolean
	if object.ClassName ~= "LocalScript" or not object.Enabled or object.RunContext ~= Enum.RunContext.Legacy then
		return false
	end
	return object:IsDescendantOf(game:GetService("ServerScriptService"))
end

return Objects
end)()

local ScannerModule = (function()
-- Goes through the game, and collects every script and everything else that is worth a look.

local ScriptEditorService = game:GetService("ScriptEditorService")
local TextChatService = game:GetService("TextChatService")
local Players = game:GetService("Players")

local Objects = ObjectsModule
local Paths = PathsModule
local Program = ProgramModule

local Scanner = {}

Scanner.PLACES = {
	"Workspace", "ReplicatedFirst", "ReplicatedStorage", "ServerScriptService", "ServerStorage",
	"StarterGui", "StarterPack", "StarterPlayer", "Chat", "TextChatService", "Lighting", "SoundService", "Teams",
	-- Nobody normally puts scripts in these, which makes them good places to hide one.
	"MaterialService", "JointsService", "LocalizationService", "TestService", "InsertService", "Players",
}
local SCRIPTS = { Script = true, LocalScript = true, ModuleScript = true }
-- A back door can keep its asset number in a value object instead of in the code.
local VALUES = { IntValue = true, NumberValue = true, StringValue = true }

-- One script, as the checker program knows it. It is never changed, only replaced.
type Known = { target: any, source: string, path: string }
type Found = {
	known: { Known },
	watched: { Instance }, -- Everything worth a look, in the order of the game.
	unreadable: { [Instance]: boolean },
}
-- What is wrong with things, apart from the text of scripts.
type Things = {
	items: { any },
	objects: { Instance }, -- What the items are about.
	numbers: { string },
}

function Scanner.isScript(object: Instance): boolean
	return SCRIPTS[object.ClassName] == true
end

local LOOKED_AT = { TextBox = true, Tool = true, SpawnLocation = true }

-- Most things in a game are parts and folders, which are never looked at again.
function Scanner.isWorthALook(object: Instance): boolean
	local class = object.ClassName
	return SCRIPTS[class] == true or LOOKED_AT[class] == true or VALUES[class] == true or Objects.isAdminTool(object.Name)
end

function Scanner.read(target: any): string?
	local ok, source = pcall(function()
		return ScriptEditorService:GetEditorSource(target)
	end)
	return if ok and type(source) == "string" then source else nil
end

function Scanner.pathOf(object: Instance): string
	return Program.clean(Paths.of(object))
end

function Scanner.empty(): Found
	return { known = {}, watched = {}, unreadable = {} }
end

-- Goes through some objects. `step` runs before each one, and may wait, or stop everything with an error.
function Scanner.collect(objects: { Instance }, found: Found, step: (Found) -> ())
	for _, object in objects do
		step(found)
		if Scanner.isWorthALook(object) then
			table.insert(found.watched, object)
			if Scanner.isScript(object) then
				local source = Scanner.read(object)
				if source then
					table.insert(found.known, { target = object, source = source, path = Scanner.pathOf(object) })
				else
					found.unreadable[object] = true
				end
			end
		end
	end
end

-- Goes through the whole game.
function Scanner.scan(step: (Found) -> ()): Found
	local found = Scanner.empty()
	for _, name in Scanner.PLACES do
		local ok, service = pcall(function()
			return game:GetService(name)
		end)
		if ok then
			Scanner.collect(service:GetDescendants(), found, step)
		end
	end
	return found
end

-- What is wrong with these objects. With a `world`, also what is wrong with the game as a whole. This is quick
-- enough to do again and again, because only things worth a look are in the list.
function Scanner.check(watched: { Instance }, unreadable: { [Instance]: boolean }, world: any?, step: () -> ()): Things
	local things: Things = { items = {}, objects = {}, numbers = {} }
	local function note(rule: string, object: Instance)
		table.insert(things.objects, object)
		table.insert(things.items, { rule = rule, where = Scanner.pathOf(object), object = #things.objects })
	end
	local spawns = 0
	local numbers = {}
	for _, object in watched do
		step()
		local class, name = object.ClassName, object.Name
		if SCRIPTS[class] then
			if unreadable[object] then
				note("unread-script", object)
			end
			if Objects.isSuspiciousName(name) then
				note("odd-name", object)
			end
			if Objects.neverRuns(object) then
				note("wrong-place-script", object)
			end
		elseif VALUES[class] then
			if string.find(tostring((object :: any).Value), "^%d%d%d%d%d%d+$") then
				numbers[Program.clean(name)] = true
			end
		elseif class == "TextBox" then
			note("text-box", object)
		elseif class == "Tool" then
			if Objects.isToolWithoutHandle(object) then
				note("tool-handle", object)
			end
		elseif class == "SpawnLocation" then
			if world and object:IsDescendantOf(workspace) then
				spawns += if Objects.isUsableSpawn(object, world) then 1 else 0
				for _, rule in Objects.checkSpawn(object, world) do
					note(rule, object)
				end
			end
		end
		if Objects.isAdminTool(name) then
			local parent = object.Parent
			if not (parent and Objects.isAdminTool(Paths.of(parent))) then
				note("admin-tool", object)
			end
		end
	end
	for number in numbers do
		table.insert(things.numbers, number)
	end
	table.sort(things.numbers)
	if world and spawns == 0 and Players.CharacterAutoLoads then
		note("no-spawn", workspace)
	end
	if world and TextChatService.ChatVersion == Enum.ChatVersion.LegacyChatService then
		note("old-chat-system", TextChatService)
	end
	return things
end

-- Whether two looks at the game found the same.
function Scanner.isSame(a: Things, b: Things): boolean
	if #a.items ~= #b.items or table.concat(a.numbers, "\n") ~= table.concat(b.numbers, "\n") then
		return false
	end
	for index, item in a.items do
		local other = b.items[index]
		if item.rule ~= other.rule or item.where ~= other.where or a.objects[index] ~= b.objects[index] then
			return false
		end
	end
	return true
end

return Scanner
end)()

local SessionModule = (function()
-- One checked game: its scripts, its problems, and every change that was made to it. Knows nothing about the window.
-- The only thing in this plugin that changes a script is replaceSource, and it only runs after the person agreed.

local ChangeHistoryService = game:GetService("ChangeHistoryService")
local ScriptEditorService = game:GetService("ScriptEditorService")

local Fixes = FixesModule
local Objects = ObjectsModule
local Paths = PathsModule
local Program = ProgramModule
local Report = ReportModule
local Scanner = ScannerModule

local Session = {}
Session.__index = Session

local MOST_UNDO = 50

type Change = { target: any, before: string, after: string }
-- What was changed together. `name` is what Studio's own history calls the step.
type Batch = { name: string, changes: { Change } }
type Known = any
type Set = { [Instance]: boolean }
type Session = typeof(setmetatable({} :: {
	-- What the last scan found. `update` keeps it the same as the game.
	check: string, -- The program's name for this check. Empty before the first one.
	known: { [number]: Known }, -- By the number that the program knows each script by.
	idOf: { [Instance]: number },
	lastId: number,
	watched: { Instance },
	isWatched: Set,
	unreadable: Set,
	things: any,
	-- What the program and the list of findings don't know yet. This is kept until both do, so nothing gets lost
	-- when the program is away.
	changed: Set,
	unsent: { [number]: boolean },
	unremoved: { [number]: boolean },
	isStale: boolean,

	events: { any }, -- From the last playtest.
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
end)()

local WatcherModule = (function()
-- Notices changes while the person works: edited scripts, things that come and go, and models that were just added.
-- Studio has no event for a changed name or a moved spawn. Session.update looks for those.

local ScriptEditorService = game:GetService("ScriptEditorService")

local Cleaner = CleanerModule
local Scanner = ScannerModule

local Watcher = {}

-- Long enough to finish a word, short enough to feel immediate.
local PAUSE = 1.5

-- Returns whether changes are still coming in, for example because the person is typing.
-- `onChange` gets everything worth a look that changed, and the outermost new things that have scripts in them.
function Watcher.start(cleaner: any, onChange: ({ [Instance]: boolean }, { Instance }) -> ()): () -> boolean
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
end)()

local PlaytestModule = (function()
-- The part that runs inside a playtest: it notes errors, and players who appear in the wrong place.
-- It only looks. The checker program carries the news to the plugin in the window where the game is made.

local LocalizationService = game:GetService("LocalizationService")
local LogService = game:GetService("LogService")
local Players = game:GetService("Players")
local RunService = game:GetService("RunService")
local ScriptContext = game:GetService("ScriptContext")

local Cleaner = CleanerModule
local Objects = ObjectsModule
local Paths = PathsModule
local Program = ProgramModule

local Playtest = {}

local MOST_EVENTS = 100
local SEND_EVERY = 0.5
-- Roblox places a character on a spawn within a moment. After that, how far is still "at" it?
local SETTLE, NEAR, NEAR_HEIGHT = 0.5, 12, 30
local EARLY = 5
local LONGEST_NOTE = 300
local ROOM = 10
local REMOTE = "ChatRuleCheckerPlaytest"

-- The same name in the playtest and in the window where the game is made.
function Playtest.place(): string
	return tostring(game.PlaceId)
end

-- Turns an error into something to show. Returns nil for errors that aren't from a script in the game.
function Playtest.readError(message: string, trace: string, source: Instance?): any?
	-- "ServerScriptService.Shop:12: attempt to index nil", where the first part can be a module.
	local where, line, note = string.match(message, "^(.-):(%d+): (.*)$")
	if not where then
		where, line = string.match(trace, "^%s*([^\n]-), line (%d+)")
		note = message
	end
	if source and not where then
		where = Paths.of(source)
	end
	local service = string.match(where or "", "^([^.]+)%.")
	if not service or not (pcall(function()
		assert(game:FindFirstChild(service))
	end)) then
		return nil
	end
	return { rule = "test-error", where = where, line = tonumber(line), note = string.sub(note, 1, LONGEST_NOTE) }
end

-- The game's scripts start before the plugins, so their first errors have no listener yet. The output still has them:
-- the error, then "Stack Begin", a line for each place, and "Stack End". Studio keeps the newest 512 lines.
local function readOutput(tell: (string, string) -> ())
	local lines = LogService:GetLogHistory()
	for index, line in lines do
		if line.messageType == Enum.MessageType.MessageError then
			local trace = {}
			if lines[index + 1] and lines[index + 1].message == "Stack Begin" then
				for next = index + 2, #lines do
					local where, number = string.match(lines[next].message, "^Script '(.*)', Line (%d+)")
					if not where then
						break
					end
					table.insert(trace, `{where}, line {number}`)
				end
			end
			tell(line.message, table.concat(trace, "\n"))
		end
	end
end

-- The nearest spawn this player can use, and how far away it is on the ground and in height.
local function nearestSpawn(player: Player, position: Vector3): (any, number, number)
	local best, distance, height = nil, math.huge, 0
	for _, spawn: any in workspace:GetDescendants() do
		if spawn.ClassName == "SpawnLocation" and spawn.Enabled and (spawn.Neutral or (not player.Neutral and spawn.TeamColor == player.TeamColor)) then
			local away = position - spawn.Position
			-- From the edge of the spawn, because some spawns are as large as a room.
			local ground = math.max(0, Vector3.new(away.X, 0, away.Z).Magnitude - math.max(spawn.Size.X, spawn.Size.Z) / 2)
			if ground < distance then
				best, distance, height = spawn, ground, math.abs(away.Y)
			end
		end
	end
	return best, distance, height
end

local function watchCharacter(player: Player, character: Model, tell: (any) -> ())
	local root = character:WaitForChild("HumanoidRootPart", 10) :: any
	local humanoid = character:FindFirstChildOfClass("Humanoid")
	if not root or not humanoid then
		return
	end
	local where = "Workspace"
	task.wait(SETTLE)
	if root.Parent then
		local spawn, distance, height = nearestSpawn(player, root.Position)
		if spawn then
			where = Paths.of(spawn)
			if distance > NEAR or height > NEAR_HEIGHT then
				tell({ rule = "test-far-spawn", where = where, note = `{math.round(math.max(distance, height))} studs away from the nearest spawn` })
			end
		end
	end
	local bottom = Objects.world().bottom
	local started = os.clock()
	while os.clock() - started < EARLY do
		-- The body can be gone from the game, which is what happens far below the map.
		if not root:IsDescendantOf(workspace) or root.Position.Y < bottom or humanoid.Health <= 0 then
			-- Somebody who leaves or gets a new body on purpose didn't fall.
			if player.Parent and player.Character == character then
				tell({ rule = "test-fell", where = where, note = `After {math.floor((os.clock() - started + SETTLE) * 10) / 10} seconds` })
			end
			return
		end
		task.wait(0.2)
	end
end

-- Which of these events are from the playtest that started at this time. Older ones can be left over when nobody
-- fetched them. Studio says a little late that a playtest started, so there is room before it.
function Playtest.since(events: { any }, started: number): { any }
	local new = {}
	for _, event in events do
		if type(event) == "table" and (tonumber(event.at) or started) >= started - ROOM then
			table.insert(new, event)
		end
	end
	return new
end

-- Only the server of a playtest can send requests, so the players' copies of the plugin tell their news to the
-- server's copy. The way there is only in the playtest, never in the game itself.
local function openWay(cleaner: any, tell: (any) -> ())
	local remote = Instance.new("RemoteEvent")
	remote.Name = REMOTE
	cleaner:listen(remote.OnServerEvent, function(_, events)
		if type(events) ~= "table" then
			return
		end
		for index = 1, math.min(#events, MOST_EVENTS) do
			local event = events[index]
			if type(event) == "table" and event.rule == "test-error" and type(event.where) == "string" and type(event.note) == "string" then
				tell({ rule = "test-error", where = string.sub(event.where, 1, LONGEST_NOTE), line = tonumber(event.line), note = string.sub(event.note, 1, LONGEST_NOTE) })
			end
		end
	end)
	-- Not in a place where a game's scripts look for their own things.
	remote.Parent = LocalizationService
	cleaner:add(function()
		remote:Destroy()
	end)
end

function Playtest.watch(cleaner: any)
	local place = Playtest.place()
	local waiting: { any } = {}
	local seen: { [string]: boolean } = {}
	local count, running = 0, true
	local function tell(event: any)
		local key = `{event.rule}|{event.where}|{event.line}|{event.note}`
		if event.rule ~= "test-error" then
			-- Once for each spawn is enough.
			key = `{event.rule}|{event.where}`
		end
		if not seen[key] and count < MOST_EVENTS then
			seen[key] = true
			count += 1
			event.at = os.time()
			table.insert(waiting, event)
		end
	end

	local function tellError(message: string, trace: string, source: Instance?)
		local event = Playtest.readError(message, trace, source)
		if event then
			tell(event)
		end
	end
	-- First listen, then look back, so that nothing is missed in between. An error that is in both is told once.
	cleaner:listen(ScriptContext.Error, tellError)
	pcall(readOutput, tellError)
	-- The game's own copy of the players is on the server. Looking at them twice would tell everything twice.
	local isServer = RunService:IsServer()
	if isServer then
		openWay(cleaner, tell)
		local function watchPlayer(player: any)
			cleaner:listen(player.CharacterAdded, function(character)
				watchCharacter(player, character, tell)
			end)
			if player.Character then
				task.spawn(watchCharacter, player, player.Character, tell)
			end
		end
		cleaner:listen(Players.PlayerAdded, watchPlayer)
		for _, player in Players:GetPlayers() do
			watchPlayer(player)
		end
	end
	task.spawn(function()
		while running do
			task.wait(SEND_EVERY)
			if #waiting > 0 then
				local events = waiting
				waiting = {}
				local isTold = pcall(function()
					if isServer then
						Program.report(place, events)
					else
						LocalizationService:WaitForChild(REMOTE, 10):FireServer(events)
					end
				end)
				-- Without the program there is nobody to tell yet, and a playtest is no time to complain about it.
				if not isTold then
					table.move(waiting, 1, #waiting, #events + 1, events)
					waiting = events
				end
			end
		end
	end)
	cleaner:add(function()
		running = false
	end)
end

return Playtest
end)()

local WindowModule = (function()
-- Everything the person sees. It shows what it is given, and tells the plugin what was clicked.

local TextService = game:GetService("TextService")

local Fixes = FixesModule
local Report = ReportModule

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
type Actions = {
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
type View = { shown: { any }, ignored: number, undo: number, redo: number, off: { { rule: string, title: string } }, views: { any } }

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
	local filter: any = { text = "", label = nil, labels = nil, inside = nil, only = nil, new = false, fixable = false }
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

	local function addPlace(place: any, parent: Instance, order: number)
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

	local function addGroup(group: any, order: number)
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
	local places: { any } = {}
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
end)()

-- Starts everything, and connects the window with the checked game.

local ChangeHistoryService = game:GetService("ChangeHistoryService")
local RunService = game:GetService("RunService")
local ScriptEditorService = game:GetService("ScriptEditorService")
local Selection = game:GetService("Selection")

local Cleaner = CleanerModule
local Paths = PathsModule
local Playtest = PlaytestModule
local Program = ProgramModule
local Report = ReportModule
local Scanner = ScannerModule
local Session = SessionModule
local Settings = SettingsModule
local Watcher = WatcherModule
local Window = WindowModule

local VERSION = "2.0"
-- How long to work before Studio gets a turn. Less for what happens while the person does something else.
local SECONDS_PER_STEP, SECONDS_PER_QUIET_STEP = 0.03, 0.005
-- How often to look for what Studio doesn't tell, such as a new name. Looking may take a tenth of the time at most.
local LOOK_EVERY, LOOK_SHARE = 3, 10
-- How long the answer to a click stays, when the list is updated right after it.
local SECONDS_TO_READ = 10
-- What makes a model that was just added worth a warning.
local MODEL_LABELS = { ["Hidden code"] = true, ["Hackable"] = true }
local MOST_MODELS = 5

-- A plugin that isn't from the store can only show pictures that come with Studio.
local ICON = "rbxasset://textures/ui/LegacyRbxGui/popup_greenCheckCircle.png"
local toolbar = plugin:CreateToolbar("Chat Rule Checker")
local openButton = toolbar:CreateButton("ChatRuleCheckerOpen", "Find bugs, hackable code, hidden code and chat rule problems", ICON, "Check game")
openButton.ClickableWhenViewportHidden = true

local widget = plugin:CreateDockWidgetPluginGuiAsync(
	"ChatRuleChecker",
	DockWidgetPluginGuiInfo.new(Enum.InitialDockState.Right, false, false, 380, 560, 280, 240)
)
widget.Title = "Chat Rule Checker"

local cleaner = Cleaner.new()
plugin.Unloading:Connect(function()
	cleaner:clean()
end)

-- Games that were never published all have the number 0, so they are told apart by name.
local settingsStore = Settings.new(plugin, if game.GameId ~= 0 then tostring(game.GameId) else "0_" .. Settings.code(game.Name))
local session = Session.new()
local window

-- One thing at a time ----------------------------------------------------------

local busy, isQuiet, isWaiting, cancelled = false, false, false, false
local lastProblem = "none" -- For the details that somebody can send when asking for help.

-- Runs something that takes a while. An error ends up on screen. Returns false if something else is running.
-- `quiet` is for work that nobody asked for. What the person clicks waits for it, instead of being ignored.
local function run(work: () -> (), quiet: boolean?): boolean
	if busy and isQuiet and not quiet and not isWaiting then
		isWaiting = true
		while busy do
			task.wait()
		end
		isWaiting = false
	end
	if busy then
		return false
	end
	busy, isQuiet, cancelled = true, quiet == true, false
	local ok, problem = pcall(work)
	busy, isQuiet = false, false
	if not quiet then
		window.setBusy(false)
	end
	if not ok then
		lastProblem = tostring(problem)
		window.say(lastProblem)
	end
	return true
end

local function stopIfCancelled()
	if cancelled then
		error("Stopped.", 0)
	end
end

-- Lets Studio breathe between small pieces of work. Returns whether there was a pause.
local function newBreather(seconds: number): () -> boolean
	local started = os.clock()
	return function()
		if os.clock() - started <= seconds then
			return false
		end
		task.wait()
		started = os.clock()
		return true
	end
end

-- What the person wants to see.
local function visible(): ({ any }, number)
	local shown, ignored = {}, 0
	for _, finding in session.findings do
		if settingsStore:isOff(finding.rule) then
			continue
		elseif settingsStore:isIgnored(Report.key(finding)) then
			ignored += 1
		else
			table.insert(shown, finding)
		end
	end
	return shown, ignored
end

local answer: { first: string?, last: string?, till: number } = { till = 0 }
local function show(first: string?, last: string?)
	if not isQuiet then
		answer = { first = first, last = last, till = os.clock() + SECONDS_TO_READ }
	elseif os.clock() < answer.till then
		first, last = answer.first or first, answer.last
	end
	local shown, ignored = visible()
	local titles, off = {}, {}
	for _, finding in session.findings do
		titles[finding.rule] = finding.title
	end
	for rule in settingsStore.off do
		table.insert(off, { rule = rule, title = titles[rule] or rule })
	end
	table.sort(off, function(one, other)
		return one.rule < other.rule
	end)
	local arrived = window.show({ shown = shown, ignored = ignored, undo = #session.done, redo = #session.undone, off = off, views = settingsStore.views })
	if isQuiet and #arrived > 0 and os.clock() >= answer.till then
		first = `Updated. {if #arrived == 1 then "1 new problem" else `{#arrived} new problems`}: {arrived[1].title}{if #arrived == 1 then "." else ", and more."}`
	end
	local summary = if session:isEmpty() then "" else Report.summary(shown, session.scripts, session.unread)
	window.say((if first then first .. " " else "") .. (last or summary))
end

-- Checking ---------------------------------------------------------------------

local function scan()
	Window.loadFonts()
	settingsStore:load()
	window.setBusy(true, 0)
	window.say("Checking...")
	local breathe = newBreather(SECONDS_PER_STEP)
	local ok, problem = pcall(session.scan, session, function(count)
		if breathe() then
			window.say(`Reading... {count} scripts so far`)
			stopIfCancelled()
		end
	end, function(sent, all)
		stopIfCancelled()
		window.setBusy(true, sent / math.max(all, 1))
		window.say(`Checking... {sent} of {all} scripts sent`)
	end)
	if not ok then
		error(tostring(problem) .. (if session:isEmpty() then "" else " The results below are from the check before."), 0)
	end
	show()
end

-- In a playtest the scripts are copies, and what is changed in them is gone afterwards.
local function isPlaying(): boolean
	if RunService:IsRunning() then
		window.say("Stop the playtest first, then try again.")
		return true
	end
	return false
end

local function check()
	run(function()
		if not isPlaying() then
			scan()
		end
	end)
end

local function openPlace(place: any)
	local target = place.target
	if not target or (target ~= workspace and not target.Parent) then
		window.say("That item isn't in the game any more. Check again to refresh the list.")
		return
	end
	if target:IsA("LuaSourceContainer") and place.line then
		local options = { HighlightRange = { Start = { Line = place.line, Character = 1 }, End = { Line = place.line, Character = 1 } } }
		local ok, opened, problem = pcall(function()
			return ScriptEditorService:OpenScriptDocumentAsync(target, options)
		end)
		if not ok or not opened then
			window.say("Studio couldn't open that script: " .. tostring(if ok then problem else opened))
		end
	else
		Selection:Set({ target })
	end
end

-- Says how it went to move changes back or forward.
local function tellMoved(back: boolean, moved: number, all: number, problem: any)
	local word = if moved == 0 then nil elseif back then "Undone." else "Done again."
	if moved < all then
		local left = all - moved
		show(word, `Couldn't change {left} {if left == 1 then "script" else "scripts"} back: edited after the fix, or locked. Your edits are still there.`)
	else
		show(word, if problem then `The list below is older. {problem}` else nil)
	end
end

local function move(back: boolean)
	run(function()
		if isPlaying() then
			return
		end
		local moved, all, problem
		if back then
			moved, all, problem = session:undo()
		else
			moved, all, problem = session:redo()
		end
		if all == 0 then
			window.say(if back then "There is no fix to undo." else "There is no fix to do again.")
			return
		end
		tellMoved(back, moved, all, problem)
	end)
end

local function fix(findings: { any })
	run(function()
		if isPlaying() then
			return
		end
		local fixed, problem = session:fix(findings, function(done)
			if #findings > 1 then
				window.setBusy(true, done / #findings)
				window.say(`Fixing... {done} of {#findings}`)
				task.wait()
				stopIfCancelled()
			end
		end)
		if problem then
			lastProblem = tostring(problem)
			show(nil, lastProblem .. (if fixed > 0 then ` {fixed} of {#findings} {if fixed == 1 then "is" else "are"} fixed. You can undo that.` else ""))
		elseif fixed == 0 then
			show(nil, "Nothing was changed: the script may have changed since the check. Check your game again.")
		else
			show(if #findings == 1 then "Fixed. Playtest it to make sure it works." else `Fixed {fixed} of {#findings}. Playtest your game to make sure it works.`)
		end
	end)
end

-- What somebody who helps needs to know. No code and no names from the game.
local function details(): string
	local answers, problem = pcall(function()
		Program.finish(Program.start())
	end)
	local studio = "unknown"
	pcall(function()
		studio = version()
	end)
	local fixes = 0
	for _, finding in session.findings do
		fixes += if finding.fixable then 1 else 0
	end
	return table.concat({
		`Chat Rule Checker {VERSION}`,
		`Studio {studio}`,
		`Checker program: {if answers then "answers" else "doesn't answer. " .. tostring(problem)}`,
		`Last check: {session.scripts} {if session.scripts == 1 then "script" else "scripts"}, {session.unread} not read, {#session.findings} problems, {fixes} with a fix`,
		`List is up to date: {if session:isBehind() then "no" else "yes"}`,
		`Settings: watch {settingsStore:get("watch")}, models {settingsStore:get("models")}, playtest {settingsStore:get("playtest")}`,
		`Last message: {if string.find(lastProblem, "^The checker program") or lastProblem == "Stopped." or lastProblem == "none" then lastProblem else "another error"}`,
	}, "\n")
end

local selectionOnly = false
local function applySelection()
	window.setInside(if selectionOnly then Selection:Get() else nil)
end

window = Window.new(widget, cleaner, {
	check = check,
	cancel = function()
		cancelled = true
		window.say("Stopping...")
	end,
	undo = function()
		move(true)
	end,
	redo = function()
		move(false)
	end,
	open = openPlace,
	fix = fix,
	askAI = function(place)
		local source = Scanner.read(place.target)
		if not source then
			window.say("That script can't be read any more. Check your game again.")
			return nil
		end
		return Report.askAI(source, place.finding, function(step)
			return Scanner.read(step.target)
		end)
	end,
	ignore = function(findings)
		local keys = {}
		for _, finding in findings do
			table.insert(keys, Report.key(finding))
		end
		settingsStore:ignore(keys)
		show()
	end,
	showIgnored = function()
		settingsStore:showIgnored()
		show()
	end,
	select = function(places)
		local objects = {}
		for _, place in places do
			if place.target and (place.target == workspace or place.target.Parent) then
				table.insert(objects, place.target)
			end
		end
		Selection:Set(objects)
		window.say(`Selected {#objects} in the Explorer.`)
	end,
	turnOff = function(rule, title, off)
		settingsStore:turnOff(rule, off)
		show(if off then `"{title}" is turned off. Settings has a link to turn it on again.` else nil)
	end,
	report = function(findings)
		return Report.toText(findings, session.scripts, session.unread)
	end,
	details = details,
	saveView = function(view)
		settingsStore:saveView(view)
		show("Saved.")
	end,
	removeView = function(name)
		settingsStore:removeView(name)
		show("Removed.")
	end,
	exportSettings = function()
		return settingsStore:export()
	end,
	importSettings = function(text)
		if settingsStore:import(text) then
			show("These settings are used now.")
		else
			window.say("These aren't settings of this plugin. Copy the whole text on the other computer, and paste it again.")
		end
	end,
	getSetting = function(name)
		return settingsStore:get(name)
	end,
	setSetting = function(name, value)
		settingsStore:set(name, value)
	end,
	selectionOnly = function(on)
		selectionOnly = on
		applySelection()
	end,
})
cleaner:listen(Selection.SelectionChanged, function()
	if selectionOnly then
		applySelection()
	end
end)
-- Studio versions without this service just don't offer the filter.
pcall(function()
	local StudioService = game:GetService("StudioService")
	local function look()
		window.setOpenScript(StudioService.ActiveScript)
	end
	cleaner:listen(StudioService:GetPropertyChangedSignal("ActiveScript"), look)
	look()
end)

openButton.Click:Connect(function()
	widget.Enabled = not widget.Enabled
end)
widget:GetPropertyChangedSignal("Enabled"):Connect(function()
	openButton:SetActive(widget.Enabled)
end)
openButton:SetActive(widget.Enabled)

-- Actions can get a key in Studio's shortcut settings.
for id, action in {
	Check = { "Check my game", "Check the whole game with Chat Rule Checker", function()
		widget.Enabled = true
		check()
	end },
	Next = { "Next problem", "Open the next problem that Chat Rule Checker found", function()
		window.step(1)
	end },
	Search = { "Search problems", "Go to the search box of Chat Rule Checker", function()
		widget.Enabled = true
		window.search()
	end },
	Undo = { "Undo last fix", "Take back the last fix of Chat Rule Checker", function()
		move(true)
	end },
	Redo = { "Redo fix", "Do the last undone fix of Chat Rule Checker again", function()
		move(false)
	end },
	Previous = { "Previous problem", "Open the problem before this one", function()
		window.step(-1)
	end },
} do
	local created = plugin:CreatePluginAction("ChatRuleChecker_" .. id, action[1], action[2], ICON, true)
	cleaner:listen(created.Triggered, action[3])
end

-- While the person works ---------------------------------------------------------

-- Takes the warning about a model away again.
local warnings: { [Instance]: () -> () } = {}
-- Looks at a model that was just added, and warns before it can do harm.
local function inspectModel(root: Instance)
	local ok, findings = pcall(Session.inspect, root)
	-- Nobody asked for this check, so without the program it stays quiet.
	if not ok then
		return
	end
	local reasons, bad = {}, {}
	for _, finding in findings do
		if MODEL_LABELS[finding.label] then
			table.insert(bad, finding)
			if not table.find(reasons, finding.title) then
				table.insert(reasons, finding.title)
			end
		end
	end
	if #bad == 0 or not root.Parent then
		return
	end
	widget.Enabled = true
	local first = bad[1]
	warnings[root] = window.alert(
		`"{root.Name}", which you just added, may not be safe`,
		`{table.concat(reasons, ". ")}. It is in {Paths.of(first.target)}{if first.line then `, line {first.line}` else ""}.{if first.code then "\n" .. first.code else ""}`,
		{
			{ text = "Show me", onClick = function()
				openPlace(first)
			end },
			{ text = "Remove it", onClick = function()
				if root.Parent and Session.remove(root) then
					window.say(`Removed "{root.Name}". Press Ctrl+Z in Studio to bring it back.`)
				end
			end },
			{ text = "Keep it" },
		}
	)
end

if RunService:IsRunning() then
	if settingsStore:get("playtest") then
		Playtest.watch(cleaner)
	end
else
	local missed: { [Instance]: boolean } = {}
	local isAway, nextLook = false, 0
	-- Brings the list up to date, if nothing else is going on. What can't be done now is done at the next look.
	local function catchUp()
		if busy or session:isEmpty() or not settingsStore:get("watch") or os.clock() < nextLook or RunService:IsRunning() then
			return
		end
		local changed = missed
		missed = {}
		local started, breathe = os.clock(), newBreather(SECONDS_PER_QUIET_STEP)
		local ok, updated = true, nil
		run(function()
			-- The session keeps what it couldn't tell the program.
			ok, updated = pcall(session.update, session, changed, breathe)
			if isAway then
				answer.till = 0 -- It says that the program is gone, but the program is back.
			end
			if ok and (updated or isAway) then
				show("Updated.")
			end
		end, true)
		nextLook = os.clock() + (os.clock() - started) * LOOK_SHARE
		if not ok and not isAway then
			lastProblem = tostring(updated)
			window.say(`{lastProblem} The list below is older than your game.`)
		end
		isAway = not ok
	end
	local isChanging = Watcher.start(cleaner, function(changed, roots)
		for root, dismiss in warnings do
			if not root:IsDescendantOf(game) then
				dismiss()
				warnings[root] = nil
			end
		end
		if settingsStore:get("models") then
			for index, root in roots do
				if index <= MOST_MODELS then
					inspectModel(root)
				end
			end
		end
		for target in changed do
			missed[target] = true
		end
		catchUp()
	end)
	local isRunning = true
	cleaner:add(function()
		isRunning = false
	end)
	task.spawn(function()
		while isRunning do
			task.wait(LOOK_EVERY)
			-- Nobody sees a closed window, and a big game takes some work.
			-- Half a line of code isn't worth a check.
			if isRunning and not isChanging() and (widget.Enabled or next(missed)) then
				catchUp()
			end
		end
	end)
	-- Studio's own Undo and Redo. The person can be quicker than the work, so the steps wait in a row.
	local pressed: { { name: string, undone: boolean } } = {}
	local isFollowing = false
	local function follow(name: string, undone: boolean)
		if not session:isStep(name) then
			catchUp()
			return
		end
		table.insert(pressed, { name = name, undone = undone })
		if isFollowing then
			return
		end
		isFollowing = true
		while pressed[1] and isRunning do
			local isDone = run(function()
				local step = table.remove(pressed, 1) :: any
				local back, moved, all, problem = session:follow(step.name, step.undone)
				if all > 0 then
					tellMoved(back, moved, all, problem)
				end
			end)
			if not isDone then
				task.wait(0.1)
			end
		end
		isFollowing = false
	end
	cleaner:listen(ChangeHistoryService.OnUndo, function(name)
		follow(name, true)
	end)
	cleaner:listen(ChangeHistoryService.OnRedo, function(name)
		follow(name, false)
	end)

	-- Studio says when a playtest starts and ends.
	local found, StudioTestService = pcall(function()
		return game:GetService("StudioTestService" :: any) :: any
	end)
	if found then
		local started = os.time()
		cleaner:listen(StudioTestService:GetPropertyChangedSignal("EditModeActive"), function()
			if not settingsStore:get("playtest") then
				return
			end
			if not StudioTestService.EditModeActive then
				started = os.time()
				return
			end
			task.wait(1) -- The last news may still be on its way.
			local ok, answer = pcall(Program.reports, Playtest.place())
			local events = if ok then Playtest.since(answer, started) else {}
			if #events == 0 then
				return
			end
			while busy do
				task.wait(0.5)
			end
			run(function()
				if session:isEmpty() then
					scan()
				end
				session:setEvents(events)
				widget.Enabled = true
				show(`Your playtest had {#events} {if #events == 1 then "problem" else "problems"}.`)
			end)
		end)
	end
end
