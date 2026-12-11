// A growing array: `push` appends through the push edge, `length` is a word of its record, and an index a
// comparison bounds below its length (arrays only grow, so it stays below) reads its value with no test.
function Suite(name, weight) { this.name = name; this.weight = weight; Suite.suites.push(this); }
Suite.suites = [];
function total() {
  var sum = 0;
  for (var i = 0; i < Suite.suites.length; i++) sum = (sum + Suite.suites[i].weight) | 0;
  return sum;
}
const n = +process.argv[process.argv.length - 1];
for (let i = 0; i < n; i = (i + 1) | 0) new Suite("s", i);
const scores = [];
for (let i = 0; i < n; i = (i + 1) | 0) scores.push(i * 0.5);
var half = 0;
var length = scores.length;
for (var j = 0; j < length; j++) half = half + scores[j];
let big = 0;
if (half > 22) big = 1;
console.log("grow", total(), Suite.suites.length, big);
