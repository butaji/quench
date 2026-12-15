// flags: --expose-internals --no-warnings
// timeout: 5
"use strict";
const {internalBinding}=require('internal/test/binding'),binding=internalBinding('timers'),fn=binding.getLibuvNow,out=[];
const d=Object.getOwnPropertyDescriptor(binding,'getLibuvNow');out.push(binding===internalBinding('timers'),fn.name,fn.length,Object.hasOwn(fn,'prototype'),d.writable,d.enumerable,d.configurable);
for(const receiver of [undefined,{},binding]){try{const value=fn.call(receiver);out.push(['value',Number.isInteger(value),value>=0,value<0x3ffffff]);}catch(error){out.push([error.name,error.code||null,error.message]);}}
process.uptime=()=>99999999;const begin=binding.getLibuvNow();while(binding.getLibuvNow()-begin<2){}out.push(binding.getLibuvNow()-begin>=2);console.log(JSON.stringify(out));
