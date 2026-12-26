// Makes small Luau functions at random, for the comparison with official Luau (compare.mjs).
//
// A case depends only on its number, so one number is enough to repeat it. It is a tree, so that the comparison can cut
// it down to the smallest one that still shows the difference.

/** splitmix32: neighbouring seeds give unrelated numbers. */
export class Random {
	constructor(seed) {
		this.state = seed >>> 0;
	}
	next() {
		this.state = (this.state + 0x9e3779b9) >>> 0;
		let z = this.state;
		z = Math.imul(z ^ (z >>> 16), 0x21f0aaad);
		z = Math.imul(z ^ (z >>> 15), 0x735a2d97);
		return (z ^ (z >>> 15)) >>> 0;
	}
	below(limit) {
		return Math.floor((this.next() / 2 ** 32) * limit);
	}
	chance(share) {
		return this.next() / 2 ** 32 < share;
	}
	pick(list) {
		return list[this.below(list.length)];
	}
}

// A node has a kind (what it can be replaced by), the operation it stands for, and its text with nodes in between.
export const node = (kind, op, ...parts) => ({ kind, op, parts });
// With `join`, that stands between the parts that aren't empty.
export const text = (it) => (typeof it === "string" ? it : it.join ? it.parts.map(text).filter(Boolean).join(it.join) : it.parts.map(text).join(""));
export const children = (it) => it.parts.filter((part) => typeof part !== "string");

/** The names of all operations in a case. */
export function operations(it, found = new Set()) {
	if (it.op) for (const op of it.op.split(" ")) found.add(op);
	for (const child of children(it)) operations(child, found);
	return found;
}

const NUMBERS = [
	"0", "1", "2", "3", "7", "10", "0.5", "0.1", "1/3", "2.5", "255", "256", "1e15", "1e16", "1e21", "1e22", "1e-5", "1e-6", "1e-7", "1e300", "1e308", "5e-324",
	"2.2250738585072014e-308", "2.225073858507201e-308", "1.7976931348623157e308", "2^31", "2^32", "2^52", "2^53", "2^53 + 1", "2^63", "2^64", "4294967295", "2147483647",
	"0x1F", "0xffffffffffffffff", "0b101", "1_000", "math.pi", "math.huge", "0/0", "0.1 + 0.2", "9007199254740993", "123456789012345678",
];
const TEXTS = [
	`""`, `"a"`, `"abc"`, `"héllo"`, `"a\\0b"`, `"10"`, `" 7 "`, `"0x1F"`, `"1e2"`, `"nan"`, `"inf"`, `"-0"`, `"0x"`, `"1e"`, `"."`, `".5"`, `"5."`, `"+3"`, `"- 3"`, `"--3"`, `"\\t12\\n"`, `"12a"`, `"1 2"`,
	`"0x1p4"`, `"0x1F0.5"`, `"0xffffffffffffffffff"`, `"1e400"`, `"1e-400"`, `"Infinity"`, `"1_000"`, `"12\\0"`, `"\\0"`, `"%d"`, `"z"`, `"FF"`, `"777"`, `"-ff"`,
];

/** A number as Luau source, any 64 bits of it. */
function anyNumber(random) {
	const view = new DataView(new ArrayBuffer(8));
	view.setUint32(0, random.next());
	view.setUint32(4, random.next());
	const n = view.getFloat64(0);
	return Number.isFinite(n) ? `${n}`.replace("+", "") : "1e999";
}

/** A text that is a number, or nearly. */
function numberText(random) {
	const digits = (set, most) => Array.from({ length: random.below(most + 1) }, () => random.pick(set)).join("");
	const space = () => random.pick(["", "", "", "", " ", "\\t", "\\n ", "\\v", "\\f\\r"]);
	const sign = () => random.pick(["", "", "", "-", "+"]);
	let body;
	if (random.chance(0.4)) {
		body = random.pick(["0x", "0X"]) + digits([..."0123456789abcdefABCDEF"], random.pick([3, 16, 40]));
		if (random.chance(0.3)) body += "." + digits([..."0123456789abcdef"], 20);
		if (random.chance(0.3)) body += random.pick(["p", "P"]) + sign() + digits([..."0123456789"], 4);
	} else {
		body = digits([..."0123456789"], random.pick([3, 17, 40]));
		if (random.chance(0.5)) body += "." + digits([..."0123456789"], random.pick([3, 25]));
		if (random.chance(0.4)) body += random.pick(["e", "E"]) + sign() + digits([..."0123456789"], 3);
	}
	if (random.chance(0.08)) body += random.pick(["x", "g", " 1", "\\0", "\\0zz", "é", "\\u{a0}", "f", "_1"]);
	return `"${space()}${sign()}${body}${space()}"`;
}

