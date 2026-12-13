// A compiled relation against `null`, a Boolean or `undefined` converts the constant (`x <= null` is
// `x <= 0`); it is no Number the row may read from its hole.
function id(v) { return v; }
const tests = [(a) => id(a <= null), (a) => id(a < true), (a) => id(a >= false), (a) => id(a > undefined)];
const counts = tests.map(() => 0);
for (let i = 0; i < 2500; i++) tests.forEach((test, k) => { if (test(i - 100)) counts[k]++; });
console.log(counts.join(" "));
