const r=/a/g; r.foo=1; console.log(Object.keys(r).join()); for(const k in r) console.log(k);
const g=Object.getOwnPropertyDescriptor(Object.getPrototypeOf(Uint8Array).prototype,Symbol.toStringTag).get;
console.log(typeof g, g.call(new Uint8Array(2)), g.call([]), new Int16Array(1)[Symbol.toStringTag], Object.prototype.toString.call(new Float32Array(2)), Object.keys(new Uint8Array(2)).join());
console.log(Object.prototype.toString.call(new Map), Object.prototype.toString.call(/a/), {[Symbol.toStringTag]:'x'}+'');
class Q extends Uint8Array{} console.log(new Q(2)[Symbol.toStringTag], new Q(1)+'');
