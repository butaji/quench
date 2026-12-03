// A dense int switch (a jump table over the case slots): every label, the default past them, a fall-through, and a
// discriminant below the labels.
function weight(k) {
  switch (k) {
    case 0: return 7;
    case 1: return 11;
    case 2:
    case 3: return 13;
    case 5: return 17;
    default: return 1;
  }
}
const n = +process.argv[process.argv.length - 1];
function run() {
  var s = 0;
  for (var i = 0; i < n; i++) s += weight((i & 15) - 3) * (i + 3) + weight(i & 7);
  return s;
}
console.log(run());
