const web=require('stream/web');
console.log(['ReadableStream','WritableStream','TransformStream','TextEncoderStream','TextDecoderStream'].every(name=>web[name]===globalThis[name]));
(async()=>{
 const bytes=new web.ReadableStream({type:'bytes',start(c){c.enqueue(new Uint8Array([1,2,3]));c.close()}});
 const reader=bytes.getReader({mode:'byob'});const buffer=new Uint8Array(8);const first=await reader.read(buffer);
 console.log(first.done,JSON.stringify([...first.value]),buffer.byteLength);
 const final=await reader.read(new Uint8Array(2));console.log(final.done,final.value.byteLength);
 const reason={reason:42};await new web.ReadableStream({cancel(value){console.log('cancel',value===reason)}}).cancel(reason);
 const writable=new web.WritableStream({abort(value){console.log('abort',value===reason)}});await writable.abort(reason);
 const encoder=new web.TextEncoderStream(),r=encoder.readable.getReader(),w=encoder.writable.getWriter();
 const read=r.read();await w.write('\ud83d');await w.write('\ude00');console.log('encoded',JSON.stringify([...(await read).value]));
 await w.close();console.log('closed',(await r.read()).done);
})().catch(error=>{console.error(error);process.exitCode=1});
