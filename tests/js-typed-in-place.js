// Compiled code reads and writes a typed array of the kind it learned in place; every other array, key and value takes the general way.
const kinds = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array, BigInt64Array, BigUint64Array];
const values = [0, 1, -1, 127, 128, 255, 256, 32767, 32768, 65536, 2147483647, 2147483648, 4294967295, 4294967296, -2147483649, 0.5, 1.5, 2.5, -0.5, -0, 1e10, 1e300, NaN, Infinity, -Infinity, "7", "x", null, undefined, true];
let bad = 0;
const shown = v => Object.is(v, -0) ? "-0" : typeof v === "bigint" ? v + "n" : String(v);
const is = (what, got, want) => { if (got !== want) { bad++; console.log(what, "is", got, "not", want); } };
// Each kind gets functions of its own, so that each site learns one kind.
const own = () => [new Function("a", "n", "let s = 0; for (let i = 0; i < n; i++) s += Number(a[i % a.length]); return s;"),
  new Function("a", "n", "x", "for (let i = 0; i < n; i++) a[i % a.length] = x; return a[0];"),
  new Function("a", "k", "const at = k; return a[at];"), new Function("a", "k", "x", "'use strict'; const at = k; a[at] = x; return a[at];")];
for (const K of kinds) {
  const big = K.name.startsWith("Big"), of = v => big ? BigInt.asIntN(64, BigInt(Math.trunc(Number(v)) || 0)) : v;
  const [sum, fill, get, set] = own();
  const a = new K(16).map((_, i) => of(i * 37 - 200)), offset = new K(a.buffer, a.BYTES_PER_ELEMENT * 3, 5);
  let want = 0; for (let i = 0; i < 4000; i++) want += Number(a.at(i % 16));
  is(K.name + " sum", sum(a, 4000), want);
  is(K.name + " sum again", sum(a, 4000), want);
  want = 0; for (let i = 0; i < 4000; i++) want += Number(offset.at(i % 5));
  is(K.name + " offset", sum(offset, 4000), want);
  for (let k = 0; k < 3000; k++) { get(a, k & 15); set(a, k & 15, of(k)); }
  fill(a, 4000, of(3));
  const b = new K(1);
  for (const v of values) {
    if (big && (typeof v !== "number" || !Number.isFinite(v))) continue;
    b.fill(of(v)); fill(a, 40, of(v));
    is(K.name + " write " + shown(v), shown(a.at(5)), shown(b.at(0)));
    is(K.name + " written " + shown(v), shown(set(a, 2, of(v))), shown(b.at(0)));
  }
  is(K.name + " past the end", get(a, 16), undefined);
  is(K.name + " before", get(a, -1), undefined);
  is(K.name + " text key", shown(get(a, "3")), shown(a.at(3)));
  is(K.name + " name", get(a, "length"), 16);
  is(K.name + " write past", set(a, 99, of(1)), undefined);
  is(K.name + " array", get([1, 2, 3], 1), 2);
  is(K.name + " array write", set([1, 2, 3], 1, 9), 9);
  is(K.name + " text", get("abc", 1), "b");
  is(K.name + " other kind", get(new Uint8Array([4, 5]), 1), 5);
  is(K.name + " other kind write", set(new Float64Array(2), 1, .25), .25);
  let said = ""; try { get(null, 1); } catch (e) { said = e.name; } is(K.name + " null", said, "TypeError");
  const room = new ArrayBuffer(8 * 16), gone = new K(room); structuredClone(room, { transfer: [room] });
  is(K.name + " detached", get(gone, 0), undefined);
  is(K.name + " detached write", set(gone, 0, of(1)), undefined);
}
// One site that meets several kinds.
const mixed = (as, n) => { let s = 0; for (let i = 0; i < n; i++) s += as[i % as.length][1]; return s; };
is("mixed", mixed([new Uint8Array([1, 2]), new Float64Array([.5, .5]), [3, 4], new Int32Array([7, -8])], 8000), 2000 * (2 + .5 + 4 - 8));
const swapped = (a, n) => { let s = 0; for (let i = 0; i < n; i++) s += a[1]; return s; };
is("one kind", swapped(new Uint8Array([1, 2]), 5000), 10000);
is("then another", swapped(new Float64Array([1, .5]), 5000), 2500);
const both = (a, n) => { for (let i = 0; i < n; i++) { a[i & 3] += i; a[i & 3]++; } return a.join(); };
is("read and written", both(new Uint8Array(4), 8000), both(new Uint8Array(4), 8000));
console.log(bad ? "js typed in place FAIL" : "js typed in place ok");
