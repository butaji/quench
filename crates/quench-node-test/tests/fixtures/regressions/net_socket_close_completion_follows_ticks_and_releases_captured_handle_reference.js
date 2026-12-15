const net=require('net'),assert=require('assert'),result=[];
(async()=>{
for(const hadError of [false,true])await new Promise((resolve,reject)=>{
 const server=net.createServer(peer=>peer.resume());server.on('error',reject);
 server.listen(0,'127.0.0.1',()=>{
  const socket=net.connect(server.address().port,'127.0.0.1');socket.on('error',()=>{});
  socket.once('connect',()=>{
   const handle=socket._handle,trace=[['open',handle.hasRef()]];let manual=true;
   socket.on('close',error=>{
    if(manual){assert.strictEqual(handle.hasRef(),true);trace.push(['manual',error]);return}
    try{trace.push(['close',handle.hasRef(),error]);assert.strictEqual(handle.hasRef(),false);handle.ref();assert.strictEqual(handle.hasRef(),false);result.push([hadError,trace]);server.close(resolve)}catch(error){reject(error)}
   });
   socket.emit('close',false);manual=false;
   socket.destroy(hadError?new Error('socket failure'):undefined);
   trace.push(['destroy',handle.hasRef(),socket._handle===null]);
   process.nextTick(()=>trace.push(['tick',handle.hasRef()]));
  });
 });
});
for(const hadError of [false,true])await new Promise(resolve=>{
 const socket=new net.Socket(),trace=[];socket.on('error',()=>trace.push('error'));
 socket.on('close',error=>{trace.push(['close',error]);result.push(['nohandle',hadError,trace]);resolve()});
 socket.destroy(hadError?new Error('unconnected failure'):undefined);trace.push('returned');
});
console.log(JSON.stringify(result));
})().catch(error=>{console.error(error);process.exitCode=1});
