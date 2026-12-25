/** Changelog, Privacy and the shared prompt: a lawn with the Bruh on it, and the ground under it. Every release is a layer, the oldest at the bottom. */
import { bruh } from "../pixel/bruh.ts";
import { DRESSINGS } from "../pixel/dressing.ts";
import { bruhFace, hatFor, wear } from "../pixel/festive.ts";
import { blend, clamp, col, type Ctx, dot, hash, sheet } from "../pixel/ink.ts";
import { drift, type Outdoors, outdoors } from "../pixel/outdoors.ts";
import { ball, calm, dayAndNight, dusk, dyed, features, fitPixel, loop, type Look, type Tint } from "../pixel/stage.ts";
import { day, night, onChange } from "../pixel/when.ts";

const meadow = document.querySelector<HTMLCanvasElement>("canvas.meadow")!;
const out = meadow.getContext("2d")!;
const main = document.querySelector<HTMLElement>("main")!;
const title = main.querySelector<HTMLElement>("h1")!;
let px = 2;
let wake: (() => void) | undefined;

/* ---------------------------------------------------------------- the lawn */
let [W, H, cx, cy, r] = [1, 1, 0, 0, 44];
let outside!: Outdoors;
let bodies: HTMLCanvasElement[] = [];
let extras: HTMLCanvasElement[] = [];
let layer: readonly [HTMLCanvasElement, Ctx] = sheet(1, 1);
let dimmed = Number(night);
let gaze: Look = { x: 0, y: 0, blink: 0 };
let [seenX, seenY] = [0, 0];
function lawn() {
	const deep = title.getBoundingClientRect().bottom + scrollY;
	const w = document.documentElement.clientWidth;
	[W, H] = [Math.ceil(w / px), Math.round(deep / px)];
	r = Math.round(clamp(Math.min(W * 0.11, H * 0.3), 22, 58));
	const ground = H - 14;
	[cx, cy] = [Math.round(W < 330 ? W - r - 26 : W * 0.78), ground - Math.round(r * 0.84)];
	[meadow.width, meadow.height] = [W, H];
	meadow.style.width = `${W * px}px`;
	layer = sheet(W, H);
	const body = ball(r);
	bodies = [body, dusk(body, [0.6, 0.58, 0.72])];
	const [extra, g] = sheet(r * 2 + 60, r * 2 + 60);
	drift(g, r + 30, r + 30, r, day.season);
	if (day.holiday) DRESSINGS[day.holiday].topper(g, r + 24, 33, Math.round(r * 0.62));
	extras = [extra, dusk(extra, [0.72, 0.7, 0.86])];
	outside = outdoors({ w: W, h: H, ground, cx, half: Math.round(r * 0.6), wide: W > 330, light: W > 480 ? [Math.round(W * 0.58), 50] : null, shallow: true, lychee: r / 48 }, day);
}
addEventListener("pointermove", (e) => {
	if (e.pointerType === "mouse") [seenX, seenY] = [Math.tanh((e.clientX / px - cx) / 150), Math.tanh(((e.clientY + scrollY) / px - cy) / 130) * 0.75];
});

