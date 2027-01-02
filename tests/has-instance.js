class T{}
Object.defineProperty(T, Symbol.hasInstance, {value: function(i){ return !!i && i.dataId != null }});
print({dataId:1} instanceof T, {} instanceof T, null instanceof T);
class E{ static [Symbol.hasInstance](n){ return n%2===0 } }
print(2 instanceof E, 3 instanceof E);
class S extends T{}
print({dataId:1} instanceof S, new S instanceof S);
const o={[Symbol.hasInstance]:x=>x===1}; print(1 instanceof o, 2 instanceof o);
print([] instanceof Array, (()=>1) instanceof Function);
try{ 1 instanceof {} }catch(e){ print(e.name) }
