const assert=require('assert');
const child=require('child_process').spawn(process.execPath,['-e',`let n=0;process.stdin.on('data',b=>n+=b.length);process.stdin.on('end',()=>console.log(n));`]);
let output='', callbacks=0, finished=false;
child.stdout.on('data',chunk=>output+=chunk);
assert.strictEqual(child.stdin.write(Buffer.alloc(1024*1024),()=>callbacks++),false);
assert(child.stdin.writableLength>0);
for(let i=0;i<10;i++)child.stdin.write(Buffer.alloc(1),()=>callbacks++);
child.stdin.end(()=>finished=true);
child.on('close',(code)=>{assert.strictEqual(code,0);assert.strictEqual(callbacks,11);assert(finished);assert.strictEqual(output,'1048586\n');console.log('complete');});
