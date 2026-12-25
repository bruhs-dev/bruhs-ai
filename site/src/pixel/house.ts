/** Inside the Bruh. The logo is a house, cut open. Its eyes are the agents' monitors and its mouth is the meeting table, so it still has its face with the front off. */
import { GRASS, leaves } from "./art.ts";
import { bruh } from "./bruh.ts";
import type { Holiday } from "./calendar.ts";
import { DRESSINGS, twinkle } from "./dressing.ts";
import { type Bulb, hatFor, type Spot, strung, wear } from "./festive.ts";
import { bayer, clamp, col, type Ctx, dot, hash, sheet } from "./ink.ts";
import { drift } from "./outdoors.ts";
import { ball, calm, dusk, dyed, features, type Look, type Tint } from "./stage.ts";
import { type Day, now } from "./when.ts";

export const R = 180;
const INSIDE = R - 9;
/** Each floor's boards, down from the middle of the head, and the height of the eyes and the mouth. */
const [ATTIC, MIDDLE, LOWER, CELLAR] = [-86, -4, 72, 138];
const SLAB = 5;
/** The middle of the wall in the meeting room where a voice shows as a line. */
const SCREEN = 116;
/** The hatch the answers go out by, on the side the words are, and how far out the shell is there. */
export const HATCH = LOWER - 14;
export const HATCH_X = -Math.round(Math.sqrt(R * R - HATCH * HATCH));
export type Room = "notes" | "agents" | "meetings" | "tasks" | "vault";
const FLOOR: Record<Room, number> = { notes: ATTIC, agents: MIDDLE, meetings: LOWER, tasks: CELLAR, vault: CELLAR };
/** Each room's box, for the keyboard. */
export const BOXES: Record<Room, readonly [left: number, right: number, top: number, foot: number]> = { notes: [-120, 120, -150, ATTIC], agents: [-160, 160, ATTIC + SLAB, MIDDLE], meetings: [-155, 155, MIDDLE + SLAB, LOWER], tasks: [-112, 26, LOWER + SLAB, CELLAR], vault: [31, 104, LOWER + SLAB, CELLAR] };
export const roomAt = (dx: number, dy: number): Room | null => Math.hypot(dx, dy) > INSIDE ? null : dy < ATTIC + SLAB ? "notes" : dy < MIDDLE + SLAB ? "agents" : dy < LOWER + SLAB ? "meetings" : dx < 26 ? "tasks" : "vault";

