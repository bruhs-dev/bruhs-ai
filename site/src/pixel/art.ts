/** Leaves, bushes and far hills, from Longidude. Light always comes from the upper left. */
import { bayer, clamp, col, type Ctx, dot, hash, inks, mix, sheet } from "./ink.ts";

export const GRASS = inks("pandan-900", "pandan-800", "pandan-700", "pandan-600", "pandan-500", "pandan-400", "pandan-300");
const smooth = (t: number) => t * t * (3 - 2 * t);
/** Slow noise from 0 to 1, for patches with whole shapes instead of grain. */
export function patch(x: number, y: number, seed: number) {
	const [i, j] = [Math.floor(x), Math.floor(y)];
	const [u, v] = [smooth(x - i), smooth(y - j)];
	const at = (a: number, b: number) => hash(i + a + seed * 17, j + b + seed * 31);
	return mix(mix(at(0, 0), at(1, 0), u), mix(at(0, 1), at(1, 1), u), v);
}
/** Darkens edges that face down or right, so a shape stands off what's behind it. */
function edge(g: Ctx, ink: string) {
	const { width: w, height: h } = g.canvas;
	const { data } = g.getImageData(0, 0, w, h);
	const full = (x: number, y: number) => x >= 0 && y >= 0 && x < w && y < h && data[(y * w + x) * 4 + 3]! > 0;
	for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) if (full(x, y) && (!full(x + 1, y) || !full(x, y + 1))) dot(g, x, y, ink);
}
const LEAF = [[1, 0, 3], [0, 1, 5], [0, 2, 4]] as const;
/** Leaves in clumps: each ball is laid over with small leaf marks, bright on top and dark beneath. */
export function leaves(w: number, h: number, balls: [number, number, number][], ramp: string[], seed: number, step = 4) {
	const [c, g] = sheet(w, h, true);
	for (const [n, [bx, by, r]] of balls.entries()) {
		for (let y = -r; y <= r; y++) { const half = Math.sqrt(r * r - y * y) - 1; if (half > 0) dot(g, bx - half, by + y, ramp[y > r * 0.35 ? 0 : 1]!, Math.round(half * 2), 1); }
		for (let y = -r, row = 0; y <= r; y += step - 1, row++) for (let x = -r + (row % 2) * (step / 2); x <= r; x += step) {
			const [px, py] = [x + (hash(row, x + seed + n) - 0.5) * 2.4, y + (hash(x, row + seed) - 0.5) * 2];
			const d = Math.hypot(px, py) / r;
			if (d > 0.97) continue;
			const light = 0.5 - (py / r) * 0.52 - (px / r) * 0.3 + (hash(row + n * 9, x + seed * 3) - 0.5) * 0.16;
			const at = Math.round(clamp(light) * (ramp.length - 2)) + 1;
			for (const [dx, dy, long] of LEAF) dot(g, bx + px - 2 + dx, by + py - 1 + dy, ramp[Math.max(0, at - (dy === 2 ? 2 : dy === 1 ? 1 : 0))]!, long, 1);
		}
	}
	edge(g, ramp[0]!);
	return c;
}
export function bush(g: Ctx, x: number, base: number, r: number, seed: number, ramp = GRASS) {
	const [w, h] = [r * 5, Math.round(r * 2.3)];
	const art = leaves(w, h, [[r * 1.1, r * 1.5, r * 0.8], [r * 3.8, r * 1.5, r * 0.8], [r * 1.9, r * 1.2, r], [r * 3, r * 1.1, r * 0.95]], ramp, seed, 3.5);
	g.drawImage(art, 0, 0, w, r * 2, Math.round(x - w / 2), base - r * 2, w, r * 2);
}
/* ---------------------------------------------------------------- far away */
export const FAR = { w: 560, h: 96 };
export interface Range { seed: number; many: number; tall: number; steep: number; /** Shoulders like dunes instead of straight sides. */ round?: boolean; snow?: number; crater?: number; floor?: number }
/** Mountains or dunes with a ridge that wanders down from every peak, lit on one side and shaded on the other. */
export function range({ seed, many, tall, steep, round = false, snow = 0, crater = 0, floor = 0 }: Range, [lit, body, shade, haze]: string[], glow?: string) {
	const [c, g] = sheet(FAR.w, FAR.h);
	const peaks = Array.from({ length: many }, (_, i) => ({ x: ((i + 0.25 + hash(i, seed) * 0.5) / many) * FAR.w, high: tall * (0.5 + hash(seed, i) * 0.5), steep: steep * (0.8 + hash(i + 3, seed) * 0.4) })).sort((a, b) => b.high - a.high);
	for (const p of peaks) p.high *= clamp(Math.min(p.x, FAR.w - p.x) / 130) ** 0.6;
	const reach = (p: (typeof peaks)[number], x: number) => {
		const d = x - p.x;
		if (round) { const width = p.high / p.steep; return p.high * Math.exp(-((d / (d < 0 ? width * 1.25 : width * 0.7)) ** 2)); }
		return Math.min(p.high - crater, p.high - Math.abs(d) * p.steep) + (patch(x / 5, p.x, seed) - 0.5) * 5;
	};
	for (let x = 0; x < FAR.w; x++) {
		const shore = floor * clamp(Math.min(x, FAR.w - 1 - x) / 60) * (0.7 + patch(x / 20, 3, seed) * 0.5);
		// Lower ones stand in front, so the last to reach this height wins.
		for (const p of peaks) {
			const high = Math.round(reach(p, x));
			for (let up = 0; up < high; up++) {
				const down = p.high - up;
				const ridge = p.x + (round ? Math.sin(down * 0.075 + p.x) * down * 0.34 : (patch(down / 7, p.x, seed) - 0.42) * (6 + down * 0.55) + down * 0.08);
				const sunny = x < ridge;
				const spur = round ? 0 : patch((x + (sunny ? down : -down) * 0.7) / 9, down / 17, seed + 2);
				let ink = sunny ? (spur > 0.62 ? body! : lit!) : spur > 0.64 ? body! : shade!;
				if (snow && down < snow * (0.75 + patch(x / 4, p.x, seed + 5) * 0.8)) ink = sunny ? col("rambutan-50") : col("blueberry-200");
				if (up < 12 && bayer(x, up) > up / 12) ink = haze!;
				dot(g, x, FAR.h - 1 - up, ink);
			}
			if (glow && crater && Math.abs(x - p.x) < crater / p.steep && high > 20) dot(g, x, FAR.h - high, glow, 1, 2);
		}
		for (let up = 0; up < shore; up++) dot(g, x, FAR.h - 1 - up, up > shore - 2 ? lit! : haze!);
	}
	return c;
}
