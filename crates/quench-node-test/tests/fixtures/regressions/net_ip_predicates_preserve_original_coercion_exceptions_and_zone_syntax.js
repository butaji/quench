// timeout: 10
const net=require('net'),assert=require('assert'),result=[];
for(const name of ['isIP','isIPv4','isIPv6']){
 const method=net[name],descriptor=Object.getOwnPropertyDescriptor(method,'name');result.push([method.name,method.length,Object.hasOwn(method,'prototype'),descriptor.writable,descriptor.enumerable,descriptor.configurable]);
 const marker={};assert.throws(()=>net[name]({[Symbol.toPrimitive](){throw marker}}),error=>error===marker);
 assert.throws(()=>net[name](Symbol('ip')),{name:'TypeError'});
 for(const text of ['127.0.0.1','::1','bad','fe80::1%eth_0','fe80::1%eth:0','fe80::1%eth-0','fe80::1%eth.0']){
  let calls=0;const value={[Symbol.toPrimitive](hint){assert.strictEqual(hint,'string');calls++;return text}};
  result.push([name,text,net[name](value),calls]);
 }
}
console.log(JSON.stringify(result));
