// An uncaught error ends the run: its name and message on standard error, status 1.
function limit(value, bound) {
  if (value > bound) throw new TypeError("value " + value + " over " + bound);
  return value;
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i = (i + 1) | 0) total = (total + limit(i, 5)) | 0;
console.log("unreached", total);
