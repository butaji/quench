// EarleyBoyer, sc_assq over binding lists: sixteen lists of one to four (symbol . value) entries, each searched for eight symbols per round
// (hits and misses mixed), the value of a hit read with bound.cdr. One step is one link of a list visited by sc_assq.
function sc_Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
var SYMS = ['s0', 's1', 's2', 's3', 's4', 's5', 's6', 's7'];
var links = 0;
function sc_assq(o, al) {
  while (al !== null) {
    links++;
    if (al.car.car === o) return al.car;
    al = al.cdr;
  }
  return false;
}
function make_lists() {
  var lists = [];
  for (var b = 0; b < 16; b++) {
    var n = 1 + (b * 7) % 4, al = null;
    for (var j = n - 1; j >= 0; j--)
      al = new sc_Pair(new sc_Pair(SYMS[(b + 3 * j) % 8], (b * 13 + j * 7 + 1) % 1000), al);
    lists.push(al);
  }
  return lists;
}
function run(rounds) {
  var lists = make_lists(), sum = 0, hits = 0;
  for (var r = 0; r < rounds; r++) {
    for (var b = 0; b < 16; b++) {
      for (var i = 0; i < 8; i++) {
        var bound = sc_assq(SYMS[(i + r) % 8], lists[b]);
        if (bound !== false) {
          sum = (sum + bound.cdr) % 1000003;
          hits++;
        }
      }
    }
  }
  return (sum * 31 + hits * 7 + links) % 1000003;
}
console.log(run(+scriptArgs[1]));
