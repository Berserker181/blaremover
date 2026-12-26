// Makes whole programs at random, for the comparison with official Luau (compare.mjs): coroutines, protected calls, weak
// tables, metatables, loops, buffers, and all of them at once. cases.mjs makes the single expressions in them.
//
// Left out is what Luau itself leaves open: the order of keys in `pairs`, the length of a list with holes, and when
// garbage is collected, unless a script asks for it.
import { Maker, node, Random } from "./cases.mjs";

/** The subjects. Each program belongs to one of these, and uses the others too. */
export const AREAS = ["coroutines", "protected-calls", "weak-tables", "memory", "several-returns", "order", "metamethods", "iteration", "numbers", "buffers"];

const EVENTS = ["__add", "__sub", "__mul", "__div", "__idiv", "__mod", "__pow", "__concat", "__unm", "__len", "__eq", "__lt", "__le", "__call", "__index", "__newindex", "__tostring", "__iter", "__metatable"];
const SYMBOLS = ["+", "-", "*", "/", "//", "%", "^", ".."];
const STATEMENTS = 7;

class Programmer extends Maker {
	constructor(random, area) {
		super(random);
		this.area = area;
		this.names = 0;
		this.functions = 0;
		// What can be used here, by kind: numbers, lists without holes, tables with any keys, objects, functions, coroutines, wrapped ones and buffers.
		this.scope = { number: [], list: [], map: [], object: [], function: [], coroutine: [], wrapped: [], buffer: [] };
		this.inLoop = false;
	}

	name(kind) {
		const name = `${kind[0]}${++this.names}`;
		this.scope[kind].push(name);
		return name;
	}
	known(kind) {
		return this.scope[kind].length ? this.random.pick(this.scope[kind]) : null;
	}
	small(limit = 6) {
		return `${this.random.below(limit)}`;
	}

	/** Runs `make` with a scope of its own: what is made inside isn't known afterwards. */
	inside(make, { loop = false } = {}) {
		const [before, inLoop] = [this.scope, this.inLoop];
		this.scope = Object.fromEntries(Object.entries(before).map(([kind, names]) => [kind, [...names]]));
		this.inLoop = loop;
		const made = make();
		[this.scope, this.inLoop] = [before, inLoop];
		return made;
	}

	statement(op, ...parts) {
		return node("statement", op, ...parts, "\n");
	}

	/** Some number, not too deep. It may be one of the variables, which functions may change meanwhile. */
	count(depth = 1) {
		this.locals = this.scope.number;
		if (this.scope.number.length && this.random.chance(0.4)) return node("number", null, this.random.pick(this.scope.number));
		return this.random.chance(0.6) ? node("number", null, this.small(12)) : this.number(depth);
	}

	/** Any one value. */
	value(depth = 1) {
		const { random } = this;
		const of = (kind, op = null) => () => {
			const name = this.known(kind);
			return name ? node("value", op, name) : node("value", null, this.count(0));
		};
		return this.choose([
			[8, () => node("value", null, this.count(depth))],
			[4, () => ((this.locals = this.scope.number), node("value", null, this.text(1)))],
			[3, () => node("value", null, random.pick(["nil", "true", "false"]))],
			[3, of("list")],
			[2, of("map")],
			[4, of("object")],
			[2, of("function")],
			[1, of("coroutine")],
			[1, of("buffer")],
			[depth > 0 ? 6 : 0, () => node("value", "first-result", "(", this.call(depth - 1), ")")],
			[depth > 0 ? 4 : 0, () => this.operation(depth - 1)],
			[2, () => {
				const list = this.known("list");
				return list ? node("value", "index", `${list}[`, this.count(0), "]") : node("value", null, "7");
			}],
			[2, () => {
				const map = this.known("map");
				return map ? node("value", "index", `${map}[`, node("value", null, this.key()), "]") : node("value", null, "8");
			}],
		]);
	}

	/** Operations that can call a metamethod, or fail. */
	operation(depth) {
		const { random } = this;
		const side = () => {
			const object = this.known("object");
			return object && random.chance(0.6) ? node("value", null, object) : this.value(depth);
		};
		return this.choose([
			[8, () => {
				const op = random.pick(SYMBOLS);
				return node("value", `${op} metamethod`, "(", side(), `${this.space()}${op}${this.space()}`, side(), ")");
			}],
			[5, () => {
				const op = random.pick(["<", "<=", ">", ">=", "==", "~="]);
				return node("value", `${op} metamethod`, "(", side(), ` ${op} `, side(), ")");
			}],
			[2, () => node("value", "unary-minus metamethod", "(-", side(), ")")],
			[2, () => {
				const object = this.known("object") ?? this.known("list");
				return object ? node("value", "# metamethod", `(#${object})`) : node("value", null, "9");
			}],
			[3, () => node("value", "tostring metamethod", random.pick(["tostring(", "string.format(\"%s\", ", "string.format(\"%*\", "]), side(), ")")],
			[3, () => {
				const object = this.known("object");
				return object ? node("value", "__index metamethod", object, random.pick([".name", ".missing", "[1]", ".one", ".deep"])) : node("value", null, "10");
			}],
			[2, () => node("value", "and-or", "(", side(), ` ${random.pick(["and", "or"])} `, side(), ")")],
			[2, () => node("value", "interpolation", "`{", side(), "}-{", side(), "}`")],
			[1, () => node("value", "rawequal", "rawequal(", side(), ", ", side(), ")")],
			[1, () => {
				const object = this.known("object");
				return object ? node("value", "rawget rawlen", random.pick([`rawget(${object}, "missing")`, `rawlen(${object})`, `rawget(${object}, "one")`])) : node("value", null, "11");
			}],
			[1, () => {
				const object = this.known("object");
				return object ? node("value", "getmetatable", `type(getmetatable(${object}))`) : node("value", null, "12");
			}],
		]);
	}

