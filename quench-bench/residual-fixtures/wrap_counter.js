// A wrap-around counter (`v++; if (v > 26) v = 1;`): where the comparison fails its complement bounds the
// counter (v <= 26), so it stays an int32 range and indexes a fixed literal.
function Gen() { this.v = 0; }
Gen.prototype.fill = function (out) {
  var v = this.v;
  for (var i = 0; i < 4; i++) {
    v++;
    if (v > 26) v = 1;
    out[i] = v;
  }
  this.v = v;
};
var n = +process.argv[process.argv.length - 1], s = 0;
var g = new Gen(), z = 0, out = [z, z, z, z];
for (var round = 0; round < n; round++) {
  g.fill(out);
  s = out[0] + out[3];
}
console.log("wrap_counter " + s);
