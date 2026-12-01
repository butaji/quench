// `new Array()` and `new Object()` are the literals `[]` and `{}` of their site: an array the push edge grows and
// an object of the site's class, whose stores define its fields.
function Point(x, y) { this.x = x; this.y = y; }
function Bag() { this.items = new Array(); }
Bag.prototype.add = function (point) { this.items.push(point); };
Bag.prototype.sum = function () {
  var total = 0;
  for (var i = 0; i < this.items.length; i++) total = (total + this.items[i].x) & 65535;
  return total;
};
const n = +process.argv[process.argv.length - 1];
const bag = new Bag();
const halves = new Array();
for (let i = 0; i < n; i = (i + 1) | 0) { bag.add(new Point(i, (i + 1) | 0)); halves.push(i * 0.5); }
var half = 0;
for (var j = 0; j < halves.length; j++) half = half + halves[j];
let big = 0;
if (half > 22) big = 1;
const options = new Object();
options.width = 3;
options.height = bag.items.length;
console.log("intrinsics", bag.sum(), bag.items.length, big, (options.width + options.height) & 255, typeof Array, typeof Object, typeof options);
