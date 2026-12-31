// RayTrace, `Class.create`: the constructor calls this.initialize.apply(this, arguments); each object lives for one expression.
// Eight objects made per round, each with three arguments. One step is one object made.
var Class = {
  create: function () {
    return function () {
      this.initialize.apply(this, arguments);
    };
  }
};
var Point = Class.create();
Point.prototype = {
  initialize: function (x, y, z) {
    this.x = x;
    this.y = y;
    this.z = z;
  }
};
function run(rounds) {
  var sum = 0;
  for (var r = 0; r < rounds; r++)
    for (var k = 0; k < 8; k++) {
      var p = new Point(r + k, k * 3 + 1, sum % 1009);
      sum = (sum + p.x + p.y * 2 + p.z) % 1000003;
    }
  return sum;
}
console.log(run(+scriptArgs[1]));
