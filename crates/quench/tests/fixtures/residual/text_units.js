// charCodeAt of a constant text at indices the build does not hold: inside it, and past either end (NaN).
var text = "The quick brown fox";
var n = (process.argv.length & 3) + 3;
var sum = 0;
for (var i = 0; i < n * 4; i++) sum += text.charCodeAt(i % text.length);
var outside = 0;
for (var j = -2; j < n * 6; j++) {
  var unit = text.charCodeAt(j);
  if (unit !== unit) outside++;
  else sum += unit;
}
console.log(sum, outside);
