class A{constructor(){this.x=1;} get g(){return this.x+1} set g(v){this.x=v} static get s(){return 's'}}
var a=new A; print(a.g); a.g=5; print(a.g, A.s, a.x);
var o={v:3,get p(){return this.v},set p(q){this.v=q*2}}; o.p=4; print(o.p, JSON.stringify(o), Object.keys(o));
var d=Object.getOwnPropertyDescriptor(o,'p'); print(typeof d.get, typeof d.set, d.enumerable, d.configurable, 'value' in d);
Object.defineProperty(o,'p',{value:7}); print(o.p, JSON.stringify(Object.getOwnPropertyDescriptor(o,'p')));
Object.defineProperty(o,'v',{get(){return 'G'}}); print(o.v); try{'use strict';o.v=1}catch(e){print(e)} print(o.v);
Object.defineProperty(o,'v',{get(){return 'H'}}); print(o.v);
function rd(x){return x.k} var os=[]; for(let i=0;i<5;i++){let q={};Object.defineProperty(q,'k',{get(){return i},configurable:true});os.push(q)} print(os.map(rd));
print(Object.entries(Object.getOwnPropertyDescriptors(os[1])).length, {...os[2]}.k, Object.assign({},{get z(){return 9}}).z);
for(let i=0;i<40;i++) os[3]['n'+i]=i; print(rd(os[3]), os[3].n39); delete os[4].k; print(rd(os[4]));
Object.freeze(o); print(Object.isFrozen(o), o.v, o.p, o.hasOwnProperty('v'), o.propertyIsEnumerable('v'));
