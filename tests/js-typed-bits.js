const kinds = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array]
const seen = []
for (const From of kinds) for (const To of kinds) {
  const from = new From([1, -1, 200, 127, 128, 255, 256, 65535, 40000, -40000]), to = new To(12)
  to.set(from, 1)
  const both = new To(from.buffer.slice(0, 8)), over = new From(both.buffer)
  over.set(both.subarray(0, over.length - 1 < both.length ? Math.max(0, over.length - 1) : both.length), over.length > 1 ? 1 : 0)
  seen.push(From.name + ' ' + To.name + ' ' + Array.from(to).map(String).join() + ' ' + Array.from(new To(from)).map(String).join() + ' ' + Array.from(over).map(x => String(x)).join())
}
const s = new BigInt64Array([-1n, 5n]), u = new BigUint64Array(s)
seen.push(String(u[0]) + ' ' + String(u[1]))
let thrown = 0
for (const [a, b] of [[Int8Array, BigInt64Array], [BigInt64Array, Float64Array]]) try { new a(2).set(new b(2)) } catch (e) { thrown += e instanceof TypeError }
console.log(seen.join('\n')); console.log(thrown)
