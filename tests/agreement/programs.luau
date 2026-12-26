-- What the whole programs of programs.mjs need on top of prelude.luau.
local count = 0
local collect = (collectgarbage :: any) :: (string) -> ()

-- The values after the first one. Numbers that don't fit into 32 bits become small, as C++ leaves open what they are for a
-- function that wants a whole number.
local function small(_, ...)
	local values = table.pack(...)
	for index = 1, values.n do
		local n = tonumber(values[index])
		if n and not (math.abs(n) < 2 ^ 31) then values[index] = 5 end
	end
	return table.unpack(values, 1, values.n)
end

--- A table with all its keys, in an order that doesn't depend on the interpreter. Objects inside are only named.
local function whole(value: any): string
	if type(value) ~= "table" then
		return show(value)
	end
	local parts = {}
	for key, item in next, value do
		table.insert(parts, `{show(key)}={if type(item) == "table" then "table" else show(item)}`)
	end
	table.sort(parts)
	return `\{{table.concat(parts, "; ")}\}`
end

--- Notes values. A program that never ends is stopped here, at the same moment on both sides.
local function L(name: string, ...: any)
	count += 1
	if count > 400 and name ~= "yielded" then
		error("enough", 0)
	end
	local parts = table.create(select("#", ...))
	for index = 1, select("#", ...) do
		parts[index] = whole((select(index, ...)))
	end
	table.insert(happened, `{name}({table.concat(parts, ", ")})`)
end

--- The same, and gives the values back.
local function V(name: string, ...: any): ...any
	L(name, ...)
	return ...
end

--- An object with a metatable that has these events.
local function O(name: string, events: any): any
	events.__name = nil
	return setmetatable({ name = name, one = 1 }, events)
end

--- Objects that know each other, tables that hold them weakly, and which of them are left after a collection.
--- `links` has pairs of numbers: the first object knows the second one. Everything is made in a coroutine that is gone
--- afterwards, because what is left in the registers of a running function isn't the business of a script.
local function W(mode: string, objects: number, links: { { number } }, kept: { number }, pairs_: { { any } }): any
	local weak, keep, functions = setmetatable({}, { __mode = mode }) :: any, {}, {}
	coroutine.wrap(function()
		local all: { any } = {}
		for index = 1, objects do
			all[index] = if index % 4 == 0 then function() return all[index], index end else { index = index }
		end
		for _, link in links do
			local from, to = all[link[1]], all[link[2]]
			if type(from) == "table" then
				from[`to{link[2]}`] = to
			end
		end
		for _, index in kept do
			keep[index] = all[index]
		end
		local function thing(what: any)
			return if type(what) == "number" and what % 1 == 0 then all[what] else what
		end
		for _, pair in pairs_ do
			weak[thing(pair[1])] = thing(pair[2])
		end
		-- The functions know `all`, and would keep everything.
		all = {}
	end)()
	collect("collect")
	collect("collect")
	local function name(value: any): string
		return if type(value) == "table" then `object {value.index}` elseif type(value) == "function" then "function" else show(value)
	end
	for key, value in next, weak do
		table.insert(functions, `{name(key)}={name(value)}`)
	end
	table.sort(functions)
	local left = 0
	for _ in next, keep do
		left += 1
	end
	return table.concat(functions, " "), left
end

--- A program runs in a coroutine of its own, and goes on when it yields, a few times.
local function P(name: any, body: () -> ...any)
	count, happened = 0, {}
	local running = coroutine.create(body)
	local result
	for round = 1, 6 do
		result = table.pack(coroutine.resume(running, round, "again"))
		if coroutine.status(running) ~= "suspended" then
			break
		end
		L("yielded", table.unpack(result, 1, result.n))
	end
	local parts = {}
	for index = 1, result.n do
		parts[index] = whole(result[index])
	end
	write(`{name}\t{#parts}\t{table.concat(parts, "\t")}\t|{table.concat(happened, " ")}`)
end
