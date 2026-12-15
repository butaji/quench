const fs=require('node:fs');
const marker={{}},method={method:?};let count=0;
process.on('uncaughtException',error=>console.log('uncaught',error===marker,count));
fs[method]({path},function(error,stats){{count++;console.log('callback',count,error===null,!!stats);throw marker;}});
