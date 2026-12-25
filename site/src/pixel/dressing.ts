/** What each holiday does to the scenery, and what each season does to the ground and the air. Any other day nothing is put on. */
import type { Holiday, Season } from "./calendar.ts";
import { bat, firework, foil, garland, ghost, gift, heart, jack, lamp, partyHat, pennants, pointed, rising, santa, snowBruh, type Spot, star, strand, swags, tangerine, under, wire } from "./festive.ts";
import { clamp, col, type Ctx, dot, hash, inks } from "./ink.ts";
import type { Crown } from "./trees.ts";

export interface Air { w: number; h: number; ground: number; clock: number; still: boolean; late: boolean }
export interface Dressing {
	/** Hung from one spot to another: along a ceiling, or round the outside of the house. */
	line(g: Ctx, from: Spot, to: Spot, sag: number, n: number): void;
	fence(g: Ctx, x: number, base: number, long: number): void;
	tree(g: Ctx, crown: Crown, seed: number, scale: number): void;
	/** On the grass, where there's room to the left of the house. */
	yard?(g: Ctx, x: number, base: number): void;
	/** On top of the house. `w` is about how wide. */
	topper(g: Ctx, x: number, base: number, w: number): void;
	/** In the meeting room's corner, on its floor. */
	corner(g: Ctx, x: number, base: number): void;
	/** In the sky, behind the hills. */
	sky?(g: Ctx, air: Air): void;
	/** Out on the grass, moving. */
	roams?(g: Ctx, x: number, base: number, clock: number): void;
	/** What they carry about, 12 wide and 11 tall. */
	load?(g: Ctx, x: number, y: number, n: number): void;
}

const XMAS = ["lychee", "durian", "pandan", "blueberry", "dragonfruit"];
const GOLD = ["durian", "rambutan", "durian", "persimmon"];
const FLAGS = ["dragonfruit", "durian", "blueberry"];
const PINK = ["dragonfruit", "rambutan", "lychee", "dragonfruit"];
const WOODS = ["lychee", "dragonfruit", "lychee"] as const;
const SPOOKY = ["persimmon", "mangosteen", "pandan", "persimmon"];
const PAPERS = [["lychee", "durian"], ["pandan", "lychee"], ["blueberry", "rambutan"], ["mangosteen", "durian"]] as const;

function pine(g: Ctx, x: number, base: number, tall: number): void {
	dot(g, x - 1, base - 4, col("persimmon-900"), 3, 4);
	for (let up = 3; up < tall; up++) {
		const tier = (up - 3) % 7;
		const half = Math.max(0, Math.round((1 - (up - tier * 0.6) / tall) * tall * 0.36));
		for (let dx = -half; dx <= half; dx++) dot(g, x + dx, base - up, col(tier === 0 ? "pandan-950" : dx < -half * 0.3 ? "pandan-500" : dx < half * 0.5 ? "pandan-600" : "pandan-800"));
	}
}
const xmasLoad = (g: Ctx, x: number, y: number, n: number) => gift(g, x, y + 11, 12, 9, PAPERS[Math.abs(n) % 4]!);

