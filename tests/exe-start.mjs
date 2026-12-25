// Starts dist/ChatRuleChecker.exe the way a person does, and looks whether it puts the plugin into Studio's folder and
// answers the plugin. Usage, on Windows: node tests/exe-start.mjs
// With Wine: xvfb-run node tests/exe-start.mjs wine64. That says something about the program, but not that Windows agrees.
// It uses a made-up folder instead of Studio's own. It stops if a checker already runs, because starting this one
// would end that one.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const [wine] = process.argv.slice(2);
const PORT = 34910;

/** Asks the program for something. Gives the status and the answer, or null if nobody answers. */
const ask = (path, body) =>
	new Promise((resolve) => {
		const text = JSON.stringify(body);
		const asked = request({ host: "127.0.0.1", port: PORT, path, method: "POST", timeout: 5000, headers: { Host: `localhost:${PORT}`, "X-Sharp-Luau": "1", "Content-Length": Buffer.byteLength(text) } }, (answer) => {
			let all = "";
			answer.on("data", (part) => (all += part)).on("end", () => resolve({ status: answer.statusCode, body: all }));
		});
		asked.on("timeout", () => asked.destroy()).on("error", () => resolve(null));
		asked.end(text);
	});
const fail = (why) => {
	console.log(`FAILED: ${why}`);
	process.exitCode = 1;
};

if (await ask("/start", {})) {
	console.log("NOT RUN: a checker already runs on this computer, and starting this one would stop it.");
	process.exit(3);
}
const folder = mkdtempSync(join(tmpdir(), "crc-exe-"));
const exe = join(root, "dist/ChatRuleChecker.exe");
let local = folder;
let env = { ...process.env, LOCALAPPDATA: folder };
if (wine) {
	// A Windows of its own. It sets LOCALAPPDATA itself, and stops with some variables of other programs.
	const { HOME, PATH, DISPLAY, XAUTHORITY } = process.env;
	env = { HOME, PATH, DISPLAY, XAUTHORITY, WINEDEBUG: "-all", WINEPREFIX: join(folder, "wine") };
	const { stdout, error } = spawnSync(wine, ["cmd", "/c", "echo %LOCALAPPDATA%"], { env, encoding: "utf8" });
	const path = stdout?.match(/C:\\(.*)/)?.[1].trim();
	if (!path) throw error ?? new Error(`${wine} doesn't work`);
	local = join(env.WINEPREFIX, "drive_c", ...path.split("\\"));
}
mkdirSync(join(local, "Roblox"), { recursive: true });
const program = wine ? spawn(wine, [exe], { env, stdio: "ignore", detached: true }) : spawn(exe, { env, stdio: "ignore" });
let problem = null;
program.on("error", (error) => (problem = error.message));
program.on("exit", (code) => (problem ??= `it ended by itself with status ${code}`));
try {
	let start = null;
	for (let tries = 0; tries < 120 && !start && !problem; tries++) {
		await new Promise((resolve) => setTimeout(resolve, 500));
		start = await ask("/start", { protocol: 4, oldest: 4, window: "exe-start" });
	}
	if (!start) fail(problem ?? "it doesn't answer after a minute");
	else if (start.status !== 200) fail(`it answers ${start.status}: ${start.body}`);
	else {
		const { check } = JSON.parse(start.body);
		await ask("/scripts", {
			check, revision: 1,
			scripts: [{ id: 2, name: "Spinner", class: "Script", parent: 1, text: 1, source: "while true do\n\tprint(1)\nend" }],
			objects: [{ id: 1, name: "Workspace", class: "Workspace" }],
		});
		const answer = await ask("/check", { check, revision: 1, count: 1, numbers: [], items: [] });
		const rules = JSON.parse(answer?.body ?? "{}").findings?.map((finding) => finding.rule);
		if (rules?.join() !== "freezing-loop") fail(`it should find one freezing loop, but says ${answer?.body}`);
		const installed = join(local, "Roblox/Plugins/ChatRuleChecker.rbxmx");
		if (!existsSync(installed)) fail("it didn't put the plugin into the folder");
		else if (!readFileSync(installed).equals(readFileSync(join(root, "dist/ChatRuleChecker.rbxmx")))) fail("it installed another plugin than the one in dist/");
	}
	if (!process.exitCode) console.log(`The program ${wine ? `starts under ${wine}` : "starts"}, installs this plugin and finds a problem`);
} finally {
	program.removeAllListeners("exit");
	if (process.platform === "win32") spawnSync("taskkill", ["/pid", `${program.pid}`, "/t", "/f"]);
	else if (program.pid) try { process.kill(-program.pid, "SIGKILL"); } catch { /* It already ended. */ }
	if (wine) spawnSync("wineserver64", ["-k"], { env });
	await new Promise((resolve) => setTimeout(resolve, 1000));
	rmSync(folder, { recursive: true, force: true });
}
