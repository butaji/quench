// Keys are walked by layout: deleting, adding, hiding and shadowing during a walk must behave as before.
const o=[];const keys=(x,f)=>{const r=[];for(const k in x){r.push(k);if(f)f(k)}return r.join()};
class A{constructor(){this.a=1;this.b=2}m(){}get g(){return 1}}class B extends A{constructor(){super();this.c=3}n(){}}
const x=new B();o.push(keys(x));const y={a:1,b:2,c:3,d:4};o.push(keys(y,k=>{if(k==='a')delete y.c}));const z={a:1,b:2};o.push(keys(z,k=>{z['n'+k]=1}));
const h={a:1,b:2,c:3};Object.defineProperty(h,'b',{enumerable:false});o.push(keys(h),Object.keys(h).join(),JSON.stringify(Object.assign({},h)),Object.entries(h).join(';'));
const p={s:1,t:2},q=Object.create(p,{s:{value:5,enumerable:false},u:{value:6,enumerable:true}});o.push(keys(q));
Object.prototype.zz=1;o.push(keys({a:1}),keys(new B()),keys([5,6]));delete Object.prototype.zz;o.push(keys({}),keys([5,6]),keys('ab'),keys(null),keys(new Uint8Array(2)));
Object.defineProperty(B.prototype,'vis',{value:1,enumerable:true,configurable:true});o.push(keys(x));delete B.prototype.vis;
const sy={[Symbol('q')]:1,a:1};o.push(keys(sy),Object.getOwnPropertySymbols(Object.assign({},sy)).length);
const gt={a:1,get b(){delete this.c;return 2},c:3};o.push(JSON.stringify(Object.assign({},gt)));const gv={a:1,get b(){delete this.c;return 2},c:3};o.push(Object.values(gv).join());const ge={get a(){Object.defineProperty(this,'b',{enumerable:false});return 1},b:2};o.push(Object.entries(ge).join(';'));
const px=new Proxy({a:1,b:2},{ownKeys(){return['a','b']},getOwnPropertyDescriptor(t,k){o.push('d'+k);return Object.getOwnPropertyDescriptor(t,k)}});o.push(keys(px),Object.keys(px).join(),keys(Object.create(px)));
const big={};for(let i=0;i<60;i++)big['k'+i]=i;o.push(keys(big).length,Object.keys(big).length);for(let i=0;i<50;i++)delete big['k'+i];o.push(keys(big));function F(){}F.st=1;F.prototype.pm=2;o.push(keys(F),keys(new F()));(function(){o.push(keys(arguments))})(1,2);
class D extends Array{};const dd=new D();dd.push(4);dd.e=1;o.push(keys(dd),Object.keys({2:1,1:1,b:1,a:1}).join());o.push(JSON.stringify({...h,...y}));
console.log(o.join('\n'));
