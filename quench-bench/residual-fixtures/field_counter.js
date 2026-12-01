// A counter kept in a field (`this.v2++`, wrapped past 26 before anyone reads it) stays an int32 in [0, 26]: the
// method's store past the bound is overwritten before a call or return publishes it, so its values index a literal.
function Worker(seed) {
  this.v2 = seed;
  this.a2 = [0, 0, 0, 0];
}
Worker.prototype.fill = function () {
  for (var i = 0; i < 4; i++) {
    this.v2++;
    if (this.v2 > 26) this.v2 = 1;
    this.a2[i] = this.v2;
  }
};
var weights = [0, 3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8, 9, 7, 9, 3, 2, 3, 8, 4, 6, 2, 6, 4, 3, 3];
var w = new Worker(0);
var total = 0;
for (var round = 0; round < 50; round++) {
  w.fill();
  for (var j = 0; j < 4; j++) total += weights[w.a2[j]];
}
console.log("field_counter", total);