/* ---------------------------------------------------------------- the rooms */
const FRUITS = ["dragonfruit", "blueberry", "pandan", "persimmon", "mangosteen", "lychee"] as const;
function build(plant: boolean): HTMLCanvasElement {
	const [c, g] = sheet(R * 2, R * 2);
	const p = (x: number, y: number, name: string, w = 1, h = 1) => dot(g, R + x, R + y, col(name), w, h);
	const WALLS: Record<Room, [string, string, string]> = {
		notes: ["durian-500", "durian-500+durian-600", "durian-600"], agents: ["bruh-base", "durian-500", "durian-500+durian-600"], meetings: ["durian-400", "bruh-base", "durian-500"],
		tasks: ["durian-500+durian-600", "durian-600", "durian-700"], vault: ["durian-600", "durian-600+durian-700", "durian-700"],
	};
	for (let y = -R; y < R; y++) for (let x = -R; x < R; x++) {
		const room = roomAt(x + 0.5, y + 0.5);
		if (!room) continue;
		const [lit, body, shade] = WALLS[room];
		const top = room === "notes" ? -INSIDE : room === "agents" ? ATTIC + SLAB : room === "meetings" ? MIDDLE + SLAB : LOWER + SLAB;
		// The ceiling keeps the light off the top of a wall, and the far side falls away.
		const light = clamp((y - top) / 26) * 0.6 + clamp((INSIDE - Math.hypot(x, y)) / 34) * 0.4 - clamp((x - 20) / 260);
		let ink = light > 0.62 + (bayer(x + R, y + R) - 0.5) * 0.3 ? lit : light > 0.3 + (bayer(x + R, y + R) - 0.5) * 0.3 ? body : shade;
		if (room === "notes" || room === "agents") { if ((x + R) % 12 === 0) ink = body === ink ? shade : body; }
		else if (room === "meetings") { if (y > LOWER - 16) ink = (x + R) % 10 === 0 ? "persimmon-700" : y === LOWER - 15 ? "persimmon-300" : "persimmon-500"; }
		else { const row = Math.floor((y + R) / 7); if ((y + R) % 7 === 0 || (x + R + (row % 2) * 7) % 14 === 0) ink = shade; }
		if (y > CELLAR) ink = hash(Math.floor((x + R) / 9 + (Math.floor((y - CELLAR) / 6) % 2) * 0.5), Math.floor((y - CELLAR) / 6)) > 0.5 ? "rambutan-700" : "rambutan-800";
		if (y > CELLAR && ((y - CELLAR) % 6 === 0 || (x + R + (Math.floor((y - CELLAR) / 6) % 2) * 5) % 9 === 0)) ink = "rambutan-900";
		p(x, y, ink);
	}
	// Boards between the floors, laid end to end.
	for (const y of [ATTIC, MIDDLE, LOWER, CELLAR]) {
		p(-R, y, "persimmon-300", R * 2, 1); p(-R, y + 1, "persimmon-500", R * 2, 2); p(-R, y + 3, "persimmon-800", R * 2, 1); p(-R, y + 4, "persimmon-950", R * 2, 1);
		for (let x = -R; x < R; x += 24) p(x + Math.round(hash(x, y) * 9), y, "persimmon-800", 1, 3);
	}
	// A wall between the board and the safe.
	p(26, LOWER + SLAB, "persimmon-950", 5, CELLAR - LOWER - SLAB); p(27, LOWER + SLAB, "persimmon-500", 3, CELLAR - LOWER - SLAB); p(27, LOWER + SLAB, "persimmon-300", 1, CELLAR - LOWER - SLAB);

	// Notes: shelves to the roof, and a clock over the reading desk.
	for (const [from, to] of [[-138, -36], [36, 138]] as const) {
		p(from, -162, "persimmon-950", to - from, 162 + ATTIC); p(from + 2, -162, "persimmon-900", to - from - 4, 162 + ATTIC);
		for (let y = ATTIC - 18, row = 0; y > -170; y -= 18, row++) {
			for (let x = from + 3, i = 0; x < to - 4; i++) {
				const n = hash(i + row * 31, from + 3);
				if (n > 0.9) { x += 4 + Math.round(n * 4); continue; }
				const [w, h] = [2 + Math.floor(hash(i, row + from) * 3), 9 + Math.floor(hash(row, i + from) * 6)];
				const own = FRUITS[Math.floor(hash(i * 3 + row, from) * FRUITS.length)]!;
				p(x, y + 16 - h, `${own}-500`, w, h); p(x, y + 16 - h, `${own}-300`, 1, h); p(x + w - 1, y + 16 - h, `${own}-700`, 1, h);
				if (w > 2) p(x + 1, y + 19 - h, "durian-200", w - 2, 1);
				x += w;
			}
			p(from, y + 16, "persimmon-400", to - from, 1); p(from, y + 17, "persimmon-700", to - from, 1);
		}
		p(from, -162, "persimmon-600", 2, 162 + ATTIC); p(to - 2, -162, "persimmon-700", 2, 162 + ATTIC);
	}
	for (let y = -17; y < 17; y++) for (let x = -17; x < 17; x++) { const d = Math.hypot(x + 0.5, y + 0.5); if (d < 17) p(x, y - 137, d > 15 ? "persimmon-950" : d > 13 ? "persimmon-500" : "durian-50"); }
	for (let i = 0; i < 12; i++) p(Math.round(Math.sin((i * Math.PI) / 6) * 11 - (i % 3 ? 0.5 : 1)), Math.round(-137.5 - Math.cos((i * Math.PI) / 6) * 11 - (i % 3 ? 0 : 0.5)), i % 3 ? "persimmon-400" : "persimmon-900", i % 3 ? 1 : 2, i % 3 ? 1 : 2);
	p(-20, ATTIC - 13, "persimmon-950", 40, 2); p(-20, ATTIC - 14, "persimmon-400", 40, 1); for (const x of [-18, 16]) p(x, ATTIC - 11, "persimmon-800", 2, 11);
	p(-9, ATTIC - 17, "rambutan-50", 8, 3); p(0, ATTIC - 17, "rambutan-50", 8, 3); p(-1, ATTIC - 17, "rambutan-500", 1, 3); p(-7, ATTIC - 16, "rambutan-400", 5); p(2, ATTIC - 16, "rambutan-400", 5);
	p(13, ATTIC - 24, "longan-950", 1, 10); p(9, ATTIC - 27, "pandan-500", 9, 3); p(10, ATTIC - 24, "durian-100", 7, 1);

	// Agents: one long desk under the monitors, and a rack of lights at the end.
	p(-104, MIDDLE - 15, "persimmon-950", 208, 4); p(-104, MIDDLE - 15, "persimmon-300", 208, 1); p(-104, MIDDLE - 14, "persimmon-600", 208, 2);
	for (const x of [-100, -36, 34, 97]) { p(x, MIDDLE - 11, "persimmon-900", 3, 11); p(x, MIDDLE - 11, "persimmon-600", 1, 11); }
	for (const x of [-84, 40]) { p(x, MIDDLE - 11, "persimmon-700", 22, 9); p(x, MIDDLE - 7, "persimmon-950", 22, 1); p(x + 9, MIDDLE - 9, "durian-300", 4, 1); p(x + 9, MIDDLE - 5, "durian-300", 4, 1); }
	for (const side of [-1, 1]) p(side * 61 - 2, -40, "longan-800", 4, 22);
	p(130, MIDDLE - 52, "longan-950", 24, 52); p(131, MIDDLE - 51, "longan-700", 22, 50); for (let y = 0; y < 6; y++) { p(133, MIDDLE - 48 + y * 8, "longan-900", 18, 6); }
	// Lamps, one to a room or so. By day they only hang there.
	for (const [x, y, from] of LAMPS) { p(x, from, "longan-950", 1, y - from); p(x - 4, y - 2, "longan-950", 9, 3); p(x - 3, y - 2, "persimmon-500", 7, 2); p(x - 2, y + 1, "durian-100", 5, 1); }

	// Meetings: a plant, and the wall where a voice shows as a line. The table is drawn in front of whoever sits at it.
	p(SCREEN - 24, LOWER - 58, "longan-950", 46, 24); p(SCREEN - 23, LOWER - 57, "longan-800", 44, 22);
	if (plant) { p(134, LOWER - 11, "lychee-700", 13, 11); p(134, LOWER - 11, "lychee-500", 13, 3); g.drawImage(leaves(26, 22, [[13, 9, 7], [8, 14, 6], [18, 14, 6]], GRASS, 5, 3.5), R + 127, R + LOWER - 31); }

	// Tasks: a board of cards. Storage: a safe with a very thick door.
	p(-104, CELLAR - 55, "persimmon-950", 98, 36); p(-103, CELLAR - 54, "persimmon-300", 96, 34); p(-103, CELLAR - 54, "persimmon-200", 96, 1);
	for (const x of [-71, -39]) p(x, CELLAR - 53, "persimmon-500", 1, 32);
	for (const [x, y, own, done] of [[-99, -51, "blueberry", 0], [-85, -51, "durian", 0], [-99, -37, "dragonfruit", 0], [-67, -51, "pandan", 0], [-53, -44, "persimmon", 0], [-35, -51, "pandan", 1], [-21, -51, "blueberry", 1], [-35, -37, "durian", 1], [-21, -37, "dragonfruit", 1]] as const) {
		p(x, CELLAR + y, `${own}-300`, 11, 11); p(x, CELLAR + y + 10, `${own}-500`, 11, 1); p(x + 2, CELLAR + y + 2, `${own}-600`, 7); p(x + 2, CELLAR + y + 4, `${own}-600`, 5);
		if (done) { p(x + 3, CELLAR + y + 7, "longan-950", 1, 2); p(x + 4, CELLAR + y + 8, "longan-950", 1, 2); p(x + 5, CELLAR + y + 7, "longan-950"); p(x + 6, CELLAR + y + 6, "longan-950"); p(x + 7, CELLAR + y + 5, "longan-950"); }
	}
	p(40, CELLAR - 50, "longan-950", 52, 50); p(41, CELLAR - 49, "rambutan-600", 50, 47); p(41, CELLAR - 49, "rambutan-400", 50, 1); p(41, CELLAR - 49, "rambutan-400", 1, 47); p(44, CELLAR - 2, "longan-950", 6, 2); p(82, CELLAR - 2, "longan-950", 6, 2);
	for (let y = -21; y < 21; y++) for (let x = -21; x < 21; x++) { const d = Math.hypot(x + 0.5, y + 0.5); if (d < 21) p(66 + x, CELLAR - 26 + y, d > 19.5 ? "longan-950" : d > 15 ? (x + y < 0 ? "rambutan-200" : "rambutan-500") : d > 14 ? "longan-900" : x + y < -9 ? "rambutan-300" : "rambutan-400"); }
	for (let i = 0; i < 8; i++) p(66 + Math.round(Math.cos(i * 0.785) * 17) - 1, CELLAR - 26 + Math.round(Math.sin(i * 0.785) * 17) - 1, "longan-900", 2, 2);

	// Ladders from floor to floor.
	for (const [x, top, foot] of LADDERS) {
		p(x - 6, top, "longan-950", 13, SLAB);
		for (const s of [-6, 5]) { p(x + s, top - 9, "persimmon-950", 3, foot - top + 9); p(x + s, top - 9, "persimmon-400", 1, foot - top + 9); }
		for (let y = top - 5; y < foot; y += 5) { p(x - 4, y, "persimmon-300", 9, 1); p(x - 4, y + 1, "persimmon-800", 9, 1); }
	}
	// Whatever pokes through the shell is cut off, then the shell goes round it.
	const [mask, m] = sheet(R * 2, R * 2);
	for (let y = -R; y < R; y++) { const half = Math.floor(Math.sqrt(Math.max(0, (INSIDE + 1) ** 2 - (y + 0.5) ** 2))); if (half) dot(m, R - half, R + y, "#000000", half * 2, 1); }
	g.globalCompositeOperation = "destination-in"; g.drawImage(mask, 0, 0); g.globalCompositeOperation = "source-over";
	for (let y = -R; y < R; y++) for (let x = -R; x < R; x++) {
		const d = Math.hypot(x + 0.5, y + 0.5);
		if (d <= INSIDE || d > R) continue;
		const turn = (x * 0.62 + y * 0.78) / R;
		if (x < -140 && Math.abs(y - HATCH) < 9) { p(x, y, Math.abs(y - HATCH) > 7 ? "persimmon-900" : "longan-800"); continue; }
		p(x, y, d > R - 1.4 ? "persimmon-900" : d < INSIDE + 1.6 ? "persimmon-900" : d < INSIDE + 3 ? "durian-200" : turn > 0.62 + bayer(x + R, y + R) * 0.2 ? "durian-600" : turn > 0.2 + bayer(x + R, y + R) * 0.2 ? "durian-500" : "bruh-base");
	}
	return c;
}
/** Where a lamp hangs, and the ceiling it hangs from. */
const LAMPS: readonly (readonly [x: number, y: number, from: number])[] = [[0, -70, ATTIC + SLAB], [-142, -50, ATTIC + SLAB], [-41, 12, MIDDLE + SLAB], [49, 12, MIDDLE + SLAB], [-54, LOWER + SLAB + 3, LOWER + SLAB], [66, LOWER + SLAB + 3, LOWER + SLAB]];
/** The one between the agents and the meetings is right by the hatch, so the runner is quick. */
const LADDERS: readonly (readonly [x: number, top: number, foot: number])[] = [[-118, ATTIC, MIDDLE], [-118, MIDDLE, LOWER], [6, LOWER, CELLAR]];

