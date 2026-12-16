// The embedding GCD fixture through the JS host. Rebuild the bytes with
// wat2wasm tools/layout-corpus/embedding/gcd.wat -o gcd.wasm
const bytes = new Uint8Array([
  0, 97, 115, 109, 1, 0, 0, 0, 1, 7, 1, 96, 2, 127, 127, 1,
  127, 3, 2, 1, 0, 7, 7, 1, 3, 114, 117, 110, 0, 0, 10, 36,
  1, 34, 1, 1, 127, 2, 64, 3, 64, 32, 1, 69, 13, 1, 32, 0,
  32, 1, 112, 33, 2, 32, 1, 33, 0, 32, 2, 33, 1, 12, 0, 11,
  11, 32, 0, 11,
]);
const { run } = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
const result = run(462, 1071);
if (result !== 21) throw new Error("unexpected GCD");
console.log(result);
