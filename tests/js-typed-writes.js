// Every kind of typed array takes every kind of value the same way at a hot place as at a cold one.
const kinds = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array, BigInt64Array, BigUint64Array];
const vals = [0, -0, 1, -1, 0.5, 1.5, 2.5, -0.5, -1.5, 127.9, 128.5, 254.5, 255.5, 256, -129, 32768.7, 65535.9, 65536.5, 2147483647.5, 2147483648, 2147483648.5, -2147483649.5, 4294967295.9, 4294967296.25, 1e10 + 0.5, 1e20, -1e20, 1e300, 5e-324, 3.4028236e38, NaN, Infinity, -Infinity, null, undefined, true, "7.9", "x", {}, [3.7], { valueOf() { return 300.5; } }, 5n, -5n];
const out = [], put = (a, k, v) => a[k] = v, get = (a, k) => a[k], f = x => Object.is(x, -0) ? "-0" : String(x);
for (let i = 0; i < 3000; i++) for (const K of [Uint8Array, Int32Array, Float32Array]) { const a = new K(2); put(a, i & 1, i + 0.5); get(a, i & 1); }
for (const K of kinds) out.push(K.name + " " + vals.map(v => { const a = new K(3); try { const r = put(a, 1, v); return (r === v || r !== r) + ":" + f(get(a, 1)) + (get(a, 0) == 0 && get(a, 2) == 0 ? "" : "!"); } catch (e) { return e.name; } }).join(" "));
for (const K of kinds) { const a = new K(2), v = K.name.startsWith("Big") ? 3n : 3.5; put(a, 2, v); put(a, -1, v); put(a, "1", v); put(a, "-0", v); put(a, 1.5, v); put(a, "x", 9); out.push(K.name + [get(a, 2), get(a, -1), get(a, "1"), get(a, "-0"), get(a, 1.5), get(a, "x"), Object.keys(a)].join()); }
const b = new ArrayBuffer(16), w = new Int16Array(b, 2, 3), z = new Float32Array(b, 4, 1); put(w, 0, 258.9); put(w, 2, -1.2); put(z, 0, 1.1); out.push(new Uint8Array(b).join());
const gone = new Int32Array(4); put(gone, 1, 2.5); structuredClone(gone.buffer, { transfer: [gone.buffer] }); put(gone, 1, 7.5); out.push([gone.length, get(gone, 1)].join());
const grow = new ArrayBuffer(4, { maxByteLength: 16 }), g = new Uint8Array(grow); put(g, 5, 1.5); grow.resize(8); put(g, 5, 9.9); out.push([g.length, get(g, 5)].join()); grow.resize(2); put(g, 5, 3); out.push([g.length, get(g, 5)].join());
const h = Object.create(new Int32Array(2)); put(h, 1, 4.5); out.push(Object.keys(h).join() + get(h, 1)); out.push([put([], 0, 1), put({}, 0, 2), put("s", 0, 3), get("abc", 1)].join());
console.log(out.join("\n"));
