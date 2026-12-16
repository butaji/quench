const fs = require("fs");
const name = process.argv[3];
const bytes = fs.readFileSync(process.argv[4]);
const exports_ = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
const result = (name === "counted_step" ? exports_.run : exports_[name])(Number(process.argv[2]), 1);
console.log(name === "float_mul" ? result > 0 : Number(result));
