// timeout: 5
const marker={get stack(){throw 'handled stack read'}},result=[];let calls=0;
process.on('beforeExit',()=>{result.push('before');if(calls++===0)throw marker});
process.on('uncaughtException',error=>{result.push(error===marker);setImmediate(()=>result.push('immediate'))});
process.on('exit',()=>console.log(JSON.stringify(result)));
