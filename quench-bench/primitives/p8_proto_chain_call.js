// OPS_PER_ITER=1024000
// Primitive: deltablue's constraint hierarchy (Constraint -> Unary/Binary -> Stay/Edit, Equality/Scale), inherited
// with deltablue's Object.prototype.inheritsFrom. isSatisfied and isInput resolve on base prototypes, chooseMethod is
// overridden per arity and execute per leaf class, so each call site sees a mixed array of receivers.
// One op = one method call; 4 per constraint per round, 64 constraints, 4000 rounds per outer iteration.
Object.prototype.inheritsFrom = function (shuper) {
  function Inheriter() { }
  Inheriter.prototype = shuper.prototype;
  this.prototype = new Inheriter();
  this.superConstructor = shuper;
}
function Variable(value, walkStrength) {
  this.value = value;
  this.mark = 0;
  this.walkStrength = walkStrength;
}
function Constraint(strength) {
  this.strength = strength;
  this.satisfied = false;
}
Constraint.prototype.isSatisfied = function () {
  return this.satisfied;
};
Constraint.prototype.isInput = function () {
  return false;
};
function UnaryConstraint(v, strength) {
  UnaryConstraint.superConstructor.call(this, strength);
  this.myOutput = v;
}
UnaryConstraint.inheritsFrom(Constraint);
UnaryConstraint.prototype.chooseMethod = function (mark) {
  this.satisfied = (this.myOutput.mark != mark) && this.strength < this.myOutput.walkStrength;
  if (this.satisfied) this.myOutput.mark = mark;
};
function StayConstraint(v, str) {
  StayConstraint.superConstructor.call(this, v, str);
}
StayConstraint.inheritsFrom(UnaryConstraint);
StayConstraint.prototype.execute = function () {
  return this.myOutput.value;
};
function EditConstraint(v, str) {
  EditConstraint.superConstructor.call(this, v, str);
}
EditConstraint.inheritsFrom(UnaryConstraint);
EditConstraint.prototype.isInput = function () {
  return true;
};
EditConstraint.prototype.execute = function () {
  this.myOutput.value = (this.myOutput.value + 1) & 0xffff;
  return this.myOutput.value;
};
function BinaryConstraint(v1, v2, strength) {
  BinaryConstraint.superConstructor.call(this, strength);
  this.v1 = v1;
  this.v2 = v2;
}
BinaryConstraint.inheritsFrom(Constraint);
BinaryConstraint.prototype.chooseMethod = function (mark) {
  this.satisfied = (this.v1.mark == mark) && (this.v2.mark != mark) && this.strength < this.v2.walkStrength;
  if (this.satisfied) this.v2.mark = mark;
};
function EqualityConstraint(v1, v2, str) {
  EqualityConstraint.superConstructor.call(this, v1, v2, str);
}
EqualityConstraint.inheritsFrom(BinaryConstraint);
EqualityConstraint.prototype.execute = function () {
  this.v2.value = this.v1.value;
  return this.v2.value;
};
function ScaleConstraint(v1, v2, str) {
  ScaleConstraint.superConstructor.call(this, v1, v2, str);
}
ScaleConstraint.inheritsFrom(BinaryConstraint);
ScaleConstraint.prototype.execute = function () {
  this.v2.value = (this.v1.value * 3 + 1) & 0xffff;
  return this.v2.value;
};
function runIter() {
  var vars = [], cs = [];
  for (var i = 0; i < 16; i++) vars.push(new Variable(i, i & 7));
  for (var k = 0; k < 64; k++) {
    if ((k & 3) == 0) cs.push(new StayConstraint(vars[k & 15], 2));
    else if ((k & 3) == 1) cs.push(new EditConstraint(vars[(k + 1) & 15], 0));
    else if ((k & 3) == 2) cs.push(new EqualityConstraint(vars[(k + 5) & 15], vars[k & 15], 1));
    else cs.push(new ScaleConstraint(vars[(k + 3) & 15], vars[(k + 9) & 15], 3));
  }
  var acc = 0;
  for (var r = 0; r < 4000; r++) {
    for (var j = 0; j < 64; j++) {
      var c = cs[j];
      c.chooseMethod(r);
      acc = (acc + (c.isSatisfied() ? 1 : 0)) | 0;
      acc = (acc + (c.isInput() ? 2 : 0)) | 0;
      acc = (acc + c.execute()) | 0;
    }
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p8_proto_chain_call " + sum);
