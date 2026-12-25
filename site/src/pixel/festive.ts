/** What the year hangs on things: lights, flags, lanterns, pumpkins, presents and hats. All of it is from Longidude's holidays. */
import type { Holiday } from "./calendar.ts";
import { clamp, col, type Ctx, dot, hash, sheet } from "./ink.ts";
import { bruhGeometry } from "./logo.ts";

/** A light on a place's own sheet. The scene lights it, so that it can twinkle. `n` is its turn. */
export interface Bulb { x: number; y: number; n: number; ink: string; /** Only its glow, for something that's drawn already. */ bare: boolean }
let hanging: { g: Ctx; bulbs: Bulb[] } | null = null;
/** Draws a place and gives back the lights on it. */
export function strung(g: Ctx, paint: () => void): Bulb[] {
	const before = hanging;
	const mine = { g, bulbs: [] as Bulb[] };
	hanging = mine;
	try { paint(); } finally { hanging = before; }
	return mine.bulbs;
}
export function bulb(g: Ctx, x: number, y: number, n: number, ink: string, bare = false): void {
	// A crown can be wider than the sheet it's on, which cuts it off, and its lights go with it.
	if (hanging?.g === g && x >= 1 && x < g.canvas.width - 2) hanging.bulbs.push({ x: Math.round(x), y: Math.round(y), n, ink, bare });
}

