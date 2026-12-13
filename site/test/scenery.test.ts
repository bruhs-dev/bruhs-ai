import assert from "node:assert/strict";
import { it } from "node:test";
import { scenery } from "../src/scripts/scenery.ts";

function checkSky(format: "wide" | "vertical") {
  // Record the sky dots without rasterizing the tree paths in Node.
  class Path {
    moveTo() {}
    lineTo() {}
    closePath() {}
    arc() {}
  }
  const original = Object.getOwnPropertyDescriptor(globalThis, "Path2D");
  Object.defineProperty(globalThis, "Path2D", { configurable: true, value: Path });
  try {
    const trails = new Set<number>();
    const stars = [new Set<number>(), new Set<number>(), new Set<number>()];
    const ctx = {
      fillStyle: "",
      globalAlpha: 1,
      arc(x: number, y: number) {
        const third = Math.floor(format === "wide" ? (3 * x) / 1280 : y / 300);
        if (this.fillStyle === "#ff9a40") trails.add(third);
        if (this.fillStyle === "#ffd69a") stars[third]?.add(this.globalAlpha);
      },
      beginPath() {},
      moveTo() {},
      fill() {},
      clearRect() {},
      quadraticCurveTo() {},
      stroke() {},
      save() {},
      translate() {},
      rotate() {},
      restore() {},
    };
    const { paint } = scenery(ctx as unknown as CanvasRenderingContext2D, format);
    for (let i = 0; i < 48; i++) paint(i / 3);
    assert.deepEqual(trails, new Set([0, 1, 2]));
    assert.ok(stars.every((levels) => levels.size > 100));
  } finally {
    if (original) Object.defineProperty(globalThis, "Path2D", original);
    else Reflect.deleteProperty(globalThis, "Path2D");
  }
}

it("twinkles and sends comet trails through every third of the wide sky", () => checkSky("wide"));
it("animates the portrait sky above the title, beside the copy and above the lake", () =>
  checkSky("vertical"));
