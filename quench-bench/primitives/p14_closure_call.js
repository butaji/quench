// OPS_PER_ITER=1000000
// Primitive: closure creation and invocation as in earley-boyer's helper factories: a factory returns a
// function capturing its locals, a composed closure calls two captured closures, a closure is called
// through a variable, and a counter closure mutates its captured variable.
// One op = one closure creation or one closure call (16 per round, 62500 rounds).
function makeAdder(k) {
  return function (x) { return (x + k) | 0; };
}
function makeCounter(start) {
  var count = start;
  return function (step) { count = (count + step) | 0; return count; };
}
function makeCompose(f, g) {
  return function (x) { return f(g(x)); };
}
function runIter() {
  var acc = 0;
  for (var r = 0; r < 62500; r++) {
    var add = makeAdder(r & 15);
    var ctr = makeCounter(r);
    var f = makeCompose(add, ctr);
    for (var j = 0; j < 4; j++) acc = (acc + f(j)) | 0;
    acc = (acc + ctr(1)) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p14_closure_call " + sum);