/* ---------------------------------------------------------------- the ground */
const EARTH = ["persimmon-950+longan-900", "longan-800", "rambutan-950+persimmon-950", "longan-900", "mangosteen-950+longan-900", "rambutan-950", "mangosteen-950", "mangosteen-950+longan-950", "longan-950"].map(col);
type Thing = (g: Ctx, x: number, y: number, n: number) => void;
const BONE = ["rambutan-200", "rambutan-400", "rambutan-600"] as const;
const FRUITS = ["dragonfruit", "blueberry", "pandan", "persimmon", "mangosteen", "lychee"] as const;
/** What's been lost down here, by its middle. */
const bone: Thing = (g, x, y) => {
	for (let i = -9; i <= 9; i++) { dot(g, x + i, y + i * 0.4 - 1, col(BONE[0])); dot(g, x + i, y + i * 0.4, col(BONE[1]), 1, 2); }
	for (const s of [-1, 1]) for (const [dx, dy] of [[0, -3], [2 * s, 2]] as const) { dot(g, x + s * 10 + dx - 2, y + s * 4 + dy - 1, col(BONE[1]), 4, 4); dot(g, x + s * 10 + dx - 2, y + s * 4 + dy - 1, col(BONE[0]), 3, 2); }
};
const shell: Thing = (g, x, y) => {
	for (let t = 0; t < 20; t += 0.05) { const far = t * 0.62; const ink = Math.floor(t * 2.6) % 2 ? BONE[1] : BONE[0]; dot(g, x + Math.cos(t) * far, y + Math.sin(t) * far * 0.92, col(t > 13.7 ? ink : BONE[2]), t > 13.7 ? 3 : 1, t > 13.7 ? 3 : 1); }
};
const gems: Thing = (g, x, y, n) => {
	const own = FRUITS[n % FRUITS.length]!;
	for (const [dx, tall, half] of [[-8, 9, 3], [0, 16, 4], [8, 11, 3]] as const) for (let up = 0; up < tall; up++) { const w = Math.min(half, Math.round((tall - up) * 0.9)); dot(g, x + dx - w, y + 7 - up, col(`${own}-300`), w, 1); dot(g, x + dx, y + 7 - up, col(`${own}-600`), w, 1); }
};
const key: Thing = (g, x, y) => {
	for (let i = 0; i < 24; i++) { const a = (i / 24) * Math.PI * 2; dot(g, x - 7 + Math.cos(a) * 4, y + Math.sin(a) * 4, col(i > 12 ? "durian-300" : "durian-500"), 2, 2); }
	dot(g, x - 2, y, col("durian-400"), 14, 2); dot(g, x + 7, y + 2, col("durian-600"), 2, 4); dot(g, x + 10, y + 2, col("durian-600"), 2, 3);
};
const disk: Thing = (g, x, y) => {
	dot(g, x - 9, y - 9, col("longan-950"), 18, 18); dot(g, x - 8, y - 8, col("blueberry-600"), 16, 16); dot(g, x - 8, y - 8, col("blueberry-400"), 16, 1);
	dot(g, x - 4, y - 8, col("rambutan-300"), 9, 6); dot(g, x + 1, y - 7, col("longan-950"), 2, 4); dot(g, x - 6, y + 1, col("rambutan-50"), 12, 7); dot(g, x - 4, y + 3, col("rambutan-400"), 8, 1); dot(g, x - 4, y + 5, col("rambutan-400"), 5, 1);
};
const worm: Thing = (g, x, y, n) => { for (let i = -11; i <= 11; i++) { const dy = Math.sin(i * 0.5 + n) * 2.4; dot(g, x + i, y + dy, col(i > 3 && i < 7 ? "dragonfruit-300" : "dragonfruit-400"), 1, 3); dot(g, x + i, y + dy + 3, col("dragonfruit-700")); } dot(g, x + 9, y + Math.sin(4.5 + n) * 2.4, col("longan-950")); };
const chest: Thing = (g, x, y) => {
	dot(g, x - 14, y - 9, col("persimmon-950"), 28, 19); dot(g, x - 13, y - 8, col("persimmon-600"), 26, 7); dot(g, x - 13, y - 8, col("persimmon-400"), 26, 1); dot(g, x - 13, y + 1, col("persimmon-700"), 26, 8);
	for (const dx of [-11, 8]) dot(g, x + dx, y - 8, col("durian-500"), 3, 17);
	dot(g, x - 12, y - 1, col("durian-300"), 24, 2); dot(g, x - 2, y - 1, col("durian-300"), 5, 6); dot(g, x, y + 1, col("longan-950"), 1, 2);
};
/** One of the first Bruhs. */
const fossil = (g: Ctx, x: number, y: number, R: number) => {
	for (let dy = -R; dy <= R; dy++) for (let dx = -R; dx <= R; dx++) { const d = Math.hypot(dx, dy) / R; if (d > 1 || (d < 0.86 && d > 0.8) || hash(dx >> 2, dy >> 2) > 0.94) continue; dot(g, x + dx, y + dy, col(d > 0.86 ? (dx + dy > 0 ? BONE[2] : BONE[1]) : dx + dy < -R * 0.5 ? BONE[0] : dx + dy < R * 0.6 ? BONE[1] : BONE[2])); }
	bruhFace(g, x, y, R * 0.92, "longan-900", "longan-900", Math.max(2, Math.round(R * 0.08)));
	for (const [from, long] of [[-0.7, 0.4], [0.25, 0.3]] as const) for (let i = 0; i < R * long; i++) dot(g, x + R * from + i, y - R * 0.95 + i * 1.3 + (hash(i, 3) > 0.5 ? 1 : 0), col("longan-900"));
};
const LOST = [bone, gems, shell, disk, key, worm, chest, gems, bone] as const;

