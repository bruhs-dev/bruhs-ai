/** What time and what day the scenery is in. `public/when.js` has set day or night before this loads. */
import { type Holiday, holidayOn, moonOn, nightAt, type Season, seasonOn, southern } from "./calendar.ts";

export interface Day { holiday: Holiday | null; season: Season; moon: number; year: number }

const root = document.documentElement;
const params = new URLSearchParams(location.search);
const asked = /^(\d{4})-(\d\d?)-(\d\d?)$/.exec(params.get("date") ?? "");
/** The visitor's clock, or the day in `?date=` at this time of day. */
export function now(): Date {
	const date = new Date();
	if (asked) date.setFullYear(Number(asked[1]), Number(asked[2]) - 1, Number(asked[3]));
	return date;
}
function today(): Day {
	const date = now();
	// The New Year being kept is the one that's coming, until it's here.
	return { holiday: holidayOn(date), season: seasonOn(date, southern(Intl.DateTimeFormat().resolvedOptions().timeZone)), moon: moonOn(date), year: date.getFullYear() + (date.getMonth() > 5 ? 1 : 0) };
}
export let day: Day = today();
export let night = root.dataset.time === "night";

const hears = new Set<() => void>();
/** Called when night falls or lifts, and when the day changes on a page that's been left open. */
export const onChange = (hear: () => void): void => { hears.add(hear); };

function tell() {
	root.dataset.season = day.season;
	if (day.holiday) root.dataset.holiday = day.holiday; else delete root.dataset.holiday;
	for (const hear of hears) hear();
}
let settling = 0;
function turn(to: boolean) {
	if (to === night) return;
	night = to;
	clearTimeout(settling);
	// The words change color once the sky is halfway there.
	settling = window.setTimeout(() => {
		root.dataset.time = to ? "night" : "day";
		document.querySelector('meta[name="theme-color"]')?.setAttribute("content", to ? "#191722" : "#7db0ff");
	}, matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 350);
	tell();
}
const stored = () => { try { return sessionStorage.getItem("time"); } catch { return null; } };
let chosen = params.has("time") || stored() !== null;
/** The visitor's own choice, which the clock leaves alone from then on. */
export function choose(to: boolean): void {
	chosen = true;
	try { sessionStorage.setItem("time", to ? "night" : "day"); } catch { /* It still holds for this page. */ }
	turn(to);
}
function check() {
	const next = today();
	if (next.holiday !== day.holiday || next.season !== day.season) { day = next; tell(); }
	if (!chosen) turn(nightAt(now()));
}
setInterval(check, 30_000);
document.addEventListener("visibilitychange", check);
tell();
