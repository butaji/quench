(function () {
const m=new Map([[1,'a'],['1','b'],[NaN,'n'],[undefined,'u'],[null,'z'],[true,'t'],[1.5,'f'],[-0,'0']]); console.log(m.size,m.get(1),m.get('1'),m.get(NaN),m.get(undefined),m.get(null),m.get(true),m.get(1.5),m.get(0),m.get(false)); for(const [k,v] of m)console.log(k,v)
})();
(function () {
const m=new Map(); const a={},b={}; m.set(a,1).set(b,2); m.set(a,3); console.log(m.get(a),m.get(b),m.size,m.has({}),m.delete(a),m.delete(a),m.size,[...m.values()].join(),[...m.keys()][0]===b); m.clear(); console.log(m.size,m.get(b))
})();
(function () {
const m=new Map(); for(let i=0;i<100;i++)m.set(i,i*i); let n=0; for(const [k,v] of m){ n+=v; m.delete(k); if(k<5)m.set(1000+k,1) } console.log(n,m.size); m.set('x',1); console.log([...m.entries()].join('|'))
})();
(function () {
const m=new Map([[1,2],[3,4]]); m.forEach((v,k,o)=>console.log(k,v,o===m)); const i=m[Symbol.iterator](); console.log(i.next().value.join(),i.next().done,i.next().done,i.next().value)
})();
(function () {
const s=new Set([1,2,2,3,'a',NaN,NaN]); console.log(s.size,s.has(2),s.has(NaN),s.has('2')); s.add(4).delete(1); console.log([...s].join(),[...s.entries()].join('|')); s.forEach((v,k,o)=>console.log(v,k,o===s)); console.log([...new Set('hello')].join(''))
})();
(function () {
const w=new WeakMap(); const k={}; w.set(k,5); console.log(w.get(k),w.has({}),w.has(k),w.delete(k),w.has(k)); try{ w.set(1,2) }catch(e){ console.log(e instanceof TypeError) } const q=new WeakSet([k]); console.log(q.has(k),new WeakRef(k).deref()===k)
})();
(function () {
class M extends Map{ constructor(){ super(); this.z=1 } get(k){ return super.get(k)||'none' } } const m=new M(); m.set('a',1); console.log(m.get('a'),m.get('b'),m.size,m instanceof Map,m.z)
})();
(function () {
const m=new Map(); const words='the cat and the dog and the bird'.split(' '); for(const w of words)m.set(w,(m.get(w)||0)+1); console.log([...m].map(([k,v])=>k+v).join(),[...m].sort((a,b)=>b[1]-a[1])[0][0])
})();
(function () {
const o={size:3}; console.log(o.size); const m=new Map(); let s=0; for(let i=0;i<20000;i++){ m.set(i%100,i); s+=m.get(i%100)+m.size } console.log(s)
})();
(function () {
const m=new Map(); for(let i=0;i<5000;i++)m.set('k'+i,i); let s=0; for(let i=0;i<5000;i++)s+=m.get('k'+i); for(let i=0;i<5000;i+=2)m.delete('k'+i); console.log(s,m.size,m.has('k0'),m.has('k1')); let t=0; for(const v of m.values())t+=v; console.log(t)
})();
(function () {
const m=new Map([['a',1]]); const {size}=m; console.log(size,Object.keys(m).length,typeof Map); const g=Map.groupBy([1,2,3],x=>x%2); console.log(g.get(1).join(),g.size)
})();
(function () {
const a=new Set([1,2,3]),b=new Set([2,3,4]); console.log([...a.union(b)].join(),[...a.intersection(b)].join(),[...a.difference(b)].join(),[...a.symmetricDifference(b)].join(),a.isSubsetOf(b)); console.log(Array.from(a).join(),Array.from(new Map([[1,2]]),([k,v])=>k+v).join(),Math.max(...a))
})();
(function () {
class P{ #a=1; static is(o){ return #a in o } get v(){ return this.#a } #m(){ return 7 } n(){ return this.#m() } } const p=new P(); p['#a']=5; console.log(P.is(p),P.is({}),p.v,p['#a'],Object.keys(p).join(),p.n())
})();