	/** Sometimes the next line: errors name a line, and which one depends on where the parts stand. */
	space() {
		return this.random.chance(0.12) ? "\n" : " ";
	}

	key() {
		return this.random.pick([`"a"`, `"b"`, `"c"`, "1", "2", "3", "0", "-1", "1.5", "true", "2^53", "vector.create(1, 2, 3)", "vector.create(0, 0, -0)"]);
	}

	/** Arguments: none to three, and then maybe a call that gives several. */
	values(depth = 1, most = 3) {
		const parts = [];
		for (let left = this.random.below(most + 1); left > 0; left--) parts.push(node("argument", null, this.value(depth)));
		if (parts.length > 0 && this.random.chance(0.3)) parts.push(node("argument", "several-last", this.call(Math.max(0, depth - 1))));
		return { ...node("values", null, ...parts), join: this.random.chance(0.15) ? ",\n" : ", " };
	}
	/** The same after something else, with the comma in front. */
	more(depth = 1, most = 2) {
		const parts = [];
		for (let left = this.random.below(most + 1); left > 0; left--) parts.push(node("argument", null, ", ", this.value(depth)));
		if (this.random.chance(0.2)) parts.push(node("argument", "several-last", ", ", this.call(0)));
		return node("values", null, ...parts);
	}

	/** An expression that can give any number of values. */
	call(depth = 1) {
		const { random } = this;
		const made = this.known("function");
		const ways = [
			[2, () => node("call", "select", `select(${random.pick(["1", "2", "-1", "-2", "\"#\"", "3"])}`, this.more(depth), ")")],
			[2, () => {
				const list = this.known("list");
				return list ? node("call", "table.unpack", `table.unpack(${list}${random.pick(["", ", 2", ", 0, 2", ", 1, 5", ", -1, 1", ", 3, 1"])})`) : node("call", null, "V(\"v\")");
			}],
			[2, () => node("call", "event", `V("${this.event()}"`, this.more(depth), ")")],
			[2, () => node("call", "pcall error", "pcall(error, ", this.value(depth), random.pick(["", ", 0", ", 1", ", 2", ", \"2\"", ", nil", ", {}", ", 1.7"]), ")")],
			[1, () => {
				const object = this.known("object");
				return object ? node("call", "__call metamethod", `${object}(`, this.values(depth), ")") : node("call", null, "V(\"v\", 1, 2)");
			}],
			[1, () => {
				const object = this.known("object");
				return object ? node("call", "method", `${object}${random.chance(0.15) ? "\n" : ""}:${random.pick(["method", "missing", "name"])}(${random.chance(0.15) ? "\n" : ""}`, this.values(depth), ")") : node("call", null, "V(\"v\", nil)");
			}],
		];
		if (made) {
			ways.push(
				[8, () => node("call", "function-call", `${made}(${random.chance(0.15) ? "\n" : ""}`, this.values(depth), ")")],
				[4, () => node("call", "pcall", `pcall(${made}`, this.more(depth), ")")],
				[3, () => node("call", "xpcall", `xpcall(${made}, `, this.handler(), this.more(depth), ")")],
			);
		}
		const running = this.known("coroutine");
		if (running) {
			ways.push(
				[6, () => node("call", "coroutine.resume", `coroutine.resume(${running}`, this.more(depth), ")")],
				[2, () => node("call", "coroutine.close", `coroutine.close(${running})`)],
				[1, () => node("call", "coroutine.status", `coroutine.status(${running})`)],
			);
		}
		const wrapped = this.known("wrapped");
		if (wrapped) ways.push([5, () => node("call", "coroutine.wrap", `${wrapped}(`, this.values(depth), ")")]);
		ways.push([this.area === "coroutines" ? 5 : 2, () => node("call", "coroutine.yield", "coroutine.yield(", this.values(depth), ")")]);
		return this.choose(ways);
	}

	handler() {
		const { random } = this;
		return this.choose([
			[4, () => node("handler", "xpcall", `function(problem) L("${this.event()}", problem) return `, this.values(0), " end")],
			[2, () => node("handler", "xpcall error-in-handler", `function(problem) L("${this.event()}", problem) error("again") end`)],
			[1, () => node("handler", "xpcall yield-in-handler", "function(...) return coroutine.yield(...) end")],
			[1, () => node("handler", "debug.traceback", "debug.traceback")],
			[1, () => node("handler", null, random.pick(["tostring", "nil", "print", "error"]))],
		]);
	}

	/** Statements. `last` is what comes at the end, such as a `return`. */
	block(size, last = "") {
		const statements = [];
		for (let left = 1 + this.random.below(size); left > 0; left--) statements.push(this.any_statement(size - 1));
		return node("block", null, ...statements, last);
	}

