const out=[],assert=require('node:assert');
for(const name of ['includes','indexOf','join','reverse','fill','copyWithin','slice','keys','values','entries']){
 for(const kind of ['brand','detached','out-of-bounds']){
  let value={toString(){throw Error('public conversion')}};
  if(kind!=='brand'){const b=new ArrayBuffer(8,{maxByteLength:16});value=new Uint8Array(b,4,2);if(kind==='detached')b.transfer();else b.resize(2);}
  let called=false;const arg={valueOf(){called=true;throw Error('converted argument')},toString(){called=true;throw Error('converted argument')}};
  assert.throws(()=>Uint8Array.prototype[name].call(value,arg),e=>{out.push([name,kind,e.name,e.message,e.code??null]);return e instanceof TypeError});assert.strictEqual(called,false);
 }
}
console.log(JSON.stringify(out));
