/** What every scene shares: the size of a pixel, the big Bruh, the little ones' colors, and the loop. */
import { bruhGeometry, type Point } from "./logo.ts";
import { bayer, clamp, col, type Ctx, dot, inks, mix, raster, sheet } from "./ink.ts";

const still = matchMedia("(prefers-reduced-motion: reduce)");
export const calm = (): boolean => still.matches;

/** CSS pixels to one of the scene's, landing on whole screen pixels wherever the screen is sharp enough. */
export function fitPixel(want: number, least = 1): number {
	// Under one, a half is too big a step, and pixels that small don't show if they're uneven.
	const ratio = want < 1 ? 8 : Math.max(devicePixelRatio, 2);
	return Math.max(least, Math.floor(want * ratio + 0.001) / ratio);
}
/** Bands of color from top to bottom, each dithered into the next. */
export function bands(w: number, h: number, ramp: readonly string[]): HTMLCanvasElement {
	const last = ramp.length - 1;
	return raster(w, h, (x, y) => {
		const v = (y / h) * last;
		return ramp[Math.min(last, Math.floor(v) + (clamp(((v % 1) - 0.5) / 0.36 + 0.5) > bayer(x, y) ? 1 : 0))]!;
	});
}
type Dim = readonly [r: number, g: number, b: number];
const DUSK: Dim = [0.34, 0.38, 0.62];
/** One color after dark. */
export const dimmer = (ink: string, by: Dim = DUSK): string => `#${by.map((much, i) => Math.round(Number.parseInt(ink.slice(1 + i * 2, 3 + i * 2), 16) * much).toString(16).padStart(2, "0")).join("")}`;
/** The same picture after dark: less of everything, and least of the red. */
export function dusk(art: HTMLCanvasElement, [r, gr, b]: Dim = DUSK): HTMLCanvasElement {
	// A blend, because reading the pixels back from the graphics card can take a second.
	const [c, k] = sheet(art.width, art.height);
	k.drawImage(art, 0, 0);
	k.globalCompositeOperation = "multiply";
	k.fillStyle = `rgb(${r * 255} ${gr * 255} ${b * 255})`;
	k.fillRect(0, 0, c.width, c.height);
	k.globalCompositeOperation = "destination-in";
	k.drawImage(art, 0, 0);
	k.globalCompositeOperation = "source-over";
	return c;
}