	/** `(parameters) ... end`, the rest of a function. */
	body(size) {
		this.functions++;
		return this.inside(() => {
			const parameters = Array.from({ length: this.random.below(3) }, () => this.name("number"));
			const open = this.random.chance(0.35);
			const start = `(${[...parameters, ...(open ? ["..."] : [])].join(", ")})\n`;
			const extra = open && this.random.chance(0.6) ? [this.statement("vararg", `L("${this.event()}", select("#", ...), ...)`)] : [];
			const inner = this.block(size);
			const back = this.choose([
				[6, () => node("end", "return", "return ", this.values(1))],
				[2, () => node("end", "return call", "return ", this.call(1))],
				[open ? 3 : 0, () => node("end", "return vararg", "return ...")],
				[2, () => node("end", "error", "error(", this.value(0), this.random.pick(["", "", ", 0", ", 2", ", 1", ", 3"]), ")")],
				[1, () => node("end", null, "")],
			]);
			return node("body", null, start, ...extra, inner, back, "\nend");
		});
	}

	object() {
		const { random } = this;
		const events = [];
		for (let left = 1 + random.below(6); left > 0; left--) {
			const event = random.pick(EVENTS);
			if (events.some(([name]) => name === event)) continue;
			events.push([event, () => {
				const note = `L("${this.event()}", ...) `;
				if (event === "__metatable") return [random.pick(["\"locked\"", "false", "12"])];
				if ((event === "__index" || event === "__newindex") && random.chance(0.4)) return [this.known("object") ?? this.known("map") ?? "{ deep = 5 }"];
				if (event === "__iter") return random.chance(0.5) ? [`function(self) ${note.replace("...", "self.name")}return next, { 4, 5, 6 } end`] : [`function(self) local n = 0 return function(...) ${note}n += 1 if n < 4 then return n, `, this.value(0), " end end, self end"];
				if (event === "__tostring" && random.chance(0.6)) return [`function(self) L("${this.event()}") return "<" .. rawget(self, "name") .. ">" end`];
				return [`function(...) ${note}`, ...(random.chance(0.2) ? [this.statement("nested", "local _ = ", this.value(0))] : []), "return ", this.values(0, 2), " end"];
			}]);
		}
		// The names come first, because the values inside can't use this object yet.
		const parts = events.map(([event, make]) => node("argument", `${event} metamethod`, `${event} = `, ...make(), ", "));
		const name = this.name("object");
		return this.statement("setmetatable", `local ${name} = O("${name}", {`, ...parts, "})");
	}

	/** One statement, with other blocks inside while `size` lasts. */
	any_statement(size) {
		const favourite = {
			coroutines: () => this.coroutine(size),
			"protected-calls": () => this.protect(size),
			"weak-tables": () => this.weak(),
			memory: () => this.memory(),
			"several-returns": () => this.several(),
			order: () => this.order(),
			metamethods: () => (this.scope.object.length < 2 ? this.object() : this.with_object()),
			iteration: () => this.loop(size),
			numbers: () => this.numeric(),
			buffers: () => this.buffer(),
		};
		if (this.random.chance(0.45)) return favourite[this.area]();
		const { random } = this;
		return this.choose([
			[6, () => this.statement("event", `L("${this.event()}"`, this.more(1, 3), ")")],
			[4, () => {
				// The value comes first, because it can't use the new name yet.
				const value = this.count();
				return this.statement("local", `local ${this.name("number")} = `, value);
			}],
			[4, () => {
				const name = this.known("number");
				if (!name) return this.numeric();
				const op = random.pick(["=", "=", "+=", "-=", "*=", "%=", "//="]);
				return this.statement(`${op} assignment`, `${name} ${op} `, this.count());
			}],
			[4, () => {
				if (this.functions > 8) return this.table();
				const body = this.body(Math.max(1, size));
				return this.statement("local-function", `local function ${this.name("function")}`, body);
			}],
			[2, () => size > 0 ? this.statement("if", "if ", this.value(1), " then\n", this.inside(() => this.block(size), { loop: this.inLoop }), ...(random.chance(0.5) ? ["else\n", this.inside(() => this.block(size), { loop: this.inLoop })] : []), "end") : this.table()],
			[1, () => this.inLoop ? this.statement("break continue", "if ", this.value(0), ` then ${random.pick(["break", "continue"])} end`) : this.table()],
			[1, () => this.statement("return early", "if ", this.value(0), " then return ", this.values(1), " end")],
			[4, () => this.table()],
			[2, () => this.object()],
			[3, () => this.coroutine(size)],
			[3, () => this.protect(size)],
			[3, () => this.several()],
			[3, () => this.order()],
			[3, () => this.with_object()],
			[3, () => this.loop(size)],
			[2, () => this.numeric()],
			[2, () => this.buffer()],
			[1, () => this.memory()],
			[1, () => this.debug()],
			[1, () => this.fixed()],
		]);
	}

	/**
	 * Variables that never change, in an operation on several lines. Luau can write their values in, and that decides which line an error names.
	 * No table is written there, because edges.known.txt has a difference for that.
	 */
	fixed() {
		const { random } = this;
		const names = ["c", "d", "e"].slice(0, 1 + random.below(3));
		const one = () => random.pick(["nil", "nil", "1", "2", "\"x\"", "true", "1 + 1", "V(\"v\", 1)", "V(\"v\", {})"]);
		const values = Array.from({ length: Math.max(1, names.length - random.below(2) + random.below(2)) }, one);
		const change = random.chance(0.25) ? `${random.pick(names)} = ${one()} ` : "";
		const operand = () => random.pick([...names, ...names, "1", "nil", "(\nc)", "-c", "c.x", "c[\nc]", "not\nc", "(if c\nthen c\nelse 1)", "`{\nc}`"]);
		const parts = [operand()];
		for (let left = 1 + random.below(3); left > 0; left--) parts.push(random.pick(["+", "-", "*", "/", "%", "^", "//", "..", "<", "<=", "==", "and", "or"]), operand());
		const lines = parts.map((part) => part + (random.chance(0.6) ? "\n" : " ")).join("");
		return this.statement("line of an error", `L("${this.event()}", pcall(function() local ${names.join(", ")} = ${values.join(", ")} ${change}return ${lines} end))`);
	}

