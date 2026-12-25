// Follows tests/studio-look.luau in the real Studio on Windows and takes a picture of its window at each stop.
// Usage: node tests/studio-look.mjs <sharp-luau program> <Studio's process id> <output folder>
// Start Studio with LookGame.rbxlx first. The test begins when this has started the checker program and Studio is ready.
import { execFileSync, spawn } from "node:child_process";
import { closeSync, mkdirSync, openSync, readdirSync, readSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [program, id, out] = process.argv.slice(2);
if (!out) throw new Error("Usage: node tests/studio-look.mjs <sharp-luau program> <process id> <output folder>");
mkdirSync(out, { recursive: true });
const logs = join(process.env.LOCALAPPDATA, "Roblox/logs");
const camera = join(tmpdir(), "crc-window-picture.ps1");
writeFileSync(
	camera,
	`param([int]$Id, [string]$Picture)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public class CrcWindow {
	[StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
	[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out Rect r);
	[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr w, IntPtr dc, uint flags);
	[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
	delegate bool Each(IntPtr w, IntPtr more);
	[DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr more);
	[DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
	[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint id);
	[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr w, StringBuilder text, int size);
	public static IntPtr Find(uint id, string title) {
		IntPtr found = IntPtr.Zero;
		EnumWindows((w, more) => {
			uint owner; GetWindowThreadProcessId(w, out owner);
			var text = new StringBuilder(200); GetWindowText(w, text, 200);
			if (owner == id && IsWindowVisible(w) && text.ToString() == title) { found = w; return false; }
			return true;
		}, IntPtr.Zero);
		return found;
	}
}
"@
[void][CrcWindow]::SetProcessDPIAware()
# Only the panel's own window, never the rest of Studio. Studio calls each floating panel this.
$window = [CrcWindow]::Find($Id, "RobloxStudio")
if ($window -eq [IntPtr]::Zero) { Write-Output "CAMERA: no window with that title"; exit 0 }
$r = New-Object CrcWindow+Rect
[void][CrcWindow]::GetWindowRect($window, [ref]$r)
$bitmap = New-Object System.Drawing.Bitmap(($r.R - $r.L), ($r.B - $r.T))
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$dc = $graphics.GetHdc()
[void][CrcWindow]::PrintWindow($window, $dc, 2)
$graphics.ReleaseHdc($dc)
$bitmap.Save($Picture, [System.Drawing.Imaging.ImageFormat]::Png)
`,
);
const server = spawn(program, ["serve", "--port", "34911"], { stdio: ["ignore", "ignore", "inherit"] });
const end = (status) => {
	server.kill();
	process.exit(status);
};
setTimeout(() => {
	console.log("The test didn't end in time.");
	end(1);
}, 8 * 60 * 1000);

const list = () => readdirSync(logs).filter((name) => name.endsWith(".log"));
// Studio may have started a moment before this.
const read = new Map(list().filter((name) => Date.now() - statSync(join(logs, name)).mtimeMs > 120_000).map((name) => [name, statSync(join(logs, name)).size]));
const halves = new Map();
let count = 0;
function follow(name) {
	const file = openSync(join(logs, name), "r");
	try {
		const chunk = Buffer.alloc(1 << 20);
		for (let size; (size = readSync(file, chunk, 0, chunk.length, read.get(name) ?? 0)) > 0; ) {
			read.set(name, (read.get(name) ?? 0) + size);
			const lines = ((halves.get(name) ?? "") + chunk.toString("utf8", 0, size)).split("\n");
			halves.set(name, lines.pop());
			for (const line of lines) {
				const text = line.match(/\bCRC [A-Z].*/)?.[0].trimEnd() ?? (/LookTest/.test(line) ? line.trimEnd() : null);
				if (!text) continue;
				console.log(text);
				const look = text.match(/^CRC LOOK (.*)/)?.[1];
				if (look) {
					const picture = join(out, `${String(++count).padStart(2, "0")}-${look.toLowerCase().replaceAll(" ", "-")}.png`);
					const said = execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", camera, "-Id", id, "-Picture", picture], { encoding: "utf8" });
					if (said.trim()) console.log(said.trim());
				}
				// Another test that ended just before this has such a line too, but no pictures.
				if (count && text.startsWith("CRC DONE")) end(text.endsWith(" 0 failed") ? 0 : 1);
			}
		}
	} finally {
		closeSync(file);
	}
}
setInterval(() => list().forEach(follow), 200);
