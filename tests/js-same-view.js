// A place that always saw the same typed array asks whether it still is that one. The array may change its
// buffer, lose it, or be another one from some round on, and out of range stays out of range.
const f64 = new Float64Array(64), i32 = new Int32Array(f64.buffer, 32, 40), u8 = new Uint8Array(f64.buffer)
let out = []
function sum(n) { let s = 0; for (let i = 0; i < n; i++) s += i32[i & 31]; return s }
function put(n, by) { for (let i = 0; i < n; i++) i32[i & 31] = (i32[i & 31] + by) | 0; return i32[7] }
for (let k = 0; k < 400; k++) { put(300, 3); sum(300) }
out.push(put(32, 1), sum(32), i32[40], i32[-1], i32[1.5])

let at = f64
function read(i) { return at[i] }
function write(i, v) { at[i] = v; return at[i] }
f64.fill(0.5)
let s = 0
for (let k = 0; k < 60000; k++) { s += read(k & 63); write(k & 63, 0.25) }
out.push(s, read(64), read(-1), write(64, 9), write(3, "7.5"), write(4, undefined))
at = new Float32Array([1.1, 2.2]); out.push(read(1), read(2), write(0, 0.1))
at = [10, 20.5, "x"]; out.push(read(1), read(2), write(5, 6), at.length)
at = "text"; out.push(read(1))
at = u8; out.push(write(1, 511), read(1))

const big = new Uint8Array(new ArrayBuffer(16, { maxByteLength: 64 }))
function tail(i) { return big[i] }
for (let k = 0; k < 60000; k++) tail(k & 15)
out.push(tail(20)); big.buffer.resize(32); big[20] = 5; out.push(tail(20)); big.buffer.resize(8); out.push(tail(12), tail(3))

const gone = new Int32Array(8).fill(4)
function look(i) { return gone[i] }
function poke(i, v) { "use strict"; gone[i] = v; return gone[i] }
for (let k = 0; k < 60000; k++) { look(k & 7); poke(k & 7, 4) }
out.push(look(2)); gone.buffer.transfer(); out.push(look(2), poke(2, 1), gone.length)
console.log(out.map(String).join(" "))
