/** The sky, the hills and the lawn the house stands on, by day and by night, in whatever season it is. */
import { bush, FAR, range } from "./art.ts";
import type { Season } from "./calendar.ts";
import { cloudsOf } from "./clouds.ts";
import { type Air, DRESSINGS, falling, GROUNDS, leavesIn, litter, numerals, twinkle } from "./dressing.ts";
import { type Bulb, strung } from "./festive.ts";
import { bayer, clamp, col, type Ctx, dot, hash, inks, raster, sheet } from "./ink.ts";
import { bands, calm, dimmer, dusk } from "./stage.ts";
import { tree } from "./trees.ts";
import type { Day } from "./when.ts";

export interface Plot {
	w: number; h: number;
	/** The row the grass begins on, and the middle and half the width of what's sunk into it. */
	ground: number; cx: number; half: number;
	/** Whether there's room at the sides for trees and a fence. */
	wide: boolean;
	/** Where the sun and the moon are, if they fit. */
	light: readonly [x: number, y: number] | null;
	/** The rows below the ground are somebody else's to draw. */
	shallow?: boolean;
	/** How big the second tree is, and how far to the right. */
	lychee?: number;
}
const HOURS = [
	{ sky: inks("blueberry-400", "blueberry-300+blueberry-400", "blueberry-300", "blueberry-200+blueberry-300", "blueberry-200", "blueberry-100", "blueberry-50"), clouds: inks("blueberry-200", "blueberry-100", "blueberry-50", "rambutan-50", "rambutan-50") },
	{ sky: inks("longan-950+mangosteen-950", "mangosteen-950", "mangosteen-950+mangosteen-900", "mangosteen-900", "mangosteen-900+mangosteen-800", "mangosteen-800", "mangosteen-700+blueberry-700"), clouds: inks("mangosteen-900", "mangosteen-900+mangosteen-800", "mangosteen-800", "mangosteen-800+mangosteen-700", "mangosteen-700") },
] as const;
const CLOUDS = HOURS.map(({ clouds }) => cloudsOf(3, clouds));
const FLOWERS = ["dragonfruit", "blueberry", "persimmon", "lychee", "mangosteen"] as const;
/** How far the front of the lawn reaches up over what's sunk into it. */
const NEAR = 26;

/** The moon as it is tonight. `phase` is 0 when it's new and 0.5 when it's full. */
function moon(g: Ctx, x: number, y: number, r: number, phase: number): void {
	for (let dy = -r; dy <= r; dy++) for (let dx = -r; dx <= r; dx++) {
		if (Math.hypot(dx, dy) > r + 0.2) continue;
		const edge = Math.cos(phase * Math.PI * 2) * Math.sqrt(Math.max(0, r * r - dy * dy));
		const lit = phase < 0.5 ? dx >= edge : dx <= -edge;
		const sea = Math.hypot(dx + r * 0.3, dy + r * 0.25) < r * 0.28 || Math.hypot(dx - r * 0.35, dy - r * 0.1) < r * 0.2 || Math.hypot(dx + r * 0.1, dy - r * 0.5) < r * 0.18;
		dot(g, x + dx, y + dy, col(lit ? (sea ? "durian-200" : "durian-50") : "mangosteen-800"));
	}
}
function sun(g: Ctx, x: number, y: number, r: number): void {
	for (let dy = -r - 5; dy <= r + 5; dy++) for (let dx = -r - 5; dx <= r + 5; dx++) {
		const d = Math.hypot(dx, dy);
		if (d <= r) dot(g, x + dx, y + dy, col(dx + dy < -r * 0.7 ? "durian-50" : "durian-100"));
		else if (d < r + 5 && bayer(x + dx, y + dy) > 0.25 + (d - r) / 7) dot(g, x + dx, y + dy, col("durian-100"));
	}
}

