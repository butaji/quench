console.log(typeof Date, typeof Nothing);
function f(){ return new Map([[1,2]]).get(1) }
console.log(f(), new Set([1,1]).size);
try { Foo } catch(e){ console.log(''+e) }
function g(x){ return x instanceof Date } console.log(g(3), g(new Date(0)));
console.log(new Date(0).toISOString());
var WeakMap=5; console.log(WeakMap);
console.log(this===undefined, JSON.stringify({a:1}));
