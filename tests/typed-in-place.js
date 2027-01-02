function run(C,vals){const a=new C(8);function w(i,v){a[i]=v}function r(i){return a[i]}let o='';
for(let k=0;k<3000;k++)for(let i=0;i<8;i++){w(i,vals[i%vals.length]);r(i)}
for(let i=0;i<vals.length;i++){w(i%8,vals[i]);o+=String(r(i%8))+' '} w(9,5);o+=r(9)+' '+r(-1)+' '+r(1.5)+' '+r('2')+' '+r('length');return C.name+': '+o}
const V=[1,-1,300,-300,1.5,254.5,255.5,1e10,NaN,Infinity,-0,4294967295,2147483648,'7',null,undefined,true,{valueOf(){return 9}},1e300,0.1];
for(const C of [Int8Array,Uint8Array,Uint8ClampedArray,Int16Array,Uint16Array,Int32Array,Uint32Array,Float32Array,Float64Array]){console.log(run(C,V));console.log(run(C,[1,2,3]));console.log(run(C,[1.5,2.5,NaN]))}
function mix(a,n){let s=0;for(let i=0;i<n;i++)s+=a[i]|0;return s} // kinds change
let s=0;for(let k=0;k<4000;k++)s+=mix(new Uint8Array([1,2,3]),3);s+=mix([1,2,3,4],4)+mix(new Float64Array([1.5,2.5]),2)+mix(new BigInt64Array(0),0);console.log(s);
const u=new Uint8Array(new Float64Array([NaN,-0]).buffer);console.log(u.join());
const sh=new Float64Array(2), b8=new Uint8Array(sh.buffer);function poke(){for(let i=0;i<16;i++)b8[i]=255;return sh[0]}for(let i=0;i<3000;i++)poke();console.log(poke());
{
const say=(...x)=>console.log(JSON.stringify(x,(k,v)=>typeof v==="bigint"?String(v):v));
const a=new Float32Array([1,2.5,3]);let s='';for(const x of a)s+=x+',';say(s,[...a],Math.max(...a));
const [p,,q,...r]=new Uint8Array([1,2,3,4,5]);say(p,q,r);
const it=a[Symbol.iterator]();say(it.next(),[...it],it.next());say(Object.keys(a),Array.from(a,x=>x*2));
class B extends Uint8Array{*[Symbol.iterator](){yield 'x'}};say([...new B(3)]);
class D extends Uint8Array{};say([...new D(3)],new Set(new D(2)).size);
say([...new Uint8Array(3).entries()].join('|'),[...new Uint8Array(2).keys()]);for(const x in new Uint8Array(2))say(x);

}
