/** Download: the same house with its front on, and a crate for each kind of computer on the lawn. */
import { bruh } from "../pixel/bruh.ts";
import { hatFor, wear } from "../pixel/festive.ts";
import { clamp, col, type Ctx, dot, sheet } from "../pixel/ink.ts";
import { hatMeetsLinks, House, R } from "../pixel/house.ts";
import { type Outdoors, outdoors } from "../pixel/outdoors.ts";
import { calm, dayAndNight, dusk, dyed, fitPixel, loop, type Tint } from "../pixel/stage.ts";
import { day, night, onChange } from "../pixel/when.ts";

const canvas = document.querySelector<HTMLCanvasElement>("canvas.scene")!;
const out = canvas.getContext("2d")!;
const main = document.querySelector("main")!;
const sideways = matchMedia("(max-aspect-ratio: 1/1), (max-width: 759px) and (min-height: 501px), (max-width: 479px)");

const [WIDE, TALL] = [50, 38];
/** A crate with a system's own mark on it, taken from the page. */
function crate(mark: string): HTMLCanvasElement {
	const [c, g] = sheet(WIDE, TALL);
	const p = (x: number, y: number, name: string, w = 1, h = 1) => dot(g, x, y, col(name), w, h);
	p(0, 0, "persimmon-950", WIDE, TALL);
	for (let row = 0; row < 4; row++) { p(1, 1 + row * 9, "persimmon-400", WIDE - 2, 1); p(1, 2 + row * 9, "persimmon-500", WIDE - 2, 6); p(1, 8 + row * 9, "persimmon-700", WIDE - 2, 2); }
	for (const x of [1, WIDE - 7]) { p(x, 1, "persimmon-600", 6, TALL - 2); p(x, 1, "persimmon-300", 1, TALL - 2); p(x + 6, 1, "persimmon-900", 1, TALL - 2); for (const y of [3, TALL - 6]) p(x + 2, y, "persimmon-950", 2, 2); }
	const [icon, k] = sheet(26, 26, true);
	k.scale(26 / 24, 26 / 24);
	k.fill(new Path2D(mark));
	const { data } = k.getImageData(0, 0, 26, 26);
	for (let y = 0; y < 26; y++) for (let x = 0; x < 26; x++) if (data[(y * 26 + x) * 4 + 3]! > 120) p(x + 12, y + 6, "persimmon-950");
	return c;
}
const rows = [...document.querySelectorAll<HTMLElement>("[data-platform]")];
const own = document.documentElement.dataset.os;
const boxes = rows.map((row, i) => {
	const art = crate(row.querySelector("svg path")?.getAttribute("d") ?? "");
	return { row, art: [art, dusk(art, [0.62, 0.6, 0.76])], tint: (["rambutan", "blueberry", "pandan"] as Tint[])[i]!, mine: row.dataset.platform === own, up: 0, hop: 0 };
});
let over: number | null = null;
for (const [i, { row }] of boxes.entries()) {
	const on = () => { over = i; boxes[i]!.hop ||= 1; wake?.(); };
	const off = () => { if (over === i) over = null; wake?.(); };
	row.addEventListener("pointerenter", on);
	row.addEventListener("pointerleave", off);
	row.addEventListener("focusin", on);
	row.addEventListener("focusout", off);
}

