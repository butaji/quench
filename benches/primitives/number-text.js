// A Splay key is one deterministic V8 Math.random value in [0, 1).
function next(seed) {
  seed = (seed + 0x7ed55d16 + (seed << 12)) >>> 0;
  seed = (seed ^ 0xc761c23c ^ (seed >>> 19)) >>> 0;
  seed = (seed + 0x165667b1 + (seed << 5)) >>> 0;
  seed = (seed + 0xd3a2646c ^ (seed << 9)) >>> 0;
  seed = (seed + 0xfd7046c5 + (seed << 3)) >>> 0;
  seed = (seed ^ 0xb55a4f09 ^ (seed >>> 16)) >>> 0;
  return seed;
}
var arg = scriptArgs[1] || "0";
var seed = 49734321;
var total = 0;
if (arg === "strings") {
  var edges = [0, -0, 1e-7, 1e-6, 1e-5, 1e20, 1e21, -1e-7, -1e-6, -1e-5, -1e20, -1e21, 1.2345678901234567, 9007199254740991];
  for (var e = 0; e < edges.length; e++) console.log(String(edges[e]));
  for (var k = 0; k < 8192; k++) { seed = next(seed); console.log(String((seed & 0xfffffff) / 0x10000000)); }
} else {
  var rounds = Number(arg);
  for (var round = 0; round < rounds; round++) {
    for (var i = 0; i < 8192; i++) {
      seed = next(seed);
      var s = String((seed & 0xfffffff) / 0x10000000);
      total += (i + 1) * s.length;
    }
  }
  console.log(total);
}
