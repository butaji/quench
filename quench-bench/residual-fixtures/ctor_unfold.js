// A construction unfolds its constructor after an allocation-only construction: the object's fields are written by
// the unfolded body, a method called on `this` inside it keeps working, and a constructor that returns a primitive
// still makes its `this` (one that returns an object is refused: `heap::construct`).
function P(x, y) { this.x = x; this.y = y; this.n = this.norm(); }
P.prototype.norm = function () { return this.x * this.x + this.y * this.y; };
function Box(v) { this.x = v; this.y = v; this.n = 2; if (v > 2) return v * 10; }
function C(p) { this.p = p; this.s = p.x + p.y; }
var kept = [];
function step(i) {
  var p = new P(i, 1);
  var b = new Box(i & 3);
  var c = new C(new P(1, i));
  if (i % 100 === 0) kept.push(c);
  return p.n + b.x * b.n + c.s + c.p.n;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum += step(i);
var tail = 0;
for (var j = 0; j < kept.length; j++) tail += kept[j].p.y;
console.log("ctor_unfold " + sum + " " + tail);
