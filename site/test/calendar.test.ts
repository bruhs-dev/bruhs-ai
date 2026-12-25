import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { describe, it } from "node:test";
import vm from "node:vm";
import { holidayOn, moonOn, nightAt, seasonOn, southern } from "../src/pixel/calendar.ts";

const on = (year: number, month: number, day: number, hour = 12) => new Date(year, month - 1, day, hour);

describe("holidays", () => {
  it("start and end on their days", () => {
    const days: [Date, string | null][] = [
      [on(2026, 10, 28), null], [on(2026, 10, 29), "halloween"], [on(2026, 10, 31, 23), "halloween"], [on(2026, 11, 1), null],
      [on(2026, 12, 19), null], [on(2026, 12, 20, 0), "christmas"], [on(2026, 12, 26), "christmas"], [on(2026, 12, 27), null],
      [on(2026, 12, 31), "newyear"], [on(2027, 1, 1), "newyear"], [on(2027, 1, 2), null],
      [on(2027, 2, 13), null], [on(2027, 2, 14), "valentine"], [on(2027, 2, 15), null],
    ];
    for (const [date, holiday] of days) assert.equal(holidayOn(date), holiday, date.toDateString());
  });

  it("keep Lunar New Year from its eve to its third day", () => {
    // February 6, 2027, January 26, 2028 and February 13, 2029.
    for (const [year, month, day] of [[2027, 2, 6], [2028, 1, 26], [2029, 2, 13]] as const) {
      const kept = [-2, -1, 0, 1, 2, 3].map((off) => holidayOn(on(year, month, day + off)) === "lunar");
      assert.deepEqual(kept, [false, true, true, true, true, false], String(year));
    }
  });

  it("leave Lunar New Year out of years the table doesn't have", () => {
    assert.equal(holidayOn(on(2026, 2, 17)), null);
    assert.equal(holidayOn(on(2101, 1, 29)), null);
  });
});

describe("seasons", () => {
  it("follow the month and turn round south of the equator", () => {
    assert.deepEqual([1, 4, 7, 10, 12].map((m) => seasonOn(on(2026, m, 15))), ["winter", "spring", "summer", "autumn", "winter"]);
    assert.deepEqual([1, 4, 7, 10, 12].map((m) => seasonOn(on(2026, m, 15), true)), ["summer", "autumn", "winter", "spring", "summer"]);
    assert.ok(southern("Australia/Sydney") && southern("America/Sao_Paulo"));
    assert.ok(!southern("America/New_York") && !southern("Europe/London"));
  });
});

it("knows a full moon from a new one", () => {
  // Full on January 3, 2026 and new on January 18.
  assert.ok(Math.abs(moonOn(new Date("2026-01-03T10:03Z")) - 0.5) < 0.03);
  const fresh = moonOn(new Date("2026-01-18T19:52Z"));
  assert.ok(Math.min(fresh, 1 - fresh) < 0.03);
});

describe("when.js", () => {
  const source = readFileSync(new URL("../public/when.js", import.meta.url), "utf8");
  function run(hour: number, search = "", kept: string | null = null) {
    const set: Record<string, string> = {};
    vm.runInNewContext(source, {
      URLSearchParams,
      Date: class { getHours() { return hour; } },
      location: { search },
      sessionStorage: { getItem: () => kept },
      document: { documentElement: { setAttribute: (name: string, value: string) => { set[name] = value; } }, querySelector: () => null },
    });
    return set["data-time"];
  }
  it("agrees with the scenery about when it's night", () => {
    for (let hour = 0; hour < 24; hour += 1) assert.equal(run(hour), nightAt(on(2026, 6, 1, hour)) ? "night" : "day", `${hour}:00`);
  });
  it("puts the address first, then the visitor's choice, then the clock", () => {
    assert.equal(run(12, "", "night"), "night");
    assert.equal(run(12, "?time=day", "night"), "day");
    assert.equal(run(12, "?time=noon", "nonsense"), "day");
  });
});
