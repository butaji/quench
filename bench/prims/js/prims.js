// The operations the V8 v7 benchmarks spend their time in, each alone: nanoseconds per operation, best of 5 slices.
// quench bench/prims/js/prims.js    node bench/prims/js/prims.js    the C floor is prims.c
var say = typeof print === "function" ? print : console.log;
function P(v, next) { this.v = v; this.next = next; this.k = 1; }
P.prototype.get = function () { return this.v; };
P.prototype.add = function (n) { this.v = this.v + n | 0; return this; };
function A(v) { this.v = v; } A.prototype.run = function (x) { return x + 1 | 0; };
function B(v) { this.v = v; } B.prototype.run = function (x) { return x + 2 | 0; };
function C(v) { this.v = v; } C.prototype.run = function (x) { return x + 3 | 0; };
function D(v) { this.v = v; } D.prototype.run = function (x) { return x + 4 | 0; };
function inc(x) { return x + 1 | 0; }
var prims = [
  ["loop", function (n) { var s = 0; for (var i = 0; i < n; i++) s = s + i | 0; return s; }],
  ["bits", function (n) { var s = 1; for (var i = 0; i < n; i++) s = (s << 5 ^ s >> 2) + i | 0; return s; }],
  ["float", function (n) { var x = 0.5; for (var i = 0; i < n; i++) x = x * 0.999 + 0.25; return x; }],
  ["field get", function (n) { var p = new P(1, null), s = 0; for (var i = 0; i < n; i++) s = s + p.v | 0; return s; }],
  ["field set", function (n) { var p = new P(1, null); for (var i = 0; i < n; i++) p.v = i; return p.v; }],
  ["list walk", function (n) { var l = null; for (var j = 0; j < 100; j++) l = new P(j, l); var s = 0, p = l; for (var i = 0; i < n; i++) { p = p.next; if (p == null) p = l; s = s + p.v | 0; } return s; }],
  ["call global", function (n) { var s = 0; for (var i = 0; i < n; i++) s = inc(s); return s; }],
  ["call method", function (n) { var p = new P(1, null), s = 0; for (var i = 0; i < n; i++) s = s + p.get() | 0; return s; }],
  ["call 4 shapes", function (n) { var o = [new A(1), new B(1), new C(1), new D(1)], s = 0; for (var i = 0; i < n; i++) s = o[i & 3].run(s); return s; }],
  ["call closure", function (n) { var c = 0, f = function (k) { c = c + k | 0; }; for (var i = 0; i < n; i++) f(i); return c; }],
  ["new object", function (n) { var p = null; for (var i = 0; i < n; i++) p = new P(i, null); return p.v; }],
  ["array get", function (n) { var a = []; for (var j = 0; j < 256; j++) a[j] = j; var s = 0; for (var i = 0; i < n; i++) s = s + a[i & 255] | 0; return s; }],
  ["array set", function (n) { var a = []; for (var j = 0; j < 256; j++) a[j] = j; for (var i = 0; i < n; i++) a[i & 255] = i; return a[7]; }],
  ["float stencil", function (n) { var a = []; for (var j = 0; j < 258; j++) a[j] = j * 0.5; var l = 0.5; for (var i = 0; i < n; i++) { var k = i & 255; l = a[k] = (l + a[k + 1]) * 0.25; } return l; }],
];
for (var q = 0; q < prims.length; q++) {
  // A slice counts only when it lasts 25 ms; a loop that gets compiled on the way needs longer ones.
  var f = prims[q][1], n = 1000, best = Infinity, good = 0;
  while (good < 6) {
    var s = Date.now(); f(n); var t = Date.now() - s;
    if (t < 25) { n *= 2; good = 0; best = Infinity; continue; }
    good++; if (t / n < best) best = t / n;
  }
  say(prims[q][0] + "\t" + (best * 1e6).toFixed(2));
}
