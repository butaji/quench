const rows=[];
function capture(name,fn){try{rows.push({name,result:fn()});}catch(error){rows.push({name,error:{name:error.name,code:error.code??null,message:error.message}});}}
function descriptors(object){return Reflect.ownKeys(object).map(key=>{const d=Object.getOwnPropertyDescriptor(object,key);return {key:String(key),enumerable:d.enumerable,configurable:d.configurable,...('writable'in d?{writable:d.writable}:{}),...('value'in d?{value:typeof d.value==='function'?[d.value.name,d.value.length]:typeof d.value==='symbol'?String(d.value):d.value}:{}),...(d.get?{get:[d.get.name,d.get.length]}:{}),...(d.set?{set:[d.set.name,d.set.length]}:{})};});}
capture('decoder-prototype',()=>descriptors(TextDecoder.prototype));
capture('encoder-prototype',()=>descriptors(TextEncoder.prototype));
capture('decoder-instance-symbols',()=>Reflect.ownKeys(new TextDecoder()).map(String));
capture('encoder-instance-symbols',()=>Reflect.ownKeys(new TextEncoder()).map(String));
capture('decoder-label-symbol',()=>new TextDecoder(Symbol('encoding')).encoding);
for(const options of [null,3,true,'x',()=>{}])capture('decoder-options-'+String(options),()=>{const d=new TextDecoder('utf-8',options);return[d.encoding,d.fatal,d.ignoreBOM];});
capture('decoder-options-observation-order',()=>{const calls=[];const label={toString(){calls.push('label');return'utf-8';}};const options={get fatal(){calls.push('fatal');return true;},get ignoreBOM(){calls.push('ignoreBOM');return false;}};const d=new TextDecoder(label,options);return[calls,d.encoding,d.fatal,d.ignoreBOM];});
capture('decoder-label-versus-options-error-priority',()=>new TextDecoder('not-an-encoding',3).encoding);
for(const key of ['encoding','fatal','ignoreBOM'])capture('decoder-getter-brand-'+key,()=>Object.getOwnPropertyDescriptor(TextDecoder.prototype,key).get.call({}));
capture('decoder-decode-brand',()=>TextDecoder.prototype.decode.call({}));
for(const options of [null,3,true,'x',()=>{}])capture('decode-options-'+String(options),()=>new TextDecoder().decode(new Uint8Array([65]),options));
capture('decode-options-getter',()=>{const calls=[];const d=new TextDecoder();const out=d.decode(new Uint8Array([65]),{get stream(){calls.push('stream');return true;}});return[calls,out,d.decode()];});
capture('decode-shared-buffer',()=>{const b=new SharedArrayBuffer(2);new Uint8Array(b).set([65,66]);return new TextDecoder().decode(b);});
capture('decode-view-offset',()=>new TextDecoder().decode(new DataView(new Uint8Array([0,65,66,0]).buffer,1,2)));
capture('decode-detached-buffer',()=>{const b=new ArrayBuffer(2);structuredClone(b,{transfer:[b]});return new TextDecoder().decode(b);});
capture('encoder-symbol',()=>Array.from(new TextEncoder().encode(Symbol('text'))));
capture('encoder-encodeInto-invalid-destination',()=>new TextEncoder().encodeInto('x',[]));
capture('encoder-encodeInto-symbol',()=>new TextEncoder().encodeInto(Symbol('text'),new Uint8Array(30)));
capture('encoder-encodeInto-coercion-order',()=>{const calls=[];let error;try{new TextEncoder().encodeInto({toString(){calls.push('string');return'x';}},[]);}catch(e){error={name:e.name,code:e.code??null,message:e.message};}return[calls,error];});
capture('encoder-partial-codepoint',()=>{const out=[];for(let length=0;length<=5;length++){const b=new Uint8Array(length).fill(255);out.push([new TextEncoder().encodeInto('😀x',b),Array.from(b)]);}return out;});
console.log(JSON.stringify({complete:true,cases:rows.length,rows}));
