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
// The library, operators and lengths of arrays.
function library(){
console.log("abc".length, "abc"[1], "abc".charAt(2), "abc".charCodeAt(1), "abc".charCodeAt(9), "hello".substring(3,1), "hello".substring(2), "hello".slice(-3), "hello".slice(1,-1), "hello".substr(1,3));
console.log("a-b-c".split("-").join("+"), "abcabc".indexOf("c"), "abcabc".indexOf("c",3), "abcabc".lastIndexOf("b"), "abc".indexOf("z"), "aBc".toUpperCase(), "aBc".toLowerCase(), "x".concat("y",1));
console.log(String.fromCharCode(72,105), parseInt("42px"), parseInt("0xff"), parseInt("ff",16), parseInt("-12"), parseInt("z"), parseFloat("3.25abc"), parseFloat("1e3"), isNaN("x"), isNaN(1), isFinite(1/0));
console.log((255).toString(16), (-255).toString(2), (0.5).toString(2), (10).toString(), "s".toString());
var a=[5,1,4,2,3];
console.log(a.sort().join(), a.reverse().join(), a.slice(1,3).join(), a.concat([9,8],7).join(), a.shift(), a.unshift(7,8), a.join(" "));
console.log(a.splice(1,2,"x","y","z").join(), a.join(), a.length, a.indexOf("y"));
console.log([10,9,1].sort().join(), [10,9,1].sort(function(x,y){return x-y;}).join(), [3,undefined,1].join());
function A(){this.p=1;} function B(){} B.prototype=new A(); 
var b=new B, c=new A();
console.log(b instanceof A, b instanceof B, c instanceof B, a instanceof Array, 5 instanceof A);
console.log(b.hasOwnProperty("p"), c.hasOwnProperty("p"), delete c.p, c.p, void 0, c.hasOwnProperty("p"));
var s=0; for(var i=0,j=10;i<j;i++,j--) s+=i*j; console.log(s,i,j);
for(var i=0;;){ if(i>5) break; i+=2; } console.log(i);
for(var x=1;x<100;x*=3); console.log(x);
var m=7; m|=8; m&=14; m^=1; m<<=2; m>>=1; m>>>=1; m%=10; console.log(m, -1>>>28, ~5, 1<<31, 5&3|8, -7%3, 5.5%2);
var o={a:1,b:2}; o.a+=5; o["b"]*=3; console.log(o.a,o.b, "a" in o, "z" in o);
console.log(typeof "a", typeof 1, typeof o, typeof library, typeof undefined, typeof true, true.toString());
console.log(Math.max(1,2), Math.floor(-1.5), Math.PI, Math.abs(-2), (1,2,3), Math.atan2(1,1));
}
library();
function lengths(){
var a=[]; a[3]=1; console.log(a.length); a[a.length]=2; console.log(a.length, a[4], a[2]);
a.length=2; console.log(a.length, a[3], a.join()); a.push(9); console.log(a.length,a.join()); a[1]=5; console.log(a.length);
var o={length:0}; o[5]=1; console.log(o.length); a.length=0; console.log(a.length,a[0]); for(var i=0;i<100;i++) a[i]=i; console.log(a.length,a[99]);
function L(){this.length=0;this.x=[];} L.prototype.add=function(v){this.x[this.length]=v;this.length++;return this.x.length;}; var l=new L(); l.add(1); console.log(l.add(2), l.length);
delete a.zz; !0; typeof a; a.length--; console.log(a.length,a[99],a[98]);
}
lengths();
console.log("\u0041\u00e9\q\x42");
// `continue` in every kind of loop.
function skips(){var s=0,i,k; for(i=0;i<9;i++){if(i%3==0)continue; for(k=0;k<3;k++){if(k==1)continue; s+=i*k;} } i=0; while(i<9){i++; if(i&1)continue; s+=i;} do{i--; if(i>4)continue; s+=1;}while(i>0); for(k in {a:1,b:2,c:3}){if(k=="b"||k=="derive")continue; s+=k;} return s;}
console.log(skips());
var pairs = [new Pair([1,2],new Pair(3,4)),new Pair([5,6],[7,8])];
console.log(pairs[0].a[1],pairs[0].b.a,pairs[1].a[0],pairs[1].b[1]);
// What a prototype holds is remembered where it is read, until it changes; fields may come after the constructor is over, and may hold nothing.
function Hit(k) { this.kind = k; }
Hit.prototype = {seen: false, size: 3, next: null};
function hits(n) {
  var out = "", kept = [];
  for (var i = 0; i < n; i++) {
    var h = new Hit(i);
    if (i == 40) Hit.prototype.size = 4;
    if (i == 60) Hit.prototype.seen = "never";
    if (i % 3 == 0) h.seen = true;
    if (i % 2 == 0) { h.next = kept[0]; h.shape = i; }
    kept[0] = h;
    if (i % 10 < 4) out += h.seen + ":" + h.size + ":" + h.shape + (h.next ? h.next.kind : "-") + " ";
  }
  return out;
}
console.log(hits(80));
function Other(k) { this.size = k; this.kind = 1; }
function sizes(list) { var s = 0; for (var i = 0; i < list.length; i++) { list[i].size = list[i].size + 1; s += list[i].size; } return s; }
var many = [new Hit(1), new Other(7), {size: 2}, {a: 1, size: 5}, {b: 1, c: 2, size: 9}, new Hit(2)];
for (var i = 0; i < 300; i++) sizes(many);
console.log(sizes(many), many[0].size, many[1].size, Hit.prototype.size);
// A running loop leaves its code after the heap has moved away from its first room.
var grown = [], numbers = [], total = 0;
for (var i = 0; i < 900000; i++) grown.push([i, i]);
for (var i = 0; i < 60000; i++) numbers.push(i);
numbers[50000] = 0.5;
for (var i = 0; i < 60000; i++) total = total + numbers[i];
for (var i = 0; i < 60000; i++) { var o = {a: i}; if (i > 50000) o = {b: 1, a: i}; total = total + o.a; }
console.log(total);