const ARITHMETIC = ["+", "-", "*", "/", "//", "%", "^"];
const ONE_NUMBER = ["abs", "acos", "asin", "atan", "ceil", "cos", "cosh", "deg", "exp", "floor", "log", "log10", "rad", "round", "sign", "sin", "sinh", "sqrt", "tan", "tanh"];
const TWO_NUMBERS = ["atan2", "fmod", "pow", "log"];
const BITS = ["arshift", "band", "bor", "bxor", "lrotate", "lshift", "rrotate", "rshift"];
const FORMATS = ["%d", "%5d", "%-5d|", "%05d", "%+d", "%i", "%u", "%x", "%X", "%o", "%#x", "%.3f", "%10.2f", "%f", "%e", "%.0e", "%E", "%g", "%.3g", "%.14g", "%.17g", "%G", "%c", "%s", "%5s", "%.2s", "%*", "%q", "%5.1f", "%%%d"];
const PACKS = ["b", "B", "h", ">H", "<i4", ">I4", "<i3", ">i7", "i8", "j", "T", "d", ">f", "n", "!4 i1 i4", "i16", "I17"];
const PATTERN_PARTS = [".", "%a", "%d", "%w", "%s", "%p", "%x", "%l", "%u", "%c", "%A", "%.", "a", "b", "0", "1", "x", "[abc]", "[^a-c]", "[%d.]", "[]]", "[a-]", "%z"];
const LISTS = ["string.split", "table.clone", "table.create", "table.move", "table.pack", "table.insert", "table.remove", "table.sort"];

export class Maker {
	constructor(random) {
		this.random = random;
		this.events = 0;
		this.locals = [];
	}

	/** One of several ways, each with a weight. */
	choose(ways) {
		let left = this.random.below(ways.reduce((sum, [weight]) => sum + weight, 0));
		for (const [weight, make] of ways) if ((left -= weight) < 0) return make();
	}

	event() {
		return `e${++this.events}`;
	}

	literal() {
		const { random } = this;
		const value = random.chance(0.7) ? random.pick(NUMBERS) : random.chance(0.5) ? anyNumber(random) : `${random.below(2000) - 1000}`;
		// With and without brackets: they are the same number, but Luau's compiler sees them in different places.
		const simple = /^[\w.]+$/.test(value) && random.chance(0.5);
		return node("number", null, simple ? value : `(${random.chance(0.2) && !value.startsWith("-") ? "-" : ""}${value})`);
	}

