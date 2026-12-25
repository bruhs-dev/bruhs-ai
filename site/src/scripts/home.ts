/** Home: the house, and what happens when it's asked something. */
import { clamp, type Ctx, mix, sheet } from "../pixel/ink.ts";
import { BOXES, type Errand, HATCH, HATCH_X, hatMeetsLinks, House, parcel, R, type Room, roomAt } from "../pixel/house.ts";
import { type Outdoors, outdoors } from "../pixel/outdoors.ts";
import { calm, dayAndNight, fitPixel, loop } from "../pixel/stage.ts";
import { day, night, onChange } from "../pixel/when.ts";

const $ = <T extends HTMLElement>(what: string) => document.querySelector<T>(what)!;
const TOLD: Record<Room, readonly [name: string, about: string]> = {
	notes: ["Notes", "Everything you've written, and one search that finds it."],
	agents: ["Agents", "Claude Code, Codex and others work side by side, each in its own thread."],
	meetings: ["Meetings", "Bruhs records and transcribes them on this computer, then writes up the notes."],
	tasks: ["Tasks", "What you said you'd do, with a link back to where you said it."],
	vault: ["Storage", "Your workspace is stored on your own computer."],
};
interface Ask extends Errand { ask: string; going: string; answer: string; from: string }
const ASKS: readonly Ask[] = [
	{ ask: "When do we launch?", room: "meetings", x: -78, load: "dragonfruit", going: "Checking your meetings", answer: "Thursday at 2 PM", from: "Priya, in Tuesday's call." },
	{ ask: "What did I promise Sam?", room: "tasks", x: -30, load: "blueberry", going: "Checking your tasks", answer: "The deck, by Friday", from: "It's on your board, from Monday's chat." },
	{ ask: "What was that ramen place?", room: "notes", x: 34, load: "persimmon", going: "Checking your notes", answer: "Tonchin, on 36th Street", from: "You wrote it down in March." },
];

const canvas = $<HTMLCanvasElement>("canvas.scene");
const out = canvas.getContext("2d")!;
const [say, tail, said, button] = [$(".say"), $(".tail"), $("[data-said]"), $<HTMLButtonElement>("[data-ask]")];
const doors = [...document.querySelectorAll<HTMLButtonElement>("[data-room]")];
const params = new URLSearchParams(location.search);

const line = (what: string, text: string) => { const e = document.createElement(what); e.textContent = text; return e; };
const tip = ([name, about]: readonly [string, string]) => [line("strong", name), line("span", about)];
const reply = (a: Ask) => [line("small", a.ask), line("strong", a.answer), line("span", a.from)];
let next = 0;
const offer = () => { button.textContent = ASKS[next]!.ask; };

/* ---------------------------------------------------------------- where things are */
let [W, H, px, cx, cy] = [1, 1, 1, 0, 0];
let tall = false;
/** Whether a hat on the roof would be in the way of the bubble or the links. */
let bare = false;
let house!: House;
let outside!: Outdoors;
let layer: readonly [HTMLCanvasElement, Ctx] = sheet(1, 1);
let dimmed = Number(night);
const sideways = matchMedia("(max-aspect-ratio: 1/1), (max-width: 759px) and (min-height: 501px), (max-width: 479px)");

