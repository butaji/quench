// Values read from float arrays stay floats through the variables that hold them.
const f32 = new Float32Array(64), f64 = new Float64Array(64), i32 = new Int32Array(64);
for (let i = 0; i < 64; i++) { f32[i] = i % 5 === 0 ? i : i / 3; f64[i] = i % 7 === 0 ? -i : i * 1.5; i32[i] = i; }
f64[9] = NaN; f64[10] = -0; f64[11] = Infinity;
function mixed(n) {
  var a, b, c = 0, keep = "";
  for (var i = 0; i < n; i++) {
    a = f32[i & 63]; b = f64[(i + 1) & 63];
    c = a * b + a - b;
    if (c !== c) { c = 1; }
    f32[(i + 7) & 63] = c / 1024;
    if (i % 9973 === 0) keep += [a, b, c, 1 / b, a | 0, b >> 1, "x" + a, a === 5, b == 0, typeof a].join() + ";";
  }
  return keep;
}
function asKey(n) {
  const names = ["zero", "one", "two", "three", "four", "five"], got = {};
  var k, s = "";
  for (var i = 0; i < n; i++) { k = f64[14 + (i & 1) * 0] * -1 - 9; got[k] = names[k]; if (i % 9999 === 0) s += k + ":" + names[k] + ","; }
  return s + JSON.stringify(got);
}
function outside(n) {
  var v, miss = 0;
  for (var i = 0; i < n; i++) { v = f32[i & 127]; if (v === undefined) miss++; else v = v * 2; }
  return miss + " " + v;
}
function reused(n) {
  var t = 0, u = 0;
  for (var i = 0; i < n; i++) { t = f64[i & 7]; t += i & 3; u += t; t = i32[i & 63]; u += t & 1; t = i % 100 ? t : "s" + t; if (typeof t === "string") u += t.length; }
  return u + " " + t;
}
function closure(n) {
  var v = f32[5]; const add = x => { v = v + x; return v; };
  for (var i = 0; i < n; i++) { if (add(f64[2]) > 1000) v = 1; }
  return v;
}
const big = 200000;
for (const f of [mixed, asKey, outside, reused, closure]) for (let r = 0; r < 3; r++) console.log(f.name, f(big));