	number(depth) {
		const { random } = this;
		if (depth <= 0 || random.chance(0.2)) {
			const local = this.locals.length && random.chance(0.4) ? random.pick(this.locals) : null;
			return local ? node("number", null, local) : this.literal();
		}
		const number = () => this.number(depth - 1);
		return this.choose([
			[30, () => {
				const op = random.pick(ARITHMETIC);
				return node("number", op, "(", number(), ` ${op} `, number(), ")");
			}],
			[8, () => node("number", "%", "(", number(), " % ", number(), ")")],
			[4, () => node("number", "unary-minus", "(-", number(), ")")],
			[4, () => node("number", "#text", "(#", this.text(depth - 1), ")")],
			[3, () => node("number", "#table", "(#", this.list(depth - 1), ")")],
			[10, () => {
				const name = random.pick(ONE_NUMBER);
				return node("number", `math.${name}`, `math.${name}(`, number(), ")");
			}],
			[5, () => {
				const name = random.pick(TWO_NUMBERS);
				return node("number", `math.${name}`, `math.${name}(`, number(), ", ", number(), ")");
			}],
			[7, () => {
				const name = random.pick(["min", "max"]);
				const parts = [number()];
				for (let more = 1 + random.below(3); more > 0; more--) parts.push(", ", number());
				return node("number", `math.${name}`, `math.${name}(`, ...parts, ")");
			}],
			[3, () => {
				const name = random.pick(["clamp", "lerp"]);
				return node("number", `math.${name}`, `math.${name}(`, number(), ", ", number(), ", ", number(), ")");
			}],
			[1, () => node("number", "math.map", "math.map(", number(), ", ", number(), ", ", number(), ", ", number(), ", ", number(), ")")],
			[2, () => node("number", "math.ldexp", "math.ldexp(", number(), `, ${random.below(2300) - 1150})`)],
			[2, () => {
				const name = random.pick(["frexp", "modf"]);
				return random.chance(0.5) ? node("number", `math.${name}`, `(math.${name}(`, number(), "))") : node("number", `math.${name} select`, `select(2, math.${name}(`, number(), "))");
			}],
			[1, () => node("number", "math.noise", "math.noise(", number(), ", ", number(), ")")],
			[9, () => node("number", "tonumber", "(tonumber(", random.chance(0.6) ? node("text", null, numberText(random)) : this.text(depth - 1), ") or 3)")],
			[4, () => {
				// Bases 2 and 16 also allow a sign in front of their digits, and 16 allows 0x.
				const base = random.pick([8, 11, 16, 16, 36]);
				return node("number", "tonumber(base)", "(tonumber(", random.chance(0.6) ? node("text", null, numberText(random)) : this.text(depth - 1), `, ${base}) or 3)`);
			}],
			[4, () => {
				const name = random.pick(BITS);
				const shift = !["band", "bor", "bxor"].includes(name);
				return node("number", `bit32.${name}`, `bit32.${name}(`, this.whole(), shift ? `, ${random.below(80) - 40})` : ", ", ...(shift ? [] : [this.whole(), ")"]));
			}],
			[2, () => {
				const name = random.pick(["bnot", "byteswap", "countlz", "countrz"]);
				return node("number", `bit32.${name}`, `bit32.${name}(`, this.whole(), ")");
			}],
			[1, () => node("number", "bit32.extract", "bit32.extract(", this.whole(), `, ${random.below(20)}, ${1 + random.below(12)})`)],
			[3, () => node("number", "string.byte", "(string.byte(", this.text(depth - 1), `, ${random.below(7) - 3}) or 0)`)],
			[2, () => node("number", "string.find", "(string.find(", this.text(depth - 1), ", ", this.text(0), ", 1, true) or -1)")],
			[4, () => node("number", "index", "(", this.list(depth - 1), `[${1 + random.below(3)}] or -5)`)],
			[2, () => node("number", "table.unpack select", "(select(", `${1 + random.below(3)}, table.unpack(`, this.list(depth - 1), ")) or 4)")],
			[2, () => node("number", "select", `select("#", `, this.any(depth - 1), ", ", this.any(depth - 1), ")")],
			[4, () => node("number", "if-else", "(if ", this.truth(depth - 1), " then ", number(), " else ", number(), ")")],
			[3, () => node("number", "and-or", "(", this.truth(depth - 1), " and ", number(), " or ", number(), ")")],
			[4, () => node("number", "event", `E("${this.event()}", `, number(), ")")],
			[3, () => {
				const op = random.pick(ARITHMETIC);
				const word = node("text", null, random.pick([`"10"`, `" 0x1F "`, `"1e2"`, `"-0"`, `"2"`, `"0.5"`]));
				return node("number", `${op} text-as-number`, "(", ...(random.chance(0.5) ? [word, ` ${op} `, number()] : [number(), ` ${op} `, word]), ")");
			}],
			[12, () => this.libraryNumber(depth - 1)],
			[1, () => node("number", "function-call", "(function(a, b) return a - b end)(", number(), ", ", number(), ")")],
		]);
	}

