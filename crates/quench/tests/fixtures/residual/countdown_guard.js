// Loops that count down: one guard at the entry covers each access, as for loops that count up.
function sumDown(a, n) {
  var s = 0;
  for (var i = n - 1; i >= 0; --i) s += a[i];
  return s;
}
function shiftUp(a, r, t, ds) {
  for (var i = t - 1; i > -1; i--) r[i + ds] = a[i] * 2;
  return r;
}
var a = [];
for (var i = 0; i < 100; i++) a.push(i * 3);
var r = [];
for (var i = 0; i < 110; i++) r.push(0);
shiftUp(a, r, 100, 10);
// The last call reads past the array: its guard fails, and the checked loop reads the hole as undefined.
console.log(sumDown(a, 100), sumDown(a, 50), r[10] + r[109], sumDown(a, 101));
