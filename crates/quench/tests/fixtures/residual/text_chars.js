// charAt of a constant text at indices the build does not hold: digits joined into text, and "" past either end.
var digits = "0123456789abcdefghijklmnopqrstuvwxyz";
var n = (process.argv.length & 3) + 5;
var hex = "";
for (var i = 0; i < n * 5; i++) hex += digits.charAt((i * 7) % 16);
var edges = "";
for (var j = -2; j < 3; j++) edges += "[" + digits.charAt(j * 20) + "]";
console.log(hex, edges, digits.charAt(), "[" + digits.charAt(40) + "]");