export const DRESSINGS: Record<Holiday, Dressing> = {
	christmas: {
		line: (g, from, to, sag, n) => wire(g, from, to, sag, XMAS, 8, n),
		fence: (g, x, base, long) => garland(g, x, base - 9, long - (long % 18), 18),
		tree: (g, crown, seed, scale) => swags(g, crown, seed, scale, XMAS),
		yard(g, x, base) { santa(g, x, snowBruh(g, x, base, 10, "pandan") + 5, 17); for (const [dx, w, h, paper] of [[17, 14, 11, 0], [32, 11, 9, 1], [-31, 13, 10, 2]] as const) gift(g, x + dx, base, w, h, PAPERS[paper]); },
		topper: (g, x, base, w) => santa(g, x, base + 3, w),
		corner(g, x, base) { pine(g, x, base, 36); wire(g, [x - 7, base - 13], [x + 8, base - 10], 3, XMAS, 5); wire(g, [x - 5, base - 23], [x + 5, base - 21], 2, XMAS, 5, 2); star(g, x, base - 35); },
		load: xmasLoad,
	},
	newyear: {
		line: (g, from, to, sag, n) => pennants(g, from, to, sag, FLAGS, n),
		fence: (g, x, base, long) => pennants(g, [x, base - 11], [x + long, base - 11], 0, FLAGS),
		tree: (g, crown, seed, scale) => swags(g, crown, seed, scale, GOLD),
		topper: (g, x, base, w) => partyHat(g, x, base + 2, w * 0.8),
		corner(g, x, base) { for (const [i, dx] of [-6, 6, 0].entries()) { const y = base - 30 - i * 6; for (let d = 0; d < base - y; d++) dot(g, x + (dx * (base - y - d)) / (base - y), y + d, col("rambutan-200")); for (let dy = -6; dy <= 6; dy++) { const half = Math.round(Math.sqrt(1 - (dy / 6.6) ** 2) * 5); dot(g, x + dx - half, y + dy, col(`${FLAGS[i]}-500`), half * 2 + 1, 1); dot(g, x + dx - half, y + dy, col(`${FLAGS[i]}-300`), Math.max(1, half - 1), 1); } } },
		sky(g, { w, h, ground, clock, still, late }) {
			for (let i = 0; i < Math.max(2, Math.round(w / 130)); i++) {
				// Each goes up again a while after it has gone out, somewhere else. On a wide screen they keep to the right of the words.
				const beat = 3.6 + (i % 3) * 0.7;
				const all = still ? 1.75 : clock + i * 1.9;
				const turn = Math.floor(all / beat);
				const n = turn * 7 + i * 3 + 1;
				firework(g, Math.round(w * (w > h ? 0.34 + hash(n, 3) * 0.66 : hash(n, 3))), Math.round(ground * (0.1 + hash(n, 5) * 0.34)), ground - 20, 28 + hash(n, 7) * 18, n, all % beat, ([["dragonfruit", "durian"], ["durian", "pandan"], ["blueberry", "mangosteen"], ["persimmon", "durian"]] as const)[n % 4]!, late);
			}
		},
	},
	lunar: {
		line: (g, from, to, sag, n) => strand(g, from, to, sag, 17, (x, y, i) => lamp(g, x, y - 1, 3, i), n),
		fence: (g, x, base, long) => strand(g, [x, base - 12], [x + long, base - 12], 2, 12, (lx, y, n) => lamp(g, lx, y - 1, 2, n)),
		tree(g, crown, seed, scale) { swags(g, crown, seed, scale, ["durian", "lychee"]); for (const [i, [x, y]] of under(crown, 20).entries()) lamp(g, x, y, scale > 1.2 ? 4 : 3, i, 2); },
		yard(g, x, base) { for (const [dx, up] of [[-13, 0], [0, 0], [13, 0], [-6, 10], [7, 10], [0, 20]] as const) tangerine(g, x + dx, base - up, 7); },
		topper: (g, x, base, w) => tangerine(g, x, base + 2, Math.round(w * 0.36)),
		corner(g, x, base) { dot(g, x - 5, base - 9, col("lychee-700"), 11, 9); dot(g, x - 5, base - 9, col("durian-400"), 11, 2); for (const [dx, dy] of [[0, -15], [-6, -13], [6, -14], [-3, -20], [4, -21]] as const) tangerine(g, x + dx, base + dy + 5, 3); },
		sky(g, { w, ground, clock, still }) {
			rising({ w, head: 0, horizon: ground, clock, still }, 74, (x, y, near) => {
				const r = near > 0.6 ? 5 : near > 0.3 ? 4 : 2;
				for (let dy = 0; dy < r * 2.2; dy++) { const half = Math.round(r * (0.6 + (dy / (r * 2.2)) * 0.5)); dot(g, x - half, y + dy, col(dy > r * 1.4 ? "durian-200" : dy > r * 0.7 ? "persimmon-400" : "persimmon-600"), half * 2 + 1, 1); }
			});
		},
	},
	valentine: {
		line: (g, from, to, sag, n) => strand(g, from, to, sag, 13, (x, y, i) => heart(g, x, y + 2, 3, WOODS[i % 3]), n),
		fence: (g, x, base, long) => strand(g, [x, base - 11], [x + long, base - 11], 2, 10, (hx, y, i) => heart(g, hx, y + 2, 3, WOODS[i % 3])),
		tree(g, crown, seed, scale) { swags(g, crown, seed, scale, PINK); for (const [i, [x, y]] of under(crown, 22).entries()) heart(g, x, y + 3, scale > 1.25 ? 4 : 3, WOODS[(i + seed) % 3]); },
		topper(g, x, base, w) {
			for (const side of [-1, 1]) { for (let i = 0; i < w * 0.42; i++) dot(g, x + side * (w * 0.24 + i * 0.34), base - i, col(i % 2 ? "rambutan-300" : "rambutan-600"), 2, 1); heart(g, x + side * Math.round(w * 0.4), base - Math.round(w * 0.5), Math.round(w * 0.2), "lychee"); }
			dot(g, x - Math.round(w * 0.4), base, col("dragonfruit-500"), Math.round(w * 0.8), 3); dot(g, x - Math.round(w * 0.4), base, col("dragonfruit-300"), Math.round(w * 0.8), 1);
		},
		corner(g, x, base) { dot(g, x - 4, base - 10, col("blueberry-300"), 9, 10); dot(g, x - 4, base - 10, col("blueberry-100"), 2, 10); for (const [i, [dx, dy]] of ([[-6, -18], [0, -23], [6, -19], [-2, -15], [4, -14]] as const).entries()) { dot(g, x + dx / 2, base + dy, col("pandan-700"), 1, -dy - 9); heart(g, x + dx, base + dy, 3, WOODS[i % 3]); } },
		sky(g, { w, ground, clock, still }) { rising({ w, head: 0, horizon: ground, clock, still }, 84, (x, y, near, n) => heart(g, x, y, near > 0.55 ? 5 : near > 0.25 ? 3 : 2, WOODS[n % 3])); },
		load(g, x, y) { dot(g, x, y + 1, col("lychee-900"), 12, 10); dot(g, x + 1, y + 2, col("rambutan-50"), 10, 8); heart(g, x + 6, y + 6, 2, "lychee"); },
	},
	halloween: {
		line: (g, from, to, sag, n) => wire(g, from, to, sag, SPOOKY, 8, n),
		fence(g, x, base, long) { for (let i = 0; i <= long; i += 27) jack(g, x + i + 1, base - 10, 5, i); },
		tree(g, crown, seed, scale) { swags(g, crown, seed, scale, SPOOKY); for (const [i, [x, y]] of under(crown, 25).entries()) if (i % 2) jack(g, x, y + 9, 4, i); else bat(g, x, y + 2, false, "mangosteen-950"); },
		yard(g, x, base) { jack(g, x - 13, base, 11, 1); jack(g, x + 9, base + 2, 8, 2); jack(g, x + 24, base + 1, 6, 4); },
		topper: (g, x, base, w) => pointed(g, x, base - 1, w * 0.9),
		corner(g, x, base) { jack(g, x - 3, base, 9, 0); jack(g, x + 9, base, 5, 2); },
		sky(g, { w, ground, clock, still, late }) {
			for (let i = 0; i < Math.max(5, Math.round(w / 60)); i++) {
				const all = ((still ? 0 : clock) * (16 + hash(i, 4) * 16)) / (w + 40) + hash(i, 6);
				const [turn, t] = [Math.floor(all), all % 1];
				bat(g, (i % 2 ? t : 1 - t) * (w + 40) - 20, ground * (0.08 + 0.6 * hash(i, turn + 8)) + Math.sin(t * 22 + i) * 7, Math.sin(still ? i : clock * 11 + i * 2) > 0, late ? "mangosteen-500" : "mangosteen-900", i % 3 === 0);
			}
		},
		roams(g, x, base, clock) { ghost(g, Math.round(x + Math.sin(clock * 0.5) * 12), Math.round(base - 44 + Math.sin(clock * 1.3) * 3), 8, clock); },
		load(g, x, y) { jack(g, x + 6, y + 11, 5); },
	},
};
/** The year that's coming, or that has just come, a gold balloon to a numeral. */
export function numerals(g: Ctx, year: number, x: number, y: number, tie: Spot, clock: number): void {
	for (const [i, mark] of [...`${year}`].entries()) {
		const [dx, dy] = [Math.round(x + i * 15 + Math.sin(clock * 0.8 + i) * 1.2), Math.round(y + (i % 2) * 4 + Math.sin(clock * 1.2 + i * 1.4) * 1.5)];
		const long = tie[1] - dy - 17;
		for (let j = 0; j < long; j++) dot(g, dx + 7 + Math.sin((j / long) * Math.PI) * 2 + ((tie[0] - dx - 7) * j) / long, dy + 18 + j, col("rambutan-200"));
		g.drawImage((numeral[mark] ??= foil(mark)), dx, dy);
	}
}
const numeral: Record<string, HTMLCanvasElement> = {};
/** The lights hung on something, each on or off for itself. After dark they color the air next to them. */
export function twinkle(g: Ctx, lights: readonly { x: number; y: number; n: number; ink: string; bare: boolean }[], x: number, y: number, clock: number, still: boolean, late: boolean): void {
	for (const b of lights) {
		const on = still || hash(b.n * 3 + b.x, Math.floor(clock * 1.4 + hash(b.n, b.x))) > 0.24;
		if (b.bare) continue;
		if (late && on) { dot(g, x + b.x - 1, y + b.y, col(`${b.ink}-600`), 4, 2); dot(g, x + b.x, y + b.y - 1, col(`${b.ink}-600`), 2, 4); }
		dot(g, x + b.x, y + b.y, col(`${b.ink}-${on ? 300 : 700}`), 2, 2);
	}
}

