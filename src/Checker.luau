--!optimize 2
-- The checks. Uses no Roblox features, so everything here can be tested outside Studio.

local Rules = require("./Rules")
local Analysis = require("./Analysis")
local Follow = require("./Follow")
local Hidden = require("./Hidden")
local Bugs = require("./Bugs")
local Links = require("./Links")

local Checker = {}

export type Edit = { first: number, last: number, text: string, line: number, old: string }
export type Step = { where: string, line: number, code: string, source: string, target: any }
export type Finding = {
	rule: string,
	label: string,
	title: string,
	why: string,
	todo: string,
	line: number?,
	where: string?,
	-- The line of code itself, shortened.
	code: string?,
	-- The way the problem travels, when it goes through more than one place.
	path: { Step }?,
	module: string?,
	-- Only set when the plugin can fix it. `source` is the exact script the edits were made for.
	edits: { Edit }?,
	source: string?,
}
export type Place = { chatVersion: string, adminTools: { string }, textBoxes: { string }, oddNames: { string }?, unread: { string }? }

local MESSAGE_HOOKS = { "OnIncomingMessage", "MessageReceived", "SendingMessage", "ShouldDeliverCallback", "OnBubbleAdded", "OnChatWindowAdded" }
local ADMIN_TOOLS = { "adonis", "kohl's admin", "kohls admin", "hd admin", "hdadmin" }
local VIRUS_NAMES = { "vaccine", "anti-lag", "anti lag", "antilag", "infected", "infection", "virus", "4d being", "spread", "wildfire" }
local JOINT_SEARCHES = { IsA = true, FindFirstChildOfClass = true, FindFirstChildWhichIsA = true }
local AVATAR_JOINTS = { Neck = true, Waist = true, RightShoulder = true, LeftShoulder = true, RightHip = true, LeftHip = true }
local PLAYER_NAMES = Analysis.PLAYER_NAMES
local LISTENS = { on = true, connect = true, listen = true, bind = true, handle = true, once = true, onevent = true, oninvoke = true, setcallback = true, bindevents = true, bindfunctions = true, onserver = true, onserverevent = true, onserverinvoke = true }

local LIMIT_HELPER = [[
-- Added by Chat Rule Checker: allows one text change per minute for each player.
local ChatRules_lastChange = {}
local function ChatRules_tooSoon(player, key)
	local id = player.UserId .. ":" .. key
	local now = os.clock()
	if ChatRules_lastChange[id] and now - ChatRules_lastChange[id] < 60 then
		return true
	end
	ChatRules_lastChange[id] = now
	return false
end
]]
local FILTER_HELPER = [[
-- Added by Chat Rule Checker: returns the filtered text, or nil if it can't be shown.
local function ChatRules_filter(player, text, key): any
	if typeof(text) ~= "string" or ChatRules_tooSoon(player, key) then
		return nil
	end
	local ok, filtered = pcall(function()
		local result = game:GetService("TextService"):FilterStringAsync(text, player.UserId)
		return result:GetNonChatStringForBroadcastAsync()
	end)
	return if ok then filtered else nil
end
]]

Checker.LABELS = {}
for _, label in Rules.labels do
	table.insert(Checker.LABELS, label.name)
end
Checker.newContext = Analysis.newContext

-- Learns one script. Do this for every script in the game before checking any of them.
-- `module` is the script's name, `where` its full place in the game, and `target` the script itself.
-- Returns what to give to Checker.forget when the script changes.
function Checker.collect(source: string, context: Follow.Context, module: string?, where: string?, target: any): Follow.File
	local script = Analysis.collect(source, context, module, where, target)
	Links.collect(script, context, module)
	return script.file
end
Checker.forget = Follow.forget

-- Which problem each kind of harm is. "text" and "amount" follow a value, the others an object the player picked.
local RULE_FOR = { text = "unfiltered-text", amount = "client-amount", hit = "client-hit", item = "free-item", kick = "client-kick", delete = "client-delete" }
local PICKS = { "hit", "item", "kick", "delete" }

local function short(line: string?): string
	local text = string.match(line or "", "^%s*(.-)%s*$") :: string
	if #text <= 90 then
		return text
	end
	local last = 90
	while last > 0 and bit32.band(string.byte(text, last + 1), 0xC0) == 0x80 do
		last -= 1 -- Don't cut a letter such as "é" in half.
	end
	return string.sub(text, 1, last) .. "..."
end

