-- Every operation with every pair of the numbers at which something changes, and the way between numbers and texts.
-- compare.mjs puts this behind prelude.luau. A line is one operation and one first number: its name, then the results.
local values = {
	0, -0, 5e-324, -5e-324, 2.225073858507201e-308, 2.2250738585072014e-308, 1e-300, 1e-7, 1e-6, 0.00001, 0.1, 1 / 3, 0.5, 0.9999999999999999, 1, 1.0000000000000002, 1.5, 2, 2.5, 3, 7, 10,
	100, 255, 256, 65535, 65536, 999999, 1e15, 1e16, 1e17, 123456789012345680, 1e20, 1e21, 1e22, 1e23, 1e100, 1e300, 8.98846567431158e307, 1.7976931348623157e308, math.huge, 0 / 0,
	2147483647, 2147483648, 4294967295, 4294967296, 4503599627370496, 9007199254740991, 9007199254740992, 9007199254740994, 9223372036854775807, 18446744073709551615, math.pi, math.exp(1),
}
for index = 3, #values do
	table.insert(values, -values[index])
end

local function line(name: string, results: { string })
	write(`{name}\t{table.concat(results, "\t")}`)
end

local two: { [string]: (number, number) -> any } = {
	["+"] = function(a, b) return a + b end,
	["-"] = function(a, b) return a - b end,
	["*"] = function(a, b) return a * b end,
	["/"] = function(a, b) return a / b end,
	["//"] = function(a, b) return a // b end,
	["%"] = function(a, b) return a % b end,
	["^"] = function(a, b) return a ^ b end,
	["+="] = function(a, b) a += b return a end,
	["%="] = function(a, b) a %= b return a end,
	["<"] = function(a, b) return a < b end,
	["<="] = function(a, b) return a <= b end,
	["=="] = function(a, b) return a == b end,
	["math.fmod"] = math.fmod, ["math.pow"] = math.pow, ["math.atan2"] = math.atan2, ["math.log base"] = math.log,
	["math.min"] = math.min, ["math.max"] = math.max,
	["math.min of three"] = function(a, b) return math.min(a, b, 1) end,
	["math.max of three"] = function(a, b) return math.max(b, 1, a) end,
	["math.lerp"] = function(a, b) return math.lerp(a, b, 0.3) end,
	["% of texts"] = function(a, b) return tostring(a) % tostring(b) end,
}
local names = {}
for name in two do
	table.insert(names, name)
end
table.sort(names)
for _, name in names do
	for _, a in values do
		local results = {}
		for _, b in values do
			local result = two[name](a, b)
			table.insert(results, if type(result) == "number" then bits(result) else tostring(result))
		end
		line(`{name}\t{bits(a)}`, results)
	end
