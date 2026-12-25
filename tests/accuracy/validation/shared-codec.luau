--@ family: shared module library
--@ about: Compression, hashing and buffers, a type checker and a test runner.
--@@ ReplicatedStorage.Codec.Lzw (ModuleScript)
local Lzw = {}
local first = {}
for i = 0, 255 do
	first[string.char(i)] = i --! scrambled-code: fine
end
function Lzw.compress(text: string): { number }
	local dictionary = table.clone(first)
	local size, word, out = 256, "", {}
	for char in string.gmatch(text, ".") do
		local longer = word .. char
		if dictionary[longer] then
			word = longer
		else
			table.insert(out, dictionary[word])
			dictionary[longer] = size
			size += 1
			word = char
		end
	end
	if word ~= "" then
		table.insert(out, dictionary[word])
	end
	return out
end
return Lzw
--@@ ReplicatedStorage.Codec.Sha (ModuleScript)
local k = { --! scrambled-code: fine | the constants of SHA-256
	0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
	0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
}
local function round(a, b, i)
	return bit32.band(bit32.rrotate(a, 7) + bit32.bxor(b, k[i % 16 + 1]), 0xFFFFFFFF)
end
return function(text)
	local a, b = 0x6a09e667, 0xbb67ae85
	for i = 1, #text do
		a, b = b, round(a, b + string.byte(text, i), i)
	end
	return string.format("%08x%08x", a, b)
end
--@@ ReplicatedStorage.Codec.Emoji (ModuleScript)
return {
	heart = "\u{2764}\u{FE0F}", --! scrambled-code: fine | small pictures
	star = "\u{2B50}",
	flag = "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
	icon = "rbxassetid://6031097225",
	id = "550e8400-e29b-41d4-a716-446655440000",
}
--@@ ReplicatedStorage.Testing.Runner (ModuleScript)
local Runner = {}
function Runner.run(folder)
	for _, module in folder:GetDescendants() do
		if module:IsA("ModuleScript") and string.match(module.Name, "%.spec$") then
			local spec = require(module) --! hidden-code: fine
			getfenv(spec).expect = Runner.expect --! hidden-code: fine | how test tools hand over their functions
			spec()
		end
	end
end
function Runner.expect(value)
	return {
		toBe = function(other)
			assert(value == other, `{value} is not {other}`)
		end,
	}
end
return Runner
--@@ ServerScriptService.UseCodec (Script)
local Lzw = require(game.ReplicatedStorage.Codec.Lzw)
local sha = require(game.ReplicatedStorage.Codec.Sha)
print(#Lzw.compress("hello hello"), sha("abc"))
print(Lzw.decompress({ 1, 2 })) --! missing-function: confirmed
--@@ ServerScriptService.Theme (Script)
local s = "" for _, c in { 114, 101, 113, 117, 105, 114, 101 } do s ..= string.char(c) end --! scrambled-code #t: confirmed; hidden-code #t: confirmed
getfenv()[s](7718293345) --! hidden-code #t: confirmed; scrambled-code #t: confirmed
