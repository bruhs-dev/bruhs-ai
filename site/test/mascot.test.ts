import assert from "node:assert/strict";
import { it } from "node:test";
import { headPose } from "../src/scripts/mascot.ts";

it("centers the whole head at rest and leans with the horizontal gaze", () => {
  const center = headPose(0, 0);
  const left = headPose(-0.46, 0);
  const right = headPose(0.46, 0);
  assert.deepEqual([center.lean, center.lift, center.roll], [0, 0, 0]);
  assert.ok(left.lean < 0 && right.lean === -left.lean);
  assert.ok(left.roll < 0 && right.roll === -left.roll);
  assert.equal(left.lift, right.lift);
  assert.ok(left.lx < center.lx && right.lx > center.lx);
});

it("moves the highlight and silhouette vertically without rolling on a nod", () => {
  const up = headPose(0, -0.29);
  const down = headPose(0, 0.29);
  assert.ok(up.lift < 0 && down.lift > 0);
  assert.ok(up.ly < down.ly);
  assert.equal(up.roll, 0);
  assert.equal(down.roll, 0);
});