end
-- A known second number is another instruction, and for `^` another calculation.
for _, a in values do
	line(`known number\t{bits(a)}`, {
		bits(a + 0), bits(a + -0), bits(a - 0), bits(a * 0), bits(a * -1), bits(a / 0), bits(a // 0), bits(a % 0), bits(a % 1), bits(a % -1), bits(a % 3), bits(a % -3), bits(a % math.huge), bits(a // 3),
		bits(a ^ 0), bits(a ^ 0.5), bits(a ^ 1), bits(a ^ 2), bits(a ^ 3), bits(a ^ -1), bits(a ^ -0.5), bits(1 - a), bits(1 / a), bits(0 - a), bits(-a),
	})
end

for _, name in { "abs", "acos", "asin", "atan", "ceil", "cos", "cosh", "deg", "exp", "floor", "log", "log10", "rad", "round", "sign", "sin", "sinh", "sqrt", "tan", "tanh" } do
	local results = {}
	for _, a in values do
		table.insert(results, bits((math :: any)[name](a)))
	end
	line(`math.{name}\t-`, results)
end
for _, a in values do
	local fraction, exponent = math.frexp(a)
	local whole, rest = math.modf(a)
	local results = { bits(fraction), if a == a and math.abs(a) < math.huge then tostring(exponent) else "any", bits(whole), bits(rest) }
	for _, power in { -2200, -1100, -1074, -1023, -1022, -52, -1, 0, 1, 52, 971, 1023, 1024, 2100 } do
		table.insert(results, bits(math.ldexp(a, power)))
	end
	line(`math.frexp math.modf math.ldexp\t{bits(a)}`, results)
end

-- Numbers as texts, and back.
local function both(n: number): string
	local shown = tostring(n)
	return `{shown} {n .. ""} {`{n}`} {bits(tonumber(shown) or 0)} {string.format("%.15g %.16g %.17g %g", n, n, n, n)}`
end
local function beside(n: number, steps: number): number
	return (string.unpack(">d", string.pack(">d", n))) + steps * math.ldexp(1, math.max((select(2, math.frexp(n))) - 53, -1074))
end
for _, a in values do
	if math.abs(a) < math.huge then
		local results = {}
		for steps = -4, 4 do
			table.insert(results, both(beside(a, steps)))
		end
		line(`tostring of neighbours\t{bits(a)}`, results)
	end
end
for power = -324, 308 do
	local results = {}
	for _, digits in { "1", "9.999999999999999", "9.9999999999999995", "1.0000000000000001", "1.2345", "4.35", "2.5" } do
		local text = `{digits}e{power}`
		table.insert(results, both(tonumber(text) :: number))
	end
	line(`tostring of powers of ten\t{power}`, results)
end
for power = 0, 1023 do
	line(`tostring of powers of two\t{power}`, { both(2 ^ power), both(2 ^ -power), both(2 ^ power + 1), both(2 ^ power / 3) })
end
local state = 20251225
local function random(limit: number): number
	state = state * 16807 % 2147483647
	return state % limit
end
for round = 1, 1500 do
	local results = {}
	for _ = 1, 20 do
		local bytes = table.create(8)
		for index = 1, 8 do
			bytes[index] = string.char(random(256))
		end
		local n = string.unpack("d", table.concat(bytes))
		-- Decimal numbers with a few digits are the ones that scripts are full of.
		table.insert(results, both(n))
		table.insert(results, both(random(1000000) / 10 ^ random(9)))
	end
	line(`tostring of random numbers\t{round}`, results)
end
-- Texts exactly between two numbers, and right beside that.
for round = 1, 400 do
	local mantissa, power = random(2 ^ 26) * 2 ^ 27 + random(2 ^ 27), random(60)
	local results = {}
	for _, tail in { "", "0", "1", "000000000000000000000001" } do
		table.insert(results, bits(tonumber(string.format("%.0f", mantissa * 2 ^ 10) .. tail .. `e-{power}`) or 0))
		table.insert(results, bits(tonumber(string.format("%.0f", 2 ^ 53 + 2 * random(1000)) :: any + 1 .. "." .. tail) or 0))
		table.insert(results, bits(tonumber(string.format("0x%08x%05x%d%s", random(2 ^ 31) + 2 ^ 30, random(2 ^ 20), 8, tail)) or 0))
	end
	line(`tonumber between two numbers\t{round}`, results)
end

local texts = {
	"", " ", "0", "-0", "+0", "+-0", "--1", "- 1", "1 ", " 1", "\t\n\v\f\r1\t\n\v\f\r", "\u{a0}1", "1\0", "\0" .. "1", "1\0" .. "2", "1 2", "1_000", "1,5", ".", ".5", "5.", "-.5", "+.5e1", "..5", "1.2.3",
	"1e", "1e+", "1e5", "1E5", "1e+5", "1e-5", "1e5.", "1e 5", "e5", ".e5", "1e308", "1.7976931348623157e308", "1.7976931348623158e308", "1.7976931348623159e308", "1e309", "-1e309", "1e99999999999", "0e99999999999",
	"5e-324", "2.4703282292062327e-324", "2.4703282292062328e-324", "1e-400", "-1e-400", "1e-99999999999", "0x", "0X", "0x1", "0X1F", "0x1f", "-0x1F", "+0x1F", " 0x1F ", "0x 1", "0x1g", "0xg", "x1", "00x1",
	"0x1F0.5", "0x.8", "0x8.", "0x.", "0x1p4", "0x1P4", "0x1p+4", "0x1p-4", "0x1p", "0x1p4.", "0x.1p1", "0x1p1024", "0x1p1023", "0x1p-1074", "0x1p-1075", "0x1.8p-1075", "0x1.fffffffffffff8p1023", "0x1.fffffffffffff7p1023",
	"0xffffffffffffffff", "0xfffffffffffff800", "0xfffffffffffffbff", "0xfffffffffffffc00", "0xfffffffffffffc01", "0x10000000000000000", "0xffffffffffffffffffffffffffffffff", "0x20000000000001", "0x20000000000003",
	"0x0000000000000000000000000001", "inf", "INF", "Infinity", "infinit", "-inf", "+infinity", "nan", "NaN", "-nan", "nan(1)", "nan()", "nan(", "nan(1", "nan(a_1)", "nan(-)", "infinity1", "in", "true", "nil",
	"0b", "0b2", "0o7", "10", "777", "zz", "ZZ", "-zz", "7fffffffffffffff", "ffffffffffffffff", "10000000000000000", "-ffffffffffffffff", "-1", "9", "8", "12abc", "abc", "18446744073709551615", "18446744073709551616",
	string.rep("9", 400), "0." .. string.rep("0", 400) .. "1", string.rep("0", 400) .. "1", "0x" .. string.rep("f", 256), "0x" .. string.rep("f", 257), "0x0." .. string.rep("0", 300) .. "1", string.rep("9", 400) .. "e-400",
	"0x" .. string.rep("0", 300) .. "." .. string.rep("0", 300) .. "1p1204", "9007199254740993", "9007199254740992.99999", "9007199254740993.00000000000000000000001", string.rep(" ", 300) .. "7" .. string.rep(" ", 300),
}
for index, text in texts do
	local results = { show(tonumber(text)) }
	for _, base in { 2, 3, 8, 10, 11, 16, 17, 35, 36 } do
		-- "0b" with base 2 is new in some C libraries and unknown to others.
		local skipped = base == 2 and string.find(string.lower(text), "^%s*[-+]?0b") ~= nil
		table.insert(results, if skipped then "any" else show(tonumber(text, base)))
	end
	for _, use in { function(): any return (text :: any) + 1 end, function(): any return -(text :: any) end, function(): any return (text :: any) .. 1 end, function(): any return math.abs(text :: any) end } do
		table.insert(results, gives(pcall(use)))
	end
	line(`tonumber\t{index}`, results)
end
line("tonumber\targuments", {
	gives(pcall(tonumber :: any)), gives(pcall(tonumber, nil)), gives(pcall(tonumber, {})), gives(pcall(tonumber, true)), gives(pcall(tonumber, 12)), gives(pcall(tonumber, "1", 1)), gives(pcall(tonumber, "1", 37)),
	gives(pcall(tonumber, "1", 0)), gives(pcall(tonumber, "1", -5)), gives(pcall(tonumber, "1", 1.5)), gives(pcall(tonumber, "11", 2.9)), gives(pcall(tonumber, "1", "8")), gives(pcall(tonumber, "1", "x")), gives(pcall(tonumber, 10, 16)),
	gives(pcall(tonumber, 1.5, 16)), gives(pcall(tonumber, nil, 16)), gives(pcall(tonumber, {}, 16)), gives(pcall(tonumber, "1", nil)), gives(pcall(tonumber, "1", {})),
})