	/** A pattern for `string.find` and the others. A few of them are wrong. */
	pattern() {
		const { random } = this;
		const some = (most) => Array.from({ length: 1 + random.below(most) }, () => random.pick(PATTERN_PARTS) + random.pick(["", "", "*", "+", "-", "?"])).join("");
		const middle = random.chance(0.4) ? `(${some(2)})${random.pick(["", some(1), "()", "%1", "(%d*)"])}` : some(3);
		const special = random.chance(0.1) ? random.pick(["%f[%w]", "%b<>", "%", "[a", "(", ")", "%2", "%f"]) : "";
		return `"${random.chance(0.2) ? "^" : ""}${middle}${special}${random.chance(0.2) ? "$" : ""}"`;
	}

	vector() {
		return `vector.create(${[0, 0, 0].map(() => this.random.pick(["0", "1", "-2", "0.5", "3.25", "1e10", "-0", "1/3", "math.huge"])).join(", ")})`;
	}

	/** Functions of the libraries that give a number. */
	libraryNumber(depth) {
		const { random } = this;
		return this.choose([
			[3, () => node("number", "string.unpack string.pack", "(function() local f = ", `"${random.pick(PACKS)}"`, " return (string.unpack(f, string.pack(f, ", ...(random.chance(0.8) ? [this.whole()] : ["1, ", this.whole()]), "))) end)()")],
			[3, () => {
				const [write, read] = [random.pick(["i8", "u8", "i16", "u16", "i32", "u32", "f32", "f64"]), random.pick(["i8", "u8", "i16", "u16", "i32", "u32", "f32", "f64"])];
				const value = write[0] === "f" ? this.number(depth) : this.whole();
				return node("number", `buffer.write${write} buffer.read${read}`, "(function() local b = buffer.create(12) ", `buffer.write${write}(b, ${random.below(12)}, `, value, `) return buffer.read${read}(b, ${random.below(12)}) end)()`);
			}],
			[1, () => node("number", "buffer.writebits buffer.readbits", "(function() local b = buffer.create(8) ", `buffer.writebits(b, ${random.below(40)}, ${random.below(33)}, `, this.whole(), `) return buffer.readbits(b, ${random.below(40)}, ${random.below(33)}) end)()`)],
			[2, () => {
				const name = random.pick(["dot", "angle"]);
				return node("number", `vector.${name}`, `vector.${name}(${this.vector()}, ${this.vector()})`);
			}],
			[1, () => node("number", "vector.magnitude", `vector.magnitude(${this.vector()})`)],
			[2, () => node("number", "utf8.len", "(utf8.len(", this.text(depth), ") or -1)")],
			[1, () => node("number", "utf8.codepoint", "utf8.codepoint(", this.text(depth), `, ${1 + random.below(2)})`)],
			[1, () => node("number", "utf8.offset", "(utf8.offset(", this.text(depth), `, ${random.below(5) - 2}) or -1)`)],
			[3, () => node("number", "string.find pattern", "(string.find(", this.text(depth), `, ${this.pattern()}`, random.chance(0.3) ? `, ${random.below(7) - 3}` : "", ") or -1)")],
			[1, () => node("number", "string.len", "string.len(", this.text(depth), ")")],
			[1, () => node("number", "table.find", "(table.find(", this.list(depth), ", ", this.number(0), ") or -1)")],
			[1, () => node("number", "table.maxn", "table.maxn(", this.list(depth), ")")],
			[1, () => node("number", "rawlen", "rawlen(", this.list(depth), ")")],
			[1, () => node("number", "rawget", "(rawget(", this.list(depth), `, ${random.below(4)}) or -1)`)],
			[1, () => node("number", "bit32.replace", "bit32.replace(", this.whole(), ", ", this.whole(), `, ${random.below(24)}, ${1 + random.below(12)})`)],
		]);
	}