	coroutine(size) {
		const { random } = this;
		const running = this.known("coroutine");
		if (!running || (random.chance(0.3) && this.functions < 9)) {
			const body = random.chance(0.8) || !this.known("function") ? node("call", null, "function", this.body(Math.max(1, size))) : node("call", null, this.known("function"));
			return random.chance(0.7) ? this.statement("coroutine.create", `local ${this.name("coroutine")} = coroutine.create(`, body, ")") : this.statement("coroutine.wrap", `local ${this.name("wrapped")} = coroutine.wrap(`, body, ")");
		}
		return this.choose([
			[8, () => this.statement("coroutine.resume", `L("${this.event()}", coroutine.resume(${running}`, this.more(1), "))")],
			[2, () => this.statement("coroutine.close", `L("${this.event()}", coroutine.close(${running}))`)],
			[2, () => this.statement("coroutine.status", `L("${this.event()}", coroutine.status(${running}), coroutine.isyieldable(), coroutine.running() == ${running})`)],
			[3, () => this.statement("coroutine.finally", `coroutine.finally(${running}, function`, this.body(1), ")")],
			[3, () => this.statement("coroutine.yield", `L("${this.event()}", coroutine.yield(`, this.values(1), "))")],
			[2, () => this.statement("debug.traceback coroutine", `L("${this.event()}", debug.traceback(${running}${random.pick(["", ", \"text\"", ", nil, 1"])}))`)],
			[1, () => this.statement("coroutine as iterator", `for a, b in coroutine.wrap(function`, this.body(1), `) do L("${this.event()}", a, b) end`)],
			[1, () => this.statement("coroutine errors", `L("${this.event()}", pcall(coroutine.${random.pick(["resume", "close", "status", "wrap", "create", "finally"])}`, this.more(0), "))")],
		]);
	}

	protect(size) {
		const { random } = this;
		const wrong = () => this.choose([
			[2, () => this.statement("error", "error(", this.value(1), random.pick(["", ", 0", ", 1", ", 2", ", 3"]), ")")],
			[2, () => this.statement("assert", "assert(", this.value(0), this.more(1), ")")],
			[1, () => this.statement("error index", "local gone L(\"never\", gone.field)")],
			[1, () => this.statement("error call", "local gone = ", this.count(0), " gone()")],
			[1, () => this.statement("error global", "missing.field = 1")],
			[1, () => this.statement("error recursion", "local function deep(n) return 1 + deep(n + 1) end deep(1)")],
			[1, () => this.statement("error method", "local t = {} t:gone()")],
		]);
		return this.choose([
			[5, () => this.statement("pcall", `L("${this.event()}", pcall(function()\n`, this.inside(() => this.block(Math.max(1, size - 1))), wrong(), `end${random.pick(["", ", 1", ", nil, 2"])}))`)],
			[4, () => this.statement("xpcall", `L("${this.event()}", xpcall(function()\n`, this.inside(() => this.block(Math.max(1, size - 1))), wrong(), "end, ", this.handler(), "))")],
			[1, () => this.statement("pcall wrong", `L("${this.event()}", pcall(${random.pick(["pcall", "xpcall", "pcall, pcall", "xpcall, 1", "error", "assert", "select, 0", "setmetatable, 1", "pcall, xpcall"])}, small(0`, this.more(0), ")))")],
			[1, () => wrong()],
		]);
	}

	weak() {
		const { random } = this;
		const objects = 2 + random.below(7);
		const one = () => `${1 + random.below(objects)}`;
		const list = (most, make) => Array.from({ length: random.below(most + 1) }, (_, index) => node("argument", null, make(), ", "));
		const thing = () => random.pick([one, one, one, one, () => `"text"`, () => "true", () => "1.5"])();
		return this.statement("__mode collectgarbage", `L("${this.event()}", W("${random.pick(["k", "v", "kv", "", "vk", "ks", "s"])}", ${objects}, {`, ...list(8, () => `{ ${one()}, ${one()} }`), "}, {", ...list(3, one), "}, {", ...list(6, () => `{ ${thing()}, ${thing()} }`), "}))");
	}