/* ---------------------------------------------------------------- the seasons */
export interface Ground { /** The top two rows, then the turf under them, then what's below. */ tips: string[]; turf: string[]; deep: string[]; far: string[]; flowers: number }
const GREEN = { tips: ["pandan-300", "pandan-500"], turf: ["pandan-400", "pandan-500"], deep: ["pandan-600", "pandan-700", "pandan-800"], far: ["pandan-300", "pandan-400+blueberry-400", "pandan-600+blueberry-500", "pandan-200+blueberry-200"], flowers: 0.965 };
export const GROUNDS: Record<Season, Ground> = {
	spring: { ...GREEN, flowers: 0.9 },
	summer: GREEN,
	autumn: { ...GREEN, tips: ["durian-400", "pandan-500"], turf: ["pandan-500", "pandan-600"], far: ["persimmon-300", "persimmon-500+durian-500", "lychee-600+persimmon-700", "durian-300"], flowers: 2 },
	winter: { tips: ["rambutan-50", "rambutan-50"], turf: ["rambutan-50", "blueberry-50"], deep: ["blueberry-50+blueberry-100", "blueberry-100", "blueberry-200"], far: ["rambutan-50", "blueberry-100", "blueberry-200+blueberry-300", "blueberry-100"], flowers: 2 },
};
const BLOSSOM = inks("mangosteen-800+dragonfruit-900", "dragonfruit-700", "dragonfruit-600+dragonfruit-500", "dragonfruit-400", "dragonfruit-300", "dragonfruit-200", "dragonfruit-50");
const RED = inks("lychee-950", "lychee-800", "lychee-700", "lychee-600", "persimmon-600", "persimmon-500", "persimmon-300");
const AMBER = inks("persimmon-900", "persimmon-700", "persimmon-600", "durian-600", "durian-500", "durian-400", "durian-200");
const FROST = inks("pandan-950", "pandan-900", "pandan-800", "pandan-700", "blueberry-200", "blueberry-50", "rambutan-50");
const LEAF = inks("pandan-900", "pandan-800", "pandan-700", "pandan-600", "pandan-500", "pandan-400", "pandan-300");
export const leavesIn = (season: Season, n: number): string[] => (season === "spring" ? BLOSSOM : season === "winter" ? FROST : season === "autumn" ? (n % 2 ? AMBER : RED) : LEAF);

