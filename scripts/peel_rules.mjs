import { readFile } from "node:fs/promises";

const { instance } = await WebAssembly.instantiate(await readFile(process.argv[2]), {});
const values = [];
for (let stage = 0; stage < 3; stage++) {
  for (let index = 0; index < 3; index++) {
    values.push(instance.exports.field(stage, index) >>> 0);
  }
}
console.log("rules-v1", ...values);
