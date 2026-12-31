// EarleyBoyer, `sc_assq`: a list of pairs searched for a key by identity, from the front. Each entry is a pair whose car is the key.
// 40 entries, 41 searches per round (the last key is absent): 860 links visited per round, one step each.
function sc_Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
function sc_assq(o, al) {
  while (al !== null) {
    if (al.car.car === o) return al.car;
    al = al.cdr;
  }
  return false;
}
var al = null;
for (var k = 0; k < 40; k++) al = new sc_Pair(new sc_Pair(k, k * k % 1000), al);
function run(rounds) {
  var sum = 0, hits = 0;
  for (var r = 0; r < rounds; r++) {
    for (var k = 0; k <= 40; k++) {
      var e = sc_assq(k, al);
      if (e !== false) {
        sum = (sum + e.cdr) % 1000003;
        hits++;
      }
    }
  }
  return (sum * 41 + hits) % 1000003;
}
console.log(run(+scriptArgs[1]));
