/** Two of Longidude's trees: a sea almond for shade, and a lychee with fruit on it. */
import { GRASS, leaves } from "./art.ts";
import { col, type Ctx, dot, hash, sheet } from "./ink.ts";

type Ball = readonly [x: number, y: number, r: number];
type Spot = readonly [x: number, y: number];
interface Shape {
	/** How big it is before it's scaled, and how far up its foot the leaves stop. */
	w: number; h: number;
	balls: readonly Ball[];
	fruit: readonly Spot[];
	/** Limbs from one spot to another, thickest at the first. The first limb is the trunk. */
	limbs: readonly (readonly [...Spot, ...Spot, thick: number])[];
}
const SHAPES = {
	pandan: {
		w: 68, h: 62,
		balls: [[10, 40, 7], [21, 38, 8], [33, 39, 8], [46, 38, 8], [58, 40, 7], [17, 23, 7], [28, 21, 8], [40, 21, 8], [51, 23, 6], [27, 8, 6], [35, 7, 7], [43, 9, 5]],
		fruit: [],
		limbs: [[34, 62, 34, 8, 6], [34, 50, 14, 42, 3], [34, 48, 55, 41, 3], [34, 33, 20, 26, 2], [34, 32, 48, 25, 2]],
	},
	lychee: {
		w: 78, h: 54,
		balls: [[8, 32, 7], [70, 32, 7], [19, 25, 11], [59, 25, 11], [31, 17, 13], [47, 17, 13], [39, 27, 13]],
		fruit: [[7, 33], [21, 32], [38, 34], [55, 32], [69, 33], [28, 15], [49, 17]],
		limbs: [[39, 54, 38, 34, 9], [38, 46, 18, 30, 4], [40, 46, 60, 30, 4]],
	},
} satisfies Record<string, Shape>;
const FRUIT = { ramp: ["lychee-900", "lychee-700", "lychee-600", "lychee-500", "lychee-300"], rows: ["...ss...", "..kkkk..", ".k4543k.", "k454343k", "k543432k", "k434323k", ".k3232k.", "..kkkk.."] };
const BARK = ["persimmon-950", "persimmon-900", "persimmon-700", "persimmon-500"] as const;
const BUNCH = [[0, 0], [-0.62, 0.55], [0.6, 0.5], [-0.05, 1.05]] as const;
let picked: HTMLCanvasElement | null = null;
function berry(): HTMLCanvasElement {
	if (picked) return picked;
	const [art, g] = sheet(8, 8);
	for (const [y, row] of FRUIT.rows.entries()) for (const [i, mark] of [...row].entries()) if (mark !== ".") dot(g, i, y, col(mark === "k" ? "longan-950" : mark === "s" ? "persimmon-900" : FRUIT.ramp[Number(mark) - 1]!));
	return (picked = art);
}
export type Crown = readonly (readonly [x: number, y: number, r: number])[];
/** No two of a kind are quite alike, and half of them face the other way. `dress` hangs things in its leaves, under the fruit. */
export function tree(g: Ctx, x: number, base: number, seed: number, name: keyof typeof SHAPES, scale = 1, ramp = GRASS, ripe = true, dress?: (crown: Crown) => void): void {
	const { w, h, balls, fruit, limbs }: Shape = SHAPES[name];
	const s = (v: number) => Math.round(v * scale);
	const flip = hash(seed, 41) > 0.5;
	const stray = (i: number, k: number) => (hash(i + k * 7, seed + 3) - 0.5) * 4;
	/** From the shape to the ground it stands on. */
	const at = (px: number, py: number): Spot => [x + (flip ? w / 2 - px : px - w / 2) * scale, base - (h - py) * scale];
	for (const [n, [x0, y0, x1, y1, thick]] of limbs.entries()) {
		const [[ax, ay], [bx, by]] = [at(x0, y0), at(x1, y1)];
		const long = Math.ceil(Math.max(Math.abs(bx - ax), Math.abs(by - ay)));
		for (let i = 0; i <= long; i++) {
			const t = i / long;
			// Only the trunk flares into the ground.
			const wide = Math.max(2, Math.round(thick * scale * (1 - t * 0.35) + (n ? 0 : (1 - t) ** 7 * 7 * scale)));
			const bow = Math.sin(t * Math.PI) * (n ? 0 : (hash(seed, 7) - 0.5) * 5 * scale);
			const [px, py] = [Math.round(ax + (bx - ax) * t + bow - wide / 2), Math.round(ay + (by - ay) * t)];
			// A limb that lies over is lit along its top.
			if (n) { dot(g, px, py, col(BARK[2]), wide, 1); dot(g, px, py + 1, col(BARK[0]), wide, 1); continue; }
			for (let k = 0; k < wide; k++) { const u = k / wide; dot(g, px + k, py - 1, col(u < 0.2 ? BARK[3] : u < 0.55 ? ((i + k * 3) % 9 === 0 ? BARK[1] : BARK[2]) : u < 0.82 ? BARK[1] : BARK[0])); }
		}
	}
	const [left, top] = [Math.round(x - (w * scale) / 2) - 4, Math.round(base - h * scale) - 4];
	const grown = balls.map(([bx, by, r], i): [number, number, number] => {
		const [px, py] = at(bx + stray(i, 0) * 0.5, by + stray(i, 1) * 0.5);
		return [px - left, py - top, Math.max(3, (r + stray(i, 2) * 0.4) * scale)];
	});
	g.drawImage(leaves(s(w) + 8, s(h) + 8, grown, ramp, seed), left, top);
	dress?.(grown.map(([bx, by, r]) => [bx + left, by + top, r] as const));
	if (!ripe) return;
	for (const [i, [fx, fy]] of fruit.entries()) {
		const [ox, oy] = at(fx + stray(i, 5), fy + stray(i, 6));
		for (const [n, [dx, dy]] of BUNCH.slice(0, 3 + (i % 2)).entries()) g.drawImage(berry(), Math.round(ox + dx * 8 + (hash(n, seed + i) - 0.5) - 4), Math.round(oy + dy * 6.4));
	}
}
