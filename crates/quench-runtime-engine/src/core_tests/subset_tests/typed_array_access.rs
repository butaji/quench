//! Language subset tests: typed array access.

use super::*;

#[test]
fn integer_stores_into_typed_arrays_wrap_and_clamp() {
    // An integer stored into an integer typed array writes its low bytes, a Uint8Clamped
    // clamps it, a float view converts it, and a store past the end writes nothing
    // (`typed_array_set_integer`), through views sharing one buffer too.
    let source = r#"
const out = [];
const kinds = [Uint8Array, Int8Array, Uint8ClampedArray, Uint16Array, Int16Array, Uint32Array, Int32Array, Float32Array];
const values = [0, 1, -1, 127, 128, 255, 256, -129, 65535, 65536, -32769, 2147483647, -2147483648, 300];
const put = (view, i, v) => { view[i] = v; };
for (const Kind of kinds) {
  const view = new Kind(values.length + 1);
  for (let round = 0; round < 2; round++) values.forEach((v, i) => put(view, i, v));
  put(view, values.length + 5, 7);
  out.push(Kind.name + ":" + Array.from(view).join(","));
}
const shared = new Uint8Array(4); const alias = new Uint8Array(shared.buffer, 1, 2);
put(alias, 0, 513); put(alias, 1, -2); out.push(Array.from(shared).join(","));
print(out.join("|"));
"#;
    assert_eq!(output(source), ["Uint8Array:0,1,255,127,128,255,0,127,255,0,255,255,0,44,0|Int8Array:0,1,-1,127,-128,-1,0,127,-1,0,-1,-1,0,44,0|Uint8ClampedArray:0,1,0,127,128,255,255,0,255,255,0,255,0,255,0|Uint16Array:0,1,65535,127,128,255,256,65407,65535,0,32767,65535,0,300,0|Int16Array:0,1,-1,127,128,255,256,-129,-1,0,32767,-1,0,300,0|Uint32Array:0,1,4294967295,127,128,255,256,4294967167,65535,65536,4294934527,2147483647,2147483648,300,0|Int32Array:0,1,-1,127,128,255,256,-129,65535,65536,-32769,2147483647,-2147483648,300,0|Float32Array:0,1,-1,127,128,255,256,-129,65535,65536,-32769,2147483648,-2147483648,300,0|0,1,254,0".to_string()]);
}

#[test]
fn typed_array_length_sites_read_the_intrinsic_getter() {
    // A `length` site that read a typed array's reads the intrinsic getter's geometry first
    // (`TYPED_LENGTH_SITE`): an own `length`, a subclass getter, arrays and strings at the
    // same site, a length-tracking view across a resize and a detached buffer read as before.
    let source = r#"
const out = [];
const len = (v) => v.length;
const a = new Uint8Array(3), b = new Float64Array(5);
const own = new Int16Array(2); Object.defineProperty(own, "length", { value: 99 });
class Odd extends Uint8Array { get length() { return -1; } }
const values = [a, b, own, new Odd(4), [1, 2], "abcd", new Uint8Array(new ArrayBuffer(8), 2, 3)];
for (let round = 0; round < 3; round++) out.push(values.map(len).join());
const buffer = new ArrayBuffer(8, { maxByteLength: 16 }); const tracking = new Uint8Array(buffer);
out.push(len(tracking)); buffer.resize(12); out.push(len(tracking));
const detachable = new Uint8Array(4); detachable.buffer.transfer(); out.push(len(detachable));
print(out.join("|"));
"#;
    assert_eq!(
        output(source),
        ["3,5,99,-1,2,4,3|3,5,99,-1,2,4,3|3,5,99,-1,2,4,3|8|12|0".to_string()]
    );
}

