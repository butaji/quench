// A count that doubles past int32: the field's check fails, the run starts again as the engine's, and what was printed
// before the check is printed once, by that run.
function Counter() {
  this.n = 0;
}
Counter.prototype.add = function (k) {
  this.n = this.n + k;
};
var counter = new Counter();
console.log("before");
for (var i = 0; i < 100; i++) counter.add(i * 3);
for (var j = 0; j < 40; j++) counter.add(counter.n);
console.log(counter.n);
