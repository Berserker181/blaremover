--!optimize 2
-- Reads one script: what each function does, and where the values it is given end up.
-- Follow.luau connects these facts between functions and scripts.

local Tokenizer = require("./Tokenizer")
local Follow = require("./Follow")

local Analysis = {}

type Call = Follow.Call
type Record = Follow.Record
type File = Follow.File
type Context = Follow.Context
type Step = Follow.Step
type Set = { [string]: boolean }
export type Func = { name: string?, owner: string?, method: boolean, params: { string }, types: { string }, first: number, last: number, line: number, literal: boolean, start: number, record: Record }

local TEXT_WORDS = { "text", "message", "msg", "name", "note", "title", "caption", "comment", "bio", "description", "plate", "slogan", "motto", "blurb", "tagline", "headline", "greeting" }
local LIMIT_WORDS = { "cooldown", "ratelimit", "rate_limit", "debounce", "throttle", "islimited", "canpost" }
local CHECK_WORDS = { "valid", "check", "verify", "allow", "clamp", "find", "schema", "owns", "owner" }
local MONEY_WORDS = { "leaderstats", "coin", "cash", "money", "gem", "gold", "diamond", "points", "score", "credits", "currency", "balance", "wins", "kills" }
local WALLET_WORDS = { "wallet", "purse", "bank", "economy" }
local CLOCKS = { clock = true, tick = true, time = true, GetServerTimeNow = true }
local PAUSES = { wait = true, Wait = true, WaitForChild = true, yield = true, InvokeServer = true, InvokeClient = true }
-- Functions whose result is still the player's own text or number.
local KEEPS_TEXT = { tostring = true, format = true, select = true, unpack = true, pack = true, sub = true, gsub = true, upper = true, lower = true, concat = true, pcall = true, split = true, match = true, remove = true, clone = true, pairs = true, ipairs = true, setmetatable = true }
local KEEPS_AMOUNT = { tonumber = true, floor = true, round = true, ceil = true, abs = true, max = true, min = true, select = true, unpack = true, pack = true, setmetatable = true }
-- "request:Get("amount")" gives one part of the request.
local GIVES_PART = { Get = true, get = true, GetField = true, Field = true, field = true, Arg = true, arg = true, GetArg = true, Param = true, param = true, GetParam = true, Read = true, read = true, Require = true, Optional = true }
-- "Money.Add(player, amount)" says what it does even when its script can't be read.
local GIVES = { "^add", "^give", "^award", "^grant", "^increment", "^deposit", "^reward" }
local TAKES = { "^remove", "^take", "^subtract", "^spend", "^withdraw", "^decrement", "^deduct" }
local DELETES = { Destroy = true, ClearAllChildren = true, Remove = true }
-- Calls that show the code checks who an object belongs to.
local OWNER_CALLS = { IsDescendantOf = true, GetAttribute = true, IsAncestorOf = true }
local OWNER_WORDS = { "owner", "owns", "userid", "plot", "belong", "creator", "placedby", "builder", "team" }
-- Names that show a function makes sure an action is allowed. "paid" words only count inside a condition.
local PAID_WORDS = { "owns", "owned", "owner", "inventory", "valid", "check", "bought", "purchas", "unlock", "price", "cost", "allow", "admin", "gamepass", "permission", "free", "starter", "claimed", "level" }
local INSPECTS = { "check", "valid", "verify", "schema", "shape", "matches" }
-- world:Insert(entity, Doomed()) and CollectionService:AddTag(model, "Doomed") mark something for other scripts,
-- which look for the mark with world:Query(Doomed) or CollectionService:GetTagged("Doomed").
local MARKS = { insert = true, add = true, set = true, addtag = true, addcomponent = true, attach = true }
local LOOKS_FOR = { query = true, gettagged = true, view = true, each = true, all = true, getall = true }
local STRONG_PAID = { "own", "bought", "purchas", "unlock", "gamepass", "inventory" }
local PAYS = { "spend", "afford", "charge", "deduct" }
local ADMIN_WORDS = { "admin", "rank", "owner", "permission", "allow", "creator", "moderator", "staff", "group", "whitelist" }
local CLOSE_WORDS = { "magnitude", "raycast", "distance", "range", "near", "close", "overlap", "getparts", "spherecast", "blockcast", "shapecast", "valid", "check" }
-- Fields that every object has, so they say nothing about where a value came from.
local NOT_STORED = { Text = true, Value = true, Name = true, DisplayName = true, Parent = true, Health = true, Size = true, Position = true, CFrame = true, Visible = true, Color = true }
local SHARED = { _G = true, shared = true }
local NOT_DATA = { script = true, game = true, workspace = true, Enum = true, math = true, string = true, table = true, os = true, task = true, Color3 = true, UDim2 = true, UDim = true, Vector3 = true, Vector2 = true, CFrame = true, Instance = true, coroutine = true, utf8 = true, bit32 = true, debug = true }
-- What comes out of these was looked up. It isn't the player's own text any more.
local LOOKS_UP = { FindFirstChild = true, WaitForChild = true, FindFirstChildOfClass = true, FindFirstChildWhichIsA = true, FindFirstAncestor = true, GetAttribute = true, GetPlayerByUserId = true, IsA = true, HasTag = true, GetTagged = true, GetService = true, find = true, rawget = true }
-- Words that only sound like a check. "canBuy(player)" is believed until we can read what it does.
local WEAK_WORDS = { "valid", "check", "allow", "level", "free" }
local GETS_CHILD = { WaitForChild = true, FindFirstChild = true }
local STORE_CALLS = { GetAsync = true, SetAsync = true, UpdateAsync = true, IncrementAsync = true, RemoveAsync = true, GetSortedAsync = true }
local CONNECTS = { Connect = true, Once = true, connect = true, ConnectParallel = true }
local FRAME_EVENTS = { Heartbeat = true, Stepped = true, RenderStepped = true, PreSimulation = true, PostSimulation = true, PreRender = true, PreAnimation = true }
Analysis.FRAME_EVENTS = FRAME_EVENTS
local STARTS_STATEMENT = { ["do"] = true, ["then"] = true, ["else"] = true, [";"] = true }
local NEEDS_MORE = { ["="] = true, [","] = true, ["("] = true, ["return"] = true, ["and"] = true, ["or"] = true, ["{"] = true, ["not"] = true, ["["] = true }
-- Calls that hand over one named thing: folder:WaitForChild("Buy") and Remotes.Get("Buy").
local NAMES_CHILD = { "^get", "^find", "^wait", "remote", "event$" }
local OBJECT_FIELDS = { Name = true, DisplayName = true, UserId = true, ClassName = true }

local function set(words: { string }): { [string]: boolean }
	local result = {}
	for _, word in words do
		result[word] = true
	end
	return result
end
-- Words and symbols that must be followed by a value.
local BEFORE_VALUE = set({ "=", "(", ",", "{", "[", "+", "-", "*", "/", "//", "%", "^", "..", "==", "~=", "<", ">", "<=", ">=", "+=", "-=", "*=", "/=", "//=", "%=", "^=", "..=", "return", "and", "or", "not", "#" })
local NOT_OPERANDS = set({ "then", "else", "elseif", "and", "or", "not", "if", "return", "in", "do", "local", "function" })
local CONTINUES = set({ "then", "else", "elseif", "and", "or" })
local STATEMENT_EDGES = set({ "then", "do", ";", "end", "else", "=", ",", "local", "repeat", "return" })
local CLOSERS = { ["("] = ")", ["["] = "]", ["{"] = "}" }

-- The same names come up thousands of times in a big game, so remember the answers for the lists above.
local remembered: { [any]: { [string]: boolean } } = {}
for _, words in { TEXT_WORDS, LIMIT_WORDS, CHECK_WORDS, MONEY_WORDS, PAID_WORDS, PAYS, ADMIN_WORDS, CLOSE_WORDS, OWNER_WORDS, WEAK_WORDS } do
	remembered[words] = {}
end
local function findWord(name: string, words: { string }): boolean
	local lower = string.lower(name)
	for _, word in words do
		if string.find(lower, word, 1, true) then
			return true
		end
	end
	return false
end
local function hasWord(name: string, words: { string }): boolean
	local answers = remembered[words]
	if not answers then
		return findWord(name, words)
	end
	local answer = answers[name]
	if answer == nil then
		answer = findWord(name, words)
		answers[name] = answer
	end
	return answer
end
Analysis.hasWord = hasWord
Analysis.LIMIT_WORDS = LIMIT_WORDS
local COMMANDERS = { executor = true, speaker = true, caller = true, invoker = true, admin = true }
Analysis.PLAYER_NAMES = { player = true, plr = true, p = true, client = true, sender = true, user = true, ply = true, _ = true, _player = true }

function Analysis.isMoney(name: string): boolean
	return string.lower(name) == "xp" or hasWord(name, MONEY_WORDS)
end

Analysis.newContext = Follow.newContext

