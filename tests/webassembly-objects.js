// (type $s (struct i32)) f: makes one of 3; g: what one holds; h: is it one; i: gives back what it is given
const e = new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array([0,97,115,109,1,0,0,0,1,26,5,95,1,127,0,96,0,1,100,0,96,1,99,0,1,127,96,1,110,1,127,96,1,111,1,111,3,5,4,1,2,3,4,7,17,4,1,102,0,0,1,103,0,1,1,104,0,2,1,105,0,3,10,31,4,7,0,65,3,251,0,0,11,8,0,32,0,251,2,0,0,11,7,0,32,0,251,20,0,11,4,0,32,0,11,0,11,4,110,97,109,101,4,4,1,0,1,115]))).exports;
const o = e.f(), t = f => { try { console.log(f()) } catch (e) { console.log(e.name + ': ' + e.message) } };
t(() => typeof o); t(() => String(o)); t(() => o + ''); t(() => +o); t(() => `${o}`); t(() => o.x); t(() => o.toString); t(() => o === e.i(o)); t(() => e.g(o));
t(() => e.h(o) + e.h({}) + e.h(null) + e.h(5)); t(() => o ? 1 : 0); t(() => [o].indexOf(o)); t(() => new Map([[o, 4]]).get(o)); t(() => Object.getPrototypeOf(o));
t(() => o instanceof Object); t(() => Object(o) === o);
