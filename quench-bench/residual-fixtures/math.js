// Math.log and Math.pow as edge rows of Numbers, their edge cases (NaN, -0, Infinity), Math's constants, and
// ToNumber of objects by their class's valueOf; a geometric mean over an array of Numbers and one of objects.
function Box(value) {
  this.value = value;
}
Box.prototype.valueOf = function () {
  return this.value;
};
function mean(numbers) {
  let log = 0;
  for (let i = 0; i < numbers.length; i++) log += Math.log(numbers[i]);
  return Math.pow(Math.E, log / numbers.length);
}
const n = +process.argv[process.argv.length - 1];
const infinity = 1 / 0;
const nan = 0 / 0;
let edges = 0;
if (Math.log(1) === 0) edges++;
if (Math.log(0) === -infinity) edges++;
const negative = Math.log(-1);
if (negative !== negative) edges++;
if (Math.log(infinity) === infinity) edges++;
if (Math.pow(2, 10) === 1024) edges++;
if (1 / Math.pow(-0, 3) === -infinity) edges++;
if (Math.pow(-0, -1) === -infinity) edges++;
const one = Math.pow(1, infinity);
if (one !== one) edges++;
if (Math.pow(nan, 0) === 1) edges++;
if (Math.pow(4, 0.5) === 2) edges++;
if (Math.log(Math.E) === 1 && Math.PI > 3.14 && Math.SQRT2 * Math.SQRT2 > 1.99) edges++;
let boxes = 0;
if (Math.log(new Box(Math.E)) === 1) boxes++;
if (Math.pow(new Box(2), new Box(3)) === 8) boxes++;
const numbers = [];
const objects = [];
for (let i = 1; i <= n; i++) {
  numbers.push(i * 2);
  objects.push(new Box(i * 2));
}
let means = 0;
const a = mean(numbers);
const b = mean(objects);
if (a === b && a > 1) means = 1;
console.log("math", edges, boxes, means);
