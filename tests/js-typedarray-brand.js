const constructors = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array, BigInt64Array, BigUint64Array];
let checked = 0;
let rejected = 0;
for (let i = 0; i < constructors.length; i++) {
  const p = constructors[i].prototype;
  const getters = [() => p.buffer, () => p.byteOffset, () => p.byteLength];
  for (let j = 0; j < getters.length; j++) {
    checked++;
    try { getters[j](); } catch (e) { if (e instanceof TypeError) rejected++; }
  }
}
const view = new Int8Array(2);
console.log(rejected, checked, view.buffer instanceof ArrayBuffer, view.byteOffset, view.byteLength);
