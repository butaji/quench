// OPS_PER_ITER=8000
// Primitive: a method call over three classes that inherit isInput from one base (C) except where E overrides it.
// Objects of S (inherits from U), E (overrides) and B (inherits from C) share one call site; each must get its own
// class's isInput. One op = one isInput call; 8 receivers, 1000 rounds per outer iteration.
Object.prototype.inheritsFrom = function (shuper) {
  function Inheriter() { }
  Inheriter.prototype = shuper.prototype;
  this.prototype = new Inheriter();
  this.superConstructor = shuper;
}
function C(s) { this.s = s; }
C.prototype.isInput = function () { return false; };
function U(s) { U.superConstructor.call(this, s); }
U.inheritsFrom(C);
function E(s) { E.superConstructor.call(this, s); }
E.inheritsFrom(U);
E.prototype.isInput = function () { return true; };
function S(s) { S.superConstructor.call(this, s); }
S.inheritsFrom(U);
function B(s) { B.superConstructor.call(this, s); }
B.inheritsFrom(C);
function runIter() {
  var cs = [];
  for (var k = 0; k < 8; k++) cs.push((k & 3) == 0 ? new S(k) : (k & 3) == 1 ? new E(k) : new B(k));
  var acc = 0;
  for (var r = 0; r < 1000; r++) for (var j = 0; j < 8; j++) acc = (acc + (cs[j].isInput() ? 2 : 0)) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p51_inherited_override " + sum);
