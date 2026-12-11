// A counter kept in a field (`this.v++`, wrapped past 26 before anyone reads it) stays an int32 in [0, 26]: the
// method's store past the bound is overwritten before a call or return publishes it, so its values index a literal.
function Gen() { var z = 0; this.v = 0; this.out = [z, z, z, z]; }
Gen.prototype.fill = function () {
  for (var i = 0; i < 4; i++) {
    this.v++;
    if (this.v > 26) this.v = 1;
    this.out[i] = this.v;
  }
};
var n = +process.argv[process.argv.length - 1], s = 0;
var g = new Gen(), z = 0;
var table = [z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z, z];
for (var round = 0; round < n; round++) {
  g.fill();
  table[g.out[1]] = g.out[2];
  s = g.out[0] + g.out[3] + table[g.out[1]];
}
console.log("field_counter " + s);
