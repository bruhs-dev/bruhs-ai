/** Pixels and palette. Every color is a token, or two of them mixed ahead of time. Nothing is see-through. */
import { palette } from "./palette.ts";

export type Ctx = CanvasRenderingContext2D;
export const clamp = (v: number, a = 0, b = 1) => Math.min(b, Math.max(a, v));
export const mix = (a: number, b: number, t: number) => a + (b - a) * t;
export const hash = (a: number, b = 0) => {
	const n = Math.sin(a * 12.9898 + b * 78.233) * 43758.5453;
	return n - Math.floor(n);
};
const GRID = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map((n) => (n + 0.5) / 16);
export const bayer = (x: number, y: number) => GRID[(y & 3) * 4 + (x & 3)]!;
export const blend = (a: string, b: string, t: number) => `#${[1, 3, 5].map((i) => Math.round(mix(Number.parseInt(a.slice(i, i + 2), 16), Number.parseInt(b.slice(i, i + 2), 16), t)).toString(16).padStart(2, "0")).join("")}`;
const mixed = new Map<string, string>();
/** A palette color, or two mixed: "mangosteen-600+dragonfruit-400". */
export const col = (name: string): string => {
	const plain = palette[name] ?? mixed.get(name);
	if (plain) return plain;
	const [a, b] = name.split("+").map((part) => palette[part]);
	if (!a || !b) throw new Error(`The theme has no color for "${name}"`);
	const made = blend(a, b, 0.5);
	mixed.set(name, made);
	return made;
};
/** `read` is for art whose pixels are wanted back. It keeps them off the graphics chip, which is slow to give them up. */
export const sheet = (w: number, h: number, read = false): [HTMLCanvasElement, Ctx] => {
	const c = document.createElement("canvas");
	c.width = Math.max(1, Math.round(w));
	c.height = Math.max(1, Math.round(h));
	return [c, c.getContext("2d", { willReadFrequently: read })!];
};
export const dot = (g: Ctx, x: number, y: number, c: string, w = 1, h = 1) => {
	g.fillStyle = c;
	g.fillRect(Math.round(x), Math.round(y), w, h);
};
const bytes = new Map<string, number>();
/** A picture worked out pixel by pixel, all at once. Thousands of one-pixel dots would each be a drawing of their own. */
export function raster(w: number, h: number, at: (x: number, y: number) => string | null): HTMLCanvasElement {
	const [c, g] = sheet(w, h);
	const image = g.createImageData(c.width, c.height);
	const view = new DataView(image.data.buffer);
	for (let y = 0; y < c.height; y++) for (let x = 0; x < c.width; x++) {
		const ink = at(x, y);
		if (!ink) continue;
		let own = bytes.get(ink);
		if (own === undefined) bytes.set(ink, (own = ((Number.parseInt(ink.slice(1), 16) << 8) | 255) >>> 0));
		view.setUint32((y * c.width + x) * 4, own);
	}
	g.putImageData(image, 0, 0);
	return c;
}
/** One of a ramp's inks for a light from 0 to 1, broken up where two inks meet. */
export const tone = (ramp: readonly string[], light: number, x: number, y: number, soft = 0.6) => ramp[Math.floor(clamp(light * (ramp.length - 1) + 0.5 + (bayer(x, y) - 0.5) * soft, 0, ramp.length - 1))]!;
export const inks = (...names: string[]) => names.map(col);
