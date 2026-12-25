--@ family: beginner
--@ about: Everyday text tricks that look like scrambling.
--@@ ReplicatedStorage.Format (ModuleScript)
local Format = {}
function Format.commas(number)
	local text = tostring(number)
	return text:reverse():gsub("(%d%d%d)", "%1,"):reverse():gsub("^,", "") --! scrambled-code: fine | puts commas into a number
end
function Format.short(text)
	return string.format("%s", text):reverse() --! scrambled-code: fine
end
function Format.quoted(text)
	return tostring("x"):reverse() --! scrambled-code: fine | the text is given to a function first
end
Format.secret = ("eriuqer"):reverse() --! scrambled-code: confirmed
Format.other = string.reverse("gnirtsdaol") --! scrambled-code: confirmed
return Format
--@@ ReplicatedStorage.Words (ModuleScript)
local alphabet = {}
for code = 97, 122 do
	table.insert(alphabet, string.char(code)) --! scrambled-code: fine
end
local ages = {
	1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, --! scrambled-code: fine | plain numbers in a script that also uses string.char
	26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48,
}
return { alphabet = alphabet, ages = ages }
--@@ ServerScriptService.Codes (Script)
local codes = {
	108, 111, 99, 97, 108, 32, 120, 32, 61, 32, 49, 32, 112, 114, 105, 110, 116, 40, 120, 41, 32, 108, 111, 99, 97, --! scrambled-code: confirmed | the numbers are turned into text
	108, 32, 121, 32, 61, 32, 50, 32, 112, 114, 105, 110, 116, 40, 121, 41, 32, 101, 110, 100, 32, 114, 101,
}
local text = ""
for _, code in codes do
	text ..= string.char(code)
end
print(text)
--@@ ServerScriptService.CodesAtOnce (Script)
local bytes = {
	108, 111, 99, 97, 108, 32, 120, 32, 61, 32, 49, 32, 112, 114, 105, 110, 116, 40, 120, 41, 32, 108, 111, 99, 97, --! scrambled-code: confirmed | the numbers are turned into text
	108, 32, 121, 32, 61, 32, 50, 32, 112, 114, 105, 110, 116, 40, 121, 41, 32, 101, 110, 100, 32, 114, 101,
}
print(string.char(table.unpack(bytes)))
--@@ ServerStorage.Ids (ModuleScript)
return {
	session = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", --! scrambled-code: fine | not code, just a long number
}
