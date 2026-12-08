// Class getters read at a site past the first, whose bodies compute, throw, or change shape.
class P {
  constructor(x) { this.b = x; }
  get g() { return this.b + 1; }
  get boom() { if (this.b === 77) throw new RangeError('b' + this.b); return this.b; }
}
class Q extends P { get g() { return super.g * 10; } }
const objs = [];
for (let i = 0; i < 100; i++) objs.push(i % 3 ? new P(i) : new Q(i));
let s = 0;
for (let i = 0; i < 5000; i++) s += objs[i % 100].g;
const caught = [];
for (let i = 0; i < 100; i++) { try { s += objs[i].boom; } catch (e) { caught.push(e.message); } }
Object.defineProperty(P.prototype, 'g', { get() { return -1; } });
let t = 0;
for (let i = 0; i < 100; i++) t += objs[i].g;
console.log(s, caught.join(), t);
