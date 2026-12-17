import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

test("linked drafts include the Unicode notice in the static build", () => {
  const dist = new URL("../dist/", import.meta.url);
  const html = readFileSync(new URL("prompt.html", dist), "utf8");
  assert.match(html, /href="\/unicode-license\.txt"/);
  const license = readFileSync(new URL("../../third_party/unicode/LICENSE", import.meta.url), "utf8");
  assert.equal(readFileSync(new URL("unicode-license.txt", dist), "utf8"), license);
});
