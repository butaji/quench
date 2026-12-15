'use strict';
const out=[],marker={};
const immediate=setImmediate(()=>out.push('fired'));
Object.defineProperty(immediate,'_destroyed',{configurable:true,get(){return false},set(value){out.push(['set',value]);throw marker;}});
try{clearImmediate(immediate)}catch(error){out.push(error===marker);}
Object.defineProperty(immediate,'_destroyed',{value:false,writable:true,enumerable:true,configurable:true});
setImmediate(()=>{out.push('rescue');console.log(JSON.stringify(out));process.exit(0);});
