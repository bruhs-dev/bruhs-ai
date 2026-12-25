/** What day it is for the scenery, on the visitor's own calendar. The holidays are Longidude's. */
export type Holiday = "christmas" | "newyear" | "lunar" | "valentine" | "halloween";
export type Season = "spring" | "summer" | "autumn" | "winter";

type Days = readonly (readonly [Holiday, first: readonly [month: number, day: number], last: readonly [month: number, day: number]])[];
const HOLIDAYS: Days = [
	["newyear", [1, 1], [1, 1]],
	["valentine", [2, 14], [2, 14]],
	["halloween", [10, 29], [10, 31]],
	["christmas", [12, 20], [12, 26]],
	["newyear", [12, 31], [12, 31]],
];
/** How many days after January 20 each lunar year begins, from 2027 to 2100. It goes by the moon over China, and a browser's own Chinese calendar is a day out in some years, so these are the Hong Kong Observatory's. */
const LUNAR = [
	17, 6, 24, 14, 3, 22, 11, 30, 19, 8, 26, 15, 4, 23, 12, 2, 21, 10, 28, 17, 6, 25, 13, 3, 22,
	12, 30, 19, 8, 26, 15, 4, 23, 13, 1, 20, 9, 28, 16, 6, 25, 14, 3, 22, 11, 30, 18, 7, 26, 16,
	4, 23, 13, 2, 20, 9, 28, 17, 6, 25, 14, 4, 21, 10, 29, 18, 7, 26, 16, 5, 23, 12, 1, 20,
];

function during(days: Days, date: Date): Holiday | null {
	const now = (date.getMonth() + 1) * 100 + date.getDate();
	return days.find(([, [m, d], [n, e]]) => now >= m * 100 + d && now <= n * 100 + e)?.[0] ?? null;
}
/** Lunar New Year is kept from its eve to its third day. */
function lunar(date: Date): boolean {
	const year = date.getFullYear();
	const first = LUNAR[year - 2027];
	if (!first) return false;
	const days = (Date.UTC(year, date.getMonth(), date.getDate()) - Date.UTC(year, 0, 20 + first)) / 864e5;
	return days >= -1 && days <= 2;
}
export const holidayOn = (date: Date): Holiday | null => (lunar(date) ? "lunar" : during(HOLIDAYS, date));
const SEASONS = ["winter", "winter", "spring", "spring", "spring", "summer", "summer", "summer", "autumn", "autumn", "autumn", "winter"] as const;
/** The time zones where the year runs the other way round. */
const SOUTH = /^(Australia|Antarctica)\/|^Pacific\/(Auckland|Chatham|Fiji|Tongatapu|Apia|Noumea|Port_Moresby)|^America\/(Argentina\/.+|Buenos_Aires|Sao_Paulo|Bahia|Santiago|Punta_Arenas|Montevideo|Asuncion|La_Paz|Lima|Cuiaba|Campo_Grande)$|^Africa\/(Johannesburg|Maseru|Mbabane|Maputo|Harare|Lusaka|Windhoek|Gaborone|Luanda)$|^Indian\/(Mauritius|Reunion|Antananarivo)$/;
export const southern = (zone: string): boolean => SOUTH.test(zone);
export const seasonOn = (date: Date, south = false): Season => SEASONS[(date.getMonth() + (south ? 6 : 0)) % 12]!;
export const nightAt = (date: Date): boolean => date.getHours() >= 18 || date.getHours() < 7;
/** How far the moon is through its round: 0 is new, 0.5 is full. It counts from the new moon of January 6, 2000. */
export const moonOn = (date: Date): number => { const round = (date.getTime() - Date.UTC(2000, 0, 6, 18, 14)) / 864e5 / 29.530588853; return round - Math.floor(round); };
