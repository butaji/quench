// flags: --no-warnings --expose-internals
const assert=require('assert'),warnings=[];process.emitWarning=function(...args){warnings.push(args);};
const {internalBinding}=require('internal/test/binding'),binding=internalBinding('crypto');assert.strictEqual(binding,internalBinding('crypto'));
const Native=binding.SecureContext;let creations=0;
binding.SecureContext=function(){creations++;const context=new Native();context.setClientCertEngine=undefined;context.setEngineKey=undefined;return context;};
const tls=require('tls');
for(const options of [{clientCertEngine:'x'},{privateKeyIdentifier:'key',privateKeyEngine:'x'}])try{tls.createSecureContext(options);}catch(e){console.log(JSON.stringify([e.name,e.code,e.message,Object.keys(e)]));}
binding.SecureContext=function(){throw new Error('late constructor read')};
console.log(tls.createSecureContext().context.getMinProto(),creations);console.log(JSON.stringify(warnings));
