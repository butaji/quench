const log=(...a)=>console.log(...a.map(x=>typeof x==='object'?JSON.stringify(x):String(x)));
{ const t={a:1,b:2}; const p=new Proxy(t,{}); log(p.a,p['b'],p.c); p.c=3; p.a+=10; log(t.c,t.a,'c' in p,'z' in p); delete p.b; log(Object.keys(p),Object.keys(t)); for(const k in p)log(k,p[k]); log(JSON.stringify(p)); log({...p}); const {a,...r}=p; log(a,r); log(Object.entries(p)); }
{ const seen=[]; const p=new Proxy({x:1},{get(t,k,r){seen.push('get '+String(k));return k==='double'?2:Reflect.get(t,k,r)},set(t,k,v,r){seen.push('set '+k+'='+v);return Reflect.set(t,k,v,r)},has(t,k){seen.push('has '+k);return k in t},deleteProperty(t,k){seen.push('del '+k);return delete t[k]},ownKeys(t){seen.push('keys');return Reflect.ownKeys(t)}});
 log(p.double,p.x); p.y=5; p['z'+1]=6; log('x' in p,'q' in p, delete p.x); log(Object.keys(p)); for(const k in p)log(k); log(seen); }
{ const a=new Proxy([1,2,3],{}); log(a.length,a[0],a[1],Array.isArray(a),JSON.stringify(a)); a[3]=4; log(a.length); for(const x of a)log(x); log([...a],a.map(x=>x*2),a.indexOf(3),a.slice(1),a.join('-')); a.push(9); log(a.length,a[4]); log(a.pop(),a.length); a.length=1; log(a.length,JSON.stringify(a)); log([0].concat(a)); }
{ class A{constructor(){this.v=1} get w(){return this.v+1} set w(x){this.v=x} m(){return this.v}} const o=new A,p=new Proxy(o,{get(t,k,r){return k==='v'?100:Reflect.get(t,k,r)}}); log(p.w,p.m(),p instanceof A,Object.getPrototypeOf(p)===A.prototype); p.w=7; log(o.v); const d=Object.create(p); log(d.w); }
{ const f=new Proxy(function(a,b){return a+b+(this&&this.q||0)},{apply(t,s,a){return t.apply(s,a)*2}}); log(typeof f,f(1,2),f.call({q:5},1,2)); class B{constructor(x){this.x=x}} const C=new Proxy(B,{construct(t,a){const r=new t(...a);r.y=1;return r}}); log(new C(4),new C(1) instanceof B); f.k=3; log(f.k,f.length); }
{ const {proxy,revoke}=Proxy.revocable({a:1},{}); log(proxy.a); revoke(); try{proxy.a}catch(e){log(e instanceof TypeError,e.message)} }
try{Proxy({}, {})}catch(e){log(e.message)} try{new Proxy(1,{})}catch(e){log(e.message)}
{ const p=new Proxy({},{defineProperty(t,k,d){log('def',k,d.value);return Reflect.defineProperty(t,k,d)},getOwnPropertyDescriptor(t,k){return Reflect.getOwnPropertyDescriptor(t,k)}}); Object.defineProperty(p,'a',{value:3,enumerable:true,configurable:true,writable:true}); log(p.a,Object.getOwnPropertyDescriptor(p,'a'),p.hasOwnProperty('a'),p.hasOwnProperty('b')); }
{ const o={}; log(Reflect.set(o,'a',1),Reflect.get(o,'a'),Reflect.get({get x(){return this.q}},'x',{q:8}),Reflect.has(o,'a'),Reflect.ownKeys(o)); }
{ const m=new Map([[1,2]]); const p=new Proxy(m,{get(t,k){const v=t[k];return typeof v==='function'?v.bind(t):v}}); log(p.get(1),p.size); log(Object.prototype.toString.call(new Proxy([],{})),String(new Proxy({},{}))); }
;
const ap=new Proxy([1],{}); const at=(n,f)=>{try{console.log(n,f())}catch(e){console.log(n,String(e))}};
at(1,()=>ap.unshift(2)); at(2,()=>ap.join()); at(3,()=>ap.unshift.apply(ap,[5])); at(4,()=>ap.join()); at(5,()=>{ap.reverse();return ap.join()}); at(6,()=>ap.shift()); at(7,()=>ap.concat([7],ap).join());at(8,()=>ap.at(-1)+ap.includes(2));at(9,()=>ap.fill(0).join());
at(10,()=>[...ap.entries()].join()+[...ap.keys()].join()+[...ap.values()].join());
const s=Symbol('q'),u=Symbol('v'); class A{[u](){}}; const a={x:1,[s]:2}; Object.defineProperty(a,Symbol('h'),{value:3});
for(const o of [Object.assign({},a),{...a},{...new Proxy(a,{})},Object.assign({},new Proxy(a,{})),Object.assign({},new A)])console.log(o.x,o[s],Object.getOwnPropertySymbols(o).length,o[u]);
console.log(Object.keys(a).length,Object.getOwnPropertyNames(a).length);
