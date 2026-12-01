// Fields a program stores on an intrinsic constructor (`Object.extend = ...`, as Prototype.js-style code does) are
// the constructor's own, as a closure's statics are: a record the build places, written and read with no test.
Object.extend = function (destination, scale) { destination.weight = (destination.weight * scale) & 1023; return destination; };
Array.made = 0;
function Item(weight) { this.weight = weight; Array.made = (Array.made + 1) | 0; }
const n = +process.argv[process.argv.length - 1];
let total = 0;
for (let i = 0; i < n; i = (i + 1) | 0) total = (total + Object.extend(new Item(i), 3).weight) & 65535;
console.log("constructor_statics", total, Array.made, typeof Object.extend);
