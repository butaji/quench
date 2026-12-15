// timeout: 10
const net=require('net'),assert=require('assert'),result=[];
for(const value of ['path','',0,1,NaN,true,false,Symbol('options'),1n]) {
 for(const invoke of [value=>net.createServer(value),value=>new net.Server(value),value=>net.Server(value)]) {
  try {invoke(value);assert.fail('expected options rejection')}catch(error){
   assert(error instanceof TypeError);assert.strictEqual(error.code,'ERR_INVALID_ARG_TYPE');
   result.push([error.name,error.code,error.message,String(error),Object.keys(error),Object.hasOwn(Object.getPrototypeOf(error),'constructor')]);
  }
 }
}
for(const value of [undefined,null,{},[],function connection(){}]) {
 const server=net.createServer(value);assert(server instanceof net.Server);assert.strictEqual(server._handle,null);
}
console.log(JSON.stringify(result));
