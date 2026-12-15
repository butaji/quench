const util=require('util'),result=[],encoder=util.TextEncoder,decoder=util.TextDecoder;
result.push(typeof encoder,typeof decoder,encoder===globalThis.TextEncoder,decoder===globalThis.TextDecoder,encoder.name,decoder.name);
globalThis.TextEncoder=function replacedEncoder(){};globalThis.TextDecoder=function replacedDecoder(){};
result.push(require('util')===util,util.TextEncoder===encoder,util.TextDecoder===decoder);
const bytes=new encoder().encode('A€𤭢');result.push(Array.from(bytes),new decoder().decode(bytes));
console.log(JSON.stringify(result));
