// timeout: 10
const net=require('net'),assert=require('assert'),result=[];
result.push(['default',net.getDefaultAutoSelectFamilyAttemptTimeout()]);
for(const value of [undefined,null,false,'1',{},Symbol('timeout'),1n,NaN,Infinity,-Infinity,-0,-1,1.5,2147483648,4294967297]) {
  for(const connect of [false,true]) {
    if(connect&&(value===undefined||value===null)) continue;
    try {
      if(connect) net.connect({host:'127.0.0.1',port:1,autoSelectFamilyAttemptTimeout:value});
      else net.setDefaultAutoSelectFamilyAttemptTimeout(value);
      assert.fail('expected rejection');
    } catch(error) {
      assert(error instanceof TypeError || error instanceof RangeError);
      const prototype=Object.getPrototypeOf(error),base=Object.getPrototypeOf(prototype);
      result.push([connect,error.name,error.code,error.message,String(error),Object.keys(error),Object.hasOwn(prototype,'constructor'),Object.hasOwn(base,'constructor')]);
    }
  }
}
for(const value of [1,9,10,500,2147483647]) {
  assert.strictEqual(net.setDefaultAutoSelectFamilyAttemptTimeout(value),undefined);
  result.push([value,net.getDefaultAutoSelectFamilyAttemptTimeout()]);
}
for(const host of ['127.0.0.1','validation.invalid']) {
  const marker={},socket=new net.Socket(),trace=[];
  assert.throws(()=>socket.connect({host,port:1,get autoSelectFamilyAttemptTimeout(){trace.push(socket._handle!==null,socket.connecting);throw marker}}),error=>error===marker);
  result.push(['getter',host,trace]);socket.destroy();
}
console.log(JSON.stringify(result));