	/** Functions of the libraries that give a text. */
	libraryText(depth) {
		const { random } = this;
		return this.choose([
			[2, () => node("text", "string.pack", `string.pack("${random.pick(PACKS)}", `, this.whole(), ")")],
			[1, () => node("text", "string.pack", `string.pack("${random.pick(["s1", "z", "s2", "c5", "s"])}", `, this.text(depth), ")")],
			[4, () => node("text", "string.match pattern", "(string.match(", this.text(depth), `, ${this.pattern()}) or "none")`)],
			[3, () => node("text", "string.gsub pattern", "(string.gsub(", this.text(depth), `, ${this.pattern()}, "${random.pick(["<%0>", "%1", "", "%%", "x"])}"${random.pick(["", "", ", 1"])}))`)],
			[1, () => node("text", "string.gsub callback", "(string.gsub(", this.text(depth), `, ${this.pattern()}, function(a, b) return b or ${random.pick(["nil", "a", "#tostring(a)"])} end))`)],
			[1, () => node("text", "utf8.char", `utf8.char(${random.pick([65, 233, 8364, 128512, 0])}, ${random.below(3000)})`)],
			[1, () => node("text", "vector tostring", `tostring(${this.vector()} ${random.pick(["+", "-", "*", "/", "//"])} ${this.vector()})`)],
			[1, () => {
				const name = random.pick(["cross", "max", "min"]);
				return node("text", `vector.${name}`, `tostring(vector.${name}(${this.vector()}, ${this.vector()}))`);
			}],
			[1, () => {
				const name = random.pick(["normalize", "floor", "ceil", "abs", "sign"]);
				return node("text", `vector.${name}`, `tostring(vector.${name}(${this.vector()}))`);
			}],
			[1, () => node("text", "buffer.fromstring buffer.tostring", "buffer.tostring(buffer.fromstring(", this.text(depth), "))")],
			[1, () => node("text", "buffer.readstring", "buffer.readstring(buffer.fromstring(", this.text(depth), `), ${random.below(3)}, ${random.below(3)})`)],
			[1, () => node("text", "table.concat", "table.concat(", this.list(depth), `, "+", ${random.below(3)}, ${random.below(4)})`)],
		]);
	}

	libraryTruth(depth) {
		const { random } = this;
		return this.choose([
			[1, () => node("truth", "bit32.btest", "bit32.btest(", this.whole(), ", ", this.whole(), ")")],
			[1, () => node("truth", "rawequal", "rawequal(", this.any(depth), ", ", this.any(depth), ")")],
			[1, () => node("truth", "table.freeze table.isfrozen", "table.isfrozen(table.freeze(", this.list(depth), "))")],
			[1, () => node("truth", "next", "(next(", this.list(depth), ") == 1)")],
			[1, () => node("truth", "vector ==", `(${this.vector()} == ${this.vector()})`)],
		]);
	}

	libraryList(depth) {
		const { random } = this;
		const name = random.pick(LISTS);
		// Always a list without holes: what `#` gives for one with holes, and the order of other keys, is Luau's own business.
		const thing = () => random.pick([() => this.number(depth), () => this.text(depth)])();
		const of = (...parts) => node("list", name, "(", ...parts, ")");
		if (name === "string.split") return of("string.split(", this.text(depth), `, "${random.pick([",", "", ".", "0", "1 "])}")`);
		if (name === "table.create") return of(`table.create(${random.below(4)}, `, thing(), ")");
		if (name === "table.pack") return of("table.pack(", thing(), ", ", thing(), ")");
		if (name === "table.clone") return of("table.clone(", this.list(depth), ")");
		if (name === "table.move") return of("table.move(", this.list(depth), `, 1, 1, ${1 + random.below(2)}`, ...(random.chance(0.5) ? [", ", this.list(depth)] : []), ")");
		const change = {
			"table.insert": () => [`table.insert(t, ${random.chance(0.5) ? "1, " : ""}`, thing(), ")"],
			"table.remove": () => [`table.remove(t${random.pick(["", ", 1", ", 2", ", 9"])})`],
			"table.sort": () => [`table.sort(t${random.pick(["", ", function(a, b) return a > b end"])})`],
		}[name]();
		return of("function() local t = ", this.list(depth), " ", ...change, " return t end)(");
	}

	/** A number that every computer turns into the same 32 bits. */
	whole() {
		return node("whole", null, `${this.random.pick([0, 1, 5, 255, 65536, 2147483647, 2147483648, 4294967295, 4294967296, -1, -8, this.random.next()])}`);
	}

