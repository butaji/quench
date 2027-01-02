// A field that only ever holds undefined, and a name without a place among plain numbers: both once ended a finished program or its making.
var i, p = {x: 69};
for (i = 0; i < 9; i++) p = {x: undefined, y: i};
console.log('x' in p, 'z' in p, p.x, p.y);
function run(n) { for (i = 0; i < n; i++) q = {x: q.z}; }
var q = {x: 1}; run(3000); console.log(Object.keys(q).length);
for (i = 0; i < 9; i++) ({x: undefined});
function A(x, y) { this.x = x; this.y = y; }
function B(x) { this.x = x; this.n = 0; }
var c = 86, o = new A(7, 76);
function show() { console.log(c, o.x, o.y, o.n); }
function step() { o = new B(i - c); c = o.x; if (i % 375 === 0) show(); }
step(); show();
// Whole numbers of either sign divided downward and towards zero.
var down = 0, zero = 0;
for (i = -65535; i < 65536; i += 7) { down = (down * 31 + Math.floor((i | 0) / 3) * 5 + Math.floor((i | 0) / 641)) | 0; zero = (zero * 31 + ((i / 3) | 0) + ((i / 1000) | 0) + i % 7) | 0; }
console.log(down, zero);