local function make(rule: string, line: number?, where: string?, words: { why: string?, todo: string? }?): Finding
	local text = Rules.text[rule]
	return {
		rule = rule, label = text.label, title = text.title, line = line, where = where,
		why = if words and words.why then words.why else text.why,
		todo = if words and words.todo then words.todo else text.todo,
	}
end

function Checker.isAdminTool(name: string): boolean
	return Analysis.hasWord(name, ADMIN_TOOLS)
end

function Checker.isSuspiciousName(name: string): boolean
	return not string.find(name, "%S") or table.find(VIRUS_NAMES, string.lower(name)) ~= nil
end

function Checker.checkPlace(place: Place): { Finding }
	local findings = {}
	if place.chatVersion == "LegacyChatService" then
		table.insert(findings, make("old-chat-system", nil, "TextChatService"))
	end
	local lists: { { rule: string, paths: { string }? } } = {
		{ rule = "odd-name", paths = place.oddNames },
		{ rule = "admin-tool", paths = place.adminTools },
		{ rule = "unread-script", paths = place.unread },
		{ rule = "text-box", paths = place.textBoxes },
	}
	for _, list in lists do
		for _, path in list.paths or {} do
			table.insert(findings, make(list.rule, nil, path))
		end
	end
	return findings
end

function Checker.checkScript(source: string, context: Follow.Context?, module: string?, where: string?, target: any): { Finding }
	local script = Analysis.analyze(source, module, where, target)
	Analysis.recordFlows(script, context)
	script.findGuards(context)
	local file = script.file
	local tokens, code, isName, endOf = script.tokens, script.code, script.isName, script.endOf
	local findings: { Finding } = {}
	local seen = {}
	local lines = string.split(source, "\n")

	local function report(rule: string, line: number, words: { why: string?, todo: string? }?, edits: { Edit }?, trail: { Follow.Step }?)
		local key = rule .. ":" .. line
		if seen[key] then
			return
		end
		seen[key] = true
		local finding = make(rule, line, nil, words)
		finding.code, finding.module = short(lines[line]), module
		if edits then
			finding.edits, finding.source = edits, source
		end
		if trail and #trail > 1 then
			local path: { Step } = {}
			for _, step in trail do
				local from = step.file
				from.lines = from.lines or string.split(from.source, "\n")
				local place = from.where or from.module or "this script"
				local before = path[#path]
				if not before or before.where ~= place or before.line ~= step.line then
					table.insert(path, { where = place, line = step.line, code = short((from.lines :: any)[step.line]), source = from.source, target = from.target })
				end
			end
			finding.path = if #path > 1 then path else nil
		end
		table.insert(findings, finding)
	end
	-- The way from a line in this script to where the harm happens.
	local function from(index: number, trail: { Follow.Step }?): { Follow.Step }
		local steps = { { file = file, line = tokens[index].line } }
		table.move(trail or {}, 1, #(trail or {}), 2, steps)
		return steps
	end

	-- Building fixes ------------------------------------------------------------------------

	local function insertAfter(index: number, text: string): Edit
		return { first = tokens[index].last + 1, last = tokens[index].last, text = text, line = tokens[index].line, old = "" }
	end
	local function helperEdits(needsFilter: boolean): { Edit }
		local limit = script.functionNamed["ChatRules_tooSoon"]
		if limit then
			if needsFilter and not script.functionNamed["ChatRules_filter"] then
				return { insertAfter(limit.last, "\n" .. string.gsub(FILTER_HELPER, "\n$", "")) }
			end
			return {}
		end
		-- "--!strict" and similar lines only work at the very top, so go below them.
		local position, line = 1, 1
		while string.sub(source, position, position + 2) == "--!" do
			local newline = string.find(source, "\n", position, true)
			if not newline then
				break
			end
			position, line = newline + 1, line + 1
		end
		local text = LIMIT_HELPER .. (if needsFilter then FILTER_HELPER else "") .. "\n"
		return { { first = position, last = position - 1, text = text, line = line, old = "" } }
	end
	-- Puts a statement at the start of a function, matching how its code is laid out.
	local function startOf(func, statements: { string }): Edit?
		local bracket, nextToken = func.first - 1, tokens[func.first]
		if code(bracket) ~= ")" or not nextToken or code(func.first) == ":" then
			return nil -- A return type sits here, so the right place isn't certain.
		end
		if nextToken.line == tokens[bracket].line then
			return insertAfter(bracket, " " .. table.concat(statements, " "))
		end
		local indent = string.match(string.sub(source, 1, nextToken.first - 1), "([ \t]*)$") or ""
		if code(func.first) == "end" then
			indent ..= "\t"
		end
		return insertAfter(bracket, "\n" .. indent .. table.concat(statements, "\n" .. indent))
	end
	local function withHelpers(edit: Edit?, needsFilter: boolean): { Edit }?
		if not edit then
			return nil
		end
		local edits = helperEdits(needsFilter)
		table.insert(edits, edit)
		return edits
	end

	-- Player input ----------------------------------------------------------------------------

	-- Every token a function runs, including functions it calls in this script.
	local function namesUsed(func): { [string]: boolean }
		local used, visited, queue = {}, { [func] = true }, { func }
		while #queue > 0 do
			local current = table.remove(queue) :: any
			for index = current.first, current.last do
				if isName(index) then
					local name = code(index) :: string
					used[name] = true
					local called = script.functionNamed[name]
					if called and not visited[called] then
						visited[called] = true
						table.insert(queue, called)
					end
				end
			end
		end
		return used
	end

	-- The handler is in another script: ask what it does with each thing the player sends.
	local function checkElsewhere(index: number, call: Follow.Call)
		for argument = 2, 8 do
			for kind, rule in RULE_FOR do
				local need, trail = Follow.reaches(call, argument, kind, file, context)
				if need then
					report(rule, tokens[index].line, if kind == "amount" then { why = Rules.amountWhy[need] } else nil, nil, from(index, trail))
				end
			end
		end
	end
	local function referenceTo(index: number): Follow.Call
		local original: any = script.callAt(index)
		local call = table.clone(original)
		call.colon = false
		return call
	end

	local handled = {}
	-- `skip` is how many parameters come from Roblox instead of the player's device.
	-- `limited` means the code that calls this handler already limits how often players can do it.
	-- `isAdmin` means that code only runs it for admins, so only the chat rules matter.
	-- `isChecked` means that code checks the numbers first.
	local function checkHandler(func, skip: number?, limited: boolean?, isAdmin: boolean?, isChecked: boolean?)
		if handled[func] then
			return
		end
		handled[func] = true
		local trusted = skip or 1
		local found = script.trace(func, trusted, context)
		local shows = {}
		for _, sink in found.shows do
			if next(sink.known.params) and sink.known.given and not sink.maybe then
				table.insert(shows, { index = sink.index, known = sink.known, trail = if sink.known.leak then { sink.known.leak } else nil })
			end
		end
		for _, pass in found.passes do
			if pass.known.given and next(pass.known.params) then
				local need, trail = Follow.reaches(pass.call, pass.argument, "text", file, context, { certain = pass.known.given == "text", cleaned = pass.known.cleaned })
				if need then
					table.insert(shows, { index = pass.index, known = pass.known, trail = trail })
				end
			end
			if pass.known.counts and next(pass.known.params) then
				local need, trail = Follow.reaches(pass.call, pass.argument, "amount", file, context)
				local open = (pass.checks :: any).open
				if need and pass.checks[need] and open then
					local seen = { only = open, matched = false }
					need, trail = Follow.reaches(pass.call, pass.argument, "amount", file, context, seen)
					need = if seen.matched and need == "limit" then need else nil
				elseif need and pass.checks[need] then
					need = nil
				end
				if need and not isAdmin and not isChecked then
					report("client-amount", tokens[pass.index].line, { why = Rules.amountWhy[need] }, nil, from(pass.index, trail))
				end
			end
		end
		for _, store in found.stores do
			for _, kind in { "text", "amount" } do
				if kind == "text" and store.known.text == "text" or kind == "amount" and store.known.counts then
					local need, trail = Follow.fromStore({ key = store.key, param = 0, kind = kind, line = 0, checks = store.checks }, kind, file, context)
					if need and kind == "text" then
						table.insert(shows, { index = store.index, known = store.known, trail = trail })
					elseif need and not isAdmin and not isChecked then
						report("client-amount", tokens[store.index].line, { why = Rules.amountWhy[need] }, nil, from(store.index, trail))
					end
				end
			end
		end
		for _, item in found.keeps do
			for _, kind in if isAdmin then {} else { "kick", "delete", "item", "hit" } do
				local need, trail = Follow.fromStore({ key = item.key, param = 0, kind = "pick", line = 0, checks = item.checks }, kind, file, context)
				if need and not Follow.proves(func.record, kind, context) then
					report(RULE_FOR[kind], tokens[item.index].line, nil, nil, from(item.index, trail))
				end
			end
		end
		for _, sink in found.amounts do
			if next(sink.known.params) and sink.known.counts and not sink.keyed and not isAdmin and not isChecked then
				report("client-amount", tokens[sink.index].line, { why = Rules.amountWhy[sink.need] })
			end
		end

		for _, kind in PICKS do
			if not isAdmin and not Follow.proves(func.record, kind, context) then
				local direct = if kind == "hit" then found.hits elseif kind == "item" then found.items elseif kind == "kick" then found.kicks else found.deletes
				for _, sink in direct do
					if not (sink.key and not next(sink.params)) and not (kind == "hit" and seen["client-amount:" .. tokens[sink.index].line]) then
						report(RULE_FOR[kind], tokens[sink.index].line)
					end
				end
				for _, pick in found.picks do
					local need, trail = Follow.reaches(pick.call, pick.argument, kind, file, context)
					if need and not pick.checks[need] and not (kind == "hit" and seen["client-amount:" .. tokens[pick.index].line]) then
						report(RULE_FOR[kind], tokens[pick.index].line, nil, nil, from(pick.index, trail))
					end
				end
			end
		end

		-- "actions[name](player, ...)": the player can reach every function in that table.
		for index = func.first, func.last do
			local looped = if isName(index) and code(index + 1) == "(" and code(index - 1) ~= "." and code(index - 1) ~= ":" then script.loopTable[code(index) :: string] else nil
			if looped or code(index) == "[" and isName(index - 1) and isName(index + 1) then
				local owner = looped or code(index - 1) :: string
				for _, other in script.functions do
					if other.owner == owner and other ~= func then
						checkHandler(other, if other.params[1] == "self" then 2 elseif PLAYER_NAMES[other.params[1] or ""] then 1 else 0, limited or Follow.has(func.record, "limits", context), isAdmin or Follow.proves(func.record, "kick", context))
					end
				end
				local module = script.aliases[owner]
				if module and context and not looped and code(endOf(index) + 1) == "(" then
					for name in context.byModule[module] or {} do
						checkElsewhere(index, { name = name, module = module, receiver = owner, colon = false, guess = nil, money = false, key = nil, shift = 0 })
					end
				end
			end
		end

		if #shows > 0 then
			-- Only fix the simple case: one parameter that holds the text itself.
			local param, simple = nil, true
			for _, sink in shows do
				simple = simple and sink.known.text == "text" and not sink.known.field
				for index in sink.known.params do
					simple = simple and (param == nil or param == index)
					param = index
				end
			end
			local edits = nil
			if simple and trusted == 1 and param and func.params[1] ~= "..." and func.params[param] ~= "..." then
				local name, player = func.params[param], func.params[1]
				edits = withHelpers(startOf(func, { `{name} = ChatRules_filter({player}, {name}, "{name}")`, `if not {name} then return end` }), true)
			end
			for _, sink in shows do
				report("unfiltered-text", tokens[sink.index].line, nil, edits, from(sink.index, sink.trail))
			end
			return
		end

		if #func.params < 2 or limited or not Follow.has(func.record, "filters", context) then
			return
		end
		if not Follow.has(func.record, "limits", context) then
			local player = func.params[1]
			local edits = if player ~= "..." and trusted == 1 then withHelpers(startOf(func, { `if ChatRules_tooSoon({player}, "{func.params[2]}") then return end` }), false) else nil
			report("no-minute-limit", func.line, nil, edits)
			return
		end
		local used = namesUsed(func)
		for index = 1, #tokens do
			local value = tokens[index + 2]
			local number = if code(index + 1) == "=" and value and value.kind == "number" then tonumber(value.value) else nil
			if number and number < 60 and isName(index) and used[code(index) :: string] and Analysis.hasWord(code(index) :: string, Analysis.LIMIT_WORDS) and code(index + 3) ~= "*" then
				report("short-limit", tokens[index].line, nil, { { first = value.first, last = value.last, text = "60", line = value.line, old = value.value } })
			end
		end
	end

	-- Visits the function that starts at `start`, even if it is wrapped, as in debounce(function() ... end).
	local function visitAt(start: number, visit: (any) -> (), visitElsewhere: ((number) -> ())?)
		local func = script.functionAt[start]
		if func then
			visit(func)
			return
		end
		local last = start
		while code(last + 1) == "." or code(last + 1) == ":" do
			last += 2
		end
		if not isName(last) then
			return
		end
		if code(last + 1) == "(" then
			for _, range in script.values(last + 2, endOf(last + 1) - 1) do
				local inner = script.functionAt[range.first] or script.functionNamed[code(range.last) or ""]
				if inner then
					visit(inner)
				end
			end
		elseif script.functionNamed[code(last) :: string] then
			visit(script.functionNamed[code(last) :: string])
		elseif last == start and script.loopTable[code(last) :: string] then
			-- for name, handler in handlers do remotes[name].OnServerEvent:Connect(handler) end
			local holder = script.loopTable[code(last) :: string]
			for _, other in script.functions do
				if other.owner == holder then
					visit(other)
				end
			end
			for _, at in if visitElsewhere then script.refs[holder] or {} else {} do
				(visitElsewhere :: any)(at)
			end
		elseif visitElsewhere then
			visitElsewhere(last)
		end
	end
	-- Finds the functions given to an event or callback, such as OnServerEvent:Connect(f).
	local function handlersOf(event: string, visit: (any) -> (), visitElsewhere: ((number) -> ())?)
		local aliases: { [string]: boolean } = {}
		for index = 1, if script.mentions[event] then #tokens else 0 do
			local isEvent = code(index) == event and code(index - 1) == "."
			if isEvent and code(index + 1) ~= ":" and code(index + 1) ~= "=" then
				-- local event = remote.OnServerEvent
				local first = index
				while code(first - 1) == "." and isName(first - 2) do
					first -= 2
				end
				if code(first - 1) == "=" and isName(first - 2) then
					aliases[code(first - 2) :: string] = true
				end
			elseif isEvent or (isName(index) and aliases[code(index) :: string]) then
				if code(index + 1) == ":" and code(index + 3) == "(" then
					visitAt(index + 4, visit, visitElsewhere)
				elseif isEvent and code(index + 1) == "=" then
					visitAt(index + 2, visit, visitElsewhere)
				end
			end
		end
	end
	for _, event in { "OnServerEvent", "OnServerInvoke" } do
		handlersOf(event, checkHandler, function(index)
			checkElsewhere(index, referenceTo(index))
		end)
	end

	-- "Router.on('Rename', function(player, text) ... end)", where Router runs it when a message arrives.
	for index = 1, #tokens do
		local name = code(index)
		local own = if isName(index) then script.functionNamed[name :: string] else nil
		-- With LocalPlayer it's a script on the player's device, which hears the server and not the players.
		if isName(index) and code(index + 1) == "(" and code(index - 1) ~= "function" and not script.mentions.LocalPlayer and ((context and context.registrars[name :: string]) or (own and own.record.registers)) then
			local call = script.callAt(index)
			local records, exact = Follow.candidates(call, file, context)
			for _, record in records do
				exact = exact or record.registers ~= nil and #records == 1
			end
			for _, record in if exact then records else {} do
				local limited, isChecked = record.file.limited, false
				for _, item in if context and record.module then context.before[record.module] or {} else {} do
					limited = limited or (if item.record then Follow.has(item.record, "limits", context) else Follow.callHas(item.call :: any, "limits", item.file, context))
					isChecked = isChecked or (if item.record then Follow.has(item.record, "inspects", context) else Follow.callHas(item.call :: any, "inspects", item.file, context))
				end
				local arguments = script.values(index + 2, endOf(index + 1) - 1)
				for at = index + 2, if limited then 0 else endOf(index + 1) do
					limited = limited or (isName(at) and code(at + 1) == "=" and Analysis.hasWord(code(at) :: string, { "limit", "cooldown", "rate" }))
				end
				for param in record.registers or {} do
					local range = arguments[param + (if call.colon and not record.method then -1 elseif record.method and not call.colon then 1 else 0)]
					if range and code(range.first) == "{" then
						local at = range.first
						while at < range.last do
							at += 1
							if script.functionAt[at] then
								checkHandler(script.functionAt[at], 1, limited, nil, isChecked)
								at = script.functionAt[at].last
							end
						end
					elseif range and script.aliases[code(range.first) or ""] and range.first == range.last and context then
						local owner = script.aliases[code(range.first) :: string]
						for handler in context.byModule[owner] or {} do
							checkElsewhere(range.first, { name = handler, module = owner, receiver = owner, colon = false, guess = nil, money = false, key = nil, shift = 0 })
						end
					elseif range then
						visitAt(range.first, function(func)
							checkHandler(func, 1, limited, nil, isChecked)
						end, function(at)
							checkElsewhere(at, referenceTo(at))
						end)
					end
				end
			end
		end
	end

	-- A script loaded by a loop such as "commands[module.Name] = require(module)", then run for players.
	if context and module and next(context.dispatched) and not context.required[module] then
		for _, func in script.functions do
			local isShared = func.owner ~= nil or script.inTable[func.start]
			if isShared and context.dispatched[func.name or ""] or context.dispatched["*"] and file.whole == func.record then
				local gate = context.dispatchField
				checkHandler(func, if func.params[1] == "self" then 2 else 1, context.dispatchLimited, context.dispatchChecked or (gate ~= nil and script.mentions[gate] == true))
			end
		end
	end

	-- Popular networking libraries have their own ways to listen to players.
	for _, func in script.functions do
		if func.owner == "Client" and func.method and #func.params >= 2 then
			checkHandler(func) -- Knit: function Service.Client:Rename(player, text)
		end
	end
	for index = 1, #tokens do
		local separator = code(index - 1)
		if isName(index) and code(index + 1) == "(" and (separator == ":" or separator == ".") and LISTENS[string.lower(code(index) :: string)] then
			local at, isNetwork = index - 2, false
			while isName(at) do
				local name = string.lower(code(at) :: string)
				isNetwork = isNetwork or name == "client" or string.find(name, "^net") ~= nil or Analysis.hasWord(name, { "network", "remote", "bridge", "packet" })
				if code(at - 1) ~= "." and code(at - 1) ~= ":" then
					break
				end
				at -= 2
			end
			if isNetwork then
				local cursor, last = index + 2, endOf(index + 1)
				while cursor < last do
					local func = script.functionAt[cursor]
					if func then
						if #func.params >= 2 and PLAYER_NAMES[string.lower(func.params[1])] then
							checkHandler(func)
						end
						cursor = func.last
					end
					cursor += 1
				end
			end
		end
	end

	Hidden.check(script, source, context, report)
	Bugs.check(script, source, context, report, insertAfter)
	if context then
		Links.check(script, context, module, report)
	end

	-- Old features and the 2027 changes --------------------------------------------------------

	for index, token in tokens do
		local value, previous = code(index), code(index - 1)
		if value == "GetChatForUserAsync" and previous == ":" then
			report("blank-filter", token.line, nil, { { first = token.first, last = token.last, text = "GetNonChatStringForUserAsync", line = token.line, old = token.value } })
		elseif token.kind == "string" and token.value == "Motor6D" and previous == "(" and JOINT_SEARCHES[code(index - 2) or ""] then
			report("feb-2027", token.line)
		elseif (value == "C0" or value == "C1") and previous == "." and code(index + 1) == "=" and (AVATAR_JOINTS[code(index - 2) or ""] or AVATAR_JOINTS[script.nameEnding(index - 2) or ""]) then
			report("feb-2027", token.line)
		elseif value == "Chat" and previous == ":" and code(index + 1) == "(" then
			report("old-chat-call", token.line)
		elseif token.kind == "string" and token.value == "ChatMakeSystemMessage" and previous == "(" and code(index - 2) == "SetCore" then
			report("old-chat-call", token.line)
		elseif value == "SendAsync" and previous == ":" then
			report("may-2027", token.line, { todo = Rules.laterTodo.SendAsync })
		elseif (value == "Chatted" or value == "OnIncomingMessage" or value == "PrefixText") and previous == "." then
			report("may-2027", token.line, { todo = Rules.laterTodo[value :: string] })
		end
	end
	local function checkMessageReads(func, name: string)
		for index = func.first, func.last do
			local field = code(index + 2)
			if code(index) == name and code(index - 1) ~= "." and code(index + 1) == "." and (field == "Text" or field == "Translation") then
				report("may-2027", tokens[index].line, { todo = Rules.laterTodo[field :: string] })
			end
		end
	end
	for _, event in MESSAGE_HOOKS do
		handlersOf(event, function(func)
			if func.params[1] then
				checkMessageReads(func, func.params[1])
			end
		end)
	end
	for _, func in script.functions do
		for index, kind in func.types do
			if kind == "TextChatMessage" then
				checkMessageReads(func, func.params[index])
			end
		end
	end

	table.sort(findings, function(a, b)
		if a.line ~= b.line then
			return (a.line or 0) < (b.line or 0)
		end
		return a.rule < b.rule
	end)
	return findings
end

return Checker
