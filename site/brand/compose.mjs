// Assemble local, still versions of the site's art for headless Chrome. The site's own modules draw it,
// bundled because Chrome won't import from a file.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";

const here = (path) => new URL(path, import.meta.url);
async function bundle(name) {
  const [made] = await build({
    configFile: false,
    logLevel: "warn",
    build: { write: false, target: "esnext", lib: { entry: fileURLToPath(here(`${name}.ts`)), formats: ["es"], fileName: name } },
  });
  return made.output[0].code;
}
const [og, installers] = await Promise.all([bundle("og"), bundle("installers")]);
for (const [name, script] of [["og", og], ["dmg", installers], ["windows", installers]]) {
  writeFileSync(join(process.argv[2], `${name}.html`), `<!doctype html>
<meta charset="utf-8">
<base href="${here(".")}">
<link rel="stylesheet" href="art.css">
<body data-art="${name}">
${readFileSync(here(`${name}.html`), "utf8")}
<script type="module">
${script}
</script>`);
}
