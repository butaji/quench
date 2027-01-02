// JavaScript's WebAssembly object: what goes in and out, memories and tables that both see, and what is thrown.
const show = (...a) => console.log(a.map(String).join(' '));
const fails = f => { try { show('no error', f()); } catch (e) { show(e.name, e instanceof Error, e instanceof WebAssembly.RuntimeError); } };
const first = new Uint8Array([0,97,115,109,1,0,0,0,1,51,8,96,2,127,127,1,127,96,2,124,111,1,111,96,1,127,1,127,96,1,124,1,124,96,0,1,127,96,1,127,2,127,125,96,1,111,1,111,96,9,127,127,127,127,127,127,127,127,127,1,127,2,35,3,3,101,110,118,3,97,100,100,0,0,3,101,110,118,4,115,101,101,110,0,1,3,101,110,118,5,108,105,109,105,116,3,127,0,3,12,11,2,3,4,5,6,2,2,0,2,0,7,4,5,1,112,1,3,8,5,4,1,1,1,4,6,6,1,127,1,65,5,11,7,107,14,6,109,101,109,111,114,121,2,0,5,116,97,98,108,101,1,0,5,99,111,117,110,116,3,1,3,115,117,109,0,2,5,116,119,105,99,101,0,3,5,108,105,109,105,116,0,4,4,112,97,105,114,0,5,4,112,97,115,115,0,6,4,108,111,97,100,0,7,4,103,114,111,119,0,8,3,100,105,118,0,9,4,100,101,101,112,0,10,8,105,110,100,105,114,101,99,116,0,11,4,110,105,110,101,0,12,9,8,1,0,65,0,11,2,2,3,10,125,11,26,1,1,127,3,64,32,1,32,0,16,0,33,1,32,0,65,1,107,34,0,13,0,11,32,1,11,14,0,32,0,68,0,0,0,0,0,0,0,64,162,11,4,0,35,0,11,9,0,32,0,67,0,0,192,63,11,15,0,68,0,0,0,0,0,0,4,64,32,0,16,1,11,7,0,32,0,40,2,0,11,6,0,32,0,64,0,11,7,0,32,0,32,1,109,11,9,0,32,0,16,10,65,1,106,11,9,0,32,1,32,0,17,2,0,11,7,0,32,8,32,7,107,11,11,11,1,0,65,8,11,5,104,101,108,108,111,0,47,4,110,97,109,101,1,30,5,0,3,97,100,100,1,4,115,101,101,110,2,3,115,117,109,3,5,116,119,105,99,101,10,4,100,101,101,112,7,8,1,0,5,108,105,109,105,116]);
const second = new Uint8Array([0,97,115,109,1,0,0,0,1,13,3,96,1,124,1,124,96,0,1,127,96,0,0,2,46,4,1,97,6,109,101,109,111,114,121,2,0,1,1,97,5,116,97,98,108,101,1,112,0,2,1,97,5,99,111,117,110,116,3,127,1,1,97,5,116,119,105,99,101,0,0,3,4,3,1,2,0,7,29,4,4,115,97,109,101,2,0,4,112,101,101,107,0,1,4,98,117,109,112,0,2,4,102,111,117,114,0,3,10,28,3,7,0,65,9,45,0,0,11,9,0,35,0,65,1,106,36,0,11,8,0,32,0,16,0,16,0,11,0,17,4,110,97,109,101,1,4,1,0,1,116,7,4,1,0,1,99]);
let got;
const env = { add: (a, b) => a + b, seen: (x, v) => { got = [x, v]; return v; }, limit: 77 };
const module = new WebAssembly.Module(first);
show(WebAssembly.Module.imports(module).map(i => i.module + '.' + i.name + ':' + i.kind).join());
show(WebAssembly.Module.exports(module).map(i => i.name + ':' + i.kind).join());
const a = new WebAssembly.Instance(module, { env }).exports;
show(Object.keys(a).join());
show(a.sum(10), a.sum('4'), a.twice(1.25), a.twice(), a.limit(), a.pair(7), a.nine(1, 2, 3, 4, 5, 6, 7, 8, 10), a.indirect(0, 5));
for (let i = 0, s = 0; i < 3000; i++) { s += a.sum(3); if (i === 2999) show(s); }
const o = { x: 1 };
show(a.pass(o) === o, got[0], got[1] === o, a.pass(null), a.pass(undefined), a.pass('text'), a.pass(1.5), a.pass(3));
const bytes = new Uint8Array(a.memory.buffer);
show(bytes.length, String.fromCharCode(...bytes.subarray(8, 13)), a.memory.buffer === a.memory.buffer);
bytes[100] = 1; bytes[101] = 1; show(a.load(100));
show(a.grow(1), bytes.length, a.memory.buffer.byteLength, a.memory.grow(1), a.memory.buffer.byteLength, a.load(100));
fails(() => a.memory.grow(9));
show(a.count.value, a.count.value = 9, a.count.value);
show(a.table.length, a.table.get(0) === a.sum, a.table.get(2), a.table.grow(1), a.table.length);
a.table.set(2, a.sum); show(a.indirect(2, 4));
fails(() => a.load(1 << 30)); fails(() => a.div(1, 0)); fails(() => a.indirect(3, 1)); fails(() => a.indirect(1, 1)); fails(() => a.table.get(99));
show(a.sum(4));
const b = new WebAssembly.Instance(new WebAssembly.Module(second), { a }).exports;
show(b.peek(), b.same === a.memory, b.four(1.5)); b.bump(); show(a.count.value);
fails(() => new WebAssembly.Instance(module, {})); fails(() => new WebAssembly.Instance(module)); fails(() => new WebAssembly.Instance(module, { env: { ...env, add: 1 } }));
fails(() => new WebAssembly.Module(new Uint8Array([0, 97, 115, 109, 2, 0, 0, 0]))); fails(() => new WebAssembly.Module(5));
show(WebAssembly.validate(first), WebAssembly.validate(new Uint8Array(3)));
const thrown = new WebAssembly.Instance(module, { env: { ...env, add() { throw new RangeError('mine'); } } }).exports;
fails(() => thrown.sum(1));
const memory = new WebAssembly.Memory({ initial: 1, maximum: 3 }), table = new WebAssembly.Table({ initial: 2, element: 'anyfunc' });
const count = new WebAssembly.Global({ value: 'i32', mutable: true }, 41);
const c = new WebAssembly.Instance(new WebAssembly.Module(second), { a: { memory, table, count, twice: x => x * 3 } }).exports;
const its = new Uint8Array(memory.buffer); its[9] = 200; c.bump(); show(c.peek(), count.value, c.four(1), c.same === memory);
WebAssembly.instantiate(first, { env }).then(r => show('later', r.instance.exports.sum(5), r.module instanceof WebAssembly.Module))
  .then(() => WebAssembly.instantiate(new Uint8Array(4))).catch(e => show('later', e.name));
