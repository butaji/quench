const OriginalError=Error,assert=require('assert');
globalThis.Error=function(){throw 'constructor-poison'};
process.on('uncaughtException',(error,origin)=>{
 assert(error instanceof OriginalError);
 assert.strictEqual(origin,'unhandledRejection');
 console.log(JSON.stringify([error.name,error.code,error.message,Object.keys(error)]));
});
Promise.reject('primitive-rejection-marker');