	text(depth) {
		const { random } = this;
		if (depth <= 0 || random.chance(0.25)) return node("text", null, random.chance(0.75) ? random.pick(TEXTS) : numberText(random));
		const word = () => this.text(depth - 1);
		return this.choose([
			[10, () => {
				const parts = [random.pick([word, () => this.number(depth - 1)])()];
				for (let more = 1 + random.below(3); more > 0; more--) parts.push(" .. ", random.pick([word, () => this.number(depth - 1)])());
				// A number next to the dots needs a space, which is there.
				return node("text", "..", "(", ...parts, ")");
			}],
			[12, () => node("text", "tostring", "tostring(", random.pick([() => this.number(depth - 1), () => this.number(depth - 1), () => this.truth(depth - 1)])(), ")")],
			[4, () => node("text", "string.sub", "string.sub(", word(), `, ${random.below(10) - 4}, ${random.below(10) - 4})`)],
			[2, () => node("text", "string.rep", "string.rep(", word(), `, ${random.below(4)})`)],
			[2, () => node("text", "string.method", "(", word(), `):${random.pick(["upper", "lower", "reverse"])}()`)],
			[5, () => {
				const format = random.pick(FORMATS);
				const whole = /[duxXoci]\|?$/.test(format);
				const value = format.endsWith("c") ? `${random.below(256)}` : whole ? this.whole() : /[sq]$/.test(format) ? word() : this.number(depth - 1);
				return node("text", "string.format", `string.format("${format}", `, value, ")");
			}],
			[5, () => node("text", "interpolation", "`<{", this.any(depth - 1), "}|{", this.number(depth - 1), "}>`")],
			[2, () => node("text", "string.char", `string.char(${random.below(256)}, ${random.below(256)})`)],
			[2, () => node("text", "string.gsub", "(string.gsub(", word(), `, "${random.pick(["%d", "a", ".", "%s+", "[^%w]"])}", "<%0>"))`)],
			[2, () => node("text", "table.concat", "table.concat(", this.list(depth - 1), `, "${random.pick(["", ",", "--"])}")`)],
			[1, () => node("text", "event", `E("${this.event()}", `, word(), ")")],
			[2, () => node("text", "if-else", "(if ", this.truth(depth - 1), " then ", word(), " else ", word(), ")")],
			[14, () => this.libraryText(depth - 1)],
			[1, () => node("text", "type", `${random.pick(["type", "typeof"])}(`, this.any(depth - 1), ")")],
		]);
	}

	truth(depth) {
		const { random } = this;
		if (depth <= 0) return node("truth", null, random.pick(["true", "false", "nil"]));
		return this.choose([
			[10, () => {
				const op = random.pick(["<", "<=", ">", ">=", "==", "~="]);
				return node("truth", `${op} compare-numbers`, "(", this.number(depth - 1), ` ${op} `, this.number(depth - 1), ")");
			}],
			[5, () => {
				const op = random.pick(["<", "<=", ">", ">=", "==", "~="]);
				return node("truth", `${op} compare-texts`, "(", this.text(depth - 1), ` ${op} `, this.text(depth - 1), ")");
			}],
			[2, () => node("truth", "== compare-any", "(", this.any(depth - 1), " == ", this.any(depth - 1), ")")],
			[4, () => {
				const op = random.pick(["and", "or"]);
				return node("truth", op, "(", this.truth(depth - 1), ` ${op} `, this.any(depth - 1), ")");
			}],
			[3, () => node("truth", "not", "(not ", this.any(depth - 1), ")")],
			[1, () => node("truth", "event", `E("${this.event()}", `, this.truth(depth - 1), ")")],
			[2, () => this.libraryTruth(depth - 1)],
			[1, () => {
				const name = random.pick(["isnan", "isinf", "isfinite"]);
				return node("truth", `math.${name}`, `math.${name}(`, this.number(depth - 1), ")");
			}],
		]);
	}

	list(depth) {
		if (depth > 0 && this.random.chance(0.3)) return this.libraryList(depth - 1);
		const parts = [];
		for (let count = 1 + this.random.below(3); count > 0; count--) parts.push(parts.length ? ", " : "", this.random.chance(0.8) ? this.number(depth - 1) : this.text(depth - 1));
		return node("list", "table", "({", ...parts, "})");
	}

	any(depth) {
		return this.random.pick([() => this.number(depth), () => this.number(depth), () => this.text(depth), () => this.truth(depth)])();
	}

