// Runs a primitive's Wasm twin: the module `<name>.wasm` (compiled from `<name>.wat`) exports `run(n)`, whose
// loop is the Lua and JS twins' loop. Usage: wasm_twin.js N MODULE.wasm
const fs = require("fs");
const n = Number(process.argv[2] || 0);
const { instance } = { instance: new WebAssembly.Instance(new WebAssembly.Module(fs.readFileSync(process.argv[3]))) };
console.log(String(instance.exports.run(n)));
