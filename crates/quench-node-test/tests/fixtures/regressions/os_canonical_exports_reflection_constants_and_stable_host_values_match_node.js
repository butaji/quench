const os=require('node:os'),out=[];
for(const key of Reflect.ownKeys(os)){
 const d=Object.getOwnPropertyDescriptor(os,key),v=os[key];
 out.push([String(key),d.writable,d.enumerable,d.configurable,typeof v]);
 if(typeof v==='function'){
  let constructible=true;try{Reflect.construct(Object,[],v)}catch{constructible=false}
  out.push([v.name,v.length,constructible,Reflect.ownKeys(v).map(String),Object.getOwnPropertyNames(v).map(k=>{const d=Object.getOwnPropertyDescriptor(v,k);return[k,d.writable,d.enumerable,d.configurable]}),Function.prototype.toString.call(v)]);
  if(v[Symbol.toPrimitive])out.push([v[Symbol.toPrimitive].name,v[Symbol.toPrimitive].length,Function.prototype.toString.call(v[Symbol.toPrimitive])]);
 }
}
out.push(os.constants, Object.getPrototypeOf(os.constants)===null);
for(const k of ['dlopen','errno','signals','priority'])out.push([k,Object.getPrototypeOf(os.constants[k])===null,Object.isFrozen(os.constants[k])]);
out.push(os.networkInterfaces(),os.userInfo(),os.homedir(),os.hostname(),os.machine(),os.version(),os.release(),os.type(),os.arch(),os.platform(),os.endianness(),os.availableParallelism());
console.log(JSON.stringify(out));
