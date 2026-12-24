// === compares text by content and everything else that is not a number or a big integer by identity; a switch over symbols does the same.
const o = {}, f = () => 1, s1 = Symbol("a"), s2 = Symbol("a"), reg = Symbol.for("a");
let rope = "x"; for (let i = 0; i < 30; i++) rope += "yz"; let rope2 = "x"; for (let i = 0; i < 30; i++) rope2 += "yz";
const vs = [o, {}, f, [], s1, s2, reg, Symbol.for("a"), "a", "", rope, rope2, 0, -0, 1, 1.5, NaN, 2n, BigInt(2), 2, true, false, null, undefined, 1n << 70n, 1n << 70n];
for (const a of vs) console.log(vs.map((b) => (a === b ? 1 : 0)).join("") + " " + vs.map((b) => { try { return a == b ? 1 : 0; } catch (e) { return "e"; } }).join("") + " " + (a ? "true" : "false") + " " + !a);
class K { static A = Symbol("A"); static B = Symbol("B"); static C = Symbol("A"); static D = "D"; static E = o; }
const pick = (v) => { switch (v) { case K.A: return "A"; case K.B: return "B"; case K.C: return "C"; case K.D: return "D"; case K.E: return "E"; case null: return "null"; default: return "none"; } };
for (let i = 0; i < 300; i++) for (const v of [K.A, K.B, K.C, "D", o, null, undefined, 3, Symbol("A")]) pick(v);
console.log([K.A, K.B, K.C, "D", o, null, undefined, 3, Symbol("A")].map(pick).join());
