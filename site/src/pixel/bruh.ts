/** The Bruh in pixels. Every feature is placed from the logo's own geometry, so the resting face is the logo at 20 pixels. */
import { bruhGeometry, type Point } from "./logo.ts";
/** The logo's small cut, which it takes at 64 pixels and under. */
const CUTS = { small: { eyeRx: 44, mouthRx: 120 } } as const;

export type Face = "calm" | "strain" | "joy" | "fear" | "wet" | "shut";
export type Edge = "none" | "soft" | "black";
export interface Pose { face: Face; squash?: number; wet?: boolean; /** Where the face points: -1 is the logo's left variant, 1 its right. */ turn?: number; edge?: Edge }
export const R = 10;
const { base, faces } = bruhGeometry;
const k = R / base.r;
const mix = (a: number, b: number, t: number) => a + (b - a) * t;
const EYE = Math.round(CUTS.small.eyeRx * 2 * k);
/** One pixel: any thicker and the slits read as blocks. */
const TALL = 1;
const MOUTH = Math.round(CUTS.small.mouthRx * 2 * k);

export function bruh(g: CanvasRenderingContext2D, col: (name: string) => string, x: number, feet: number, { face, squash = 0, wet = false, turn = 0, edge = "soft" }: Pose) {
	const put = (px: number, py: number, c: string, w = 1, h = 1) => { g.fillStyle = col(c); g.fillRect(Math.round(px), Math.round(py), w, h); };
	const [rx, ry] = [R * (1 + squash * 0.55), R * (1 - squash)];
	const cy = feet - ry;
	const [reach, tall] = [Math.ceil(rx) + 1, Math.ceil(ry) + 1];
	const inside = (dx: number, dy: number) => Math.hypot((dx + 0.5) / rx, (dy + 0.5) / ry) <= 1;
	for (let dy = -tall; dy <= tall; dy++) for (let dx = -reach; dx <= reach; dx++) {
		if (!inside(dx, dy)) continue;
		// The body is the logo's flat yellow. Only its lower right edge turns away from the light.
		const under = !inside(dx + 1, dy + 1);
		const rim = !inside(dx - 1, dy) || !inside(dx + 1, dy) || !inside(dx, dy - 1) || !inside(dx, dy + 1);
		const c = edge === "none" ? "bruh-base" : edge === "black" && rim ? "bruh-eye" : under ? (rim ? "durian-600" : "durian-500") : "bruh-base";
		put(x + dx, cy + dy, c);
	}
	const side = turn < 0 ? faces.left : faces.right;
	const at = (name: "leftEye" | "rightEye" | "mouth"): Point => {
		const [a, b] = [faces.original[name], side[name]];
		return { x: (mix(a.x, b.x, Math.abs(turn)) - base.cx) * k, y: (mix(a.y, b.y, Math.abs(turn)) - base.cy) * k };
	};
	/** Rows of a feature centred on a point of the logo. Each is [left, down, width], from the feature's own top left. */
	const draw = (p: Point, w: number, rows: [number, number, number, number?][], c: string) => {
		const [left, top] = [Math.round(p.x - w / 2), Math.round(p.y - TALL / 2)];
		for (const [dx, dy, wide, high = 1] of rows) for (let i = 0; i < wide; i++) if (inside(left + dx + i, top + dy)) put(x + left + dx + i, cy + top + dy, c, 1, high);
	};
	const mouth = (rows: [number, number, number, number?][], c = "bruh-mouth") => draw(at("mouth"), MOUTH, rows, c);
	(["leftEye", "rightEye"] as const).forEach((name, i) => {
		const eye = (rows: [number, number, number, number?][]) => draw(at(name), EYE, rows, "bruh-eye");
		if (face === "joy") eye([[1, -1, EYE - 2], [0, 0, 1], [EYE - 1, 0, 1]]);
		else if (face === "fear") eye([[0, -1, EYE, 3]]);
		else if (face === "strain") eye([0, 1, 0].map((step, row) => [i ? 1 - step : step, row - 1, 2]));
		else draw(at(name), EYE, [[0, 0, EYE, TALL]], face === "shut" ? "durian-600" : "bruh-eye");
	});
	if (face === "joy") mouth([[0, -1, 1], [MOUTH - 1, -1, 1], [0, 0, 2], [MOUTH - 2, 0, 2], [1, 1, MOUTH - 2]]);
	else if (face === "fear") mouth([[3, -1, MOUTH - 6], [2, 0, MOUTH - 4, 2], [3, 2, MOUTH - 6]]);
	else if (face === "wet") for (let i = 0; i < MOUTH; i++) mouth([[i, (i >> 1) % 2, 1, 1]]);
	else mouth([[0, 0, MOUTH, TALL]]);
	if (wet) for (const [dx, dy] of [[-8, -7], [6, -6], [0, -10]] as const) { put(x + dx, cy + dy, "blueberry-200", 2, 1); put(x + dx, cy + dy + 1, "blueberry-400", 2, 2); }
}
