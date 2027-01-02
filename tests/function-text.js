function a(x){ return {runtime_idx:22};/*c*/ }
const b = (x,y) => x+y, c = async function* name ( q ) { yield 1 } , d = x=>{ return x } ;
const o={ m(a){return 1}, async n(){}, get g(){return 2}, k:function(){ return ()=>3 }, *z(){} };
console.log(a.toString()); console.log(String(b)); console.log(''+c); console.log(d.toString()); console.log(o.m.toString(),o.n.toString(),o.k.toString(),o.k().toString());
console.log((async x => await x).toString(), (()=>({a:1})).toString());
console.log(a.toString().indexOf('runtime_idx')); try{Function.prototype.toString.call({})}catch(e){console.log(e.name)}
