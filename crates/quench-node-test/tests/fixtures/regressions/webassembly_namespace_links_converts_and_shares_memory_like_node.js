const bytes = new Uint8Array([0,97,115,109,1,0,0,0,1,36,7,96,1,127,0,96,2,127,127,1,127,96,2,127,127,0,96,1,127,1,127,96,2,126,126,1,126,96,2,124,124,1,124,96,0,0,2,11,1,3,101,110,118,3,108,111,103,0,0,3,8,7,1,2,0,3,4,5,6,5,4,1,1,1,10,6,6,1,127,1,65,7,11,7,68,9,6,109,101,109,111,114,121,2,0,1,103,3,0,3,97,100,100,0,1,5,115,116,111,114,101,0,2,7,99,97,108,108,76,111,103,0,3,4,103,114,111,119,0,4,6,105,54,52,97,100,100,0,5,4,102,109,117,108,0,6,4,116,114,97,112,0,7,10,53,7,7,0,32,0,32,1,106,11,9,0,32,0,32,1,54,2,0,11,6,0,32,0,16,0,11,6,0,32,0,64,0,11,7,0,32,0,32,1,124,11,7,0,32,0,32,1,162,11,3,0,0,11]);
const m = new WebAssembly.Module(bytes);
console.log(WebAssembly.validate(bytes), JSON.stringify(WebAssembly.Module.imports(m)));
const logged = [];
const e = new WebAssembly.Instance(m, { env: { log: x => logged.push(x) } }).exports;
console.log(Object.keys(e).join(), Object.isFrozen(e), Object.getPrototypeOf(e));
console.log(e.add(0x7fffffff, 1), e.add('4', 1.9), e.add.name, e.add.length);
e.store(16, 0x01020304);
console.log(Array.from(new Uint8Array(e.memory.buffer, 16, 4)).join());
e.callLog(42);
const old = e.memory.buffer;
console.log(logged.join(), e.grow(1), old.byteLength, e.memory.buffer.byteLength, e.memory.grow(1));
console.log(e.i64add(-1n, 0n), e.fmul(1.5, 2), e.g.value);
try { e.trap(); } catch (error) { console.log(error instanceof WebAssembly.RuntimeError); }
try { new WebAssembly.Instance(m, { env: {} }); } catch (error) { console.log(error.name); }
const table = new WebAssembly.Table({ element: 'anyfunc', initial: 1 });
table.set(0, e.add);
console.log(table.get(0) === e.add, table.grow(1), table.get(1));
WebAssembly.instantiate(m, { env: { log() {} } })
  .then(instance => console.log(instance instanceof WebAssembly.Instance));
