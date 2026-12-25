// JSON.stringify by shape, text searches at every position, and iteration; the sum is of what Node prints.
const out=[];const say=(...a)=>{out.push(a.join(" "));};
{
const o={a:1,b:"x\"y\\z\n\u0001é😀\ud800abcd",c:undefined,d:null,e:[1,{a:2,b:"longer text without anything"}],f(){},g:1.5,h:true};
say(JSON.stringify(o)); say(JSON.stringify([o,o,{},{x:undefined},{a:undefined,b:2}]));
say(JSON.stringify([{get a(){ this.b=5; delete this.c; return 1;},b:2,c:3,d:4}]));
class T{ constructor(n){this.n=n; this.m="q";} toJSON(k){return {k,n:this.n};} } say(JSON.stringify({x:new T(1),y:[new T(2)]}));
const h={a:1,b:2}; Object.defineProperty(h,"b",{enumerable:false}); say(JSON.stringify([h,{a:1,b:2}]));
const z={a:{toJSON(){ z.b=9; z.q=1; return "t"}},b:1,c:2}; say(JSON.stringify(z));
say(JSON.stringify({[Symbol("s")]:1,'k"ey':2,3:4,1:5}),JSON.stringify({a:1,b:[1,{c:2}]},null,2),JSON.stringify({a:1,b:2},["b"]),JSON.stringify({a:1},(k,v)=>k?v+1:v));
let t="";for(let i=0;i<300;i++){t+=String.fromCharCode(i);} say(JSON.stringify(t)===JSON.stringify([t]).slice(1,-1), JSON.stringify(t));
for(const c of ['"',"\\","\n","\x1f"," ","!","#","[","]","\x7f","é"])for(let p=0;p<6;p++){const u="abcdefgh".slice(0,p)+c+"ijklmn".slice(p);say(JSON.stringify(u));}
const cyc={};cyc.a={b:cyc};try{JSON.stringify(cyc)}catch(e){say(e.name)}
}
{
const T=["","a","abc","abcabc","héllo","日本語日本","😀x😀","\ud83d","x\ude00"],P=["","a","bc","c","é","l","本","😀","\ud83d","\ude00","x"],K=[undefined,0,1,2,5,99,-3,NaN,Infinity,-Infinity,1.7,"2",null];
let o=[];for(const t of T)for(const p of P)for(const k of K)o.push(t.indexOf(p,k),t.includes(p,k),t.lastIndexOf(p,k),t.startsWith(p,k),t.endsWith(p,k));say(o.join());
const log=[];class It{constructor(){this.i=0}next(){return this.i<3?{value:this.i++,done:false}:{done:true}}return(){log.push("ret");return{}}[Symbol.iterator](){return this}}
for(const x of new It())if(x===1)break;for(const x of [1,,3])log.push(x);
const a=[1,2,3];for(const x of a){log.push(x);if(x<3&&a.length<6)a.push(x*10)}
const g=[1,2,3][Symbol.iterator]();for(const x of g){log.push(x);break}log.push(g.next().value,[...g].length,g.next().done);
const [p,,q,...r]="abcdef";log.push(p,q,r.length);for(const [k,v] of new Map([[1,2]]))log.push(k,v);for(const e of [5,6].entries())log.push(e.join(":"));
const s=[7,8][Symbol.iterator]();s.next=()=>({done:true});for(const x of s)log.push("own",x);
const AP=Object.getPrototypeOf([][Symbol.iterator]());const old=AP.next;AP.next=function(){const z=old.call(this);if(!z.done)z.value+=100;return z};for(const x of [1,2])log.push(x);log.push([...[3]][0]);AP.next=old;for(const x of [1])log.push(x);
for(const x of new Uint8Array([4,5]))log.push(x);log.push(...new Set([9,9]));say(log.join());
}
let sum=0;for(const line of out)for(let i=0;i<line.length;i++)sum=(Math.imul(sum,31)+line.charCodeAt(i))|0;
if(sum!==1707844481)throw new Error("js shaped json: "+out.join("\n"));
console.log("js shaped json ok");
