--!optimize 2
-- Follows a value from one function to the next, across scripts, stored values and events.
-- Each script leaves behind a small record of what its functions do. This file connects those records.

local Follow = {}

-- `key` names an event ("@PetRenamed") and `shift` how many arguments come before the values it carries.
-- `any` means one function out of a table ("Moves[name].run(...)"), and `options` the functions in that table.
-- `strings` are the arguments written as plain text, because "Data.Set(player, 'motto', x)" stores a motto.
export type Call = { name: string, module: string?, receiver: string?, colon: boolean, guess: string?, money: boolean, key: string?, shift: number, line: number, any: boolean?, options: { Call }?, strings: { [number]: string }?, argument: number?, certain: boolean? }
export type Step = { file: File, line: number }
-- `through` lists calls the value went through, because one of them may turn out to be a filter. When a call
-- there has an `argument`, the value only survives if that function hands this argument back.
-- `fields` are the parts of a table that end up here: action.name is "name", and "*" means all of it. `cleaned`
-- says which parts were filtered before. `maybe` means that it's only a problem if the value is certainly text.
export type End = { need: string, line: number, keyed: boolean, through: { Call }?, maybe: boolean?, fields: { [string]: boolean }? }
export type Pass = { call: Call, argument: number, param: number, kind: string, line: number, checks: { [string]: boolean }, through: { Call }?, certain: boolean?, fields: { [string]: boolean }?, cleaned: { [string]: any }? }
-- `keyParam` is set when the key itself is a parameter, as in: profile[key] = value
export type Store = { key: string, keyParam: number?, param: number, kind: string, line: number, checks: { [string]: boolean }, through: { Call }?, unsure: boolean?, fields: { [string]: boolean }? }
-- A reader does harm itself, gives the value to another function ("pass"), or returns it ("return" with `key`).
export type Reader = { file: File, kind: string, need: string, line: number, through: { Call }?, record: Record?, call: Call?, argument: number?, text: boolean?, certain: boolean?, amount: boolean?, checks: { [string]: boolean }?, key: string? }
-- What a function hands back of the things it was given.
export type Back = { text: string?, amount: boolean, done: { [string]: boolean }, stored: { [string]: boolean } }
export type Record = {
	name: string?,
	module: string?,
	owner: string?,
	params: { string },
	line: number,
	method: boolean,
	rest: number?,
	own: { [string]: boolean },
	calls: { Call },
	ends: { [string]: { [number]: { End } } },
	passes: { Pass },
	stores: { Store },
	registers: { [number]: boolean }?,
	leakLine: number?,
	stackLine: number?,
	rawLine: number?,
	weak: { [string]: { Call } }?,
	slice: boolean?,
	back: { [number]: Back }?,
	gives: boolean?,
	file: File,
}
export type Listener = { record: Record?, call: Call? , file: File }
export type File = {
	module: string?,
	where: string?,
	target: any, -- The script itself, so the window can open it.
	source: string,
	lines: { string }?,
	siblings: { [string]: Record },
	requires: { [string]: boolean },
	extends: { [string]: boolean },
	-- Parts of an action that this script filters, and whether it changes or watches a store.
	cleans: { [string]: any },
	reduces: boolean,
	watches: boolean,
	listeners: { [string]: { Listener } },
	readers: { [string]: { Reader } },
	whole: Record?,
	hearsPlayers: boolean,
	limited: boolean,
}
export type Context = {
	byName: { [string]: { Record } },
	byModule: { [string]: { [string]: { Record } } },
	files: { [string]: { File } },
	lowerNames: { [string]: string },
	listeners: { [string]: { Listener } },
	readers: { [string]: { Reader } },
	protected: { [string]: boolean },
	handed: { [string]: { { call: Call?, given: Call?, record: Record?, file: File } } },
	safe: { [string]: boolean }?,
	before: { [string]: { Listener } },
	numbers: { [string]: boolean },
	registrars: { [string]: boolean },
	required: { [string]: boolean },
	dispatched: { [string]: boolean },
	dispatchLimited: boolean,
	-- How a command dispatcher checks who may run a command: always, or only if the command has this field.
	dispatchChecked: boolean,
	dispatchField: string?,
	children: { [string]: { File } },
	reducers: { Record },
	cleaned: { [string]: { how: any, file: File } },
	closes: boolean,
	leaves: boolean,
	links: any,
}

