// Closures sharing their maker's changing locals: a counter per call of make, and the module's own.
var total = 0;
function make(step) {
  var count = 0;
  function bump() { count = (count + step) & 1023; total = (total + 1) & 1023; return count; }
  function read() { return count; }
  bump();
  bump();
  return (read() + bump()) & 4095;
}
const n = +process.argv[process.argv.length - 1];
let sum = 0;
for (let i = 0; i < n; i = (i + 1) | 0) sum = (sum + make(i & 255)) & 65535;
console.log("env", sum, total);
