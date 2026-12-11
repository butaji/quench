// A name no binding of the realm holds: `typeof` of it is "undefined", and a read of it raises the ReferenceError
// "<name> is not defined", which a handler catches; a check that never fails leaves it unread.
function check(value, n) {
  if (value != n) report("check failed");
  return value;
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) total += check(i, i);
var kind = typeof window;
var caught = 0;
try {
  check(n, 0);
} catch (error) {
  caught = 1;
}
console.log(total, kind, caught);
