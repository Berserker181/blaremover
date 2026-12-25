--!optimize 2
-- Finds mistakes between scripts: calling a function that isn't there, modules stuck waiting for each
-- other, and remotes that nobody listens to. It stays quiet whenever a module is too clever to be sure.

local Analysis = require("./Analysis")
local Follow = require("./Follow")

local Links = {}

-- Second values that may really be another player, so sending a player is fine.
local MAYBE_PLAYER = { "player", "plr", "target", "other", "victim", "who", "from", "to", "friend", "user", "opponent", "partner" }

-- The names inside "{ start = f, stop = g }".
local function keysOf(script, open: number, defs)
	local index, last = open + 1, script.endOf(open)
	while index < last do
		if script.code(index + 1) == "=" and script.isName(index) then
			local func = script.functionAt[index + 2]
			defs[script.code(index)] = if func then { method = false, params = func.params } else {}
		end
		local ranges = script.values(if script.code(index + 1) == "=" then index + 2 else index, last - 1)
		index = if ranges[1] then math.max(ranges[1].last + 1, index + 1) else index + 1
		if script.code(index) == "," or script.code(index) == ";" then
			index += 1
		end
	end
end

-- What a module gives to the scripts that require it. `open` means we can't be sure of the whole list.
local function describe(script)
	local tokens, code, isName = script.tokens, script.code, script.isName
	local info = { count = 1, open = true, defs = {}, loads = script.loads, file = script.file }
	local at = script.returnAt
	if not at then
		return info
	end
	if code(at + 1) == "{" and script.endOf(at + 1) >= #tokens - 1 then
		info.open = false
		keysOf(script, at + 1, info.defs)
		return info
	end
	local name = code(at + 1)
	if not isName(at + 1) or at + 1 < #tokens and code(at + 2) ~= ";" then
		return info
	end
	info.open = false
	local made = 0
	for index = 1, #tokens do
		if code(index) == name and code(index - 1) ~= "." and code(index - 1) ~= ":" then
			local after = code(index + 1)
			if after == "=" then
				made += 1
				if code(index + 2) == "{" and script.values(index + 2, #tokens)[1].last == script.endOf(index + 2) then
					keysOf(script, index + 2, info.defs)
				else
					info.open = true
				end
			elseif after == "[" then
				local close = script.endOf(index + 1)
				if code(close + 1) == "=" then
					if tokens[index + 2] and tokens[index + 2].kind == "string" and close == index + 3 then
						info.defs[tokens[index + 2].value] = {}
					else
						info.open = true
					end
				end
			elseif (after == "." or after == ":") and code(index - 1) == "function" then
				local func = script.functionAt[index - 1]
				if func and (code(index + 3) == "(" or code(index + 3) == "<") then
					info.defs[code(index + 2)] = { method = func.method, params = func.params }
				end
			elseif after == "." and code(index + 3) == "=" then
				local func = script.functionAt[index + 4]
				info.defs[code(index + 2)] = if func then { method = false, params = func.params } else {}
			elseif (code(index - 1) == "(" or code(index - 1) == ",") and (after == ")" or after == ",") then
				-- Another function gets the whole module and may add to it. "setmetatable(object, Class)" doesn't.
				local isClass = code(index - 1) == "," and after == ")"
				local open = index - 1
				while open > 0 and code(open) ~= "(" do
					open = if script.opens[open] then script.opens[open] - 1 else open - 1
				end
				if not (isClass and code(open - 1) == "setmetatable") then
					info.open = true
				end
			end
		end
	end
	info.open = info.open or made ~= 1
	return info
end

local function firesAt(script, index: number): string?
	local value = script.code(index)
	return if (value == "FireServer" or value == "InvokeServer") and script.code(index - 1) == ":" then script.nameEnding(index - 2) else nil
end

function Links.collect(script, context, module: string?)
	local links = context.links
	local tokens, code, isName = script.tokens, script.code, script.isName
	if module then
		local known = links.modules[module]
		if known then
			known.count += 1
		else
			links.modules[module] = describe(script)
		end
	end
	local fired, mentioned = {}, {}
	-- A script that only makes the remotes knows all their names, but doesn't listen to them.
	local onlyMakes = false
	for _, token in tokens do
		onlyMakes = onlyMakes or (token.kind == "string" and (token.value == "RemoteEvent" or token.value == "RemoteFunction" or token.value == "UnreliableRemoteEvent"))
	end
	onlyMakes = onlyMakes and not script.file.hearsPlayers and script.mentions.Instance == true
	for index = 1, #tokens do
		local token, value = tokens[index], code(index)
		if token.kind ~= "symbol" and #token.value > 2 and not (onlyMakes and token.kind == "string") then
			mentioned[token.value] = true
		end
		local name = firesAt(script, index)
		if name then
			fired[name] = true
		elseif (value == "OnServerEvent" or value == "OnServerInvoke") and code(index - 1) == "." then
			local remote = script.nameEnding(index - 2)
			-- for name, handler in handlers do folder[name].OnServerEvent:Connect(handler) end
			local open = script.opens[index - 2]
			local holder = if open and isName(open + 1) and script.endOf(open) == open + 2 then script.loopTable[code(open + 1) :: string] else nil
			local all = 0
			for _, func in if holder then script.functions else {} do
				if func.owner == holder and func.name then
					links.heard[func.name] = { params = func.params, call = nil, file = script.file }
					all += 1
				end
			end
			for _, at in if holder then script.refs[holder] or {} else {} do
				if code(at - 3) == "=" and isName(at - 4) then
					links.heard[code(at - 4)] = { params = {}, call = script.callAt(at), file = script.file }
					all += 1
				end
			end
			if all > 0 then
				continue
			end
			local isBare = isName(index - 2) and code(index - 3) ~= "." and code(index - 3) ~= ":"
			if not remote or (isBare and not script.paths[code(index - 2) :: string]) then
				links.hearsAny = true -- Someone listens to remotes we can't name, so don't guess.
			else
				local at = if code(index + 1) == ":" then index + 4 else index + 2
				local func = script.functionAt[at] or script.functionNamed[code(at) or ""]
				local isElsewhere = not func and isName(at) and code(at + 1) == "." and isName(at + 2) and code(at + 3) ~= "("
				links.heard[remote] = { params = if func then func.params else {}, call = if isElsewhere then script.callAt(at + 2) else nil, file = script.file }
			end
		elseif script.aliases[value or ""] and code(index + 1) == "." and (code(index + 3) == "=" or code(index - 1) == "function") then
			local patched = script.aliases[value :: string]
			links.patched[patched] = links.patched[patched] or {}
			links.patched[patched][code(index + 2)] = true
		end
	end
	for name in mentioned do
		if not fired[name] then
			links.mentioned[name] = true
		end
	end
end

-- How many letters differ, to suggest the name that was probably meant.
local function difference(a: string, b: string): number
	local row = {}
	row[0] = 0
	for j = 1, #b do
		row[j] = j
	end
	for i = 1, #a do
		local corner = row[0]
		row[0] = i
		for j = 1, #b do
			local cost = if string.byte(a, i) == string.byte(b, j) then 0 else 1
			corner, row[j] = row[j], math.min(row[j] + 1, row[j - 1] + 1, corner + cost)
		end
	end
	return row[#b]
end
local function closest(name: string, defs: { [string]: any }): string?
	local best: string?, bestScore = nil, math.max(3, #name // 2) + 1
	for other in defs do
		local score = difference(string.lower(name), string.lower(other))
		if score < bestScore or (score == bestScore and other < (best or "")) then
			best, bestScore = other, score
		end
	end
	return best
end

-- The shortest circle of modules that starts and ends at this one.
local function circle(start: string, modules): { string }?
	local cameFrom: { [string]: string } = {}
	local queue, position = { start }, 1
	while queue[position] and position < 5000 do
		local current = queue[position]
		position += 1
		for name in modules[current].loads do
			if name == start then
				local path = { start }
				local at: string? = current
				while at do
					table.insert(path, 1, at)
					at = if at == start then nil else cameFrom[at]
				end
				return path
			end
			if modules[name] and modules[name].count == 1 and not cameFrom[name] then
				cameFrom[name] = current
				table.insert(queue, name)
			end
		end
	end
	return nil
end

function Links.check(script, context, module: string?, report)
	local links = context.links
	local tokens, code, isName = script.tokens, script.code, script.isName

	local own = if module then links.modules[module] else nil
	if module and own and own.count == 1 then
		local path = circle(module, links.modules)
		local isFirst = path ~= nil
		for _, name in path or {} do
			isFirst = isFirst and module <= name -- Report each circle once.
		end
		if path and isFirst then
			local trail = {}
			for index, name in path do
				local nextName = path[index + 1]
				local info = links.modules[name]
				table.insert(trail, { file = info.file, line = info.loads[nextName or path[2]] })
			end
			report("load-loop", trail[1].line, nil, nil, trail)
		end
	end

	for index = 1, #tokens do
		local name = code(index)
		local module_ = if isName(index) then script.aliases[name :: string] else nil
		local separator = code(index + 1)
		if module_ and (separator == "." or separator == ":") and code(index - 1) ~= "." and code(index - 1) ~= ":" and code(index - 1) ~= "function" and isName(index + 2) and code(index + 3) == "(" then
			local info = links.modules[module_]
			local called = code(index + 2) :: string
			local def = if info then info.defs[called] else nil
			if info and info.count == 1 and not info.open and not def and not (links.patched[module_] and links.patched[module_][called]) then
				local meant = closest(called, info.defs)
				report("missing-function", tokens[index].line, {
					why = `{module_} has no function called "{called}", so this line stops the script with an error.`,
					todo = if meant then `Did you mean "{meant}"? If not, add "{called}" to {module_}.` else nil,
				})
			elseif info and info.count == 1 and def and def.params then
				local given = script.values(index + 4, script.endOf(index + 3) - 1)
				local first = given[1]
				local isRest = #given > 0 and code(given[#given].last) == "..."
				local shifted = false
				if def.method and separator == "." then
					local passesObject = first and first.first == first.last and (code(first.first) == name or code(first.first) == "self" or string.lower(tokens[first.first].value) == string.lower(module_))
					shifted = #def.params > 0 and #given <= #def.params and not passesObject
				elseif not def.method and separator == ":" then
					local owner = string.lower(def.params[1] or "self")
					shifted = owner ~= "self" and owner ~= "_" and owner ~= "class" and owner ~= "this" and def.params[1] ~= "..." and #given >= #def.params
				end
				if shifted and not isRest then
					local right = if separator == "." then ":" else "."
					local token = tokens[index + 1]
					report("wrong-call", tokens[index].line, {
						todo = `Write {name}{right}{called}(...) instead of {name}{separator}{called}(...).`,
					}, { { first = token.first, last = token.last, text = right, line = token.line, old = separator } })
				end
			end
		end

		-- "profile.Release()" where the only functions called Release belong to objects: function Profile:Release()
		if separator == "." and isName(index) and code(index - 1) ~= "." and code(index - 1) ~= ":" and isName(index + 2) and code(index + 3) == "(" and code(index - 1) ~= "function" and not module_ then
			local records = context.byName[code(index + 2)] or {}
			local isClass, params = false, 0
			for _, record in records do
				isClass = isClass or string.lower(record.owner or "") == string.lower(name :: string)
				params = math.max(params, #record.params)
			end
			for _, record in records do
				isClass = isClass and record.method and record.owner ~= name
			end
			local given = script.values(index + 4, script.endOf(index + 3) - 1)
			local first = given[1]
			if isClass and #given <= params and not (first and (code(first.last) == name or code(given[#given].last) == "...")) then
				local token = tokens[index + 1]
				report("wrong-call", tokens[index].line, {
					todo = `Write {name}:{code(index + 2)}(...) instead of {name}.{code(index + 2)}(...).`,
				}, { { first = token.first, last = token.last, text = ":", line = token.line, old = "." } })
			end
		end
		-- "self.wallet.Add(5)" where Wallet:Add needs the object before the dot.
		local like = if separator == "." and isName(index) and code(index - 1) == "." and isName(index + 2) and code(index + 3) == "(" then context.lowerNames[string.lower(name :: string)] else nil
		local class = if like then links.modules[like] else nil
		local method = if class and class.count == 1 and like ~= module then class.defs[code(index + 2)] else nil
		if method and method.method then
			local given = script.values(index + 4, script.endOf(index + 3) - 1)
			local first = given[1]
			local passesObject = first and (code(first.last) == name or code(first.first) == "self" and first.first == first.last)
			if #given <= #method.params and not passesObject and not (first and code(given[#given].last) == "...") then
				local token = tokens[index + 1]
				report("wrong-call", tokens[index].line, {
					todo = `Write {name}:{code(index + 2)}(...) instead of {name}.{code(index + 2)}(...).`,
				}, { { first = token.first, last = token.last, text = ":", line = token.line, old = "." } })
			end
		end

		local remote = firesAt(script, index)
		if remote then
			local isBare = isName(index - 2) and code(index - 3) ~= "." and code(index - 3) ~= ":"
			local isKnown = not isBare or script.paths[code(index - 2) :: string] ~= nil
			local listener = links.heard[remote]
			local params = if listener then listener.params else nil
			if listener and listener.call then
				local records, exact = Follow.candidates(listener.call, listener.file, context)
				params = if exact and #records == 1 then records[1].params else params
			end
			if isKnown and not params and not links.hearsAny and not links.mentioned[remote] then
				report("unheard-remote", tokens[index].line)
			elseif params and params[2] and params[1] ~= "..." and params[2] ~= "..." and not Analysis.hasWord(params[2], MAYBE_PLAYER) then
				local first = script.values(index + 2, script.endOf(index + 1) - 1)[1]
				local range = if first and first.first == first.last then script.assigned[code(first.first) or ""] else nil
				if first and (code(first.last) == "LocalPlayer" or (range and code(range.last) == "LocalPlayer")) then
					report("player-sent-twice", tokens[index].line, { todo = `Leave the player out: start with "{params[2]}", because Roblox adds the player for you.` })
				end
			end
		end
	end
end

return Links
