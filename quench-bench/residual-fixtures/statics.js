// A closure's own fields (`C.x = v`): a counter and a binary64 total in the closure's static record, a text
// that folds, and module bindings in frame locals (`let`, `const`, function declarations).
function Counter(step) { this.step = step; Counter.made = (Counter.made + 1) | 0; }
Counter.made = 0;
Counter.label = "statics";
Counter.total = 0.5;
function bump(c, n) { Counter.total = Counter.total + c.step * n; return Counter.total; }
const n = +process.argv[process.argv.length - 1];
let over = 0;
for (let i = 0; i < n; i++) { const c = new Counter(3); if (bump(c, 2) > 30.25) over = (over + 1) | 0; }
console.log(Counter.label, Counter.made, over);
