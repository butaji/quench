// What is imported can become what the module was checked with: values, a memory, functions on texts and the tag of JavaScript. Who doesn't fit gets another instance.
const A=new Uint8Array([0,97,115,109,1,0,0,0,1,31,7,96,1,111,1,127,96,1,111,0,96,1,127,1,127,96,0,1,127,96,0,1,111,96,2,127,127,0,96,0,0,2,86,7,14,119,97,115,109,58,106,115,45,115,116,114,105,110,103,6,108,101,110,103,116,104,0,0,1,115,5,104,101,108,108,111,3,100,111,0,1,101,1,110,3,127,0,1,101,1,120,3,111,0,1,101,1,109,2,1,1,4,11,87,101,98,65,115,115,101,109,98,108,121,5,74,83,84,97,103,4,0,1,1,101,1,102,0,2,3,9,8,3,3,4,2,5,3,2,6,7,46,8,3,108,101,110,0,2,1,110,0,3,1,120,0,4,2,97,116,0,5,3,112,117,116,0,6,4,115,105,122,101,0,7,1,102,0,8,6,116,104,114,111,119,115,0,9,10,55,8,6,0,35,0,16,0,11,4,0,35,1,11,4,0,35,2,11,7,0,32,0,40,2,0,11,9,0,32,0,32,1,54,2,0,11,4,0,63,0,11,6,0,32,0,16,1,11,6,0,35,2,8,0,11,11,7,1,0,65,8,11,1,42,0,34,4,110,97,109,101,1,9,2,0,3,108,101,110,1,1,102,7,10,3,0,1,104,1,1,110,2,1,120,11,4,1,0,1,116]),B=new Uint8Array([0,97,115,109,1,0,0,0,1,5,1,96,0,1,111,2,8,1,1,101,1,103,3,111,0,3,2,1,0,7,11,2,1,103,3,0,3,103,101,116,0,0,10,6,1,4,0,35,0,11,0,11,4,110,97,109,101,7,4,1,0,1,103]);
const how={builtins:['js-string'],importedStringConstants:'s'};
const length=s=>s.length*100;
function imports(n,x,memory,f){return {e:{n,x,m:memory,f},s:{hello:'hello'},'wasm:js-string':{length},WebAssembly:{JSTag:WebAssembly.JSTag}}}
function show(name,i,m){const e=i.exports;let t;try{e.throws()}catch(x){t=x}
  e.put(100,e.at(100)+1);console.log(name,e.len(),e.n(),e.x(),e.at(8),e.at(100),e.size(),e.f(5),t===e.x(),new Int32Array(m.buffer)[25])}
function tried(f){try{return f()}catch(e){return e.constructor.name}}
for(const opts of [how,undefined])for(const n of [0,7]){
  const before=new WebAssembly.Memory({initial:1,maximum:4}),M=new WebAssembly.Module(A,opts),after=new WebAssembly.Memory({initial:2,maximum:3});
  const text='one'+n,I=new WebAssembly.Instance(M,imports(n,text,after,x=>x+1));show('first',I,after);
  const J=new WebAssembly.Instance(M,imports(n,'two',before,x=>x+2));show('second',J,before);
  const K=new WebAssembly.Instance(M,imports(n+1,null,after,x=>x+3));show('third',K,after);show('first',I,after);
  after.grow(1);console.log(I.exports.size(),K.exports.size(),J.exports.size());
  const wide=new WebAssembly.Memory({initial:1,maximum:9}),few=new WebAssembly.Memory({initial:0,maximum:4});
  console.log(tried(()=>new WebAssembly.Instance(M,imports(n,1,wide,length))),tried(()=>new WebAssembly.Instance(M,imports(n,1,few,length))),tried(()=>new WebAssembly.Instance(M,imports('no',1,after,length))));
}
{const M=new WebAssembly.Module(A,how),few=new WebAssembly.Memory({initial:0,maximum:4}),good=new WebAssembly.Memory({initial:1,maximum:4});
console.log(tried(()=>new WebAssembly.Instance(M,imports(0,1,few,length))));show('good',new WebAssembly.Instance(M,imports(0,'x',good,x=>-x)),good);few.grow(1);show('grown',new WebAssembly.Instance(M,imports(0,'y',few,x=>x)),few)}
{const g=new WebAssembly.Global({value:'externref',mutable:false},'kept'),M=new WebAssembly.Module(B),I=new WebAssembly.Instance(M,{e:{g}}),J=new WebAssembly.Instance(M,{e:{g:'other'}});
console.log(I.exports.g===g,I.exports.get(),J.exports.g===g,J.exports.get(),J.exports.g.value)}
