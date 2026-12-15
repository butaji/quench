const {spawn}=require('child_process');const assert=require('assert');
const source="const timer=setInterval(()=>{},1000);process.stdin.on('data',chunk=>{clearInterval(timer);console.log('ack:'+chunk.toString())});process.stdout.write('ready');";
const child=spawn(process.execPath,['-e',source]);let output='',replied=false;
child.stdout.on('data',chunk=>{output+=chunk;if(!replied&&output==='ready'){replied=true;assert.strictEqual(child.kill(0),true);child.stdin.end('input')}});
child.on('error',error=>{throw error});child.on('close',(code,signal)=>{assert.strictEqual(code,0);assert.strictEqual(signal,null);assert.strictEqual(replied,true);assert.strictEqual(output,'readyack:input\n');console.log('complete')});
