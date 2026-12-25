/** The Mac disk image's window and the Windows finish page: the lawn outside the house, by day. */
import { bruh } from "../src/pixel/bruh.ts";
import { col, type Ctx, dot } from "../src/pixel/ink.ts";
import { outdoors, type Plot } from "../src/pixel/outdoors.ts";
import { ball, dyed, features } from "../src/pixel/stage.ts";
import type { Day } from "../src/pixel/when.ts";

const day: Day = { holiday: null, season: "summer", moon: 0, year: 2027 };
const canvas = document.querySelector<HTMLCanvasElement>("canvas")!;
const g = canvas.getContext("2d")!;
function lawn(plot: Plot, stand: (g: Ctx) => void) {
	[canvas.width, canvas.height] = [plot.w, plot.h];
	const outside = outdoors(plot, day);
	outside.back(g, 0, 0);
	stand(g);
	outside.front(g, 0, 0);
}
/** One big Bruh, sunk a little into the grass. */
const head = (r: number, cx: number, ground: number) => (g: Ctx) => {
	const cy = Math.round(ground - r * 0.86);
	g.drawImage(ball(r), cx - r, cy - r);
	features(g, cx, cy, r);
};

if (document.body.dataset.art === "windows") lawn({ w: 82, h: 157, ground: 124, cx: 41, half: 24, wide: false, light: [64, 40] }, head(33, 41, 124));
else {
	// Two points to a pixel. Finder's icons stand on the grass, at 180 and 460 across and 282 down.
	const ground = 139;
	const WAY = 96;
	lawn({ w: 320, h: 210, ground, cx: 160, half: 84, wide: true, light: null }, () => {});
	// The way there, and three who are already going.
	for (let x = 122; x < 192; x += 7) dot(g, x, WAY, col("longan-950"), 4, 4);
	for (const i of [1, 2, 3]) for (const side of [-1, 1]) dot(g, 192 - i * 5, WAY + side * i * 5, col("longan-950"), 4, 4);
	dot(g, 192, WAY, col("longan-950"), 4, 4);
	for (const [i, tint] of (["blueberry", "durian", "dragonfruit"] as const).entries()) bruh(g, dyed(tint), 134 + i * 26, ground + 6, { face: i === 1 ? "joy" : "calm", turn: 0.8 });
}

Promise.all(["700 20px Xenon", "750 20px Neon"].map((font) => document.fonts.load(font))).then(([a, b]) => { if (a?.length && b?.length) document.title = "ready"; });
