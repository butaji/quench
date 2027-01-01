// Garbage collector load: each round makes 500 pairs, one in five linked into a list that is kept in a ring of 64 slots (the oldest list
// replaced), the rest made into a chain that is dropped at once. One step is one pair made; the collector copies the live ones.
function sc_Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
function run(rounds) {
  var ring = [], sum = 0;
  for (var k = 0; k < 64; k++) ring.push(null);
  for (var r = 0; r < rounds; r++) {
    var kept = null, tmp = null;
    for (var i = 0; i < 500; i++) {
      if (i % 5 === 0) kept = new sc_Pair(r * 500 + i, kept);
      else tmp = new sc_Pair(i, tmp);
    }
    ring[r & 63] = kept;
    sum = (sum + kept.car) % 1000003;
  }
  for (var k = 0; k < 64; k++)
    for (var l = ring[k]; l !== null; l = l.cdr) sum = (sum + l.car) % 1000003;
  return sum;
}
console.log(run(+scriptArgs[1]));
