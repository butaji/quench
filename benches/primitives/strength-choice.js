// DeltaBlue BinaryConstraint.chooseMethod: Strength.stronger and Strength.weaker on six shared Strength objects.
// One step is one chooseMethod call on one constraint of a ring of 64 constraints; 64 steps per round.
function Strength(strengthValue, name) {
  this.strengthValue = strengthValue;
  this.name = name;
}
Strength.stronger = function (s1, s2) { return s1.strengthValue < s2.strengthValue; };
Strength.weaker = function (s1, s2) { return s1.strengthValue > s2.strengthValue; };
var STRENGTHS = [
  new Strength(0, "required"),
  new Strength(1, "strong-preferred"),
  new Strength(2, "strong-default"),
  new Strength(3, "normal"),
  new Strength(4, "weak-default"),
  new Strength(5, "weakest-but-one")
];
var Direction = { NONE: 0, FORWARD: 1, BACKWARD: 2 };
function Variable(mark, walkStrength) {
  this.mark = mark;
  this.walkStrength = walkStrength;
}
function BinaryConstraint(strength, v1, v2) {
  this.strength = strength;
  this.v1 = v1;
  this.v2 = v2;
  this.direction = Direction.NONE;
}
BinaryConstraint.prototype.chooseMethod = function (mark) {
  if (this.v1.mark == mark) {
    this.direction = (this.v2.mark != mark && Strength.stronger(this.strength, this.v2.walkStrength))
      ? Direction.FORWARD
      : Direction.NONE;
  }
  if (this.v2.mark == mark) {
    this.direction = (this.v1.mark != mark && Strength.stronger(this.strength, this.v1.walkStrength))
      ? Direction.BACKWARD
      : Direction.NONE;
  }
  if (Strength.weaker(this.v1.walkStrength, this.v2.walkStrength)) {
    this.direction = Strength.stronger(this.strength, this.v1.walkStrength)
      ? Direction.BACKWARD
      : Direction.NONE;
  } else {
    this.direction = Strength.stronger(this.strength, this.v2.walkStrength)
      ? Direction.FORWARD
      : Direction.BACKWARD;
  }
};
function run(rounds) {
  var vars = [], cons = [], total = 0;
  for (var i = 0; i < 64; i++) vars.push(new Variable(0, STRENGTHS[i % 6]));
  for (var j = 0; j < 64; j++) cons.push(new BinaryConstraint(STRENGTHS[(j * 5) % 6], vars[j], vars[(j + 1) % 64]));
  for (var r = 0; r < rounds; r++) {
    var mark = r + 1;
    for (var k = 0; k < 64; k++) {
      vars[k].mark = (k + r) % 3 == 0 ? mark : 0;
      vars[k].walkStrength = STRENGTHS[(k * 7 + r * 5) % 6];
    }
    for (var c = 0; c < 64; c++) {
      cons[c].chooseMethod(mark);
      total += cons[c].direction;
    }
  }
  return Math.floor(total);
}
console.log(run(+scriptArgs[1]));
