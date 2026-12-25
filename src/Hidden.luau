--!optimize 2
-- Finds code that someone may have hidden on purpose, such as a back door in a free model.

local Follow = require("./Follow")

local Hidden = {}

local MANY_CODES = 40
local LONG_GAP, TALL_GAP = 120, 80
local LONG_TEXT = 800
local BIG_NUMBER = 1000
local LOADERS = { LoadAsset = true, LoadAssetVersion = true, GetObjects = true, LoadAssetAsync = true }

function Hidden.check(script, source: string, context, report: (string, number) -> ())
	local tokens, code, isName, endOf = script.tokens, script.code, script.isName, script.endOf

	-- Names that hold an asset number, a list of them, or "require" itself.
	local numbers, lists, requires = {}, {}, { require = true }
	local function isNumberValue(first: number, last: number): boolean
		local found = false
		for index = first, last do
			local token = tokens[index]
			if token.kind == "number" then
				found = found or (tonumber(token.value) or 0) >= BIG_NUMBER
			elseif token.value == "tonumber" or token.value == "GetAttribute" then
				return true
			elseif token.value == "script" or token.value == "." or token.value == ":" then
				continue
			elseif token.kind ~= "symbol" then
				return false
			end
		end
		return found
	end
	for index = 1, #tokens do
		if code(index) == "=" and isName(index - 1) then
			local name = code(index - 1) :: string
			local range = script.values(index + 1, #tokens)[1]
			if range then
				if code(range.first) == "require" and range.first == range.last then
					requires[name] = true
				elseif code(range.first) == "{" then
					if range.last > range.first + 1 and isNumberValue(range.first + 1, range.last - 1) then
						lists[name] = true
					end
				elseif isNumberValue(range.first, range.last) then
					numbers[name] = true
				end
			end
		end
	end

	-- Is this what "require" would need to load something from outside the game?
	local function isAssetNumber(first: number, last: number): boolean
		while code(first) == "(" and endOf(first) == last do
			first, last = first + 1, last - 1
		end
		local index = first
		while index <= last do
			local token, value = tokens[index], code(index)
			if token.kind == "number" or value == "tonumber" or value == "GetAttribute" then
				return true
			elseif value == "(" or value == "[" then
				index = endOf(index)
			end
			index += 1
		end
		if isName(last) then
			local name = code(last) :: string
			return numbers[name] == true or (name == "Value" and context ~= nil and context.numbers[code(last - 2) or ""] == true)
		end
		if code(last) == ")" and script.opens[last] and isName(script.opens[last] - 1) and script.opens[last] > first then
			-- require(join(parts)), where "join" ends with: return tonumber(...)
			local records, exact = Follow.candidates(script.callAt(script.opens[last] - 1), script.file, context)
			return exact and records[1] ~= nil and records[1].own.number == true
		end
		return isName(first) and code(first + 1) == "[" and lists[code(first) :: string] == true
	end

	-- Roblox's own way to run a script in parallel is to copy it into Actors.
	local runsParallel = false
	for index = 1, #tokens do
		runsParallel = runsParallel or code(index) == "GetActor"
	end

	local lookalikes, lookalikeCount = {}, 0
	local run, runStart, usesChar = 0, 0, false
	local lineStart, functionsOnLine = 1, 0
	for index, token in tokens do
		local value, previous = code(index), code(index - 1)

		if isName(index) then
			local name = value :: string
			if requires[name] and code(index + 1) == "(" and previous ~= "." and previous ~= ":" and previous ~= "function" then
				local range = script.values(index + 2, endOf(index + 1) - 1)[1]
				if range and isAssetNumber(range.first, range.last) then
					report("hidden-code", token.line)
				end
			elseif requires[name] and previous == "(" and code(index + 1) == "," then
				-- pcall(require, 123)
				local range = script.values(index + 2, #tokens)[1]
				if range and isAssetNumber(range.first, range.last) then
					report("hidden-code", token.line)
				end
			elseif name == "loadstring" or ((name == "getfenv" or name == "setfenv") and previous ~= ".") then
				report("hidden-code", token.line)
			elseif LOADERS[name] and previous == ":" and code(index + 1) == "(" then
				report("hidden-code", token.line)
			elseif name == "Clone" and previous == ":" and code(index - 2) == "script" and code(index - 3) ~= "." and not runsParallel then
				report("self-copy", token.line)
			elseif (name == "PostAsync" or name == "RequestAsync") and previous == ":" then
				report("sends-data", token.line)
			elseif name == "reverse" and code(index + 1) == "(" then
				local before = tokens[index - 2]
				local text = if previous == ":" and before and before.value == ")" then tokens[index - 3] elseif previous == "." then tokens[index + 2] else nil
				if text and text.kind == "string" then
					report("scrambled-code", token.line)
				end
			elseif name == "char" and previous == "." then
				usesChar = true
				if code(index + 1) == "(" then
					local count = 0
					for inner = index + 2, endOf(index + 1) do
						count += if tokens[inner].kind == "number" then 1 else 0
					end
					if count >= MANY_CODES then
						report("scrambled-code", token.line)
					end
				end
			end
			-- Tools that scramble code use names like IlIlIIl or _0x3fa2.
			if #name >= 6 and not lookalikes[name] and (string.find(name, "^[Il1]+$") or string.find(name, "^_0x%x+$")) then
				lookalikes[name] = true
				lookalikeCount += 1
				if lookalikeCount == 6 then
					report("scrambled-code", token.line)
				end
			end
		elseif token.kind == "string" and #token.value >= MANY_CODES * 2 then
			local _, decimal = string.gsub(token.value, "\\%d", "")
			local _, hex = string.gsub(token.value, "\\x", "")
			if decimal + hex >= MANY_CODES or (#token.value >= LONG_TEXT and string.find(token.value, "^[%w%+/=_%-\\]+$")) then
				report("scrambled-code", token.line)
			end
		end

		-- A long list of numbers from 0 to 255 is often hidden text.
		local number = if token.kind == "number" then tonumber(token.value) else nil
		if number and number <= 255 and number % 1 == 0 then
			run += 1
			runStart = if run == 1 then token.line else runStart
		elseif value ~= "," then
			run = 0
		end
		if run == MANY_CODES then
			lists["\0codes"] = true
			numbers["\0line" .. runStart] = true
		end

		-- A whole program squeezed onto one line.
		if index > 1 and tokens[index - 1].line ~= token.line then
			lineStart, functionsOnLine = index, 0
		end
		functionsOnLine += if value == "function" then 1 else 0
		if index - lineStart == 2500 and functionsOnLine >= 15 then
			report("scrambled-code", token.line)
		end

		-- Code pushed a long way to the right or down.
		local gap, position = 0, token.first - 1
		while position > 0 do
			local byte = string.byte(source, position)
			if byte ~= 32 and byte ~= 9 then
				break
			end
			gap += if byte == 9 then 4 else 1
			position -= 1
		end
		local before = tokens[index - 1]
		if gap >= LONG_GAP then
			report("off-screen-code", token.line)
		elseif before and token.line - before.line >= TALL_GAP and not string.find(string.sub(source, before.last + 1, token.first - 1), "%S") then
			report("off-screen-code", token.line)
		end
	end
	if usesChar and lists["\0codes"] then
		for name in numbers do
			local line = string.match(name, "^%zline(%d+)$")
			if line then
				report("scrambled-code", tonumber(line) :: number)
			end
		end
	end
end

return Hidden
