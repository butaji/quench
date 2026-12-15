const net=require('net'); const out=[];
const reads=[];
const options={get allowHalfOpen(){reads.push('allowHalfOpen');return true;},get noDelay(){reads.push('noDelay');return true;},get extra(){reads.push('extra');return 7;}};
const copied=new net.Socket(options);out.push(['options',reads,copied.allowHalfOpen]);copied.destroy();
for(const half of [false,true]){
 const s=new net.Socket({allowHalfOpen:half}); const original=s.write;
 out.push([half,s.listenerCount('end'),s.listeners('end').map(f=>[f.name,f.length])]);
 const listener=s.listeners('end')[0];
 for(const receiver of [null,undefined]){try{listener.call(receiver);out.push(['receiver','accepted']);}catch(e){out.push(['receiver',e.name]);}}
 s.emit('end'); out.push([half,s.write===original,s.write===original?null:s.write.name,s.write.length]);
 if(!half){
  for(const receiver of [null,undefined]){try{s.write.call(receiver,'x');out.push(['write receiver','accepted']);}catch(e){out.push(['write receiver',e.name]);}}
  const Duplex=require('stream').Duplex,originalBase=Duplex.prototype.write,marker={};
  Duplex.prototype.write=function(chunk,encoding,cb){out.push(['delegate',this===s,chunk,encoding,cb]);return marker;};
  out.push(['delegated return',s.write('x','ascii',null)===marker]);Duplex.prototype.write=originalBase;
 }
 s.destroy();
}
const server=net.createServer(s=>s.end()).listen(0,()=>{
 let callbackError;
 const client=net.connect(server.address().port,()=>client.end());
 client.on('error',e=>{out.push(['error',e.code,e.message,callbackError===e]);});
 client.on('end',()=>{out.push(['end',client.writableEnded]);out.push(['return',client.write('x',e=>{callbackError=e;out.push(['callback',e.code,e.message]);})]);out.push(['sync']);});
 client.on('close',()=>server.close(()=>console.log(JSON.stringify(out))));
});
