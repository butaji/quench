// OPS_PER_ITER=100000
// Primitive: deltablue's Plan.execute. A plan is a collection of constraints of two classes that inherit a base;
// executing it calls each one's execute, which reads the inherited accessors input() and output() (a ternary on a
// direction compared with a global constant object's field) and copies a value; two unary classes (deltablue's
// stay and edit constraints) execute nothing. One op = one c.execute().
Object.prototype.inheritsFrom = function (shuper) {
  function Inheriter() { }
  Inheriter.prototype = shuper.prototype;
  this.prototype = new Inheriter();
  this.superConstructor = shuper;
};
var Direction = new Object();
Direction.NONE = 0; Direction.FORWARD = 1; Direction.BACKWARD = -1;
function Variable(value) { this.value = value; }
function Binary(v1, v2, direction) { this.v1 = v1; this.v2 = v2; this.direction = direction; }
Binary.prototype.input = function () { return (this.direction == Direction.FORWARD) ? this.v1 : this.v2; };
Binary.prototype.output = function () { return (this.direction == Direction.FORWARD) ? this.v2 : this.v1; };
function Equality(v1, v2) { Equality.superConstructor.call(this, v1, v2, Direction.FORWARD); }
Equality.inheritsFrom(Binary);
Equality.prototype.execute = function () { this.output().value = this.input().value; };
function Scale(v1, v2, scale) { Scale.superConstructor.call(this, v1, v2, Direction.FORWARD); this.scale = scale; }
Scale.inheritsFrom(Binary);
Scale.prototype.execute = function () { this.output().value = (this.input().value * this.scale) | 0; };
function Unary(v) { this.myOutput = v; }
Unary.prototype.output = function () { return this.myOutput; };
function Stay(v) { Stay.superConstructor.call(this, v); }
Stay.inheritsFrom(Unary);
Stay.prototype.execute = function () { };
function Edit(v) { Edit.superConstructor.call(this, v); }
Edit.inheritsFrom(Unary);
Edit.prototype.execute = function () { };
function Plan() { this.elms = new Array(); }
Plan.prototype.add = function (c) { this.elms.push(c); };
Plan.prototype.size = function () { return this.elms.length; };
Plan.prototype.constraintAt = function (index) { return this.elms[index]; };
Plan.prototype.execute = function () {
  for (var i = 0; i < this.size(); i++) {
    var c = this.constraintAt(i);
    c.execute();
  }
};
function runIter() {
  var plan = new Plan(), head = new Variable(1), prev = head;
  for (var k = 0; k < 100; k++) {
    if (k == 0) { plan.add(new Edit(prev)); continue; }
    if (k == 50) { plan.add(new Stay(prev)); continue; }
    var next = new Variable(0);
    plan.add((k % 10) == 9 ? new Scale(prev, next, 1) : new Equality(prev, next));
    prev = next;
  }
  var c = 0;
  for (var r = 0; r < 1000; r++) {
    head.value = r;
    plan.execute();
    c = (c + prev.value) | 0;
  }
  return c;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p30_plan_execute " + sum);
