(function () {
const a=[3,1,2]; console.log(a.map((x,i)=>x*i).join(),a.filter(x=>x>1).join(),a.reduce((s,x)=>s+x),a.reduce((s,x)=>s+x,'q'),a.reduceRight((s,x)=>s+'-'+x),a.some(x=>x>2),a.every(x=>x>2))
})();
(function () {
const a=[3,1,2]; a.forEach((x,i,o)=>console.log(x,i,o===a)); console.log(a.find(x=>x<3),a.findIndex(x=>x<3),a.findLast(x=>x<3),a.findLastIndex(x=>x===9),a.at(-1),a.includes(2),[NaN].includes(NaN),a.lastIndexOf(3))
})();
(function () {
console.log(new Array(3).fill(7).join(),[1,2,3,4].fill(0,1,3).join(),[1,[2,[3,[4]]]].flat().length,[1,[2,[3,[4]]]].flat(Infinity).join(),[1,2].flatMap(x=>[x,x*2]).join(),[1,2,3,4,5].copyWithin(0,3).join())
})();
(function () {
console.log(Array.isArray([]),Array.isArray({}),Array.of(7,8).join(),Array.from('abc').join(),Array.from({length:3},(v,i)=>i*i).join(),Array.from([1,2],x=>x+1).join(),Array.from({length:2,0:'x',1:'y'}).join())
})();
(function () {
const o={b:1,2:3,a:4,1:5}; console.log(Object.keys(o).join(),Object.values(o).join(),Object.entries(o).join(';'),Object.keys([5,6]).join(),Object.keys('ab').join())
})();
(function () {
console.log(Object.assign({a:1},{b:2},null,{a:3}).a,Object.getPrototypeOf([])===Array.prototype,Object.getPrototypeOf({})===Object.prototype,Object.create({z:1}).z,Object.getPrototypeOf(Object.create(null)),Object.is(NaN,NaN),Object.is(0,-0),Object.fromEntries([['a',1]]).a)
})();
(function () {
function f(a,b,c){ return [this.x,a,b,c].join() } const g=f.bind({x:1},2); console.log(g(3,4)); console.log(Array.prototype.slice.call([1,2,3],1).join()); class P{ constructor(a,b){ this.a=a; this.b=b } } const B=P.bind(null,1); console.log(new B(2).b,new B(2) instanceof P)
})();
(function () {
console.log('['+'  a b \n'.trim()+']','['+' a '.trimStart()+']','['+' a '.trimEnd()+']','ab'.repeat(3),'5'.padStart(3,'0'),'5'.padEnd(3,'ab'),'abc'.at(-1),'a-b-c'.replaceAll('-','+'),'aXbX'.replaceAll('X',()=>'y'))
})();
(function () {
console.log([...'a1b2'.matchAll(/[a-z](\d)/g)].map(m=>m[1]).join(),'a'.localeCompare('b'),'b'.localeCompare('a'),'a'.localeCompare('a'))
})();
(function () {
console.log(Number.isInteger(5),Number.isInteger(5.5),Number.MAX_SAFE_INTEGER,Number.EPSILON>0,Number.parseFloat('1.5'),Number.isNaN('x'),Number.MIN_VALUE)
})();
(function () {
console.log(Math.trunc(-4.7),Math.sign(-3),Math.hypot(3,4),Math.imul(0xffffffff,5),Math.imul(123456789,987654321),Math.clz32(1),Math.clz32(0),Math.fround(5.05),Math.log2(8),Math.log10(1000),Math.cbrt(27),Math.SQRT2)
})();
(function () {
for(const k in [1,2].map(x=>x))console.log(k); for(const k in {a:1})console.log(k); for(const k in 'ab'.repeat(1))console.log(k)
})();
(function () {
try{ [].map(3) }catch(e){ console.log(e instanceof TypeError) } try{ [].reduce((a,b)=>a) }catch(e){ console.log(e.message) } try{ Object.keys(null) }catch(e){ console.log(e instanceof TypeError) }
})();
(function () {
console.log(Object.prototype.hasOwnProperty.call({a:1},'a'),({}).valueOf()!==undefined,Object.prototype.isPrototypeOf({}),({a:1}).propertyIsEnumerable('a'))
})();
(function () {
class A{ x(){} static y(){} } console.log(Object.getOwnPropertyNames(A.prototype).join(),Object.keys(A.prototype).length)
})();
(function () {
function f(n){ let s=0; const a=[]; for(let i=0;i<n;i++)a.push(i); for(let j=0;j<50;j++)s+=a.map(x=>x+j).filter(x=>x&1).reduce((p,q)=>p+q,0); return s } console.log(f(1000))
})();
(function () {
function F(){} F.a=1; F.b=2; for(const k in F)console.log(k); for(const k in 5)console.log(k); for(const k in '')console.log(k)
})();
(function () {
console.log(['a','b'].map(String).join(),[1,0,2].filter(Boolean).join(),['1','2'].map(Number).join())
})();
