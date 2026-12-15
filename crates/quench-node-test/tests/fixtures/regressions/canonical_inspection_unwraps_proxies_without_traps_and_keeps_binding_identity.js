// flags: --expose-internals --no-warnings
const inspect=require('node:util').inspect,{getProxyDetails}=require('internal/test/binding').internalBinding('util'),out=[];
let calls=0;const target={x:1},handler={get(){calls++;throw Error('get trap')},ownKeys(){calls++;throw Error('keys trap')},getPrototypeOf(){calls++;throw Error('prototype trap')}};
const proxy=new Proxy(target,handler);
for(const flag of [undefined,true,false,1,'true',null]){
 const value=getProxyDetails(proxy,flag);out.push(flag===true?[value[0]===target,value[1]===handler]:value===target);
}
const details=getProxyDetails(proxy);out.push([details[0]===target,details[1]===handler]);
out.push(inspect(proxy),inspect(proxy,{showProxy:true}),calls);
const revoked=Proxy.revocable({},{});revoked.revoke();out.push(getProxyDetails(revoked.proxy),getProxyDetails(revoked.proxy,false),inspect(revoked.proxy),getProxyDetails({})===undefined);
const original=require('internal/util/inspect');out.push(original.inspect===inspect,original.format===require('node:util').format,original.formatWithOptions===require('node:util').formatWithOptions);
for(const v of [undefined,null,{},[],new Uint8Array(1),new Proxy({},{}),Symbol('External')])out.push(require('util').types.isExternal(v));
console.log(JSON.stringify(out));
