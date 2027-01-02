// Whole numbers of 64 bits on their way between JavaScript and WebAssembly.
const show = (...a) => console.log(a.map(x => typeof x === 'bigint' ? x + 'n' : String(x)).join(' '));
const fails = f => { try { show('no error', f()); } catch (e) { show(e.name); } };
const bytes = new Uint8Array([0,97,115,109,1,0,0,0,1,34,6,96,3,126,127,126,1,126,96,1,126,2,126,126,96,2,126,126,1,126,96,1,126,1,126,96,1,127,1,126,96,0,1,126,2,22,3,1,101,1,102,0,0,1,101,3,116,119,111,0,1,1,101,1,103,3,126,0,3,6,5,2,3,1,4,5,5,3,1,0,1,6,6,1,126,1,66,123,11,7,42,7,1,109,3,1,3,109,101,109,2,0,3,97,100,100,0,2,4,99,97,108,108,0,3,4,115,119,97,112,0,4,4,108,111,97,100,0,5,1,103,0,6,10,40,5,7,0,32,0,32,1,124,11,10,0,32,0,65,7,66,127,16,0,11,6,0,32,0,16,1,11,7,0,32,0,41,3,0,11,4,0,35,0,11,11,14,1,0,65,0,11,8,1,2,3,4,5,6,7,136,0,25,4,110,97,109,101,1,9,2,0,1,102,1,3,116,119,111,7,7,2,0,1,103,1,1,109]);
const e = { f: (a, b, c) => { show('f', a, b, c); return a * 2n ** 60n; }, two: a => [-a, a << 62n], g: 2n ** 63n + 1n };
const a = new WebAssembly.Instance(new WebAssembly.Module(bytes), { e }).exports;
show(a.add(1n, 2n), a.add(2n ** 63n - 1n, 1n), a.add(-1n, 2n ** 64n), a.add(true, '12'), a.g());
show(a.call(3n), a.call(9n), a.swap(5n).map(x => x + 'n').join(), a.load(0), a.load(1));
fails(() => a.add(1, 2n)); fails(() => a.add(1n)); fails(() => a.load(1n)); fails(() => a.add('x', 1n));
show(a.m.value); a.m.value = 7n; show(a.m.value); fails(() => { a.m.value = 7; });
const g = new WebAssembly.Global({ value: 'i64', mutable: true }); show(g.value); g.value = 2n ** 64n - 1n; show(g.value); show(new WebAssembly.Global({ value: 'i64' }, 5n).value);
fails(() => new WebAssembly.Global({ value: 'i64' }, 5)); fails(() => new WebAssembly.Instance(new WebAssembly.Module(bytes), { e: { ...e, g: 1 } }));
const quiet = new WebAssembly.Instance(new WebAssembly.Module(bytes), { e: { ...e, f: x => x, two: x => [x, x + 1n] } }).exports;
let n = 0n; for (let i = 0n; i < 20000n; i++) { n += quiet.add(i, 2n ** 40n); n ^= quiet.call(n); n += quiet.swap(i)[1]; } show(n);
const at = new BigInt64Array(a.mem.buffer, 0, 1), un = new BigUint64Array(a.mem.buffer, 0, 1); show(at[0], un[0]); at[0] = -2n; show(a.load(0), un[0]);
e.f = null;
