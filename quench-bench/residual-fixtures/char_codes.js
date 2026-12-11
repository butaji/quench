// `text.charCodeAt(index)` of a text and an index the program states: the code unit, a constant of the build.
const n = +process.argv[process.argv.length - 1];
const zero = "0".charCodeAt(0), lower = "a".charCodeAt(0), upper = "A".charCodeAt(), sigma = "Σx".charCodeAt(1);
var digits = 0;
for (let i = 0; i < n; i = (i + 1) | 0) digits = (digits + zero) | 0;
console.log("char_codes", zero, lower, upper, sigma, "Σ".charCodeAt(0), digits);
