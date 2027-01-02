(function () {
for(const [x,d] of [[2.5,0],[1.005,2],[0.5,0],[-2.5,0],[1.45,1],[123.456,2],[0,2],[-0,1],[1e21,2],[NaN,1],[1e-10,2],[0.000001,7],[1234.5678,0],[-1.5,0]]) console.log(x.toFixed(d)); console.log((5).toFixed(),(1.23e20).toFixed(2))
})();
(function () {
for(const x of [123456,0,-1.5,0.00015,1e21,NaN,Infinity,5e-324,1.7976931348623157e308]) console.log(x.toExponential(),x.toExponential(2),x.toPrecision(3),x.toPrecision(),x.toPrecision(1),x.toPrecision(21)); try{ (1).toFixed(101) }catch(e){ console.log(e.name,e.message) }
})();
(function () {
console.log(encodeURIComponent("a b&c=d/é€😀~!*()'"),encodeURI("http://x.y/é?a=b c#d%"),decodeURIComponent('%E2%82%AC%20a%2Fb'),decodeURI('%E2%82%AC%20a%2Fb%23')); for(const s of ['%','%E2%82','%zz','%C0%80','%ff']) try{ console.log(decodeURIComponent(s)) }catch(e){ console.log(e instanceof URIError,e.message) }
})();
(function () {
const a=Symbol('a'),b=Symbol('a'),c=Symbol(); console.log(typeof a,a===b,a.toString(),String(c),a.description,c.description,Symbol.for('k')===Symbol.for('k'),Symbol.keyFor(Symbol.for('k')),Symbol.keyFor(a),Symbol.iterator.toString(),typeof Symbol.iterator,typeof '@@x')
const o={[a]:1,x:2,[Symbol.for('q')]:3}; console.log(Object.keys(o).length,o[a],o[b],Object.getOwnPropertySymbols(o).length,JSON.stringify(o),a in o,b in o,Reflect.ownKeys(o).length); for(const k in o) console.log(k); console.log(a)
try{ new Symbol }catch(e){ console.log(e.message) } console.log(Object(a)===a||typeof Object(a)==='object', 'abc'.description)
})();
(function () {
class P{ constructor(x){this.x=x} get [Symbol.toStringTag](){return 'P'} } class Q extends P{ constructor(a,b){super(a+b)} } const q=Reflect.construct(Q,[1,2]); console.log(q.x,q instanceof Q,q.constructor===Q,Reflect.apply(Math.max,null,[1,5,2]),Reflect.has(q,'x'),Reflect.get(q,'x'),Reflect.set(q,'y',4),q.y,Reflect.deleteProperty(q,'x'),q.x,Reflect.getPrototypeOf(q)===Q.prototype)
})();
(function () {
console.log(({}).constructor===Object,[].constructor===Array,''.constructor===String,(5).constructor===Number,true.constructor===Boolean,/a/.constructor===RegExp,(()=>1).constructor===Function,new Error('x').constructor===Error); for(const k in {a:1}) console.log(k); for(const k in [7]) console.log(k); console.log(Object.keys([7]).join(),JSON.stringify({a:[1]}))
})();
(function () {
console.log(String.fromCodePoint(65,0x42),'abc'.codePointAt(1),'abc'.codePointAt(9),String.raw`a\n${1+1}b`,'ab'.isWellFormed(),[...'ab'[Symbol.iterator]()].join('-'),[1,2,3,4].toSpliced(1,2,'x','y','z').join(),btoa('hello'),btoa('a'),atob('aGVsbG8='),atob(btoa('ab')))
const o={a:1,d:new Date(5),m:new Map([[1,{z:2}]]),s:new Set([3]),l:[1,[2]]}; o.self=o; const c=structuredClone(o); console.log(c!==o,c.self===c,c.d.getTime(),c.m.get(1).z,c.m.get(1)!==o.m.get(1),c.s.has(3),c.l[1][0]); const e=new AggregateError([1,2],'m'); console.log(e.errors.length,e.message,e instanceof Error,e.name)
const x={}; Error.captureStackTrace(x); console.log(typeof x.stack); let n=0; const t=setInterval(()=>{ console.log('tick',++n); if(n===3) clearInterval(t) },20); setImmediate(a=>console.log('now',a),7)
})();
