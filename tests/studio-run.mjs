// Follows the self-test in the real Studio (see studio-test.mjs), and stops and starts the checker program when the
// test asks for it. Usage: node tests/studio-run.mjs <sharp-luau program> [folder with Studio's logs]
import { spawn } from "node:child_process";
import { closeSync, openSync, readdirSync, readSync, statSync } from "node:fs";
import { join } from "node:path";

const [program, logs = join(process.env.LOCALAPPDATA ?? "", "Roblox/logs")] = process.argv.slice(2);
if (!program) throw new Error("Which program? Usage: node tests/studio-run.mjs <sharp-luau program> [logs]");
const LONGEST = 10 * 60 * 1000;

let server;
function start() {
	if (server && !server.killed) return; // Every step of the test asks for it, because the one before may have failed.
	server = spawn(program, ["serve", "--port", "34911"], { stdio: ["ignore", "ignore", "inherit"] });
}
function end(status) {
	server.kill();
	process.exit(status);
}
start();
setTimeout(() => {
	console.log("The test didn't end in time.");
	end(1);
}, LONGEST);

const list = () => readdirSync(logs).filter((name) => name.endsWith(".log"));
// Only what is written from now on counts.
const read = new Map(list().map((name) => [name, statSync(join(logs, name)).size]));
const halves = new Map();
function follow(name) {
	const file = openSync(join(logs, name), "r");
	try {
		const chunk = Buffer.alloc(1 << 20);
		for (let size; (size = readSync(file, chunk, 0, chunk.length, read.get(name) ?? 0)) > 0; ) {
			read.set(name, (read.get(name) ?? 0) + size);
			const lines = ((halves.get(name) ?? "") + chunk.toString("utf8", 0, size)).split("\n");
			halves.set(name, lines.pop());
			for (const line of lines) {
				// Also errors in the self-test itself, which would otherwise look like silence.
				const text = line.match(/\bCRC .*|\buser_\w+\.rbxmx\..*:\d+: .*/)?.[0].trimEnd();
				if (!text) continue;
				console.log(text);
				if (text === "CRC WANT off") server.kill();
				else if (text === "CRC WANT on") start();
				if (text.startsWith("CRC DONE")) end(text.endsWith(" 0 failed") ? 0 : 1);
			}
		}
	} finally {
		closeSync(file);
	}
}
console.log("Waiting for the test. Open TestGame.rbxlx in Studio.");
setInterval(() => list().forEach(follow), 200);