/* ---------------------------------------------------------------- who lives there */
const FLOORS = [ATTIC, MIDDLE, LOWER, CELLAR];
interface Goal { floor: number; x: number }
interface Walker { tint: Tint; x: number; y: number; floor: number; goal: Goal; load: string | null; way: number; /** The ladder it's on, and the floor it gets off at. It always finishes a ladder. */ rung: { x: number; to: number } | null; moving: boolean }
const walker = (tint: Tint, floor: number, x: number, load: string | null): Walker => ({ tint, floor, x, y: FLOORS[floor]!, goal: { floor, x }, load, way: -1, rung: null, moving: false });
/** One step nearer to where it's going. True once it's there. */
function travel(m: Walker, dt: number, pace: number): boolean {
	const step = pace * dt;
	m.moving = true;
	if (m.rung) {
		const end = FLOORS[m.rung.to]!;
		m.y += Math.sign(end - m.y) * Math.min(step * 0.85, Math.abs(end - m.y));
		if (m.y === end) { m.floor = m.rung.to; m.rung = null; }
		return false;
	}
	const down = m.goal.floor > m.floor;
	const to = m.floor === m.goal.floor ? m.goal.x : LADDERS[down ? m.floor : m.floor - 1]![0];
	if (Math.abs(to - m.x) > 0.01) { m.way = Math.sign(to - m.x); m.x += m.way * Math.min(step, Math.abs(to - m.x)); return false; }
	if (m.floor !== m.goal.floor) { m.rung = { x: m.x, to: m.floor + (down ? 1 : -1) }; return false; }
	m.moving = false;
	return true;
}
/** They carry things between the rooms, one at a time so there's never much going on at once. */
const porters = [walker("pandan", 0, 30, "rambutan"), walker("persimmon", 2, 96, "pandan"), walker("mangosteen", 3, -80, null)];
const STOPS: readonly (readonly number[])[] = [[-100, -30, 30, 100], [-112, 112], [-96, 96], [-80, -24, 16]];
let [turnOf, rests] = [0, 2.5];
function carry(dt: number) {
	if ((rests -= dt) > 0) return;
	const m = porters[turnOf]!;
	if (!travel(m, dt, 30)) return;
	m.load = m.load ? null : FRUITS[Math.floor(Math.random() * FRUITS.length)]!;
	turnOf = (turnOf + 1) % porters.length;
	const next = porters[turnOf]!;
	const floor = (next.floor + 1 + Math.floor(Math.random() * 3)) % 4;
	next.goal = { floor, x: STOPS[floor]![Math.floor(Math.random() * STOPS[floor]!.length)]! };
	rests = 1.5 + Math.random() * 2;
}
/** A note, or whatever they carry on a holiday. */
export function parcel(g: Ctx, day: Day, x: number, y: number, own: string): void {
	const load = day.holiday && DRESSINGS[day.holiday].load;
	if (load) { load(g, x - 1, y - 2, own.length); return; }
	const [pale, ink] = own === "rambutan" ? ["rambutan-50", "rambutan-400"] : [`${own}-200`, `${own}-500`];
	dot(g, x, y, col("longan-950"), 10, 9); dot(g, x + 1, y + 1, col(pale), 8, 7);
	for (const i of [2, 4]) dot(g, x + 2, y + i, col(ink), i === 2 ? 6 : 4);
}

