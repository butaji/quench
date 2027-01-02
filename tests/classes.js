(function () {
class A { x=1; static s=5; ['c'+1]=8; constructor(a){ this.a=a; } m(){ return this.a+this.x; } static t(){ return this.s; } n(){ return new A(9).a; } }
var a=new A(2); console.log(a.m(), A.s, A.t(), a.c1, a.n(), a instanceof A);
class B extends A { y=this.a*10; constructor(a,b){ super(a); this.b=b; } m(){ return super.m()+this.b; } static t(){ return super.t()+1; } }
var b=new B(3,4); console.log(b.m(), b.y, B.t(), B.s, b instanceof A, b instanceof B, b.constructor===B);
class D extends B { } var d=new D(1,2); console.log(d.m(), d.y); 
const E=class Q { who(){ return Q===E; } }; console.log(new E().who());
class F { #p=3; get(){ return this.#p; } inc(){ this.#p++; return this; } static #z=1; static z(){ return F.#z; } static { F.w=7; } } console.log(new F().inc().get(), F.z(), F.w);
class G extends Error { constructor(m){ super(m); this.name="G"; } } try { throw new G("boo"); } catch(e) { console.log(e.name,e.message,e instanceof G,e instanceof Error); }
function k(){ class L { static make(){ return new L(); } v=()=>this; } return L.make().v() instanceof L; } console.log(k());
})();
class Names {
  static constructor(){return 5;}
  ["constructor"](){return 7;}
  prototype(...values){return values.length;}
}
let names = new Names();
console.log(Names.constructor(), names.constructor(), names.prototype(1,2));
(function () {
  // Classes that take turns at one call: a second, third, fourth and fifth kind come late, then a method changes, then what is no object.
  function A(n) { this.n = n; } A.prototype.go = function (x) { return x + this.n; };
  function B(n) { this.n = n; } B.prototype.go = function (x) { return x - this.n; };
  function C(n) { this.m = 1; this.n = n; } C.prototype.go = function (x) { return x ^ this.n; };
  function D(n) { this.n = n; } D.prototype.go = A.prototype.go;
  class E extends B { go(x) { return super.go(x) + 2; } }
  Number.prototype.go = function (x) { return x + 1; };
  const kinds = [A, B, C, D, E], all = [];
  const turn = (list, x) => { for (let i = 0; i < list.length; i++) x = list[i].go(x) | 0; return x; };
  let x = 1;
  for (const K of kinds) {
    for (let i = 0; i < 20; i++) all.push(new K(i), new A(i + 1));
    for (let r = 0; r < 400; r++) x = turn(all, x);
  }
  const before = x;
  B.prototype.go = function (x) { return x + 100; };
  for (let r = 0; r < 200; r++) x = turn(all, x);
  const changed = x;
  all.push(7, { go: x => x * 3 });
  for (let r = 0; r < 200; r++) x = turn(all, x);
  let why = '';
  all.push(null);
  try { turn(all, x); } catch (e) { why = e.constructor.name; }
  delete Number.prototype.go;
  console.log(before, changed, x, why);
})();
// Global functions and classes that are called often, then replaced, also from inside a call.
function shown(x) { return x + 1; }
function Point(x) { this.x = x; }
Point.prototype.twice = function () { return new Point(shown(this.x) * 2 % 1000); };
function steps(n) { let p = new Point(1); for (let i = 0; i < n; i++) p = p.twice(); return p.x; }
const turns = [steps(3000), steps(3001)];
shown = function (x) { return x + 3; };
turns.push(steps(3000));
Point = function (x) { this.y = 0; this.x = x + 1; };
Point.prototype.twice = function () { if (this.x === 77) shown = x => x; return new Point(shown(this.x) * 3 % 1000); };
turns.push(steps(3000), steps(4001));
console.log(turns.join());
