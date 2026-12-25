--!optimize 2
-- Splits Luau source into tokens so the checks never react to comments or to words inside strings.

local Tokenizer = {}

-- `first` and `last` are positions in the source. `joined` marks the parts of an interpolated string.
export type Token = { kind: "name" | "string" | "number" | "symbol", value: string, line: number, first: number, last: number, joined: boolean }

local SYMBOLS = { "...", "..=", "//=", "..", "==", "~=", "<=", ">=", "->", "::", "+=", "-=", "*=", "/=", "%=", "^=", "//" }

function Tokenizer.tokenize(source: string): { Token }
	local tokens: { Token } = {}
	local position, line, length = 1, 1, #source
	-- One entry per interpolated string we are inside; counts the braces opened in its code.
	local braces: { number } = {}

	local function add(kind, value: string, atLine: number, first: number, last: number, joined: boolean?)
		table.insert(tokens, { kind = kind, value = value, line = atLine, first = first, last = last, joined = joined or #braces > 0 })
	end
	local function countLines(text: string)
		local _, count = string.gsub(text, "\n", "")
		line += count
	end
	-- Reads a [[long]] or [==[long]==] block starting at `position`, if there is one.
	local function readLong(): string?
		local equals = string.match(source, "^%[(=*)%[", position)
		if not equals then
			return nil
		end
		local first = position + #equals + 2
		local closeStart, closeEnd = string.find(source, "]" .. equals .. "]", first, true)
		local text = string.sub(source, first, (closeStart or length + 1) - 1)
		position = (closeEnd or length) + 1
		countLines(text)
		return text
	end
	-- Reads the text part of an interpolated string, up to its end or the next piece of code.
	local function readInterpolated()
		local first = position
		while position <= length do
			local char = string.sub(source, position, position)
			if char == "\\" then
				position += 2
			elseif char == "`" or char == "{" then
				break
			else
				position += 1
			end
		end
		local text = string.sub(source, first, position - 1)
		if text ~= "" then
			add("string", text, line, first, position - 1, true)
		end
		countLines(text)
		if string.sub(source, position, position) == "{" then
			table.insert(braces, 0)
		end
		position += 1
	end

	while position <= length do
		local char = string.sub(source, position, position)
		if char == "\n" then
			line += 1
			position += 1
		elseif string.find(char, "%s") then
			position += 1
		elseif string.sub(source, position, position + 1) == "--" then
			position += 2
			if not readLong() then
				position = string.find(source, "\n", position, true) or length + 1
			end
		elseif char == '"' or char == "'" then
			local startLine, first = line, position + 1
			position = first
			while position <= length do
				local inner = string.sub(source, position, position)
				if inner == "\\" then
					position += 2
				elseif inner == char or inner == "\n" then
					break
				else
					position += 1
				end
			end
			local text = string.sub(source, first, position - 1)
			countLines(text)
			if string.sub(source, position, position) == char then
				position += 1
			end
			add("string", text, startLine, first - 1, position - 1)
		elseif char == "`" then
			position += 1
			readInterpolated()
		elseif char == "}" and #braces > 0 and braces[#braces] == 0 then
			table.remove(braces)
			position += 1
			readInterpolated()
		elseif string.find(char, "[%a_]") then
			local name = string.match(source, "^[%w_]+", position) :: string
			add("name", name, line, position, position + #name - 1)
			position += #name
		elseif string.find(char, "%d") or string.find(source, "^%.%d", position) then
			local number = string.match(source, "^0[xXbB][%x_]+", position) or string.match(source, "^[%d_]*%.?[%d_]*[eE][+-]?%d+", position)
			-- "1..2" joins two numbers, so only take a dot that is not followed by another dot.
			number = number or string.match(source, "^[%d_]*%.[%d_]+", position) or string.match(source, "^[%d_]+", position)
			local text = number :: string
			add("number", text, line, position, position + #text - 1)
			position += #text
		else
			local startLine, first = line, position
			local long = readLong()
			if long then
				add("string", long, startLine, first, position - 1)
			else
				local symbol = char
				for _, candidate in SYMBOLS do
					if string.sub(source, position, position + #candidate - 1) == candidate then
						symbol = candidate
						break
					end
				end
				if #braces > 0 then
					if symbol == "{" then
						braces[#braces] += 1
					elseif symbol == "}" then
						braces[#braces] -= 1
					end
				end
				add("symbol", symbol, line, position, position + #symbol - 1)
				position += #symbol
			end
		end
	end
	return tokens
end

return Tokenizer