/* ---------------------------------------------------------------- the dark */
/** By day it only falls when one room is picked out. By night it's always there, and the lamps push it back. */
const GLOWS: readonly (readonly [x: number, y: number, r: number])[] = [[13, ATTIC - 25, 74], [0, -125, 40], [0, -66, 66], [-61, -46, 52], [61, -46, 52], [142, -30, 30], [-146, -24, 50], [-41, 22, 88], [49, 22, 88], [SCREEN, 26, 34], [-150, 56, 34], [-54, LOWER + 12, 66], [66, LOWER + 12, 58]];
const darks = new Map<string, HTMLCanvasElement>();
function dark(late: boolean, only: Room | null): HTMLCanvasElement | null {
	if (!late && !only) return null;
	const key = `${late}${only}`;
	const kept = darks.get(key);
	if (kept) return kept;
	const [c, k] = sheet(R * 2, R * 2);
	const image = k.createImageData(R * 2, R * 2);
	for (let y = -R; y < R; y++) for (let x = -R; x < R; x++) {
		if (Math.hypot(x + 0.5, y + 0.5) > R) continue;
		const mine = roomAt(x + 0.5, y + 0.5);
		let much = only && mine !== only ? 0.62 : 0;
		if (late) {
			let light = 0;
			for (const [lx, ly, r] of GLOWS) if (roomAt(lx, ly) === mine) light = Math.max(light, 1.25 - Math.hypot(x - lx, (y - ly) * 1.1) / r);
			const step = Math.floor(clamp(light) * 3 + bayer(x + R, y + R)) / 3;
			much = mine === null ? 0.2 : only ? (mine === only ? (1 - step) * 0.2 : 0.76) : 0.58 - step * 0.56;
		}
		const i = ((y + R) * R * 2 + x + R) * 4;
		[image.data[i], image.data[i + 1], image.data[i + 2], image.data[i + 3]] = late ? [36, 14, 14, much * 255] : [21, 17, 13, much * 255];
	}
	k.putImageData(image, 0, 0);
	darks.set(key, c);
	return c;
}

