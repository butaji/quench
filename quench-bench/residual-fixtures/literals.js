// An empty object literal and its field definitions: a literal class per site, its fields sealed words or,
// where every write fills one value the build holds whole (a closure), folded.
const hooks = { add: function (a, b) { return (a + b) | 0; }, scale: 3 };
function run(h, n) {
  let s = 0;
  for (let i = 0; i < n; i = (i + 1) | 0) s = h.add(s, h.scale);
  return s;
}
const n = +process.argv[process.argv.length - 1];
let t = 0;
for (let i = 0; i < n; i = (i + 1) | 0) {
  const p = {};
  p.x = i;
  p.y = 2;
  t = (t + p.x * p.y) | 0;
}
console.log("literals", run(hooks, n), t);