#[test]
fn typed_array_index_sites_read_elements_before_array_probes() {
    // A `GetIndex` site that reads a typed array tries its element first
    // (`lane_get_index_typed`): an element, or `undefined` past the end or at a
    // non-integer canonical key, never the prototype's index property; a site that also
    // reads ordinary arrays still finds their prototype's elements.
    let source = r#"
const out = [];
class Bytes extends Uint8Array {}
Object.defineProperty(Uint8Array.prototype, "7", { get() { return "proto"; }, configurable: true });
Array.prototype[9] = "array-proto";
const read = (view, index) => view[index];
const views = [new Bytes([1, 2, 3]), new Float64Array([0.5, -1.25]), [10, 20], new Int16Array([-3, 4])];
for (let round = 0; round < 3; round++) {
  const row = [];
  for (const view of views) for (let index = 0; index < 10; index++) row.push(String(read(view, index)));
  row.push(String(read(views[0], "1")), String(read(views[0], "-0")), String(read(views[0], 1.5)));
  out.push(row.join(" "));
}
let sum = 0;
const mask = new Uint8Array([1, 2, 4, 8]);
const data = new Bytes(64).map((_, i) => i);
for (let i = 0; i < data.length; i++) sum += data[i] ^ mask[i & 3];
out.push(sum);
delete Uint8Array.prototype[7];
delete Array.prototype[9];
print(out.join("|"));
"#;
    let expected = [
        "1 2 3 undefined undefined undefined undefined undefined undefined undefined 0.5 -1.25 undefined undefined undefined undefined undefined undefined undefined undefined 10 20 undefined undefined undefined undefined undefined undefined undefined array-proto -3 4 undefined undefined undefined undefined undefined undefined undefined undefined 2 undefined undefined";
        3
    ]
    .join("|")
        + "|2064";
    assert_eq!(output(source), [expected]);
}

#[test]
fn typed_array_set_between_numeric_kinds_converts_each_element() {
    // `set` from a typed array of another numeric kind converts on the bytes
    // (`Vm::typed_array_convert_numbers`): every kind pair over boundary values, overlapping
    // views of one buffer, which read the source before writing, and a source too large.
    let source = r#"
const kinds = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array, typeof Float16Array === "function" ? Float16Array : Float32Array];
const values = [0, -0, 1, -1, 127, 128, 255, 256, -129, 65535, 65536, 2147483647, -2147483648, 4294967295, 1.5, -1.5, 2.5, 0.49999, NaN, Infinity, -Infinity, 1e10, 3.4e38, 65504.5];
const out = [];
for (const S of kinds) for (const T of kinds) {
  const src = new S(values.length); for (let i = 0; i < values.length; i++) src[i] = values[i];
  const dst = new T(values.length + 2); dst.set(src, 1);
  out.push(Array.from(dst, (v) => Object.is(v, -0) ? "-0" : String(v)).join(","));
}
// Overlap: views of one buffer with different kinds.
const buf = new ArrayBuffer(64); const u8 = new Uint8Array(buf); for (let i = 0; i < 64; i++) u8[i] = i * 7;
const u16 = new Uint16Array(buf, 8, 8); u8.set(u16, 4); out.push(Array.from(u8).join(","));
const f32 = new Float32Array(buf, 0, 8); const i8 = new Int8Array(buf, 2, 8); f32.set(i8); out.push(Array.from(f32).join(","));
try { new Uint8Array(2).set(new Uint8Array(4)); } catch (e) { out.push(e.constructor.name); }
let h = 0; for (const s of out) for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) | 0;
print(out.length + " " + h + " " + out[out.length - 3].slice(0, 60));
"#;
    assert_eq!(
        output(source),
        ["103 -1900204906 0,7,14,21,56,70,84,98,112,126,140,154,84,91,98,105,112,119,1"]
    );
}

#[test]
fn dense_number_construction_preserves_iteration_and_snapshot_order() {
    let source = r#"
const out = [];
const bytes = values => new Uint8ClampedArray(values).join(",");
out.push(bytes([-1, 0.5, 1.5, 2.5, 255.5, NaN, Infinity]));
out.push(new Float32Array([16777217, -2.5]).join(","));
out.push(1 / new Float64Array([-0])[0]);
const values = [1, {valueOf() { values[2] = 99; return 2; }}, 3];
out.push(bytes(values));
const own = [1, 2];
own[Symbol.iterator] = function* () { yield 42; };
out.push(bytes(own));
const getter = [1, 2];
Object.defineProperty(getter, 0, { get() { getter[1] = 5; return 4; } });
out.push(bytes(getter));
const next = Object.getPrototypeOf([][Symbol.iterator]());
const original = next.next;
next.next = function() { return {done: true}; };
const empty = bytes([1, 2]);
next.next = original;
out.push(empty.length);
print(out.join("|"));
"#;
    assert_eq!(output(source), ["0,0,2,2,255,0,255|16777216,-2.5|-Infinity|1,2,3|42|4,5|0".to_string()]);
}