	memory() {
		const { random } = this;
		const name = `x${++this.names}`;
		return this.choose([
			[2, () => this.statement("collectgarbage", "collect(\"collect\")")],
			// What a function or coroutine still needs has to survive.
			[3, () => this.statement("collectgarbage upvalue", `local ${name} = (function(...) local kept, more = { `, this.count(0), " }, { ... } return function() collect(\"collect\") kept[1] += 1 return kept[1], more[1], #kept end end)(", this.values(1), `) L("${this.event()}", ${name}(), ${name}())`)],
			[3, () => this.statement("collectgarbage coroutine", `local ${name} = coroutine.wrap(function(...) local kept = { `, this.count(0), ", tostring(", this.count(0), ") } local got = { coroutine.yield(...) } collect(\"collect\") return kept[1], kept[2], got[1] end) ", `L("${this.event()}", ${name}(`, this.values(1), `)) collect("collect") L("${this.event()}", ${name}(`, this.values(1), "))")],
			[1, () => this.statement("too large", `L("${this.event()}", pcall(${random.pick(["string.rep, \"abc\", 2^30", "table.create, 2^30", "table.create, -1", "buffer.create, 2^30 + 1", "buffer.create, -1", "string.rep, \"\", 1e9", "table.concat, table.create(3, {})", "table.unpack, {}, 1, 1e7", "table.unpack, {}, 1, 1e6", "string.rep, \"x\", -5", "table.move, {}, 1, 2^30, 1"])}))`)],
			[2, () => this.statement("collectgarbage texts", `local ${name} = {} for i = 1, 40 do ${name}[i % 7 + 1] = string.rep("ab", i) .. `, this.count(0), ` end collect("collect") L("${this.event()}", table.unpack(${name}))`)],
			[1, () => this.statement("collectgarbage metatable", `local ${name} = setmetatable({}, { __index = function(_, key) collect("collect") return { key } end }) L("${this.event()}", ${name}[`, this.count(0), `][1], ${name}.a[1] .. ${name}.b[1])`)],
		]);
	}

	several() {
		const { random } = this;
		const names = () => Array.from({ length: 1 + random.below(3) }, () => `x${++this.names}`);
		return this.choose([
			[4, () => {
				const list = names();
				return this.statement("several-locals", `local ${list.join(", ")} = `, ...(random.chance(0.5) ? [this.value(1), ", "] : []), this.call(), `\nL("${this.event()}", ${list.join(", ")})`);
			}],
			[4, () => this.statement("several-in-table", `L("${this.event()}", #{ `, this.value(0), " }, { ", node("argument", null, this.value(0), ", "), node("argument", null, "a = ", this.call(0), ", "), this.call(), " })")],
			[3, () => this.statement("several-cut", `L("${this.event()}", (`, this.call(), "), ", this.call(), ", ", this.call(), ")")],
			[2, () => this.statement("table.pack", `L("${this.event()}", table.pack(`, this.values(1), "))")],
			[2, () => this.statement("select", `L("${this.event()}", select(${random.pick(["2", "-1", "\"#\"", "-3", "1.9", "\"2\"", "9"])}, `, this.value(0), ", ", this.call(), "))")],
			[2, () => {
				const [a, b] = [this.known("number"), this.known("number")];
				return a ? this.statement("several-assigned", `${a}, ${b} = `, this.count(), ", ", this.count(), random.chance(0.3) ? ", 3" : "") : this.numeric();
			}],
			[2, () => {
				const map = this.known("map");
				return map ? this.statement("several-assigned table", `${map}.a, ${map}.b, ${map}.c = `, this.call(), ` L("${this.event()}", ${map})`) : this.table();
			}],
			[1, () => this.statement("method several", `L("${this.event()}", ("%*,%*"):format(`, this.value(0), ", ", this.call(), "))")],
			[1, () => this.statement("many results", `L("${this.event()}", select("#", table.unpack(table.create(${random.pick([10, 60, 300, 5000, 7990])}, 1))), (select(-1, table.unpack(table.create(60, 7)))))`)],
		]);
	}

	/** Functions that change a variable while an expression is worked out. */
	order() {
		const { random } = this;
		const name = this.known("number");
		if (!name) return this.statement("local", `local ${this.name("number")} = ${this.small()}`);
		const change = () => node("changed", null, random.pick([`(function() ${name} += 1 return ${name} end)()`, `(function() ${name} = 9 return 2 end)()`, `V("${this.event()}", ${name})`, name, this.small(4)]));
		const op = random.pick([...SYMBOLS, "<", "<=", ">", "==", "and", "or"]);
		return this.choose([
			[5, () => this.statement(`${op} order-of-changes`, `L("${this.event()}", ${name} ${op} `, change(), ")")],
			[2, () => this.statement(`${op} order-of-changes`, `L("${this.event()}", (`, change(), ` ${op} ${name}) == ${name})`)],
			[3, () => this.statement("call order-of-changes", `L("${this.event()}", ${name}, `, change(), `, ${name}, `, change(), ")")],
			[2, () => this.statement("table order-of-changes", `L("${this.event()}", { ${name}, `, change(), `, k = ${name}, `, change(), " })")],
			[2, () => this.statement("compound order-of-changes", `${name} ${random.pick(["+=", "-=", "*="])} `, change(), ` L("${this.event()}", ${name})`)],
			[2, () => this.statement("index order-of-changes", `L("${this.event()}", ({ 10, 20, 30, 40, 50, 60, 70, 80, 90 })[${name} + `, change(), "])")],
			[2, () => this.statement("text order-of-changes", `L("${this.event()}", \`{${name}}{`, change(), `}{${name}}\`, ${name} .. `, change(), ` .. ${name})`)],
			[2, () => this.statement("math order-of-changes", `L("${this.event()}", math.max(${name}, `, change(), `), bit32.bor(${name} % 8, `, change(), " % 8))")],
			[2, () => {
				const list = this.known("list");
				return list ? this.statement("key order-of-changes", `L("${this.event()}", ${list}[${name}], (function() ${name} = 1 return ${list} end)()[${name}])`) : this.table();
			}],
			[1, () => this.statement("for order-of-changes", `for i = ${name}, `, change(), ` + 2 do ${name} += 1 if i > 5 then break end L("${this.event()}", i, ${name}) end`)],
			[1, () => this.statement("method order-of-changes", `local object = { n = 1, get = function(self, ...) return self.n, ... end } L("${this.event()}", object:get((function() object = { n = 2 } return ${name} end)(), `, change(), "))")],
		]);
	}

