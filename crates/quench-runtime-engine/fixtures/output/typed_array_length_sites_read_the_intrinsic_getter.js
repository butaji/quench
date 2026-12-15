// forms: Specialized
// A `length` site that read a typed array's reads the intrinsic getter's geometry first
// (`TYPED_LENGTH_SITE`): an own `length`, a subclass getter, arrays and strings at the
// same site, a length-tracking view across a resize and a detached buffer read as before.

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
// expect: 3,5,99,-1,2,4,3|3,5,99,-1,2,4,3|3,5,99,-1,2,4,3|8|12|0
