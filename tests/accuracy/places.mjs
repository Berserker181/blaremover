// Where the scripts of a project on the disk are in the game. The page of browser/ uses this too, so nothing here may need
// Node.

/** "src/server/Shop/init.server.luau" is the script src.server.Shop, as Rojo does it. */
export function nameOf(path) {
	const parts = path.split("/");
	const name = parts.pop().replace(/\.luau?$/, "").replace(/\.(server|client|plugin)$/, "");
	return (name === "init" && parts.length ? parts : [...parts, name]).join(".").replaceAll("\t", " ");
}

/**
 * The place that each script has in the game, as Rojo builds it from the project's own file: "src/shared/Shop.luau" is
 * ReplicatedStorage.Shared.Shop. Nothing for a script that the file doesn't bring into a game. `files` has the text of each
 * "*.project.json" at the top of the project.
 */
export function placesFrom(files, scripts) {
	const isGame = (name) => readProject(files.get(name))?.tree?.$className === "DataModel";
	const usual = "default.project.json";
	// A library has no place of its own. Its other files build test games, and those say little about it.
	const project = files.has(usual) ? usual : [...files.keys()].sort().find(isGame);
	const all = new Map();
	if (!project || !isGame(project)) return all;
	const known = scripts.map((script) => ({ script, path: script.split("/") }));
	const put = (path, place) => {
		const parts = path.split("/").filter((part) => part !== "" && part !== ".");
		for (const { script, path } of known) {
			if (!parts.every((part, at) => path[at] === part)) continue;
			// "$path" can name one file, or a folder with everything in it.
			const rest = path.slice(parts.length).join("/");
			const name = rest === "" ? "" : nameOf(`x/${rest}`).slice(2);
			all.set(script, [...place, ...(name === "" ? [] : [name])].join("."));
		}
	};
	const look = (node, place) => {
		const path = node.$path?.optional ?? node.$path;
		if (typeof path === "string" && place.length) put(path.replaceAll("\\", "/"), place);
		for (const [name, child] of Object.entries(node)) {
			if (!name.startsWith("$") && child && typeof child === "object") look(child, [...place, name]);
		}
	};
	look(readProject(files.get(project)).tree, []);
	return all;
}

function readProject(text) {
	try {
		// Some have notes and commas that JSON doesn't allow.
		return JSON.parse(text.replace(/^\s*\/\/.*$/gm, "").replace(/,(\s*[}\]])/g, "$1"));
	} catch {
		return undefined;
	}
}
