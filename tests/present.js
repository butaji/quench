{function P(){this.a=void 0;this.b=1} let p=new P; console.log('a' in p, p.hasOwnProperty('a'), Object.keys(p).join(), JSON.stringify(p)); for(let k in p)console.log(k)}
{let o={a:undefined,b:1}; console.log(Object.keys(o).join(),'a' in o,'c' in o, Object.entries(o).length, Object.keys({...o}).join(), Object.keys(Object.assign({},o)).join()); delete o.a; console.log(Object.keys(o).join(),'a' in o,o.hasOwnProperty('a')); o.a=3; console.log(Object.keys(o).join(),o.a)}
{function Q(x){if(x)this.y=1;this.z=2} let u=new Q(1),v=new Q(0); console.log(Object.keys(u).join(),Object.keys(v).join(),'y' in v)}
{class A{x;y=1;constructor(){this.q=undefined,this.r=this.s=void 0}} let a=new A; console.log(Object.keys(a).join(),'x' in a); delete a.x; console.log(Object.keys(a).join(),'x' in a); a.x=5; console.log(a.x,Object.keys(a).sort().join(),a['x'])}
{let d={}; for(let i=0;i<300;i++)d['k'+i]=i%2?undefined:i; for(let i=0;i<300;i+=3)delete d['k'+i]; console.log(Object.keys(d).length, d.k2, 'k3' in d, 'k1' in d, 'k299' in d); for(let i=0;i<300;i+=3)d['k'+i]=i; console.log(Object.keys(d).length,d.k3)}
{let d={}; for(let i=0;i<20000;i++){d['k'+i]=i; delete d['k'+i]} console.log(Object.keys(d).length)}
{function F(){} F.prototype.m=function(){return 1}; let f=new F; console.log(f.m()); delete F.prototype.m; console.log(f.m, 'm' in f); F.prototype.m=function(){return 2}; for(let i=0;i<3;i++)console.log(f.m())}
{let o={x:1}; console.log(JSON.stringify(Object.getOwnPropertyDescriptor({x:undefined},'x')),Object.getOwnPropertyDescriptor(o,'y')); let {x,...r}={x:1,y:undefined}; console.log(Object.keys(r).join())}
{function N(v){this.v=v;this.next=undefined} let n=[]; for(let i=0;i<50;i++)n.push(new N(i)); n[3].extra=1; console.log(Object.keys(n[3]).join(),Object.keys(n[4]).join(),'extra' in n[49],'extra' in new N(1))}
{globalThis.zz=undefined; console.log('zz' in globalThis,'zy' in globalThis); delete globalThis.zz; console.log('zz' in globalThis)}
{let o={a:1,b:2}; for(const k in o){delete o.b; console.log(k)}}
{let {x,...r}={x:1,y:undefined}; console.log(Object.keys(r).join(), Object.getOwnPropertyDescriptor({},'y'))}
{let o={a:undefined,b:1}; console.log('a' in o); delete o.a; o.a=3; for(let k in o)console.log(k)}
{let o={a:undefined,b:1}; console.log('b' in o); delete o.a; o.a=3; console.log(Object.keys(o).join())}
{let o={a:2,b:1}; console.log('a' in o); delete o.a; o.a=3; console.log(Object.keys(o).join())}
{let o={a:2,b:1}; console.log(o.a); delete o.a; o.a=3; console.log(Object.keys(o).join())}
{let o={a:2,b:1}; console.log(Object.keys(o).join()); delete o.a; o.a=3; console.log(Object.keys(o).join())}
{let o={a:2,b:1}; console.log(Object.keys(o).join()); delete o.a; o['a'+'']=3; console.log(Object.keys(o).join())}
(function () {   // a prototype that may not be written stays the one `new` takes
  function C() { this.a = 1; }
  C.prototype.f = function () { return 5; };
  Object.defineProperty(C, "prototype", { writable: false });
  console.log(new C().f());
})();
