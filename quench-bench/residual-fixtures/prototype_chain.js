// Classes that inherit through a helper on Object.prototype (deltablue's inheritsFrom): each call makes its own
// Inheriter, whose prototype aliases the parent's, so a method resolves along the chain; a constructor calls its
// parent's with Function.prototype.call.
Object.prototype.inheritsFrom = function (shuper) {
  function Inheriter() { }
  Inheriter.prototype = shuper.prototype;
  this.prototype = new Inheriter();
  this.superConstructor = shuper;
}
function Base(v) { this.v = v; }
Base.prototype.kind = function () { return 1; };
Base.prototype.value = function () { return this.v * this.kind(); };
function Twice(v) { Twice.superConstructor.call(this, v); }
Twice.inheritsFrom(Base);
Twice.prototype.kind = function () { return 2; };
function Thrice(v) { Thrice.superConstructor.call(this, v); }
Thrice.inheritsFrom(Twice);
Thrice.prototype.kind = function () { return 3; };
function Plain(v) { Plain.superConstructor.call(this, v + 1); }
Plain.inheritsFrom(Base);
const n = +process.argv[process.argv.length - 1];
function run() {
  var s = 0;
  for (var i = 0; i < n; i++) s += new Twice(i).value();
  for (var i = 0; i < n; i++) s += new Thrice(i).value();
  for (var i = 0; i < n; i++) s += new Plain(i).value();
  // One site over objects of all three classes: the method each class's chain resolves, picked by its class word.
  for (var i = 0; i < n; i++) {
    var k = i & 3;
    var o = k == 0 ? new Twice(i) : k == 1 ? new Plain(i) : new Thrice(i);
    s += o.value();
  }
  return s;
}
console.log(run());