	with_object() {
		const { random } = this;
		const object = this.known("object");
		if (!object) return this.object();
		return this.choose([
			[10, () => this.statement("metamethod", `L("${this.event()}", `, this.operation(1), ")")],
			[3, () => this.statement("__newindex metamethod", `${object}${random.pick([".missing", ".one", "[1]", ".name", "[0/0]", "[nil]"])} = `, this.value(1))],
			[2, () => this.statement("compound metamethod", `${object}.${random.pick(["missing", "one"])} ${random.pick(["+=", "..=", "*="])} `, this.value(0))],
			[2, () => this.statement("setmetatable", `L("${this.event()}", pcall(setmetatable, ${object}, ${random.pick(["nil", "{}", "{ __index = { deep = 3 } }", "1"])}))`)],
			[1, () => this.statement("getmetatable", `L("${this.event()}", type(getmetatable(${object})), getmetatable("").__index == string)`)],
			[2, () => this.statement("rawset", `rawset(${object}, ${this.key()}, `, this.value(0), `) L("${this.event()}", next(${object}) ~= nil, rawget(${object}, "a"))`)],
			[2, () => this.statement("__iter metamethod", `for a, b in ${object} do L("${this.event()}") if type(a) == "number" and a > 3 then break end end`)],
			[2, () => this.statement("__call metamethod", `L("${this.event()}", pcall(${object}`, this.more(0), "))")],
			[1, () => this.statement("table functions with metatable", `L("${this.event()}", pcall(table.${random.pick(["insert", "concat", "unpack", "sort", "clone", "freeze", "clear", "find", "maxn"])}, ${object}, small(0`, this.more(0), ")))")],
			[1, () => this.statement("table.freeze", `table.freeze(${object})`)],
		]);
	}