let [W, H, px, cx, cy, apart] = [1, 1, 1, 0, 0, 96];
let house!: House;
let outside!: Outdoors;
let layer: readonly [HTMLCanvasElement, Ctx] = sheet(1, 1);
let dimmed = Number(night);
let tall = false;
/** Whether a hat on the roof would be in the way of the words. */
let bare: boolean | null = null;
let wake: (() => void) | undefined;
const set = () => { outside = outdoors({ w: W, h: H, ground: cy + 152, cx, half: 108, wide: !tall, light: tall ? null : [cx - R + 2, 48] }, day); };
function fit() {
	const [w, h] = [innerWidth, innerHeight];
	const before = bare;
	tall = sideways.matches;
	// On a tall screen the house gets what the words leave, and the crates stay clear of the links under them.
	const ground = h < 700 ? 64 : 84;
	const words = document.querySelector(".nav")!.getBoundingClientRect().bottom + main.lastElementChild!.previousElementSibling!.getBoundingClientRect().bottom - main.firstElementChild!.getBoundingClientRect().top;
	px = tall ? fitPixel(Math.min(w / 364, (h - ground - 20 - words) / (R + 152)), 0.375) : fitPixel(Math.min(w / 680, h / 425), 0.5);
	[W, H] = [Math.ceil(w / px), Math.ceil(h / px)];
	[cx, cy] = tall ? [Math.round(W / 2), H - Math.round(ground / px) - 152] : [Math.round(Math.max(W * 0.705, W - R - 130)), Math.round(H * 0.5) + 1];
	bare = tall || h < 560 || hatMeetsLinks(day, px, cx, cy);
	[canvas.width, canvas.height] = [W, H];
	canvas.style.width = `${W * px}px`;
	layer = sheet(W, H);
	main.style.height = tall ? `${(cy - R) * px - main.getBoundingClientRect().top - 12}px` : "";
	if (before !== bare) house = new House(day, bare);
	set();
	wake?.();
}
/** Where the pointer is, from the middle of the head. */
let [seenX, seenY] = [0, 0];
addEventListener("pointermove", (e) => {
	if (e.pointerType !== "mouse") return;
	[seenX, seenY] = [Math.tanh((e.clientX / px - cx) / 190), Math.tanh((e.clientY / px - cy) / 170) * 0.75];
});
document.documentElement.addEventListener("pointerleave", () => { [seenX, seenY] = [0, 0]; });
fit();
wake = loop((dt, clock) => {
	const still = calm();
	// It looks at the crate that's asked for, or else at the pointer.
	const [toX, toY] = still ? [0, 0] : over !== null ? [(over - 1) * 0.55, 0.8] : [seenX, seenY];
	const k = still ? 1 : 1 - Math.exp(-dt * 9);
	house.look = { x: house.look.x + (toX - house.look.x) * k, y: house.look.y + (toY - house.look.y) * k, blink: !still && clock % 5.5 < 0.12 ? 1 : 0 };
	for (const [i, box] of boxes.entries()) {
		const to = over === i ? 1 : box.mine ? 0.8 : 0;
		box.up = still ? to : clamp(box.up + Math.sign(to - box.up) * Math.min(Math.abs(to - box.up), dt * 6));
		box.hop = Math.max(0, box.hop - dt * 3);
	}
	dimmed = still ? Number(night) : clamp(dimmed + (night ? dt : -dt) / 0.7);
	apart = Math.min(96, (W - WIDE) / 2 - 10);
	const hat = hatFor(day.holiday);
	dayAndNight(out, layer, dimmed, (g, late) => {
		outside.back(g, late, clock);
		house.paint(g, cx, cy, late, clock);
		outside.front(g, late, clock);
		for (const [i, box] of boxes.entries()) {
			const x = Math.round(cx + (i - 1) * apart);
			const lift = still ? 0 : Math.round(Math.sin(box.hop * Math.PI) * 7);
			const top = cy + 152 + 16 - TALL - lift;
			const feet = top + 15 - Math.round(box.up * 13);
			// Only its eyes show until it's wanted.
			bruh(g, dyed(box.tint), x, feet, { face: over === i ? "joy" : !still && (clock + i * 2.3) % 6 < 0.14 ? "shut" : "calm", turn: over === null || over === i ? -0.4 : Math.sign(over - i) * 0.8 });
			if (hat) wear(g, hat, x, feet - 20, 0);
			g.drawImage(box.art[late]!, x - WIDE / 2, top);
		}
	});
});
onChange(() => { house.dress(day); set(); wake?.(); });
let sized = 0;
document.fonts.ready.then(fit);
addEventListener("resize", () => { cancelAnimationFrame(sized); sized = requestAnimationFrame(fit); });