const FALLS: Record<Season, { many: number; fall: number; wind: number; inks: string[]; wide: number } | null> = {
	spring: { many: 26, fall: 15, wind: 18, inks: inks("dragonfruit-200", "dragonfruit-300", "dragonfruit-100", "dragonfruit-400"), wide: 2 },
	summer: null,
	autumn: { many: 24, fall: 19, wind: 24, inks: inks("lychee-500", "persimmon-500", "persimmon-400", "durian-400"), wide: 2 },
	winter: { many: 150, fall: 17, wind: 5, inks: inks("rambutan-50", "rambutan-50", "blueberry-50"), wide: 1 },
};
/** Snow, petals or leaves, whichever comes down at this time of year. */
export function falling(g: Ctx, season: Season, { w, ground, clock, still }: Air, x0 = 0): void {
	const kind = FALLS[season];
	if (!kind) return;
	const span = ground + 24;
	const t = still ? 0 : clock;
	for (let i = 0; i < kind.many * clamp((w * span) / 250_000, 0.25, 1.4); i++) {
		const all = (t * kind.fall * (0.7 + hash(i, 1) * 0.6)) / span + hash(i, 2);
		const turn = Math.floor(all);
		const y = (all - turn) * span - 10;
		const x = (((hash(i, turn + 3) * w + y * (kind.wind / kind.fall) + Math.sin(t * 0.9 + i * 2.1) * 5) % w) + w) % w;
		const big = i % 5 === 0 ? 2 : 1;
		dot(g, x0 + x, y, kind.inks[i % kind.inks.length]!, kind.wide === 1 ? big : Math.sin(t * 3 + i) > 0 ? 2 : 1, kind.wide === 1 ? big : 1);
	}
}
/** What has come down already, lying about. */
export function litter(g: Ctx, season: Season, x: number, base: number, half: number, many: number): void {
	if (season === "winter" || season === "summer") return;
	const kind = FALLS[season]!;
	for (let i = 0; i < many; i++) dot(g, x + (hash(i, 6) + hash(i, 7) - 1) * half, base + 1 + (i % 6), kind.inks[i % kind.inks.length]!, 2, 1);
}
