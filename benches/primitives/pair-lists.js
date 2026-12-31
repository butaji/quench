// EarleyBoyer: lists of pairs, made anew by a recursive map with a closure, then turned round.
function Pair(car, cdr) {
  this.car = car;
  this.cdr = cdr;
}
function map(f, l) {
  return l === null ? null : new Pair(f(l.car), map(f, l.cdr));
}
function reverse(l) {
  var r = null;
  while (l !== null) {
    r = new Pair(l.car, r);
    l = l.cdr;
  }
  return r;
}
function run(rounds) {
  var l = null, sum = 0;
  for (var i = 0; i < 500; i++) l = new Pair(i, l);
  for (var r = 0; r < rounds; r++) {
    var k = r & 7;
    l = reverse(map(function (x) { return (x + k) & 1023; }, l));
    sum = (sum + l.car) & 0xffffff;
  }
  return sum;
}
console.log(run(+scriptArgs[1]));
