// The files that a program reads: as text, as bytes, and one that isn't there.
const t=read('tests/reads.js'),b=read('tests/reads.js','binary'),v=new Uint8Array(b);
console.log(t.slice(0,8),b instanceof ArrayBuffer,b.byteLength>200,v.length===b.byteLength,v[0],v[3],String.fromCharCode(...v.subarray(3,12)));
try{ read('tests/none') }catch(e){ console.log(e instanceof Error,e.message) }
v[0]=65; console.log(new Uint8Array(b)[0],read('tests/reads.js')[0]);