/* ---------------------------------------------------------------- the house */
export interface Errand { room: Room; x: number; load: string }
/** The one who runs. It waits by the hatch. */
const WAITS: Goal = { floor: 2, x: -146 };
const PACE = 360;
export type Leg = "wait" | "go" | "find" | "back" | "out";
/** Room round the outside for a hat, a string of lights and snow. */
const MARGIN = 64;
/** Where each holiday's hat is, from the middle of the house: its left, its right and its top. */
const HAT: Record<Holiday, readonly [number, number, number]> = { christmas: [-57, -11, -220], newyear: [-52, -15, -213], lunar: [-50, -17, -210], valentine: [-60, -7, -203], halloween: [-59, -8, -211] };
/** Whether today's hat would be behind the words of the links at the top. `px` is how big a pixel is, and the house is at `cx`, `cy`. */
export function hatMeetsLinks(day: Day, px: number, cx: number, cy: number): boolean {
	if (!day.holiday) return false;
	const [left, right, top] = HAT[day.holiday];
	const words = document.createRange();
	return [...document.querySelectorAll(".nav-link")].some((link) => {
		words.selectNodeContents(link);
		const box = words.getBoundingClientRect();
		return (cx + right) * px > box.left && (cx + left) * px < box.right && (cy + top) * px < box.bottom;
	});
}

export class House {
	leg: Leg = "wait";
	/** The room that's lit: one that's pointed at. */
	picked: Room | null = null;
	/** How far the front has come off, from 0 to 1. */
	open = 0;
	look: Look = { x: 0, y: 0, blink: 0 };
	private errand: Errand | null = null;
	private spent = 0;
	private readonly runner = walker("durian", 2, WAITS.x, null);
	private readonly porters = [walker("pandan", 0, 30, "rambutan"), walker("persimmon", 2, 96, "pandan"), walker("mangosteen", 3, -80, null)];
	private turnOf = 0;
	private rests = 2.5;
	private day!: Day;
	private rooms!: HTMLCanvasElement;
	private inside: Bulb[] = [];
	private outside: Bulb[] = [];
	private trimmings!: HTMLCanvasElement;
	private readonly outer = [sheet(R * 2 + MARGIN * 2, R * 2 + MARGIN * 2), sheet(1, 1)];
	private readonly cut = sheet(R * 2, R * 2);
	private readonly bodies: readonly HTMLCanvasElement[];
	private readonly shell = sheet(R * 2, R * 2, true);
	private readonly halo: HTMLCanvasElement;
	private readonly small: boolean;

