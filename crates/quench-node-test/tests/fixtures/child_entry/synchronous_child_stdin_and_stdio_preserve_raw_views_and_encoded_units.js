const assert=require('assert'),cp=require('child_process'),result=[];
const bytes=new Uint8Array([0,255,128,65]);
for(const input of [Buffer.from(bytes),bytes,new Uint16Array(bytes.buffer),new DataView(bytes.buffer),Buffer.alloc(256*1024,85)]){
 const child=cp.spawnSync('cat',[],{input,maxBuffer:1024*1024});assert.strictEqual(child.status,0);assert.strictEqual(child.error,undefined);assert.strictEqual(child.stdout.length,input.byteLength);assert.strictEqual(child.stderr.length,0);result.push([child.stdout.length,child.stdout[0],child.stdout[child.stdout.length-1]]);
}
for(const [input,encoding] of [['hello','utf8'],['00ff80','hex'],['\ud800A','utf16le'],['😀','latin1']]){
 const child=cp.spawnSync('cat',[],{input,encoding});assert.strictEqual(child.status,0);assert.strictEqual(child.error,undefined);result.push([encoding,child.stdout,child.stderr]);
}
const inherited=cp.spawnSync(process.execPath,['-e','process.stdout.write("forward");process.stderr.write("forwardERR")'],{stdio:'inherit',encoding:'hex'});assert.strictEqual(inherited.status,0);assert.strictEqual(inherited.error,undefined);assert.deepStrictEqual(inherited.output,[null,null,null]);assert.strictEqual(inherited.stdout,null);assert.strictEqual(inherited.stderr,null);
const ignored=cp.spawnSync(process.execPath,['-e','process.stdout.write("ok");process.stderr.write("ignored")'],{stdio:['ignore','pipe','ignore']});assert.strictEqual(ignored.stdout.toString(),'ok');assert.strictEqual(ignored.stderr,null);
for(const options of [{input:3},{stdio:['ipc','ipc','ipc']}])try{cp.spawnSync('cat',[],options);assert.fail('expected input/IPC error')}catch(error){result.push([error.name,error.code,error.message]);}
console.log(JSON.stringify(result));