function fit() {
	const [w, h] = [innerWidth, innerHeight];
	const before = bare;
	tall = sideways.matches;
	const ground = h < 700 ? 52 : 62;
	px = tall ? fitPixel(Math.min(w / 364, (h - ground - 38 - words()) / (R + 152)), 0.375) : fitPixel(Math.min(w / 680, h / 425), 0.5);
	[W, H] = [Math.ceil(w / px), Math.ceil(h / px)];
	// The grass starts higher on a short screen, so the links on it stay readable.
	[cx, cy] = tall ? [Math.round(W / 2), H - Math.round(ground / px) - 152] : [Math.round(Math.max(W * 0.705, W - R - 130)), Math.round(H * 0.5) + 1];
	bare = tall || h < 560 || hatMeetsLinks(day, px, cx, cy);
	[canvas.width, canvas.height] = [W, H];
	canvas.style.width = `${W * px}px`;
	layer = sheet(W, H);
	if (!house || before !== bare) { const open = house?.open; house = new House(day, bare); house.open = open ?? (calm() ? 1 : 0); }
	set();
	for (const b of doors) {
		const [left, right, top, foot] = BOXES[b.dataset.room as Room];
		Object.assign(b.style, { left: `${(cx + left) * px}px`, top: `${(cy + top) * px}px`, width: `${(right - left) * px}px`, height: `${(foot - top) * px}px` });
	}
	place();
	wake?.();
}
const set = () => { outside = outdoors({ w: W, h: H, ground: cy + 152, cx, half: 108, wide: !tall, light: tall ? null : [cx - R + 2, 48] }, day); };
/** How much of a tall screen the bar, the words and the bubble at its longest take. The house gets the rest. */
function words(): number {
	Object.assign($("main").style, { height: "auto", maxHeight: "none" });
	const top = $(".nav").getBoundingClientRect().bottom + $(".get-row").getBoundingClientRect().bottom - $("h1").getBoundingClientRect().top;
	say.style.width = `${acrossTall()}px`;
	return top + longest(ASKS.map(reply));
}
/** Makes the bubble tall enough for the longest of these, so that it keeps its size as it talks. */
function longest(lines: HTMLElement[][]): number {
	const now = [...said.childNodes];
	say.style.minHeight = "";
	const most = Math.max(...lines.map((each, i) => { said.replaceChildren(...each); button.textContent = ASKS[i % ASKS.length]!.ask; return say.offsetHeight; }));
	said.replaceChildren(...now);
	offer();
	say.style.minHeight = `${most}px`;
	return most;
}
const acrossTall = () => Math.min(innerWidth - 32, 420);
/** Puts the bubble beside the hatch, or over the roof. */
function place() {
	const box = say.style;
	const main = $("main");
	const fits = () => {
		const room = `${Math.max(76, say.getBoundingClientRect().top - $(".nav").getBoundingClientRect().bottom - (innerHeight < 320 ? 4 : 12))}px`;
		Object.assign(main.style, { maxHeight: room, height: room });
		return main.scrollHeight <= main.clientHeight;
	};
	if (tall) {
		delete main.dataset.fit;
		const wide = acrossTall();
		const roof = (cy - R) * px;
		Object.assign(box, { left: `${(innerWidth - wide) / 2}px`, width: `${wide}px`, top: "auto", bottom: `${innerHeight - roof + 16}px`, translate: "none" });
		Object.assign(tail.style, { left: `${innerWidth / 2 - 6}px`, top: `${roof - 20}px` });
	} else {
		const point = (cx + HATCH_X - 3) * px;
		const left = $("h1").getBoundingClientRect().left;
		const wide = Math.min(point - 12 - left, 620);
		const y = (cy + HATCH) * px;
		Object.assign(box, { left: `${point - 12 - wide}px`, width: `${wide}px`, top: `${y}px`, bottom: "auto", translate: "0 -50%" });
		Object.assign(tail.style, { left: `${point - 12}px`, top: `${y - 10}px` });
		// The words keep clear of it. On a short window they get smaller first, then fewer.
		for (const fit of ["", "snug", "tight"]) {
			main.dataset.fit = fit;
			longest([...ASKS.map(reply), ...Object.values(TOLD).map(tip)]);
			if (fits()) return;
		}
	}
	fits();
}

