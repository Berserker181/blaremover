-- JSON for scripts that run outside Studio.
local Json = {}

local function quote(text: string): string
	return '"' .. string.gsub(text, '[%c"\\]', function(c)
		return string.format("\\u%04x", string.byte(c))
	end) .. '"'
end

function Json.encode(value: any): string
	local kind = type(value)
	if kind == "string" then
		return quote(value)
	elseif kind ~= "table" then
		return if value == nil then "null" else tostring(value)
	end
	local parts = {}
	-- Like Studio, write an empty table as a list.
	if #value > 0 or next(value) == nil then
		for _, item in value do
			table.insert(parts, Json.encode(item))
		end
		return "[" .. table.concat(parts, ",") .. "]"
	end
	for key, item in value do
		table.insert(parts, quote(key) .. ":" .. Json.encode(item))
	end
	return "{" .. table.concat(parts, ",") .. "}"
end

local ESCAPES = { n = "\n", t = "\t", r = "\r", b = "\b", f = "\f" }
local WORDS = { ["true"] = true, ["false"] = false }

function Json.decode(text: string): any
	local at = 1
	local value
	local function skip(symbol: string): boolean
		at = string.find(text, "[^ \t\r\n]", at) or #text + 1
		if string.sub(text, at, at) == symbol then
			at += 1
			return true
		end
		return false
	end
	local function readString(): string
		local first = at
		repeat
			at = string.find(text, '["\\]', at) or error("a text that never ends")
			local ended = string.sub(text, at, at) == '"'
			at += if ended then 1 else 2
		until ended
		local raw = string.sub(text, first, at - 2)
		raw = string.gsub(raw, "\\(.)(%x?%x?%x?%x?)", function(c, digits)
			if c == "u" then
				return utf8.char(tonumber(digits, 16) :: number)
			end
			return (ESCAPES[c] or c) .. digits
		end)
		return raw
	end
	function value(): any
		if skip('"') then
			return readString()
		end
		local list = skip("[")
		if list or skip("{") then
			local result = {}
			if skip(if list then "]" else "}") then
				return result
			end
			repeat
				if list then
					table.insert(result, value())
				else
					assert(skip('"'), "expected a name")
					local key = readString()
					assert(skip(":"), "expected :")
					result[key] = value()
				end
			until not skip(",")
			assert(skip(if list then "]" else "}"), "expected an end")
			return result
		end
		local word = string.match(text, "^[%w+.-]+", at) or error("expected a value at " .. at)
		at += #word
		return if WORDS[word] ~= nil then WORDS[word] else tonumber(word)
	end
	return value()
end

return Json