	/** `small` leaves off what wouldn't fit over the roof. */
	constructor(day: Day, small = false) {
		this.small = small;
		const front = ball(R);
		this.bodies = [front, dusk(front, [0.82, 0.7, 0.6])];
		// Light from the rooms on the night air, in two thin rings.
		const [halo, h] = sheet(R * 3, R * 3);
		for (let y = 0; y < R * 3; y++) for (let x = 0; x < R * 3; x++) { const d = Math.hypot(x + 0.5 - R * 1.5, y + 0.5 - R * 1.5) / R; if (d > 0.99 && (d < 1.1 ? 0.3 : d < 1.24 ? 0.13 : 0) > bayer(x, y)) dot(h, x, y, col(d < 1.1 ? "persimmon-600+mangosteen-700" : "persimmon-800+mangosteen-700")); }
		this.halo = halo;
		this.dress(day);
	}
	dress(day: Day): void {
		this.day = day;
		const own = day.holiday && DRESSINGS[day.holiday];
		this.rooms = build(!own);
		const [trim, t] = sheet(R * 2, R * 2);
		this.trimmings = trim;
		this.inside = strung(t, () => {
			if (!own) return;
			for (let i = 0; i < 4; i++) own.line(t, [R - 132 + i * 66, R + ATTIC + 6], [R - 66 + i * 66, R + ATTIC + 6], 5, i * 3);
			own.corner(t, R + 139, R + LOWER);
		});
		const [c, g] = sheet(R * 2 + MARGIN * 2, R * 2 + MARGIN * 2);
		const m = R + MARGIN;
		drift(g, m, m, R, day.season);
		this.outside = strung(g, () => {
			if (!own) return;
			const at = (i: number): Spot => { const a = (-170 + i * 20) * (Math.PI / 180); return [m + Math.cos(a) * (R + 1), m + Math.sin(a) * (R + 1)]; };
			for (let i = 0; i < 8; i++) own.line(g, at(i), at(i + 1), i > 1 && i < 6 ? 2 : 0, i * 3);
			if (!this.small) own.topper(g, m - 34, MARGIN + 7, 44);
		});
		this.outer[0] = [c, g];
		const late = dusk(c, [0.72, 0.7, 0.86]);
		this.outer[1] = [late, late.getContext("2d")!];
	}

	/** Sends the runner off, or calls it back. */
	send(errand: Errand | null): void {
		this.errand = errand;
		this.runner.load = null;
		this.spent = 0;
		if (errand) { this.runner.goal = { floor: FLOORS.indexOf(FLOOR[errand.room]), x: errand.x }; this.leg = "go"; }
		else { this.runner.goal = WAITS; this.leg = "wait"; }
	}
	/** Moves everyone along. True when the runner is somewhere new in its errand. */
	step(dt: number): boolean {
		if (calm() || this.open < 1) return false;
		this.carry(dt);
		const before = this.leg;
		if (this.leg === "wait") travel(this.runner, dt, PACE / 3);
		else if (this.leg === "go" && travel(this.runner, dt, PACE)) [this.leg, this.spent] = ["find", 0];
		else if (this.leg === "find" && (this.spent += dt) > 0.35) { this.runner.load = this.errand!.load; this.runner.goal = WAITS; this.leg = "back"; }
		else if (this.leg === "back" && travel(this.runner, dt, PACE)) { this.runner.load = null; this.leg = "out"; }
		return this.leg !== before;
	}
	private carry(dt: number) {
		if ((this.rests -= dt) > 0) return;
		const m = this.porters[this.turnOf]!;
		if (!travel(m, dt, 30)) return;
		m.load = m.load ? null : FRUITS[Math.floor(Math.random() * FRUITS.length)]!;
		this.turnOf = (this.turnOf + 1) % this.porters.length;
		const next = this.porters[this.turnOf]!;
		const floor = (next.floor + 1 + Math.floor(Math.random() * 3)) % 4;
		next.goal = { floor, x: STOPS[floor]![Math.floor(Math.random() * STOPS[floor]!.length)]! };
		this.rests = 1.5 + Math.random() * 2;
	}
	/** The room that's awake: the one pointed at, or the one the runner is looking in. */
	private get awake(): Room | null { return this.leg === "go" || this.leg === "find" ? this.errand!.room : this.leg === "back" ? null : this.picked; }

