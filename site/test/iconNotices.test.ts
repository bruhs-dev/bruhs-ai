import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";

const built = new URL("../dist/", import.meta.url);

test("built platform icons point to their distributed source and license notice", () => {
  const notice = readFileSync(new URL("icon-notices.txt", built), "utf8");
  assert.match(notice, /Simple Icons 16\.35\.0/);
  assert.match(notice, /https:\/\/code\.visualstudio\.com\/download/);
  assert.match(notice, /Primer Octicons 19\.40\.0/);

  // Digest of package/LICENSE from the published @primer/octicons 19.40.0 tarball.
  const license = notice.slice(notice.indexOf("MIT License")).replaceAll("\r\n", "\n");
  assert.equal(createHash("sha256").update(license).digest("hex"),
    "da259c8bd0de62713ccdcf88910aebca810644f98c2c912bad814fc79ea778df");

  const seen = new Set<string>();
  for (const page of readdirSync(built).filter((file) => file.endsWith(".html"))) {
    const html = readFileSync(new URL(page, built), "utf8");
    for (const [svg, name] of html.matchAll(/<svg\b[^>]*\bicon-(apple|linux|windows|github)\b[^>]*>[\s\S]*?<\/svg>/g)) {
      assert.match(svg, /<metadata>[^<]*\/icon-notices\.txt<\/metadata>/, page);
      seen.add(name!);
    }
  }
  assert.deepEqual([...seen].sort(), ["apple", "github", "linux", "windows"]);
});
