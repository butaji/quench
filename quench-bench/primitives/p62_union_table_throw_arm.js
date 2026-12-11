// OPS_PER_ITER=1000000
// Primitive: a method call over a union of five classes. A, B, C and D have f; Z does not. Z sits in the same array
// (a shared allocation site), so the call's receiver union includes Z through a branch the loop never takes.
// Z is never called. The dispatch must stay exact: a call of Z's missing f would throw.
function A(v) { this.v = v; }
A.prototype.f = function (p) { this.v = (this.v + p) & 0xffff; return this.v; };
function B(v) { this.v = v; }
B.prototype.f = function (p) { this.v = (this.v ^ p) & 0xffff; return this.v + 1; };
function C(v) { this.v = v; }
C.prototype.f = function (p) { this.v = (this.v + (p & 7)) & 0xffff; return this.v >> 1; };
function D(v) { this.v = v; }
D.prototype.f = function (p) { this.v = (this.v + p * 3) & 0xffff; return this.v & 0xff; };
function Z(v) { this.v = v; }
function runIter() {
  var items = [new A(1), new B(2), new C(3), new D(4), new Z(5)];
  var acc = 0;
  for (var j = 0; j < 1000000; j++) {
    var e = items[j & 3];
    if (acc === -7) e = items[4];
    acc = (acc + e.f(j)) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p62_union_table_throw_arm " + sum);
