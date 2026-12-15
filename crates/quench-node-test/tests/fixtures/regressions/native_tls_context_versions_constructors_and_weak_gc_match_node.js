// flags: --expose-gc
const tls=require('tls'),assert=require('assert');
console.log(JSON.stringify([tls.SecureContext.name,tls.SecureContext.length,tls.createSecureContext.name,tls.createSecureContext.length]));
for(const options of [undefined,{minVersion:'TLSv1',maxVersion:'TLSv1.2'},{minVersion:'TLSv1.3',maxVersion:'TLSv1.3'},{secureProtocol:'TLS_method'},{secureProtocol:'SSLv23_method'},{secureProtocol:'TLSv1_1_client_method'}]){
 const context=tls.createSecureContext(options);assert(context instanceof tls.SecureContext);assert(!(context.context instanceof tls.SecureContext));global.gc();console.log(JSON.stringify([Object.keys(context),context.context.constructor.name,context.context.getMinProto(),context.context.getMaxProto(),context.context.getCertificate()]));
}
const plain=tls.SecureContext(),plainMinimum=plain.context.getMinProto();assert(plain instanceof tls.SecureContext);const receiver=Object.create(tls.SecureContext.prototype);assert.strictEqual(tls.SecureContext.call(receiver),undefined);console.log(receiver.context.getMinProto(),receiver.context.getMaxProto());
const before=tls.DEFAULT_MIN_VERSION;tls.DEFAULT_MIN_VERSION='TLSv1.1';console.log(tls.createSecureContext().context.getMinProto());tls.DEFAULT_MIN_VERSION=before;
for(let i=0;i<100;i++)tls.createSecureContext();global.gc();console.log('contexts-survive-gc');
process.on('exit',()=>{assert.strictEqual(plain.context.getMinProto(),plainMinimum);assert.strictEqual(tls.createSecureContext().context.getCertificate(),null);console.log('exit-contexts-survive');});
