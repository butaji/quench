// forms: Specialized
var out = [];
function say() { out.push(Array.prototype.join.call(arguments, ' ')); }

(0, eval)("var Base = class Base { constructor(x) { this.x = x; this.nt = new.target.name; } area() { return this.x * 2; } static of(x) { return new this(x); } };");
(0, eval)("var Mid = class Mid extends Base { constructor(x, y) { super(x); this.y = y; } sum() { return this.x + this.y; } };");
(0, eval)("function RetObj(a) { this.a = a; return { replaced: a * 2 }; } function RetPrim(a) { this.a = a; return 5; } function Throws(a) { if (a > 2) throw new Error('bad' + a); this.a = a; }");
var Leaf = new Function("Mid", "return class Leaf extends Mid { constructor() { super(1, 2); this.z = this.sum(); } };")(Mid);

var total = 0;
for (var i = 0; i < 40; i++) {
  var b = new Base(i), m = new Mid(i, 1), l = new Leaf();
  total += b.area() + m.sum() + l.z + (Base.of(i) instanceof Base ? 1 : 0);
}
say('classes', total, new Leaf().nt, new Mid(1, 2).nt, Reflect.construct(Base, [3], Mid).nt);

var r = [];
for (var i = 0; i < 5; i++) {
  var o = new RetObj(i), p = new RetPrim(i);
  r.push(o.replaced + ':' + o.a + ':' + p.a + ':' + (p instanceof RetPrim));
  try { new Throws(i); r.push('ok'); } catch (e) { r.push(e.message); }
}
say('returns', r.join(' '));

class Local extends Base { constructor() { super(7); this.local = true; } }
var n = 0;
for (var i = 0; i < 20; i++) { var q = new Local(); n += q.x + (q.local ? 1 : 0); }
say('local-derived', n, new Local().nt);
out.forEach(function (line) { print(line); });
// expect: classes 2540 Leaf Mid Mid
// expect: returns 0:undefined:0:true ok 2:undefined:1:true ok 4:undefined:2:true ok 6:undefined:3:true bad3 8:undefined:4:true bad4
// expect: local-derived 160 Local