	/** An expression that notes when it is worked out. Some of them can't be used for what stands around them. */
	noted(depth) {
		const { random } = this;
		const ways = [
			[6, () => node("noted", "event", `E("${this.event()}", `, this.number(depth - 1), ")")],
			[2, () => node("noted", "event", `E("${this.event()}", `, this.text(depth - 1), ")")],
			[3, () => node("noted", "metatable", `T("${this.event()}", `, this.number(0), ")")],
			[2, () => node("noted", "wrong-type", `E("${this.event()}", ${random.pick(["nil", "{}", "true", "print", `"x"`])})`)],
			[2, () => node("noted", "wrong-type", `E("${this.event()}")`)],
		];
		if (depth <= 0) return this.choose(ways);
		return this.choose([
			...ways,
			[5, () => {
				const op = random.pick([...ARITHMETIC, "..", "..", "<", "<=", ">", ">=", "==", "~=", "and", "or"]);
				return node("noted", `${op} order`, "(", this.noted(depth - 1), ` ${op} `, this.noted(depth - 1), ")");
			}],
			[2, () => node("noted", "unary-minus order", "(-", this.noted(depth - 1), ")")],
			[1, () => node("noted", "# order", "(#", this.noted(depth - 1), ")")],
			[2, () => node("noted", "call order", "(", this.noted(depth - 1), ")(", this.noted(depth - 1), ", ", this.noted(depth - 1), ")")],
			[2, () => node("noted", "method order", "(", this.noted(depth - 1), "):method(", this.noted(depth - 1), ", ", this.noted(depth - 1), ")")],
			[2, () => node("noted", "index order", "(", this.noted(depth - 1), ")[", this.noted(depth - 1), "]")],
			[1, () => node("noted", "if-else order", "(if ", this.noted(depth - 1), " then ", this.noted(depth - 1), " else ", this.noted(depth - 1), ")")],
			[1, () => node("noted", "math.min order", `math.${random.pick(["min", "max", "pow"])}(`, this.noted(depth - 1), ", ", this.noted(depth - 1), ")")],
			[1, () => node("noted", "interpolation order", "`{", this.noted(depth - 1), "}{", this.noted(depth - 1), "}`")],
		]);
	}

