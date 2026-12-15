const assert=require('assert'),{spawn}=require('child_process');
const child=spawn(process.execPath,['-e',`process.stdin.resume();process.stdin.on('end',()=>process.exit(0));`]);
const original=child.stdin.destroy;let calls=0,exited=false;
child.stdin.destroy=function(...args){calls++;return Reflect.apply(original,this,args)};
child.on('error',error=>{throw error});
child.on('spawn',()=>child.stdin.destroy());
child.on('exit',(code,signal)=>{assert.strictEqual(code,0);assert.strictEqual(signal,null);assert(child.stdin.destroyed);assert(calls>=2);assert.strictEqual(child._handle,null);exited=true});
child.on('close',()=>{assert(exited);console.log(JSON.stringify({complete:true}))});
