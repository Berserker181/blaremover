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

local Settings = {}
Settings.__index = Settings

local KEY = "ChatRuleChecker_Settings"
local DEFAULTS = {
	watch = true, -- Check again by itself when a script changes.
	models = true, -- Look at models as they are added.
	playtest = true, -- Collect errors and wrong spawns during a playtest.
}

type Settings = typeof(setmetatable({} :: { plugin: any, values: { [string]: boolean }, ignoredKey: string, ignored: { [string]: boolean } }, Settings))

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

-- `place` names the game, so that each game has its own list of ignored problems.
function Settings.new(plugin: any, place: string): Settings
	local self = setmetatable({ plugin = plugin, values = {}, ignoredKey = "ChatRuleChecker_Ignored_" .. place, ignored = {} }, Settings)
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
	self.ignored = {}
	for key, value in read(self.ignoredKey) do
		if type(key) == "string" and value == true then
			-- Versions before 2026-12-25 kept the text itself.
			self.ignored[if #key == 16 and not string.find(key, "%X") then key else Settings.code(key)] = true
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

function Settings.ignore(self: Settings, key: string)
	self.ignored[Settings.code(key)] = true
	write(self, self.ignoredKey, self.ignored)
end

function Settings.showIgnored(self: Settings)
	self.ignored = {}
	write(self, self.ignoredKey, self.ignored)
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
local PROTOCOL = 2
-- Studio refuses requests over 1 MB. Quotes and line ends take twice the space once they're packed.
local LARGEST_REQUEST, USUAL_BATCH = 1_000_000, 400_000

Program.NOT_RUNNING = "The checker program isn't running. Open ChatRuleChecker, the program you downloaded, then press Check my game again. If Studio asks whether this plugin may use localhost, allow it: that is your own computer."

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

-- Returns the text of the script with this problem fixed, or nil if that didn't work.
function Program.fix(check: string, finding: number): string?
	return ask("/fix", HttpService:JSONEncode({ check = check, finding = finding })).source
end

return Program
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

function Report.group(findings): { Group }
	local groups: { Group } = {}
	local byKey: { [string]: Group } = {}
	for _, finding in findings do
		local key = finding.rule .. finding.why .. finding.todo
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

-- Which findings to show. `text` is looked for in everything a person can read about a finding.
type Filter = { text: string, label: string?, inside: { Instance }?, new: boolean }

function Report.matches(finding, filter: Filter): boolean
	if filter.label and finding.label ~= filter.label then
		return false
	end
	if filter.new and not finding.new then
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
	if filter.text == "" then
		return true
	end
	-- Every word has to be somewhere, in any order.
	local all = string.lower(table.concat({ finding.title, finding.why, finding.label, finding.where or "", finding.code or "", finding.note or "" }, "\n"))
	for word in string.gmatch(string.lower(filter.text), "%S+") do
		if not string.find(all, word, 1, true) then
			return false
		end
	end
	return true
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
-- Goes through the game once, and collects every script and everything else that is worth a look.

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

-- One script, as the checker program knows it.
type Known = { target: any, source: string, path: string }
type Found = {
	known: { Known },
	numbers: { string },
	items: { any },
	objects: { Instance }, -- What the items are about.
	unread: number,
}

function Scanner.isScript(object: Instance): boolean
	return SCRIPTS[object.ClassName] == true
end

function Scanner.read(target: any): string?
	local ok, source = pcall(function()
		return ScriptEditorService:GetEditorSource(target)
	end)
	return if ok and type(source) == "string" then source else nil
end

function Scanner.note(found: Found, rule: string, object: Instance)
	table.insert(found.objects, object)
	table.insert(found.items, { rule = rule, where = Program.clean(Paths.of(object)), object = #found.objects })
	if rule == "unread-script" then
		found.unread += 1
	end
end

-- Looks at some objects. `step` runs before each one, and may wait, or stop everything with an error.
function Scanner.look(objects: { Instance }, found: Found, world: any, step: (Found) -> ()): number
	local spawns = 0
	local numbers = {}
	for _, object in objects do
		step(found)
		local class, name = object.ClassName, object.Name
		if SCRIPTS[class] then
			local source = Scanner.read(object)
			if source then
				table.insert(found.known, { target = object, source = source, path = Program.clean(Paths.of(object)) })
			else
				Scanner.note(found, "unread-script", object)
			end
			if Objects.isSuspiciousName(name) then
				Scanner.note(found, "odd-name", object)
			end
			if Objects.neverRuns(object) then
				Scanner.note(found, "wrong-place-script", object)
			end
		elseif VALUES[class] then
			if string.find(tostring((object :: any).Value), "^%d%d%d%d%d%d+$") then
				numbers[Program.clean(name)] = true
			end
		elseif class == "TextBox" then
			Scanner.note(found, "text-box", object)
		elseif class == "Tool" then
			if Objects.isToolWithoutHandle(object) then
				Scanner.note(found, "tool-handle", object)
			end
		elseif class == "SpawnLocation" then
			if object:IsDescendantOf(workspace) then
				spawns += if Objects.isUsableSpawn(object, world) then 1 else 0
				for _, rule in Objects.checkSpawn(object, world) do
					Scanner.note(found, rule, object)
				end
			end
		end
		if Objects.isAdminTool(name) then
			local parent = object.Parent
			if not (parent and Objects.isAdminTool(Paths.of(parent))) then
				Scanner.note(found, "admin-tool", object)
			end
		end
	end
	for number in numbers do
		table.insert(found.numbers, number)
	end
	return spawns
end

function Scanner.empty(): Found
	return { known = {}, numbers = {}, items = {}, objects = {}, unread = 0 }
end

-- Looks at the whole game.
function Scanner.scan(step: (Found) -> ()): Found
	local found, world = Scanner.empty(), Objects.world()
	local spawns = 0
	for _, name in Scanner.PLACES do
		local ok, service = pcall(function()
			return game:GetService(name)
		end)
		if ok then
			spawns += Scanner.look(service:GetDescendants(), found, world, step)
		end
	end
	if spawns == 0 and Players.CharacterAutoLoads then
		Scanner.note(found, "no-spawn", workspace)
	end
	if TextChatService.ChatVersion == Enum.ChatVersion.LegacyChatService then
		Scanner.note(found, "old-chat-system", TextChatService)
	end
	return found
end

return Scanner
end)()

local SessionModule = (function()
-- One checked game: its scripts, its problems, and every change that was made to it. Knows nothing about the window.
-- The only thing in this plugin that changes a script is replaceSource, and it only runs after the person agreed.

local ChangeHistoryService = game:GetService("ChangeHistoryService")
local ScriptEditorService = game:GetService("ScriptEditorService")

local Paths = PathsModule
local Program = ProgramModule
local Report = ReportModule
local Scanner = ScannerModule

local Session = {}
Session.__index = Session

local MOST_UNDO = 50

type Change = { target: any, before: string, after: string }
type Known = any
type Session = typeof(setmetatable({} :: {
	check: string, -- The program's name for this check. Empty before the first one.
	known: { [number]: Known }, -- By the number that the program knows each script by.
	idOf: { [Instance]: number },
	lastId: number,
	numbers: { string },
	items: { any },
	objects: { Instance },
	events: { any }, -- From the last playtest.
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

local function toSend(id: number, item: Known): any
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
function Session.scan(self: Session, step: (any) -> (), sent: (number, number) -> ())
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
end)()

local WatcherModule = (function()
-- Notices changes while the person works: edited scripts, new and removed ones, and models that were just added.

local ScriptEditorService = game:GetService("ScriptEditorService")

local Cleaner = CleanerModule
local Scanner = ScannerModule

local Watcher = {}

-- Long enough to finish a word, short enough to feel immediate.
local PAUSE = 1.5

-- `onChange` gets the changed scripts, and the outermost new things that have scripts in them.
function Watcher.start(cleaner: any, onChange: ({ [Instance]: boolean }, { Instance }) -> ())
	local changed: { [Instance]: boolean } = {}
	local added: { [Instance]: boolean } = {}
	local due, waiting, stopped = 0, false, false

	local function flush()
		local scripts, new = changed, added
		changed, added = {}, {}
		local roots, seen = {}, {}
		for object in scripts do
			if new[object] and object:IsDescendantOf(game) then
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
		if next(scripts) then
			onChange(scripts, roots)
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
				if Scanner.isScript(object) then
					changed[object] = true
				end
				soon()
			end)
			cleaner:listen(service.DescendantRemoving, function(object)
				added[object] = nil
				if Scanner.isScript(object) then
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
end

return Watcher
end)()

local PlaytestModule = (function()
-- The part that runs inside a playtest: it notes errors, and players who appear in the wrong place.
-- It only looks. The checker program carries the news to the plugin in the window where the game is made.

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
			table.insert(waiting, event)
		end
	end

	cleaner:listen(ScriptContext.Error, function(message, trace, source)
		local event = Playtest.readError(message, trace, source)
		if event then
			tell(event)
		end
	end)
	-- The game's own copy of the players is on the server. Looking at them twice would tell everything twice.
	if RunService:IsServer() then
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
				-- Without the program there is nobody to tell, and a playtest is no time to complain about it.
				pcall(Program.report, place, events)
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

local Report = ReportModule

local Window = {}

local PLACES_SHOWN = 20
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
	canFix: (finding: any) -> boolean,
	askAI: (place: any) -> string?,
	ignore: (finding: any) -> (),
	showIgnored: () -> (),
	report: () -> string,
	getSetting: (name: string) -> boolean,
	setSetting: (name: string, value: boolean) -> (),
	selectionOnly: (on: boolean) -> (),
}
type View = { findings: { any }, shown: { any }, ignored: number, undo: number, redo: number, checked: boolean }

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
	local steps = newArea(page, 5, 16, true)
	local chips = newArea(page, 6, 6, true)
	local searchArea = newArea(page, 7, 4)
	local results = newArea(page, 8, 10)
	local footer = newArea(page, 9, 6)

	-- State of the page ------------------------------------------------------------

	local self = {}
	local view: View = { findings = {}, shown = {}, ignored = 0, undo = 0, redo = 0, checked = false }
	local filter: any = { text = "", label = nil, inside = nil, new = false }
	local isOpen: { [string]: boolean } = {} -- By group. What the person opened stays open after the next check.
	local limit: { [string]: number } = {} -- How many places of a group are shown.
	local renderResults, renderChips

	local search = newText("TextBox", "", TEXT, searchArea, 1)
	search.PlaceholderText = "Search problems, scripts and code"
	search.ClearTextOnFocus = false
	search.BackgroundTransparency = 0
	addPadding(search, 6, 8)
	round(search)
	useTheme(search, "BackgroundColor3", Enum.StudioStyleGuideColor.InputFieldBackground)
	useTheme(search, "PlaceholderColor3", Enum.StudioStyleGuideColor.DimmedText)
	local waitingToSearch = false
	search:GetPropertyChangedSignal("Text"):Connect(function()
		filter.text = search.Text
		-- Typing fast must not build the whole list for each letter.
		if not waitingToSearch then
			waitingToSearch = true
			task.delay(0.15, function()
				waitingToSearch = false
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
		if place.line and actions.canFix(finding) then
			local confirm = newArea(area, 1002, 14, true)
			confirm.Visible = false
			newSmallLink("Fix it", links, 1, function()
				box.Text = finding.fix
				box.Visible, confirm.Visible = true, true
			end)
			newSmallLink("Apply this fix", confirm, 1, function()
				actions.fix({ finding })
			end)
			newSmallLink("Cancel", confirm, 2, function()
				box.Visible, confirm.Visible = false, false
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
			actions.ignore(finding)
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
				if place.line and actions.canFix(place.finding) then
					table.insert(fixable, place.finding)
				end
			end
			if #fixable > 1 then
				local confirm = newArea(body, 5, 14, true)
				confirm.Visible = false
				newLink(`Fix all {#fixable}`, body, 4, function()
					confirm.Visible = true
				end)
				newText("TextLabel", `This changes up to {#fixable} scripts. "Fix it" under each place shows what it does. You can undo it.`, TEXT, confirm, 1)
				newSmallLink(`Apply {#fixable} fixes`, confirm, 2, function()
					actions.fix(fixable)
				end)
				newSmallLink("Cancel", confirm, 3, function()
					confirm.Visible = false
				end)
			end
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
		local shown = {}
		for _, finding in view.shown do
			if Report.matches(finding, filter) then
				table.insert(shown, finding)
			end
		end
		places, lastPlace = {}, 0
		for order, group in Report.group(shown) do
			addGroup(group, order)
			for _, place in group.places do
				table.insert(places, place)
			end
		end
		if #shown == 0 and #view.shown > 0 then
			newText("TextLabel", "Nothing here matches. Clear the search or choose All.", TEXT, results, 1)
		end
	end

	-- Buttons to show one kind of problem -------------------------------------------

	local function addChip(text: string, order: number, color: Color3?, on: boolean, onClick: () -> ())
		local chip = newText("TextButton", text, SMALL, chips, order, if on then Enum.Font.SourceSansBold else nil)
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
		local new = 0
		for _, finding in view.shown do
			new += if finding.new then 1 else 0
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
		if #view.shown == 0 then
			return
		end
		local function choose(label: string?, onlyNew: boolean)
			filter.label, filter.new = label, onlyNew
			renderChips()
			renderResults()
		end
		addChip(`All {#view.shown}`, 1, nil, filter.label == nil and not filter.new, function()
			choose(nil, false)
		end)
		if new > 0 then
			addChip(`New {new}`, 2, nil, filter.new, function()
				choose(nil, true)
			end)
		end
		for index, entry in counts do
			addChip(`{entry.label} {entry.count}`, 2 + index, LABEL_COLORS[entry.label], filter.label == entry.label, function()
				choose(entry.label, false)
			end)
		end
	end

	-- Below the results ------------------------------------------------------------

	local reportBox
	local copyLink = newLink("Copy report", footer, 1, function()
		selectAll(reportBox, actions.report())
		self.say("Press Ctrl+C (Cmd+C on Mac) to copy the report.")
	end)
	reportBox = newBox(footer, 2)
	local ignoredLink = newLink("", footer, 3, function()
		actions.showIgnored()
	end)
	local settingsArea = newArea(footer, 5, 6)
	settingsArea.Visible = false
	newLink("Settings", footer, 4, function()
		settingsArea.Visible = not settingsArea.Visible
	end)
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
	end
	newText("TextLabel", "You can choose keys for checking and for the next problem in File > Customize Shortcuts.", SMALL, settingsArea, 10)
	local selectionOn = false
	local selectionLink
	selectionLink = newLink("☐ Only what is selected in the Explorer", searchArea, 2, function()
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

	function self.show(new: View)
		view = new
		searchArea.Visible = #view.shown > 0
		copyLink.Visible = #view.shown > 0
		reportBox.Visible = false
		ignoredLink.Visible = view.ignored > 0
		ignoredLink.Text = `{view.ignored} ignored. Show them again`
		clear(steps)
		if view.undo > 0 then
			newSmallLink("Undo last fix", steps, 1, actions.undo)
		end
		if view.redo > 0 then
			newSmallLink("Redo", steps, 2, actions.redo)
		end
		renderChips()
		renderResults()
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

	-- A message with buttons at the top of the page. It stays until the person answers it.
	function self.alert(title: string, text: string, buttons: { { text: string, onClick: (() -> ())? } })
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

local SECONDS_PER_STEP = 0.03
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

local busy, cancelled = false, false

-- Runs something that takes a while. An error ends up on screen. Returns false if something else is running.
local function run(work: () -> ()): boolean
	if busy then
		return false
	end
	busy, cancelled = true, false
	local ok, problem = pcall(work)
	busy = false
	window.setBusy(false)
	if not ok then
		window.say(tostring(problem))
	end
	return true
end

local function stopIfCancelled()
	if cancelled then
		error("Stopped.", 0)
	end
end

local function show(first: string?)
	local shown, ignored = {}, 0
	for _, finding in session.findings do
		if settingsStore:isIgnored(Report.key(finding)) then
			ignored += 1
		else
			table.insert(shown, finding)
		end
	end
	window.show({ findings = session.findings, shown = shown, ignored = ignored, undo = #session.done, redo = #session.undone, checked = not session:isEmpty() })
	window.say((if first then first .. " " else "") .. Report.summary(shown, session.scripts, session.unread))
end

-- Checking ---------------------------------------------------------------------

local function scan()
	Window.loadFonts()
	settingsStore:load()
	window.setBusy(true, 0)
	window.say("Checking...")
	local started = os.clock()
	local ok, problem = pcall(session.scan, session, function(found)
		-- Big games take a while, so let Studio breathe between small pieces of work.
		if os.clock() - started > SECONDS_PER_STEP then
			window.say(`Reading... {#found.known} scripts so far`)
			task.wait()
			stopIfCancelled()
			started = os.clock()
		end
	end, function(sent, all)
		stopIfCancelled()
		window.setBusy(true, sent / all)
		window.say(`Checking... {sent} of {all} scripts sent`)
	end)
	if not ok then
		error(tostring(problem) .. (if session:isEmpty() then "" else " The results below are from the check before."), 0)
	end
	show()
end

local function check()
	run(function()
		if RunService:IsRunning() then
			window.say("Stop the playtest first, then check again.")
			return
		end
		scan()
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

-- Moves changes back or forward, and says how it went.
local function move(back: boolean)
	run(function()
		local moved, all
		if back then
			moved, all = session:undo()
		else
			moved, all = session:redo()
		end
		if all == 0 then
			return
		end
		local word = if back then "Undone." else "Done again."
		if moved == all then
			show(word)
		else
			show()
			window.say((if moved > 0 then word .. " " else "") .. `Couldn't change {all - moved} {if all - moved == 1 then "script" else "scripts"} back: edited after the fix. Your edits are still there.`)
		end
	end)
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
	canFix = function(finding)
		return session:canFix(finding)
	end,
	fix = function(findings)
		run(function()
			local fixed, problem = session:fix(findings, function(done)
				if #findings > 1 then
					window.setBusy(true, done / #findings)
					window.say(`Fixing... {done} of {#findings}`)
					task.wait()
					stopIfCancelled()
				end
			end)
			if fixed > 0 then
				show(if #findings == 1 then "Fixed. Playtest it to make sure it works." else `Fixed {fixed} of {#findings}. Playtest your game to make sure it works.`)
			end
			if problem then
				window.say(tostring(problem) .. (if fixed > 0 then ` {fixed} of {#findings} are fixed. You can undo that.` else ""))
			elseif fixed == 0 then
				window.say("Nothing was changed: the script may have changed since the check. Check your game again.")
			end
		end)
	end,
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
	ignore = function(finding)
		settingsStore:ignore(Report.key(finding))
		show()
	end,
	showIgnored = function()
		settingsStore:showIgnored()
		show()
	end,
	report = function()
		local shown = {}
		for _, finding in session.findings do
			if not settingsStore:isIgnored(Report.key(finding)) then
				table.insert(shown, finding)
			end
		end
		return Report.toText(shown, session.scripts, session.unread)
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
	Previous = { "Previous problem", "Open the problem before this one", function()
		window.step(-1)
	end },
} do
	local created = plugin:CreatePluginAction("ChatRuleChecker_" .. id, action[1], action[2], ICON, true)
	cleaner:listen(created.Triggered, action[3])
end

-- While the person works ---------------------------------------------------------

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
	window.alert(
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
	local function catchUp()
		local changed = missed
		if session:isEmpty() or not next(changed) or not settingsStore:get("watch") then
			return
		end
		missed = {}
		local updated = false
		local free = run(function()
			updated = session:update(changed)
			if updated then
				show("Updated.")
			end
		end)
		if not free then
			for target in changed do
				missed[target] = true
			end
			task.delay(1, catchUp)
		end
	end
	Watcher.start(cleaner, function(changed, roots)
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
	-- Studio's own Undo can take a fix back without a word about the script.
	local function lookAgain()
		for target in session:fixed() do
			missed[target] = true
		end
		catchUp()
	end
	cleaner:listen(ChangeHistoryService.OnUndo, lookAgain)
	cleaner:listen(ChangeHistoryService.OnRedo, lookAgain)

	-- Studio says when a playtest starts and ends.
	local found, StudioTestService = pcall(function()
		return game:GetService("StudioTestService" :: any) :: any
	end)
	if found then
		cleaner:listen(StudioTestService:GetPropertyChangedSignal("EditModeActive"), function()
			if not settingsStore:get("playtest") then
				return
			end
			if StudioTestService.EditModeActive then
				task.wait(1) -- The last news may still be on its way.
			end
			local ok, events = pcall(Program.reports, Playtest.place())
			-- At the start this only throws away what is left of an older playtest.
			if not ok or not StudioTestService.EditModeActive or #events == 0 then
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