	body() {
		const { random } = this;
		const depth = 1 + random.below(4);
		return this.choose([
			[30, () => node("body", "return", "return ", this.number(depth))],
			[14, () => node("body", "return", "return ", this.text(depth))],
			[12, () => node("body", "return", "return ", this.truth(depth))],
			[6, () => node("body", "several-returns", "return ", this.any(depth), ", ", this.any(depth), ", ", this.any(depth - 1))],
			[10, () => {
				// Locals that never change, and ones that do: Luau's compiler works out the first kind in advance.
				const first = node("number", null, ...this.number(1).parts);
				const second = this.number(1);
				this.locals = ["a", "b", "c"];
				const change = random.pick(["", "a = a ", "c = b "]);
				return node("body", "locals", "local a, b = ", first, ", ", second, " local c = ", node("number", null, "a"), ` ${change}return `, this.number(depth));
			}],
			[4, () => {
				this.locals = ["a"];
				const op = random.pick(ARITHMETIC);
				return node("body", `${op}= compound`, "local a = ", this.number(1), ` a ${op}= `, this.number(depth), " return a");
			}],
			[4, () => node("body", "several-returns call-adjust", "local function f() return ", this.any(1), ", ", this.any(1), " end return f(), (f()), f()")],
			[2, () => node("body", "vararg", "local function f(...) local a, b = ... return b, a, ... end return f(", this.any(depth - 1), ", ", this.any(depth - 1), ", ", this.any(1), ")")],
			[2, () => node("body", "for", `local n = 0 for i = ${random.below(5)}, ${random.below(12)}${random.pick(["", ", 2", ", 0.5"])} do n = n * 3 % 1000 + i end return n`)],
			[12, () => node("body", "return", "return ", this.noted(1 + random.below(3)))],
			[2, () => node("body", "assignment order", `local t = T("t", 1) t[`, this.noted(1), "], t[", this.noted(1), "] = ", this.noted(1), ", ", this.noted(1), " return t.known")],
			[1, () => node("body", "compound order", `local t = T("t", 1) t[`, this.noted(1), `] ${random.pick(["+=", "..=", "%="])} `, this.noted(1), " return t.known")],
			[2, () => node("body", "table order", "return {", this.noted(1), ", [", this.noted(1), "] = ", this.noted(1), ", ", this.noted(1), "}")],
			[2, () => node("body", "while continue break", "local n, i = 0, 0 while i < 9 do i += 1 if i % 4 == ", `${random.below(4)}`, " then continue end if n > ", this.number(1), " then break end n += i end return n, i")],
			[2, () => node("body", "repeat upvalue", "local list = {} local i = 0 repeat i += 1 local kept = i * 2 table.insert(list, function() kept += ", this.number(1), " return kept end) until kept > 5 return list[1](), list[1](), list[2]()")],
			[2, () => node("body", "generic-for", `local out = {} for key, value in ${random.pick(["", "ipairs", "pairs"])}(`, this.list(depth), ") do table.insert(out, key) table.insert(out, value) end return out")],
			[2, () => node("body", "string.gmatch pattern", "local out = {} for a, b in string.gmatch(", this.text(depth), `, ${this.pattern()}) do table.insert(out, a) table.insert(out, b or "-") end return out`)],
			[2, () => node("body", "coroutine.wrap coroutine.yield", "local co = coroutine.wrap(function(a) local b = coroutine.yield(a, ", this.any(1), ") return b, ", this.any(1), " end) return co(", this.any(1), "), co(", this.any(1), ")")],
			[2, () => node("body", "pcall error", "return pcall(function(a) if a then error(a) end return ", this.any(1), " end, ", this.any(1), ")")],
			[1, () => node("body", "string.find pattern", "return string.find(", this.text(depth), `, ${this.pattern()})`)],
			[1, () => node("body", "return list", "return ", this.list(depth))],
			[2, () => node("body", "table.move holes", "local t = table.move(", this.list(1), `, ${random.below(3)}, ${random.below(5)}, ${random.below(5)}`, ...(random.chance(0.5) ? [", ", this.list(1)] : []), ") return t[0], t[1], t[2], t[3], t[4], t[5]")],
			[1, () => node("body", "table.pack holes", "local t = table.pack(", this.any(1), ", ", this.any(1), ", ", this.any(1), ") return t.n, t[1], t[2], t[3]")],
			[1, () => node("body", "table.insert table.remove holes", "local t = ", this.list(1), " local gone = table.remove(t, 1) table.insert(t, 1, ", this.any(1), ") return gone, t[1], t[2], t[3]")],
			[1, () => node("body", "error", "error(", this.any(1), `${random.pick(["", ", 0", ", 1"])})`)],
			[1, () => node("body", "assert", "return assert(", this.truth(1), ", ", this.text(1), ")")],
		]);
	}
}

export const makeCase = (number) => new Maker(new Random(number)).body();

const SIMPLEST = {
	number: ["1", "0", "2", "0.5"],
	text: [`""`, `"a"`, `"1"`],
	truth: ["true", "false"],
	list: ["({1})"],
	whole: ["1"],
	noted: ["1", "nil"],
	// Parts of a whole program (programs.mjs), which can simply be gone.
	statement: [""],
	end: [""],
	argument: [""],
};

/** All copies of a case in which one part is simpler, the smallest first. */
export function simpler(whole) {
	const found = new Map();
	const add = (it) => {
		const shown = text(it);
		if (shown.length < text(whole).length) found.set(shown, it);
	};
	const inside = (it, depth) => children(it).flatMap((child) => [child, ...(depth > 0 ? inside(child, depth - 1) : [])]);
	const visit = (it, put) => {
		for (const other of inside(it, 2)) if (other.kind === it.kind) add(put(other));
		for (const simple of SIMPLEST[it.kind] ?? []) add(put(node(it.kind, null, simple)));
		if (it.kind === "body") for (const other of children(it)) add(put(node("body", "return", "return ", other)));
		it.parts.forEach((part, at) => {
			if (typeof part !== "string") visit(part, (other) => put({ ...it, parts: it.parts.with(at, other) }));
		});
	};
	visit(whole, (other) => other);
	return [...found.values()].sort((a, b) => text(a).length - text(b).length);
}
