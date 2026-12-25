// Writes past the end, into holes, and into frozen or watched arrays keep their meaning on the short path.
let log=[];
function put(a,k,v){ 'use strict'; try { a[k]=v; return 'ok' } catch(e){ return e.constructor.name } }
function run(n){
  let a=[]; for(let i=0;i<n;i++) put(a,i,i); let b=[]; put(b,n,1);
  let f=Object.freeze([1,2,3]), s=Object.seal([1]), p=Object.preventExtensions([1,,3]);
  let l=[1]; Object.defineProperty(l,'length',{writable:false});
  let c=[1,2,3]; delete c[1]; put(c,1,9); let d=[1,2,3]; d.length=1; put(d,1,7);
  let h=[5]; h.length=10; put(h,4,1);
  return [a.length,b.length,Object.keys(b).length,put(f,0,1),put(f,3,1),put(s,1,1),put(p,1,1),put(p,3,1),put(l,1,1),l.length,c.join(),d.join(),h.length,h.join(),put([],-1,1)].join('|');
}
for(let i=0;i<3000;i++) run(i%40); let out=[]; const say=(...x)=>out.push(x.join(' ')); say(run(37));
Object.defineProperty(Array.prototype,'2',{set(v){log.push(v)},get(){return 'P'},configurable:true});
let z=[1,2]; put(z,2,'x'); say(z.length, log.join(), z[2]); delete Array.prototype[2];
class S extends Array{ set 1(v){log.push('S'+v)} } let q=new S(); put(q,0,1); put(q,1,2); say(q.length, log.join());
Object.prototype[3]='o'; let y=[1,,3]; say(y[3], put(y,3,4), y.length); delete Object.prototype[3];
const want=['37|38|1|TypeError|TypeError|TypeError|TypeError|TypeError|TypeError|1|1,9,3|1,7|10|5,,,,1,,,,,|ok','2 x P','1 x,S2','o ok 4'];
if(out.join()!==want.join()) throw new Error(out.join('\n'));
console.log('js array holes ok');
