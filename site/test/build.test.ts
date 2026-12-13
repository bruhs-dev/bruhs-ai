import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { describe, it } from "node:test";

// vercel.json's CSP is `script-src 'self'; style-src 'self'`: an inline
// script, <style> block or style="" attribute is blocked in production while
// working fine under `astro dev`. Astro inlines small scripts and styles by
// default (see astro.config.mjs), so check what the build actually emitted.
const DIST = new URL("../dist/", import.meta.url);
const pages = readdirSync(DIST).filter((name) => name.endsWith(".html"));

describe("built pages", () => {
  it("include the home page, download, changelog and privacy", () => {
    assert.deepEqual([...pages].sort(), ["changelog.html", "download.html", "index.html", "privacy.html", "prompt.html"]);
  });

  it("ships the full 640-dot B Clean favicon", () => {
    const favicon = readFileSync(new URL("favicon.svg", DIST), "utf8");
    assert.equal(favicon.match(/<circle\b/g)?.length, 640);
  });

  it("shares the Sundown card at its actual size on Open Graph and Twitter", () => {
    const card = readFileSync(new URL("og.png", DIST));
    assert.equal(card.toString("ascii", 1, 4), "PNG");
    assert.deepEqual([card.readUInt32BE(16), card.readUInt32BE(20)], [1200, 630]);
    for (const page of pages) {
      const html = readFileSync(new URL(page, DIST), "utf8");
      const meta = (key: string) =>
        html.match(new RegExp(`<meta (?:property|name)="${key}" content="([^"]+)"`))?.[1];
      assert.equal(meta("og:image"), "https://bruhs.ai/og.png?v=sundown-3", page);
      assert.equal(meta("og:image:type"), "image/png");
      assert.equal(meta("og:image:width"), "1200");
      assert.equal(meta("og:image:height"), "630");
      assert.equal(meta("twitter:card"), "summary_large_image");
      assert.ok(meta("og:image:alt"));
      for (const key of ["image", "image:alt", "title", "description"]) {
        assert.equal(meta(`twitter:${key}`), meta(`og:${key}`), page);
      }
    }
  });

  it("locks scrolling and overscroll only on Home and Download", () => {
    for (const page of pages) {
      const html = readFileSync(new URL(page, DIST), "utf8");
      const locked = /<html\b[^>]*class="single-screen"/.test(html);
      assert.equal(locked, page === "index.html" || page === "download.html", page);
      if (!locked) continue;
      const css = [...html.matchAll(/<link rel="stylesheet" href="\/([^"]+\.css)"/g)]
        .map((match) => readFileSync(new URL(match[1] ?? "", DIST), "utf8"))
        .join("\n");
      const rule = css.match(/html\.single-screen\s*\{([^}]+)\}/)?.[1] ?? "";
      assert.match(rule, /overflow:\s*hidden/);
      assert.match(rule, /overscroll-behavior:\s*none/);
    }
  });

  it("uses one vertical print for the whole mobile sky and lake", () => {
    for (const page of ["index.html", "download.html"]) {
      const html = readFileSync(new URL(page, DIST), "utf8");
      assert.ok(html.includes('srcset="/sundown/vertical.webp"'), page);
      const styles = [...html.matchAll(/<link rel="stylesheet" href="\/([^"]+\.css)"/g)]
        .map((match) => readFileSync(new URL(match[1] ?? "", DIST), "utf8"))
        .join("\n");
      assert.ok(!styles.includes("foothills.webp"));
    }
    const print = readFileSync(new URL("sundown/vertical.webp", DIST));
    assert.equal(print.toString("ascii", 8, 12), "WEBP");
  });

  it("ships the desktop and mobile shoreline artwork referenced by the footer", () => {
    const css = readdirSync(new URL("_astro/", DIST))
      .filter((file) => file.endsWith(".css"))
      .map((file) => readFileSync(new URL(`_astro/${file}`, DIST), "utf8"))
      .join("\n");
    for (const name of ["shore.webp", "shore-small.webp"]) {
      assert.ok(css.includes(`/sundown/${name}`), `missing stylesheet reference to ${name}`);
      const image = readFileSync(new URL(`sundown/${name}`, DIST));
      assert.equal(image.toString("ascii", 8, 12), "WEBP");
    }
  });

  for (const page of pages) {
    const html = readFileSync(new URL(page, DIST), "utf8");

    it(`${page} lets the sky extend under the status bar in a Home Screen web app`, () => {
      assert.match(html, /<meta name="viewport" content="[^"]*viewport-fit=cover/);
      assert.match(html, /<meta name="apple-mobile-web-app-capable" content="yes"/);
      assert.match(html, /<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent"/);
    });

    it(`${page} links the SVG favicon and Apple touch icon`, () => {
      assert.match(html, /<link rel="icon" href="\/favicon\.svg\?v=\d+" sizes="any" type="image\/svg\+xml"/);
      assert.match(html, /<link rel="apple-touch-icon" sizes="180x180" href="\/apple-touch-icon\.png\?v=\d+"/);
    });

    it(`${page} retains navigation and support links`, () => {
      const header = html.match(/<header class="nav"[^>]*>([\s\S]*?)<\/header>/)?.[1] ?? "";
      assert.match(header, /<nav\b[^>]*aria-label="Main"/);
      const support = html.match(/<footer[^>]*>([\s\S]*?)<\/footer>/)?.[1] ?? "";
      assert.match(support, /href="\/privacy"[^>]*>Privacy<\/a>/);
      assert.match(support, /href="https:\/\/report\.bruhs\.dev\/bruhs-ai"[^>]*>Report a bug<\/a>/);
      assert.match(header, /href="\/changelog"/);
      assert.match(header, /<a\b[^>]*href="https:\/\/github\.com\/bryantleft\/bruhs-ai"[^>]*aria-label="GitHub repository"[^>]*>\s*<svg\b[^>]*icon-github/);
      assert.match(header, /href="\/download"[^>]*>Download<\/a>/);
      assert.match(header, /class="mark"[^>]*>\s*<svg\b[^>]*viewBox="0 0 100 100"[\s\S]*?<\/svg>\s*<canvas/);
      assert.doesNotMatch(header, /[←↓↗]|nav-toggle/);
      assert.match(html, /class="landscape"/);
      assert.match(html, /class="weather"/);
      assert.match(html, /class="mascot"/);
      assert.equal(html.includes("data-compact"), page !== "index.html" && page !== "download.html");
      assert.doesNotMatch(html, /Show subtitle|type="range"|data-download/);
      if (page === "index.html" || page === "download.html") {
        assert.doesNotMatch(html, /[←↓↗]|MIT License/);
      }
      const activeLinks = [...(header + support).matchAll(/<a\b[^>]*href="([^"]+)"[^>]*aria-current="page"/g)];
      const path = page === "index.html" ? "/" : `/${page.replace(/\.html$/, "")}`;
      assert.deepEqual(activeLinks.map((link) => link[1]), page === "prompt.html" ? [] : [path]);
    });

    it(`${page} has no inline script, style block or style attribute`, () => {
      for (const tag of html.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script>/g)) {
        assert.match(tag[0], /\ssrc="\/[^"]+"/, `inline script in ${page}: ${tag[0].slice(0, 80)}`);
        assert.equal((tag[1] ?? "").trim(), "", `script with a body in ${page}`);
      }
      assert.doesNotMatch(html, /<style[\s>]/, `<style> block in ${page}`);
      assert.doesNotMatch(html, /\sstyle="/, `style="" attribute in ${page}`);
    });

    it(`${page} loads its stylesheet from the site`, () => {
      assert.match(html, /<link rel="stylesheet" href="\/_astro\/[^"]+\.css"/);
    });
  }
});

// Pages prerender on hover so a link opens without waiting on the network.
// The CSP blocks inline <script type="speculationrules">, so the rules come
// from a file the Speculation-Rules header names.
describe("speculation rules", () => {
  type Vercel = { headers: { source: string; headers: { key: string; value: string }[] }[] };
  const vercel: Vercel = JSON.parse(readFileSync(new URL("../vercel.json", import.meta.url), "utf8"));
  const header = (source: string, key: string) =>
    vercel.headers.find((rule) => rule.source === source)?.headers.find((h) => h.key === key)?.value;

  it("are named by a header on every page and served as speculation rules", () => {
    const value = header("/(.*)", "Speculation-Rules");
    assert.ok(value, "no Speculation-Rules header");
    const path = value.replace(/^"|"$/g, "");
    assert.equal(header(path, "Content-Type"), "application/speculationrules+json");
    const rules = JSON.parse(readFileSync(new URL(`.${path}`, DIST), "utf8"));
    assert.ok(rules.prerender?.length, "no prerender rule");
    for (const rule of rules.prerender) assert.equal(rule.eagerness, "moderate", "prerender on hover, not on page load");
  });
});
