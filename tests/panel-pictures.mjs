// Draws the plugin's window in a browser, to look at a change without Studio.
// Usage: node build.mjs && node tests/panel-pictures.mjs <output folder>
// This is a copy of how Studio lays things out, not Studio itself: the real look has to be checked there.
// Needs Playwright (npm install playwright). FONTS can name a folder with SourceSans3.ttf and Inconsolata.ttf.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const out = process.argv[2] ?? join(root, "dist/pictures");
mkdirSync(out, { recursive: true });
const { chromium } = createRequire(join(process.cwd(), "x.js"))("playwright");

const color = (c) => `rgb(${c.map((part) => Math.round(part * 255)).join(",")})`;
const escape = (text) => text.replace(/[<>&"]/g, (c) => `&#${c.charCodeAt(0)};`);
const length = ([scale, offset]) => (scale ? `calc(${scale * 100}% + ${offset}px)` : `${offset}px`);
const isGui = (node) => /^(Frame|ScrollingFrame|TextLabel|TextButton|TextBox)$/.test(node.class);

// `flow` is the UIListLayout of the parent, if it has one.
function draw(node, flow, outer) {
	if (node.Visible === false) return "";
	const find = (name) => node.children.find((child) => child.class === name);
	const list = find("UIListLayout"), padding = find("UIPadding"), corner = find("UICorner"), stroke = find("UIStroke"), limit = find("UISizeConstraint"), flex = find("UIFlexItem");
	const css = ["box-sizing:border-box", "min-width:0"];
	const [xs, xo, ys, yo] = node.Size ?? [0, 0, 0, 0];
	const auto = /^Tall/.test(node.name) ? "Y" : (node.AutomaticSize ?? "");
	const isColumn = flow && flow.FillDirection !== "Horizontal";
	if (auto.includes("X")) css.push("width:max-content", "max-width:100%");
	else css.push(`width:${length([xs, xo])}`);
	if (flex) css.push("flex:1 1 0", "min-height:0", "width:100%");
	else if (/^Tall/.test(node.name)) css.push("min-height:100%");
	else if (auto.includes("Y")) css.push(`min-height:${length([ys, yo])}`);
	// The plugin sets this height itself, from a size that only Studio knows.
	else if (node.name === "Messages") css.push("max-height:50%");
	else css.push(`height:${length([ys, yo])}`);
	if (flow) css.push("position:relative", "flex-shrink:0");
	else {
		const [px, ox, py, oy] = node.Position ?? [0, 0, 0, 0];
		const [ax, ay] = node.AnchorPoint ?? [0, 0];
		// The only thing that gives its parent a height is what is placed at the top.
		if (outer.auto && !ay && !py && auto.includes("Y")) css.push("position:relative", `margin-left:${length([px, ox])}`, `grid-area:1/1`, ax ? "justify-self:end" : "");
		else css.push("position:absolute", `left:calc(${length([px, ox])} + ${outer.left}px - ${px * (outer.left + outer.right)}px)`, `top:${length([py, oy])}`, `transform:translate(${-ax * 100}%,${-ay * 100}%)`);
	}
	css.push(`z-index:${node.ZIndex ?? 1}`);
	const see = 1 - (node.BackgroundTransparency ?? 0);
	if (see > 0 && node.BackgroundColor3) css.push(`background:${color(node.BackgroundColor3).replace(")", `,${see})`).replace("rgb", "rgba")}`);
	if (corner) css.push(`border-radius:${corner.CornerRadius[1]}px`);
	if (stroke) css.push(`box-shadow:0 0 0 1px ${color(stroke.Color)}`);
	if (limit) css.push(...limit.MaxSize.map((most, i) => (Number.isFinite(most) && most < 1e6 ? `max-${i ? "height" : "width"}:${most}px` : "")));
	const side = (name) => padding?.[name]?.[1] ?? 0;
	if (padding) css.push(`padding:${side("PaddingTop")}px ${side("PaddingRight")}px ${side("PaddingBottom")}px ${side("PaddingLeft")}px`);
	const kids = node.children.filter(isGui).sort((a, b) => (list ? (a.LayoutOrder ?? 0) - (b.LayoutOrder ?? 0) : 0));
	let text = "";
	if (node.TextSize && (node.Text || node.class === "TextBox")) {
		const isCode = node.Font === "Code";
		css.push(`font:${node.Font === "SourceSansBold" ? 700 : 400} ${node.TextSize * (isCode ? 0.95 : 0.93)}px/${node.TextSize}px ${isCode ? "Code" : "Sans"}`, `color:${color(node.TextColor3)}`, `text-align:${(node.TextXAlignment ?? "Center").toLowerCase()}`, `white-space:${node.TextWrapped ? "pre-wrap" : "pre"}`, "overflow-wrap:anywhere");
		const shown = node.Text || node.PlaceholderText || "";
		text = `<span style="${node.Text ? "" : `color:${color(node.PlaceholderColor3 ?? [0.5, 0.5, 0.5])}`};${node.TextYAlignment === "Center" ? "position:absolute;inset:0;display:grid;place-items:center" : ""}">${escape(shown)}</span>`;
	}
	if (node.class === "ScrollingFrame") css.push("overflow:hidden auto", `scrollbar-color:${color(node.ScrollBarImageColor3)} transparent`, "scrollbar-width:thin");
	if (list) css.push("display:flex", `flex-direction:${list.FillDirection === "Horizontal" ? "row" : "column"}`, `gap:${list.Padding[1]}px`, list.Wraps ? "flex-wrap:wrap" : "", list.ItemLineAlignment === "Center" ? "align-items:center" : "align-items:flex-start", "align-content:flex-start", list.VerticalAlignment === "Center" ? "justify-content:safe center;align-items:center" : "");
	else if (kids.length && !text) css.push("display:grid", "grid-template-columns:100%", "align-items:start");
	if (node.name === "TallCentred") css.push("align-content:center");
	const inner = { auto: auto.includes("Y") || /^(Tall|Messages)/.test(node.name), left: side("PaddingLeft"), right: side("PaddingRight") };
	return `<div style="${css.filter(Boolean).join(";").replaceAll('"', "'")}">${text}${kids.map((kid) => draw(kid, list, inner)).join("")}</div>`;
}

const output = execFileSync("cargo", ["test", "--release", "--test", "plugin", "pictures", "--", "--ignored", "--nocapture"], { cwd: join(root, "sharp-luau"), encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "inherit"] });
const pictures = output.split("\n").filter((line) => line.startsWith("PICTURE ")).map((line) => JSON.parse(line.slice(8)));
const fonts = process.env.FONTS;
const face = (name, file) => (fonts && existsSync(join(fonts, file)) ? `@font-face{font-family:${name};font-weight:200 900;src:url(data:font/ttf;base64,${readFileSync(join(fonts, file)).toString("base64")})}` : `@font-face{font-family:${name};src:local("${name === "Code" ? "monospace" : "sans-serif"}")}`);
const browser = await chromium.launch();
const page = await browser.newPage({ deviceScaleFactor: 2 });
for (const { name, width, height, tree } of pictures) {
	await page.setViewportSize({ width, height });
	await page.setContent(`<style>${face("Sans", "SourceSans3.ttf")}${face("Code", "Inconsolata.ttf")}body{margin:0;height:100vh;position:relative;overflow:hidden}</style>${tree.children.map((child) => draw(child, null, { left: 0, right: 0 })).join("")}`);
	await page.evaluate(() => document.fonts.ready);
	await page.screenshot({ path: join(out, `${name}.png`) });
}
await browser.close();
console.log(`Drew ${pictures.length} pictures in ${out}`);
