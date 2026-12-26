// Checks one game after the other, away from the page, so that the page never stands still. build.mjs puts the glue of
// wasm-bindgen in front of this file.
//
// In: { wasm }, once, with the bytes. Then { id, scripts: [{ name, place, text }] }, or { id, text } for one script alone.
// Out: { id, json, ms, bytes }, where bytes is all the memory of the checker, or { id, problem, says, ms }.
/* global wasm_bindgen */
let module;
let checker;

// A check that stopped in the middle leaves nothing behind that can be used again. Making a new checker takes about a millisecond.
const start = () => (checker = wasm_bindgen.initSync({ module }));

function problemOf(error) {
	// Chrome and Safari say RangeError, and Firefox InternalError.
	if (error instanceof RangeError || error.name === "InternalError") return "too deep";
	return checker?.memory.buffer.byteLength > 3.9e9 ? "too large" : "broken";
}

self.onmessage = ({ data }) => {
	const started = performance.now();
	if (data.wasm) {
		module = new WebAssembly.Module(data.wasm);
		start();
		self.postMessage({ ready: performance.now() - started });
		return;
	}
	const { id, scripts, text } = data;
	try {
		if (!checker) start();
		const list = (key) => scripts.map((script) => script[key]);
		const json = scripts ? wasm_bindgen.check_game(list("name"), list("place"), list("text")) : wasm_bindgen.check_script(text);
		self.postMessage({ id, json, ms: performance.now() - started, bytes: checker.memory.buffer.byteLength });
	} catch (error) {
		const problem = problemOf(error);
		const mistake = problem === "broken" && checker ? wasm_bindgen.what_broke() : "";
		checker = undefined;
		self.postMessage({ id, problem, says: mistake || `${error}`, ms: performance.now() - started });
	}
};
