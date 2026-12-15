'use strict';
const {Buffer:B}=require('buffer'),out=[],warnings=[];
const originalWarning=process.emitWarning;process.emitWarning=function(...args){warnings.push([this===process,args]);};
const p=Object.getOwnPropertyDescriptor(B,'prototype'),s=Object.getOwnPropertyDescriptor(B,Symbol.species);
out.push([B.name,B.length,p.writable,p.enumerable,p.configurable,Object.getPrototypeOf(B)===Uint8Array,B.prototype.constructor===B,B[Symbol.species]===B,B[Symbol.species].name,B[Symbol.species].prototype===B.prototype,s.enumerable,s.configurable,s.get.name,s.get.length,Object.hasOwn(s.get,'prototype')]);
for(const args of [[3],['abc'],[[1,2,255]],[new ArrayBuffer(5),1,3]])for(const construct of [false,true]){
 const value=construct?new B(...args):B(...args);out.push([construct,Array.from(value),value instanceof B,value instanceof Uint8Array,value.constructor===B,B.isBuffer(value)]);
}
try{new B(42,'utf8');}catch(e){out.push([e.name,e.code,e.message]);}
class Derived extends B{}const derived=new Derived([4,5]);out.push([derived instanceof Derived,derived instanceof B,derived.constructor===B,Array.from(derived)]);
const marker={},from=B.from,alloc=B.alloc;
B.from=function(...args){out.push(['from',this===B,args.length,args[0],args[1],args[2]]);return marker;};out.push(B('input','utf8',2)===marker,new B('input')===marker);B.from=from;
B.alloc=function(...args){out.push(['alloc',this===B,args]);return marker;};out.push(B(3)===marker,new B(3)===marker);B.alloc=alloc;
const real=B.from([1]);Object.defineProperty(B,Symbol.hasInstance,{configurable:true,value(value){out.push(['membership',this===B,value===real]);return true;}});out.push(B.isBuffer(real));delete B[Symbol.hasInstance];
const identity=B.isBuffer;out.push([identity.name,identity.length,Object.hasOwn(identity,'prototype')]);
process.emitWarning=originalWarning;out.push(warnings);console.log(JSON.stringify(out));
