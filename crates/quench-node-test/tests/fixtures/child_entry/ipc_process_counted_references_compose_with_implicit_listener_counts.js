const assert=require('assert'),{spawn}=require('child_process');
(async()=>{
 const out=[];
 for(const keep of [false,true]){
  const source=`process.on('message',()=>{});process.on('disconnect',()=>{});
  process.channel.unrefCounted();process.channel.unrefCounted();
  if(${keep})process.channel.refCounted();
  console.log('setup');setTimeout(()=>{console.log('kept');process.exit(0)},50).unref();`;
  const child=spawn(process.execPath,['-e',source],{stdio:['ignore','pipe','pipe','ipc']});
  let stdout='',stderr='';child.stdout.on('data',chunk=>stdout+=chunk);child.stderr.on('data',chunk=>stderr+=chunk);
  const code=await new Promise((resolve,reject)=>{child.on('error',reject);child.on('close',resolve)});
  assert.strictEqual(code,0);assert.strictEqual(stderr,'');assert.strictEqual(stdout,keep?'setup\nkept\n':'setup\n');out.push(stdout);
 }
 console.log(JSON.stringify({complete:true,out}));
})().catch(error=>{console.error(error);process.exitCode=1});
