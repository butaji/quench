// A number or any other key is written to one of many kinds of objects: where it goes, who finds it, and that a collection keeps it.
function K0(a, b) { this.a0 = a; this.b = b; }
K0.prototype.who = function () { return 'K0'; };
function K1(a, b) { this.a1 = a; this.b = b; }
K1.prototype.who = function () { return 'K1'; };
function K2(a, b) { this.a2 = a; this.b = b; }
K2.prototype.who = function () { return 'K2'; };
function K3(a, b) { this.a3 = a; this.b = b; }
K3.prototype.who = function () { return 'K3'; };
function K4(a, b) { this.a4 = a; this.b = b; }
K4.prototype.who = function () { return 'K4'; };
function K5(a, b) { this.a5 = a; this.b = b; }
K5.prototype.who = function () { return 'K5'; };
function K6(a, b) { this.a6 = a; this.b = b; }
K6.prototype.who = function () { return 'K6'; };
function K7(a, b) { this.a0 = a; this.b = b; }
K7.prototype.who = function () { return 'K7'; };
function K8(a, b) { this.a1 = a; this.b = b; }
K8.prototype.who = function () { return 'K8'; };
function K9(a, b) { this.a2 = a; this.b = b; }
K9.prototype.who = function () { return 'K9'; };
function K10(a, b) { this.a3 = a; this.b = b; }
K10.prototype.who = function () { return 'K10'; };
function K11(a, b) { this.a4 = a; this.b = b; }
K11.prototype.who = function () { return 'K11'; };
function K12(a, b) { this.a5 = a; this.b = b; }
K12.prototype.who = function () { return 'K12'; };
function K13(a, b) { this.a6 = a; this.b = b; }
K13.prototype.who = function () { return 'K13'; };
function K14(a, b) { this.a0 = a; this.b = b; }
K14.prototype.who = function () { return 'K14'; };
function K15(a, b) { this.a1 = a; this.b = b; }
K15.prototype.who = function () { return 'K15'; };
function K16(a, b) { this.a2 = a; this.b = b; }
K16.prototype.who = function () { return 'K16'; };
function K17(a, b) { this.a3 = a; this.b = b; }
K17.prototype.who = function () { return 'K17'; };
function K18(a, b) { this.a4 = a; this.b = b; }
K18.prototype.who = function () { return 'K18'; };
function K19(a, b) { this.a5 = a; this.b = b; }
K19.prototype.who = function () { return 'K19'; };
function K20(a, b) { this.a6 = a; this.b = b; }
K20.prototype.who = function () { return 'K20'; };
function K21(a, b) { this.a0 = a; this.b = b; }
K21.prototype.who = function () { return 'K21'; };
function K22(a, b) { this.a1 = a; this.b = b; }
K22.prototype.who = function () { return 'K22'; };
function K23(a, b) { this.a2 = a; this.b = b; }
K23.prototype.who = function () { return 'K23'; };
function Pair(car, cdr) { this.car = car; this.cdr = cdr; }
Pair.prototype.sum = function () { let n = 0, p = this; while (p instanceof Pair) { n += p.car; p = p.cdr; } return n; };
const all = [new K0(0, null), new K1(1, null), new K2(2, null), new K3(3, null), new K4(4, null), new K5(5, null), new K6(6, null), new K7(7, null), new K8(8, null), new K9(9, null), new K10(10, null), new K11(11, null), new K12(12, null), new K13(13, null), new K14(14, null), new K15(15, null), new K16(16, null), new K17(17, null), new K18(18, null), new K19(19, null), new K20(20, null), new K21(21, null), new K22(22, null), new K23(23, null)];
function pick(i) { return i < 24 ? all[i] : new Pair(i, null); }
function put(o, k, v) { o[k] = v; }
function get(o, k) { return o[k]; }
function churn(n) { let keep = null; for (let i = 0; i < n; i++) { keep = new Pair(i, i % 50 ? keep : null); } return keep.sum(); }
const p = new Pair(1, 2), q = pick(3);
for (let i = 0; i < 30; i++) { const o = i === 29 ? p : i === 28 ? q : pick(i); put(o, 1, 'one'); put(o, 'zz', i); put(o, 3, 'three'); }
console.log(JSON.stringify(p), Object.keys(q).join(), JSON.stringify(Object.entries(p)), JSON.stringify({ ...q }));
console.log(delete p[1], get(p, 1), 1 in p, get(p, 3), delete p.zz, 'zz' in p, delete p.car, JSON.stringify(p), p.car);
churn(200000);
console.log(JSON.stringify(p), p.cdr, get(p, 3));
const m = new Map([[p, 'p'], [q, 'q']]), w = new WeakMap([[p, 1]]); churn(200000);
console.log(m.get(p), m.get(q), w.get(p), p.length, q.length);
put(p, 'length', 7); put(p, 9, 'nine'); console.log(p.length, get(p, 'length'), Array.prototype.join.call(p, '-'));
const t = {}; put(t, p, 'by text'); console.log(get(t, '[object Object]'), get(t, q));