interface Burrow { x: number; y: number; tint: Tint; wakes: number; chunk: Chunk }
interface Chunk { canvas: HTMLCanvasElement; g: Ctx; top: number; tall: number; drawn: boolean; near: boolean }
let chunks: Chunk[] = [];
let burrows: Burrow[] = [];
const [DEN_W, DEN_H] = [58, 38];
/** A hollow with somebody asleep in it. They wake if you come near. */
function den(b: Burrow, clock: number) {
	const { g, top } = b.chunk;
	const [x, y] = [b.x, b.y - top];
	for (let dy = -17; dy <= 13; dy++) { const half = Math.round(Math.sqrt(1 - ((dy + 2) / 16) ** 2 || 0) * 27); if (half > 0) { dot(g, x - half - 1, y + dy, col("persimmon-900"), half * 2 + 2, 1); dot(g, x - half, y + dy, col(dy > 9 ? "persimmon-800" : "longan-950"), half * 2, 1); } }
	for (let dy = -8; dy < 9; dy++) for (let dx = 4; dx < 24; dx++) if (Math.hypot(dx - 14, dy + 2) < 10 && (dx + dy) % 2 === 0) dot(g, x + dx, y + dy, col("persimmon-950"));
	dot(g, x + 11, y + 4, col("persimmon-600"), 7, 6); dot(g, x + 13, y - 2, col("persimmon-400"), 3, 6); dot(g, x + 13, y - 3, col("durian-200"), 3, 3);
	const up = b.wakes > 0;
	const hop = up && !calm() ? Math.round(Math.abs(Math.sin(clock * 9)) * 2) : 0;
	bruh(g, dyed(b.tint), x - 8, y + 11 - hop, { face: up ? "joy" : "shut", squash: up || calm() ? 0 : 0.04 + Math.sin(clock * 1.6) * 0.03 });
	const hat = hatFor(day.holiday);
	if (hat) wear(g, hat, x - 8, y - 9 - hop, 0);
	if (!up) for (let i = 0; i < 2; i++) { const t = calm() ? 0.4 + i * 0.3 : (clock * 0.35 + i * 0.5) % 1; if (t < 0.8) { const [zx, zy] = [Math.round(x + 4 + t * 7), Math.round(y - 5 - t * 9)]; dot(g, zx, zy, col("rambutan-300"), 3, 1); dot(g, zx + 1, zy + 1, col("rambutan-300")); dot(g, zx, zy + 2, col("rambutan-300"), 3, 1); } }
}
/** The safe the house keeps, for the page about what it keeps. */
function safe(g: Ctx, x: number, y: number) {
	dot(g, x - 27, y - 26, col("longan-950"), 54, 52); dot(g, x - 26, y - 25, col("rambutan-600"), 52, 50); dot(g, x - 26, y - 25, col("rambutan-400"), 52, 1); dot(g, x - 26, y - 25, col("rambutan-400"), 1, 50);
	for (let dy = -21; dy < 21; dy++) for (let dx = -21; dx < 21; dx++) { const d = Math.hypot(dx + 0.5, dy + 0.5); if (d < 21) dot(g, x + dx, y + dy, col(d > 19.5 ? "longan-950" : d > 15 ? (dx + dy < 0 ? "rambutan-200" : "rambutan-500") : d > 14 ? "longan-900" : dx + dy < -9 ? "rambutan-300" : "rambutan-400")); }
	for (let i = 0; i < 3; i++) for (let k = -8; k <= 8; k++) dot(g, x + Math.cos(0.4 + i * 1.047) * k, y + Math.sin(0.4 + i * 1.047) * k, col("longan-900"), 2, 2);
}

