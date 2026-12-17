const bytes = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 1, 7, 1, 96, 2, 127, 127, 1, 127, 3, 2, 1, 0, 5, 4, 1, 1, 0, 1, 7, 14, 2, 3, 109, 101, 109, 2, 0, 4, 112, 97, 105, 114, 0, 0, 10, 22, 1, 20, 0, 32, 0, 253, 0, 4, 4, 32, 1, 253, 0, 4, 4, 253, 177, 1, 253, 27, 0, 11]);
const {mem, pair} = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
function probe(a, b) {
    try { console.log(pair(a, b)); }
    catch (e) { console.log(e instanceof WebAssembly.RuntimeError); }
}
probe(0, 0);
mem.grow(1);
const view = new DataView(mem.buffer);
view.setInt32(4, -2147483648, true);
view.setInt32(65520, -1, true);
let result = 0;
for (let i = 0; i < 128; ++i) result = pair(0, 65516);
console.log(result);
probe(65517, 0);
probe(0, 65517);
probe(-4, 0);
probe(65516, 0);