export type Spot = readonly [number, number];
/** A wire hung from one spot to another, with a light every `gap` pixels. */
export function wire(g: Ctx, [x0, y0]: Spot, [x1, y1]: Spot, sag: number, inks: readonly string[], gap = 7, from = 0): void {
	const long = Math.hypot(x1 - x0, y1 - y0);
	const many = Math.max(1, Math.round(long / gap));
	const at = (t: number): Spot => [x0 + (x1 - x0) * t, y0 + (y1 - y0) * t + Math.sin(t * Math.PI) * sag];
	for (let i = 0; i <= long; i++) dot(g, ...at(i / long), col("pandan-950"));
	for (let i = 0; i <= many; i++) { const [x, y] = at(i / many); bulb(g, x, y + 1, i + from, inks[(i + from) % inks.length]!); }
}
/** Little flags on a string from one spot to another. */
export function pennants(g: Ctx, [x0, y0]: Spot, [x1, y1]: Spot, sag: number, inks: readonly string[], from = 0): void {
	const long = Math.hypot(x1 - x0, y1 - y0);
	const at = (t: number): Spot => [x0 + (x1 - x0) * t, y0 + (y1 - y0) * t + Math.sin(t * Math.PI) * sag];
	const many = Math.max(1, Math.floor(long / 7));
	for (let i = 0; i < many; i++) {
		const [x, y] = at((i + 0.5) / many);
		const ink = inks[(i + from) % inks.length]!;
		for (const [dy, half] of [2, 2, 1, 1, 0].entries()) { dot(g, x - half, y + 1 + dy, col(`${ink}-${dy ? 500 : 300}`), half * 2 + 1, 1); if (half) dot(g, x + half, y + 1 + dy, col(`${ink}-700`)); }
	}
	for (let i = 0; i <= long; i++) dot(g, ...at(i / long), col("longan-950"));
}
/** Wires across the crown of a tree, each as wide as the crown is there. */
export function swags(g: Ctx, crown: readonly (readonly [number, number, number])[], seed: number, scale: number, inks: readonly string[]): void {
	const [top, foot] = [Math.min(...crown.map(([, y, r]) => y - r)), Math.max(...crown.map(([, y, r]) => y + r))];
	const many = foot - top > 44 ? 3 : 2;
	for (let i = 0; i < many; i++) {
		const y = top + (foot - top) * ((i + 0.62) / (many + 0.35));
		const across = crown.filter(([, by, r]) => Math.abs(by - y) < r * 0.9).map(([x, by, r]) => { const half = Math.sqrt(r * r - (by - y) ** 2); return [x - half, x + half] as const; });
		if (!across.length) continue;
		const [a, b] = [Math.min(...across.map(([left]) => left)) + 3, Math.max(...across.map(([, right]) => right)) - 3];
		const tilt = (i % 2 ? 1 : -1) * 3 * scale;
		if (b - a >= 12) wire(g, [a, y - tilt], [b, y + tilt], 5 * scale, inks, 8, i * 2 + seed);
	}
}
/** The top of a tree. `y` is the row under it. */
export function star(g: Ctx, x: number, y: number, big = false): void {
	const rows: readonly (readonly [wide: number, legs?: number])[] = big ? [[1], [1], [3], [3], [13], [11], [9], [7], [7], [9], [3, 4], [2, 5]] : [[1], [1], [7], [5], [3], [5], [1, 2]];
	const tall = rows.length;
	for (const [dy, [w, legs]] of rows.entries()) { const half = legs ?? w >> 1; dot(g, x - half - 1, y - tall + dy, col("persimmon-700"), half * 2 + 3, 1); dot(g, x - half, y - tall + dy - 1, col("persimmon-700"), half * 2 + 1, 1); }
	for (const [dy, [w, legs]] of rows.entries()) {
		const row = (from: number, wide: number) => dot(g, x + from, y - tall + dy, col(dy < tall / 2 ? "durian-300" : "durian-500"), wide, 1);
		if (legs) { row(-legs, w); row(legs - w + 1, w); } else row(-(w >> 1), w);
	}
	dot(g, x, y - tall + (big ? 4 : 2), col("rambutan-50"), 1, big ? 4 : 2);
	bulb(g, x, y - (tall >> 1), 0, "durian", true);
}
export function bow(g: Ctx, x: number, y: number, wood = "lychee", s = 1): void {
	const d = (dx: number, dy: number, step: number, w: number, h: number) => dot(g, x + dx * s, y + dy * s, col(`${wood}-${step}`), w * s, h * s);
	d(-4, -1, 600, 3, 4); d(2, -1, 700, 3, 4); d(-4, -1, 400, 2, 1); d(2, -1, 500, 2, 1);
	d(-1, 0, 400, 3, 3); d(-3, 3, 600, 2, 3); d(2, 3, 700, 2, 3);
}
/** Greenery in loops along a rail, with a bow where each begins. */
export function garland(g: Ctx, x: number, y: number, long: number, loop: number, bows = true): void {
	for (let i = 0; i <= long; i++) {
		const sag = Math.sin(((i % loop) / loop) * Math.PI) * 4;
		dot(g, x + i, y + sag, col(i % 3 ? "pandan-600" : "pandan-500"));
		dot(g, x + i, y + sag + 1, col(i % 4 === 1 ? "pandan-900" : "pandan-700"), 1, 2);
		if (i % 5 === 3) dot(g, x + i, y + sag + 1, col("lychee-500"));
	}
	if (bows) for (let i = 0; i <= long; i += loop) bow(g, x + i, y);
}
/** A present, `x` from its left side. */
export function gift(g: Ctx, x: number, base: number, w: number, h: number, [paper, ribbon]: readonly [string, string]): void {
	const [left, top] = [Math.round(x), Math.round(base - h)];
	dot(g, left, top, col("longan-950"), w, h);
	dot(g, left + 1, top + 1, col(`${paper}-500`), w - 2, h - 2);
	dot(g, left + w - 3, top + 1, col(`${paper}-700`), 2, h - 2);
	dot(g, left + 1, top + 1, col(`${paper}-300`), w - 2, 1);
	dot(g, left + 1, top + 3, col(`${paper}-700`), w - 2, 1);
	const m = left + (w >> 1) - 1;
	dot(g, m, top + 1, col(`${ribbon}-300`), 2, h - 2); dot(g, m + 1, top + 1, col(`${ribbon}-500`), 1, h - 2);
	dot(g, m - 3, top - 3, col(`${ribbon}-400`), 3, 3); dot(g, m + 2, top - 3, col(`${ribbon}-500`), 3, 3);
	dot(g, m - 2, top - 2, col(`${ribbon}-700`)); dot(g, m + 3, top - 2, col(`${ribbon}-700`));
	dot(g, m, top - 2, col(`${ribbon}-300`), 2, 2);
}
/** The logo's face, cut into something round. `x` and `y` are its middle and `r` how big it is. */
export function bruhFace(g: Ctx, x: number, y: number, r: number, ink: string, lips = ink, thick = Math.max(1, Math.round(r * 0.1)), turn: "left" | "original" | "right" = "original"): void {
	const { base: disc, faces } = bruhGeometry;
	const k = r / disc.r;
	const cut = (at: { x: number; y: number }, wide: number, c: string) => dot(g, x + (at.x - disc.cx) * k - wide / 2, y + (at.y - disc.cy) * k, col(c), Math.round(wide), thick);
	cut(faces[turn].leftEye, r * 0.42, ink);
	cut(faces[turn].rightEye, r * 0.42, ink);
	cut(faces[turn].mouth, r * 0.72, lips);
}
/** Rows of a drawing, each letter of them an ink. A dot is nothing. */
export function pixels(g: Ctx, x: number, y: number, rows: readonly string[], inks: Record<string, string>): void {
	for (const [dy, row] of rows.entries()) for (let i = 0; i < row.length; i++) { const ink = inks[row[i]!]; if (ink) dot(g, x + i, y + dy, col(ink)); }
}
/** A heart, by its middle. `r` is how far it reaches to either side. */
export function heart(g: Ctx, x: number, y: number, r: number, wood = "lychee"): void {
	const small = r <= 2 ? ["##.##", "#####", "#####", ".###.", "..#.."] : r === 3 ? [".##.##.", "#######", "#######", ".#####.", "..###..", "...#..."] : null;
	const put = (dx: number, dy: number, light: number, rim: boolean) => dot(g, x + dx, y + dy, col(`${wood}-${rim ? 800 : light > 0.62 ? 300 : light > -0.8 ? 500 : 600}`));
	if (small) {
		for (const [dy, row] of small.entries()) for (let i = 0; i < row.length; i++) if (row[i] === "#") put(i - r, dy - 2, dy === 1 && i === 1 ? 1 : i > row.length * 0.6 ? -1 : 0, false);
		return;
	}
	const inside = (dx: number, dy: number) => { const [u, v] = [(dx / r) * 1.14, 0.22 - (dy / r) * 1.12]; const a = u * u + v * v - 1; return a * a * a - u * u * v * v * v <= 0; };
	for (let dy = -r - 1; dy <= r + 2; dy++) for (let dx = -r - 1; dx <= r + 1; dx++) if (inside(dx, dy)) put(dx, dy, -(dx + dy) / r + (Math.hypot(dx / r + 0.45, dy / r + 0.42) < 0.2 ? 0.7 : 0), !inside(dx + 1, dy) || !inside(dx, dy + 1));
}
/** Small things hung along a string from one spot to another. */
export function strand(g: Ctx, [x0, y0]: Spot, [x1, y1]: Spot, sag: number, gap: number, hang: (x: number, y: number, n: number) => void, from = 0): void {
	const long = Math.hypot(x1 - x0, y1 - y0);
	const at = (t: number): Spot => [x0 + (x1 - x0) * t, y0 + (y1 - y0) * t + Math.sin(t * Math.PI) * sag];
	for (let i = 0; i <= long; i++) dot(g, ...at(i / long), col("longan-950"));
	const many = Math.max(1, Math.round(long / gap));
	for (let i = 0; i < many; i++) { const [x, y] = at((i + 0.5) / many); hang(Math.round(x), Math.round(y) + 1, i + from); }
}
/** Spots to hang things from under the leaves of a tree, each at least `gap` from the next. */
export function under(crown: readonly (readonly [number, number, number])[], gap: number): Spot[] {
	const spots: Spot[] = [];
	for (const [x, y, r] of crown.toSorted((a, b) => b[1] - a[1])) if (!spots.some(([a, b]) => Math.hypot(a - x, b - y - r * 0.6) < gap)) spots.push([Math.round(x), Math.round(y + r * 0.6)]);
	return spots;
}
/** Things going slowly up the sky, smaller the higher they are. `near` is 1 at the bottom and 0 at the top. */
export function rising(sky: { w: number; head: number; horizon: number; clock: number; still: boolean }, apart: number, draw: (x: number, y: number, near: number, n: number) => void): void {
	const { w, head, horizon, clock, still } = sky;
	const top = Math.max(6, Math.min(head + 12, horizon - 90));
	const many = Math.max(4, Math.round(w / apart));
	for (let i = 0; i < many; i++) {
		const all = (still ? 0 : clock) / (30 + hash(i, 2) * 16) + hash(i, 9) + i / many;
		const [turn, t] = [Math.floor(all), all % 1];
		draw(Math.round(w * ((i + 0.1 + hash(i, turn + 3) * 0.8) / many) + Math.sin(t * 9 + i) * 4), Math.round(horizon - (horizon - top) * t), 1 - t, i);
	}
}
/** A tangerine with a leaf on it, standing on `base`. */
export function tangerine(g: Ctx, x: number, base: number, r: number): void {
	const ry = Math.max(2, Math.round(r * 0.86));
	const y = base - ry;
	for (let dy = -ry; dy <= ry; dy++) for (let dx = -r; dx <= r; dx++) {
		const d = Math.hypot(dx / (r + 0.3), dy / (ry + 0.3));
		if (d > 1) continue;
		const light = -(dx + dy * 1.2) / r;
		const pore = r > 6 && hash((dx + 30) >> 1, (dy + 30) >> 1) > 0.9;
		dot(g, x + dx, y + dy, col(`persimmon-${d > 0.84 && dx + dy > 0 ? 800 : light > 0.7 ? 300 : light > -0.2 ? (pore ? 500 : 400) : light > -0.9 ? 500 : 600}`));
	}
	const s = Math.max(1, Math.round(r / 5));
	dot(g, x - (s >> 1), y - ry - s * 2, col("persimmon-900"), s, s * 2 + 1);
	const long = Math.max(3, Math.round(r * 0.9));
	for (let i = 0; i < long; i++) { const half = Math.sin(((i + 0.6) / long) * Math.PI) * Math.max(1, r * 0.22); for (let d = -Math.round(half); d <= half; d++) dot(g, x + s + i, y - ry - s * 1.5 - i * 0.35 + d, col(d < 0 ? "pandan-400" : d === 0 && r > 5 ? "pandan-600" : "pandan-700")); }
}
/** A knitted scarf round something `half` wide either side of `x`, with one end hanging down. */
export function scarf(g: Ctx, x: number, y: number, half: number, wood = "lychee"): void {
	const deep = Math.max(4, Math.round(half * 0.3));
	const stripe = Math.max(3, Math.round(half * 0.2));
	const knit = (px: number, py: number, run: number, light: number) => {
		const shade = light > 0.75 ? 0 : light > 0.35 ? 1 : light > 0.1 ? 2 : 3;
		dot(g, px, py, col(Math.floor((run + 900) / stripe) % 3 ? [`${wood}-400`, `${wood}-500`, `${wood}-600`, `${wood}-800`][shade]! : ["rambutan-50", "rambutan-100", "rambutan-200", "rambutan-400"][shade]!));
	};
	const [end, wide, long] = [x + half * 0.42, Math.max(4, Math.round(half * 0.34)), half * 1.05];
	for (let d = 0; d < long; d++) for (let i = 0; i < wide; i++) knit(end + i + d * 0.06, y + d, d, i === 0 ? 0.9 : i > wide - 2 ? 0.05 : 0.5);
	for (let i = 0; i < wide; i += 2) dot(g, end + i + half * 0.06, y + long, col(`${wood}-500`), 1, Math.max(2, Math.round(half * 0.09)));
	const reach = half + 1;
	for (let dx = -reach; dx <= reach; dx++) {
		const u = dx / reach;
		const drop = Math.round(Math.sqrt(1 - u * u * 0.96) * half * 0.16);
		for (let d = 0; d < deep; d++) knit(x + dx, y - deep + drop + d, dx + d * 0.7, d === 0 ? 0.9 : d > deep - 2 || u > 0.93 ? 0.05 : clamp(0.62 - u * 0.4));
	}
}
/** A Bruh rolled out of snow, with the logo's own face and a scarf. It gives back the row its head begins on, for a hat. */
export function snowBruh(g: Ctx, x: number, base: number, r: number, wood: string): number {
	const ball = (y: number, half: number) => {
		for (let dy = -half; dy <= half; dy++) for (let dx = -half; dx <= half; dx++) {
			const d = Math.hypot(dx + 0.5, dy + 0.5) / half;
			if (d > 1) continue;
			const light = 0.55 - (dx / half) * 0.35 - (dy / half) * 0.45;
			dot(g, x + dx, y + dy, col(d > 0.93 && dx + dy > 0 ? "blueberry-400" : light > 0.35 ? "rambutan-50" : light > 0.08 ? "blueberry-100" : light > -0.12 ? "blueberry-200" : "blueberry-300"));
		}
	};
	const low = Math.round(r * 1.25);
	ball(base - low + 3, low);
	const cy = base - low * 2 + 6 - Math.round(r * 0.7);
	for (const side of [-1, 1]) for (let i = 0; i < r * 1.1; i++) dot(g, x + side * (low * 0.8 + i), base - low * 1.2 - i * 0.7, col("persimmon-900"), 2, 1);
	ball(cy, r);
	bruhFace(g, x, cy, r, "longan-950", "persimmon-500");
	scarf(g, x, cy + r + 1, Math.round(r * 0.8), wood);
	for (const i of [0, 1]) dot(g, x - 1, base - low + 4 + i * 6, col("longan-950"), 2, 2);
	return cy - r;
}
/** A red lantern on a string that ends at `x`, `y`. `r` is how far it reaches to either side. */
export function lamp(g: Ctx, x: number, y: number, r: number, n = 0, string = 1): void {
	const ry = Math.max(2, Math.round(r * 0.82));
	const cap = Math.max(1, Math.round(r * 0.5));
	const [top, cy] = [y + string, y + string + 1 + ry];
	dot(g, x, y, col("longan-950"), 1, string + 1);
	for (let dy = -ry; dy <= ry; dy++) {
		const half = Math.round(r * Math.sqrt(1 - (dy / (ry + 0.7)) ** 2));
		for (let dx = -half; dx <= half; dx++) {
			const u = dx / r;
			// Its ribs, and the flame behind the paper.
			const rib = r > 3 && (Math.abs(Math.abs(dx) - Math.round(half * 0.45)) < 0.5);
			const lit = r > 2 && Math.hypot(u * 1.9, (dy - ry * 0.2) / ry) < 0.55;
			dot(g, x + dx, cy + dy, col(dx === half || dy === ry ? "lychee-800" : lit ? (r > 5 ? (rib ? "persimmon-400" : "durian-300") : "persimmon-400") : rib ? "lychee-700" : u < -0.5 ? "lychee-400" : u > 0.5 ? "lychee-600" : "lychee-500"));
		}
	}
	const band = Math.max(1, Math.round(r * 0.2));
	dot(g, x - cap, top, col("durian-300"), cap * 2 + 1, band); dot(g, x - cap, cy + ry, col("durian-500"), cap * 2 + 1, band);
	const long = Math.max(2, Math.round(r * 0.9));
	dot(g, x, cy + ry + band, col("durian-500"), 1, long); if (r > 3) { dot(g, x - 1, cy + ry + band + 1, col("lychee-500"), 1, long); dot(g, x + 1, cy + ry + band + 1, col("lychee-600"), 1, long); }
	// Every other one is lit from inside, or a string of them would be one bright blur.
	if (n % 2 === 0) bulb(g, x, cy, n, "lychee", true);
}
/** A pumpkin with a light in it and the logo's face cut out of it. `r` is how far it reaches to either side. */
export function jack(g: Ctx, x: number, base: number, r: number, n = 0): void {
	const ry = Math.round(r * 0.84);
	const y = base - ry;
	for (let dy = -ry; dy <= ry; dy++) for (let dx = -r; dx <= r; dx++) {
		const d = Math.hypot(dx / (r + 0.3), dy / (ry + 0.3));
		if (d > 1) continue;
		// Its ribs are narrower toward the sides.
		const u = Math.asin(clamp(dx / (r + 0.3) / Math.sqrt(Math.max(0.04, 1 - (dy / (ry + 1)) ** 2)), -1, 1)) / Math.PI;
		const rib = r > 3 && Math.abs(((u * (r > 8 ? 7 : 5) + 9.5) % 1) - 0.5) > 0.4;
		const light = -(dx + dy * 0.9) / r;
		dot(g, x + dx, y + dy, col(`persimmon-${d > 0.88 && dx + dy > 0 ? 800 : rib ? 700 : light > 0.65 ? 300 : light > -0.25 ? 400 : light > -0.85 ? 500 : 600}`));
	}
	const s = Math.max(1, Math.round(r / 5));
	dot(g, x - s, y - ry - s * 2, col("pandan-800"), s * 2, s * 2 + 1); dot(g, x - s, y - ry - s * 2, col("pandan-600"), s, s * 2); dot(g, x, y - ry - s * 3, col("pandan-700"), s * 2, s);
	const thick = Math.max(1, Math.round(r * 0.19));
	if (r > 6) bruhFace(g, x, y - 1, r * 0.96, "persimmon-900", "persimmon-900", thick + 1);
	bruhFace(g, x, y, r * 0.96, "durian-200", "durian-200", thick);
	bulb(g, x, y, n, "persimmon", true);
}
/** A ghost with the logo's face. `y` is the middle of its head. */
export function ghost(k: Ctx, x: number, y: number, r: number, clock: number, n = 0): void {
	const long = Math.round(r * 1.7);
	for (let dy = -r; dy <= long; dy++) {
		const half = dy < 0 ? Math.round(r * Math.sqrt(1 - (dy / (r + 0.4)) ** 2)) : Math.round(r + dy * 0.08);
		const lean = Math.round(Math.sin(clock * 1.8 + n + dy * 0.14) * (Math.max(0, dy) / long) * 2);
		for (let dx = -half; dx <= half; dx++) {
			// Its hem is in points that ripple.
			if (dy > long - 4 && Math.sin((dx + clock * 5 + n * 3) * (7 / r)) * 2 + 2 < dy - long + 3.4) continue;
			const u = dx / r;
			dot(k, x + dx + lean, y + dy, col(dx === half || (dy > long - 3 && u > 0) ? "blueberry-300" : u > 0.45 ? "blueberry-200" : u > 0.1 && dy > r * 0.4 ? "blueberry-100" : "rambutan-50"));
		}
	}
	for (const side of [-1, 1]) { const up = Math.round(Math.sin(clock * 2.4 + n + side) * 1.5); dot(k, x + side * (r + 1) - 1, y + r * 0.55 - up, col(side < 0 ? "rambutan-50" : "blueberry-200"), 3, 4); }
	bruhFace(k, x, y, r, "longan-950", "longan-950", Math.max(1, Math.round(r * 0.18)));
}
/** A bat, with its wings up or down. */
export function bat(g: Ctx, x: number, y: number, up: boolean, ink: string, big = false): void {
	const rows = big
		? up ? ["#...........#", "##..#...#..##", "###.#####.###", "#############", ".#.#######.#.", "....#####....", "......#......"] : ["....#...#....", "....#####....", "..#########..", ".###########.", "####.###.####", "##....#....##", "#...........#"]
		: up ? ["#.....#", "##.#.##", ".#####.", "...#..."] : ["..#.#..", ".#####.", "##.#.##", "#.....#"];
	pixels(g, Math.round(x - rows[0]!.length / 2), Math.round(y), rows, { "#": ink });
}
/** One firework, `t` seconds after it was lit: up, out, and down. */
export function firework(g: Ctx, x: number, y: number, from: number, r: number, n: number, t: number, [skin, core]: readonly [string, string], dark: boolean): void {
	const RISE = 0.9;
	// By day the pale steps would be lost in the sky.
	const [hot, warm, cool, dim] = dark ? [100, 300, 500, 700] : [400, 500, 600, 700];
	if (t < RISE) {
		const up = 1 - (1 - t / RISE) ** 2;
		for (let i = 0; i < 9; i++) dot(g, x + Math.round(Math.sin((up * 9 - i) * 0.8)), from + (y - from) * up + i * 2, col(i < 2 ? "durian-100" : i < 5 ? "durian-400" : "persimmon-600"), 1, 2);
		return;
	}
	const age = (t - RISE) / 1.7;
	if (age > 1) return;
	const out = 1 - (1 - Math.min(1, age * 1.35)) ** 3;
	const willow = n % 3 === 1;
	const rays = willow ? 16 : 22;
	const spark = (a: number, far: number, ink: string, tail: number) => {
		for (let i = 0; i < tail; i++) {
			const d = far * out - i * (willow ? 2.6 : 2.2);
			if (d < 1) break;
			// It breaks up as it goes out, from its tail to its tip.
			if (age > 0.55 && hash(Math.round(a * 50) + i, n) < (age - 0.55) * 2 + i * 0.05) continue;
			const step = i === 0 ? (age < 0.45 ? hot : warm) : i < tail * 0.45 ? warm! : age > 0.6 ? dim! : cool!;
			dot(g, x + Math.cos(a) * d, y + Math.sin(a) * d * 0.94 + age * age * (willow ? 24 : 9) * (d / r), col(`${ink}-${step}`), i < 3 ? 2 : 1, i < 3 ? 2 : 1);
		}
	};
	for (let i = 0; i < rays; i++) spark((i / rays) * Math.PI * 2 + n, r * (0.9 + hash(i, n) * 0.16), willow && dark ? "durian" : skin, willow ? 9 : 6);
	if (!willow) for (let i = 0; i < 10; i++) spark((i / 10) * Math.PI * 2 + n * 1.7, r * 0.52, core, 4);
	if (age < 0.16) for (let dy = -3; dy <= 3; dy++) for (let dx = -3; dx <= 3; dx++) if (Math.hypot(dx, dy) < 3.4 - age * 14) dot(g, x + dx, y + dy, col("durian-50"));
}
/* ---------------------------------------------------------------- hats of any size, and the year in gold foil */
/** A hat `w` wide at the brim, which sits on row `base` and flops over to the left. */
export function santa(g: Ctx, x: number, base: number, w: number): void {
	const brim = Math.max(3, Math.round(w * 0.2));
	// There's only so much sheet over a tall head, so its hat is a squatter one.
	const tall = Math.min(Math.round(w * 0.92), Math.round((base - brim - w * 0.12 - 5) / 0.97));
	const spine = (t: number): [number, number] => [x - w * 0.5 * Math.max(0, t - 0.25) ** 1.5 * 1.35, base - brim - tall * Math.sin(t * Math.PI * 0.62)];
	for (let i = 0; i <= tall * 3; i++) {
		const t = i / (tall * 3);
		const [cx, cy] = spine(t);
		const half = Math.max(1, w * 0.44 * (1 - t) ** 0.72);
		for (let dx = -half; dx < half; dx++) {
			const u = dx / half;
			const fold = Math.abs(u - 0.18 + t * 0.5) < 0.1 && w > 18;
			dot(g, cx + dx, cy, col(u < -0.72 ? "lychee-400" : fold ? "lychee-700" : u < 0.35 ? "lychee-500" : u < 0.78 ? "lychee-600" : "lychee-800"), 1, 2);
		}
	}
	const puff = (px: number, py: number, rx: number, ry: number) => {
		for (let dy = -ry; dy <= ry; dy++) for (let dx = -rx; dx <= rx; dx++) {
			if ((dx / rx) ** 2 + (dy / ry) ** 2 + (w > 18 ? (hash((dx + 90) >> 1, (dy + 90) >> 1) - 0.5) * 0.24 : 0) > 1.05) continue;
			const light = -dy / ry - (dx / rx) * 0.5;
			dot(g, px + dx, py + dy, col(light > -0.2 ? "rambutan-50" : light > -0.85 ? "rambutan-200" : "rambutan-300"));
		}
	};
	const [ex, ey] = spine(1);
	const pom = Math.max(2, Math.round(w * 0.12));
	puff(Math.round(ex), Math.round(ey) + 1, pom, pom);
	puff(Math.round(x), Math.round(base - brim / 2), Math.round(w / 2), Math.max(2, Math.round(brim / 2)));
}
/** A cone of striped card, `w` wide, with a tuft on top. */
export function partyHat(g: Ctx, x: number, base: number, w: number): void {
	const tall = Math.min(Math.round(w * 1.05), base - 6);
	for (let up = 0; up < tall; up++) {
		const half = Math.max(1, Math.round((w / 2) * (1 - up / tall)));
		for (let dx = -half; dx <= half; dx++) {
			const band = Math.floor((up + dx * 0.55 + 90) / Math.max(3, w * 0.16)) % 2;
			const wood = band ? "dragonfruit" : "blueberry";
			dot(g, x + dx, base - up, col(`${wood}-${dx === half ? 800 : dx > half * 0.35 ? 600 : dx < -half * 0.55 ? 300 : 400}`));
		}
	}
	for (let dx = -Math.round(w / 2); dx <= w / 2; dx++) dot(g, x + dx, base + (Math.abs(dx) > w * 0.36 ? 0 : 1), col(dx % 2 ? "durian-300" : "durian-500"), 1, 2);
	const tuft = Math.max(2, Math.round(w * 0.13));
	for (let i = 0; i < 9; i++) { const a = (i / 9) * Math.PI * 2; for (let d = 0; d <= tuft; d++) dot(g, x + Math.cos(a) * d, base - tall + Math.sin(a) * d, col(d < tuft ? "durian-300" : "durian-100")); }
}
/** A pointed hat for a head `w` wide. Its brim is on row `base`. */
export function pointed(g: Ctx, x: number, base: number, w: number): void {
	const tall = Math.min(Math.round(w * 0.95), base - 6);
	const brim = Math.max(2, Math.round(w * 0.09));
	for (let up = 0; up < tall; up++) {
		const t = up / tall;
		const half = Math.max(1, Math.round(w * 0.36 * (1 - t) ** 0.85));
		const lean = t > 0.6 ? Math.round((t - 0.6) ** 1.4 * w * 0.7) : 0;
		const band = t > 0.06 && t < 0.24;
		for (let dx = -half; dx <= half; dx++) { const u = dx / half; dot(g, x + dx + lean, base - up, col(band ? (u < 0.4 ? "persimmon-500" : "persimmon-700") : u < -0.6 ? "mangosteen-600" : u < 0.3 ? "mangosteen-800" : "mangosteen-900")); }
	}
	const [bw, by, bh] = [Math.max(3, Math.round(w * 0.16)), base - tall * 0.24, Math.max(2, Math.round(tall * 0.18))];
	dot(g, x - (bw >> 1), by, col("durian-300"), bw, bh); if (bw > 4) dot(g, x - (bw >> 1) + 2, by + 2, col("mangosteen-800"), bw - 4, bh - 4);
	const reach = Math.round(w * 0.64);
	for (let dx = -reach; dx <= reach; dx++) for (let d = 0; d < brim; d++) dot(g, x + dx, base + d + (Math.abs(dx) > reach * 0.8 ? 1 : 0), col(d === 0 ? "mangosteen-600" : "mangosteen-900"));
}
const DIGITS: Record<string, string> = { 0: "0E11131519110E", 1: "040C040404040E", 2: "0E11010204081F", 3: "1F02040201110E", 4: "02060A121F0202", 5: "1F101E0101110E", 6: "0608101E11110E", 7: "1F010204080808", 8: "0E11110E11110E", 9: "0E11110F01020C", };
/** A numeral made of gold foil and full of air. */
export function foil(mark: string): HTMLCanvasElement {
	const [art, g] = sheet(15, 20);
	const rows = DIGITS[mark]!;
	const on = (r: number, b: number) => r >= 0 && r < 7 && b >= 0 && b < 5 && (Number.parseInt(rows.slice(r * 2, r * 2 + 2), 16) & (16 >> b)) !== 0;
	const each = (paint: (x: number, y: number, r: number, b: number) => void) => { for (let r = 0; r < 7; r++) for (let b = 0; b < 5; b++) if (on(r, b)) paint(1 + Math.round(b * 2.3), 1 + Math.round(r * 2.35), r, b); };
	each((x, y) => dot(g, x - 1, y - 1, col("persimmon-900"), 6, 6));
	each((x, y) => dot(g, x, y, col("durian-600"), 4, 4));
	each((x, y) => dot(g, x, y, col("durian-400"), 3, 3));
	each((x, y, r, b) => { if (!on(r - 1, b)) dot(g, x, y, col("durian-100"), 2, 1); });
	return art;
}
export type Hat = "santa" | "party" | "tangerine" | "hearts" | "witch";
const HATS: Record<Holiday, Hat> = { christmas: "santa", newyear: "party", lunar: "tangerine", valentine: "hearts", halloween: "witch" };
export const hatFor = (day: Holiday | null): Hat | null => day && HATS[day];
/** Puts a hat on the Bruh. `top` is the row its head begins on. */
export function wear(k: Ctx, hat: Hat, x: number, top: number, sway: number): void {
	const row = (dx: number, dy: number, w: number, ink: string) => dot(k, x + dx, top + dy, col(ink), w, 1);
	if (hat === "santa") {
		for (let i = 0; i < 8; i++) { const w = 11 - i; const lean = Math.round((i / 7) ** 2 * (4 + sway)); row(-6 + i * 0.5 - lean, 1 - i, w, "lychee-600"); row(-6 + i * 0.5 - lean, 1 - i, 2, "lychee-400"); row(-6 + i * 0.5 - lean + w - 1, 1 - i, 1, "lychee-800"); }
		const tip = -5 - Math.round(4 + sway);
		dot(k, x + tip, top - 7, col("rambutan-200"), 4, 4); dot(k, x + tip, top - 7, col("rambutan-50"), 3, 3);
		dot(k, x - 8, top + 1, col("rambutan-200"), 15, 4); dot(k, x - 7, top + 1, col("rambutan-50"), 14, 3);
	} else if (hat === "party") {
		for (let i = 0; i < 12; i++) { const half = Math.round((12 - i) * 0.42); row(-half, 2 - i, half * 2 + 1, Math.floor((i + 1) / 3) % 2 ? "dragonfruit-400" : "blueberry-400"); row(half, 2 - i, 1, "mangosteen-700"); }
		dot(k, x - 1, top - 12, col("durian-300"), 3, 3); dot(k, x - 2, top - 11, col("durian-200"), 5, 1);
	} else if (hat === "tangerine") {
		// It balances, and the leaf nods as it goes.
		const tip = Math.round(sway / 2);
		for (const [dy, half] of [[-8, 2], [-7, 4], [-6, 5], [-5, 5], [-4, 5], [-3, 5], [-2, 4], [-1, 3], [0, 2]] as const) { row(-half, dy, half * 2 + 1, "persimmon-500"); row(half, dy, 1, "persimmon-700"); row(-half, dy, 2, dy < -3 ? "persimmon-300" : "persimmon-400"); }
		row(-2, -6, 1, "durian-200"); row(1, -3, 1, "persimmon-600"); row(-1, -1, 1, "persimmon-600");
		dot(k, x, top - 10, col("persimmon-900"), 1, 3);
		row(1 - tip, -10, 4, "pandan-500"); row(1 - tip, -9, 5, "pandan-700"); row(2 - tip, -11, 2, "pandan-400");
	} else if (hat === "hearts") {
		// A band with two hearts on springs.
		row(-7, 2, 15, "dragonfruit-700"); row(-6, 1, 13, "dragonfruit-500"); row(-4, 0, 9, "dragonfruit-400");
		for (const side of [-1, 1]) {
			const tip = side * 7 - Math.round(sway * (side > 0 ? 0.8 : 1));
			for (let i = 0; i < 6; i++) row(Math.round(side * 4 + ((tip - side * 4) * i) / 5), -i, 1, i % 2 ? "rambutan-300" : "rambutan-600");
			for (const [dy, from, w] of [[-11, -2, 2], [-11, 1, 2], [-10, -3, 7], [-9, -3, 7], [-8, -2, 5], [-7, -1, 3], [-6, 0, 1]] as const) row(tip + from, dy, w, dy < -8 ? "lychee-500" : "lychee-600");
			row(tip - 2, -10, 1, "lychee-200");
		}
	} else {
		for (let i = 0; i < 11; i++) { const half = Math.round((12 - i) * 0.45); const lean = i > 7 ? i - 7 : 0; row(-half + lean, -i, half * 2 + 1, i === 1 || i === 2 ? "persimmon-500" : "mangosteen-900"); if (i > 2) row(-half + lean, -i, 1, "mangosteen-700"); }
		dot(k, x - 11, top + 1, col("mangosteen-950"), 23, 2); dot(k, x - 10, top + 1, col("mangosteen-800"), 20, 1);
	}
}