	/** Loops of every kind, and what can be done to them meanwhile. */
	loop(size) {
		const { random } = this;
		const inner = () => (size > 0 ? this.inside(() => this.block(Math.min(2, size)), { loop: true }) : node("block", null, ""));
		const [list, object] = [this.known("list"), this.known("object")];
		return this.choose([
			[4, () => this.statement("for", `for i = `, this.count(0), ", ", this.count(0), random.pick(["", "", ", 2", ", -1", ", 0.5", ", 0", ", 1e300"]), ` do if i > 6 or i < -3 then break end L("${this.event()}", i)\n`, inner(), "end")],
			[1, () => this.statement("for wrong", "for i = ", this.value(0), ", ", this.value(0), ", ", this.value(0), ` do L("${this.event()}", i) break end`)],
			[1, () => this.statement("for numbers", `local n = 0 for i = ${random.pick(["0, 1, 0.1", "1, 0", "2^53, 2^53 + 2", "math.huge, math.huge", "1, 0/0", "0/0, 1", "-math.huge, 0", "3, 1, -1", "1, 3, math.huge", "1, \"3\"", "0.1, 0.5, 0.1", "1, -math.huge, -1e308"])} do n += 1 if n > 12 then break end L("${this.event()}", i) end`)],
			[4, () => list ? this.statement("generic-for list", `for a, b in ${random.pick([list, `ipairs(${list})`, `pairs(${list})`, `next, ${list}`])} do L("${this.event()}", a, b)\n`, inner(), "end") : this.table()],
			[2, () => list ? this.statement("generic-for changed", `for a, b in ${random.pick([list, `ipairs(${list})`, `pairs(${list})`])} do L("${this.event()}", a, b) ${random.pick([`${list}[a] = nil`, `${list}[a] = a`, `if #${list} < 9 then table.insert(${list}, a) end`, `table.remove(${list})`, `table.clear(${list})`])} if a > 9 then break end end ${list} = { 1, 2, 3 }`) : this.table()],
			[2, () => object ? this.statement("generic-for object", `for a, b in ${random.pick([object, `pairs(${object})`, `ipairs(${object})`])} do L("${this.event()}", type(a)) break end`) : this.object()],
			[2, () => this.statement("generic-for function", `for a, b, c in function(state, last) L("${this.event()}", state, last) if (last or 0) < 3 then return (last or 0) + 1`, this.more(0), " end end, ", this.value(0), ", ", random.pick(["nil", "1", "0", "2.5"]), ` do L("${this.event()}", a, b, c)\n`, inner(), "end")],
			[1, () => this.statement("generic-for call", "for a, b in ", this.call(), ` do L("${this.event()}", a, b) break end`)],
			[2, () => this.statement("while", `local n = 0 while n < ${1 + random.below(4)} do n += 1\n`, inner(), `L("${this.event()}", n) end`)],
			[2, () => this.statement("repeat", "local n = 0 repeat n += 1 local inner = n * 2\n", inner().parts.length ? this.statement("event", `L("${this.event()}", inner)`) : "", `until inner > ${random.below(8)} or n > 5`)],
			[3, () => this.statement("loop upvalue", `local made = {} for i = 1, 3 do local own = i table.insert(made, function() own += ${random.pick(["i", "1", "10"])} i += 1 return own, i end) ${random.pick(["", "if i == 2 then continue end own += 5", "if i == 2 then break end"])} end for _, one in made do L("${this.event()}", one()) L("${this.event()}", one()) end`)],
			[1, () => this.statement("string.gmatch", `for a, b in ("k=v, x=, =y"):gmatch("(%w*)=(%w*)") do L("${this.event()}", a, b)\n`, inner(), "end")],
			[1, () => this.statement("next", `L("${this.event()}", pcall(next, ${list ?? "{}"}, `, this.value(0), "))")],
		]);
	}

	numeric() {
		const { random } = this;
		return this.choose([
			[4, () => this.statement("number", `L("${this.event()}", `, this.count(3), ", ", this.count(2), ")")],
			[2, () => this.statement("text", `L("${this.event()}", `, ((this.locals = this.scope.number), this.text(3)), ")")],
			[2, () => this.statement("truth", `L("${this.event()}", `, this.truth(2), ")")],
			[2, () => this.statement("wrong arguments", `L("${this.event()}", pcall(${random.pick(["math", "math", "string", "bit32", "utf8", "vector", "table"]).replace(/.*/, (library) => `${library}.${random.pick(FUNCTIONS[library])}`)}, small(0`, this.more(1, 3), ")))")],
			[2, () => this.statement("number sums", `local sum = ${this.small()} for i = 1, ${random.pick([10, 100, 1000])} do sum = (sum * ${random.pick(["1.1", "3", "0.7", "-2"])} + i / ${1 + random.below(7)}) % ${random.pick(["1000", "7.5", "1e10"])} end L("${this.event()}", sum)`)],
			[1, () => this.statement("vector", `L("${this.event()}", ${this.vector()} ${random.pick(["+", "-", "*", "/", "//", "=="])} ${this.vector()}, ${this.vector()} * `, this.count(0), `, -${this.vector()})`)],
			[1, () => this.statement("vector wrong", `L("${this.event()}", pcall(function() return ${this.vector()} ${random.pick(["+", "*", "%", "^", "<", ".."])} `, this.value(0), " end))")],
		]);
	}

	buffer() {
		const { random } = this;
		const buffer = this.known("buffer");
		if (!buffer || random.chance(0.15)) {
			const make = random.pick([`buffer.create(${random.pick([0, 1, 4, 9, 16, 33])})`, `buffer.fromstring("abc\\0\\255defgh")`]);
			return this.statement("buffer.create", `local ${this.name("buffer")} = ${make}`);
		}
		const type = () => random.pick(["i8", "u8", "i16", "u16", "i32", "u32", "f32", "f64"]);
		const place = () => node("argument", null, ", ", random.chance(0.85) ? node("number", null, `${random.below(18) - 1}`) : node("value", null, random.pick(["\"2\"", "\"x\"", "nil", "{}", "1.5", "-0.5", "100"])));
		const whole = `string.gsub(buffer.tostring(${buffer}), ".", function(c) return string.format("%02x", string.byte(c)) end)`;
		const write = type();
		return this.choose([
			[6, () => this.statement(`buffer.write${write}`, `L("${this.event()}", pcall(buffer.write${write}, ${buffer}`, place(), ", ", write[0] === "f" ? this.count() : random.chance(0.9) ? this.whole() : random.pick(["\"7\"", "\"x\"", "nil", "{}", "1.5", "true"]), "))")],
			[5, () => {
				const read = type();
				return this.statement(`buffer.read${read}`, `L("${this.event()}", pcall(buffer.read${read}, ${buffer}`, place(), "))");
			}],
			[3, () => this.statement("buffer.tostring", `L("${this.event()}", ${whole})`)],
			[2, () => this.statement("buffer.copy", `L("${this.event()}", pcall(buffer.copy, ${buffer}`, place(), `, ${this.known("buffer")}`, place(), place(), ")) ", `L("${this.event()}", ${whole})`)],
			[2, () => this.statement("buffer.fill", `L("${this.event()}", pcall(buffer.fill, ${buffer}`, place(), `, ${random.pick([0, 7, 255, 256, -1])}`, place(), "))")],
			[2, () => this.statement("buffer.writestring", `L("${this.event()}", pcall(buffer.writestring, ${buffer}`, place(), `, ${random.pick(["\"xyz\"", "\"\"", "\"a\\0b\"", "123"])}`, place(), "))")],
			[2, () => this.statement("buffer.readstring", `L("${this.event()}", pcall(buffer.readstring, ${buffer}`, place(), place(), "))")],
			[2, () => this.statement("buffer.readbits buffer.writebits", `L("${this.event()}", pcall(buffer.writebits, ${buffer}, ${random.below(140) - 3}, ${random.below(35)}, `, this.whole(), `), pcall(buffer.readbits, ${buffer}, ${random.below(140) - 3}, ${random.below(35)}))`)],
			[1, () => this.statement("buffer.len", `L("${this.event()}", buffer.len(${buffer}), ${buffer} == ${this.known("buffer")}, type(${buffer}))`)],
			[1, () => this.statement("buffer wrong", `L("${this.event()}", pcall(function() return ${random.pick([`${buffer}[1]`, `#${buffer}`, `${buffer} .. "a"`, `${buffer} + 1`, `${buffer} < ${buffer}`, `buffer.len({})`, `buffer.create("5")`, `buffer.create(1.5)`])} end))`)],
		]);
	}

	table() {
		const { random } = this;
		const [list, map] = [this.known("list"), this.known("map")];
		if (!list || random.chance(0.15)) {
			const parts = Array.from({ length: random.below(5) }, () => node("argument", null, this.count(0), ", "));
			return this.statement("table", `local ${this.name("list")} = { `, ...parts, "}");
		}
		if (!map || random.chance(0.15)) {
			const parts = Array.from({ length: random.below(4) }, () => node("argument", null, `[${this.key()}] = `, this.value(0), ", "));
			return this.statement("table", `local ${this.name("map")} = { `, ...parts, "}");
		}
		const thing = () => random.pick([() => this.count(), () => ((this.locals = this.scope.number), this.text(1))])();
		return this.choose([
			[3, () => this.statement("table.insert", `table.insert(${list}, ${random.pick(["", "", "1, "])}`, thing(), ")")],
			[2, () => this.statement("table.insert wrong", `L("${this.event()}", pcall(table.insert, ${list}`, this.more(0, 3), `)) ${list} = { 5, 6 }`)],
			[3, () => this.statement("table.remove", `L("${this.event()}", table.remove(${list}${random.pick(["", "", ", 1", ", 2", ", 0", ", 9"])}))`)],
			[2, () => this.statement("table.sort", `L("${this.event()}", pcall(table.sort, ${list}${random.pick(["", ", function(a, b) return tostring(a) < tostring(b) end", ", function(a, b) L(\"compare\", a, b) return a > b end", ", function(a, b) coroutine.yield(a) return false end", ", 1"])}), ${list})`)],
			[2, () => this.statement("table.concat", `L("${this.event()}", pcall(table.concat, ${list}${random.pick(["", ", \"-\"", ", \"\", 2", ", \"\", 1, 9", ", 7"])}))`)],
			[2, () => this.statement("table.move", `L("${this.event()}", table.move(${list}, ${1 + random.below(2)}, ${random.below(4)}, ${random.below(4)}${random.pick(["", `, {}`])})) ${list} = { 3, 1, 2 }`)],
			[3, () => this.statement("table set", `${map}[${this.key()}] = `, this.value(1), ` L("${this.event()}", ${map})`)],
			[2, () => this.statement("table set wrong", `L("${this.event()}", pcall(function() ${map}[`, this.value(0), "] = ", this.value(0), " end))")],
			[2, () => this.statement("table.clone table.clear", random.pick([`local copy = table.clone(${map}) copy.a = 1 L("${this.event()}", copy, ${map})`, `table.clear(${map}) L("${this.event()}", ${map}, next(${map}))`]))],
			[2, () => this.statement("table.freeze", `local cold = table.freeze(table.clone(${map})) L("${this.event()}", table.isfrozen(cold), pcall(function() cold.${random.pick(["a", "zz"])} = 1 end)) L("${this.event()}", pcall(${random.pick(["rawset, cold, 1, 1", "table.insert, cold, 1", "table.clear, cold", "setmetatable, cold, {}", "table.sort, cold", "table.remove, cold"])}))`)],
			[2, () => this.statement("string.gsub", `L("${this.event()}", string.gsub("a1b2c3", "%a(%d)", ${random.pick([map, "{ [\"1\"] = \"one\", [\"2\"] = false, [\"3\"] = 3 }", "function(d) L(\"found\", d) return d ~= \"2\" and d * 2 end", "function(d) return {} end", "function(d) return coroutine.yield(d) end"])}))`)],
			[1, () => this.statement("table.find", `L("${this.event()}", table.find(${list}, `, this.value(0), `${random.pick(["", ", 2"])}), #${list}, rawlen(${list}))`)],
		]);
	}

	debug() {
		const { random } = this;
		const made = this.known("function");
		return this.choose([
			[2, () => this.statement("debug.traceback", `L("${this.event()}", debug.traceback(${random.pick(["", "\"text\"", "\"text\", 2", "nil, 1"])}))`)],
			[2, () => this.statement("debug.info", `L("${this.event()}", debug.info(${random.pick(["1", "2", "0", "9", "print", made ?? "1"])}, "${random.pick(["s", "l", "n", "a", "sl", "nas", "lna"])}"))`)],
			[1, () => made ? this.statement("debug.info", `L("${this.event()}", debug.info(${made}, "f") == ${made}, debug.info(${made}, "sna"))`) : this.table()],
		]);
	}

	program() {
		const statements = [];
		if (this.area !== "weak-tables") statements.push(this.statement("local", `local ${this.name("number")} = ${this.small()}`));
		for (let left = 2 + this.random.below(STATEMENTS); left > 0; left--) statements.push(this.any_statement(2));
		return node("program", this.area, "\n", ...statements, "return ", this.values(1));
	}
}

const FUNCTIONS = {
	math: ["abs", "clamp", "floor", "max", "min", "fmod", "log", "pow", "sqrt", "round", "sign", "ldexp", "frexp", "modf", "lerp", "map", "noise"],
	string: ["byte", "char", "find", "format", "gmatch", "len", "lower", "match", "rep", "reverse", "split", "sub", "upper", "pack", "unpack", "packsize"],
	bit32: ["band", "bor", "bxor", "bnot", "btest", "extract", "replace", "lshift", "rshift", "arshift", "lrotate", "rrotate", "countlz", "countrz", "byteswap"],
	utf8: ["char", "codepoint", "len", "offset", "codes"],
	vector: ["create", "magnitude", "normalize", "cross", "dot", "angle", "floor", "ceil", "abs", "sign", "clamp", "max", "min"],
	table: ["concat", "create", "find", "insert", "maxn", "move", "pack", "remove", "sort", "unpack", "clear", "clone", "freeze", "isfrozen"],
};

/** The program with this number. The areas take turns. */
export function makeProgram(number) {
	return new Programmer(new Random(number), AREAS[number % AREAS.length]).program();
}
