console.log("begin");
function Pair(a,b){this.a=a;this.b=b;}
Pair.prototype.f = function(x){return this.a + this.b + x;};
function f(C, n){
  const x = new C(n,4);
  return x.f(1);
}
console.log(f(Pair,1));
function Counter(n){ this.n = n; }
Counter.prototype.f = function(k) { this.n += k; return this.n; };
console.log(f(Counter,1),f(Pair,2));
function test(a,b,c,d,e,f) {this.s=a+b+c+d+e+f;}
const z=new test(1,2,3,4,5,6);
console.log(z.s);
let r=0;
for(let i=0;i<5000;++i) r+=Math.floor(Math.sqrt(i));
console.log(r);
function Vector(x,y) {this.x=x;this.y=y;}
Vector.prototype.sum = function () {return this.x + this.y;};
function run(n) {
  let total=0;
  for(let i=0; i<n; i++) {
    let p = new Vector(i,1);
    total += p.sum();
  }
  return total;
}
console.log(run(15000));
Vector.prototype.sum = function () {return this.x - this.y;};
console.log(run(5000));
let p=new Vector(5,2);
Vector.prototype = {sum:function(){return -1;}};
let q=new Vector(1,2);
console.log(p.sum(),q.sum());
function Point(x,y) {
  this.x = x;
  this.y = y;
}
Point.prototype.sum = function() { return this.x + this.y; };
Point.count = 2;
let a = new Point(3,4), b = new Point(10,5);
console.log(a.sum(), b.sum(), Point.count);
a.x++;
console.log(a.sum(), b.x);
function override() { this.x = 1; return {x:3}; }
const c = new override();
console.log(c.x);
function factory(n) { return function(k) { this.value = k + n; }; }
const F = factory(2), t = new F(8);
console.log(t.value);
let early = later;
var delta = 7;
console.log(early(4));
function later(n) { return delta + n; }
let sparse = new Array(5);
sparse[2] = 42;
console.log(sparse.length, sparse[2], sparse.push(3));
let dense = Array(5,6);
console.log(dense.length,dense[0],dense[1],String(6));
try { new Array(-1); } catch { console.log("bad length"); }
// A prototype can itself inherit. Lua hook names are ordinary JS properties.
function Parent() {}
Parent.prototype.__index = {value: 11};
Parent.prototype.__newindex = {};
Parent.prototype.read = function() { return this.x; };
function Child(x) { this.x = x; }
Child.prototype = new Parent();
const child = new Child(7);
console.log(child.read(), child.__index.value);
Parent.prototype.read = function() { return this.x + 1; };
console.log(child.read(), child.x);
Object.prototype.derive=function(base){
 function Surrogate(){}
 Surrogate.prototype=base.prototype;
 this.prototype=new Surrogate();
 this.parent=base;
};
function Box(v){this.x=v;}
Box.prototype.get=function(){return this.x;};
function Derived(x,y){Derived.parent.call(this,x);this.y=y;}
Derived.derive(Box);
const item=new Derived(17,5);
console.log(item.get(),item.y,Box.prototype.get.call(item));
const l=[1,2,3];
console.log(l.pop(),l.length,l.pop(),l.length);
function choose(n) {
  let v=0;
  switch(n) {
    case 1: v+=1;
    case ++v: v+=10; break;
    case 3: return 33;
    default: v+=100;
  }
  return v;
}
console.log(choose(1),choose(2),choose(3));
function Holder() {}
Holder.x = 4;
Holder.bump = function() { this.x += 1; return this.x; };
const plain = {x:10, bump:Holder.bump};
function step(obj, key) { return obj[key](); }
for (let i=0;i<2000;i++) {
  step(plain,"bump");
  step(Holder,"bump");
}
console.log(plain.x, Holder.x, Holder["bump"]());
Holder[1] = 7;
console.log(Holder[1], Holder.prototype === Holder["prototype"]);
const a1=Array(2,3), a2=Array(4,5);
console.log(a1===a2,a1[0],a2[0]);
function ParentKeys() {}
ParentKeys.prototype.shared=20;
ParentKeys.prototype.base=7;
const obj = new ParentKeys();
obj.shared = 3;
obj.extra = 2;
function totalKeys(src) {
  let n=0;
  for (var k in src) { if(typeof src[k]==="number") n+=src[k]; k="other"; }
  return n;
}
console.log(totalKeys(obj), "shared" in obj, "base" in obj, "missing" in obj);
let keyed={"x":10,"y":2};
keyed.x /= keyed.y;
keyed.y *= 3;
console.log(totalKeys(keyed), Math.pow(2,5), new Derived(1,2).get());
function sumArgs(a,b){return this.start+a+b;}
function pass(first){return sumArgs.apply({start:first},arguments);}
const segs="a::b::".split("::");
console.log(segs.length,segs[0],segs[1],segs[2]==="",pass(3,7));
console.log("ab".split("").length, "xx".split("x",1).length, sumArgs.apply({start:10},[1,2]));
function count(a) {return arguments.length;}
console.log(count(),count(1,2,3));
function configure(options) { this.options = options; return this; }
function forward() { return configure.apply(this, arguments); }
console.log(new forward({width:17}).options.width);
// Facts of objects made while the program runs: elements read before the array grows, a prototype behind a new object, methods kept on functions.
function Shape(n) { this.n = n; }
Shape.prototype.sides = 7;
function sides() { const s = new Shape(1); return s.sides; }
const row = [3, 4, 10];
let all = "";
for (let i = 0; i < row.length; i++) all += row[i] + " ";
row.push(12);
console.log(all, row.length, sides(), 123456789 * 987654321, -3 * 0, 5 * 7);
function Told(v) { console.log("told", v); }
function Teller() {}
Teller.told = Told;
Teller.told(4);
Teller.made = 2;
console.log(Teller.made);
function Queue() { this.items = new Array(); }
Queue.prototype.add = function(x) { this.items.push(x); };
Queue.prototype.take = function() { return this.items.pop(); };
const queue = new Queue();
queue.add(new Shape(6));
queue.add(8);
console.log(queue.take(), queue.take().n, queue.take(), queue.items.length);
// Numbers as text: the fewest digits that read back as the same number.
console.log(1e20,1e21,1.5e300,123456789012345680000,1/3,1e-6,1.5e-7,0.000123,9007199254740993,-1e20,4.35,1e100,123e-20);
console.log(5e-324,1.7976931348623157e308,0.1+0.2,-0.5,100,1e15,123456789*1000,0.1,2/3*100,-1/3,"" + (0*-1),1e-7*10,1.005,5e-10,4.9e-320,140737488355327+1, 9007199254740991+2, 4611686018427387904*2);
var x=1; for (var i=0;i<60;i++) x=x*2; console.log(x,x+1,-x-1,x-x, 140737488355327*2);
// f.call(this, ..) with a function, with something else under that name, with no arguments and with many.
function called() {
function A(x,y){this.x=x;this.y=y;}
A.prototype.sum=function(a,b,c,d,e){return this.x+this.y+a+(b||0)+(c||0)+(d||0)+(e||0);};
function B(x,y,z){A.call(this,x,y);this.z=z;}
B.prototype=new A(0,0);
B.prototype.sum=function(a){return A.prototype.sum.call(this,a)+this.z;};
var b=new B(1,2,3);
console.log(b.sum(10), A.prototype.sum.call(b,1,2,3,4,5), b.sum.call(b,5));
var o={call:function(a){return "own "+a;}};
console.log(o.call(7));
console.log((function(a,b,c,d,e,g,h){return a+b+c+d+e+g+h;}).call(null,1,2,3,4,5,6,7));
console.log(Array.prototype.push.call([1,2],3));
function g(){return arguments.length;}
console.log(g.call(null,1,2,3), g.call());
try { var q={}; q.call(1);} catch(e){console.log("caught");}
}
called();
// What a function was given: read, given on, written, kept.
function given() {
function n(){return arguments.length;}
console.log(n(),n(1),n(1,2,3,4,5,6,7,8));
function s(){var t=0;for(var i=0;i<arguments.length;i++)t+=arguments[i];return t;}
console.log(s(),s(1,2,3),s(1,2,3,4,5,6,7,8,9));
function p(a,b){return a+":"+b+":"+arguments[2]+":"+arguments[9];}
console.log(p(1),p(1,2,3));
function w(){arguments[0]=7;return arguments[0]+arguments.length;}
console.log(w(1,2));
function o(){return arguments;}
console.log(o(4,5)[1],o(4,5).length);
var K={create:function(){return function(){this.init.apply(this,arguments);};}};
var P=K.create();P.prototype={init:function(x,y){this.x=x;this.y=y;},sum:function(){return this.x+this.y;}};
var Q=K.create();Q.prototype={init:function(x){this.q=x;},sum:function(){return this.q;}};
console.log(new P(1,2).sum(),new Q(5).sum());
function g(){return s.apply(null,arguments);}
console.log(g(1,2,3),g(),g(1,2,3,4,5,6,7,8));
function h(a){return p.apply(this,a);}
console.log(h([1,2,3]));
function k(){var a=arguments;return a[0]+a.length;}
console.log(k(3,4));
function m(){return (function(){return arguments.length;})(1,2,3)+arguments.length;}
console.log(m(1));
var ob={apply:function(a,b){return b.length;}};
function z(){return ob.apply(1,arguments);}
console.log(z(1,2,3,4));
function own(){return (typeof arguments)+arguments[1];}
console.log(own(1,2));
}
given();
// Functions stand there from the start of their block, and see what is declared behind them.
function hoisted() {
console.log(top(1), typeof none);
function top(a){return a+1;}
function f(){return K;}
const K=3; let M=4, N=5;
console.log(f(), M+N);
function o(){ function i(){return L+R;} let L=4, R=2; return i(); }
console.log(o());
function out(n){ return inn(3); function inn(a){return a*n;} }
console.log(out(5));
function rec(n){ return even(n)+":"+odd(n); function even(k){return k==0?true:odd(k-1);} function odd(k){return k==0?false:even(k-1);} }
console.log(rec(7));
function q(x){ if(x){ function b(){return "b"+x;} return b(); } return 0; var never=1; }
console.log(q(1), q(0));
function z(){return 1;}
function sh(){ function z(){return 2;} return z(); }
console.log(sh(), z());
function tr(){ try { var v=5; } catch(e) {} return v; }
console.log(tr());
try { var tv=6; } catch(e) {}
console.log(tv);
var fe = 1, ff = function ff2(){ return fe; };
console.log(ff());
function ar(){ function k(){return arguments.length;} return k(1,2)+arguments.length; }
console.log(ar(1));
var fa=function fac(n){return n<2?1:n*fac(n-1);};
console.log(fa(5));
function nn(){ var a=[1,function g(k){ return k?g(k-1)+1:0; },3]; return a[1](4)+a[2]; }
console.log(nn());
}
hoisted();

function above(a){return a+LATE;}
const LATE=3; let M1=4, N1=5;
console.log(above(1), M1+N1);
try { var tried=6; } catch(e) {}
console.log(tried);
