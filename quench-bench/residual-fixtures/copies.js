// One helper called with arrays of different kinds: each call site runs its own copy of it.
function Point(x) { this.x = x; }
function count(list) { return list.length; }
const n = +process.argv[process.argv.length - 1];
const numbers = [];
const points = [];
for (let i = 0; i < n; i = (i + 1) | 0) { numbers.push(i); points.push(new Point(i)); }
let total = 0;
for (var j = 0; j < numbers.length; j++) total = (total + numbers[j]) & 65535;
for (var k = 0; k < points.length; k++) total = (total + points[k].x) & 65535;
console.log("copies", count(numbers), count(points), total);
