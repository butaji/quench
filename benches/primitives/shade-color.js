// RayTrace Color arithmetic: a shade is a chain of Color methods, each making a new Color, but limit, which changes its own.
// One step is one method call (multiplyScalar, add, multiply, blend or limit); five steps per round.
function Color(r, g, b) {
  this.red = r;
  this.green = g;
  this.blue = b;
}
Color.prototype = {
  add: function (c) { return new Color(this.red + c.red, this.green + c.green, this.blue + c.blue); },
  multiplyScalar: function (f) { return new Color(this.red * f, this.green * f, this.blue * f); },
  multiply: function (c) { return new Color(this.red * c.red, this.green * c.green, this.blue * c.blue); },
  blend: function (c, w) {
    return new Color(this.red + (c.red - this.red) * w, this.green + (c.green - this.green) * w, this.blue + (c.blue - this.blue) * w);
  },
  limit: function () {
    this.red = this.red > 0.0 ? (this.red > 1.0 ? 1.0 : this.red) : 0.0;
    this.green = this.green > 0.0 ? (this.green > 1.0 ? 1.0 : this.green) : 0.0;
    this.blue = this.blue > 0.0 ? (this.blue > 1.0 ? 1.0 : this.blue) : 0.0;
    return this;
  }
};
var tint = new Color(0.1, 0.2, 0.3);
function run(rounds) {
  var total = 0;
  for (var k = 0; k < rounds; k++) {
    var base = new Color((k % 11) / 10, (k % 7) / 10, (k % 5) / 10);
    var c = base.multiplyScalar((k % 9) / 4 + 0.5).add(tint).multiply(base).blend(base, 0.25).limit();
    total += c.red + c.green + c.blue;
  }
  return Math.floor(total * 1000);
}
console.log(run(+scriptArgs[1]));
