function Counter() { this.v = 0; this.n = 0; }
Counter.prototype.add = function (k) { this.v += k; this.n++; return this.n; };
function run(rounds) {
  var c = new Counter();
  for (var r = 0; r < rounds; r++) for (var i = 1; i <= 1000; i++) c.add(i % 3);
  return c.v;
}
print(run(36000) === 36000000 ? "ok" : "wrong");