/* ---------------------------------------------------------------- asking and looking in */
let asked: Ask | null = null;
let told = false;
/** Seconds into the throw, or null when nothing's in the air. */
let thrown: number | null = null;
const THROW = 0.34;
let [pointed, held]: [Room | null, Room | null] = [null, null];
let shows = "";
function look() {
	const room = asked && !told ? null : (pointed ?? held);
	house.picked = room;
	const key = room ?? (asked ? `${asked.ask}${told ? "told" : house.leg}` : "idle");
	if (key !== shows) {
		shows = key;
		if (room) said.replaceChildren(...tip(TOLD[room]));
		else if (!asked) said.replaceChildren(line("strong", "Ask it something"), line("span", "A Bruh runs to find the answer. Or look in a room."));
		else if (told) said.replaceChildren(...reply(asked));
		else said.replaceChildren(line("small", asked.ask), line("strong", house.leg === "back" || house.leg === "out" ? "Found it" : asked.going));
		if (tall) place();
	}
	for (const b of doors) b.setAttribute("aria-pressed", String(b.dataset.room === held));
	wake?.();
}
function ask() {
	asked = ASKS[next]!;
	next = (next + 1) % ASKS.length;
	[held, thrown, told] = [null, null, calm()];
	if (told) offer(); else house.send(asked);
	look();
}
let touched = false;
button.addEventListener("click", () => { touched = true; said.setAttribute("aria-live", "polite"); if (!asked || told) ask(); });

const under = (e: MouseEvent) => (house.open < 1 ? null : roomAt(e.clientX / px - cx, e.clientY / px - cy));
canvas.addEventListener("pointermove", (e) => {
	if (e.pointerType === "touch") return;
	const at = under(e);
	if (at === pointed) return;
	touched = true;
	pointed = at;
	canvas.style.cursor = at ? "pointer" : "";
	look();
});
canvas.addEventListener("pointerleave", () => { pointed = null; look(); });
canvas.addEventListener("click", (e) => { touched = true; const at = under(e); held = at === held ? null : at; look(); });
// For the keyboard and for screen readers. A pointer goes by the picture.
for (const b of doors) {
	const pick = () => { touched = true; said.setAttribute("aria-live", "polite"); held = b.dataset.room as Room; look(); };
	b.addEventListener("focus", () => { if (b.matches(":focus-visible")) pick(); });
	b.addEventListener("blur", () => { held = null; look(); });
	b.addEventListener("click", pick);
}
addEventListener("keydown", (e) => { if (e.key === "Escape" && held) { held = null; look(); } });

/* ---------------------------------------------------------------- the picture */
let shut = calm() ? 0 : 0.7;
/** Until the house is asked something, it asks itself once, so that everyone sees what it does. */
let idle = 1.6;
let wake: (() => void) | undefined;
fit();
offer();
look();
for (const each of [say, tail, $(".doors")]) each.hidden = false;
fit();
wake = loop((dt, clock) => {
	if (calm()) house.open = 1;
	else if (shut > 0) shut -= dt;
	else if (house.open < 1) house.open = Math.min(1, house.open + dt / 1.5);
	else if (!touched && !asked && !document.hidden && (idle -= dt) < 0) ask();
	const moved = house.step(dt);
	if (house.leg === "out" && asked && !told) {
		if (moved) thrown = 0;
		if (thrown !== null && (thrown += dt) > THROW) { thrown = null; told = true; house.send(null); offer(); look(); }
	}
	if (moved) look();
	dimmed = calm() ? Number(night) : clamp(dimmed + (night ? dt : -dt) / 0.7);
	dayAndNight(out, layer, dimmed, (g, late) => {
		outside.back(g, late, clock);
		house.paint(g, cx, cy, late, clock);
		outside.front(g, late, clock);
	});
	if (thrown !== null && asked) {
		// Out of the hatch and into the bubble.
		const t = clamp(thrown / THROW);
		const box = said.getBoundingClientRect();
		const [ax, ay, bx, by] = [cx + HATCH_X - 6, cy + HATCH, (box.left + box.width / 2) / px, (tall ? box.bottom + 24 : box.top) / px];
		parcel(out, day, Math.round(mix(ax, bx, t)) - 5, Math.round(mix(ay, by, t) - Math.sin(t * Math.PI) * 40) - 4, asked.load);
	}
});
onChange(() => { house.dress(day); set(); wake?.(); });
let sized = 0;
addEventListener("resize", () => { cancelAnimationFrame(sized); sized = requestAnimationFrame(fit); });
document.fonts.ready.then(fit);
if (params.get("room") && params.get("room")! in TOLD) { touched = true; house.open = 1; held = params.get("room") as Room; look(); }
if (params.has("ask")) { touched = true; house.open = 1; shut = 0; next = (Number(params.get("ask")) || 0) % ASKS.length; ask(); }
