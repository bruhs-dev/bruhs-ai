// Assemble local, still versions of the site's scene for headless Chrome.
import { readFileSync, writeFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { join } from "node:path";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const mark = read("../src/components/SundownMark.astro");
const scripts = ["scenery", "mascot"].map((name) =>
  stripTypeScriptTypes(read(`../src/scripts/${name}.ts`)),
);

for (const name of ["wide", "vertical"]) {
  writeFileSync(join(process.argv[2], `${name}.html`), `<!doctype html>
<body style="margin:0">
<script type="module">
${read("panorama.js")}
document.body.append(panorama(${name === "vertical"}));
document.title = "ready";
</script>`);
}

for (const name of ["og", "dmg", "windows"]) {
  const template = read(`${name}.html`).replace("<!-- mark -->", mark);
  writeFileSync(join(process.argv[2], `${name}.html`), `<!doctype html>
<meta charset="utf-8">
<base href="${new URL(".", import.meta.url)}">
<link rel="stylesheet" href="scene.css">
${template}
<script type="module">
${scripts.join("\n")}
${read("scene.js")}
</script>`);
}
