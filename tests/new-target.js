function F(){return new.target===undefined}
console.log(F(), F.call({constructor:F}), ({f:F}).f(), ({f:F}).f.call([]), F.call({__proto__:null}));
function G(){this.t=new.target===G; this.u=(()=>new.target===G)()} const g=new G; console.log(g.t,g.u); g.G=F; console.log(g.G());
class A{constructor(){this.t=new.target===A}}; class B extends A{constructor(){super();this.b=new.target===B}}; console.log(new A().t,new B().t,new B().b);
class D extends G{}; console.log(new D().t, new D().u);
function H(){new G(); return new.target===H?{h:1}:{h:0}}; console.log(new H().h,H().h);
function K(a=new.target){this.a=a===K}; console.log(new K().a);
const b=(function(x){this.x=x}).bind({},4); const o={b,constructor:b}; console.log(o.b(), new o.b().x);
class E{m(){return new.target} static s(){return new.target}}; console.log(new E().m(),E.s());
const r=Reflect.construct(G,[]); console.log(r.t); (async function(){return new.target})().then(console.log);
function L(){const f=function(){return new.target===undefined}; this.f=f; return this} const l=new L; console.log(l.f());
function M(){ class N{constructor(){this.q=new.target===N}}; this.z=new.target===M; this.n=new N().q}; const m=new M; console.log(m.z,m.n);
// what WebAssembly gives is no constructor, and its length is how many values it takes
{const b=new Uint8Array([0,97,115,109,1,0,0,0,1,7,1,96,2,127,127,1,127,3,2,1,0,7,5,1,1,97,0,0,10,9,1,7,0,32,0,32,1,106,11]);
const f=new WebAssembly.Instance(new WebAssembly.Module(b)).exports.a; console.log(f.length,f(2,3),f.prototype); try{new f()}catch(e){console.log(e.name)}}
