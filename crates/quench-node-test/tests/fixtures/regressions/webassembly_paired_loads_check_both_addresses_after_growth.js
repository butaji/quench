const bytes = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 1, 7, 1, 96, 2, 127, 127, 1, 127, 3, 2, 1, 0, 5, 4, 1, 1, 0, 1, 7, 14, 2, 3, 109, 101, 109, 2, 0, 4, 112, 97, 105, 114, 0, 0, 10, 23, 1, 21, 0, 32, 0, 40, 2, 4, 33, 0, 32, 1, 40, 2, 4, 33, 1, 32, 0, 32, 1, 107, 11]);
const {mem, pair} = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
function probe(a, b) {
    try { console.log(pair(a, b)); }
    catch (e) { console.log(e instanceof WebAssembly.RuntimeError); }
}
probe(0, 0);
mem.grow(1);
const view = new DataView(mem.buffer);
view.setInt32(4, -2147483648, true);
view.setInt32(65532, -1, true);
let result = 0;
for (let i = 0; i < 128; ++i) result = pair(0, 65528);
console.log(result);
probe(65529, 0);
probe(0, 65529);
probe(-4, 0);
probe(65528, 0);
