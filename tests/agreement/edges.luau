-- One small example for every kind of difference that was ever found between our interpreter and official Luau, and for
-- what random cases don't reach. compare.mjs puts prelude.luau in front. What official Luau gives is recorded in
-- edges.level0.txt and edges.level1.txt (`node tests/run.mjs agreement --save`), so that Cargo's tests need no official Luau.
-- Where ours differs for a good reason, edges.known.txt says so.
local huge, zero, three, five = math.huge, 0, 3, 5

-- The remainder is `a - floor(a / b) * b`, with everything that this loses.
C("modulo by infinity", function() return five % huge, -five % huge, five % -huge, huge % five, huge % huge end)
C("modulo by infinity, known in advance", function() return 5 % math.huge, -5 % math.huge, 5 % (1 / 0), (1 / 0) % 5 end)
C("modulo of a huge number", function() return 1e300 % 255, 1e300 % five, 1e16 % 0.1, 2 ^ 53 % three, (2 ^ 53 + 2) % three, 1e308 % 1e-308 end)
C("modulo by zero", function() return five % zero, five % -zero, zero % zero, 5 % 0, 0 % 0 end)
C("modulo and the sign of zero", function() return -zero % three, zero % -three, -zero % -three, -three % three, three % -three, -0 % 3, 6 % -3 end)
C("modulo and signs", function() return 5 % 3, -5 % 3, 5 % -3, -5 % -3, 5.5 % 2, -5.5 % 2, 5.5 % -2 end)
C("modulo of tiny numbers", function() return 5e-324 % three, -5e-324 % three, 5e-324 % 5e-324, 1e-300 % 1e-310, 0 / 0 % three, three % (0 / 0) end)
C("modulo as an assignment", function() local a, b = five, 1e300 a %= huge b %= 255 return a, b end)
C("modulo of texts", function() return "5" % math.huge, "1e300" % "255", "-0" % 3 end)
C("math.fmod is not modulo", function() return math.fmod(five, huge), math.fmod(1e300, 255), math.fmod(-five, three), math.fmod(-zero, three), math.fmod(five, zero) end)
C("floor division", function() return five // huge, -five // huge, five // zero, -five // zero, zero // zero, -zero // three, 1e300 // 255 end)

-- A known power of 2, 0.5 or 3 is worked out with a multiplication or a square root. Level 0 knows no numbers in advance.
C("power 0.5 known in advance", function() local a, b = -huge, -zero return a ^ 0.5, b ^ 0.5, a ^ -0.5 end)
C("power 0.5 not known in advance", function() local a, half = -huge, 0.25 half *= 2 return a ^ half, (-zero) ^ half end)
C("power 0.5 of numbers known in advance", function() return (-math.huge) ^ 0.5, (-0) ^ 0.5, (-1 / 0) ^ 0.5 end)
C("power from a local that never changes", function() local half = 0.5 local a = -huge return a ^ half end)
C("power from a sum known in advance", function() local a = -huge return a ^ (1 / 4 + 1 / 4), a ^ (-(-0.5)), a ^ tonumber("0.5") end)
C("power from a constant table", function() local t = { half = 0.5 } local a = -huge return a ^ t.half end)
C("power from a constant condition", function() local a = -huge return a ^ (if true then 0.5 else 1), a ^ (nil or 0.5), a ^ (true and 0.5) end)
C("power 2 and 3", function() local a = 1.1 return a ^ 2, a ^ 3, a ^ 4, a ^ 1, 1e200 ^ 2, (-huge) ^ 3 end)

-- The shortest digits, and of two equally short ones the even one.
C("number between two texts", function() return 2 ^ 53 / 4294967295, 5e-324, 2 ^ -1074, 9007199254740993, 2 ^ 63, 2 ^ 64, 1.7976931348623157e308 end)
C("number as a text", function() return `{0.1 + 0.2} {1 / 3} {1e15} {1e16} {1e21} {1e22} {1e-5} {1e-7} {123456.789} {-0} {0 / 0} {1 / 0} {-1 / 0}` end)
C("number as a text at the change to powers of ten", function() return tostring(999999999999999900000), tostring(1e20), 1e21 .. "", 0.0001 .. "", 0.00001 .. "", 0.000001 .. "" end)
C("steps between neighbours as texts", function() return tostring(1 - 2 ^ -53), tostring(1 + 2 ^ -52), tostring(2 ^ 53 - 1), tostring(2 ^ 53 + 2), tostring(2.2250738585072014e-308 - 5e-324) end)

C("text to number: long hexadecimal", function() return tonumber("0xffffffffffffffffff"), tonumber("0x10000000000000000"), tonumber("0xfffffffffffffbff"), tonumber("-0xffffffffffffffffff") end)
C("text to number: hexadecimal fraction and exponent", function() return tonumber("0x1F0.5"), tonumber("0x.8"), tonumber("0x8."), tonumber("0x1p4"), tonumber("0x1p-1074"), tonumber("0x."), tonumber("0x1p") end)
C("text to number: arithmetic converts the same way", function() return "0x1F0.5" + 0, "0x1p4" * 1, -"0x.8", "0x10" // 3, "inf" + 0 end)
C("text to number: spaces", function() return tonumber(" 7 "), tonumber("\t\n\v\f\r7\r\f"), tonumber("\u{a0}7"), tonumber("7 7"), tonumber("- 7"), tonumber("") end)
C("text to number: zero byte", function() return tonumber("7\0"), tonumber("7\0" .. "8"), tonumber("\0" .. "7"), tonumber("7\0", 10) end)
C("text to number: too large or too small", function() return tonumber("1e400"), tonumber("-1e400"), tonumber("1e-400"), tonumber("-1e-400"), tonumber(string.rep("9", 400)) end)
C("text to number: words", function() return tonumber("inf"), tonumber("-Infinity"), tonumber("nan"), tonumber("nan(1)"), tonumber("infinit"), tonumber("true") end)
C("text to number: bases", function() return tonumber("ff", 16), tonumber("0xff", 16), tonumber("-ff", 16), tonumber("zz", 36), tonumber("8", 8), tonumber("ffffffffffffffffff", 16), tonumber("1.5", 10), tonumber(" 11 ", 2) end)
C("text to number: wrong base", function() return pcall(tonumber, "1", 37) end)
C("text to number: wrong argument", function() return pcall(tonumber, {}, 16) end)
C("text to number: no argument", function() return pcall(tonumber :: any) end)
C("text to number: not a number", function() return tonumber("hello"), tonumber(nil), tonumber({}) end)
C("arithmetic with a text that is no number", function() return tonumber("hello") :: any + 10 end)
C("arithmetic with a wrong text", function() return "hello" :: any + 10 end)

C("math.min and math.max with zeros", function() return math.min(0, -0), math.min(-0, 0), math.max(0, -0), math.max(-0, 0), math.min(zero, -zero, 1), math.max(-1, -zero, zero) end)
C("math.min and math.max with NaN", function() return math.min(0 / 0, 1), math.min(1, 0 / 0), math.max(0 / 0, 1), math.max(1, 0 / 0) end)
C("signed zero elsewhere", function() return math.abs(-zero), math.floor(-0.5), math.ceil(-0.5), math.round(-0.4), math.sign(-zero), -zero + 0, -zero - 0, zero * -1, math.clamp(-zero, 0, 1) end)
C("math.deg", function() return math.deg(1), math.deg(1.7976931348623157e308), math.deg(3), math.rad(180), math.rad(1e-323) end)
C("math.round", function() return math.round(0.5), math.round(-0.5), math.round(2.5), math.round(0.49999999999999994), math.round(4503599627370497) end)
C("math.ldexp and tiny results", function() return math.ldexp(1.5, -1075), math.ldexp(0.75, -1074), math.ldexp(1, -1075), math.ldexp(1.7976931348623157e308, -2098), math.ldexp(3, 1023) end)
C("math.noise far away", function() return math.noise(300.3, 0.1), math.noise(2 ^ 53 + 2, 0.5), math.noise(-1e300, 0.5) end)
C("math.random", function() math.randomseed(42) return math.random(), math.random(10), math.random(-5, 5), math.random(2 ^ 31 - 1) end)

-- What is worked out first, and which error comes out.
C("order: both sides, then the operation", function() return E("left", nil) + E("right", {}) end)
C("order: arguments, then the call", function() return E("function", nil)(E("one"), E("two")) end)
C("order: arguments, then the method", function() return E("object", nil):method(E("one"), E("two")) end)
C("order: method of an object", function() return T("object", 1):method(E("one"), E("two")) end)
C("order: method with several last results", function() local t = setmetatable({}, { __index = function(_, key) return function(...) return key, ... end end }) return t:name(E("one", 1), E("rest", 2, 3, 4)) end)
C("order: missing method", function() return ({} :: any):missing(E("one")) end)
C("order: index", function() return E("object", nil)[E("key")] end)
C("order: values, then their texts", function() return `{T("a", 1)}{E("b", 2)}{T("c", 3)}` end)
C("order: joined from the right", function() return T("a", 1) .. T("b", 2) .. T("c", 3) end)
C("order: several assignments", function() local t = T("t", 1) t[E("a", 1)], t[E("b", 2)], t[E("c", 3)] = E("x"), E("y"), E("z") return t.known end)
C("order: the same variable twice", function() local a, t = nil, {} :: any a, a = 1, 2 t.x, t.x = 1, 2 return a, t.x end)
C("order: exchanged values", function() local a, b, t = 1, 2, { 1, 2 } a, b = b, a t[1], t[2] = t[2], t[1] return a, b, t[1], t[2] end)
C("order: index and value of an assignment", function() local i, t = 1, {} :: any i, t[i] = i + 1, 20 return i, t[1], t[2] end)
C("order: assignment to nothing", function() (E("t", nil) :: any)[E("k", 1)] = E("v", 2) end)
C("order: table with a key given twice", function() local x = 1 local t = { x, [1] = "key" } local s = { [1] = "key", x } return t[1], s[1] end)
C("order: long table with keys in between", function() local x = 0 local t = { x, x, x, x, x, x, x, x, x, x, x, x, x, x, x, x, x, [17] = 1, [18] = 1, x, x } return t[17], t[18], t[19], #t end)
C("order: table values", function() return { E("a", 1), [E("k", "x")] = E("v", 2), E("b", 3) } end)
C("order: and, or", function() return E("a", nil) and E("b"), E("c", 1) or E("d"), (E("e", false) or E("f", nil)) == nil end)
C("order: if", function() return if E("a", false) then E("b") elseif E("c", 1) then E("d", 2) else E("e") end)
C("order: compound assignment", function() local t = T("t", 1) t[E("k", 1)] += E("v", 2) return t.known end)
C("order: return", function() return E("a", 1), E("b", nil) + 1, E("c") end)
C("order: comparisons", function() return T("a", 1) > T("b", 2), T("a", 1) >= T("b", 2), T("a", 1) ~= T("b", 2) end)
C("order: a function that changes a variable of the same assignment", function() local a, b = 1, 0 local function get() return a end a, b = 5, get() return a, b end)

C("error: number", function() error(42) end)
C("error: number without a place", function() error(42, 0) end)
C("error: other values", function() return pcall(error, nil), pcall(error, { 1 }), pcall(error, true) end)
C("error: text with a zero byte", function() error("a\0b") end)
C("error: long text", function() error(string.rep("x", 1000)) end)
C("assert: text with a zero byte", function() assert(false, "a\0b") end)
C("assert: text that is not UTF-8", function() assert(false, "\255\254") end)
C("assert: long text", function() assert(false, string.rep("x", 1000)) end)
C("assert: other values", function() return pcall(assert, false, 12), pcall(assert, nil), pcall(assert :: any) end)
C("error: index with a name that is not UTF-8", function() local t: any = nil return t["\255"] end)
C("error: index with a zero byte", function() local t: any = nil return t["a\0b"] end)
C("error: index with a long name", function() local t: any = nil return t[string.rep("x", 200)] end)
C("error: call of a field", function() local t: any = {} return t.a.b.c() end)
C("error: wrong format letter", function() return string.format("%\255", 1) end)
C("error in table.sort has no place", function() table.sort({ 1, "a", 2 } :: any) end)
C("error in table.sort: order function", function() table.sort({ 3, 1, 2, 5, 4 }, function() return true end) end)
C("error in table.insert has no place", function() table.insert(table.freeze({}), 1) end)
C("error in table.move has no place", function() table.move({ 1 }, 1, 1, 1, table.freeze({})) end)
C("error in rawset has no place", function() rawset(table.freeze({}), 1, 1) end)
C("error in table.concat", function() table.concat({ 1, {}, 3 } :: any) end)
C("error: readonly table", function() (table.freeze({}) :: any).x = 1 end)
C("error: key", function() return pcall(function() ({} :: any)[nil] = 1 end), pcall(function() ({} :: any)[0 / 0] = 1 end) end)
C("error: endless recursion", function() local function f(): number return 1 + f() end return pcall(f) end)
C("error: endless index", function() local t: any = {} setmetatable(t, { __index = t }) return pcall(function() return t.x end) end)
C("error: tostring", function() return tostring(setmetatable({}, { __tostring = function() return 1 :: any end })) end)
C("error: length", function() return #setmetatable({}, { __len = function() return "x" :: any end }) end)
C("error: loop", function() for i = 1, "x" :: any do end end)
C("error: step of zero", function() local n = 0 for i = 1, 3, 0 do n += 1 end return n end)
C("error: iterating nothing", function() for _ in nil :: any do end end)

C("string.pack without a value", function() return string.pack("!4 i1 i4", 5) end)
C("string.pack without two values", function() return string.pack("i1 i4 i4", 5) end)
C("string.pack without a text", function() return string.pack("s1") end)
C("string.packsize", function() return string.packsize("i4 !8 d b"), string.packsize("<!4 i1 i4"), pcall(string.packsize, "s1") end)
C("pattern: a place as an earlier capture", function() return string.find("ff", "(.*)()%2"), string.find("aa", "()a%1") end)
C("pattern: earlier captures", function() return string.match("abab", "(ab)%1"), pcall(string.match, "a", "%1"), pcall(string.match, "a", "(%1)") end)
C("string.format: text with a zero byte", function() return string.format("%5s|%.2s|%s|%-5s|", "a\0b", "a\0b", "a\0b", "a\0b") end)
C("string.format: long text", function() return #string.format("%5s", string.rep("a\0", 60)), #string.format("%.5s", string.rep("a", 200)), pcall(string.format, "%200s", "a") end)
C("string.format: numbers", function() return string.format("%d %5.2f %g %e %x %X %o %c %i %u %%", -7, 3.14159, 1e20, 12345.678, 255, 255, 8, 65, 9, 10) end)
C("string.format: not finite", function() return string.format("%f %5.1f %g %+f % f %05f", huge, -huge, huge, huge, huge, huge) end)
C("string.format: numbers that are too large", function() return string.format("%d", 2 ^ 63), string.format("%d", 2 ^ 64), string.format("%d", -2 ^ 64), string.format("%x", 2 ^ 63) end)
C("string.format: byte that is too large", function() return string.format("%c", 4294967295), string.format("%c", 256), string.format("%c", 321) end)
C("string functions with huge places", function() return string.sub("abc", 2, 1e300), string.sub("abc", -1e300, 2), string.byte("abc", 1e300) end)
C("string.reverse, string.upper", function() return string.reverse("abc\0"), string.upper("aé1"), string.lower("AÉ1") end)
C("two wrong arguments", function() return math.pow(nil :: any, {} :: any) end)

C("vector: floor division", function() return vector.create(1, 1, 7) // vector.create(1 / 3, 0.1, 2), vector.create(1, 7, -7) // 3 end)
C("vector: angle", function() return vector.angle(vector.create(1, 2, 3), vector.create(3, 2, 1)), vector.angle(vector.create(0, -2, 1 / 3), vector.create(1, 1, 1e10)) end)
C("vector: clamp and lerp", function() return vector.clamp(vector.create(1, 5, 9), vector.create(2, 2, 2), vector.create(6, 6, 6)), vector.lerp(vector.create(0, 1, 2), vector.create(1, 2, 3), 0.3) end)

C("list with holes: table.move", function() local t = table.move({ 7 }, 0, 1, 2) return t[1], t[2], t[3], #t end)
C("list with holes: length", function() local t: any = { 1, 2, 3 } t[2] = nil local s: any = {} s[1] = 1 s[2] = 2 s[4] = 4 return #t, #s end)
C("table functions", function() local t = { 5, 6, 7 } local seen = 0 table.foreach(t, function(k, v) seen += k * v end) table.foreachi(t, function(k, v) seen += v end) local n = table.getn(t) table.clear(t) return seen, n, #t end)
C("buffer functions", function()
	local b = buffer.create(16)
	buffer.fill(b, 0, 7, 4)
	buffer.writestring(b, 4, "hello", 4)
	buffer.copy(b, 8, b, 2, 4)
	return buffer.tostring(b), buffer.len(b), pcall(buffer.readu8, b, 16), pcall(buffer.writeu8, b, -1, 0)
end)
C("coroutine functions", function()
	local co = coroutine.create(function(a) E(coroutine.status(coroutine.running())) local b = coroutine.yield(a + 1, coroutine.isyieldable()) error("stop" .. b) end)
	local a, b, c = coroutine.resume(co, 1)
	local d, e = coroutine.resume(co, 2)
	return a, b, c, d, e, coroutine.status(co), coroutine.resume(co), coroutine.close(co)
end)
C("buffer: vectors", function()
	local b = buffer.create(16)
	buffer.writevectorf32x3(b, 1, vector.create(1, 1 / 3, -0))
	buffer.writevectorf32x2(b, 0, vector.create(2.5, 1e300, 7))
	return buffer.readvectorf32x3(b, 0), buffer.readvectorf32x2(b, 1), pcall(buffer.readvectorf32x3, b, 5)
end)
C("coroutine.finally", function()
	local co = coroutine.create(function() coroutine.finally(coroutine.running(), function(...) E("finally", ...) end) E("body") error("stop") end)
	return coroutine.resume(co)
end)
C("utf8.codes", function() local sum = 0 for place, code in utf8.codes("aé€") do sum += place * code end return sum, pcall(function() for _ in utf8.codes("\255") do end end) end)

local function many(...: number) return select("#", ...) end
C("call with 200 arguments", function()
	return many(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10,
		1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10,
		1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2)
end)
C("string.format: sign of a NaN made from two", function() local nan = tonumber("nan") return string.format("%g %g", nan, -nan), string.format("%g", math.noise(nan, -nan)) end)
C("table.sort: zero and minus zero are equal", function()
	local list = { -0, 0, -973, 0, 5, -0, 0, 3, -0, 1, 0 }
	table.sort(list)
	return table.unpack(list)
end)
C("table.sort: items that are equal for the order function", function()
	local list = {}
	for number = 1, 40 do list[number] = { score = number * 7 % 4, name = `n{number}` } end
	table.sort(list, function(a, b) return a.score > b.score end)
	local names = {}
	for place, item in list do names[place] = item.name end
	return table.concat(names, " ")
end)

-- Found by whole programs (programs.mjs). A function's own variable is read when the operation happens, not before.
C("order: a function changes the left operand", function()
	local n = 1
	local function change() n += 10 return 2 end
	return n + change(), n * change(), n < change(), n .. change(), (n) - change(), -n + change()
end)
C("order: a function changes the variable of a compound assignment", function()
	local n, t, u = 1, { x = 1 }, { x = 100 }
	local function change() n = 50 return 2 end
	local function other() t = u return 5 end
	n += change()
	local first = t
	t.x += other()
	return n, first.x, u.x
end)
C("order: a function changes the table or key of an index", function()
	local n, t = 1, { 10, 20, 30 }
	local function key() t = { 7, 8, 9 } return 2 end
	local a = t[key()]
	local function value() n = 3 return "set" end
	t[n] = value()
	return a, t[1], t[3], t[n - 0 + (function() n = 1 return 0 end)()]
end)
C("order: a function changes the object of a method call", function()
	local object: any = { n = 1, get = function(self, ...) return self.n, ... end }
	return object:get((function() object = { n = 2, get = function(self, ...) return "second", self.n, ... end } return 3 end)())
end)
C("order: arguments, lists and texts are read one after the other", function()
	local n = 1
	local function change() n += 1 return n end
	local t = { n, change(), n, change() }
	return n, change(), n, change(), `{n}{change()}{n}`, t[1], t[2], t[3], t[4]
end)
C("order: a function changes a variable of a several-part assignment", function()
	local a, b, t = 1, 2, {} :: any
	local function look() return a * 10 + b end
	a, b = 5, look()
	local first = b
	a, t.x, b = b, look(), a
	t.y, b = a, (function() a = 77 return 1 end)()
	return first, a, b, t.x, t.y
end)

-- The line of an error is that of the part that Luau compiled last, or of the end of what is called.
C("line: parts of an operation on several lines", function()
	local n: any, t: any = nil, {}
	local function line(body) return (select(2, pcall(body)) :: string):match(":(%d+):") end
	return line(function() return n
		+ t.x end), line(function() return n
		+ 1 end), line(function() return (t.a
		.. t
			.b) end), line(function() return -
		n end), line(function() return t
		.a
		.b end), line(function() return t.a[
		1] end), line(function() return t.a[
		t] end), line(function() return t
		< n end)
end)
C("line: a variable that never changes in an operation on several lines", function()
	local function line(body) return (select(2, pcall(body)) :: string):match(":(%d+):") end
	return line(function() local a: any = nil return 1
		+ 2
		+ a end), line(function() local a: any, n = nil, 1 return n
		+ a end), line(function() local a: any = nil return 1
		- (
			a) end), line(function() local a: any = "x" return a
		+ 1 end), line(function() local a: any, n = nil, 1 return n
		< a end), line(function() local a: any = nil return -
		a end), line(function() local a: any = nil return "x"
		.. a end), line(function() local a: any = nil return a
		.b end), line(function() local a: any, t = nil, {} :: any t[
		a] = 1 end), line(function() local a: any = nil a.x
		= a end), line(function() local n: any = 1 n
		.x
		.y = n end), line(function() for _ = 1,
		2 do local a: any = nil local _ = {} < 1
		+ a end end), line(function() local n, a: any = 1 n = 2 return n
		+ a end), line(function() local n, a: any = 1 return n
		+ a end), line(function() local a: any = nil, 1 return 1
		+ a end), line(function() local a: any = nil return a
		.. (
			a) end), line(function() local b, c = 1 c = {} return b
		and b
		<= c or 1 end), line(function() local b = {} return (
		b)
		== 1
		< b end), line(function() local b = {} :: any return 1
		+ (if b
		then b
		else 1) end), line(function() local b = nil :: any b = nil return 1
		+ (if b
		then 1
		else b) end)
end)
C("line: a table that never leaves its function", function()
	return (select(2, pcall(function() local t = {} return 1
		== (if t
		then t
		else 1)
		< t end)) :: string):match(":(%d+):")
end)
C("line: calls on several lines", function()
	local t: any = {}
	local function line(body) return (select(2, pcall(body)) :: string):match(":(%d+):") end
	return line(function() t
		.gone(1,
		2) end), line(function() t:gone(
		1) end), line(function() t
		:gone(1) end), line(function() (function()
			error("inside")
		end)(
		) end), line(function() (function()
			error("caller", 2)
		end)() end)
end)
C("line: assignments and loops on several lines", function()
	local t: any = {}
	local function line(body) return (select(2, pcall(body)) :: string):match(":(%d+):") end
	return line(function() t
		.gone
		.x = 1 end), line(function() t.gone[
		"x"] = 1 end), line(function() t.gone
		.x += 1 end), line(function() for i = 1,
		{} do end end), line(function() for _ in
		5 do end end), line(function() t.x
		-= 1 end)
end)
C("for: which wrong value is named", function() return select(2, pcall(function() for _ = {} :: any, "x" :: any, nil :: any do end end)), select(2, pcall(function() for _ = 1, "x" :: any, {} :: any do end end)), select(2, pcall(function() for _ = 1, 2, {} :: any do end end)) end)
C("coroutine.wrap: an error that is a number", function() return pcall(coroutine.wrap(function() error(5, 0) end)), pcall(function() coroutine.wrap(function() error(5, 0) end)() end) end)
C("coroutine.finally: errors without a place", function()
	local co = coroutine.create(function() end)
	coroutine.resume(co)
	return pcall(function() coroutine.finally(co, print) end)
end)
C("coroutine.finally: a callback that yields", function()
	local log = {}
	local outer = coroutine.wrap(function()
		local co = coroutine.create(function(...) return "result", ... end)
		coroutine.finally(co, function(...) table.insert(log, `first {select("#", ...)}`) table.insert(log, coroutine.yield("from first", ...)) end)
		coroutine.finally(co, function(...) table.insert(log, coroutine.yield("from second", ...)) end)
		return "resumed", coroutine.resume(co, 7)
	end)
	local a, b, c, d = outer()
	local e, f, g = outer("one")
	return a, b, c, d, e, f, g, select("#", outer("two")), table.concat(log, "; ")
end)
C("coroutine.finally: callbacks of close, and which coroutine they run in", function()
	return coroutine.wrap(function()
		local me = coroutine.running()
		local co = coroutine.create(function() coroutine.yield() end)
		coroutine.resume(co)
		local where
		coroutine.finally(co, function(...) where = coroutine.running() == me E(coroutine.status(co), ...) end)
		local a, b = coroutine.close(co)
		local broken = coroutine.create(function() end)
		coroutine.finally(broken, function() error("callback") end)
		return a, b, where, coroutine.status(co), coroutine.close(broken)
	end)()
end)
C("coroutine.finally: many callbacks of the library", function()
	local co = coroutine.create(function() return 1 end)
	for _ = 1, 5000 do coroutine.finally(co, type) end
	return coroutine.resume(co)
end)
C("xpcall: which missing argument is named", function() return pcall(xpcall :: any) end)
C("bit32: the distance is checked before the number", function() return pcall(bit32.rrotate :: any), pcall(bit32.lrotate :: any, "x", "y") end)
C("next: a wrong key", function() return pcall(function() return next({}, "gone") end) end)
C("weak tables: a removed key isn't kept", function()
	local weak = setmetatable({}, { __mode = "k" }) :: any
	local strong = {} :: any
	coroutine.wrap(function() local key = {} weak[key] = 1 strong[key] = 1 strong[key] = nil end)();
	(collectgarbage :: any)("collect")
	return next(weak) == nil, next(strong) == nil
end)
C("call with 253 arguments, which takes 254 registers", function() return many(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2) end)
C("150 variables and a call with 104 arguments", function()
	local v1, v2, v3, v4, v5, v6, v7, v8, v9, v10, v11, v12, v13, v14, v15, v16, v17, v18, v19, v20, v21, v22, v23, v24, v25, v26, v27, v28, v29, v30, v31, v32, v33, v34, v35, v36, v37, v38, v39, v40, v41, v42, v43, v44, v45, v46, v47, v48, v49, v50, v51, v52, v53, v54, v55, v56, v57, v58, v59, v60, v61, v62, v63, v64, v65, v66, v67, v68, v69, v70, v71, v72, v73, v74, v75, v76, v77, v78, v79, v80, v81, v82, v83, v84, v85, v86, v87, v88, v89, v90, v91, v92, v93, v94, v95, v96, v97, v98, v99, v100, v101, v102, v103, v104, v105, v106, v107, v108, v109, v110, v111, v112, v113, v114, v115, v116, v117, v118, v119, v120, v121, v122, v123, v124, v125, v126, v127, v128, v129, v130, v131, v132, v133, v134, v135, v136, v137, v138, v139, v140, v141, v142, v143, v144, v145, v146, v147, v148, v149, v150 = 1
	return many(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3), v1, v150
end)
C("ipairs: only what is in the table itself", function()
	local t = setmetatable({ 1, 2 }, { __index = function(_, key) E("__index", key) return if key < 5 then key else nil end }) :: any
	local step, _, start = ipairs(t)
	for index, value in ipairs(t) do E(index, value) end
	return start, step(t, 1), step(t, 2), select("#", step(t, 2)), pcall(ipairs :: any, newproxy()), pcall(step :: any, 1, "x")
end)
C("__len: what it is called with", function() return #(setmetatable({}, { __len = function(...) return select("#", ...) end }) :: any) end)
C("bit32 and buffer: a number outside of 64 bits", function()
	local bytes = buffer.create(4)
	buffer.writeu32(bytes, 0, 1e21)
	return buffer.readu32(bytes, 0), bit32.bor(1e21), bit32.bor(-1e21)
end)
C("buffer.create: a size that is too large", function() return pcall(buffer.create, 2 ^ 30 + 1) end)
C("functions without a name", function()
	local names = {}
	for index, f in { (string.gmatch("a", "a")), coroutine.wrap(print), (utf8.codes("a")), (ipairs({})), next, (pairs({})) } :: { any } do names[index] = `<{debug.info(f, "n")}>` end
	return table.concat(names), pairs({}) == next, pcall((utf8.codes("a")) :: any, {}, 1)
end)
C("line: debug.traceback and debug.info", function()
	local function lines() return debug.info(2, "l"), (string.gsub(debug.traceback(), "%[string.-%]", "")) end
	local function outer(...) return ... end
	return outer(
		lines(
			1,
			2
		)
	), (outer(debug
		.traceback(
		"x")))
end)
C("debug.traceback: a message with a zero byte", function() return (string.gsub(debug.traceback("a\0b"), "\n.*", "")) end)
C("a table with minus zero as a key, after zero was set to nil", function()
	local plain, after = { [-0] = 1 }, { [0] = nil, [-0] = 1 } :: any
	return next(plain), next(after)
end)
