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