-- What each kind of harm needs before it is fine, and how the value travels there.
local TRAVELS_AS = { text = "text", amount = "amount", hit = "pick", item = "pick", kick = "pick", delete = "pick", value = "pick" }
local PROOF = { hit = "close", item = "paid", kick = "admin" }
-- Names too common to connect two scripts that only share a third one.
local COMMON_KEYS = { text = true, name = true, message = true, title = true, value = true, data = true, id = true, state = true, amount = true, count = true, type = true, owner = true, description = true }

function Follow.newContext(): Context
	return {
		byName = {}, byModule = {}, files = {}, lowerNames = {}, listeners = {}, readers = {}, protected = {}, handed = {}, before = {}, numbers = {},
		registrars = {}, required = {}, dispatched = {}, dispatchLimited = false, dispatchChecked = false, dispatchField = nil, children = {}, reducers = {}, cleaned = {}, closes = false, leaves = false,
		links = { modules = {}, patched = {}, heard = {}, hearsAny = false, mentioned = {} },
	}
end

-- "pet" or "currentPet" is most likely an object made by the module called Pet.
local function moduleLike(receiver: string, context: Context): string?
	local exact = context.lowerNames[string.lower(receiver)]
	if exact then
		return exact
	end
	local lastWord = string.match(receiver, "(%u%l+)$")
	return if lastWord then context.lowerNames[string.lower(lastWord)] else nil
end

