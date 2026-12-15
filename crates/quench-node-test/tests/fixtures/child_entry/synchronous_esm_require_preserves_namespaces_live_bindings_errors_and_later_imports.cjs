(async()=>{
const out=[];
for(const name of ['plain','default','marker','special']){
 const value=require('./'+name+'.mjs');const ns=await import('./'+name+'.mjs');
 out.push([name,value===require('./'+name+'.mjs'),value===ns,Object.getPrototypeOf(value)===null,Object.isExtensible(value),Reflect.ownKeys(value).map(k=>String(k))]);
 if(value.inc){value.inc();out.push([name,value.n,ns.n]);}
 if(value.default)out.push(['default',typeof value.default,value.__esModule]);
}
for(const name of ['parent','async','cycle']){
 let previous;
 for(let count=0;count<2;count++)try{require('./'+name+'.mjs');throw Error('unexpected success')}catch(e){
  out.push([name,e.name,e.code,e.message,previous===e,e.requireStack,Object.getOwnPropertyDescriptor(e,'requireStack')]);previous=e;
 }
}
out.push(['not started',globalThis.asyncStarted===undefined,globalThis.parentExecuted===undefined]);
const asyncNS=await import('./parent.mjs');out.push(['async imported',asyncNS.done,globalThis.asyncStarted,globalThis.parentExecuted]);
console.log(JSON.stringify({complete:true,out}));
})().catch(e=>{console.error(e.stack);process.exitCode=1});