interface Bed { from: number; ink: string; light: string; dark: string }
let beds: Bed[] = [];
let things: { x: number; y: number; draw: (g: Ctx, x: number, y: number) => void }[] = [];
let full = 0;
/** Where each layer begins, and what's in it. All of it goes by what's on the page, so nothing's buried under the words. */
function survey() {
	const page = (e: Element) => { const box = e.getBoundingClientRect(); return { top: (box.top + scrollY) / px, foot: (box.bottom + scrollY) / px, left: box.left / px, right: box.right / px }; };
	full = Math.ceil(document.documentElement.scrollHeight / px);
	const releases = [...main.querySelectorAll(".release")].map(page);
	const starts = releases.length ? releases.map(({ top }, i) => (i ? top - 33 * (2 / px) : H - 20)) : [H - 20, ...Array.from({ length: Math.floor((full - H) / 320) }, (_, i) => H + 260 + i * 320)];
	beds = starts.map((from, i) => {
		const ink = EARTH[Math.min(EARTH.length - 1, releases.length > 2 ? Math.round((i / (starts.length - 1)) * (EARTH.length - 1)) : i)]!;
		return { from, ink, light: blend(ink, col("rambutan-400"), 0.12), dark: blend(ink, "#000000", 0.3) };
	});
	things = [];
	burrows = [];
	const TINTS = ["mangosteen", "blueberry", "pandan", "dragonfruit", "persimmon", "rambutan"] as const;
	const dig = (x: number, y: number, n: number) => { const chunk = chunks.find((c) => y >= c.top && y < c.top + c.tall) ?? chunks[0]!; if (y - chunk.top > DEN_H / 2 && chunk.top + chunk.tall - y > DEN_H / 2) burrows.push({ x, y, tint: TINTS[n % TINTS.length]!, wakes: 0, chunk }); };
	// Between one release and the next.
	let n = 0;
	for (const [i, { foot }] of releases.entries()) {
		if (i === releases.length - 1) break;
		const y = Math.round(foot - 33 * (2 / px));
		const many = Math.max(2, Math.floor(W / 190));
		for (let k = 0; k < many; k++, n++) {
			const x = Math.round(((k + 0.28 + hash(n, 4) * 0.44) / many) * W);
			if (n % 5 === 2 && x > 40 && x < W - 40) dig(x, y - 4, n); else { const m = n; things.push({ x, y: y - 4 + Math.round((hash(n, 8) - 0.5) * 14), draw: (g, a, b) => LOST[m % LOST.length]!(g, a, b, m) }); }
		}
	}
	// Down the right, where the words stop short of the edge.
	const column = main.querySelector(".release-body, .wrap");
	const words = column ? Math.max(...[...column.querySelectorAll("p, li, h2, pre, form")].map((e) => page(e).right), 0) : W;
	const room = W - words;
	if (room > 62) for (let y = H + 90, m = 3; y < full - 190; y += 150 + Math.round(hash(m, 2) * 110), m++) {
		const x = Math.round(words + room * (0.42 + hash(m, 6) * 0.22));
		if (things.some((t) => Math.abs(t.y - y) < 40 && Math.abs(t.x - x) < 50) || burrows.some((b) => Math.abs(b.y - y) < 50 && Math.abs(b.x - x) < 60)) continue;
		if (m % 3 === 0) dig(x, y, m); else if (m % 7 === 4) things.push({ x, y, draw: (g, a, b) => fossil(g, a, b, 20) }); else { const which = m; things.push({ x, y, draw: (g, a, b) => LOST[which % LOST.length]!(g, a, b, which) }); }
	}
	// At the very bottom.
	const [bx, by] = [Math.round(W < 330 ? W / 2 : W * 0.7), full - Math.round(56 / px) - 46];
	if (location.pathname.startsWith("/privacy")) { things.push({ x: bx, y: by, draw: safe }); dig(bx - 62, by + 14, 0); }
	else if (releases.length) { things.push({ x: bx, y: by, draw: (g, a, b) => fossil(g, a, b, 38) }); things.push({ x: bx - 66, y: by + 18, draw: (g, a, b) => bone(g, a, b, 0) }); }
	else dig(bx, by, 1);
}
function paint(chunk: Chunk) {
	const { g, top, tall } = chunk;
	const wave = (bed: number, x: number) => Math.round(Math.sin(x * 0.024 + bed * 2) * 4 + Math.sin(x * 0.071 + bed) * 2);
	dot(g, 0, 0, beds[0]!.ink, W, tall);
	for (const [i, bed] of beds.entries()) {
		if (!i || bed.from - top > tall + 10) continue;
		const y = Math.round(bed.from - top);
		if (y < -10) { dot(g, 0, 0, bed.ink, W, tall); continue; }
		for (let x = 0; x < W; x++) { const at = y + wave(i, x); dot(g, x, at, bed.ink, 1, tall - at + 12); if (x % 3) dot(g, x, at, bed.light, 1, 1); if (hash(x, i) > 0.6) dot(g, x, at + 2, bed.light); }
		for (let x = 6; x < W; x += 14 + Math.round(hash(x, i) * 26)) { const [w, at] = [3 + Math.round(hash(i, x) * 4), y + wave(i, x) + 4]; dot(g, x, at, blend(bed.ink, col("rambutan-400"), 0.3), w, 3); dot(g, x, at, blend(bed.ink, col("rambutan-300"), 0.45), w - 1, 1); }
	}
	const at = (y: number) => beds.findLast((b) => y >= b.from) ?? beds[0]!;
	for (let i = 0; i < (W * tall) / 170; i++) {
		const [x, y] = [Math.floor(hash(i, top + 1) * W), Math.floor(hash(top + 2, i) * tall)];
		const bed = at(y + top);
		dot(g, x, y, i % 3 ? bed.dark : bed.light, 1 + (i % 4), 1 + (i % 7 === 0 ? 1 : 0));
	}
	// Roots, under the grass.
	if (!top) return;
	if (chunk === chunks[0]) for (let x = 12; x < W; x += 30 + Math.round(hash(x, 5) * 50)) { let rx = x; const long = 10 + hash(x, 6) * 26; for (let y = 0; y < long; y++) { if (hash(x, y) > 0.55) rx += hash(y, x) > 0.5 ? 1 : -1; dot(g, rx, y, col("persimmon-900"), y < long * 0.5 ? 2 : 1, 1); } }
	for (const t of things) if (t.y - top > -50 && t.y - top < tall + 50) t.draw(g, t.x, Math.round(t.y - top));
	for (const b of burrows) if (b.chunk === chunk) den(b, 0);
}
const seen = new IntersectionObserver((entries) => {
	for (const { target, isIntersecting } of entries) {
		const chunk = chunks.find(({ canvas }) => canvas === target);
		if (!chunk) continue;
		chunk.near = isIntersecting;
		if (isIntersecting && !chunk.drawn) { chunk.drawn = true; paint(chunk); }
	}
	wake?.();
}, { rootMargin: "700px 0px" });
/** The ground is in pieces, because a page this long is taller than a canvas can be. They're drawn as they come near. */
function ground() {
	seen.disconnect();
	for (const { canvas } of chunks) canvas.remove();
	chunks = [];
	const all = Math.ceil(document.documentElement.scrollHeight / px);
	const from = H - 2;
	for (let top = from; top < all; top += 512) {
		const tall = Math.min(512, all - top);
		const [canvas, g] = sheet(W, tall);
		canvas.className = "dirt";
		canvas.setAttribute("aria-hidden", "true");
		Object.assign(canvas.style, { top: `${top * px}px`, width: `${W * px}px`, height: `${tall * px}px` });
		chunks.push({ canvas, g, top, tall, drawn: false, near: false });
	}
	survey();
	for (const { canvas } of chunks) { document.body.append(canvas); seen.observe(canvas); }
}