-- The functions a call could mean, whether we know that for sure, and whether each of them can really run,
-- as with a method that every subclass writes in its own way.
function Follow.candidates(call: Call, file: File, context: Context?): ({ Record }, boolean, boolean?)
	if call.any then
		local all = {}
		for _, option in call.options or {} do
			local records, exact = Follow.candidates(option, file, context)
			table.move(if exact then records else {}, 1, #records, #all + 1, all)
		end
		for name, records in if context and call.module then context.byModule[call.module] or {} else {} do
			for _, record in if name == call.name or call.name == "*" then records else {} do
				if record.owner then
					table.insert(all, record)
				end
			end
		end
		return all, true, true
	end
	local function withOverrides(records: { Record }, base: string?): ({ Record }, boolean, boolean?)
		local children = if base and context then context.children[base] else nil
		if not children or not call.receiver then
			return records, true
		end
		local all = table.clone(records)
		for _, child in children do
			local other = child.siblings[call.name]
			if other and child.module ~= base then
				table.insert(all, other)
			end
		end
		return all, true, #all > #records
	end
	local own = file.siblings[call.name]
	local isSelf = call.receiver == "self" or (call.module ~= nil and call.module == file.module)
	if own and (isSelf or not call.receiver) then
		return withOverrides({ own }, if call.receiver == "self" then file.module else nil)
	end
	if context then
		if call.module then
			local whole = if not call.receiver then context.files[call.module] else nil
			if whole and whole[1].whole then
				return { whole[1].whole }, true
			end
			local exact = context.byModule[call.module] and context.byModule[call.module][call.name]
			if exact then
				return withOverrides(exact, if call.colon then call.module else nil)
			end
		end
		local like = if call.receiver then moduleLike(call.receiver, context) else nil
		local found = if like then context.byModule[like][call.name] else nil
		if found then
			return withOverrides(found, if call.colon then like else nil)
		end
	end
	if own then
		return { own }, true
	end
	return if context then context.byName[call.name] or {} else {}, false
end

-- Facts about functions ------------------------------------------------------------------------

-- Does this function, or anything it calls, have the fact ("filters", "limits", "pauses", "close"...)?
local function hasFact(record: Record, fact: string, context: Context?, exactOnly: boolean, visited: { [Record]: boolean }): boolean
	if record.own[fact] then
		return true
	elseif fact == "filters" and record.leakLine then
		return false -- It can hand back the raw text.
	end
	if visited[record] then
		return false
	end
	visited[record] = true
	for _, call in if record.weak then record.weak[fact] or {} else {} do
		-- "canCast(player)" sounds like a check. If we can read it, only believe what it really does.
		local records, exact = Follow.candidates(call, record.file, context)
		if not exact or #records == 0 then
			return true
		end
	end
	for _, call in record.calls do
		if Follow.callHas(call, fact, record.file, context, exactOnly, visited) then
			return true
		end
	end
	return false
end

function Follow.callHas(call: Call, fact: string, file: File, context: Context?, exactOnly: boolean?, visited: { [Record]: boolean }?): boolean
	local records, exact, isAny = Follow.candidates(call, file, context)
	if exactOnly and not exact then
		return false
	end
	local yes = 0
	for _, record in records do
		if hasFact(record, fact, context, exactOnly == true, visited or {}) then
			yes += 1
		end
	end
	if call.any or isAny and fact ~= "pauses" and fact ~= "waits" then
		return yes > 0 and yes == #records
	elseif fact ~= "filters" then
		return yes > 0
	end
	-- Trust a filter only if every function it could be does filter. Go by the name if we can't tell.
	if #records > 0 and yes == #records then
		return true
	end
	if #records > 0 and (exact or yes == 0) then
		return false
	end
	local name, module = string.lower(call.name), string.lower(call.module or "")
	for _, word in { "filter", "censor", "sanitize" } do
		if string.find(name, word, 1, true) or string.find(module, word, 1, true) then
			return true
		end
	end
	return false
end

function Follow.has(record: Record, fact: string, context: Context?, exactOnly: boolean?): boolean
	return hasFact(record, fact, context, exactOnly == true, {})
end

-- Does the function do what makes this kind of harm fine, such as checking the distance before a hit?
function Follow.proves(record: Record, kind: string, context: Context?): boolean
	return PROOF[kind] ~= nil and Follow.has(record, PROOF[kind], context, true)
end

-- Following values --------------------------------------------------------------------------------

-- Two scripts can only share a stored value if one uses the other, or both use the same third script.
local function related(from: File, to: File, key: string, closely: boolean): boolean
	if string.find(key, "^%(%)") or string.find(key, "^_G%.") or string.find(key, "^&") or (from.reduces and to.watches) then
		return true
	elseif string.find(key, "%.Value$") then
		return not COMMON_KEYS[string.lower(string.sub(key, 1, -7))]
	end
	if (to.module and from.requires[to.module]) or (from.module and to.requires[from.module]) then
		return true
	end
	if closely or COMMON_KEYS[string.lower(key)] or string.find(key, "^%$") or string.find(key, "%[%]$") then
		return false
	end
	for name in from.requires do
		if to.requires[name] then
			return true
		end
	end
	return false
end

-- What a call hands back of the value given as this argument, if we know the function.
function Follow.handsBack(call: Call, argument: number, file: File, context: Context?): Back?
	local records, exact = Follow.candidates(call, file, context)
	local record = records[1]
	return if exact and #records == 1 and record.back then record.back[argument + Follow.shiftOf(call, record)] else nil
end

-- Did the value go through a filter on the way, or through something that only used it to look things up?
local function cleaned(through: { Call }?, file: File, context: Context?, kind: string, need: string?): boolean
	for _, call in through or {} do
		if Follow.callHas(call, "filters", file, context) then
			return true
		elseif call.argument and (kind == "amount" or not call.certain) then
			local back = Follow.handsBack(call, call.argument, file, context)
			if not back or (kind == "amount" and (not back.amount or back.done[need or ""])) or (kind == "text" and not back.text) then
				return true
			end
		end
	end
	return false
end
-- Did a helper on the way treat the value as text?
local function madeText(through: { Call }?, file: File, context: Context?): boolean
	for _, call in through or {} do
		local back = if call.argument then Follow.handsBack(call, call.argument, file, context) else nil
		if back and back.text == "text" then
			return true
		end
	end
	return false
end

-- While `run` looks further, remember that the value is certainly text, not just something the player sent.
local function surely(seen: any, isText: boolean?, run: () -> (string?, { Step }?)): (string?, { Step }?)
	local before = seen.certain
	seen.certain = before or isText
	local need, trail = run()
	seen.certain = before
	return need, trail
end

-- Is every part of the table that ends up here filtered already? `safe` says how each part was filtered.
local function allClean(fields: { [string]: boolean }?, safe: any, file: File, context: Context?): boolean
	if not fields or not safe or not next(fields) then
		return false
	end
	for part in fields do
		local how = safe[part]
		if not how or how ~= true and not cleaned(how, file, context, "text") then
			return false
		end
	end
	return true
end
local function together(first: any, second: any): any
	if not first or not second then
		return first or second
	end
	local all = table.clone(first)
	for part, how in second do
		all[part] = how
	end
	return all
end

-- Does a stored value end in this kind of harm somewhere? Returns what check is missing and the way there.
function Follow.fromStore(store: Store, kind: string, file: File, context: Context?, visited: any?): (string?, { Step }?)
	local seen = visited or {}
	local id = store.key .. "\0" .. kind
	if seen[id] then
		return nil, nil
	end
	seen[id] = true
	local function look(reader: Reader): (string?, { Step }?)
		local step = { file = reader.file, line = reader.line }
		if reader.kind == kind then
			if not store.checks[reader.need] and not cleaned(reader.through, reader.file, context, kind, reader.need) and not (reader.record and Follow.proves(reader.record, kind, context)) then
				return reader.need, { step }
			end
			return nil, nil
		end
		local need, trail = nil, nil
		if reader.kind == "pass" and (kind == "text" and reader.text or kind == "amount" and reader.amount) then
			need, trail = surely(seen, reader.certain or kind == "text" and store.kind == kind and not store.unsure, function()
				return Follow.reaches(reader.call :: Call, reader.argument :: number, kind, reader.file, context, seen)
			end)
			if need and (reader.checks :: any)[need] then
				need = nil
			end
		elseif reader.kind == "return" then
			local moved = table.clone(store)
			moved.key = reader.key :: string
			need, trail = Follow.fromStore(moved, kind, reader.file, context, seen)
		end
		if need and trail and not store.checks[need] and not cleaned(reader.through, reader.file, context, kind, need) then
			table.insert(trail, 1, step)
			return need, trail
		end
		return nil, nil
	end
	for _, reader in file.readers[store.key] or {} do
		local need, trail = look(reader)
		if need then
			return need, trail
		end
	end
	for _, reader in if context then context.readers[store.key] or {} else {} do
		local isSelf = file.module ~= nil and reader.file.module == file.module
		if not isSelf and related(file, reader.file, store.key, TRAVELS_AS[kind] == "pick") then
			local need, trail = look(reader)
			if need then
				return need, trail
			end
		end
	end
	-- hidden.Wanted.Changed:Connect(function(tool) ... end)
	local name = string.match(store.key, "^(.+)%.Value$")
	for _, listener in if name and context then context.listeners[`@{name}.Changed`] or {} else {} do
		if listener.record then
			local need, trail = Follow.paramReaches(listener.record, 1, kind, context, seen, false)
			if need and not store.checks[need] then
				return need, trail
			end
		end
	end
	return nil, nil
end

-- Does the value given as this argument end in this kind of harm? Returns what check is missing and the way there.
function Follow.reaches(call: Call, argument: number, kind: string, file: File, context: Context?, visited: any?): (string?, { Step }?)
	local seen = visited or {}
	-- With `only`, just the functions with these names can do harm: checks.Sell forgets something, so handlers.Sell.
	local function matches(record: Record): boolean
		return seen.only ~= nil and record.name ~= nil and seen.only[record.name] == true
	end
	local function skips(record: Record): boolean
		return seen.only ~= nil and record.name ~= nil and not seen.only[record.name]
	end
	if call.key and argument > call.shift then
		for _, source in { file.listeners, if context then context.listeners else {} } do
			for _, listener in source[call.key] or {} do
				local need, trail
				if listener.record then
					need, trail = Follow.paramReaches(listener.record, argument - call.shift, kind, context, seen, false)
				elseif listener.call then
					need, trail = Follow.reaches(listener.call, argument - call.shift, kind, listener.file, context, seen)
				end
				if need then
					return need, trail
				end
			end
		end
	end
	if context and argument == 1 and string.lower(call.name) == "dispatch" then
		-- An action goes through the middleware, then to every function that changes the store.
		local before = seen.cleaned
		local safe = {}
		for part, item in context.cleaned do
			safe[part] = if item.how == true or cleaned(item.how, item.file, context, "text") then true else nil
		end
		for _, record in context.reducers do
			if skips(record) then
				continue
			end
			seen.cleaned = together(before, safe)
			local need, trail = Follow.paramReaches(record, 2, kind, context, seen, false)
			if need then
				seen.matched = seen.matched or matches(record)
				seen.cleaned = before
				return need, trail
			end
		end
		seen.cleaned = before
	end
	local records, _, isAny = Follow.candidates(call, file, context)
	if #records == 0 and kind == "amount" then
		return call.guess, {}
	end
	local need, trail = nil, nil
	for _, record in records do
		if isAny and skips(record) then
			continue
		end
		local shift = Follow.shiftOf(call, record)
		need, trail = Follow.paramReaches(record, argument + shift, kind, context, seen, call.money, call, shift)
		seen.matched = seen.matched or need ~= nil and matches(record)
		if (need ~= nil) == (isAny == true) then
			break -- One bad function in a table is enough. Otherwise every function it could be must be bad.
		end
	end
	return need, trail
end

-- "a:b(x)" and "a.b(x)" count arguments differently from how the function was written.
function Follow.shiftOf(call: Call, record: Record): number
	return if record.slice then 1 elseif call.colon and not record.method then 1 elseif record.method and call.receiver and not call.colon then -1 else 0
end

function Follow.paramReaches(record: Record, param: number, kind: string, context: Context?, seen: any, money: boolean, call: Call?, shift: number?): (string?, { Step }?)
	if record.rest and param > record.rest then
		param = record.rest
	end
	if Follow.proves(record, kind, context) then
		return nil, nil
	end
	local safe = if kind == "text" then seen.cleaned else nil
	for _, sink in record.ends[kind] and record.ends[kind][param] or {} do
		if allClean(sink.fields, safe, record.file, context) then
			continue
		end
		-- "add(player, key, amount)" only changes money when the caller asks for a money key.
		if (money or not sink.keyed) and (not sink.maybe or seen.certain) and not cleaned(sink.through, record.file, context, kind, sink.need) then
			return sink.need, { { file = record.file, line = sink.line } }
		end
	end
	seen[record] = seen[record] or {}
	local visit = param .. kind
	if seen[record][visit] then
		return nil, nil
	end
	seen[record][visit] = true
	for _, pass in record.passes do
		if pass.param == param and pass.kind == TRAVELS_AS[kind] and not cleaned(pass.through, record.file, context, kind) and not allClean(pass.fields, safe, record.file, context) then
			-- The parts that were filtered stay filtered while the whole table is passed on.
			seen.cleaned = if pass.fields and pass.fields["*"] then together(safe, pass.cleaned) else nil
			local need, trail = surely(seen, pass.certain, function()
				return Follow.reaches(pass.call, pass.argument, kind, record.file, context, seen)
			end)
			seen.cleaned = safe
			if need and trail and not pass.checks[need] and not cleaned(pass.through, record.file, context, kind, need) then
				table.insert(trail, 1, { file = record.file, line = pass.line })
				return need, trail
			end
		end
	end
	for _, store in record.stores do
		if store.param == param and store.kind == TRAVELS_AS[kind] and not allClean(store.fields, safe, record.file, context) and not cleaned(store.through, record.file, context, kind) and (not store.unsure or madeText(store.through, record.file, context)) then
			local named = store
			if store.keyParam then
				-- The caller says where it goes: Data.Set(player, "motto", text)
				local key = if call and call.strings then call.strings[store.keyParam - (shift or 0)] else nil
				if not key then
					continue
				end
				named = table.clone(store)
				named.key = key
			end
			seen.cleaned = nil
			local need, trail = Follow.fromStore(named, kind, record.file, context, seen)
			seen.cleaned = safe
			if need and trail and not cleaned(store.through, record.file, context, kind, need) then
				table.insert(trail, 1, { file = record.file, line = store.line })
				return need, trail
			end
		end
	end
	return nil, nil
end

-- Is the function run inside a pcall somewhere, even if that happens in another script?
function Follow.isProtected(record: Record, context: Context): boolean
	if record.name and context.protected[record.name] then
		return true
	end
	local safe = context.safe
	if not safe then
		local found: { [string]: boolean } = {}
		safe = found
		context.safe = found
		local queue: { Record } = {}
		local function add(other: Record)
			local id = `{other.module}:{other.line}`
			if not found[id] then
				found[id] = true
				table.insert(queue, other)
			end
		end
		local function addCall(call: Call, file: File)
			local records, exact = Follow.candidates(call, file, context)
			for _, other in if exact then records else {} do
				add(other)
			end
		end
		for _, list in context.handed do
			for _, item in list do
				if not item.call or Follow.callHas(item.call, "guards", item.file, context, true) then
					if item.record then
						add(item.record)
					elseif item.given then
						addCall(item.given, item.file)
					end
				end
			end
		end
		while #queue > 0 do
			local current = table.remove(queue) :: Record
			for _, call in current.calls do
				addCall(call, current.file)
			end
		end
	end
	return (safe :: any)[`{record.module}:{record.line}`] == true
end

-- The way from a function to one that has this line, such as the place where it starts a loop.
function Follow.wayTo(record: Record, field: string, context: Context?, visited: { [Record]: boolean }?): { Step }?
	local seen = visited or {}
	if seen[record] then
		return nil
	end
	seen[record] = true
	if (record :: any)[field] then
		return { { file = record.file, line = (record :: any)[field] } }
	end
	for _, call in record.calls do
		local records, exact = Follow.candidates(call, record.file, context)
		if exact and #records == 1 then
			local way = Follow.wayTo(records[1], field, context, seen)
			if way then
				table.insert(way, 1, { file = record.file, line = call.line })
				return way
			end
		end
	end
	return nil
end

-- Removes what we knew about a script, so its new version can take its place.
function Follow.forget(context: Context, file: File)
	local function clean(lists: { [string]: { any } }, isOld: (any) -> boolean)
		for key, list in lists do
			for index = #list, 1, -1 do
				if isOld(list[index]) then
					table.remove(list, index)
				end
			end
			if #list == 0 then
				lists[key] = nil
			end
		end
	end
	local function isOld(item): boolean
		return item == file or item.file == file
	end
	clean(context.byName, isOld)
	clean(context.listeners, isOld)
	clean(context.readers, isOld)
	clean(context.files, isOld)
	clean(context.handed, isOld)
	clean(context.before, isOld)
	clean(context.children, isOld)
	for index = #context.reducers, 1, -1 do
		if context.reducers[index].file == file then
			table.remove(context.reducers, index)
		end
	end
	for part, item in context.cleaned do
		if item.file == file then
			context.cleaned[part] = nil
		end
	end
	if context.byModule._G then
		clean(context.byModule._G, isOld)
	end
	context.safe = nil
	if file.module and context.byModule[file.module] then
		clean(context.byModule[file.module], isOld)
	end
	local known = if file.module then context.links.modules[file.module] else nil
	if known then
		known.count -= 1
		if known.count == 0 then
			context.links.modules[file.module] = nil
		end
	end
end

return Follow
