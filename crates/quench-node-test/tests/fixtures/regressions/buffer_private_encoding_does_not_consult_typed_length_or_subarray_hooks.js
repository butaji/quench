// timeout: 10
const {Buffer}=require('buffer'),assert=require('assert'),result=[];
const originalLength=Object.getOwnPropertyDescriptor(Uint8Array.prototype,'length'),originalSubarray=Uint8Array.prototype.subarray,marker={};
let length,encoded;
try {
 Object.defineProperty(Uint8Array.prototype,'length',{configurable:true,get(){throw marker}});
 encoded=Buffer.from('hé','utf8');
 length=Buffer.byteLength('hé','utf8');
} finally {
 if(originalLength)Object.defineProperty(Uint8Array.prototype,'length',originalLength);else delete Uint8Array.prototype.length;
}
assert.strictEqual(length,3);result.push(length,encoded.toString('hex'));
const target=Buffer.alloc(8);
let written;
try {
 Uint8Array.prototype.subarray=function(){throw marker};
 written=target.write('abc');
} finally {
 Uint8Array.prototype.subarray=originalSubarray;
}
assert.strictEqual(written,3);result.push(written,target.toString('hex'));
console.log(JSON.stringify(result));
