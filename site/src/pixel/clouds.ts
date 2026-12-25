/** Fair-weather clouds, heaped from puffs, from Longidude. */
import { clamp, hash, mix, raster } from "./ink.ts";

interface Habit {
	many: number;
	w: readonly [number, number];
	h: readonly [number, number];
	/** How much wider than tall a puff is. */
	flat: number;
	/** Where they hang, from 0 under the words at the top to 1 over the far shore. */
	y: readonly [number, number];
	/** Rows of puffs from the bottom up: how far they reach in from the ends, how high and how big. There are as many in each
	 * as it takes for them to run together. */
	rows: readonly (readonly [inset: number, up: number, r: number])[];
	/** Cut off level underneath. */
	level?: boolean;
	/** How far it leans over as it goes up. */
	lean?: number;
}
export interface Cloud { art: HTMLCanvasElement; x: number; y: number }
const HEAPS: Habit = { many: 6, w: [64, 138], h: [30, 48], flat: 1, y: [0, 0.95], rows: [[0.08, 0.12, 0.17], [0.22, 0.34, 0.23], [0.36, 0.56, 0.22]], level: true };
/** How wide the sky is before the same clouds come round again. */
export const ROUND = 760;
/** Every tone is the whole cloud again, a little smaller and nearer the light, so edges stay scalloped. */
function puffed(w: number, h: number, seed: number, { rows, flat, level = false, lean = 0 }: Habit, ramp: readonly string[]) {
	const floor = level ? h - 3 : h;
	const puffs = rows.flatMap(([inset, up, r], n) => {
		const many = 1 + Math.ceil(((1 - 2 * inset) * w) / (h * r * flat * 0.95));
		return Array.from({ length: many }, (_, i): [number, number, number] => {
		const u = many === 1 ? 0.5 : i / (many - 1);
		const slip = (hash(seed, 9 + n) - 0.5) * 0.14 * (n ? 1 : 0) + lean * (up - 0.45);
		const across = many === 1 ? inset + slip : mix(inset, 1 - inset, u) + slip;
		return [w * across + (hash(i, seed + n) - 0.5) * 5, floor - h * (up + Math.sin(u * Math.PI) * 0.08 + (hash(i + 5, seed + n) - 0.5) * r * 0.5), h * r * (0.78 + Math.sin(u * Math.PI) * 0.22 + hash(seed + n, i) * 0.3)];
		});
	});
	// Puffs reach past the size that was asked for, and a cloud cut off by its own sheet looks sawn.
	const [left, top] = [Math.floor(Math.min(...puffs.map(([a, , r]) => a - r * flat))) - 1, Math.floor(Math.min(...puffs.map(([, b, r]) => b - r))) - 1];
	const [right, foot] = [Math.ceil(Math.max(...puffs.map(([a, , r]) => a + r * flat))) + 1, level ? floor + 1 : Math.ceil(Math.max(...puffs.map(([, b, r]) => b + r))) + 1];
	const near = clamp((h * Math.max(...rows.map((row) => row[2]))) / 6, 0.35, 1);
	const steps = ([[0, 0, 1], [1, 2, 0.97], [2, 5, 0.9], [3.5, 8, 0.84], [5, 12, 0.76]] as const).slice(0, ramp.length);
	return raster(right - left, foot - top, (col, row) => {
		const [x, y] = [left + col, top + row];
		let tone = -1;
		for (const [n, [dx, dy, s]] of steps.entries()) if (puffs.some(([a, b, r]) => Math.hypot((x - a) / flat + dx * 0.7 * near, y - b + dy * 0.62 * near) <= r * s)) tone = n;
		return ramp[tone] ?? null;
	});
}
/** A land's clouds, spread round the sky. */
export function cloudsOf(seed: number, ramp: readonly string[]): Cloud[] {
	const habit = HEAPS;
	return Array.from({ length: habit.many }, (_, i) => {
		const of = ([least, most]: readonly [number, number], k: number) => mix(least, most, hash(i + 2, seed + k));
		// Taken in turn from high to low, so two that are side by side are never level.
		const level = ((i * 0.618) % 1) * 0.7 + hash(i, seed + 4) * 0.3;
		return { art: puffed(Math.round(of(habit.w, 0)), Math.round(of(habit.h, 9)), i + seed, habit, ramp), x: ((i + (hash(i, seed) - 0.5) * 0.7) / habit.many) * ROUND, y: mix(habit.y[0], habit.y[1], level) };
	});
}
