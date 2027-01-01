(function () {
var o = {valueOf: function () { return 7; }, toString: function () { return "s"; }};
console.log(o + 1, "x" + o, o * 2, o - 1, -o, +o, o < 8, o > "6", o == 7, o == "s", [o] + "", String(o), o | 0, o >>> 1, [1, [2, 3]] + "", {} + "", o / 2, o % 4, o ** 2, Math.max(o, 3));
class V { constructor(x) { this.x = x; } toString() { return `V(${this.x})`; } }
var v = new V(3); console.log("" + v, v + v, `${v}`, [v, v].join("-"), v == "V(3)", v < new V(4));
var e = new TypeError("bad"); console.log("" + e, e + "!");
try { ({toString() { return {}; }, valueOf() { return {}; }}) + 1; } catch (x) { console.log(x instanceof TypeError, x.message); }
function side() { var n = 0, q = {valueOf() { n++; return n; }}; var s = 0; for (var i = 0; i < 3000; i++) s += q; return [s, n]; }
console.log(side().join());
var t = {}; t[v] = 5; console.log(t["V(3)"], "V(3)" in t, v in t);
})();
(function () {
var s=0; outer: for (const [i,row] of [[0,[1,2]],[1,[3,4]]]) { for (const v of row) { if (v===2) continue outer; s+=v; } } console.log(s);
const fns={ a(){return 1}, b:()=>2, ["c"]: function(){return 3} }; for (const k in fns) console.log(k, fns[k]());
function opt({x=1,y:{z=2}={}}={}) { return x+z; } console.log(opt(), opt({x:5}), opt({y:{z:9}}));
class P { constructor(x,y){ this.x=x; this.y=y; } add(o){ return new P(this.x+o.x,this.y+o.y); } toString(){ return `(${this.x},${this.y})`; } } console.log(new P(1,2).add(new P(3,4)).toString(), ""+new P(5,6), `${new P(7,8)}`);
class S extends P { constructor(...a){ super(...a); } toString(){ return "S"+super.toString(); } } console.log(String(new S(1,2)));
class V extends P { toString(){ return "V"+super.toString(); } } console.log(String(new V(3,4)));
var r=(()=>{ let t=0; for (let i=0,n=4;i<n;i++) t+=i; return t; })(); console.log(r);
let cnt=0; const inc=()=>++cnt; inc(); inc(); console.log(cnt);
var q=[1,2,3,4].slice(1); q[0]=q[1]+q[2]; console.log(q.join());
if (true) { function inBlock(){ return 5; } console.log(inBlock()); }
const big={ m:{ n:[1,{o:2}] } }; const {m:{n:[,{o}]}}=big; console.log(o);
do { var w=1; } while(false); console.log(w, typeof inc, typeof P);
console.log(((a,b)=>a*b)(3,4), (a=>({a}))(5).a, (function(a,b=2){return arguments.length+b})(1));
function gen(n){ const out=[]; for (let i=0;i<n;i++){ const j=i*2; out.push(()=>j+i); } return out; } for (const f of gen(3)) console.log(f());
var x1=1; { let x1=2; { let x1=3; console.log(x1);} console.log(x1);} console.log(x1);
try { (()=>{ throw new TypeError("bad"); })(); } catch { console.log("caught"); } finally { console.log("fin"); }
})();
