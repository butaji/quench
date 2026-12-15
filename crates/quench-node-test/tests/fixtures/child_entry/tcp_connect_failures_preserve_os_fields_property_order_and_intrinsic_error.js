const net=require('net'),assert=require('assert'),OriginalError=Error;
const port=Number(process.argv[1]),host=process.argv[2],result=[];
globalThis.Error=function(){throw new OriginalError('poisoned Error constructor')};
const socket=net.connect({host,port,autoSelectFamily:false});
socket.on('connect',()=>{throw new OriginalError('unexpected connection')});
socket.on('error',error=>{
 assert(error instanceof OriginalError);assert.strictEqual(error.code,'ECONNREFUSED');assert.strictEqual(error.address,host);assert.strictEqual(error.port,port);assert.strictEqual(error.syscall,'connect');
 console.log(JSON.stringify([error.name,error.code,error.errno,error.syscall,error.address,error.port,error.message,error.toString(),Object.keys(error),Object.getPrototypeOf(error).constructor===OriginalError]));
});