const { base, eye, mouth, faces } = bruhGeometry;
/** The logo's body, lit from the upper left in dithered steps. */
export function ball(R: number): HTMLCanvasElement {
	const ramp = inks("durian-600", "durian-500+durian-600", "durian-500", "bruh-base", "bruh-base", "bruh-base", "durian-300");
	return raster(R * 2, R * 2, (x, y) => {
		const [dx, dy] = [(x + 0.5 - R) / R, (y + 0.5 - R) / R];
		if (Math.hypot(dx, dy) > 1) return null;
		// Flat like the logo over most of it. Only the lower right turns away.
		const away = Math.hypot(dx + 0.24, dy + 0.3);
		const light = clamp(0.8 - Math.max(0, away - 0.6) * 1.15 + Math.max(0, 0.17 - Math.hypot(dx + 0.44, (dy + 0.6) * 1.25)) * 3);
		return ramp[Math.floor(clamp(light * (ramp.length - 1) + 0.5 + (bayer(x, y) - 0.5) * 0.9, 0, ramp.length - 1))]!;
	});
}
export interface Look { x: number; y: number; blink: number }
/** Its eyes and mouth, looking from -1 to 1 each way. */
export function features(g: Ctx, cx: number, cy: number, R: number, { x: lookX, y: lookY, blink }: Look = { x: 0, y: 0, blink: 0 }, ink: string | null = col("bruh-eye"), lips: string | null = col("bruh-mouth")): void {
	const k = R / base.r;
	const side = lookX < 0 ? faces.left : faces.right;
	const at = (name: "leftEye" | "rightEye" | "mouth"): Point => {
		const [a, b] = [faces.original[name], side[name]];
		const t = Math.abs(lookX);
		return { x: (mix(a.x, b.x, t) - base.cx) * k, y: (mix(a.y, b.y, t) - base.cy + lookY * 46) * k };
	};
	for (const [name, rx, ry, c] of [["leftEye", eye.rx, eye.ry, ink], ["rightEye", eye.rx, eye.ry, ink], ["mouth", mouth.rx, mouth.ry, lips]] as const) {
		if (!c) continue;
		const p = at(name);
		const [half, tall] = [Math.round(rx * k), Math.max(1, Math.round(ry * k * (name === "mouth" ? 1 : 1 - blink * 0.8)))];
		const [mx, my] = [Math.round(cx + p.x), Math.round(cy + p.y)];
		for (let y = -tall; y < tall; y++) {
			// Corners are cut, not curved: at this size a curve only looks ragged.
			const cut = tall > 2 ? Math.max(0, 2 - Math.min(y + tall, tall - 1 - y)) : 0;
			for (let x = -half + cut; x < half - cut; x++) if (Math.hypot(mx + x + 0.5 - cx, my + y + 0.5 - cy) < R - 1) dot(g, mx + x, my + y, c);
		}
	}
}
/** Little Bruhs in the fruits' colors. */
const TINTS = {
	durian: null, dragonfruit: ["dragonfruit-300", "dragonfruit-400", "dragonfruit-500"], blueberry: ["blueberry-300", "blueberry-500", "blueberry-600"], pandan: ["pandan-300", "pandan-500", "pandan-600"],
	persimmon: ["persimmon-400", "persimmon-500", "persimmon-600"], mangosteen: ["mangosteen-300", "mangosteen-500", "mangosteen-600"], rambutan: ["rambutan-100", "rambutan-400", "rambutan-500"],
} as const;
export type Tint = keyof typeof TINTS;
export const dyed = (tint: Tint) => (name: string): string => {
	const own = TINTS[tint];
	return col(!own ? name : name === "bruh-base" ? own[0] : name === "durian-500" ? own[1] : name === "durian-600" ? own[2] : name);
};

/** Runs `frame` while the page is in sight. With reduced motion it only runs when something is asked of it, and the clock stands still. */
export function loop(frame: (dt: number, clock: number) => void): () => void {
	let [last, clock, asked] = [0, 4, 0];
	const tick = (now: number) => {
		asked = 0;
		const dt = Math.min(0.05, last ? (now - last) / 1000 : 0.016);
		last = now;
		if (!calm()) clock += dt;
		frame(dt, clock);
		if (!calm()) wake();
	};
	const wake = () => { if (!asked) asked = requestAnimationFrame(tick); };
	document.addEventListener("visibilitychange", () => { last = 0; wake(); });
	still.addEventListener("change", wake);
	wake();
	return wake;
}
/** Screens for turning one picture into another in the same grid as the shading, from 0 to 16. */
const screens = Array.from({ length: 16 }, (_, much) => { const [c, k] = sheet(4, 4); for (let y = 0; y < 4; y++) for (let x = 0; x < 4; x++) if (bayer(x, y) < (much + 0.5) / 16) dot(k, x, y, "#000000"); return c; });
/** Paints day, night, or the way from one to the other. */
export function dayAndNight(out: Ctx, layer: readonly [HTMLCanvasElement, Ctx], dimmed: number, paint: (g: Ctx, late: 0 | 1) => void): void {
	const step = Math.round(dimmed * 16);
	if (step < 16) paint(out, 0);
	if (step === 16) paint(out, 1);
	else if (step) {
		const [c, k] = layer;
		k.globalCompositeOperation = "source-over";
		k.clearRect(0, 0, c.width, c.height);
		paint(k, 1);
		k.globalCompositeOperation = "destination-in";
		k.fillStyle = k.createPattern(screens[step - 1]!, "repeat")!;
		k.fillRect(0, 0, c.width, c.height);
		out.drawImage(c, 0, 0);
	}
}