-- Leaves out the types in "local a: Type = value :: Type" and "for a: Type in", which say nothing about what
-- the code does. The types of a function's parameters stay, because they tell what a player can send.
local function withoutTypes(all: { Tokenizer.Token }): { Tokenizer.Token }
	local function symbol(index: number): string?
		local token = all[index]
		return if token and token.kind ~= "string" then token.value else nil
	end
	-- First token after the type that starts at `index`.
	local function typeEnd(index: number): number
		while all[index] do
			local value = symbol(index)
			if value == "|" or value == "&" then
				index += 1
				continue
			end
			local opener = if value == "typeof" then index + 1 else index
			if CLOSERS[symbol(opener) or ""] then
				local depth = 0
				repeat
					local inner = symbol(opener) or ""
					depth += if CLOSERS[inner] then 1 elseif inner == ")" or inner == "]" or inner == "}" then -1 else 0
					opener += 1
				until depth == 0 or not all[opener]
				index = opener
			elseif all[index].kind == "symbol" and value ~= "..." then
				return index
			else
				index += 1
				while symbol(index) == "." do
					index += 2
				end
			end
			if symbol(index) == "<" then
				local depth = 0
				repeat
					depth += if symbol(index) == "<" then 1 elseif symbol(index) == ">" then -1 else 0
					index += 1
				until depth == 0 or not all[index]
			end
			while symbol(index) == "?" do
				index += 1
			end
			local after = symbol(index)
			if after == "->" then
				index += 1
			elseif after ~= "|" and after ~= "&" then
				return index
			end
		end
		return index
	end
	local kept: { Tokenizer.Token } = table.create(#all)
	local index, declares = 1, false
	while all[index] do
		local token, value = all[index], symbol(index)
		if value == "::" or (declares and value == ":") then
			index = typeEnd(index + 1)
			continue
		elseif token.kind == "name" and (value == "local" or value == "for") then
			declares = symbol(index + 1) ~= "function"
		elseif declares and value ~= "," and (token.kind ~= "name" or value == "in" or (symbol(index - 1) ~= "local" and symbol(index - 1) ~= "for" and symbol(index - 1) ~= ",")) then
			declares = false
		end
		table.insert(kept, token)
		index += 1
	end
	return kept
end

function Analysis.analyze(source: string, module: string?, where: string?, target: any)
	local tokens = withoutTypes(Tokenizer.tokenize(source))
	local script: any = {}
	local file: File = { module = module, where = where, target = target, source = source, siblings = {}, cleans = {}, reduces = false, watches = false, requires = {}, extends = {}, listeners = {}, readers = {}, whole = nil, hearsPlayers = false, limited = false }
	script.tokens, script.file = tokens, file

	-- Strings are never treated as code, so asking for a value only matches names and symbols.
	local codes: { [number]: string } = table.create(#tokens)
	local names: { [number]: boolean } = table.create(#tokens)
	local mentions: Set = {}
	for index, token in tokens do
		if token.kind ~= "string" then
			codes[index] = token.value
		end
		if token.kind == "name" then
			names[index] = true
			mentions[token.value] = true
		end
	end
	local function code(index: number): string?
		return codes[index]
	end
	local function isName(index: number): boolean
		return names[index] == true
	end
	script.code, script.isName, script.mentions = code, isName, mentions

	-- Match every block and bracket with its end, in one pass.
	local ends: { [number]: number } = {}
	local opens: { [number]: number } = {}
	local inTable: { [number]: boolean } = {}
	local ownerAt: { [number]: string } = {}
	do
		local stack: { { index: number, kind: string, values: number, owner: string? } } = { { index = 0, kind = "file", values = 0 } }
		local function close(index: number, isRight: (string) -> boolean)
			-- Ignore an end that matches nothing, so broken code can't derail the rest.
			for depth = #stack, 2, -1 do
				if isRight(stack[depth].kind) then
					ends[stack[depth].index] = index
					opens[index] = stack[depth].index
					for _ = depth, #stack do
						table.remove(stack)
					end
					return
				end
			end
		end
		local valueIf: { [number]: boolean } = {}
		for index = 1, #tokens do
			local value, frame = code(index), stack[#stack]
			inTable[index] = frame.kind == "{"
			if frame.kind == "{" and frame.owner then
				ownerAt[index] = frame.owner
			end
			local previous = code(index - 1)
			if value == "(" or value == "[" or value == "{" then
				local owner = if value == "{" and previous == "=" and isName(index - 2) then code(index - 2) else nil
				table.insert(stack, { index = index, kind = value :: string, values = 0, owner = owner })
			elseif value == ")" or value == "]" or value == "}" then
				close(index, function(kind)
					return CLOSERS[kind] == value
				end)
			elseif isName(index) and previous ~= "." and previous ~= ":" then
				if value == "function" or value == "do" or value == "repeat" then
					table.insert(stack, { index = index, kind = "block", values = 0 })
				elseif value == "if" then
					-- "x = if a then b else c" is a value and has no "end".
					if BEFORE_VALUE[previous or ""] or valueIf[index] or (previous == "then" and frame.values > 0) then
						frame.values += 1
					else
						table.insert(stack, { index = index, kind = "block", values = 0 })
					end
				elseif value == "else" and frame.values > 0 then
					frame.values -= 1
					valueIf[index + 1] = true
				elseif value == "end" or value == "until" then
					close(index, function(kind)
						return kind == "block"
					end)
				end
			end
		end
	end
	local function endOf(index: number): number
		return ends[index] or #tokens
	end
	script.endOf, script.opens, script.inTable = endOf, opens, inTable

	-- Functions -------------------------------------------------------------------------

	local functions: { Func } = {}
	local functionAt: { [number]: Func } = {}
	local functionNamed: { [string]: Func } = {}
	local siblings = file.siblings
	local function newRecord(line: number): Record
		return { name = nil, module = module, owner = nil, params = {}, line = line, method = false, rest = nil, own = {}, calls = {}, ends = {}, passes = {}, stores = {}, file = file }
	end
	for index = 1, #tokens do
		if code(index) == "function" and code(index - 1) ~= "." then
			local func: Func = {
				name = nil, owner = nil, method = false, params = {}, types = {}, start = index, first = index + 1, last = endOf(index), line = tokens[index].line, literal = true,
				record = newRecord(tokens[index].line),
			}
			local cursor = index + 1
			while isName(cursor) or code(cursor) == "." or code(cursor) == ":" do
				if isName(cursor) then
					func.owner = func.name
					func.name = code(cursor)
					func.literal = false
				elseif code(cursor) == ":" then
					func.method = true
				end
				cursor += 1
			end
			if not func.name and code(index - 1) == "=" and isName(index - 2) then
				func.name = code(index - 2)
				func.owner = if code(index - 3) == "." then code(index - 4) else ownerAt[index]
			elseif not func.name and code(index - 1) == "=" and code(index - 2) == "]" then
				-- actions["rename"] = function() ... end
				local open = opens[index - 2] or index
				func.owner = if isName(open - 1) and code(open) == "[" then code(open - 1) else ownerAt[index]
				func.name = if tokens[open + 1] and tokens[open + 1].kind == "string" then tokens[open + 1].value else nil
			end
			if code(cursor) == "<" then
				while cursor < #tokens and code(cursor) ~= "(" do
					cursor += 1
				end
			end
			if code(cursor) == "(" then
				local close = endOf(cursor)
				cursor += 1
				local depth, expectName = 0, true
				while cursor < close do
					local value = code(cursor)
					if depth == 0 and value == "," then
						expectName = true
					elseif expectName and (isName(cursor) or value == "...") then
						table.insert(func.params, value :: string)
						table.insert(func.types, if code(cursor + 1) == ":" then code(cursor + 2) or "" else "")
						expectName = false
					elseif value == "(" or value == "{" or value == "<" then
						depth += 1
					elseif value == ")" or value == "}" or value == ">" then
						depth -= 1
					end
					cursor += 1
				end
				func.first = close + 1
			end
			func.record.name, func.record.method, func.record.rest = func.name, func.method, table.find(func.params, "...")
			func.record.owner, func.record.params = func.owner, func.params
			table.insert(functions, func)
			functionAt[index] = func
			if func.name then
				functionNamed[func.name] = func
				siblings[func.name] = func.record
			end
		end
	end
	script.functions, script.functionAt, script.functionNamed = functions, functionAt, functionNamed
	-- Code outside every function, treated as one more function without parameters.
	script.main = { params = {}, types = {}, first = 1, last = #tokens, start = 0, line = 1, method = false, literal = true, record = newRecord(1) }
	local inFunction: { [number]: boolean } = {}
	do
		local covered = 0
		for _, func in functions do
			if func.start > covered then
				covered = func.last
				for index = func.start, func.last do
					inFunction[index] = true
				end
			end
		end
	end
	script.inFunction = inFunction
	-- Which function each "return" belongs to.
	local returnsFrom: { [number]: Func } = {}
	do
		local open, position = {}, 1
		for index = 1, if #functions > 0 then #tokens else 0 do
			while #open > 0 and open[#open].last < index do
				table.remove(open)
			end
			if functions[position] and functions[position].start == index then
				table.insert(open, functions[position])
				position += 1
			elseif code(index) == "return" then
				returnsFrom[index] = open[#open]
			end
		end
	end

	-- Last token of the value that starts at `index`.
	local function valueEnd(index: number, limit: number): number
		local cursor, ifs = index, 0
		while cursor <= limit do
			local value = code(cursor)
			if value == "if" then
				ifs += 1 -- local rank = if points > 100 then "Gold" else "Silver"
			elseif value == "else" then
				ifs -= 1
			end
			if functionAt[cursor] or value == "(" or value == "{" or value == "[" then
				cursor = math.min(endOf(cursor), limit)
				value = code(cursor)
			elseif value == ")" or value == "}" or value == "]" or value == ";" or value == "," or value == "end" or value == "until" then
				return cursor - 1
			end
			local token, nextToken = tokens[cursor], tokens[cursor + 1]
			if not nextToken or cursor >= limit then
				return cursor
			end
			local isOperand = token.kind == "string" or token.kind == "number" or value == ")" or value == "]" or value == "}" or value == "end" or (token.kind == "name" and not NOT_OPERANDS[value :: string])
			-- A value directly followed by a name is over: the name starts the next statement.
			if isOperand and nextToken.kind == "name" and not nextToken.joined and (not CONTINUES[nextToken.value] or ifs <= 0 and (nextToken.value == "else" or nextToken.value == "elseif")) then
				return cursor
			end
			cursor += 1
		end
		return limit
	end
	-- Splits "a, b(c, d)" into the ranges of its separate values.
	local function values(first: number, limit: number): { { first: number, last: number } }
		local list = {}
		while first <= limit do
			local last = valueEnd(first, limit)
			if last < first then
				break
			end
			table.insert(list, { first = first, last = last })
			if code(last + 1) ~= "," then
				break
			end
			first = last + 2
		end
		return list
	end
	script.values = values

	-- Names --------------------------------------------------------------------------------

	-- What the value ending at `index` is called: "a.b.C", a:WaitForChild("C") and a["C"] are all "C".
	local paths: { [string]: string } = {}
	local function nameEnding(index: number): string?
		if isName(index) then
			return paths[code(index) :: string] or code(index)
		end
		local open = opens[index]
		local inner = if open then tokens[open + 1] else nil
		if not open or not inner or inner.kind ~= "string" then
			return nil
		end
		local isChild = code(index) == "]" and open + 2 == index
		if code(index) == ")" and (open + 2 == index or code(open + 2) == ",") and isName(open - 1) then
			local caller = code(open - 1) :: string
			local lower = string.lower(caller)
			isChild = GETS_CHILD[caller] == true
			for _, pattern in if isChild or caller == "GetAttribute" then {} else NAMES_CHILD do
				isChild = isChild or string.find(lower, pattern) ~= nil
			end
		end
		return if isChild then string.match(inner.value, "([^/]+)$") or inner.value else nil
	end
	script.nameEnding = nameEnding

	-- Which module each "local X = require(...)" name stands for, and which one made each object.
	local aliases: { [string]: string } = {}
	local madeBy: { [string]: string } = {}
	local loopNames: { [string]: number } = {}
	-- "for name, handler in handlers do": both names stand for everything in that table.
	local loopTable: { [string]: string } = {}
	local topLocals: { [string]: boolean } = {}
	local fills: { [string]: boolean } = {}
	local assigned: { [string]: { first: number, last: number } } = {}
	-- "local move = Moves[name]" and "routes = { Buy = Shop.buy }": which table a function comes out of.
	local pickedFrom: { [string]: string } = {}
	local refs: { [string]: { number } } = {}
	local function addRef(holder: string?, at: number)
		-- Only "Module.function" that isn't called on the spot.
		if holder and isName(at) and code(at + 1) == "." and isName(at + 2) and (code(at + 3) == "," or code(at + 3) == "}" or code(at + 3) == ";" or tokens[at + 3] == nil or tokens[at + 3].line > tokens[at].line) then
			refs[holder] = refs[holder] or {}
			table.insert(refs[holder], at + 2)
		end
	end
	script.loads = {}
	script.loadsInLoop = false
	for index = 1, #tokens do
		local value = code(index)
		if value == "for" and isName(index) then
			local cursor = index + 1
			while isName(cursor) and code(cursor) ~= "in" and cursor < index + 8 do
				loopNames[code(cursor) :: string] = index
				cursor += if code(cursor + 1) == "," then 2 else 1
			end
			local list = if (code(cursor + 1) == "pairs" or code(cursor + 1) == "ipairs") and code(cursor + 2) == "(" then cursor + 3 else cursor + 1
			if code(cursor) == "in" and isName(list) and (code(list + 1) == "do" or code(list + 1) == ")") then
				for at = index + 1, cursor - 1 do
					if isName(at) then
						loopTable[code(at) :: string] = code(list) :: string
						pickedFrom[code(at) :: string] = code(list) :: string
					end
				end
			end
		elseif value == "local" and not inFunction[index] and code(index + 1) ~= "function" then
			local cursor = index + 1
			while isName(cursor) do
				topLocals[code(cursor) :: string] = true
				cursor += if code(cursor + 1) == "," then 2 else #tokens
			end
		elseif value == "insert" and code(index + 1) == "(" and code(index - 2) == "table" and isName(index + 2) then
			local last = index + 2
			while code(last + 1) == "." do
				last += 2
			end
			fills[code(last) or ""] = true
		elseif value == "=" and code(index - 1) == "]" then
			fills[code((opens[index - 1] or index) - 1) or ""] = true
			addRef(code((opens[index - 1] or index) - 1), index + 1)
		elseif value == "=" and inTable[index] and ownerAt[index] then
			addRef(ownerAt[index], index + 1)
		elseif value == "=" and isName(index - 1) and not inTable[index] then
			local range = values(index + 1, #tokens)[1]
			if range and not functionAt[range.first] then
				local name = code(index - 1) :: string
				assigned[name] = range
				if range.last - range.first < 12 and code(index - 2) ~= "." and (code(range.last) == ")" or code(range.last) == "]" or code(range.last - 1) == ".") then
					paths[name] = nameEnding(range.last)
				end
				local open = if code(range.last) == "]" then opens[range.last] else nil
				if open and isName(open - 1) and tokens[open + 1] and tokens[open + 1].kind ~= "string" and tokens[open + 1].kind ~= "number" and code(index - 2) ~= "." then
					pickedFrom[name] = code(open - 1) :: string
				elseif code(index - 2) == "." then
					addRef(code(index - 3), index + 1)
					local made = assigned[code(index - 3) or ""]
					if name == "Name" and tokens[range.first].kind == "string" and range.first == range.last and made and code(made.first) == "Instance" then
						paths[code(index - 3) :: string] = tokens[range.first].value
					end
				end
			end
		elseif value == "require" and code(index + 1) == "(" and code(index - 1) ~= "." then
			local last = endOf(index + 1) - 1
			if last == index + 2 and loopNames[code(last) or ""] then
				script.loadsInLoop = true
			else
				local name = if tokens[last].kind == "string" then string.match(tokens[last].value, "([^/]+)$") else nameEnding(last)
				if name then
					file.requires[name] = true
					if not inFunction[index] then
						script.loads[name] = tokens[index].line
					end
					if code(index - 1) == "=" and isName(index - 2) then
						aliases[code(index - 2) :: string] = name
					end
				end
			end
		elseif (value == "GetService" or value == "GetController") and code(index - 2) ~= "game" and code(index + 1) == "(" and tokens[index + 2] and tokens[index + 2].kind == "string" then
			-- Knit.GetService("PetService")
			local start = index
			while code(start - 1) == "." or code(start - 1) == ":" do
				start -= 2
			end
			if code(start - 1) == "=" and isName(start - 2) then
				aliases[code(start - 2) :: string] = tokens[index + 2].value
				file.requires[tokens[index + 2].value] = true
			end
		elseif value == "OnServerEvent" or value == "OnServerInvoke" then
			file.hearsPlayers = true
		end
	end
	for name, range in assigned do
		-- local pet = Pet.new(...)
		if aliases[code(range.first) or ""] and (code(range.first + 1) == "." or code(range.first + 1) == ":") and code(range.first + 3) == "(" then
			madeBy[name] = aliases[code(range.first) :: string]
		end
	end
	script.aliases, script.paths, script.loopNames, script.assigned, script.pickedFrom = aliases, paths, loopNames, assigned, pickedFrom
	script.loopTable, script.refs = loopTable, refs
	-- Which classes this one is built on: "Spell.extend(...)" or "{ __index = Spell }".
	for index = 1, #tokens do
		local base = aliases[code(index) or ""]
		if base and code(index - 1) ~= "." and code(index - 1) ~= ":" then
			local method = if code(index + 1) == "." or code(index + 1) == ":" then string.lower(code(index + 2) or "") else nil
			if method and code(index + 3) == "(" and (string.find(method, "^extend") or string.find(method, "^inherit") or string.find(method, "^subclass")) then
				file.extends[base] = true
			elseif not method and code(index - 1) == "=" and code(index - 2) == "__index" then
				file.extends[base] = true
			elseif not method and code(index - 1) == "," and code(index + 1) == ")" then
				local open = opens[index + 1]
				if open and code(open - 1) == "setmetatable" and not inFunction[index] then
					file.extends[base] = true
				end
			end
		end
	end

	-- "string.sub(text)" and "text:sub()" give the same text back, but "Shop.remove(text)" may do anything.
	local LIBRARIES = { string = true, table = true, utf8 = true, math = true }
	local function keepsText(index: number): boolean
		local name = code(index) or ""
		local before = code(index - 1)
		if not KEEPS_TEXT[name] or functionNamed[name] then
			return false
		elseif before == "." then
			return LIBRARIES[code(index - 2) or ""] == true
		end
		return not ((name == "remove" or name == "clone" or name == "match") and before ~= ":") and not (before == ":" and (name == "remove" or name == "clone"))
	end

	local callCache: { [number]: Call } = {}
	-- A call to one function out of a table: "Moves[name](...)" or "local move = Moves[name] move.run(...)".
	local function anyOf(holder: string?, name: string, line: number): Call?
		if not holder or not (aliases[holder] or refs[holder]) then
			return nil
		end
		local options = {}
		for _, at in if name == "*" then refs[holder] or {} else {} do
			local root = code(at - 2) :: string
			table.insert(options, { name = code(at) :: string, module = if root == "self" then file.module else aliases[root] or root, receiver = root, colon = false, guess = nil, money = false, key = nil, shift = 0, line = line })
		end
		return { name = name, module = aliases[holder], receiver = holder, colon = false, guess = nil, money = false, key = nil, shift = 0, line = line, any = true, options = options }
	end
	local function callAt(index: number): Call
		if callCache[index] then
			return callCache[index]
		end
		if code(index) == "]" or pickedFrom[code(index) :: string] and code(index - 1) ~= "." and code(index - 1) ~= ":" then
			local open = if code(index) == "]" then opens[index] else nil
			local call = anyOf(if open then code(open - 1) else pickedFrom[code(index) :: string], "*", tokens[index].line)
			if call or open then
				callCache[index] = call or { name = "[]", module = nil, receiver = "?", colon = false, guess = nil, money = false, key = nil, shift = 0, line = tokens[index].line }
				return callCache[index]
			end
		elseif pickedFrom[code(index - 2) or ""] and (code(index - 1) == "." or code(index - 1) == ":") and code(index - 3) ~= "." then
			local call = anyOf(pickedFrom[code(index - 2) :: string], code(index) :: string, tokens[index].line)
			if call and call.module then
				call.colon = code(index - 1) == ":"
				callCache[index] = call
				return call
			end
		end
		local separator = code(index - 1)
		local receiver: string? = nil
		if separator == "." or separator == ":" then
			local at = index - 2
			if code(at) == "]" and opens[at] then
				at = opens[at] - 1 -- pets[id]:SetName(...)
			end
			receiver = if isName(at) then code(at) else "?"
			if receiver == "Server" and code(at - 1) == "." and code(at - 2) == "self" then
				receiver = "self" -- Knit: self.Server is the service itself.
			end
		end
		local module = if receiver == "self" then file.module elseif receiver then aliases[receiver] or madeBy[receiver] or receiver else aliases[code(index) :: string]
		local call: Call = { name = code(index) :: string, module = module, receiver = receiver, colon = separator == ":", guess = nil, money = false, key = nil, shift = 0, line = tokens[index].line }
		call.money = Analysis.isMoney(call.name) or (call.module ~= nil and Analysis.isMoney(call.module))
		if code(index + 1) == "(" then
			for inner = index + 2, math.min(endOf(index + 1), index + 12) do
				call.money = call.money or (tokens[inner].kind == "string" and Analysis.isMoney(tokens[inner].value))
			end
			local first = tokens[index + 2]
			if receiver and call.colon and (call.name == "Fire" or call.name == "FireDeferred") then
				call.key = "@" .. (nameEnding(index - 2) or receiver)
			elseif receiver and first and first.kind == "string" then
				call.key, call.shift = "@" .. (aliases[receiver] or receiver) .. ":" .. first.value, 1
			end
			-- Data.Set(player, "motto", text) and Data.Patch(player, { "pets", id, "name" }, text)
			if endOf(index + 1) - index < 60 then
				for position, range in values(index + 2, endOf(index + 1) - 1) do
					local last = if code(range.last) == "}" and code(range.first) == "{" then range.last - 1 else range.last
					if tokens[last].kind == "string" and not tokens[last].joined and (last < range.last or range.first == range.last) then
						call.strings = call.strings or {};
						(call.strings :: any)[position] = tokens[last].value
					end
				end
			end
		end
		if call.money then
			local lower = string.lower(call.name)
			for _, pattern in GIVES do
				call.guess = if string.find(lower, pattern) then "limit" else call.guess
			end
			for _, pattern in TAKES do
				call.guess = if string.find(lower, pattern) then "sign" else call.guess
			end
		end
		callCache[index] = call
		return call
	end
	script.callAt = callAt

	-- The function given at `index`: written right there, named, or belonging to another script.
	local function listenerAt(index: number): Follow.Listener?
		if functionAt[index] then
			return { record = functionAt[index].record, call = nil, file = file }
		end
		local last = index
		while code(last + 1) == "." or code(last + 1) == ":" do
			last += 2
		end
		if not isName(last) or code(last + 1) == "(" then
			return nil
		elseif last == index then
			local named = functionNamed[code(last) :: string]
			return if named then { record = named.record, call = nil, file = file } else nil
		end
		local call = table.clone(callAt(last))
		call.colon = false
		local own = functionNamed[call.name]
		if own and own.owner == code(index) and last == index + 2 then
			return { record = own.record, call = nil, file = file }
		end
		return { record = nil, call = call, file = file }
	end
	local function listen(key: string, listener: Follow.Listener?)
		if listener then
			file.listeners[key] = file.listeners[key] or {}
			table.insert(file.listeners[key], listener)
		end
	end
	for index = 1, #tokens do
		if isName(index) and code(index + 1) == "(" and (code(index - 1) == ":" or code(index - 1) == ".") then
			if CONNECTS[code(index) :: string] then
				local at = index - 2
				if code(at) == "Event" and code(at - 1) == "." then
					at -= 2
				end
				local name = nameEnding(at)
				if code(at) == "Changed" and code(at - 1) == "." and nameEnding(at - 2) then
					name = nameEnding(at - 2) :: string .. ".Changed"
				end
				if name then
					listen("@" .. name, listenerAt(index + 2))
				end
			elseif tokens[index + 2] and tokens[index + 2].kind == "string" and code(index + 3) == "," and callAt(index).key then
				-- EventBus:Subscribe("PetRenamed", function(...) end)
				local listener = listenerAt(index + 4)
				local root = code(index + 4) or ""
				if listener and (listener.record or root == "self" or aliases[root] or functionNamed[(listener.call :: Call).name]) then
					listen(callAt(index).key :: string, listener)
				end
			end
		end
	end

	-- What the script gives back when it is required, if that is a single function.
	for index = #tokens, 1, -1 do
		if code(index) == "return" and not inFunction[index] then
			local func = functionAt[index + 1] or (if index + 1 == #tokens then functionNamed[code(index + 1) or ""] else nil)
			file.whole = if func then func.record else nil
			script.returnAt = index
			break
		end
	end

	-- Facts about each function -----------------------------------------------------------------

	-- A function handed to task.spawn or an event runs on its own, but pcall waits for it.
	local function runsInPlace(func: Func): boolean
		local caller = code(func.start - 2)
		return code(func.start - 1) == "(" and (caller == "pcall" or caller == "xpcall")
	end
	script.runsInPlace = runsInPlace

	local function isPause(index: number): boolean
		local name = code(index)
		return isName(index) and (PAUSES[name :: string] == true or string.find(name :: string, "Async$") ~= nil) and code(index + 1) == "("
	end
	script.isPause = isPause

	-- Does a condition such as "if coins < price then" look like a payment or ownership check?
	-- `weak` is told about calls that only sound like one, such as "canBuy(player)".
	local function conditionIsPayment(func: Func, first: number, last: number, weak: (number) -> ()): boolean
		-- "data.Hats:FindFirstChild(hat.Name)", where data belongs to the player, is a list of what they own.
		local function isOwnList(index: number): boolean
			if code(index) ~= "FindFirstChild" or code(index - 1) ~= ":" then
				return false
			end
			local root = index - 2
			while true do
				local name = code(root)
				if name == "Backpack" or name == "Character" or name == "StarterGear" or name == "PlayerGui" then
					return false
				elseif code(root - 1) ~= "." then
					break
				end
				root -= 2
			end
			local player, name = func.params[1], code(root)
			if name == player then
				return root < index - 2
			end
			local range = assigned[name or ""]
			local isTheirs = false
			for at = if range then range.first else 1, if range and range.last - range.first < 12 then range.last else 0 do
				if tokens[at].value == "Character" or tokens[at].value == "Backpack" then
					return false -- That is what they hold, not what they own.
				end
				isTheirs = isTheirs or (code(at) == player and code(at - 1) ~= ".")
			end
			return isTheirs
		end
		local compares, excused = false, false
		local function look(from: number, to: number, deep: boolean): boolean
			for index = from, to do
				local value = code(index)
				if value == "<" or value == ">" or value == "<=" or value == ">=" then
					compares = true
				elseif value == "#" then
					excused = true
				elseif isName(index) then
					local name = value :: string
					if CLOCKS[name] or hasWord(name, LIMIT_WORDS) then
						excused = true
					elseif hasWord(name, PAID_WORDS) or string.find(name, "^[cC]an%u") or string.find(name, "^[hH]as%u") then
						local sounds = hasWord(name, WEAK_WORDS) or string.find(name, "^[cC]an%u") or string.find(name, "^[hH]as%u")
						if sounds and code(index + 1) == "(" and not hasWord(name, STRONG_PAID) then
							weak(index)
						else
							return true
						end
					elseif isOwnList(index) then
						return true
					end
					local range = if deep and code(index - 1) ~= "." then assigned[name] else nil
					if range and range.last - range.first < 20 and look(range.first, range.last, false) then
						return true
					end
				end
			end
			return false
		end
		return look(first, last, true) or (compares and not excused)
	end

	-- The bracket that surrounds a token.
	local function outerOpen(index: number): number
		local at = index - 1
		while at > 0 and not CLOSERS[code(at) or ""] do
			at = if opens[at] and CLOSERS[code(opens[at]) or ""] then opens[at] - 1 else at - 1
		end
		return at
	end
	script.outerOpen = outerOpen

	-- Every name used by code that runs when a player's message arrives.
	local remoteUses: Set? = nil
	if file.hearsPlayers then
		local queue: { Func }, visited: { [Func]: boolean } = {}, {}
		for index = 1, #tokens do
			if code(index) == "OnServerEvent" or code(index) == "OnServerInvoke" then
				for at = index + 1, math.min(index + 8, #tokens) do
					local func = functionAt[at] or (if isName(at) then functionNamed[code(at) :: string] else nil)
					if func then
						table.insert(queue, func)
						break
					end
				end
			end
		end
		local uses: Set = {}
		while #queue > 0 do
			local func = table.remove(queue) :: Func
			if not visited[func] then
				visited[func] = true
				for index = func.first, func.last do
					if isName(index) then
						uses[code(index) :: string] = true
						if functionNamed[code(index) :: string] then
							table.insert(queue, functionNamed[code(index) :: string])
						end
					end
				end
			end
		end
		remoteUses = uses
	end

	-- "if player.UserId == 123" and "table.find(MODS, player.UserId)" check who someone is. Comparing two
	-- ids the function was given, or just writing an id down, doesn't.
	local function checksWho(func: Func, index: number): boolean
		local first = index
		while code(first - 1) == "." do
			first -= 2
		end
		local before, after = code(first - 1), code(index + 1)
		if before == "==" or before == "~=" or after == "==" or after == "~=" then
			local other = if after == "==" or after == "~=" then index + 2 else first - 2
			return not table.find(func.params, code(other) or "")
		end
		local open = outerOpen(index)
		return code(open) == "[" or (code(open) == "(" and code(open - 1) ~= "insert" and code(open - 1) ~= "tostring")
	end

	-- First token of "a.b.c" that ends at `index`.
	local function chainStart(index: number): number
		while (code(index - 1) == "." or code(index - 1) == ":") and isName(index - 2) do
			index -= 2
		end
		return index
	end
	local startsBody: { [number]: boolean } = {}
	for _, func in functions do
		startsBody[func.first] = true
	end
	local function startsStatement(index: number): boolean
		local before = tokens[index - 1]
		if not before or STARTS_STATEMENT[before.value] or startsBody[index] then
			return true
		end
		return before.line < tokens[index].line and not NEEDS_MORE[before.value]
	end
	script.chainStart, script.startsStatement = chainStart, startsStatement
	-- "RunService.Heartbeat:Connect(...)" where nobody keeps the connection, so it can never be stopped.
	local function startsLoop(func: Func, index: number): boolean
		if code(index - 1) ~= "." or code(index + 1) ~= ":" or code(index + 2) ~= "Connect" or not startsStatement(chainStart(index)) then
			return false
		end
		for at = func.first, index do
			if code(at) == "=" and code(at + 1) == "true" then
				return false -- if started then return end started = true
			end
		end
		return true
	end

	local function addWeak(record: Record, fact: string, index: number)
		local weak = record.weak or {}
		record.weak = weak
		weak[fact] = weak[fact] or {}
		table.insert(weak[fact], callAt(index))
	end

	for _, func in functions do
		local record = func.record
		local pausesFrom = func.first
		for index = func.first, func.last do
			if isName(index) then
				local name = code(index) :: string
				if name == "FilterStringAsync" or string.find(name, "^GetNonChatStringFor") or string.find(name, "^GetChatForUser") then
					record.own.filters = true
				end
				if hasWord(name, LIMIT_WORDS) or (CLOCKS[name] and code(index + 1) == "(") or name == "DateTime" then
					record.own.limits = true
					file.limited = true
				end
				if name == "pcall" or name == "xpcall" then
					record.own.guards = true
				elseif name == "GetAsync" and code(index - 1) == ":" and not string.find(string.lower(code(index - 2) or ""), "http") then
					record.own.loads = true
				elseif name == "return" and code(index + 1) == "tonumber" then
					record.own.number = true
				elseif FRAME_EVENTS[name] and not record.stackLine and startsLoop(func, index) then
					record.stackLine = tokens[index].line
				end
				local isWeak = hasWord(name, WEAK_WORDS) or string.find(name, "^[cC]an%u") ~= nil
				if hasWord(name, CLOSE_WORDS) or string.find(name, "^[cC]an%u") then
					if isWeak and code(index + 1) == "(" and code(index - 1) ~= "function" then
						addWeak(record, "close", index)
					else
						record.own.close = true
					end
				end
				if hasWord(name, ADMIN_WORDS) or string.find(name, "^is%u") and hasWord(name, { "mod", "dev", "staff" }) or (name == "UserId" and checksWho(func, index)) then
					record.own.admin = true
				end
				if hasWord(name, PAYS) then
					record.own.paid = true
				end
				if (name == "type" or name == "typeof" or hasWord(name, INSPECTS)) and code(index + 1) == "(" then
					-- It looks at what was sent, not only at the player or the name of the route.
					for inner = index + 2, endOf(index + 1) - 1 do
						local position = table.find(func.params, code(inner) or "")
						if position and position > 1 and (position > 2 or #func.params == 2) and code(inner - 1) ~= "." and (position > 2 or code(inner + 1) == "[") then
							record.own.inspects = true
						end
					end
				end
				if not record.own.paid and (name == "if" or name == "elseif" or name == "return") then
					local last = index
					while last < math.min(func.last, #tokens - 1) and code(last + 1) ~= "then" and last < index + 40 and (name ~= "return" or tokens[last + 1].line == tokens[index].line) do
						last += 1
					end
					record.own.paid = conditionIsPayment(func, index + 1, last, function(at)
						addWeak(record, "paid", at)
					end) or nil :: any
				end
				local inner = functionAt[index]
				if inner and not runsInPlace(inner) then
					pausesFrom = math.max(pausesFrom, inner.last + 1)
				end
				if index >= pausesFrom and isPause(index) then
					record.own.pauses = true
					-- Saving takes a moment, but only when there is something to save.
					record.own.waits = record.own.waits or not STORE_CALLS[name] or nil
				end
				if hasWord(name, OWNER_WORDS) and string.find(string.lower(name), "own") then
					record.own.owner = true
				end
				if name ~= func.name and code(index - 1) ~= "function" and (code(index + 1) == "(" or functionNamed[name]) then
					table.insert(record.calls, callAt(index))
				end
			end
		end
		if remoteUses then
			-- "routes[action] = callback": whatever is given here will be run for players.
			local cameFrom: { [string]: number } = {}
			for position, name in func.params do
				cameFrom[name] = position
			end
			local isConnected = false
			for index = func.first, func.last do
				-- remote.OnServerEvent:Connect(callback), or one that calls callback(player, ...)
				isConnected = isConnected or code(index) == "OnServerEvent" or code(index) == "OnServerInvoke"
				local given = if isConnected and isName(index) and code(index - 1) ~= "." and code(index - 1) ~= ":" then cameFrom[code(index) :: string] else nil
				if given and (code(index + 1) == "(" and #values(index + 2, endOf(index + 1) - 1) > 0 or (code(index - 1) == "(" and code(index + 1) == ")" and CONNECTS[code(index - 2) or ""])) then
					record.registers = record.registers or {};
					(record.registers :: any)[given] = true
				end
				if code(index) == "in" and isName(index - 1) then
					local last = index + 1
					while last < func.last and code(last + 1) ~= "do" do
						last += 1
					end
					local origin = if code(last) == ")" then last - 1 else last
					cameFrom[code(index - 1) :: string] = cameFrom[code(origin) or ""]
				elseif code(index) == "=" and (code(index - 1) == "]" or inTable[index]) and isName(index + 1) then
					local bracket = if code(index - 1) == "]" then index - 1 else outerOpen(index) - 2
					local holder = if code(bracket) == "]" and opens[bracket] then code(opens[bracket] - 1) else nil
					local position = cameFrom[code(index + 1) :: string]
					local after = code(index + 2)
					if position and remoteUses[holder or ""] and after ~= "." and after ~= ":" and after ~= "(" and after ~= "[" then
						record.registers = record.registers or {};
						(record.registers :: any)[position] = true
					end
				end
			end
		end
	end

	-- Functions whose errors are caught, because something runs them inside pcall.
	local guarded: { [Func]: boolean } = {}
	local guardedNames: { [string]: boolean } = {}
	local function guard(func: Func)
		if guarded[func] then
			return
		end
		guarded[func] = true
		for _, call in func.record.calls do
			guardedNames[call.name] = true
			if functionNamed[call.name] then
				guard(functionNamed[call.name])
			end
		end
	end
	function script.findGuards(context: Context?)
		for index = 1, #tokens do
			local name = code(index)
			if isName(index) and code(index + 1) == "(" and code(index - 1) ~= "function" then
				local isPcall = name == "pcall" or name == "xpcall"
				local isPromise = code(index - 2) == "Promise" and (name == "try" or name == "new")
				local ranges = nil
				for inner = index + 2, if isPcall or isPromise then index + 2 else math.min(endOf(index + 1), index + 10) do
					if functionAt[inner] or isPcall then
						ranges = values(index + 2, endOf(index + 1) - 1)
						break
					end
				end
				if ranges and not isPcall and not isPromise then
					-- A helper such as retry(3, function() ... end), here or in another script.
					local records, exact = Follow.candidates(callAt(index), file, context)
					if not (exact and records[1] and records[1].own.guards) then
						ranges = nil
					end
				end
				for _, range in ranges or {} do
					local func = functionAt[range.first]
					if func then
						guard(func)
					elseif isPcall and isName(range.last) then
						local given = code(range.last) :: string
						guardedNames[given] = true
						if functionNamed[given] then
							guard(functionNamed[given])
						end
					end
				end
			end
		end
	end
	script.guarded, script.guardedNames = guarded, guardedNames
	-- Calls `visit` with every function given to another function, such as retry(3, load) or Limits.use(check).
	-- `func` is that function, unless it is in another script.
	function script.eachGiven(visit: (index: number, range: any, count: number, func: Func?) -> ())
		for index = 1, #tokens do
			if isName(index) and code(index + 1) == "(" and code(index - 1) ~= "function" and code(index + 2) ~= ")" then
				local close = endOf(index + 1)
				local ranges = values(index + 2, close - 1)
				for _, range in ranges do
					local func = functionAt[range.first]
					local isPath = isName(range.last) and range.last == range.first + 2 and code(range.last - 1) == "."
					if not func and isName(range.last) and (isPath or range.first == range.last) then
						func = functionNamed[code(range.last) :: string]
						if func and isPath and func.owner ~= code(range.first) then
							func = nil
						end
					end
					if func or (isPath and aliases[code(range.first) :: string]) then
						visit(index, range, #ranges, func)
					end
				end
			end
		end
	end

	-- Short names for a player's stats: "local c = player.leaderstats.Coins".
	local moneyNames: { [string]: boolean } = {}
	for index = 1, #tokens do
		if code(index) == "=" and isName(index - 1) and code(index - 2) ~= "." and not inTable[index] then
			local range = values(index + 1, #tokens)[1]
			if range and range.last - range.first < 14 and not functionAt[range.first] then
				for inner = range.first, range.last do
					if tokens[inner].kind ~= "symbol" and Analysis.isMoney(tokens[inner].value) then
						moneyNames[code(index - 1) :: string] = true
					end
				end
			end
		end
	end
	-- Reads back along "player.leaderstats.Coins" to see whether it is about money or stats.
	local function pathIsMoney(at: number): boolean
		local line = tokens[at] and tokens[at].line
		while tokens[at] and tokens[at].line == line and not STATEMENT_EDGES[code(at) or ""] do
			if tokens[at].kind ~= "symbol" and (Analysis.isMoney(tokens[at].value) or (isName(at) and moneyNames[code(at) :: string])) then
				return true
			end
			at -= 1
		end
		return false
	end
	script.pathIsMoney = pathIsMoney

	-- Player input ------------------------------------------------------------------------

	-- `params` are the parameters a value came from, and `stored` the places it was kept in before.
	-- `through` are the calls it went through, because one of them may turn out to be a filter, and `after` the
	-- ones since it was last read from where it was stored.
	type Params = { [number]: boolean }
	-- `parts` are the fields of a new table that hold what the player sent, or nil if it may be any of them.
	-- `text` and `amount` are about the whole value, `given` and `counts` only about the parts that came from the
	-- parameters.
	type Known = { text: string?, given: string?, counts: boolean?, amount: boolean, params: Params, stored: Set, through: { Call }, after: { Call }, names: Set, field: boolean, fields: Set?, parts: Set?, cleaned: { [string]: any }?, sent: boolean?, done: Set?, leak: Step? }

	-- What the code checks about each name. Comparing with zero or one is a "sign" check, anything else a
	-- "limit". "object" means it must be a real object, and "owner" that the code checks whose it is.
	-- Also returns the types it insists on, as in: if type(data.words) ~= "string" then return end
	-- "machines[machine]" only checks something if the code stops, or does less, when nothing is there.
	-- Returns 0 when it does from here on, or the first and last token of the part that is only run then.
	local function gate(func: Func, index: number): (number?, number?)
		local at = index - 1
		while at > func.first and tokens[at].line >= tokens[index].line - 3 do
			local value = code(at)
			if value == "if" or value == "elseif" or value == "assert" or value == "while" or value == "and" or value == "or" or value == "not" or value == "return" then
				return 0
			elseif value == "=" and isName(at - 1) then
				local close = endOf(index)
				local name, line = code(at - 1), tokens[close].line
				if code(close + 1) == "." or code(close + 1) == ":" then
					return 0 -- It stops with an error when nothing is there.
				end
				for cursor = close + 1, func.last do
					if code(cursor) == name and code(cursor - 1) ~= "." and tokens[cursor].line >= line then
						if code(cursor - 1) == "if" and code(cursor + 1) == "then" then
							return cursor, endOf(cursor - 1)
						end
						return if code(cursor + 1) == "=" then nil else 0
					end
				end
				return nil
			elseif value == ";" or value == "then" or value == "do" or value == "=" or value == "end" then
				break
			end
			at -= 1
		end
		return if code(endOf(index) + 1) == ":" or code(endOf(index) + 1) == "." then 0 else nil
	end
	local function findChecks(func: Func, isOption: boolean?): ({ [string]: Set }, { [string]: string }, { [string]: number }, { [string]: { number } })
		local checks: { [string]: Set } = {}
		local types: { [string]: string } = {}
		local objectAt: { [string]: number } = {}
		local ownerIn: { [string]: { number } } = {}
		local function mark(name: string?, kind: string, index: number?)
			if name then
				checks[name] = checks[name] or {}
				checks[name][kind] = true
				checks[name].closed = checks[name].closed or kind == "limit" or nil
				if kind == "object" and index and not objectAt[name] then
					objectAt[name] = index
				end
			end
		end
		local function rootBefore(index: number): string?
			if not isName(index) then
				return nil
			end
			while code(index - 1) == "." and isName(index - 2) do
				index -= 2
			end
			return if code(index - 1) ~= "#" then code(index) else nil
		end
		-- "if not MAPS[name] then return end" means the name must be on the game's own list.
		-- "if BANNED[name] then return end" is the opposite, so it doesn't count.
		local function markListed(name: string?, first: number, last: number)
			while code(first - 1) == "." or code(first - 1) == ":" do
				first -= 2
			end
			local before = code(first - 1)
			if before == "not" or before == "=" then
				mark(name, "listed")
			elseif before == "if" or before == "elseif" or before == "and" or before == "or" or before == "(" then
				local cursor = last
				while cursor < func.last and code(cursor) ~= "then" and cursor < last + 40 do
					cursor += 1
				end
				if code(cursor + 1) ~= "return" and code(cursor + 1) ~= "continue" then
					mark(name, "listed")
				end
			end
		end
		-- "local park = Park.Of(player)": whatever comes out of park belongs to that player.
		local theirs: { [string]: boolean } = {}
		local function isTheirs(first: number, last: number): boolean
			for at = first, last do
				if isName(at) and code(at - 1) ~= "." and code(at - 1) ~= ":" and (code(at + 1) == ")" or code(at + 1) == "]") and Analysis.PLAYER_NAMES[string.lower(code(at) :: string)] and code(at) == func.params[1] then
					return true
				end
			end
			return false
		end
		for index = func.first, func.last do
			local value = code(index)
			if value == "=" and code(index - 2) == "local" and isName(index - 1) and isName(index + 1) then
				local last = valueEnd(index + 1, func.last)
				if last - index < 14 and (code(last) == ")" or code(last) == "]") and isTheirs(index + 1, last) then
					theirs[code(index - 1) :: string] = true
				elseif theirs[code(index + 1) :: string] and code(index + 2) == ":" and code(index + 4) == "(" and endOf(index + 4) == last then
					local name = code(index - 1)
					for at = last + 1, math.min(last + 8, func.last) do
						if code(at) == name and (code(at - 1) == "if" or code(at - 1) == "not") then
							mark(name, "owner")
						end
					end
				end
			end
			if value == "[" and isName(index - 1) and isName(index + 1) and endOf(index) == index + 2 and code(index + 3) ~= "=" then
				markListed(code(index + 1), index - 1, index + 2)
			elseif (value == "FindFirstChild" or (value == "find" and code(index - 2) == "table")) and code(index + 1) == "(" then
				local close = endOf(index + 1)
				local at = if value == "find" then close - 1 else index + 2
				if isName(at) and code(at - 1) ~= "." then
					markListed(code(at), index, close)
				end
			end
			if isName(index) and code(index + 1) == ":" and code(index + 3) == "(" then
				-- A fake item is a plain table, so calling a method on it stops the script.
				mark(value, "object", index)
				local argument, attribute = code(index + 4), tokens[index + 4]
				local isOther = code(index + 2) == "GetAttribute" and attribute ~= nil and attribute.kind == "string" and not hasWord(attribute.value, OWNER_WORDS)
				if OWNER_CALLS[code(index + 2) :: string] and not isOther and argument ~= "workspace" and argument ~= "Workspace" and not (argument == "game" and code(index + 6) == "Workspace") then
					mark(value, "owner")
				end
			elseif (value == "typeof" or value == "type") and code(index + 1) == "(" then
				local close = endOf(index + 1)
				local wanted = tokens[close + 2]
				if wanted and wanted.kind == "string" and (code(close + 1) == "==" or code(close + 1) == "~=") then
					local path = {}
					for inner = index + 2, close - 1 do
						table.insert(path, tokens[inner].value)
					end
					if wanted.value == "Instance" then
						mark(path[1], "object", index)
					else
						types[table.concat(path)] = wanted.value
					end
				end
			end
			if value == "==" or value == "~=" then
				-- world:Get(entity, Components.Owner).userId == player.UserId is about the owner of entity.
				local first, names = index - 1, {}
				local isAbout = isName(index + 1) and hasWord(code(index + 3) or code(index + 1) :: string, OWNER_WORDS)
				while first > func.first and first > index - 30 do
					local open = opens[first]
					if code(first) == ")" and open then
						for _, range in values(open + 1, first - 1) do
							if range.first == range.last and isName(range.first) then
								table.insert(names, code(range.first))
							end
							isAbout = isAbout or hasWord(tokens[range.last].value, OWNER_WORDS)
						end
						first = open - 1
					elseif isName(first) then
						isAbout = isAbout or hasWord(code(first) :: string, OWNER_WORDS)
						first -= 1
					elseif code(first) == "." or code(first) == ":" then
						first -= 1
					else
						break
					end
				end
				for _, name in if isAbout then names else {} do
					mark(name, "owner")
				end
			end
			if value == "<" or value == ">" or value == "<=" or value == ">=" or value == "==" then
				local left, right = tokens[index - 1], tokens[index + 1]
				if left and right then
					local function kindFor(other): { string }
						if value == "==" then
							for at = index + 2, math.min(index + 14, func.last) do
								-- "if amount == 0 then return end" stops one number, not all the bad ones.
								if code(at) == "then" then
									if other.kind == "number" and code(at + 1) == "return" then
										return {}
									end
									break
								end
							end
							local fixed = other.kind == "number" or (other.kind == "name" and other.value ~= "nil" and other.value ~= "true" and other.value ~= "false")
							return if fixed then { "sign", "limit" } else {}
						end
						return if other.kind == "number" and (tonumber(other.value) or 2) <= 1 then { "sign" } else { "limit" }
					end
					if value ~= "==" or (right.kind == "name" and right.value ~= "nil" and right.value ~= "true" and right.value ~= "false") then
						mark(rootBefore(index - 1), "owner")
					end
					for _, kind in kindFor(right) do
						mark(rootBefore(index - 1), kind)
					end
					for _, kind in kindFor(left) do
						mark(if isName(index + 1) then code(index + 1) else nil, kind)
					end
				end
			elseif value == "[" and isName(index - 1) and isName(index + 1) and endOf(index) == index + 2 then
				for _, kind in { "sign", "limit" } do
					mark(code(index + 1), kind)
				end
				local from, last = gate(func, index)
				if from == 0 then
					mark(code(index + 1), "owner")
				elseif from then
					ownerIn[code(index + 1) :: string] = { from, last :: number }
				end
			elseif isName(index) and code(index + 1) == "(" then
				local module = if code(index - 1) == "." or code(index - 1) == ":" then code(index - 2) or "" else ""
				if hasWord(value :: string, CHECK_WORDS) or hasWord(module, { "valid", "schema", "verif" }) or string.find(value :: string, "^can%u") then
					-- "local check = checks[action.type]": some of those functions may forget about the amount.
					local forgets, position = {}, 1
					for _, option in if pickedFrom[value :: string] and not isOption then script.functions else {} do
						if option.name and option.owner == pickedFrom[value :: string] and option ~= func then
							forgets[option.name] = option
						end
					end
					for inner = index + 2, endOf(index + 1) - 1 do
						if code(inner) == "," then
							position += 1
						elseif isName(inner) and code(inner - 1) ~= "." and next(forgets) then
							local open = {}
							for name, option in forgets do
								local param = findChecks(option, true)[option.params[position] or ""]
								if option.params[position] and not (param and param.limit) then
									open[name] = true
								end
							end
							checks[code(inner) :: string] = checks[code(inner) :: string] or {}
							checks[code(inner) :: string].open = if next(open) then open else nil
						end
						if isName(inner) then
							-- "stillOwns(player, offer.pets)" says nothing about offer.coins.
							local isPart = code(inner + 1) == "." and string.find(string.lower(value :: string), "own") ~= nil
							for _, kind in if isPart then { "owner" } else { "sign", "limit", "object", "owner" } do
								local name = code(inner) :: string
								local before = checks[name] and checks[name].closed
								mark(name, kind, index)
								checks[name].closed = before
							end
						end
					end
				end
			end
		end
		return checks, types, objectAt, ownerIn
	end

	-- Follows a function's parameters to where they are shown, added to a player's stats, stored, or passed on.
	-- `skip` is how many parameters to trust: the player that Roblox itself passes to a handler.
	-- `isEarly` means other scripts may not have been read yet, so leave questions about them for later.
	function script.trace(func: Func, skip: number, context: Context?, isEarly: boolean?)
		local from: { [string]: Known? } = {}
		local found = { shows = {}, amounts = {}, passes = {}, picks = {}, stores = {}, keeps = {}, deletes = {}, hits = {}, kicks = {}, items = {}, values = {} }
		-- Anything the player picked: what they sent, or what was looked up using it.
		local chosen: { [string]: Params? } = {}
		local declared: { [string]: boolean } = {}
		local madeHere: { [string]: boolean? } = {}
		local isMain = func == script.main
		for index, name in func.params do
			local kind = func.types[index]
			declared[name] = true
			if (index > skip or name == "...") and name ~= "self" then
				chosen[name] = { [index] = true }
				if kind ~= "boolean" and kind ~= "Instance" and kind ~= "Player" and not Analysis.PLAYER_NAMES[string.lower(name)] then
					local text = if kind == "number" then nil elseif kind == "string" or hasWord(name, TEXT_WORDS) then "text" else "unknown"
					from[name] = { text = text, given = text, amount = text ~= "text", counts = text ~= "text", params = { [index] = true }, stored = {}, through = {}, after = {}, names = { [name] = true }, field = false }
				end
			end
		end
		local checks, types, objectAt, ownerIn = findChecks(func)
		-- Names for things that were stored earlier: "local target = job.target" keeps "target".
		local kept: { [string]: string? } = {}
		local function isOwned(name: string, index: number): boolean
			local part = ownerIn[name]
			return (checks[name] ~= nil and checks[name].owner == true) or (part ~= nil and index > part[1] and index < part[2])
		end
		-- Where the thing that ends at `at` was stored, such as "badUserId" for GetPlayerByUserId(report.badUserId).
		local function keptAs(at: number): string?
			if code(at) == ")" and code(at - 1) == "(" and code(at - 2) == "Clone" then
				at -= 4 -- job.tool:Clone()
			end
			while code(at) == ")" and opens[at] and opens[at] < at - 1 do
				at -= 1
			end
			if not isName(at) then
				return nil
			elseif code(at - 1) ~= "." then
				return if code(at - 1) ~= ":" then kept[code(at) :: string] else nil
			end
			local name, root = code(at) :: string, at
			while code(root - 1) == "." do
				root -= 2
			end
			local first = code(root) or ""
			if kept[first] and string.sub(kept[first] :: string, 1, 1) == "&" then
				return kept[first]
			end
			return if NOT_STORED[name] or NOT_DATA[first] or aliases[first] or not isName(root) then nil else name
		end
		-- "&Doomed" for Components.Doomed, Doomed() or "Doomed".
		local function markOf(first: number, last: number): string
			if tokens[first].kind == "string" and first == last then
				return "&" .. tokens[first].value
			end
			local at = if code(last) == ")" and opens[last] then opens[last] - 1 else last
			local name = if isName(at) and (at == first or code(at - 1) == ".") then code(at) :: string else ""
			return if string.find(name, "^%u") then "&" .. name else ""
		end
		-- Does this function compare the owner of something with anybody?
		local function comparesOwner(): boolean
			for at = func.first, func.last do
				if code(at) == "==" or code(at) == "~=" then
					for near = math.max(func.first, at - 6), math.min(func.last, at + 6) do
						if isName(near) and hasWord(code(near) :: string, OWNER_WORDS) then
							return true
						end
					end
				end
			end
			return false
		end
		local function isChosen(at: number): Params?
			while at >= func.first do
				local value = code(at)
				if value == ")" or value == "]" then
					local open = opens[at]
					if not open then
						return nil
					end
					for inner = open + 1, at - 1 do
						if chosen[code(inner) or ""] and code(inner - 1) ~= "." and code(inner - 1) ~= ":" then
							return chosen[code(inner) :: string]
						end
					end
					at = open - 1
					if not isName(at) then
						return nil
					end
				elseif not isName(at) then
					return if value == "..." then chosen["..."] else nil
				elseif code(at - 1) == "." or code(at - 1) == ":" then
					at -= 2
				else
					return chosen[value :: string]
				end
			end
			return nil
		end

		local function isFilter(index: number): boolean
			local name = code(index) :: string
			if name == "FilterStringAsync" or string.find(name, "^GetNonChatStringFor") or string.find(name, "^GetChatForUser") then
				return true
			end
			return code(index + 1) == "(" and Follow.callHas(callAt(index), "filters", file, context)
		end

		-- Where the value that ends at `last` is kept: "nickname" for pet.nickname, "names[]" for names[player].
		-- "?2" means the function's second parameter says where: profile[key] = value
		local function keyOf(last: number, isWrite: boolean?): string?
			if code(last) == "]" then
				local open = opens[last]
				if not open then
					return nil
				end
				local inner = tokens[open + 1]
				if inner.kind == "string" and open + 2 == last then
					return if NOT_STORED[inner.value] then nil else inner.value
				end
				local param = if isWrite and skip == 0 and isName(open + 1) then table.find(func.params, code(open + 1) :: string) else nil
				if param and not Analysis.PLAYER_NAMES[string.lower(func.params[param])] and (open + 2 == last or code(open + 2) == "[") then
					return "?" .. param
				end
				local holder = code(open - 1)
				local made = if holder and code(open - 2) ~= "." then assigned[holder] else nil
				if code(open - 2) == "." and SHARED[code(open - 3) or ""] then
					return "_G." .. holder :: string .. "[]"
				elseif made and SHARED[code(made.first) or ""] and made.last == made.first + 2 then
					return "_G." .. code(made.last) :: string .. "[]" -- local titles = _G.Titles
				end
				return if isName(open - 1) then holder :: string .. "[]" else nil
			end
			local name = code(last)
			if name == "Value" and code(last - 1) == "." and nameEnding(last - 2) then
				return nameEnding(last - 2) :: string .. ".Value"
			elseif name and code(last - 1) == "." and SHARED[code(last - 2) or ""] then
				return "_G." .. name
			end
			return if name and isName(last) and code(last - 1) == "." and not NOT_STORED[name] then name else nil
		end

		local function getterKey(name: string?, method: string?): string
			return `(){name or ""}.{method or ""}`
		end
		-- Which arguments of a call come back out of it: "local amount = whole(count)".
		local function handsBack(index: number): { [number]: Follow.Back }
			local call = callAt(index)
			local records, exact = Follow.candidates(call, file, context)
			local record = records[1]
			if exact and #records == 1 and call.name == "new" and call.receiver then
				-- Request.new(player, raw) makes an object out of whatever the player sent.
				local all = {}
				for param in record.params do
					all[param] = record.back and record.back[param] or { text = "unknown", amount = false, done = {}, stored = {} }
				end
				return all
			elseif not exact or #records ~= 1 or not record.back then
				return {}
			end
			local shift = Follow.shiftOf(call, record)
			if shift == 0 then
				return record.back
			end
			local moved = {}
			for param, back in record.back do
				moved[param - shift] = back
			end
			return moved
		end

		local function classify(first: number, last: number): Known?
			local result: Known = { text = nil, amount = false, params = {}, stored = {}, through = {}, after = {}, names = {}, field = false }
			local joins, filtered, any = false, false, false
			last = math.min(last, #tokens)
			-- In "{ seller = player, blurb = text }" only blurb is what the player sent.
			local literal, parts: Set = nil, {}
			local opening = if code(first) == "{" then first elseif code(first) == "setmetatable" and code(first + 2) == "{" then first + 2 else nil
			if opening then
				literal = values(opening + 1, endOf(opening) - 1)
			end
			local function partsAt(index: number, whole: Set?): Set
				for _, range in literal or {} do
					if index >= range.first and index <= range.last then
						return if isName(range.first) and code(range.first + 1) == "=" then { [code(range.first) :: string] = true } else { ["*"] = true }
					end
				end
				return whole or { ["*"] = true }
			end
			local got = nil -- what a getter hands out, such as Mottos.get(player)
			-- The names and limits of the parts that didn't come from the player.
			local others: Set, otherDone: Set? = {}, nil
			-- For each bracket we are inside: can text, or an amount, come back out of it?
			local around: { { last: number, text: boolean, unknown: boolean, amount: boolean, done: Set, stored: Set?, isText: boolean?, asks: Call?, parts: Set? } } = {}
			-- Arguments that a helper hands back, so what goes in also comes out.
			local starts: { [number]: any } = {}
			for index = first, last do
				while #around > 0 and index >= around[#around].last do
					table.remove(around)
				end
				if starts[index] then
					table.insert(around, starts[index])
				end
				local value, token = code(index), tokens[index]
				local outer = around[#around] or { last = 0, text = true, unknown = true, amount = true, done = {} }
				if value == "(" or value == "[" then
					local caller = tokens[index - 1]
					local follows = index > first and caller ~= nil and ((caller.kind == "name" and not NOT_OPERANDS[caller.value]) or caller.value == ")" or caller.value == "]")
					local inner = { last = endOf(index), text = outer.text, unknown = outer.unknown, amount = outer.amount, done = outer.done, parts = outer.parts }
					if follows and value == "[" then
						inner.text, inner.unknown, inner.amount = false, false, false
					elseif follows then
						inner.unknown = outer.unknown and keepsText(index - 1)
						inner.amount = outer.amount and KEEPS_AMOUNT[caller.value] == true
						if caller.value == "min" or caller.value == "max" then
							inner.done = table.clone(outer.done)
							inner.done[if caller.value == "min" then "limit" else "sign"] = true
						end
						if caller.value == "tonumber" or caller.value == "type" or caller.value == "typeof" or LOOKS_UP[caller.value] then
							inner.text, inner.unknown = false, false
						end
						if value == "(" and caller.kind == "name" and not inner.unknown and not inner.amount and inner.last > index + 1 then
							local call = callAt(index - 1)
							if isEarly and call.module and not Follow.candidates(call, file, nil)[1] and #around < 6 then
								-- That script may not have been read yet, so ask later whether the value comes back out.
								for position, range in values(index + 1, inner.last - 1) do
									local asks = table.clone(call)
									asks.argument = position
									starts[range.first] = { last = range.last + 1, text = outer.text, unknown = outer.unknown, amount = outer.amount, done = outer.done, asks = asks }
								end
							end
							for position, given in handsBack(index - 1) do
								local range = values(index + 1, inner.last - 1)[position]
								if range then
									local done = table.clone(outer.done)
									for kind in given.done do
										done[kind] = true
									end
									starts[range.first] = {
										last = range.last + 1, text = outer.text, unknown = outer.unknown and given.text ~= nil, amount = outer.amount and given.amount,
										done = done, stored = given.stored, isText = given.text == "text", parts = given.parts,
									}
								end
							end
						end
					end
					table.insert(around, inner)
				end
				if isName(index) and code(index + 1) == "(" then
					if isFilter(index) then
						filtered = true
					elseif not keepsText(index) and not KEEPS_AMOUNT[value :: string] then
						local call = callAt(index)
						if not context then
							table.insert(result.through, call)
							table.insert(result.after, call)
						end
						local records, exact = Follow.candidates(call, file, context)
						for _, record in records do
							if record.leakLine then
								result.leak = { file = record.file, line = record.leakLine }
							end
						end
						-- "Mottos.get(player)" may hand out something that was stored earlier.
						local holder = call.receiver
						local isOther = if holder then holder == "self" or aliases[holder] ~= nil or madeBy[holder] ~= nil else call.module ~= nil
						local isGetter = if #records == 0 then isEarly and isOther and call.name ~= "new" else exact and #records == 1 and records[1].file == file and records[1].gives
						if isGetter and not LOOKS_UP[call.name] and not CONNECTS[call.name] and (outer.unknown or outer.amount) then
							got = got or { text = false, amount = false, stored = {} }
							got.text = got.text or outer.unknown
							got.amount = got.amount or outer.amount
							got.stored[getterKey(call.module or file.module, if call.receiver or #records == 1 then call.name else nil)] = true
						end
					end
				elseif isName(index) and string.find(value :: string, "^GetNonChatStringFor") then
					filtered = true
				end
				if value == ".." or value == "tostring" or value == "format" or token.joined then
					joins = true
				end
				local previous = code(index - 1)
				if (isName(index) or value == "...") and previous ~= "." and previous ~= ":" and previous ~= "#" and not (inTable[index] and code(index + 1) == "=") then
					local known = from[value :: string]
					local field, lastField, cursor = nil, nil, index
					while code(cursor + 1) == "." and isName(cursor + 2) do
						cursor += 2
						field = field or code(cursor)
						lastField = code(cursor)
						if known and Analysis.PLAYER_NAMES[string.lower(lastField :: string)] then
							known = nil -- request.player.Name comes from Roblox
						end
					end
					if known and next(known.params) and code(cursor + 1) == ":" and GIVES_PART[code(cursor + 2) or ""] and code(cursor + 3) == "(" and tokens[cursor + 4] and tokens[cursor + 4].kind == "string" and code(cursor + 5) == ")" then
						lastField = tokens[cursor + 4].value -- request:Get("amount")
						field = lastField
						cursor += 5
					elseif known and field and known.parts and not known.parts[field] then
						known = nil
					end
					-- The place this value may have been kept in earlier, if it isn't the parameter itself.
					local key: string? = nil
					local finish = cursor
					while code(finish + 1) == "[" and endOf(finish + 1) < last + 1 do
						finish = endOf(finish + 1)
						while code(finish + 1) == "." and isName(finish + 2) do
							finish += 2
						end
					end
					if value ~= "..." and not NOT_DATA[value :: string] and not functionNamed[value :: string] and not aliases[value :: string] or finish > index then
						local after = code(finish + 1)
						if after ~= "(" and (after ~= ":" or keepsText(finish + 2)) and not NOT_DATA[value :: string] then
							if finish > index then
								key = keyOf(finish)
							elseif not known and fills[value :: string] then
								key = value :: string .. "[]"
							elseif not known and topLocals[value :: string] and not declared[value :: string] then
								key = "$" .. value :: string
							end
						end
					end
					if not known and key then
						local plain = string.gsub(key, "[%[%]%$]", "")
						known = { text = if hasWord(plain, TEXT_WORDS) then "text" else "unknown", amount = true, params = {}, stored = {}, through = {}, after = {}, names = { [value :: string] = true }, field = true }
					end
					-- A comparison gives yes or no, not the value itself.
					local compared = code(finish + 1) == "==" or code(finish + 1) == "~=" or previous == "==" or previous == "~="
					if known and not compared then
						local path = value :: string
						for inner = index + 1, cursor do
							path ..= tokens[inner].value
						end
						local text = known.text
						if text and text ~= "text" and field then
							if OBJECT_FIELDS[lastField :: string] and types[value :: string] ~= "table" then
								text = nil
							elseif hasWord(field :: string, TEXT_WORDS) or hasWord(lastField :: string, TEXT_WORDS) then
								text = "text"
							end
						end
						if types[path] == "string" and text then
							text = "text"
						elseif types[path] == "number" or types[path] == "boolean" then
							text = nil
						end
						for name in known.names do
							if checks[name] and checks[name].listed then
								text = nil
							end
						end
						if known.cleaned and field and known.cleaned[field] == true then
							text = nil
						end
						if text == "text" and not outer.text or text == "unknown" and not outer.unknown then
							text = nil
						end
						-- "item.Price.Value" is only trustworthy if the item is a real object, not a table made to look like one.
						local sent = lastField == "Value" and next(known.params) ~= nil
						local real = sent and (objectAt[value :: string] or math.huge) < index
						local amount = known.amount and outer.amount and not real and code(cursor + 1) ~= ":" and (code(cursor + 1) ~= "[" or key ~= nil)
						if text or amount then
							any = true
							if text and outer.isText then
								text = "text"
							end
							for stored in outer.stored or {} do
								result.stored[stored] = true
							end
							if outer.asks and (amount or text ~= "text") then
								local asks = table.clone(outer.asks)
								asks.certain = text == "text"
								table.insert(result.through, asks)
								table.insert(result.after, asks)
							end
							result.text = if text == "text" or result.text == "text" then "text" else text or result.text
							if next(known.params) then
								-- Which parts of the table the player sent: action.name is "name", and "*" is all of it.
								result.fields = result.fields or {}
								local all = if known.fields and not (known.fields["*"] and field) then known.fields else { [if field and code(cursor + 1) ~= "[" then field else "*"] = true }
								for part in all do
									(result.fields :: Set)[part] = true
								end
								if known.cleaned and not field then
									result.cleaned = known.cleaned
								end
							end
							if text and next(known.params) then
								local given = if known.given and text == "text" and not (known.text == "text" and known.given ~= "text") then "text" else known.given
								result.given = if given == "text" or result.given == "text" then "text" else given or result.given
							end
							result.amount = result.amount or amount
							result.sent = result.sent or known.sent or (amount and sent)
							result.leak = result.leak or known.leak
							if next(known.params) then
								for part in partsAt(index, if outer.parts then outer.parts elseif not field and code(cursor + 1) ~= "[" then known.parts else nil) do
									parts[part] = true
								end
							end
							if amount then
								-- Only keep a limit that covers every part of what the player sent.
								local isGiven = known.counts == true and next(known.params) ~= nil
								local before = if isGiven then result.done else otherDone
								local done = {}
								for _, kind in { "limit", "sign" } do
									local has = outer.done[kind] or (known.done ~= nil and known.done[kind])
									done[kind] = if has and (before == nil or before[kind]) then true else nil
								end
								if isGiven then
									result.done, result.counts = done, true
								else
									otherDone = done
								end
							end
							result.field = result.field or known.field or field ~= nil or code(cursor + 1) == "["
							for param in known.params do
								result.params[param] = true
							end
							for stored in known.stored do
								result.stored[stored] = true
							end
							if key then
								result.stored[key] = true
							end
							table.move(known.through, 1, #known.through, #result.through + 1, result.through)
							if not key then
								table.move(known.after, 1, #known.after, #result.after + 1, result.after)
							end
							for name in known.names do
								(if next(known.params) then result.names else others)[name] = true
							end
						end
					end
				end
			end
			result.parts = if next(parts) and not parts["*"] then parts else nil
			if not next(result.params) then
				result.names, result.done = others, otherDone
			end
			if got and not next(result.params) then
				-- Only when the player's own input isn't in there too, because that says more.
				any = true
				result.text = result.text or (if got.text then "unknown" else nil)
				result.amount = result.amount or got.amount
				result.done = {}
				for stored in got.stored do
					result.stored[stored] = true
				end
				table.clear(result.after)
			end
			if filtered then
				result.text, result.given = nil, nil
				result.amount, result.counts = false, false
			elseif result.text and joins then
				result.text = "text"
				result.given = if result.given then "text" else nil
			end
			return if any and (result.text or result.amount) then result else nil
		end

		local function checksOf(known: Known, index: number): Set
			local all = table.clone(known.done or {})
			for name in known.names do
				for kind in checks[name] or {} do
					if kind == "open" then
						all.open = if checks[name].closed then nil else (checks[name] :: any).open
					elseif kind ~= "object" or (objectAt[name] or 0) < index then
						all[kind] = true
					end
				end
			end
			return all
		end
		local function show(index: number, known: Known)
			table.insert(found.shows, { index = index, known = known })
		end
		local function amount(index: number, known: Known, need: string, keyed: boolean?)
			need = if known.sent then "object" else need
			if known.amount and not checksOf(known, index)[need] then
				table.insert(found.amounts, { index = index, known = known, need = need, keyed = keyed == true })
			end
		end
		local function store(index: number, key: string?, known: Known?)
			if key and known and next(known.params) then
				local plain = string.gsub(key, "[%[%]%$]", "")
				if known.text == "unknown" and hasWord(plain, TEXT_WORDS) then
					known = table.clone(known)
					known.text = "text"
				end
				table.insert(found.stores, { index = index, key = key, known = known, checks = checksOf(known, index) })
			end
		end
		-- Something the player picked is put away: { target = structure } or job.target = structure
		local function keep(index: number, key: string?, last: number)
			local picked = isChosen(last)
			if picked and key and code(last) ~= ")" then
				local root = last
				while code(root - 1) == "." do
					root -= 2
				end
				table.insert(found.keeps, { index = index, key = key, params = picked, checks = if isOwned(code(root) or "", index) then { owner = true } else {} })
			end
		end
		-- "if count > self.left then return end": is this amount compared with the thing it is taken from?
		local function isBalance(known: Known, balance: string): boolean
			for at = func.first, func.last do
				local value = code(at)
				if value == "<" or value == ">" or value == "<=" or value == ">=" then
					local sides = { { false, false }, { false, false } }
					for side, step in { -1, 1 } do
						local cursor = at + step
						while cursor > func.first and cursor < func.last and not (isName(cursor) and NOT_OPERANDS[code(cursor) :: string] and code(cursor) ~= "or") and math.abs(cursor - at) < 14 do
							local name = if isName(cursor) then code(cursor) :: string else ""
							sides[side][1] = sides[side][1] or known.names[name] == true
							sides[side][2] = sides[side][2] or name == balance
							cursor += step
						end
					end
					if (sides[1][1] and sides[2][2]) or (sides[1][2] and sides[2][1]) then
						return true
					end
				end
			end
			return false
		end
		-- Is this name inside a smaller function that ends before the script checks that it worked?
		local function mayKeepOld(index: number): boolean
			local inner = nil
			for _, other in functions do
				if other.start > func.start and other.start < index and other.last > index then
					inner = other
				end
			end
			if not inner or not runsInPlace(inner) then
				return false
			end
			for cursor = inner.last + 1, math.min(inner.last + 30, func.last) do
				if code(cursor) == "return" then
					return code(cursor - 1) ~= "then" and tokens[cursor - 1].kind ~= "string" and code(cursor - 1) ~= ")"
				end
			end
			return true
		end

		local index = func.first - 1
		while index < func.last do
			index += 1
			if isMain and functionAt[index] then
				index = functionAt[index].last
				continue
			end
			local value = code(index)
			if value == "=" and inTable[index] then
				-- create("TextLabel", { Text = text }) or table.insert(queue, { message = text })
				local range = if isName(index - 1) or code(index - 1) == "]" then values(index + 1, func.last)[1] else nil
				local known = if range then classify(range.first, range.last) else nil
				if range and isName(index - 1) and not NOT_STORED[code(index - 1) :: string] then
					keep(index, code(index - 1), range.last)
				end
				if known then
					local name = code(index - 1)
					if known.amount and isName(index - 1) and Analysis.isMoney(name :: string) then
						-- { coins = state.coins + action.amount }
						for at = range.first + 1, range.last - 1 do
							if code(at) == name and code(at - 1) == "." and (code(at + 1) == "+" or code(at + 1) == "-") then
								amount(index, known, if code(at + 1) == "-" then "sign" else "limit")
								break
							end
						end
					elseif known.amount and name == "]" and opens[index - 1] and file.module and (hasWord(file.module, WALLET_WORDS) or Analysis.isMoney(file.module)) then
						-- In a script about wallets: { [action.userId] = state[action.userId] + worth }
						local first = opens[index - 1] :: number
						for at = range.first + 1, range.last - 1 do
							if code(at) == "]" and opens[at] and at - (opens[at] :: number) == index - 1 - first and (code(at + 1) == "+" or code(at + 1) == "-") then
								local same = true
								for step = 1, index - 2 - first do
									same = same and code(first + step) == code((opens[at] :: number) + step)
								end
								if same then
									amount(index, known, if code(at + 1) == "-" then "sign" else "limit")
									break
								end
							end
						end
					end
					if name == "Text" and known.text == "text" then
						show(index, known)
					elseif name ~= "]" and not NOT_STORED[name :: string] then
						store(index, name, known)
					end
				end
			elseif value == "=" or value == "..=" or value == "+=" or value == "-=" or value == "*=" then
				-- Find every name on the left, so "local a, b = x, y" is matched up correctly.
				local targets, cursor = { index - 1 }, index - 1
				while isName(cursor) and code(cursor - 1) == "," and isName(cursor - 2) do
					cursor -= 2
					table.insert(targets, 1, cursor)
				end
				local isLocal = code(targets[1] - 1) == "local"
				local ranges = values(index + 1, func.last)
				local adds = value == "+=" or value == "-=" or value == "*="
				for position, target in targets do
					local range = ranges[math.min(position, #ranges)]
					local known = if range then classify(range.first, range.last) else nil
					-- With "local player, text = ..." the first one is the player Roblox passes in.
					if range and code(range.first) == "..." and range.first == range.last and func.params[1] == "..." and position == 1 and skip > 0 then
						known = nil
					end
					local open = if code(target) == "]" then opens[target] else nil
					if open or code(target - 1) == "." then
						-- A property: label.Text, label["Text"] or data[stat].
						local inner = if open then tokens[open + 1] else nil
						local name = if inner then (if inner.kind == "string" and open + 2 == target then inner.value else "") else code(target) :: string
						if range and not open and value == "=" and (name == "Value" or not NOT_STORED[name]) then
							keep(index, if name == "Value" then keyOf(target) else name, range.last)
						end
						if name == "Value" and not open and isName(target - 2) and code(target - 3) ~= "." and chosen[code(target - 2) :: string] then
							table.insert(found.values, { index = index, params = chosen[code(target - 2) :: string] })
						end
						-- "action.name = Filter.clean(action.name)" makes only that part safe.
						local owner = if not open and code(target - 1) == "." and code(target - 3) ~= "." then from[code(target - 2) or ""] else nil
						if owner and value == "=" and next(owner.params) and hasWord(name, TEXT_WORDS) then
							local part = table.clone(owner :: any)
							part.cleaned = table.clone(owner.cleaned or {})
							part.cleaned[name] = if not known or not known.given then true elseif #known.through > 0 then known.through else nil
							from[code(target - 2) :: string] = part
						end
						if known and value == "=" and next(known.params) then
							-- "self.fields[key] = value" puts it in a table that was made here.
							local at, part = target, "*"
							while code(at) == "]" and opens[at] or isName(at) and code(at - 1) == "." do
								part = if code(at) == "]" then "*" else code(at) :: string
								at = if code(at) == "]" then opens[at] - 1 else at - 2
							end
							local holder = code(at) or ""
							local before = from[holder]
							if madeHere[holder] and (not before or next(before.params) and #known.through == 0 and #before.through == 0) then
								local whole = table.clone((before or known) :: any)
								if before then
									whole.params = table.clone(before.params)
									for param in known.params do
										whole.params[param] = true
									end
									whole.text, whole.given = before.text or known.text, before.given or known.given
									whole.amount, whole.counts = before.amount or known.amount, before.counts or known.counts
									whole.done = nil
								end
								whole.names, whole.field, whole.fields = { [holder] = true }, true, { ["*"] = true }
								whole.parts = if before and not before.parts then nil else table.clone(if before then before.parts :: Set else {})
								if whole.parts and part ~= "*" then
									whole.parts[part] = true
								else
									whole.parts = nil
								end
								from[holder] = whole
							end
						end
						if known and not adds then
							if (name == "Text" and known.text) or ((name == "Value" or name == "DisplayName") and known.text == "text") then
								show(index, known)
							else
								store(index, keyOf(target, true), known)
							end
						end
						if known and known.amount and value ~= "..=" then
							local money = name == "Health" or Analysis.isMoney(name)
							local keyed = false
							if open then
								money = money or pathIsMoney(open - 1) or (adds and skip > 0 and chosen[code(open + 1) or ""] ~= nil)
								-- "profile[key] = profile[key] + amount" is about money if the caller says so.
								if not money and isName(open + 1) and open + 2 == target and table.find(func.params, code(open + 1) :: string) then
									money, keyed = skip == 0, true
								end
							elseif name == "Value" then
								money = money or pathIsMoney(target - 1)
							end
							local takesAway = value == "-="
							for at = range.first, range.last do
								takesAway = takesAway or (code(at) == "-" and from[code(at + 1) or ""] ~= nil)
							end
							if not money and takesAway then
								money = isBalance(known, (if open then code(open - 1) else name) or "")
							end
							if money then
								amount(index, known, if takesAway then "sign" else "limit", keyed)
							end
						end
						if name == "Health" and not open and isChosen(target - 2) then
							table.insert(found.hits, { index = index, params = isChosen(target - 2) })
						elseif name == "Parent" and not open and range and (isChosen(target - 2) or keptAs(target - 2)) then
							local isBackpack = false
							for at = range.first, range.last do
								local place = tokens[at].value
								isBackpack = isBackpack or place == "Backpack" or place == "StarterGear" or (isName(at) and (string.lower(place) == "backpack" or paths[place] == "Backpack"))
							end
							if isBackpack then
								table.insert(found.items, { index = index, params = isChosen(target - 2) or {}, key = keptAs(target - 2) })
							end
						end
					elseif isName(target) then
						local name = code(target) :: string
						if value == "=" then
							local before = from[name]
							madeHere[name] = isLocal and range ~= nil and (code(range.first) == "{" or code(range.first) == "setmetatable") or nil
							if isLocal then
								declared[name] = true
							elseif topLocals[name] and not declared[name] then
								store(index, "$" .. name, known)
							end
							if known then
								-- What the code checks about the new name counts for this value as well.
								known = table.clone(known :: any)
								known.names = table.clone(known.names)
								known.names[name] = true
							end
							if known or not (before and before.text and mayKeepOld(index)) then
								from[name] = known
							end
							chosen[name] = if range then isChosen(range.last) else nil
							kept[name] = if range then keptAs(range.last) else nil
						elseif known and not from[name] then
							from[name] = known
						end
					end
				end
			elseif value == "for" and isName(index) then
				-- "for _, line in data.lines do": what comes out is still player input.
				local cursor, names = index + 1, {}
				while isName(cursor) and code(cursor) ~= "in" do
					table.insert(names, code(cursor) :: string)
					cursor += if code(cursor + 1) == "," then 2 else 1
				end
				if code(cursor) == "in" then
					local last = cursor + 1
					while last < func.last and code(last + 1) ~= "do" do
						last += 1
					end
					local known = classify(cursor + 1, last)
					local picked = isChosen(last)
					local open, marks = if code(last) == ")" then opens[last] else nil, ""
					if open and isName(open - 1) and LOOKS_FOR[string.lower(code(open - 1) :: string)] then
						for _, range in values(open + 1, last - 1) do
							marks ..= markOf(range.first, range.last)
						end
						picked = nil
					end
					for _, name in names do
						declared[name] = true
						chosen[name] = picked
						kept[name] = if marks ~= "" then marks else nil
						from[name] = if known then { text = known.text, given = known.given, amount = known.amount, counts = known.counts, params = known.params, stored = known.stored, through = known.through, after = known.after, names = known.names, field = true } else nil
					end
				end
			elseif value == "return" and not isMain and (skip == 0 or func.record.own.filters) then
				local range = values(index + 1, func.last)[1]
				local known = if range then classify(range.first, range.last) else nil
				local asks = false
				for _, call in if known then known.through else {} do
					asks = asks or call.argument ~= nil
				end
				if known and skip == 0 and returnsFrom[index] == func and next(known.stored) then
					func.record.gives = true
					for stored in known.stored do
						file.readers[stored] = file.readers[stored] or {}
						table.insert(file.readers[stored], { file = file, kind = "return", need = "", line = tokens[index].line, through = known.after, key = getterKey(module, if file.whole == func.record then nil else func.name) })
					end
				end
				if known and skip == 0 and not asks and returnsFrom[index] == func then
					local back = func.record.back or {}
					func.record.back = back
					local done = checksOf(known, index)
					for param in known.params do
						local before = back[param]
						if before then
							for kind in before.done do
								before.done[kind] = done[kind]
							end
							before.text = if before.text == "text" then "text" else known.given or before.text
							before.amount = before.amount or known.counts == true
							if before.parts and known.parts then
								before.parts = table.clone(before.parts)
								for part in known.parts do
									before.parts[part] = true
								end
							else
								before.parts = nil
							end
						else
							back[param] = { text = known.given, amount = known.counts == true, done = { sign = done.sign, limit = done.limit }, stored = table.clone(known.stored), parts = known.parts }
						end
					end
				end
				-- "if not ok then return text end": the filter failed, so the raw text comes out.
				if func.record.own.filters and not func.record.leakLine and known and known.text and next(known.params) then
					local isEmptyCheck = false
					if code(index - 1) == "then" then
						for back = index - 1, math.max(func.first, index - 20), -1 do
							isEmptyCheck = isEmptyCheck or code(back) == "#" or (tokens[back].kind == "string")
							if code(back) == "if" then
								break
							end
						end
					end
					if not isEmptyCheck then
						func.record.leakLine = tokens[index].line
					end
				end
			elseif (isName(index) and not functionAt[index - 1] and code(index - 1) ~= "function" or value == "]" and opens[index] and isName(opens[index] - 1)) and code(index + 1) == "(" then
				local arguments = values(index + 2, endOf(index + 1) - 1)
				local isMethod = code(index - 1) == ":"
				local deleted = nil
				if isMethod and DELETES[value :: string] and isName(index - 2) and code(index - 3) ~= "." then
					deleted = code(index - 2)
				elseif isMethod and value == "AddItem" and arguments[1] and arguments[1].first == arguments[1].last then
					deleted = code(arguments[1].first)
				end
				if deleted and chosen[deleted] and not isOwned(deleted, index) and table.find(func.params, deleted) then
					table.insert(found.deletes, { index = index, params = chosen[deleted] })
				elseif isMethod and DELETES[value :: string] then
					local key = keptAs(index - 2)
					local isMark = key ~= nil and string.sub(key, 1, 1) == "&"
					if key and not (if isMark then comparesOwner() else func.record.own.owner) and not (isName(index - 2) and isOwned(code(index - 2) :: string, index)) then
						table.insert(found.deletes, { index = index, params = {}, key = key })
					end
				end
				if isMethod and value == "Kick" and isChosen(index - 2) then
					table.insert(found.kicks, { index = index, params = isChosen(index - 2), key = keptAs(index - 2) })
				elseif isMethod and value == "Kick" and keptAs(index - 2) then
					table.insert(found.kicks, { index = index, params = {}, key = keptAs(index - 2) })
				elseif isMethod and value == "BanAsync" then
					local picked: Params? = nil
					for at = index + 2, endOf(index + 1) do
						picked = picked or (if isName(at) then chosen[code(at) :: string] else nil)
					end
					table.insert(found.kicks, { index = index, params = picked })
				elseif isMethod and value == "TakeDamage" then
					local picked, key = isChosen(index - 2), keptAs(index - 2)
					if picked or key and string.sub(key, 1, 1) == "&" then
						table.insert(found.hits, { index = index, params = picked or {}, key = if picked then nil else key })
					end
				end
				if isMethod and MARKS[string.lower(value :: string)] and #arguments >= 2 then
					local first = arguments[1]
					local picked = isChosen(first.last)
					for position = 2, if picked then #arguments else 0 do
						local mark = markOf(arguments[position].first, arguments[position].last)
						if mark ~= "" then
							local root = first.last
							while code(root - 1) == "." do
								root -= 2
							end
							table.insert(found.keeps, { index = index, key = mark, params = picked :: Params, checks = if isOwned(code(root) or "", index) then { owner = true } else {} })
						end
					end
				end
				if isMethod and (value == "FireAllClients" or value == "FireClient" or value == "SetAttribute") then
					local first = if value == "FireAllClients" then 1 else 2
					-- Sending a player's own text back to them is fine.
					local toSelf = value == "FireClient" and arguments[1] and arguments[1].first == arguments[1].last and code(arguments[1].first) == func.params[1]
					for position = first, #arguments do
						local known = classify(arguments[position].first, arguments[position].last)
						-- What goes through a remote called "chat" is almost certainly text, whatever its name.
						local isChat = value ~= "SetAttribute" and isName(index - 2) and hasWord(code(index - 2) :: string, { "chat", "message" })
						if known and (known.text == "text" or (known.text and (isChat or not next(known.params)))) and not toSelf then
							show(index, known)
						elseif known and known.text and (next(known.stored) or (skip == 0 and value == "FireAllClients")) and not toSelf then
							-- It isn't clear that this is text, unless some script stores or sends text here.
							table.insert(found.shows, { index = index, known = known, maybe = true })
						end
						local attribute = tokens[index + 2]
						if known and value == "SetAttribute" then
							if attribute.kind == "string" and Analysis.isMoney(attribute.value) then
								amount(index, known, "limit")
							elseif skip == 0 and isName(index + 2) and code(index + 3) == "," and table.find(func.params, code(index + 2) :: string) then
								amount(index, known, "limit", true)
							end
						end
					end
				elseif isMethod and value == "TakeDamage" and arguments[1] then
					local known = classify(arguments[1].first, arguments[1].last)
					if known then
						amount(index, known, "limit")
					end
				elseif value == "insert" and code(index - 2) == "table" and #arguments >= 2 then
					local last = arguments[1].last
					store(index, if isName(last) then code(last) :: string .. "[]" else nil, classify(arguments[#arguments].first, arguments[#arguments].last))
				elseif not keepsText(index) then
					local call = callAt(index)
					for position, range in arguments do
						local known = classify(range.first, range.last)
						-- "..." fills this argument and the ones after it. The first is the player if it comes from Roblox.
						local isRest = code(range.first) == "..." and range.first == range.last
						local start = if isRest and func.params[1] == "..." and skip > 0 then position + 1 else position
						local finish = if isRest then position + 6 else position
						if known then
							for argument = start, finish do
								table.insert(found.passes, { index = index, call = call, argument = argument, known = known, checks = checksOf(known, index) })
							end
						end
						local picked = isChosen(range.last)
						if picked then
							local root = range.last
							while code(root - 1) == "." do
								root -= 2
							end
							local proof = checks[code(root) or ""] or {}
							if not proof.owner and isOwned(code(root) or "", index) then
								proof = table.clone(proof)
								proof.owner = true
							end
							for argument = start, finish do
								table.insert(found.picks, { index = index, call = call, argument = argument, params = picked, checks = proof })
							end
						end
					end
				end
			end
		end
		found.cleaned = if func.params[1] and from[func.params[1]] then (from[func.params[1]] :: any).cleaned else nil
		return found
	end

	return script
end

-- Fills in what each function does with its parameters, so other functions can ask.
function Analysis.recordFlows(script, context: Context?, isEarly: boolean?)
	local file: File = script.file
	local function read(sink, kind: string, need: string)
		for key in sink.known.stored do
			file.readers[key] = file.readers[key] or {}
			table.insert(file.readers[key], { file = file, kind = kind, need = need, line = script.tokens[sink.index].line, through = sink.known.after })
		end
	end
	-- Middleware of a store: function(nextDispatch) return function(action) ... end end
	local isMiddleware = false
	for _, func in script.functions do
		local first = string.lower(func.params[1] or "")
		isMiddleware = isMiddleware or string.find(first, "^_?next") ~= nil or first == "dispatch"
	end
	local function eachFunc(func)
		local record: Record = func.record
		local function finish(kind: string, params, need: string, index: number, keyed: boolean, through, maybe: boolean?, fields)
			for param in params or {} do
				record.ends[kind] = record.ends[kind] or {}
				record.ends[kind][param] = record.ends[kind][param] or {}
				table.insert(record.ends[kind][param], { need = need, line = script.tokens[index].line, keyed = keyed, through = through, maybe = maybe, fields = fields })
			end
		end
		local found = script.trace(func, 0, context, isEarly)
		for part, how in if isMiddleware and found.cleaned then found.cleaned else {} do
			file.cleans[part] = how
		end
		for _, sink in found.shows do
			finish("text", sink.known.params, "text", sink.index, false, sink.known.through, sink.maybe, sink.known.fields)
			read(sink, "text", "text")
		end
		for _, sink in found.amounts do
			finish("amount", if sink.known.counts then sink.known.params else nil, sink.need, sink.index, sink.keyed, sink.known.through, nil, sink.known.fields)
			if not sink.keyed then
				read(sink, "amount", sink.need)
			end
		end
		for kind, list in { hit = found.hits, kick = found.kicks, item = found.items, delete = found.deletes, value = found.values } do
			for _, sink in list do
				local need = if kind == "delete" then "owner" else kind
				finish(kind, sink.params, need, sink.index, false, nil)
				local keys = {}
				for mark in string.gmatch(sink.key or "", "&[^&]+") do
					table.insert(keys, mark)
				end
				if sink.key and #keys == 0 then
					keys = { sink.key }
				end
				for _, key in keys do
					file.readers[key] = file.readers[key] or {}
					table.insert(file.readers[key], { file = file, kind = kind, need = need, line = script.tokens[sink.index].line, through = nil, record = record })
				end
			end
		end
		local function keyParam(key: string): number?
			return tonumber(string.match(key, "^%?(%d+)$"))
		end
		for _, item in found.keeps do
			for param in item.params do
				table.insert(record.stores, { key = item.key, param = param, kind = "pick", line = script.tokens[item.index].line, checks = item.checks })
			end
		end
		for _, pass in found.passes do
			for key in pass.known.stored do
				file.readers[key] = file.readers[key] or {}
				table.insert(file.readers[key], { file = file, kind = "pass", need = "", line = script.tokens[pass.index].line, through = pass.known.after, call = pass.call, argument = pass.argument, text = pass.known.text ~= nil, certain = pass.known.text == "text", amount = pass.known.amount, checks = pass.checks })
			end
			for param in pass.known.params do
				for _, kind in { "text", "amount" } do
					if (kind == "text" and pass.known.given) or (kind == "amount" and pass.known.counts) then
						table.insert(record.passes, { call = pass.call, argument = pass.argument, param = param, kind = kind, line = script.tokens[pass.index].line, checks = pass.checks, through = pass.known.through, certain = kind == "text" and pass.known.given == "text", fields = pass.known.fields, cleaned = pass.known.cleaned })
					end
				end
			end
		end
		for _, pass in found.picks do
			for param in pass.params do
				table.insert(record.passes, { call = pass.call, argument = pass.argument, param = param, kind = "pick", line = script.tokens[pass.index].line, checks = pass.checks })
			end
		end
		for _, store in found.stores do
			for param in store.known.params do
				-- "blurb = Tidy.clean(raw)" is text if it turns out that Tidy.clean works on text.
				local unsure = false
				for _, call in store.known.through do
					unsure = unsure or (call.argument ~= nil and store.known.text == "unknown" and not keyParam(store.key))
				end
				for _, kind in { "text", "amount" } do
					if (kind == "text" and (store.known.text == "text" or (store.known.text and keyParam(store.key)) or unsure)) or (kind == "amount" and store.known.counts) then
						table.insert(record.stores, { unsure = unsure and kind == "text", key = store.key, keyParam = keyParam(store.key), param = param, kind = kind, line = script.tokens[store.index].line, checks = store.checks, through = store.known.through, fields = store.known.fields })
					end
				end
			end
		end
	end
	for _, func in script.functions do
		eachFunc(func)
		-- A filter that can hand back the raw text can't be trusted.
		if func.record.leakLine then
			func.record.own.filters = nil
		end
	end
	eachFunc(script.main)
end

local function addAll(into: { [string]: { any } }, from: { [string]: { any } })
	for key, list in from do
		into[key] = into[key] or {}
		table.move(list, 1, #list, #into[key] + 1, into[key])
	end
end

-- Remembers a script's functions so checks in other scripts can follow calls into it.
function Analysis.collect(source: string, context: Context, module: string?, where: string?, target: any)
	local script = Analysis.analyze(source, module, where, target)
	Analysis.recordFlows(script, nil, true)
	script.findGuards(nil)
	local file: File = script.file
	for _, func in script.functions do
		local record: Record = func.record
		-- Functions that change a store: function(state, action).
		local first = string.lower(func.params[1] or "")
		if #func.params >= 2 and (first == "state" or first == "_state") then
			record.slice = script.mentions.createProducer and script.inTable[func.start] == true
			file.reduces = true
			table.insert(context.reducers, record)
		end
		if func.name then
			context.byName[func.name] = context.byName[func.name] or {}
			table.insert(context.byName[func.name], record)
			if SHARED[func.owner or ""] then
				local all = context.byModule._G or {}
				context.byModule._G = all
				all[func.name] = all[func.name] or {}
				table.insert(all[func.name], record)
			end
			if module then
				local names = context.byModule[module] or {}
				context.byModule[module] = names
				names[func.name] = names[func.name] or {}
				table.insert(names[func.name], record)
			end
		end
		if record.registers and func.name then
			context.registrars[func.name] = true
		end
	end
	if module then
		context.files[module] = context.files[module] or {}
		table.insert(context.files[module], file)
		if context.byModule[module] then
			context.lowerNames[string.lower(module)] = module
		end
	end
	addAll(context.listeners, file.listeners)
	addAll(context.readers, file.readers)
	for name in file.requires do
		context.required[name] = true
	end
	for part, how in file.cleans do
		context.cleaned[part] = { how = how, file = file }
	end
	for _, name in { "Subscribe", "subscribe", "changed", "Changed", "GetState", "getState", "useSelector", "useRootSelector", "observe" } do
		file.watches = file.watches or script.mentions[name] == true
	end
	for base in file.extends do
		context.children[base] = context.children[base] or {}
		table.insert(context.children[base], file)
	end
	for name in script.guardedNames do
		context.protected[name] = true
	end
	context.safe = nil
	-- Lines that use a DataStore without catching errors on the spot.
	for index = 1, if script.mentions.GetDataStore or script.mentions.GetOrderedDataStore then #script.tokens else 0 do
		if STORE_CALLS[script.code(index) or ""] and script.code(index - 1) == ":" and script.code(index + 1) == "(" then
			local inner = nil
			for _, func in script.functions do
				if index >= func.first and index <= func.last then
					inner = func
				end
			end
			if inner and inner.name then
				inner.record.rawLine = script.tokens[index].line
			end
		end
	end
	script.eachGiven(function(index: number, range, count: number, func)
		local call: Call = script.callAt(index)
		local catches = call.name == "pcall" or call.name == "xpcall"
		if catches or call.module or not call.receiver then
			local list = context.handed[call.name] or {}
			context.handed[call.name] = list
			table.insert(list, { call = if catches then nil else call, given = if func then nil else script.callAt(range.last), record = if func then func.record else nil, file = file })
		end
		-- Router.use(function(player) ... end) runs before every handler of that router.
		local lower = string.lower(call.name)
		if call.module and call.receiver and (count == 1 or string.find(lower, "^use") or string.find(lower, "middleware") or string.find(lower, "^before")) then
			local list = context.before[call.module] or {}
			context.before[call.module] = list
			table.insert(list, { record = if func then func.record else nil, call = if func then nil else script.callAt(range.last), file = file })
		end
	end)
	-- "if command.Permission and not isAllowed(player, command.Permission)": commands without it are open to all.
	local function learnGate(func, command: string)
		local field = nil
		for index = func.first, func.last do
			if script.code(index) == command and script.code(index + 1) == "." and script.isName(index + 2) and hasWord(script.code(index + 2) :: string, ADMIN_WORDS) then
				field = script.code(index + 2)
			end
		end
		context.dispatchField = field or context.dispatchField
		context.dispatchChecked = context.dispatchChecked or (field == nil and func.record.own.admin == true)
	end
	if script.loadsInLoop then
		-- "commands[name].run(player, ...)": remember which functions this runs in the scripts it loaded.
		context.dispatchLimited = context.dispatchLimited or (file.limited and file.hearsPlayers)
		for _, func in script.functions do
			local player = func.params[1]
			local isPlayer = player ~= nil and (file.hearsPlayers or COMMANDERS[string.lower(player)] == true or Analysis.PLAYER_NAMES[string.lower(player)] == true)
			for index = func.first, if isPlayer then func.last else 0 do
				if script.code(index) == "," and script.code(index + 1) == player and script.code(index - 2) == "." and script.code(index - 4) == "(" and (script.code(index - 5) == "pcall" or script.code(index - 5) == "xpcall") then
					context.dispatched[script.code(index - 1) or ""] = true -- pcall(command.Run, player, ...)
					learnGate(func, script.code(index - 3) :: string)
				elseif script.code(index) == "(" and script.code(index + 1) == player and (file.hearsPlayers or script.code(index - 2) == "." and script.code(index - 3) ~= "self" and not script.aliases[script.code(index - 3) or ""]) then
					if script.code(index - 2) == "." then
						learnGate(func, script.code(index - 3) :: string)
					end
					local callee = script.code(index - 1)
					local direct = callee == "]" or (script.isName(index - 1) and script.code(index - 2) ~= "." and script.code(index - 2) ~= ":" and not script.functionNamed[callee])
					context.dispatched[if direct then "*" else callee or ""] = true
				end
			end
		end
	end
	for index, token in script.tokens do
		if token.kind == "name" and script.code(index + 1) == (if token.value == "BindToClose" then "(" else ":") then
			context.closes = context.closes or token.value == "BindToClose"
			context.leaves = context.leaves or token.value == "PlayerRemoving"
		end
	end
	return script
end

return Analysis
