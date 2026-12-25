/** The picture on the social card: the house from Home, by day, with everyone at work. */
import { HATCH, HATCH_X, House } from "../src/pixel/house.ts";
import { bruh } from "../src/pixel/bruh.ts";
import { col } from "../src/pixel/ink.ts";
import { outdoors } from "../src/pixel/outdoors.ts";
import type { Day } from "../src/pixel/when.ts";

const [W, H, PX] = [800, 420, 1.5];
const day: Day = { holiday: null, season: "summer", moon: 0, year: 2027 };
// The clock on the wall tells the time. Here it's always ten past ten, so that the card comes out the same.
globalThis.Date = class extends Date { constructor() { super(2026, 6, 15, 10, 10); } } as DateConstructor;
const [cx, cy] = [604, 214];
const canvas = document.querySelector<HTMLCanvasElement>(".house")!;
[canvas.width, canvas.height] = [W, H];
const g = canvas.getContext("2d")!;
const outside = outdoors({ w: W, h: H, ground: cy + 152, cx, half: 108, wide: true, light: [cx - 196, 44] }, day);
const house = new House(day);
house.open = 1;
outside.back(g, 0, 0);
house.paint(g, cx, cy, 0, 3);
outside.front(g, 0, 0);

const mark = document.querySelector<HTMLCanvasElement>(".mark")!;
[mark.width, mark.height] = [22, 22];
bruh(mark.getContext("2d")!, col, 11, 21, { face: "calm" });

// The bubble's point is at the hatch, like it is on Home.
const say = document.querySelector<HTMLElement>(".say")!;
say.style.top = `${(cy + HATCH) * PX}px`;
say.style.right = `${1200 - (cx + HATCH_X - 11) * PX}px`;
const tail = document.querySelector<HTMLElement>(".tail")!;
tail.style.top = `${(cy + HATCH) * PX - 15}px`;
tail.style.left = `${(cx + HATCH_X - 11) * PX}px`;

Promise.all(["700 20px Xenon", "750 20px Neon"].map((font) => document.fonts.load(font))).then(([a, b]) => { if (a?.length && b?.length) document.title = "ready"; });
