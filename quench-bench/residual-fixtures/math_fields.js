// A field the program stores on the global `Math` (its own field, in Math's static record) and `~` of an int32
// (the staged row, which proves `-1 - x` never overflows), as V8's base.js and richards use them.
var HELD = 4;
var NOT_HELD = ~HELD;
Math.seed = 7;
const n = +process.argv[process.argv.length - 1];
var s = 0;
for (var i = 0; i < n; i = (i + 1) | 0) { Math.seed = (Math.seed * 3 + 1) & 1023; s = (s + (~i & NOT_HELD) + Math.seed) | 0; }
console.log("math_fields", s, NOT_HELD);
