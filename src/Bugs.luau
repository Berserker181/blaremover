--!optimize 2
-- Finds serious bugs: lost progress, frozen games, and loops that pile up.

local Analysis = require("./Analysis")
local Follow = require("./Follow")

local Bugs = {}

local STORE_MAKERS = { GetDataStore = true, GetOrderedDataStore = true, GetGlobalDataStore = true }
-- true means the call saves, false means it loads.
local STORE_CALLS = { GetAsync = false, GetSortedAsync = false, SetAsync = true, UpdateAsync = true, IncrementAsync = true, RemoveAsync = true }
local FRAME_EVENTS = Analysis.FRAME_EVENTS
local REPEATING_EVENTS = { CharacterAdded = true, PlayerAdded = true, Touched = true, CharacterAppearanceLoaded = true }

function Bugs.check(script, source: string, context, report: (string, number, any?, any?, any?) -> (), insertAfter: (number, string) -> any)
	local tokens, code, isName, endOf = script.tokens, script.code, script.isName, script.endOf
	local chainStart, startsStatement = script.chainStart, script.startsStatement
	local file = script.file
	local function enclosing(index: number): any
		local best = nil
		for _, func in script.functions do
			if index >= func.first and index <= func.last and (not best or func.first > best.first) then
				best = func
			end
		end
		return best
	end

	-- Saving and loading -----------------------------------------------------------------------

	local stores: { [string]: boolean } = {}
	for index = 1, #tokens do
		if code(index) == "=" and isName(index - 1) then
			local range = script.values(index + 1, #tokens)[1]
			for inner = if range then range.first else 1, if range then range.last else 0 do
				if script.functionAt[inner] then
					break
				elseif STORE_MAKERS[code(inner) or ""] then
					stores[code(index - 1) :: string] = true
				end
			end
		end
	end
	local function isGuarded(index: number): boolean
		for _, func in script.functions do
			if index >= func.first and index <= func.last then
				if script.guarded[func] or (context and Follow.isProtected(func.record, context)) then
					return true
				end
			end
		end
		return false
	end
	-- A save that stands alone can be wrapped. If its result is used, the owner must decide what to do.
	local function saveFix(index: number): any
		local first, last = chainStart(index - 2), endOf(index + 1)
		local after = tokens[last + 1]
		if not startsStatement(first) or (after and after.kind == "symbol" and after.value ~= ";" and after.value ~= "(" and after.value ~= ")") then
			return nil
		end
		for inner = first, last do
			if code(inner) == "..." then
				return nil
			end
		end
		local text = string.sub(source, tokens[first].first, tokens[last].last)
		return { {
			first = tokens[first].first, last = tokens[last].last, line = tokens[first].line, old = text,
			text = `do local saved, problem = pcall(function() {text} end) if not saved then warn("Saving failed: " .. tostring(problem)) end end`,
		} }
	end
	-- "local ok, data = pcall(...)" where ok is never looked at again.
	local function loadErrorIgnored(index: number)
		for back = index, 1, -1 do
			if (code(back) == "pcall" or code(back) == "xpcall") and code(back + 1) == "(" then
				if endOf(back + 1) < index then
					return
				end
				if code(back - 1) == "=" and isName(back - 2) and code(back - 3) == "," and isName(back - 4) then
					local ok, scope = code(back - 4), enclosing(back)
					for inner = endOf(back + 1), if scope then scope.last else #tokens do
						if code(inner) == ok then
							return
						end
					end
					report("ignored-load-error", tokens[back].line)
				end
				return
			end
		end
	end

	local savesAt, leaves, closes = nil, context ~= nil and context.leaves, context ~= nil and context.closes
	for index = 1, #tokens do
		leaves = leaves or code(index) == "PlayerRemoving"
		closes = closes or code(index) == "BindToClose"
		local writes = if code(index - 1) == ":" or code(index - 1) == "." then STORE_CALLS[code(index) or ""] else nil
		if writes ~= nil then
			local isStore = isName(index - 2) and stores[code(index - 2) :: string]
			local open = if code(index - 2) == ")" then script.opens[index - 2] else nil
			isStore = isStore or (open ~= nil and STORE_MAKERS[code(open - 1) or ""])
			if code(index - 2) == "]" and script.opens[index - 2] then
				isStore = stores[code(script.opens[index - 2] - 1) or ""] -- stores[name]:GetAsync(key)
			end
			if isStore then
				if writes then
					savesAt = savesAt or index
				else
					loadErrorIgnored(index)
				end
				if code(index - 1) == ":" and code(index + 1) == "(" and not isGuarded(index) then
					report("unprotected-save", tokens[index].line, nil, if writes and isName(index - 2) then saveFix(index) else nil)
				end
			end
		end
	end
	-- "local _, data = Retry.run(Stores.read, ...)": the first result says whether loading worked.
	script.eachGiven(function(index: number, range, _, func)
		local first = chainStart(index)
		if code(first - 1) ~= "=" or not isName(first - 2) or code(first - 3) ~= "," or not isName(first - 4) or code(first - 5) ~= "local" then
			return
		end
		local call = script.callAt(index)
		local catches = call.name == "pcall" or call.name == "xpcall" or Follow.callHas(call, "guards", file, context, true)
		if not catches or not (if func then Follow.has(func.record, "loads", context, true) else Follow.callHas(script.callAt(range.last), "loads", file, context, true)) then
			return
		end
		local ok, scope = code(first - 4), enclosing(index)
		for inner = endOf(index + 1), if scope then scope.last else #tokens do
			if code(inner) == ok and ok ~= "_" then
				return
			end
		end
		report("ignored-load-error", tokens[index].line)
	end)
	-- "Store.write(...)" without protection, while others call it through pcall because it can fail.
	for index = 1, if context then #tokens else 0 do
		if isName(index) and code(index + 1) == "(" and code(index - 1) ~= "function" then
			local records, exact = Follow.candidates(script.callAt(index), file, context)
			local raw = if exact and #records == 1 then records[1] else nil
			if raw and raw.rawLine and not isGuarded(index) and Follow.isProtected(raw, context) then
				report("unprotected-save", tokens[index].line, nil, nil, { { file = file, line = tokens[index].line }, { file = raw.file, line = raw.rawLine } })
			end
		end
	end
	if savesAt and leaves and not closes then
		report("no-shutdown-save", tokens[savesAt].line)
	end

	-- Loops --------------------------------------------------------------------------------------

	local function neverPauses(start: number): boolean
		local index, last = start + 1, endOf(start)
		while index < last do
			local value, func = code(index), script.functionAt[index]
			if func and not script.runsInPlace(func) then
				index = func.last
			elseif value == "]" and code(index + 1) == "(" then
				return false -- states[state]() may wait for as long as it wants.
			elseif not func and isName(index) then
				if value == "break" or value == "return" or value == "error" or script.isPause(index) then
					return false
				end
				if code(index + 1) == "(" and script.assigned[value :: string] and not script.functionNamed[value :: string] and code(index - 1) ~= "." and code(index - 1) ~= ":" then
					return false -- A function kept in a variable.
				elseif code(index + 1) == "(" or script.functionNamed[value :: string] then
					local call = script.callAt(index)
					if Follow.callHas(call, "waits", script.file, context) then
						return false
					end
					-- We can't see inside a required module that wasn't read, so don't guess.
					local receiver = if code(index - 1) == "." or code(index - 1) == ":" then code(index - 2) else value
					local known = context and context.byName[value :: string]
					if script.aliases[receiver or ""] and not known then
						return false
					end
				end
			end
			index += 1
		end
		return true
	end
	for index = 1, #tokens do
		local value = code(index)
		if value == "while" and (code(index + 1) == "true" or (tokens[index + 1] and tokens[index + 1].kind == "number")) and code(index + 2) == "do" then
			if neverPauses(index + 2) then
				report("freezing-loop", tokens[index].line, nil, { insertAfter(index + 2, " task.wait()") })
			end
		elseif value == "repeat" and isName(index) and code(index - 1) ~= "." then
			local last = endOf(index)
			if code(last) == "until" and (code(last + 1) == "false" or code(last + 1) == "nil") and code(last + 2) ~= "or" and neverPauses(index) then
				report("freezing-loop", tokens[index].line, nil, { insertAfter(index, " task.wait()") })
			end
		elseif FRAME_EVENTS[value or ""] and code(index - 1) == "." and code(index + 1) == ":" and code(index + 2) == "Connect" and startsStatement(chainStart(index)) then
			-- Nobody keeps this connection, so it can never be stopped.
			for _, func in script.functions do
				if index >= func.first and index <= func.last then
					local starts = REPEATING_EVENTS[code(func.start - 4) or ""] and code(func.start - 1) == "("
					for at = 1, if func.name and not starts then #tokens else 0 do
						starts = starts or (code(at) == func.name and code(at - 1) == "(" and code(at + 1) == ")" and REPEATING_EVENTS[code(at - 4) or ""])
					end
					if starts then
						report("stacking-loop", tokens[index].line)
					end
				end
			end
		elseif REPEATING_EVENTS[value or ""] and code(index - 1) == "." and code(index + 1) == ":" and code(index + 3) == "(" and (code(index + 2) == "Connect" or code(index + 2) == "connect") then
			-- The loop may start in a function that this event calls, here or in another script.
			local given = index + 4
			local func = script.functionAt[given] or script.functionNamed[code(given) or ""]
			local ways = {}
			if func then
				for _, call in func.record.calls do
					table.insert(ways, call)
				end
			elseif isName(given) and code(given + 1) == "." and isName(given + 2) and code(given + 3) == ")" then
				local call = table.clone(script.callAt(given + 2))
				call.colon = false
				table.insert(ways, call)
			end
			for _, call in ways do
				local records, exact = Follow.candidates(call, file, context)
				local way = if exact and #records == 1 then Follow.wayTo(records[1], "stackLine", context) else nil
				if way and (#way > 1 or way[1].file ~= file and way[1].file.module ~= file.module) then
					table.insert(way, 1, { file = file, line = call.line })
					report("stacking-loop", call.line, nil, nil, way)
				elseif way and #way == 1 and func then
					report("stacking-loop", way[1].line)
				end
			end
		end
	end

	-- Client and server mix-ups ---------------------------------------------------------------------

	local localPlayers, localStats = { LocalPlayer = true }, {}
	local function mentions(first: number, last: number, names: { [string]: boolean }): boolean
		for index = first, last do
			if names[code(index) or ""] then
				return true
			end
		end
		return false
	end
	local LEADERSTATS = { leaderstats = true }
	-- Is this the player's own stat, as seen on their device: stats.Coins
	local function isLocalStat(first: number, last: number): boolean
		return code(last) ~= "Value" and last > first and (localStats[code(first) or ""] == true or (mentions(first, last, localPlayers) and mentions(first, last, LEADERSTATS)))
	end
	for index, token in tokens do
		local value = code(index)
		if value == "=" or value == "+=" or value == "-=" then
			local range = script.values(index + 1, #tokens)[1]
			if value == "=" and isName(index - 1) and code(index - 2) ~= "." and range then
				local name = code(index - 1) :: string
				if code(range.last) == "LocalPlayer" then
					localPlayers[name] = true
				elseif range.last - range.first < 16 and mentions(range.first, range.last, localPlayers) then
					local isStats = false
					for inner = range.first, range.last do
						isStats = isStats or tokens[inner].value == "leaderstats"
					end
					localStats[name] = if isStats and code(range.last) ~= "Value" then true else nil
				end
			elseif code(index - 1) == "Value" and code(index - 2) == "." then
				local first = chainStart(index - 1)
				if localStats[code(first) or ""] or (mentions(first, index, localPlayers) and mentions(first, index, LEADERSTATS)) then
					report("client-stats", token.line)
				end
			end
		elseif value == "(" and script.mentions.LocalPlayer and isName(index - 1) and code(index - 2) ~= "function" and code(index + 1) ~= ")" then
			for argument, range in script.values(index + 1, endOf(index) - 1) do
				if range.last - range.first < 8 and isLocalStat(range.first, range.last) then
					local call = script.callAt(index - 1)
					local need, trail = Follow.reaches(call, argument, "value", file, context)
					if need and trail then
						table.insert(trail, 1, { file = file, line = token.line })
						report("client-stats", token.line, nil, nil, trail)
					end
				end
			end
		elseif value == "InvokeClient" and code(index - 1) == ":" and code(index + 1) == "(" then
			report("invoke-client", token.line)
		elseif value == "PromptProductPurchaseFinished" and code(index + 1) == ":" and code(index + 3) == "(" then
			local func = script.functionAt[index + 4] or script.functionNamed[code(index + 4) or ""]
			for inner = if func then func.first else 1, if func then func.last else 0 do
				if isName(inner) and (Analysis.isMoney(code(inner) :: string) or code(inner) == "Clone") then
					report("wrong-receipt", token.line)
					break
				end
			end
		end
	end
end

return Bugs
