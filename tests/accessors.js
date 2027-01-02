(function () {
class A{ constructor(){this.v=1} get x(){return this.v} set x(n){this.v=n*2} static get s(){return 'S'} } const a=new A(); console.log(a.x); a.x=5; console.log(a.x,a.v,A.s); a.x+=1; a.x++; console.log(a.x,Object.keys(a).join())
})();
(function () {
const o={_n:1,get n(){return this._n},set n(v){this._n=v+1},m(){return 2}}; o.n=3; console.log(o.n,o._n,Object.keys(o).join()); for(const k in o)console.log(k)
})();
(function () {
class A{ get x(){return 'A'+this.q} } class B extends A{ constructor(){super();this.q=7} get x(){return 'B'+super.x} } console.log(new B().x,new A().x)
})();
(function () {
class A{ get x(){return 1} } const a=new A(); a.x=3; console.log(a.x); (function(){'use strict'; try{ a.x=4 }catch(e){ console.log(e instanceof TypeError) }})()
})();
(function () {
const o={}; Object.defineProperty(o,'y',{get(){return 42},configurable:true}); console.log(o.y,Object.keys(o).length,'y' in o,o.hasOwnProperty('y')); const k='y'; console.log(o[k]); delete o.y; console.log(o.y)
})();
(function () {
const o={}; Object.defineProperty(o,'z',{value:3}); o.z=4; console.log(o.z,Object.keys(o).length); const d=Object.getOwnPropertyDescriptor(o,'z'); console.log(d.value,d.writable,d.enumerable,d.configurable)
})();
(function () {
const o={}; for(const n of ['a','b'])Object.defineProperty(o,n,{enumerable:true,get:()=>n+'!'}); console.log(o.a,o.b,Object.values(o).join(),{...o}.a,Object.assign({},o).b); const {a,b}=o; console.log(a,b)
})();
(function () {
const o={get f(){return function(){return this===o}}}; console.log(o.f()); const p=Object.create(o); console.log(p.f()); let q=null; console.log(q?.f,o?.f!==undefined)
})();
(function () {
const d=Object.getOwnPropertyDescriptor({get x(){return 1}},'x'); console.log(typeof d.get,d.set,d.enumerable,d.configurable); const e=Object.getOwnPropertyDescriptor({x:1},'x'); console.log(e.value,e.writable,e.enumerable); console.log(Object.getOwnPropertyDescriptor({},'x'))
})();
(function () {
class C{ #p=1; get #q(){return this.#p} set #q(v){this.#p=v} t(){ this.#q=9; return this.#q } } console.log(new C().t())
})();
(function () {
class V{ constructor(x){this._x=x} get x(){return this._x} } let s=0; for(let i=0;i<20000;i++){ const v=new V(i); s+=v.x } console.log(s)
})();
(function () {
class V{ constructor(x){this._x=x} get x(){return this._x} set x(v){this._x=v} } const v=new V(0); for(let i=0;i<20000;i++){ v.x=v.x+i } console.log(v.x)
})();
(function () {
const o={get [1+1](){return 'two'},get 'a b'(){return 'ab'},get default(){return 'd'}}; console.log(o[2],o['a b'],o.default)
})();
(function () {
const o={}; o.__defineGetter__('w',()=>5); console.log(o.w); Object.defineProperties(o,{a:{value:1,enumerable:true},b:{get(){return 2}}}); console.log(o.a,o.b,Object.keys(o).join()); const c=Object.create({},{k:{value:8}}); console.log(c.k)
})();
(function () {
var exports={}; Object.defineProperty(exports,"__esModule",{value:true}); exports.x=1; console.log(exports.__esModule,exports.x); for(const k in exports)console.log(k)
})();
(function () {
const o={get(k){return k},set(k,v){return v}}; console.log(o.get(1),o.set(1,2)); const get=4,set=5; console.log({get,set}.get,get+set)
})();
(function () {
class A{ get a(){return 1} get b(){return this.a+1} get c(){return this.b+this.a} } console.log(new A().c,`${new A().b}`,[new A().a,new A().b].join(),typeof new A().a,!new A().a,new A().a===1,new A().b>1?'y':'n')
})();
(function () {
  const get = Object.getOwnPropertyDescriptor;
  const a = get("foo", "0"), b = get("foo", "length");
  console.log(a.value, a.writable, a.enumerable, a.configurable);
  console.log(b.value, b.writable, b.enumerable, b.configurable);
  console.log(get("", 0), get("foo", "01"), get("foo", 3), get("foo", -1));
  console.log(get(false, "x"), get(1, "toString"));
  const d = Object.getOwnPropertyDescriptors("é🙂");
  console.log(d.length.value, d[0].value, d[1].value === "\ud83d", d[2].value === "\ude42", d[3]);
  console.log(Object.keys("é🙂").join());
})();
