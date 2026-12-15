class A { #e; x = 1; constructor(a) { this.#e = a; } get e() { return this.#e; } }
let sum = 0;
for (let i = 0; i < 50; i++) sum += new A(i).e + new A(i).x;
function call(f) { return f(1); }
const errors = [];
for (let i = 0; i < 50; i++) { try { call(A); errors.push('none'); } catch (error) { errors.push(error.name); } }
class R { constructor(o) { if (o) return o; } }
const marker = {};
console.log(sum, errors[0], errors[49], new R(marker) === marker, new R(0) instanceof R);
