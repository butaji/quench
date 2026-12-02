// Reads of a growing array at keys no comparison bounds below its length: an int32 counter, a Number counter, and
// a key past the end, each the element where the key names one, else `undefined` (`Emitter::unbounded_element_plan`).
function Item(value) { this.value = value; }
function Bag() { this.items = new Array(); }
Bag.prototype.add = function (item) { this.items.push(item); };
Bag.prototype.at = function (index) { return this.items[index]; };
Bag.prototype.size = function () { return this.items.length; };
const n = +process.argv[process.argv.length - 1];
const bag = new Bag();
for (let i = 0; i < n; i = (i + 1) | 0) bag.add(new Item(i * 3));
let sum = 0;
for (var j = 0; j < bag.size(); j++) sum = (sum + bag.at(j).value) | 0;
const past = bag.at(n + 5);
console.log("grown_read", sum, past ? "defined" : "undefined", bag.at(1.5) ? "defined" : "undefined");
