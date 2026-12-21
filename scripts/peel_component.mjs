import { readFile } from "node:fs/promises";
import { createInterface } from "node:readline";

let module;
const decoder = new TextDecoder("utf-8", { fatal: true });
for await (const line of createInterface({ input: process.stdin })) {
  module ??= await WebAssembly.instantiate(await readFile(process.argv[2]), {});
  const { memory, render } = module.instance.exports;
  const result = line ? render(...line.split(" ").map(Number)) : render();
  const length = Number(result & 0xffffffffn);
  if (length > 8192) throw new Error("Oversized component");
  const view = decoder.decode(new Uint8Array(memory.buffer, Number(result >> 32n), length));
  if (/[\r\n]/.test(view)) throw new Error("Invalid component");
  console.log(view);
}
