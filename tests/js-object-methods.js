let x = 4, __proto__ = "own";
let a = { x, __proto__, add(y = 1) { return this.x + y; }, "read"(){return this.__proto__;} };
console.log(a.add(), a.add.call({x: 9}, 2), a.add.length, typeof a.add.prototype, a.read());
let b = { __proto__() { return this.x; }, x };
console.log(b.__proto__());
try { new b.__proto__(); } catch(e) { console.log(e.name); }
let o = { sloppy() { return this === globalThis; }, strict() { "use strict";return this === undefined; } };
let f=o.sloppy, g=o.strict;
console.log(f(), g());
try { let z = { badMissing }; } catch(e) { console.log(e.name); }
function args(a,b) {return {arguments}.arguments.length;}
console.log(args(1,2));
try { let z = { Later }; } catch(e) { console.log(e.name); }
class Later {}

try { let object = { late }; } catch(e) { console.log(e.name); }
let late = 42;
let wrap = ()=> ({later});
try { wrap(); } catch(e) { console.log(e.name); }
const later = 41;
let missing;
console.log(wrap().later, missing);

let parent = { value: 11 };
let mix = { __proto__: parent, __proto__ };
let other = { __proto__() { return this.value; }, "__proto__": parent };
console.log(mix.value, mix.__proto__, other.__proto__());
var order = 0;
try { locked = (order += 1); } catch (e) { console.log(e.name,order); }
try { console.log(typeof locked); } catch (e) { console.log(e.name); }
const locked=2;
try { locked = (order += 1); } catch (e) { console.log(e.name,order,locked); }
function read(){return typeof future;}
try {read();}catch(e){console.log(e.name);}
let future = "reached";
console.log(read(), future);
for(let i=0;i<3;i++) {
  try { console.log(typeof local); } catch (e) { console.log(e.name); }
  let local=42;
}
for(let j=0;j<3;j++) {
  try { let v={late}; } catch(e) { console.log(e.name); }
  const late=j;
}
