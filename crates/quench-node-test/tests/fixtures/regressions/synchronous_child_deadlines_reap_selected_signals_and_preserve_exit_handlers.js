// timeout: 10
const cp=require('child_process'),assert=require('assert'),os=require('os'),result=[];
const constants=os.constants.signals;assert.strictEqual(Object.getPrototypeOf(constants),null);assert.strictEqual(Object.getPrototypeOf(os.constants),null);assert.strictEqual(Object.isFrozen(constants),true);assert.strictEqual(Object.isExtensible(constants),false);assert.strictEqual(Reflect.set(constants,'NEW_SIGNAL',1),false);
result.push([Object.keys(constants),Object.getOwnPropertyDescriptor(constants,'SIGKILL')]);
for(const killSignal of [undefined,'sigkill',constants.SIGKILL,'SIGUSR1']){
 const child=cp.spawnSync('sleep',['5'],{timeout:50,killSignal});assert.strictEqual(child.error.code,'ETIMEDOUT');assert(child.error.errno<0);assert.strictEqual(child.status,null);result.push([child.error.code,child.error.errno,child.status,child.signal]);
}
const handled=cp.spawnSync(process.execPath,['-e','process.on("SIGTERM",()=>process.exit(7));setInterval(()=>{},1000)'],{timeout:300});assert.strictEqual(handled.error.code,'ETIMEDOUT');assert.strictEqual(handled.status,7);assert.strictEqual(handled.signal,null);result.push(['handled',handled.status]);
const inherited=cp.spawnSync('sleep',['5'],{timeout:50,stdio:'ignore',killSignal:'SIGKILL'});assert.strictEqual(inherited.error.code,'ETIMEDOUT');assert.strictEqual(inherited.signal,'SIGKILL');assert.deepStrictEqual(inherited.output,[null,null,null]);
for(const options of [{timeout:-1},{timeout:1.2},{timeout:'1'},{killSignal:true},{killSignal:0},{killSignal:'SIG_NO_SUCH_SIGNAL'}])try{cp.spawnSync('true',options);assert.fail('expected option validation error')}catch(error){result.push([error.name,error.code,error.message]);}
console.log(JSON.stringify(result));
