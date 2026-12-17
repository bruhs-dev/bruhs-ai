// Run each check with fresh memory. No filesystem, clocks or network are imported.
import {readFileSync} from 'node:fs';

const module = new WebAssembly.Module(readFileSync('checks.wasm'));
if (WebAssembly.Module.imports(module).length) throw Error('unexpected WASM imports');
const results = Object.create(null);
for (const {name, kind} of WebAssembly.Module.exports(module)) {
  if (kind !== 'function') continue;
  const {exports} = new WebAssembly.Instance(module);
  try {
    results[name] = exports[name]() === 1;
  } catch (error) {
    if (!(error instanceof WebAssembly.RuntimeError)) throw error;
    results[name] = 'trap';
  }
}
process.stdout.write(JSON.stringify(results));
