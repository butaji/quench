(function () {
var fs=[]; for (let i=0;i<3;i++) fs.push(()=>i); console.log(fs[0](),fs[1](),fs[2]());
(function(){ var fs=[]; for (let i=0;i<3;i++){ fs.push(()=>i++); } console.log(fs[0](),fs[0](),fs[1](),fs[2]()); })();
a: for (var i=0;i<3;i++) { for (var j=0;j<3;j++) { if (j==1) continue a; if (i==2) break a; console.log(i,j);} }
b: { console.log("in"); if (i) break b; console.log("no"); }
for (const c of "abc") console.log(c); for (var x of [1,2,3]) { if (x==2) continue; console.log(x); if (x==3) break; }
for (const k in {p:1,q:2}) console.log(k); var o={}; for (o.z in {m:1}); console.log(o.z);
function f(){ for (let i=0;i<5;i++) { try { if (i==1) continue; if (i==3) break; console.log("t",i); } finally { console.log("f",i); } } return "end"; } console.log(f());
function g(){ for (const x of [1,2,3]) { try { if (x==2) return x; } catch(e) {} } } console.log(g());
function h(){ const q=()=>later; const later=5; return q(); } console.log(h());
function e(){ { const q=()=>L2; let L2=1; L2++; return q(); } } console.log(e());
var it={[Symbol.iterator](){ let n=0; return {next(){ return n<3?{value:n++,done:false}:{done:true,value:undefined}; }, return(){console.log("closed"); return {};}}; }};
for (const v of it) console.log(v); for (const v of it) { if (v==1) break; } console.log([...it].join());
switch(3){ case 1: console.log(1); case 3: console.log(3); case 4: console.log(4); break; default: console.log("d"); }
})();
// Names come in the order in which they were written, wherever the fields lie.
(function () {
  function walk(o) { var s = ""; for (var k in o) s += k + " "; console.log(s); }
  function F() { this.q = 1; this.b = 2; }
  F.prototype.z = 1; F.prototype.a = function () { return this.b; };
  var o = {}; o.x = 1; o.m = function () {}; o.a = 1;
  walk(o); walk(new F); walk({ z: 1, y: 2, ...new F }); console.log(new F().a());
  class A { m() {} } class B extends A { constructor() { super(); this.x = 1; } y() {} }
  walk(new B);
})();
(function () {
  function walk(o) { var s = ""; for (var k in o) s += k + " "; console.log(s); }
  walk({ one: 1, two: 2, three: 3 }); walk({ three: 1 }); walk({ two: 1, one: 2 }); walk({ three: 1, four: 2, one: 3, two: 4 });
})();
