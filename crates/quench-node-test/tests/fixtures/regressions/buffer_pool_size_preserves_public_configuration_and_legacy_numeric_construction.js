const B=require('buffer').Buffer,out=[];
const d=Object.getOwnPropertyDescriptor(B,'poolSize');
out.push([d.value,d.writable,d.enumerable,d.configurable]);
const emit=process.emitWarning;process.emitWarning=()=>{};
const b=new B(B.poolSize);out.push([b.length,b.parent instanceof ArrayBuffer]);
B.poolSize=128;out.push(B.poolSize);delete B.poolSize;out.push(Object.hasOwn(B,'poolSize'));
Object.defineProperty(B,'poolSize',d);out.push(B.poolSize);
process.emitWarning=emit;console.log(JSON.stringify(out));