/* ---------------------------------------------------------------- both */
let before = "";
function fit() {
	px = fitPixel(clamp(innerWidth / 640, 1.5, 3));
	const size = `${document.documentElement.clientWidth} ${main.offsetHeight} ${title.offsetHeight}`;
	if (size === before) return;
	before = size;
	lawn();
	ground();
	wake?.();
}
fit();
let [slept, near]: [number, { x: number; y: number }] = [0, { x: -999, y: -999 }];
addEventListener("pointermove", (e) => { near = { x: e.clientX / px, y: (e.clientY + scrollY) / px }; });
addEventListener("pointerdown", (e) => { near = { x: e.clientX / px, y: (e.clientY + scrollY) / px }; wake?.(); });
wake = loop((dt, clock) => {
	const still = calm();
	if (scrollY < H * px) {
		const k = still ? 1 : 1 - Math.exp(-dt * 9);
		gaze = { x: gaze.x + ((still ? 0 : seenX) - gaze.x) * k, y: gaze.y + ((still ? 0 : seenY) - gaze.y) * k, blink: !still && clock % 5.5 < 0.12 ? 1 : 0 };
		dimmed = still ? Number(night) : clamp(dimmed + (night ? dt : -dt) / 0.7);
		out.clearRect(0, 0, W, H);
		dayAndNight(out, layer, dimmed, (g, late) => {
			outside.back(g, late, clock);
			g.drawImage(bodies[late]!, cx - r, cy - r);
			features(g, cx, cy, r, gaze);
			g.drawImage(extras[late]!, cx - r - 30, cy - r - 30);
			outside.front(g, late, clock);
		});
	} else dimmed = Number(night);
	// They breathe a few times a second. That's all that moves down here.
	if ((slept += dt) < 0.08 && !still) return;
	for (const b of burrows) {
		if (!b.chunk.near || !b.chunk.drawn) continue;
		b.wakes = Math.hypot(near.x - b.x, near.y - b.y) < 44 ? 1.2 : Math.max(0, b.wakes - slept);
		den(b, clock);
	}
	slept = 0;
});
onChange(() => { before = ""; fit(); });
new ResizeObserver(fit).observe(document.body);
document.fonts.ready.then(fit);
