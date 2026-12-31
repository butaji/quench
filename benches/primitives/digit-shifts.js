// Crypto, `dlShiftTo`, `lShiftTo` and `rShiftTo`: a long number of 28-bit digits in an object, moved by whole digits and by bits.
var BI_DB = 28, BI_DM = 0xfffffff;
function clamp(r) {
  var c = r.s & BI_DM;
  while (r.t > 0 && r.array[r.t - 1] == c) --r.t;
}
function dlShiftTo(self, n, r) {
  var this_array = self.array, r_array = r.array, i;
  for (i = self.t - 1; i >= 0; --i) r_array[i + n] = this_array[i];
  for (i = n - 1; i >= 0; --i) r_array[i] = 0;
  r.t = self.t + n;
  r.s = self.s;
}
function lShiftTo(self, n, r) {
  var this_array = self.array, r_array = r.array;
  var bs = n % BI_DB, cbs = BI_DB - bs, bm = (1 << cbs) - 1;
  var ds = Math.floor(n / BI_DB), c = (self.s << bs) & BI_DM, i;
  for (i = self.t - 1; i >= 0; --i) {
    r_array[i + ds + 1] = (this_array[i] >> cbs) | c;
    c = (this_array[i] & bm) << bs;
  }
  for (i = ds - 1; i >= 0; --i) r_array[i] = 0;
  r_array[ds] = c;
  r.t = self.t + ds + 1;
  r.s = self.s;
  clamp(r);
}
function rShiftTo(self, n, r) {
  var this_array = self.array, r_array = r.array;
  r.s = self.s;
  var ds = Math.floor(n / BI_DB);
  if (ds >= self.t) { r.t = 0; return; }
  var bs = n % BI_DB, cbs = BI_DB - bs, bm = (1 << bs) - 1;
  r_array[0] = this_array[ds] >> bs;
  for (var i = ds + 1; i < self.t; ++i) {
    r_array[i - ds - 1] |= (this_array[i] & bm) << cbs;
    r_array[i - ds] = this_array[i] >> bs;
  }
  if (bs > 0) r_array[self.t - ds - 1] |= (self.s & bm) << cbs;
  r.t = self.t - ds;
  clamp(r);
}
function run(rounds) {
  var a = {array: [], t: 40, s: 0}, b = {array: [], t: 0, s: 0};
  var c = {array: [], t: 0, s: 0}, d = {array: [], t: 0, s: 0}, sum = 0;
  for (var i = 0; i < 40; i++) a.array[i] = (i * 7654321 + 12345) & BI_DM;
  for (var r = 0; r < rounds; r++) {
    dlShiftTo(a, 1, b);
    lShiftTo(b, (r * 7) % 61, c);
    rShiftTo(c, (r * 11) % 61, d);
    for (i = 0; i < d.t; i++) sum = (sum + d.array[i]) & BI_DM;
  }
  return sum;
}
console.log(run(+scriptArgs[1]));
