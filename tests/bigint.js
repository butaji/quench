(function () {
console.log(1n, typeof 1n, String(123456789012345678901234567890n), 0xffffffffffffffffffn.toString(16), (255n).toString(2))
})();
(function () {
console.log(2n**100n, 10n**30n/7n, -(10n**30n)%7n, 5n-8n, -5n*3n, 7n+(-7n))
})();
(function () {
console.log((2n**200n-1n)/(2n**100n+1n), (2n**200n-1n)%(2n**100n+1n), 123456789123456789123456789n*987654321987654321n)
})();
(function () {
console.log(-5n>>1n, -1n>>100n, 5n<<70n, (-5n)&3n, (-5n)|3n, (-5n)^3n, ~5n, ~(-6n), (2n**64n)&(-1n), -(2n**64n)>>3n)
})();
(function () {
console.log(1n===1n, 1n==1, 1n===1, 2n>1, 1<2n, 1n<1.5, 2n>=2n, "5">4n, 10n=="10", 1n!=2n, 0n?1:2, !0n, !!5n)
})();
(function () {
let x=5n; x++; ++x; console.log(x, x--, x, --x); let y=1; y++; console.log(y)
})();
(function () {
console.log(BigInt(10), BigInt("0x1f"), BigInt(" -42 "), BigInt(true), BigInt(1e21), BigInt(Number.MAX_SAFE_INTEGER), Number(2n**70n+1n), Number(-3n), parseInt("12n"))
})();
(function () {
console.log(BigInt.asIntN(8,255n), BigInt.asUintN(8,-1n), BigInt.asIntN(64,2n**63n), BigInt.asUintN(64,-(2n**63n)), BigInt.asIntN(3,25n), BigInt.asUintN(0,5n), BigInt.asIntN(200,-5n))
})();
(function () {
for (const f of [()=>1n+1,()=>+1n,()=>BigInt(1.5),()=>BigInt("x"),()=>1n/0n,()=>BigInt(undefined),()=>1n>>>0n,()=>Math.max(1n),()=>1n-1,()=>1n*2.5]) try{console.log(f())}catch(e){console.log(e.name,e.message)}
})();
(function () {
console.log(`${5n}`, "a"+5n, 5n+"b", [1n,2n].join(), new Map([[1n,2]]).get(1n), new Set([1n,1n,2n]).size, {[1n]:3}[1])
})();
(function () {
let a=1n; for (let i=1n;i<=30n;i++) a*=i; console.log(a); let n=0; for(let i=0;i<10;i++) n+=i; console.log(n)
})();
(function () {
console.log(Object(3n)+1n, typeof Object(3n), 3n.constructor===BigInt, ({valueOf(){return 4n}})*2n, 1_000n, 0b101n, 0o17n)
})();
(function () {
const a=new BigInt64Array(3); a[0]=-5n; a[1]=2n**63n; console.log(a[0],a[1],a[2],a.length,a.BYTES_PER_ELEMENT); const b=new BigUint64Array(a.buffer); console.log(b[0],b[1]); try{a[0]=1}catch(e){console.log(e.name,e.message)}; try{new Int32Array(1)[0]=1n}catch(e){console.log(e.name,e.message)}
})();
(function () {
const b=new BigUint64Array([1n,2n,3n]); b.fill(7n,1); console.log(b.join(), b.includes(7n), b.indexOf(7n), [...b.map(x=>x*2n)].join(), b.slice(1).length); let s=0n; for(const x of b)s+=x; console.log(s); b.sort(); console.log(b[2])
})();
(function () {
const d=new DataView(new ArrayBuffer(16)); d.setBigInt64(0,-2n); d.setBigUint64(8,2n**64n-1n,true); console.log(d.getBigUint64(0), d.getBigInt64(0), d.getBigInt64(8,true), d.getUint8(7))
})();
(function () {
function f(n){let a=1n,b=0n;for(let i=0;i<n;i++){const t=a+b;b=a;a=t}return b} console.log(f(300)); let m=0n; for(let i=0n;i<20000n;i++)m=(m*31n+i)&0xffffffffn; console.log(m)
})();
(function () {
function pow(b,e,m){let r=1n;b%=m;while(e>0n){if(e&1n)r=r*b%m;b=b*b%m;e>>=1n}return r} const p=2n**255n-19n; console.log(pow(3n,p-1n,p), pow(5n,p-2n,p)*5n%p)
})();
(function () {
try{JSON.stringify({a:1n})}catch(e){console.log(e.name,e.message)}
})();
(function () {
console.log(BigInt("-0"), 0n===-0n, [3n,1n,2n].sort().join(), typeof BigInt.prototype.toString, (123n).toLocaleString(), 1n/3n, -7n/2n, -7n%2n, 7n%-2n)
})();
(function () {
console.log("abc"["1"], 5n in {5:1}, parseInt(5n), isNaN(Number("x")), Number("12"), +"3", 2**10, Number(null), Number(true), Math.pow("2",3), "3"*"4")
})();
(function () {
function h(b,e,m){b%=m;while(e>0n){b=b*b%m;e>>=1n}return b} for(let i=0;i<2000;i++) h(3n,4n,7n); console.log(1)
})();
(function () {
function h(b,e,m){b%=m;while(e>0n){b=b*b;e>>=1n}return b} for(let i=0;i<2000;i++) h(3n,4n,7n); console.log(1)
})();
(function () {
function h(b,e,m){while(e>0n){b=b%m;e>>=1n}return b} for(let i=0;i<2000;i++) h(3n,4n,7n); console.log(1)
})();
(function () {
function h(b,e,m){b%=m;while(e>0n){b=b%m;e>>=1n}return b} for(let i=0;i<2000;i++) h(3n,4n,7n); console.log(1)
})();
(function () {
function h(b,e,m){b%=m;while(e>0n){e>>=1n}return b} for(let i=0;i<2000;i++) h(3n,4n,7n); console.log(1)
})();
(function () {
function h(b,e,m){b%=m;while(e>0){b=b*b%m;e--}return b} for(let i=0;i<2000;i++) h(3n,4,7n); console.log(1)
})();
(function () {
function h(b,e,m){b%=m;return b*b%m} for(let i=0;i<2000;i++) h(3n,4,7n); console.log(1)
})();
(function () {
function h(b,e,m){b%=m;while(e>0n){b=b*b%m;e>>=1n}return b} h(3n,4n,7n);h(3n,4n,7n); console.log(1)
})();
console.log((() => {return.5})(), (() => {return.25+1})());
