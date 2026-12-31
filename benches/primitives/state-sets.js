// Earley, the sets of configurations in a vector of states: a set is a list, and a configuration is added to the set of its
// state only if a memq walk over the list does not find it. 8 sets, each cleared in a round; 200 adds per round.
// One step is one add.
function sc_Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
function sc_memq(o, l) {
  while (l !== null) {
    if (l.car === o) return l;
    l = l.cdr;
  }
  return false;
}
var seed = 7;
function next() {
  seed = (seed * 1103 + 12345) % 65536;
  return seed;
}
function run(rounds) {
  var sets = [], sum = 0, hits = 0;
  for (var r = 0; r < rounds; r++) {
    for (var i = 0; i < 8; i++) sets[i] = null;
    for (var a = 0; a < 200; a++) {
      var x = next(), s = x % 8, c = (x >> 4) % 64;
      if (sc_memq(c, sets[s]) === false) {
        sets[s] = new sc_Pair(c, sets[s]);
        sum = (sum + c) % 1000003;
      } else hits++;
    }
  }
  return (sum * 1000 + hits) % 1000003;
}
console.log(run(+scriptArgs[1]));
