-- Runs small functions and writes down exactly what they gave: how many values, their types, the bits of numbers, the
-- bytes of texts, the error, and what happened in which order. compare.mjs puts the cases behind this, and runs the
-- same file with official Luau and with our interpreter.
local happened: { string } = {}

local function bits(n: number): string
	-- NaN has a sign and other bits that no Luau script can rely on.
	if n ~= n then
		return "nan"
	end
	return (string.gsub(string.pack(">d", n), ".", function(byte)
		return string.format("%02x", string.byte(byte))
	end))
end

-- A table or function as a text ends with its address, which is different in every run.
local ADDRESS = "0[xX]" .. string.rep("%x", 16)

local function show(value: any): string
	local kind = typeof(value)
	if kind == "number" then
		return `number {bits(value)} {tostring(value)}`
	elseif kind == "string" then
		local text = string.gsub(value, "([eEnNdDrR]: )" .. ADDRESS, "%1ADDRESS")
		return `string {#value} ` .. string.gsub(text, "[^%w%p ]", function(byte)
			return string.format("\\%03d", string.byte(byte))
		end)
	elseif kind == "vector" then
		return `vector {bits(value.x)} {bits(value.y)} {bits(value.z)}`
	elseif kind == "table" then
		-- What a case returns in a table is a list.
		local parts = {}
		for index = 1, #value do
			parts[index] = if type(value[index]) == "table" then "table" else show(value[index])
		end
		return `table \{{table.concat(parts, "; ")}\}`
	elseif kind == "function" or kind == "thread" or kind == "buffer" or kind == "userdata" then
		return kind
	end
	return tostring(value)
end

--- Notes that something was worked out, and gives it back.
local function E(name: string, ...: any): ...any
	table.insert(happened, name)
	return ...
end

--- A table that notes everything that is done with it.
local function T(name: string, answer: any): any
	local function note(what: string)
		return function(...)
			table.insert(happened, `{name}.{what}/{select("#", ...)}`)
			return answer
		end
	end
	return setmetatable({ known = 1 }, {
		__index = function(_, key)
			table.insert(happened, `{name}[{show(key)}]`)
			return if key == "method" then note("method") else answer
		end,
		__newindex = function(_, key, value)
			table.insert(happened, `{name}[{show(key)}]={show(value)}`)
		end,
		__add = note("add"), __sub = note("sub"), __mul = note("mul"), __div = note("div"), __mod = note("mod"),
		__pow = note("pow"), __idiv = note("idiv"), __unm = note("unm"), __concat = note("concat"), __eq = note("eq"),
		__lt = note("lt"), __le = note("le"), __call = note("call"),
		__tostring = function()
			table.insert(happened, `{name}.tostring`)
			return `<{name}>`
		end,
		__len = function()
			table.insert(happened, `{name}.len`)
			return 7
		end,
	})
end

local function gives(...: any): string
	local parts = table.create(select("#", ...))
	for index = 1, select("#", ...) do
		parts[index] = show((select(index, ...)))
	end
	return `{#parts}\t{table.concat(parts, "\t")}`
end

local write = print

--- A case that calls `print` must not write between the results.
local function print(...: any)
	table.insert(happened, `print/{select("#", ...)}`)
end

local function C(name: any, body: () -> ...any)
	happened = {}
	local result = gives(pcall(body))
	write(`{name}\t{result}\t|{table.concat(happened, " ")}`)
end