	paint(g: Ctx, cx: number, cy: number, late: 0 | 1, clock: number): void {
		if (late && this.open > 0) g.drawImage(this.halo, cx - R * 1.5, cy - R * 1.5);
		if (this.open > 0) {
			const [cut, k] = this.cut;
			k.drawImage(this.rooms, 0, 0);
			k.drawImage(this.trimmings, 0, 0);
			this.living(k, clock);
			twinkle(k, this.inside, 0, 0, clock, calm(), true);
			const shade = dark(late === 1, this.awake);
			if (shade) k.drawImage(shade, 0, 0);
			g.drawImage(cut, cx - R, cy - R);
		}
		if (this.open < 1) {
			const [front, f] = this.shell;
			f.clearRect(0, 0, R * 2, R * 2);
			f.drawImage(this.bodies[late]!, 0, 0);
			// Its eyes are windows, and at night the lights are on.
			features(f, R, R, R, this.look, col(late ? "durian-200" : "bruh-eye"));
			if (this.open > 0) {
				const left = f.getImageData(0, 0, R * 2, R * 2);
				for (let y = 0; y < R * 2; y++) for (let x = 0; x < R * 2; x++) {
					// The front goes from the middle out, in clumps. Eyes and mouth stay where they are, because they're in the rooms too.
					const away = Math.hypot(x - R, y - R) / R;
					if (away < 0.955 && hash(x >> 2, y >> 2) * 0.35 + bayer(x, y) * 0.12 + away * 0.55 < this.open * 1.05) left.data[(y * R * 2 + x) * 4 + 3] = 0;
				}
				f.putImageData(left, 0, 0);
			}
			g.drawImage(front, cx - R, cy - R);
		}
		g.drawImage(this.outer[late]![0], cx - R - MARGIN, cy - R - MARGIN);
		twinkle(g, this.outside, cx - R - MARGIN, cy - R - MARGIN, clock, calm(), late === 1);
	}
	/** A little one, with the day's hat on. `edge` is for the one that has to stand out. */
	private one(g: Ctx, tint: Tint, x: number, feet: number, pose: { face: Parameters<typeof bruh>[4]["face"]; turn?: number; edge?: "soft" | "black" }, clock: number, n = 0) {
		bruh(g, dyed(tint), x, feet, pose);
		const hat = hatFor(this.day.holiday);
		if (hat) wear(g, hat, x, feet - 20, calm() ? 0 : Math.round(Math.sin(clock * 2 + n) * 1.2));
	}
	/** Everyone. They're quiet, and only busy in the room that's awake. */
	private living(g: Ctx, clock: number) {
		const still = calm();
		const awake = this.awake;
		const [x0, y0] = [R, R];
		const hop = (on: boolean, n: number, pace = 9) => (still || !on ? 0 : Math.round(Math.abs(Math.sin(clock * pace + n)) * 1.4));
		// Someone blinks now and then.
		const face = (n: number) => (!still && (clock + n * 1.37) % 7 < 0.14 ? "shut" : "calm") as "shut" | "calm";
		// The clock tells the right time.
		const time = now();
		const hand = (turn: number, long: number, ink: string) => { const a = turn * Math.PI * 2; for (let d = -1; d <= long; d++) dot(g, x0 - 0.5 + Math.sin(a) * d, y0 - 137.5 - Math.cos(a) * d, col(ink)); };
		hand(((time.getHours() % 12) + time.getMinutes() / 60) / 12, 6, "longan-950");
		hand(time.getMinutes() / 60, 10, "longan-950");
		if (!still) hand(time.getSeconds() / 60, 10, "lychee-500");
		dot(g, x0 - 1, y0 - 138, col("longan-950"), 2, 2);

		this.one(g, "mangosteen", x0, y0 + ATTIC - 13 - hop(awake === "notes", 0, 5), { face: face(1), turn: awake === "notes" && !still ? Math.sin(clock * 1.6) * 0.8 : 0 }, clock, 1);
		dot(g, x0 - 20, y0 + ATTIC - 14, col("persimmon-400"), 40, 1);
		const blink = !still && clock % 5.5 < 0.12;
		features(g, x0, y0, R, { x: 0, y: 0, blink: blink ? 1 : 0 }, col("bruh-eye"), null);
		if (!blink) this.screens(g, clock, awake === "agents" && !still);
		for (const [n, [x, tint]] of ([[-72, "blueberry"], [-6, "dragonfruit"], [64, "rambutan"]] as const).entries()) {
			this.one(g, tint, x0 + x, y0 + MIDDLE - 11 - hop(awake === "agents", n * 2, 7), { face: face(n + 2), turn: 0 }, clock, n + 2);
			dot(g, x0 + x - 9, y0 + MIDDLE - 15, col("persimmon-300"), 18, 1); dot(g, x0 + x - 9, y0 + MIDDLE - 14, col("persimmon-600"), 18, 2); dot(g, x0 + x - 9, y0 + MIDDLE - 12, col("persimmon-950"), 18, 1);
			dot(g, x0 + x - 7, y0 + MIDDLE - 17, col("longan-950"), 14, 2); dot(g, x0 + x - 6, y0 + MIDDLE - 17, col("rambutan-300"), 12, 1);
		}
		for (let y = 0; y < 6; y++) for (let i = 0; i < 4; i++) dot(g, x0 + 135 + i * 4, y0 + MIDDLE - 46 + y * 8, col(hash(i + y * 4, still ? 1 : Math.floor(clock * (awake === "agents" ? 4 : 0.5) + i * 0.7)) > 0.45 ? (y % 3 ? "pandan-400" : "persimmon-400") : "longan-700"), 2, 2);
		// The meeting. One talks at a time, and the wall draws it.
		const talks = awake === "meetings";
		const talk = still ? 1 : Math.floor(clock / 2.4) % 5;
		const SEATS = [[-56, "pandan"], [-26, "persimmon"], [4, "rambutan"], [34, "blueberry"], [64, "dragonfruit"]] as const;
		for (const [n, [x, tint]] of SEATS.entries()) this.one(g, tint, x0 + x, y0 + 44 - hop(talks && n === talk, n, 11), { face: talks && n === talk && !still && Math.floor(clock * 7) % 2 ? "fear" : face(n + 5), turn: talks ? Math.sign(talk - n) * 0.9 : 0 }, clock, n + 5);
		if (talks && !hatFor(this.day.holiday)) {
			const bx = x0 + SEATS[talk]![0];
			dot(g, bx - 9, y0 + 9, col("longan-950"), 19, 11); dot(g, bx - 8, y0 + 10, col("rambutan-50"), 17, 9); dot(g, bx - 1, y0 + 20, col("longan-950"), 3, 2); dot(g, bx, y0 + 19, col("rambutan-50"), 1, 2);
			for (let i = 0; i < 3; i++) dot(g, bx - 5 + i * 4, y0 + 14 - (!still && Math.floor(clock * 5) % 3 === i ? 1 : 0), col("rambutan-600"), 2, 2);
		}
		features(g, x0, y0, R, undefined, null);
		dot(g, x0 - 64, y0 + 41, col("lychee-300"), 136, 1); dot(g, x0 - 64, y0 + 52, col("lychee-600"), 136, 1);
		for (const x of [-52, 56]) { dot(g, x0 + x, y0 + 53, col("lychee-800"), 4, 19); dot(g, x0 + x, y0 + 53, col("lychee-600"), 1, 19); }
		for (let i = 0; i < 20; i++) { const t = still ? 3 : clock; const tall = talks ? 1 + Math.round(Math.abs(Math.sin(t * 9 + i * 1.7) * Math.sin(i * 0.6 + t * 2.2)) * 8) : 1; dot(g, x0 + SCREEN - 21 + i * 2, y0 + LOWER - 46 - tall, col("dragonfruit-400"), 1, tall * 2); }
		const turn = awake === "vault" && !still ? clock * 1.4 : 0.4;
		for (let i = 0; i < 3; i++) for (let r = -8; r <= 8; r++) dot(g, x0 + 66 + Math.cos(turn + i * 1.047) * r, y0 + CELLAR - 26 + Math.sin(turn + i * 1.047) * r, col("longan-900"), 2, 2);
		for (const m of [...this.porters, this.runner]) {
			const runs = m === this.runner;
			const going = m.moving && (runs || this.rests <= 0);
			const [mx, my] = [x0 + Math.round(m.x), y0 + Math.round(m.y) - (m.rung || !going ? 0 : hop(true, m.x * 0.02, runs ? 17 : 10) * (runs ? 3 : 2))];
			this.one(g, m.tint, mx, my, { face: runs && this.leg === "find" ? "joy" : runs && going ? "strain" : face(m.x), turn: going && !m.rung ? m.way * 0.9 : runs && !going ? -0.7 : 0, edge: runs ? "black" : "soft" }, clock, m.x);
			if (m.load) parcel(g, this.day, mx - 5, my - (hatFor(this.day.holiday) ? 34 : 28), m.load);
		}
		if (this.leg === "find") for (const [dx, high] of [[-1, 6], [-1, 2]] as const) dot(g, x0 + this.runner.x + dx, y0 + this.runner.y - (high === 6 ? 32 : 24), col("lychee-600"), 3, high);
	}
	/** Each monitor is an eye: the logo's own size and place. What an agent is writing runs across it, dim enough that it stays an eye. */
	private screens(g: Ctx, clock: number, busy: boolean) {
		for (const [n, x0] of [-85, 37].entries()) {
			const own = n ? "blueberry" : "pandan";
			for (let row = 0; row < 3; row++) {
				const t = clock * 1.3 + n * 0.5;
				const at = busy ? row + Math.floor(t) : row + 2;
				const long = 8 + Math.floor(hash(at, n) * 26);
				dot(g, R + x0 + 5 + Math.floor(hash(at, 4) * 3) * 3, R - 50 + row * 3, col(busy ? `${own}-${row === 2 ? 300 : 500}` : row === 2 ? `${own}-700` : `${own}-900`), row === 2 && busy ? Math.floor((t % 1) * long) : long, 1);
			}
		}
	}
}
