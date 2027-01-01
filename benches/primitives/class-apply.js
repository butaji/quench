// RayTrace's Class.create and its constructors: each object is made through this.initialize.apply(this, arguments).
// One step is one object made this way, with its three numbers added to the total; one object per round.
var Class = {
  create: function () {
    return function () {
      this.initialize.apply(this, arguments);
    };
  }
};
var Triple = Class.create();
Triple.prototype = {
  initialize: function (x, y, z) {
    this.x = x;
    this.y = y;
    this.z = z;
  }
};
function run(rounds) {
  var total = 0;
  for (var k = 0; k < rounds; k++) {
    var t = new Triple((k * 37) % 101, (k * 53) % 103 + 0.5, k % 7);
    total += t.x + t.y + t.z;
  }
  return Math.floor(total);
}
console.log(run(+scriptArgs[1]));