const SNOW = [0.33, 0.35, 0.5] as const;
/** The colors the picture ends in. Safari carries them on under its own bars. */
export function edges(season: Season, late: boolean): void {
	const foot = col(GROUNDS[season].deep[2]!);
	const root = document.documentElement.style;
	root.setProperty("--edge-top", HOURS[late ? 1 : 0].sky[0]!);
	root.setProperty("--edge-foot", late ? dimmer(foot, season === "winter" ? SNOW : undefined) : foot);
	// Safari looks at the strip at the bottom once, so a new color takes a new one, after a frame without.
	const strip = document.querySelector<HTMLElement>(".edge");
	if (!strip) return;
	strip.hidden = true;
	requestAnimationFrame(() => requestAnimationFrame(() => { const next = strip.cloneNode() as HTMLElement; next.hidden = false; strip.replaceWith(next); }));
}
export interface Outdoors { /** Everything behind the house. */ back(g: Ctx, late: 0 | 1, clock: number): void; /** The grass in front of it. */ front(g: Ctx, late: 0 | 1, clock: number): void }
export function outdoors(plot: Plot, day: Day): Outdoors {
	const { w, h, ground, cx, half, wide, light, shallow = false, lychee = 1.5 } = plot;
	const { season, holiday } = day;
	const { tips, turf, deep, far, flowers } = GROUNDS[season];
	const [tip, under] = [inks(...tips), inks(...turf)];
	const below = inks(...deep);
	const dressing = holiday && DRESSINGS[holiday];
	const foot = shallow ? Math.min(h, ground + 14) : h;
	const [land, l] = sheet(w, foot);
	const hills = [range({ seed: 4, many: 7, tall: 88, steep: 0.8, snow: 13 }, inks("blueberry-200", "blueberry-300", "blueberry-400", "blueberry-100")), range({ seed: 12, many: 8, tall: 52, steep: 0.62, floor: 8 }, inks(...far))];
	for (let x = -90; x < w; x += FAR.w - 100) l.drawImage(hills[0]!, x, ground - FAR.h - 4);
	for (let x = -300; x < w; x += FAR.w - 120) l.drawImage(hills[1]!, x, ground - FAR.h + 2);
	const crest = (x: number) => ground + Math.round(Math.sin(x * 0.021) * 2 + Math.sin(x * 0.067) * 1.2);
	l.drawImage(raster(w, foot - ground, (x, row) => {
		const down = (ground + row - crest(x) - 12) / 22 + (bayer(x, ground + row) - 0.5) * 0.5;
		return ground + row < crest(x) + 12 ? null : below[down < 0.2 ? 0 : down < 1.1 ? 1 : 2]!;
	}), 0, ground);
	const lights: Bulb[] = strung(l, () => {
		for (let x = 0; x < w; x++) {
			const top = crest(x);
			dot(l, x, top, tip[0]!, 1, 2); dot(l, x, top + 2, under[1]!, 1, 10); dot(l, x, top + 2, under[0]!, 1, 4 + Math.round(hash(x >> 1, 3) * 3));
			if (season !== "winter" && hash(x, 7) > 0.72) dot(l, x, top - 2, tip[hash(x, 9) > 0.5 ? 0 : 1]!, 1, 3);
			if (hash(x, 21) > flowers) { const own = FLOWERS[x % 5]!; dot(l, x - 1, top - 4, col(`${own}-300`), 3, 3); dot(l, x, top - 3, col("durian-200")); dot(l, x, top - 1, col("pandan-600"), 1, 3); }
		}
		if (!wide) return;
		const ripe = season === "summer";
		const right = cx + half * 1.66 + 28 * (lychee / 1.5);
		tree(l, right, ground + 2, 5, "lychee", lychee, leavesIn(season, 1), ripe, (crown) => dressing?.tree(l, crown, 5, lychee));
		litter(l, season, right, ground, 60, 34);
		if (shallow) return;
		tree(l, cx - half * 1.66 - 14, ground + 2, 8, "pandan", 1.05, leavesIn(season, 0), false, (crown) => dressing?.tree(l, crown, 8, 1.05));
		litter(l, season, cx - half * 1.66 - 14, ground, 48, 28);
		const long = Math.max(0, Math.round(cx - half * 1.66 - 80));
		for (const up of [4, 8]) { dot(l, 0, ground + 3 - up, col("persimmon-500"), long, 1); dot(l, 0, ground + 4 - up, col("persimmon-900"), long, 1); }
		for (let i = 0; i <= long; i += 9) { dot(l, i, ground - 8, col(season === "winter" ? "rambutan-50" : "persimmon-400"), 2, 11); dot(l, i, ground - 6, col("persimmon-400"), 2, 9); dot(l, i + 1, ground - 7, col("persimmon-800"), 1, 10); }
		dressing?.fence(l, 0, ground + 3, long);
		bush(l, cx - half * 1.66 - 62, ground + 3, 7, 5, leavesIn(season === "autumn" ? "autumn" : season === "winter" ? "winter" : "summer", 1));
		dressing?.yard?.(l, Math.round(cx - half * 1.66 - 96), ground + 9);
	});
	const [near, n] = sheet(w, foot - ground + NEAR);
	// The ground comes back in front, so what's on it sits in it.
	n.drawImage(land, 0, ground + 5, w, foot - ground - 5, 0, NEAR + 5, w, foot - ground - 5);
	const green = leavesIn(season === "spring" ? "summer" : season, 1);
	const k = half / 108;
	if (k > 0.6) { bush(n, cx - 128 * k, NEAR + 8, Math.round(9 * k), 3, green); bush(n, cx + 130 * k, NEAR + 10, Math.round(10 * k), 8, green); }
	for (let x = Math.round(cx - half); x < cx + half; x++) { const tall = Math.round((10 + hash(x, 4) * 5 + Math.sin(x * 0.2) * 1.5) * Math.max(0.6, k)); dot(n, x, NEAR + 12 - tall, tip[hash(x, 6) > 0.5 ? 0 : 1]!, 1, 3); dot(n, x, NEAR + 15 - tall, under[1]!, 1, tall - 2); }
	// Snow would come out as blue as the sky.
	const dim = season === "winter" ? SNOW : undefined;
	const layers = HOURS.map(({ sky }, late) => ({ sky: bands(w, ground, sky), land: late ? dusk(land, dim) : land, near: late ? dusk(near, dim) : near }));
	// At night the grass by the house catches its light.
	const lit = layers[1]!.near.getContext("2d")!;
	lit.globalCompositeOperation = "source-atop";
	const glow = inks(...(season === "winter" ? ["persimmon-200+blueberry-300", "blueberry-500+persimmon-600"] : ["pandan-500", "pandan-700"]));
	for (let x = Math.round(-half * 1.4); x < half * 1.4; x++) for (let y = NEAR - 2; y < NEAR + 32; y++) if (bayer(x + 200, y) < 0.62 - Math.abs(x) / (half * 1.94) - (y - NEAR + 2) / 60) dot(lit, cx + x, y, glow[y < NEAR + 8 ? 0 : 1]!);

	return {
		back(g, late, clock) {
			const still = calm();
			const air: Air = { w, h, ground, clock, still, late: late === 1 };
			g.drawImage(layers[late]!.sky, 0, 0);
			if (late) for (let i = 0; i < (w * ground) / 1700; i++) {
				if (!still && hash(i, Math.floor(clock * 0.7 + i)) < 0.1) continue;
				const [x, y, c] = [hash(i, 1) * w, hash(i, 2) ** 1.4 * ground * 0.8, col(i % 5 ? (i % 3 ? "mangosteen-500" : "mangosteen-300") : "rambutan-50")];
				if (i % 19 === 0) { dot(g, x - 1, y, c, 3, 1); dot(g, x, y - 1, c, 1, 3); }
				dot(g, x, y, c);
			}
			if (light) { if (late) moon(g, ...light, 12, day.moon); else sun(g, ...light, 11); }
			dressing?.sky?.(g, air);
			for (const { art, x, y } of CLOUDS[late]!) g.drawImage(art, Math.round((((x + clock * 3) % (w + 300)) + w + 300) % (w + 300)) - 170, Math.round(6 + y * Math.max(20, ground - 150)));
			g.drawImage(layers[late]!.land, 0, 0);
			twinkle(g, lights, 0, 0, clock, still, late === 1);
			falling(g, season, air);
			if (wide && !shallow) {
				const x = Math.round(cx - half * 1.66 - 96);
				dressing?.roams?.(g, x, ground, clock);
				if (holiday === "newyear") { numerals(g, day.year, x - 34, ground - 48, [x - 4, ground + 6], clock); dot(g, x - 5, ground - 2, col("persimmon-700"), 3, 10); }
			}
		},
		front(g, late, clock) {
			g.drawImage(layers[late]!.near, 0, ground - NEAR);
			if (late && season === "summer" && !calm()) for (let i = 0; i < 12; i++) if (Math.sin(clock * 1.3 + i * 2.4) > -0.1) dot(g, hash(i, 3) * w + Math.sin(clock * 0.5 + i) * 14, ground + 2 - hash(i, 5) * 24 + Math.cos(clock * 0.8 + i * 2) * 5, col("durian-300"), i % 3 ? 1 : 2, i % 3 ? 1 : 2);
		},
	};
}
/** Snow that has settled on something round, `r` across its top. */
export function drift(g: Ctx, x: number, y: number, r: number, season: Season): void {
	if (season !== "winter") return;
	for (let dx = -r; dx <= r; dx++) {
		const u = dx / r;
		if (Math.abs(u) > 0.74) continue;
		const top = y - Math.sqrt(r * r - dx * dx);
		const deep = clamp((0.74 - Math.abs(u)) * 5) * (5 + Math.sin(dx * 0.19) * 1.6 + hash(dx >> 2, 5) * 2.4);
		if (deep < 1) continue;
		dot(g, x + dx, top - Math.min(3, deep / 2), col("rambutan-50"), 1, Math.round(deep));
		dot(g, x + dx, top - Math.min(3, deep / 2) + Math.round(deep) - 1, col("blueberry-200"));
	}
}