// An array made with a size gets a list of its own, which grows with no key of its own to show for it.
(function () {
  function Slots(n) { this.at = new Array(n); }
  Slots.prototype.put = function (i, v) { this.at[i] = v; };
  Slots.prototype.get = function (i) { return this.at[i]; };
  function Item(v, next) { this.v = v; this.next = next; }
  for (var r = 0, t = 0; r < 3000; r++) {
    var s = new Slots(6);
    for (var i = 0; i < 6; i++) s.put(i, new Item(i, null));
    for (var j = 0; j < 60; j++) { var g = s.get(j % 6); g.next = new Item(j, g.v); t += g.next.v; }
  }
  console.log(t);
})();
// Functions stored on a function are read by their place, also when that function gets more of them later.
(function () {
  function F() {}
  F.one = function (x) { return x + 1; };
  F.two = function (x) { return x * 2; };
  function use(f, x) { return f.two(f.one(x)); }
  for (var i = 0, t = 0; i < 400; i++) {
    t += use(F, i);
    if (i === 150) F.three = 3;
    if (i === 200) F.one = function (x) { return x + 10; };
    if (i === 300) F.two = function () { return F.three; };
  }
  console.log(t, F.four);
})();

// Fields that a constructor sets: seen too early, not on every way, in loops, through others.
(function () {
var seen=[];
function A(x){ this.a=x; if(x>2) return; this.b=x+1; }
function B(x){ this.a=x; seen.push(this); this.b=5; if(x==3) throw x; this.c=1; }
function C(x){ if(x) this.k=1; else { this.k=2; this.l=3; } show(this); this.m=4; }
function D(x){ A.call(this,x); this.d=1; }
function E(x){ for(var i=0;i<x;i++){ this.e=i; if(i==1) break; this.f=i; } }
function F(x){ this.init(x); this.g=this.h; this.z=1; }
F.prototype.init=function(x){ if(x) this.h=x; };
function G(x){ var s=this; s.p=x; if(x) s=new A(1); s.q=2; }
function H(x){ this.a=1; if(x>1) return new A(x); this.w=7; }
function show(o){ console.log(o.k,o.l,o.m); }
for(var i=0;i<5;i++){
  var a=new A(i); console.log(a.a,a.b===undefined,a.b);
  try{ new B(i);}catch(e){console.log('t',e);}
  new C(i%2); var d=new D(i); console.log(d.b,d.d);
  var e=new E(i); console.log(e.e,e.f); var f=new F(i); console.log(f.g===undefined,f.h,f.z);
  var g=new G(i); console.log(g.p,g.q); var h=new H(i); console.log(h.a,h.w,h.b);
  var K=i%2?A:E; var k=new K(i); console.log(k.a,k.b,k.e,k.f);
}
for(var j=0;j<seen.length;j++) console.log(seen[j].a,seen[j].b,seen[j].c);
})();
(function () {
// Lists of fractions into which items that are not there are copied.
function edge(x, n, w) { for (var i = 0; i < n; i++) { x[i] = x[i + w]; x[i + n] = -x[i + 1]; } x[0] = 0.5 * (x[1] + x[w]); }
function Field(n) {
  var a = [], b = new Array(n), i;
  this.reset = function () { for (i = 0; i < n; i++) { a[i] = 0; b[i] = 0; } };
  this.step = function (k) { for (i = 1; i < n - 1; i++) b[i] = (a[i - 1] + a[i + 1] + k) * 0.25; var t = a; a = b; b = t; };
  this.copy = function (from, to) { b[to] = a[from]; return b[to]; };
  this.at = function (i) { return a[i]; };
  this.sum = function () { var s = 0; for (i = 0; i < n; i++) s += a[i]; return s; };
  this.show = function () { return a.join(" ") + " | " + b.join(" "); };
}
var f = new Field(6); f.reset(); f.step(1); f.step(3);
console.log(f.show(), f.sum());
console.log(f.copy(2, 1), f.copy(99, 3), f.copy(99, 3) === undefined, typeof f.copy(77, 2), f.show());
f.step(1); console.log(f.show(), f.sum(), f.at(1) + 1, f.at(50) + 1, f.at(50) == null);
var x = []; for (var i = 0; i < 8; i++) x[i] = i; edge(x, 4, 6); console.log(x.join(","), x.length);
edge(x, 5, 9); console.log(x.join(","), x.length, x[2] ? "yes" : "no", x[3] ? "yes" : "no");
var p = { x: 0, y: 1.5 }, q = { x: 2.5, y: 0 }; function take(o, l, i) { o.x = l[i]; o.y = o.x; return o.y; }
console.log(take(p, [1.5, 2], 0), take(q, [1.5, 2], 5), q.x === undefined, take(p, [1.5, 2], 1) === 2, p.x + 1, q.x + 1);
})();
(function () {
// The sign of nought: who hears it and who doesn't.
function inv(x) { return 1 / x; }
function bits(a, b, c) { var m = a * b + c * a; var l = b * c + ((m & 3) << 2) + 1; return (m >> 1) + l; }
function heard(a, b) { var m = a * b; var n = m & 1; return inv(m) + n; }
function summed(a, b, c) { var s = a * b + a * c; return 1 / s; }
function less(a, b) { var s = a * b - 0; return 1 / s; }
function whole(a, b, c) { var s = a * b + (c | 0); return 1 / s; }
function kept(a, b) { var o = { v: a * b }; return 1 / o.v; }
function round(a, b, n) { var m = 0, r = []; for (var i = 0; i < n; i++) { r[i] = 1 / m; m = a * b; r[i] += m & 1; } return r.join(); }
function later(a, b, w) { var m = a * b; if (w) { m = m | 0; } return 1 / m; }
function twice(a, b) { var m = a * b; m = m * 3; return 1 / m; }
function quiet(a, b) { var m = a * b; m = m * 3; return m >> 1; }
function both(a, b) { var m = a * b, k = m + m; return 1 / k; }
function text(a, b) { return "" + (a * b) + ((a * b) | 0); }
function given(a, b) { return a * b; }
function caught(a, b) { var m = a * b; return function () { return 1 / m; }; }
function minus(a, b, c) { var m = (c | 0) - a * b; return 1 / m; }
for (var k = 0; k < 400; k++) {
  var out = [bits(-3, 0, 5), heard(-3, 0), summed(-1, 0, 0), summed(1, 0, 0), less(-1, 0), whole(-1, 0, 0), kept(-2, 0), round(-1, 0, 3), later(-1, 0, 0), later(-1, 0, 1),
    twice(-1, 0), quiet(-1, 0), quiet(-3, 5), both(-1, 0), text(-1, 0), 1 / given(-1, 0), caught(-1, 0)(), minus(-1, 0, 0), minus(1, 0, 0), bits(1 << 30, 1 << 30, 7), bits(.5, 0, -1),
    inv(0 * -1), inv(-1 * 0), inv(0 * 1), inv(1 * 0), inv(4294967296 * -4294967296)];
  if (k % 399 == 0) console.log(out.join(" "));
}
})();
// A field that gets whole numbers and fractions keeps one form, but shows, compares and counts like both.
function Spot(x, y) { this.x = x ? x : 0; this.y = y ? y : 0; }
function moved(a, b) { return new Spot(a.x + b.x, a.y * 0.5); }
function walk(n) { var s = new Spot(3, 4), d = new Spot(1), i, all = []; for (i = 0; i < n; i++) s = moved(s, d); all[s.x] = s.y; return [s.x, s.y, d.y, s.x === n + 3, s.x % 2, s.x & 3, all.length, String(s.x), 1 / d.y]; }
console.log(walk(4).join(" "), walk(1).join(" "));
// Array length updates through direct, extracted, and generic push calls.
(function () {
  var a = [], empty = a.push(), pushed = a.push(7, 8), last = a.pop(), push = a.push;
  var called = push.call(a, 9, 10), o = { length: 0 }, generic = Array.prototype.push.call(o, 4, 5);
  var sized = new Array(3), split = "x".split("");
  console.log(empty, pushed, last, a.length, called, o.length, o[1], generic, sized.length, split.length);
})();
// A single field can hold integer and float forms; preserve signed zero and special values.
function floatForm(v) { var o = {x:0.5}; o.x = v; return 1 / o.x; }
console.log(floatForm(-0), floatForm(0), floatForm(-1/0), floatForm(1/0), floatForm(0/0), floatForm(2));
// A prototype miss falls back before the chained write creates an own field.
(function () {
  function Base() { this.k = 2.5; }
  function Obj() { this.k = 1.5; }
  Obj.prototype = new Base();
  var o = new Obj(), p = {l: 1.5};
  function sum(a, b, x) { a.k = a.k + x * b.l; return a.k; }
  for (var i = 0; i < 300; i++) sum(o, p, 0.5);
  delete o.k;
  console.log(sum(o, p, 0.5), o.k, Obj.prototype.k);
})();
